//! Bring a person's data over from other media centers.
//!
//! * **Nuvio** keeps everything in local `.properties` files (one JSON value per key,
//!   suffixed with the profile index), so importing needs no network and no login.
//! * **Stremio** keeps library and addons in the account, reachable through the same
//!   public API its own clients use (`api.strem.io`): log in, then read the addon
//!   collection and the `libraryItem` datastore.
//!
//! Both end up as [`ImportedProfile`]s, which the app merges into its own profiles.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::clock::iso8601_secs;
use crate::error::{Error, Result};
use crate::rt::Limited;
use crate::store::{
    AddonEntry, BACKUP_FORMAT, Backup, FINISHED_AT, LibraryItem, MergeCounts, PROFILE_COLOR,
    ProfileData, Progress, SeenMark, Store, same_profile_name,
};

/// One person's data from another app, ready to merge.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ImportedProfile {
    pub data: ProfileData,
    /// Addon manifest URLs that were enabled in the other app, in its order.
    pub addon_urls: Vec<String>,
    /// From a backup of Tutio's own ([`backup_people`]): what was removed here since comes back,
    /// which another app, that never heard of it, can't ask for (R-IMP-2).
    pub from_backup: bool,
}

/// Summary shown before the person confirms an import.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ImportPreview {
    pub name: String,
    pub addons: usize,
    pub library: usize,
    pub progress: usize,
    pub watched: usize,
}

impl ImportedProfile {
    pub fn preview(&self) -> ImportPreview {
        ImportPreview {
            name: self.data.name.clone(),
            addons: self.addon_urls.len(),
            library: self.data.library.len(),
            progress: self.data.progress.len(),
            watched: self.data.watched.len(),
        }
    }
}

/// `tt123:1:2` → `tt123`; ids whose prefix contains a colon (`tmdb:42:1:2`) keep everything
/// before the season/episode pair. Anime ids have no season: `kitsu:1376:12` (show, then
/// episode) → `kitsu:1376`.
pub fn meta_id_of(video_id: &str, kind: &str) -> String {
    if kind == "movie" {
        return video_id.to_owned();
    }
    let parts: Vec<&str> = video_id.split(':').collect();
    let numeric = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let word = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphabetic());
    if parts.len() == 3 && word(parts[0]) && numeric(parts[2]) {
        return parts[..2].join(":");
    }
    if parts.len() >= 3 && numeric(parts[parts.len() - 1]) && numeric(parts[parts.len() - 2]) {
        parts[..parts.len() - 2].join(":")
    } else {
        video_id.to_owned()
    }
}

// ---- Nuvio ---------------------------------------------------------------------

/// Where Nuvio Desktop keeps its data on this machine, if it is installed.
pub fn nuvio_data_dir() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    let dir = base.join("Nuvio");
    let found = ["nuvio_profiles", "nuvio_watch_progress", "nuvio_addons"]
        .iter()
        .any(|f| dir.join(format!("{f}.properties")).exists());
    found.then_some(dir)
}

/// Minimal Java `.properties` reader: `key=value` lines, `#`/`!` comments,
/// backslash escapes (`\:`, `\=`, `\uXXXX`) and trailing-backslash continuations.
pub fn parse_properties(text: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let mut logical = String::new();
    for raw in text.lines() {
        let line = raw.trim_start();
        if logical.is_empty() && (line.is_empty() || line.starts_with('#') || line.starts_with('!'))
        {
            continue;
        }
        let trailing = line.chars().rev().take_while(|c| *c == '\\').count();
        if trailing % 2 == 1 {
            logical.push_str(&line[..line.len() - 1]);
            continue;
        }
        logical.push_str(line);
        let entry = std::mem::take(&mut logical);
        let (k, v) = split_property(&entry);
        out.insert(unescape(k), unescape(v));
    }
    out
}

fn split_property(line: &str) -> (&str, &str) {
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b'=' | b':' => return (&line[..i], &line[i + 1..]),
            _ => i += 1,
        }
    }
    (line, "")
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('u') => {
                let hex: String = chars.by_ref().take(4).collect();
                let unit = u32::from_str_radix(&hex, 16).ok();
                // Java writes characters beyond U+FFFF (emoji) as two escapes, a surrogate
                // pair: `\uD83C\uDFAC` is one character.
                if let Some(high @ 0xD800..=0xDBFF) = unit {
                    let mut ahead = chars.clone();
                    if ahead.next() == Some('\\') && ahead.next() == Some('u') {
                        let low: String = ahead.by_ref().take(4).collect();
                        if let Ok(low @ 0xDC00..=0xDFFF) = u32::from_str_radix(&low, 16)
                            && let Some(ch) =
                                char::from_u32(0x10000 + ((high - 0xD800) << 10) + (low - 0xDC00))
                        {
                            out.push(ch);
                            chars = ahead;
                            continue;
                        }
                    }
                }
                match unit.and_then(char::from_u32) {
                    Some(ch) => out.push(ch),
                    None => out.push_str(&hex),
                }
            }
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

fn read_props(dir: &Path, name: &str) -> HashMap<String, String> {
    std::fs::read_to_string(dir.join(format!("{name}.properties")))
        .map(|t| parse_properties(&t))
        .unwrap_or_default()
}

fn json_at(props: &HashMap<String, String>, key: &str) -> Option<Value> {
    props.get(key).and_then(|v| serde_json::from_str(v).ok())
}

/// The array under `field` of the JSON object stored at `key` (empty when either is missing).
fn list_at(props: &HashMap<String, String>, key: &str, field: &str) -> Vec<Value> {
    json_at(props, key)
        .and_then(|v| v.get(field).and_then(Value::as_array).cloned())
        .unwrap_or_default()
}

/// The first of `keys` that holds a string, when that string isn't empty.
fn s(v: &Value, keys: &[&str]) -> Option<String> {
    keys.iter()
        .find_map(|k| v.get(*k).and_then(Value::as_str))
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

fn n(v: &Value, key: &str) -> Option<f64> {
    v.get(key).and_then(Value::as_f64)
}

/// A time kept in milliseconds at `key`, in Unix seconds (0 when missing).
fn epoch_secs(v: &Value, key: &str) -> i64 {
    n(v, key).map(|ms| (ms / 1000.0) as i64).unwrap_or(0)
}

/// Read every Nuvio profile found in `dir` (usually [`nuvio_data_dir`]). Not in a browser
/// (wasm32), which can't read another app's files: there it always fails, saying so.
pub fn read_nuvio(dir: &Path) -> Result<Vec<ImportedProfile>> {
    if cfg!(target_arch = "wasm32") {
        return Err(Error::Invalid(
            "nuvio_not_found: a browser can't read another app's files".to_owned(),
        ));
    }
    let profiles_props = read_props(dir, "nuvio_profiles");
    let addons = read_props(dir, "nuvio_addons");
    let progress = read_props(dir, "nuvio_watch_progress");
    let watched = read_props(dir, "nuvio_watched");
    let library = read_props(dir, "nuvio_library");
    if profiles_props.is_empty() && progress.is_empty() && addons.is_empty() {
        return Err(Error::Invalid(format!(
            "nuvio_not_found: nothing of its in {}",
            dir.display()
        )));
    }

    let profiles = list_at(&profiles_props, "profiles", "profiles");
    // (index, name, color, uses primary addons)
    let mut people: Vec<(i64, String, Option<String>, bool)> = profiles
        .iter()
        .filter_map(|p| {
            Some((
                p.get("profile_index")?.as_i64()?,
                s(p, &["name"]).unwrap_or_else(|| "Nuvio".into()),
                s(p, &["avatar_color_hex"]),
                p.get("uses_primary_addons")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            ))
        })
        .collect();
    if people.is_empty() {
        people.push((1, "Nuvio".into(), None, false));
    }

    let addon_urls = |index: i64| -> Vec<String> {
        let enabled: HashMap<String, bool> =
            json_at(&addons, &format!("addon_enabled_states_{index}"))
                .and_then(|v| serde_json::from_value(v).ok())
                .unwrap_or_default();
        json_at(&addons, &format!("installed_addon_urls_{index}"))
            .and_then(|v| serde_json::from_value::<Vec<String>>(v).ok())
            .unwrap_or_default()
            .into_iter()
            .filter(|u| enabled.get(u).copied().unwrap_or(true))
            .collect()
    };

    let mut out = Vec::new();
    for (index, name, color, primary_addons) in people {
        let mut data = ProfileData {
            name,
            color,
            ..Default::default()
        };

        for e in &list_at(&progress, &format!("watch_progress_{index}"), "entries") {
            let (Some(video_id), Some(meta_id)) = (s(e, &["videoId"]), s(e, &["parentMetaId"]))
            else {
                continue;
            };
            let meta_type =
                s(e, &["parentMetaType", "contentType"]).unwrap_or_else(|| "movie".into());
            let name = s(e, &["title"]).unwrap_or_else(|| meta_id.clone());
            let updated = epoch_secs(e, "lastUpdatedEpochMs");
            let completed = e
                .get("isCompleted")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let (pos, dur) = (n(e, "lastPositionMs"), n(e, "durationMs"));
            if let (Some(pos), Some(dur)) = (pos, dur)
                && dur > 0.0
            {
                data.progress.push(Progress {
                    video_id: video_id.clone(),
                    meta_id: meta_id.clone(),
                    meta_type: meta_type.clone(),
                    name: name.clone(),
                    poster: s(e, &["poster"]),
                    background: s(e, &["background"]),
                    position_secs: pos / 1000.0,
                    duration_secs: dur / 1000.0,
                    updated_at: updated,
                    stream: None,
                });
            }
            if completed {
                data.watched.push(SeenMark {
                    item_id: video_id,
                    meta_id,
                    meta_type,
                    name,
                    marked_at: updated,
                });
            }
        }

        for w in &list_at(&watched, &format!("watched_{index}"), "items") {
            let Some(id) = s(w, &["id"]) else { continue };
            let kind = s(w, &["type"]).unwrap_or_else(|| "movie".into());
            data.watched.push(SeenMark {
                meta_id: meta_id_of(&id, &kind),
                name: s(w, &["name"]).unwrap_or_else(|| id.clone()),
                marked_at: epoch_secs(w, "markedAtEpochMs"),
                item_id: id,
                meta_type: kind,
            });
        }

        for it in &list_at(&library, &format!("library_{index}"), "items") {
            let Some(id) = s(it, &["id", "metaId", "contentId"]) else {
                continue;
            };
            data.library.push(LibraryItem {
                meta_type: s(it, &["type", "contentType", "metaType"])
                    .unwrap_or_else(|| "movie".into()),
                name: s(it, &["name", "title"]).unwrap_or_else(|| id.clone()),
                poster: s(it, &["poster", "posterUrl"]),
                added_at: epoch_secs(it, "addedAtEpochMs"),
                meta_id: id,
            });
        }

        let urls = addon_urls(if primary_addons { 1 } else { index });
        out.push(ImportedProfile {
            data,
            addon_urls: urls,
            from_backup: false,
        });
    }
    Ok(out)
}

// ---- Stremio -------------------------------------------------------------------

const STREMIO_API: &str = "https://api.strem.io/api";

#[derive(Deserialize)]
struct ApiEnvelope {
    result: Option<Value>,
    error: Option<Value>,
}

async fn stremio_call(http: &reqwest::Client, method: &str, body: Value) -> Result<Value> {
    let url = format!("{STREMIO_API}/{method}");
    let res = http
        .post(&url)
        .json(&body)
        .limited()
        .send()
        .await
        .map_err(|e| Error::http(url.clone(), e))?;
    let status = res.status();
    if status.is_server_error() {
        return Err(Error::Status(url, status.as_u16()));
    }
    let bytes = crate::addon::read_capped(res, &url, crate::addon::MAX_ADDON_BODY).await?;
    // A refusal may come with a 4xx: its reason says more than the number.
    let env: ApiEnvelope = match serde_json::from_slice(&bytes) {
        Ok(env) => env,
        Err(_) if !status.is_success() => return Err(Error::Status(url, status.as_u16())),
        Err(e) => return Err(Error::Parse(url, e)),
    };
    if let Some(err) = env.error {
        let msg = err.get("message").and_then(Value::as_str);
        let msg = msg.unwrap_or("no reason given");
        return Err(Error::Invalid(format!("stremio_refused: {msg}")));
    }
    env.result
        .ok_or_else(|| Error::Invalid(format!("bad_answer: nothing from Stremio for {method}")))
}

/// Log in to a Stremio account and return its session key.
pub async fn stremio_login(http: &reqwest::Client, email: &str, password: &str) -> Result<String> {
    let result = stremio_call(
        http,
        "login",
        serde_json::json!({"type": "Login", "email": email, "password": password, "facebook": false}),
    )
    .await?;
    result
        .get("authKey")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| Error::Invalid("bad_answer: no session key from Stremio".into()))
}

/// Read addons and library (with positions and seen marks) from a Stremio account.
pub async fn read_stremio(http: &reqwest::Client, auth_key: &str) -> Result<ImportedProfile> {
    let addons = stremio_call(
        http,
        "addonCollectionGet",
        serde_json::json!({"type": "AddonCollectionGet", "authKey": auth_key, "update": true}),
    )
    .await?;
    let items = stremio_call(
        http,
        "datastoreGet",
        serde_json::json!({"authKey": auth_key, "collection": "libraryItem", "ids": [], "all": true}),
    )
    .await?;
    Ok(stremio_to_profile(&addons, &items))
}

/// Convert Stremio API payloads; split out so it can be tested without the network.
pub fn stremio_to_profile(addons: &Value, items: &Value) -> ImportedProfile {
    let addon_urls = addons
        .get("addons")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|a| a.get("transportUrl").and_then(Value::as_str))
        // The local streaming server's addon only exists inside Stremio itself.
        .filter(|u| u.starts_with("http") && !u.contains("127.0.0.1") && !u.contains("localhost"))
        .map(str::to_owned)
        .collect();

    let mut data = ProfileData {
        name: "Stremio".into(),
        ..Default::default()
    };
    for it in items.as_array().into_iter().flatten() {
        let (Some(id), Some(kind)) = (s(it, &["_id"]), s(it, &["type"])) else {
            continue;
        };
        let name = s(it, &["name"]).unwrap_or_else(|| id.clone());
        let poster = s(it, &["poster"]);
        // Stremio keeps anything played but never added as `removed + temp`, and shows it in
        // continue watching; an item the user removed on purpose (`removed` alone) it hides.
        let removed = it.get("removed").and_then(Value::as_bool).unwrap_or(false);
        let temp = it.get("temp").and_then(Value::as_bool).unwrap_or(false);
        if !removed && !temp {
            data.library.push(LibraryItem {
                meta_id: id.clone(),
                meta_type: kind.clone(),
                name: name.clone(),
                poster: poster.clone(),
                added_at: s(it, &["_ctime"])
                    .and_then(|t| iso8601_secs(&t))
                    .unwrap_or(0),
            });
        }
        let Some(state) = it.get("state") else {
            continue;
        };
        let last = s(state, &["lastWatched"])
            .and_then(|t| iso8601_secs(&t))
            .unwrap_or(0);
        let offset = n(state, "timeOffset").unwrap_or(0.0);
        let duration = n(state, "duration").unwrap_or(0.0);
        let video = s(state, &["video_id"]).unwrap_or_else(|| id.clone());
        let mut stopped_midway = false;
        if (!removed || temp) && kind != "other" && offset > 0.0 && duration > 0.0 {
            // When an episode ends, Stremio moves on to the next one and writes 1 ms: here that
            // is the queued next episode, at exactly 0 (R-LIB-5).
            let queued = kind != "movie" && offset < 1000.0;
            stopped_midway = offset / duration < FINISHED_AT;
            data.progress.push(Progress {
                video_id: video,
                meta_id: id.clone(),
                meta_type: kind.clone(),
                name: name.clone(),
                poster: poster.clone(),
                background: None,
                position_secs: if queued { 0.0 } else { offset / 1000.0 },
                duration_secs: duration / 1000.0,
                updated_at: last,
                stream: None,
            });
        }
        let flagged = n(state, "flaggedWatched").unwrap_or(0.0) > 0.0;
        let times = n(state, "timesWatched").unwrap_or(0.0) > 0.0;
        if kind == "movie" && (flagged || times) {
            // Stremio counts a film as watched from 70% and keeps its place: that one, or one
            // being watched again, is on its Continue watching. A mark as new as the place would
            // hide it here (R-LIB-6).
            let marked_at = if stopped_midway {
                (last - 1).max(0)
            } else {
                last
            };
            data.watched.push(SeenMark {
                item_id: id.clone(),
                meta_id: id,
                meta_type: kind,
                name,
                marked_at,
            });
        }
    }
    ImportedProfile {
        data,
        addon_urls,
        from_backup: false,
    }
}

/// What an import put in one profile, for the confirmation shown to the person.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MergedPerson {
    pub name: String,
    #[serde(flatten)]
    pub counts: MergeCounts,
}

/// Lands each imported person's history (R-IMP-2): with `separate`, in the profile of the same
/// name (created when missing), else in the active profile (`active`). Returns what landed
/// where and the add-on addresses they used, without repeats.
pub fn merge_people(
    store: &Store,
    active: i64,
    imported: &[ImportedProfile],
    separate: bool,
) -> Result<(Vec<MergedPerson>, Vec<String>)> {
    let mut reports = Vec::new();
    let mut urls: Vec<String> = Vec::new();
    let mut adopted = false;
    // The main profile before the restore. A fresh install has nothing to guard: the backup's
    // order (its main profile first) is restored as it was.
    let main = if store.is_pristine()? {
        None
    } else {
        store.main_profile_id()?
    };
    for person in imported {
        // `own`: the person's own profile, which also takes their avatar, their place in the
        // list and what they chose for themselves (a backup has them); not the active one
        // standing in for them.
        // A person without a name (a damaged or hand-edited file) can't have a profile of
        // their own: their history goes to the active profile, as when profiles are full.
        let (target, own) = if separate && !person.data.name.trim().is_empty() {
            let color = person.data.color.as_deref().unwrap_or(PROFILE_COLOR);
            match store
                .profiles()?
                .into_iter()
                .find(|p| same_profile_name(&p.name, &person.data.name))
            {
                Some(p) => (p.id, true),
                // A fresh install (one profile, nothing watched, listed or saved): adopt the
                // first imported person as the main profile. A profile with a history of
                // its own keeps its name, and the person gets a profile of their own. Only
                // once: the adopted person may have no history either, and the next one
                // would rename them away.
                None if !adopted && store.is_pristine()? => {
                    adopted = true;
                    let avatar = person.data.avatar.clone().or_else(|| {
                        store
                            .profiles()
                            .ok()?
                            .into_iter()
                            .find(|p| p.id == active)
                            .and_then(|p| p.avatar)
                    });
                    store.update_profile(active, &person.data.name, color, avatar.as_deref())?;
                    (active, true)
                }
                None => match store.create_profile(
                    &person.data.name,
                    color,
                    person.data.avatar.as_deref(),
                ) {
                    Ok(p) => (p.id, true),
                    // Over the profile limit: merge the rest into the active profile.
                    Err(Error::Invalid(why)) if why == "profile_limit" => (active, false),
                    Err(e) => return Err(e),
                },
            }
        } else {
            (active, false)
        };
        if own {
            store.restore_profile_look(target, &person.data)?;
            let mut prefs = person.data.prefs.clone();
            // A kids profile's language decides whose country rates its titles: the account's
            // page chooses it (R-PROF-10).
            if store.is_kids(target)? {
                prefs.remove("lang");
            }
            store.save_profile_prefs(target, prefs)?;
        }
        let counts = if person.from_backup {
            store.merge_profile_data(target, &person.data)?
        } else {
            store.import_profile_data(target, &person.data)?
        };
        reports.push(MergedPerson {
            name: person.data.name.clone(),
            counts,
        });
        for u in &person.addon_urls {
            if !urls.contains(u) {
                urls.push(u.clone());
            }
        }
    }
    // Restored places in the list never hand over the main profile (with none recorded, the
    // first one is it): the family lock and the "can't delete" guard stay where they were.
    if let Some(main) = main
        && store.main_profile_id()? != Some(main)
    {
        store.keep_first(main)?;
    }
    Ok((reports, urls))
}

/// A backup file's contents (`json`), refused unless Tutio wrote it: `backup_invalid: …` when
/// it can't be read, `backup_wrong_format` when it is some other file.
pub fn read_backup(json: &str) -> Result<Backup> {
    let backup: Backup =
        serde_json::from_str(json).map_err(|e| Error::Invalid(format!("backup_invalid: {e}")))?;
    if backup.format != BACKUP_FORMAT {
        return Err(Error::Invalid("backup_wrong_format".to_owned()));
    }
    Ok(backup)
}

/// A backup's people, ready for [`merge_people`]. Its add-ons (switched-off ones too: they get
/// their switch and order back afterwards) travel with the first person, so each is installed
/// once.
pub fn backup_people(profiles: Vec<ProfileData>, addons: &[AddonEntry]) -> Vec<ImportedProfile> {
    let urls: Vec<String> = addons.iter().map(|a| a.transport_url.clone()).collect();
    profiles
        .into_iter()
        .enumerate()
        .map(|(i, data)| ImportedProfile {
            data,
            addon_urls: if i == 0 { urls.clone() } else { Vec::new() },
            from_backup: true,
        })
        .collect()
}

/// An imported add-on that couldn't be installed, as the person sees it: its host name only,
/// because add-on addresses often embed personal tokens.
pub fn addon_label(url: &str) -> String {
    url::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_owned))
        .unwrap_or_else(|| "addon".into())
}

/// What an import or a restored backup brought: who it merged into, and the add-ons.
#[derive(Debug, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ImportReport {
    pub profiles: Vec<MergedPerson>,
    pub addons_added: usize,
    /// The add-ons that couldn't be installed, by host only ([`addon_label`]).
    pub addons_failed: Vec<String>,
    /// How many the family lock kept out (R-ADD-4), not counting the ones already here.
    pub addons_locked: usize,
}

/// Merge imported profiles into this device while `active` is in use. With `separate`, each one
/// lands in a Tutio profile of the same name (created when missing); otherwise everything goes
/// to the active profile. Their add-ons are installed unless the family lock keeps the setup as
/// it is (the history still comes in). One that is the same add-on as one here, under another
/// address, takes its place (R-ADD-8); not when this import brings both, and not the other way
/// round: an address that was replaced here stays replaced, whatever the other app still lists.
/// A device with only the stock add-ons takes the other app's order too (a backup's own is
/// applied by [`restore_backup`]). The app reloads its add-on list afterwards.
pub async fn apply_import(
    client: &crate::AddonClient,
    store: &std::sync::Mutex<Store>,
    active: i64,
    imported: Vec<ImportedProfile>,
    separate: bool,
) -> Result<ImportReport> {
    let mut report = ImportReport::default();
    let from_backup = imported.iter().any(|p| p.from_backup);
    let (urls, installed, may_change) = {
        let st = store.lock().unwrap();
        let (people, urls) = merge_people(&st, active, &imported, separate)?;
        report.profiles = people;
        let installed: Vec<String> = st.addons()?.into_iter().map(|a| a.transport_url).collect();
        (urls, installed, st.may_change_addons(active)?)
    };
    let listed: Vec<String> = urls
        .iter()
        .map(|u| crate::addon::normalize_transport_url(u).unwrap_or_else(|_| u.clone()))
        .collect();
    let only_stock = installed
        .iter()
        .all(|u| crate::addon::STOCK_ADDONS.contains(&u.as_str()));
    let mut wanted: Vec<String> = urls
        .into_iter()
        .zip(&listed)
        .filter(|(_, normalized)| !installed.contains(normalized))
        .map(|(url, _)| url)
        .collect();
    // A locked family setup keeps its addons.
    if !may_change {
        report.addons_locked = wanted.len();
        wanted.clear();
    }
    // Each is asked twice: free hosting may be asleep, and the first call wakes it.
    let fetched = futures::future::join_all(wanted.iter().map(|u| async move {
        match client.install(u).await {
            Err(_) => client.install(u).await,
            installed => installed,
        }
    }))
    .await;
    let mut st = store.lock().unwrap();
    let mut added = Vec::new();
    for (url, res) in wanted.iter().zip(fetched) {
        match res {
            Ok(addon) => {
                // Removed here, with another copy of it installed that the other app doesn't
                // know: configured again here since. Its old address (an expired key) would
                // take the new one's place.
                let replaced_here = !from_backup
                    && st.addon_was_removed(&addon.transport_url)?
                    && (st.other_copies(&addon)?.iter()).any(|u| !listed.contains(u));
                if replaced_here {
                    continue;
                }
                st.upsert_addon(&addon)?;
                added.push(addon);
            }
            Err(e) => {
                // `InvalidUrl` repeats the address as given, personal key included.
                let error = match &e {
                    Error::InvalidUrl(_) => "invalid addon URL".to_owned(),
                    e => e.to_string(),
                };
                tracing::warn!(url = %crate::error::redact(url), %error, "imported addon could not be installed");
                report.addons_failed.push(addon_label(url));
            }
        }
    }
    // Once they are all in: two copies of one add-on that came together both stay.
    for addon in &added {
        st.retire_older_copies(addon, &listed)?;
    }
    if only_stock && !from_backup && !added.is_empty() {
        st.reorder_addons(&listed)?;
    }
    report.addons_added = added.len();
    Ok(report)
}

/// A file from before languages and subtitles were each profile's own (`store::prefs`) has them
/// once, for the whole device: each of its people gets them.
fn give_prefs_to_people(backup: &mut Backup) {
    let Some(player) = backup.settings.get_mut(crate::keys::PLAYER) else {
        return;
    };
    let Some((own, device)) = crate::store::split_old_player(player) else {
        return;
    };
    *player = device;
    for person in &mut backup.profiles {
        if person.prefs.is_empty() {
            person.prefs = own.clone();
        }
    }
}

/// The backup's settings, as far as `active` may restore them. Not the mark that a stock add-on
/// was offered when that add-on comes in the same file: if it doesn't install now, the next
/// start offers it again (R-ADD-1).
fn restore_settings(st: &Store, backup: &Backup, active: i64) -> Result<()> {
    let main = st.is_main_profile(active)?;
    for (k, v) in &backup.settings {
        if crate::keys::restored_from_backup(k, main)
            && !crate::store::marks_one_of(k, &backup.addons)
        {
            st.set_setting(k, v)?;
        }
    }
    Ok(())
}

/// Restore a backup file's `json` while `active` is in use (merged, nothing is deleted).
/// Account-wide choices are the main profile's to restore, as when set by hand (the main profile
/// itself and the family lock never come from a backup); every add-on comes back, switched-off
/// ones too, with its switch and place unless the family lock is on. Who may restore at all
/// (`Store::may_manage_device`) is the app's to ask first.
pub async fn restore_backup(
    client: &crate::AddonClient,
    store: &std::sync::Mutex<Store>,
    active: i64,
    json: &str,
) -> Result<ImportReport> {
    let mut backup = read_backup(json)?;
    give_prefs_to_people(&mut backup);
    restore_settings(&store.lock().unwrap(), &backup, active)?;
    let people = backup_people(backup.profiles, &backup.addons);
    let report = apply_import(client, store, active, people, true).await?;
    let mut st = store.lock().unwrap();
    if st.may_change_addons(active)? {
        st.restore_addon_choices(&backup.addons)?;
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn java_escapes_for_emoji_become_one_character() {
        assert_eq!(unescape(r"Ana \uD83C\uDFAC"), "Ana \u{1F3AC}");
        assert_eq!(unescape(r"Jos\u00e9"), "José");
        // A lone half of a pair can't be shown: kept as written, as before.
        assert_eq!(unescape(r"x\uD83Cy"), "xD83Cy");
    }

    /// A file from when the whole device shared one choice of subtitles.
    #[test]
    fn an_older_backup_gives_its_subtitles_to_each_of_its_people() {
        let mut backup = read_backup(
            r##"{"format":"tutio-backup","version":1,"exportedAt":5,"addons":[],
                "profiles":[{"name":"Ana"},{"name":"Leo","prefs":{"subScale":3}}],
                "settings":{"player":"{\"subScale\":2,\"volume\":30}","language":"fr"}}"##,
        )
        .unwrap();
        give_prefs_to_people(&mut backup);
        let prefs = |i: usize| serde_json::to_string(&backup.profiles[i].prefs).unwrap();
        assert_eq!(prefs(0), r#"{"subScale":2}"#);
        assert_eq!(prefs(1), r#"{"subScale":3}"#, "a newer file's own stay");
        assert_eq!(backup.settings["player"], r#"{"volume":30}"#);
        // One that can't be read is restored as it is, as before.
        backup.settings.insert("player".into(), "{".into());
        give_prefs_to_people(&mut backup);
        assert_eq!(backup.settings["player"], "{");
    }

    /// Files written until now carry it: a restore cut short would come back with add-ons missing
    /// and the guide saying it was all done (E-1).
    #[test]
    fn a_backup_never_closes_the_guide() {
        let st = Store::open_in_memory().unwrap();
        let backup = read_backup(
            r##"{"format":"tutio-backup","version":1,"exportedAt":5,"addons":[],"profiles":[],
                "settings":{"welcome_done":"1","home":"{}"}}"##,
        )
        .unwrap();
        restore_settings(&st, &backup, 1).unwrap();
        assert_eq!(st.setting(crate::keys::WELCOME_DONE).unwrap(), None);
        assert_eq!(st.setting("home").unwrap().as_deref(), Some("{}"));
    }

    #[test]
    fn meta_ids_from_video_ids() {
        assert_eq!(meta_id_of("tt1:2:3", "series"), "tt1");
        assert_eq!(meta_id_of("kitsu:44:1:5", "series"), "kitsu:44");
        assert_eq!(meta_id_of("kitsu:1376:12", "series"), "kitsu:1376");
        assert_eq!(meta_id_of("tt0944947:2:5", "series"), "tt0944947");
        assert_eq!(meta_id_of("tmdb:42:1:2", "series"), "tmdb:42");
        assert_eq!(meta_id_of("tmdb:42", "movie"), "tmdb:42");
        assert_eq!(meta_id_of("tt9", "series"), "tt9");
    }

    #[test]
    fn parses_java_properties() {
        let p = parse_properties(
            "#Sat Dec 06\nurl=https\\://x/manifest.json\nname=Opera\\u00E7\\u00E3o\nlong=a\\\n  b\n",
        );
        assert_eq!(p["url"], "https://x/manifest.json");
        assert_eq!(p["name"], "Operação");
        assert_eq!(p["long"], "ab");
    }

    #[test]
    fn reads_a_nuvio_data_folder() {
        let dir = std::env::temp_dir().join(format!("tutio-nuvio-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let w = |name: &str, body: &str| {
            std::fs::write(dir.join(format!("{name}.properties")), body).unwrap();
        };
        w(
            "nuvio_profiles",
            r##"profiles={"profiles"\:[{"profile_index"\:1,"name"\:"Felipe","avatar_color_hex"\:"\#8CB476"},{"profile_index"\:2,"name"\:"Ana","uses_primary_addons"\:true}]}"##,
        );
        w(
            "nuvio_addons",
            r#"installed_addon_urls_1=["https\://a/manifest.json","https\://b/manifest.json"]
addon_enabled_states_1={"https\://a/manifest.json"\:true,"https\://b/manifest.json"\:false}"#,
        );
        w(
            "nuvio_watch_progress",
            r#"watch_progress_1={"entries"\:[{"parentMetaId"\:"tt4158110","parentMetaType"\:"series","videoId"\:"tt4158110\:1\:1","title"\:"Mr. Robot","lastPositionMs"\:28987,"durationMs"\:3895766,"lastUpdatedEpochMs"\:1795855618151,"isCompleted"\:false},{"parentMetaId"\:"tt1","parentMetaType"\:"movie","videoId"\:"tt1","title"\:"Done","lastPositionMs"\:100,"durationMs"\:100,"isCompleted"\:true}]}"#,
        );
        w(
            "nuvio_watched",
            r#"watched_1={"items"\:[{"id"\:"tt1469304","type"\:"movie","name"\:"Baywatch","markedAtEpochMs"\:1796437808876}]}"#,
        );
        let got = read_nuvio(&dir).unwrap();
        std::fs::remove_dir_all(&dir).ok();

        assert_eq!(got.len(), 2);
        let felipe = &got[0];
        assert_eq!(felipe.data.name, "Felipe");
        assert_eq!(felipe.data.color.as_deref(), Some("#8CB476"));
        assert_eq!(felipe.addon_urls, ["https://a/manifest.json"]);
        assert_eq!(felipe.data.progress.len(), 2);
        let robot = &felipe.data.progress[0];
        assert_eq!(robot.video_id, "tt4158110:1:1");
        assert!((robot.position_secs - 28.987).abs() < 1e-6);
        assert_eq!(robot.updated_at, 1_795_855_618);
        assert_eq!(
            felipe.data.watched.len(),
            2,
            "completed entry + explicit mark"
        );
        // Ana shares the primary profile's addons.
        assert_eq!(got[1].addon_urls, ["https://a/manifest.json"]);
    }

    /// Nuvio's library file, read under the other names its fields have had. With no profiles
    /// file everything belongs to one person called "Nuvio" (profile 1).
    #[test]
    fn reads_a_nuvio_library_without_a_profiles_file() {
        let dir = std::env::temp_dir().join(format!("tutio-nuvio-lib-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let w = |name: &str, body: &str| {
            std::fs::write(dir.join(format!("{name}.properties")), body).unwrap();
        };
        w(
            "nuvio_addons",
            r#"installed_addon_urls_1=["https\://a/manifest.json"]"#,
        );
        w(
            "nuvio_library",
            r#"library_1={"items"\:[{"id"\:"tt1","type"\:"series","name"\:"One","poster"\:"https\://p/1.jpg","addedAtEpochMs"\:1796437808876},{"metaId"\:"tt2","contentType"\:"movie","title"\:"Two","posterUrl"\:"https\://p/2.jpg"},{"contentId"\:"tt3"},{"name"\:"no id"}]}"#,
        );
        w(
            "nuvio_watched",
            r#"watched_1={"items"\:[{"id"\:"tt5\:1\:2","type"\:"series"},{"name"\:"no id"}]}"#,
        );
        let got = read_nuvio(&dir).unwrap();
        std::fs::remove_dir_all(&dir).ok();

        assert_eq!(got.len(), 1);
        let only = &got[0];
        assert_eq!(only.data.name, "Nuvio");
        assert_eq!(only.data.color, None);
        assert_eq!(only.addon_urls, ["https://a/manifest.json"]);
        let item = |id: &str, kind: &str, name: &str, poster: Option<&str>, added_at| LibraryItem {
            meta_id: id.into(),
            meta_type: kind.into(),
            name: name.into(),
            poster: poster.map(str::to_owned),
            added_at,
        };
        assert_eq!(
            only.data.library,
            [
                item(
                    "tt1",
                    "series",
                    "One",
                    Some("https://p/1.jpg"),
                    1_796_437_808
                ),
                item("tt2", "movie", "Two", Some("https://p/2.jpg"), 0),
                // Nothing but an id: a movie named by it.
                item("tt3", "movie", "tt3", None, 0),
            ]
        );
        assert_eq!(
            only.data.watched,
            [SeenMark {
                item_id: "tt5:1:2".into(),
                meta_id: "tt5".into(),
                meta_type: "series".into(),
                name: "tt5:1:2".into(),
                marked_at: 0,
            }]
        );
        assert!(only.data.progress.is_empty());
    }

    #[test]
    fn a_folder_without_nuvio_files_is_refused() {
        let dir = std::env::temp_dir().join(format!("tutio-nuvio-none-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let got = read_nuvio(&dir);
        std::fs::remove_dir_all(&dir).ok();
        let message = got.unwrap_err().to_string();
        assert!(message.starts_with("nuvio_not_found: "), "{message}");
    }

    #[test]
    fn converts_stremio_payloads() {
        let addons = serde_json::json!({"addons": [
            {"transportUrl": "https://v3-cinemeta.strem.io/manifest.json"},
            {"transportUrl": "http://127.0.0.1:11470/local-addon/manifest.json"}
        ]});
        let items = serde_json::json!([
            {"_id": "tt1", "type": "movie", "name": "One", "removed": false, "temp": false,
             "_ctime": "2024-01-02T03:04:05.000Z",
             "state": {"timeOffset": 600000, "duration": 6000000, "video_id": "tt1",
                       "lastWatched": "2024-02-01T00:00:00.000Z", "flaggedWatched": 0, "timesWatched": 0}},
            {"_id": "tt2", "type": "series", "name": "Two", "removed": true, "temp": false,
             "state": {"timeOffset": 1000, "duration": 2000, "video_id": "tt2:1:4"}},
            {"_id": "tt3", "type": "movie", "name": "Three", "removed": true, "temp": false,
             "state": {"timesWatched": 2}},
            {"_id": "tt4", "type": "series", "name": "Temp", "removed": true, "temp": true,
             "state": {"timeOffset": 3000, "duration": 9000, "video_id": "tt4:2:5", "timesWatched": 0}},
            {"_id": "tt5", "type": "movie", "name": "Played", "removed": true, "temp": true,
             "state": {"timesWatched": 1}}
        ]);
        let p = stremio_to_profile(&addons, &items);
        assert_eq!(p.addon_urls, ["https://v3-cinemeta.strem.io/manifest.json"]);
        // Only tt1 is really in the library: tt2/tt3 were removed, tt4/tt5 only played.
        assert_eq!(p.data.library.len(), 1);
        assert_eq!(p.data.library[0].added_at, 1_704_164_645);
        // tt2 was removed on purpose (Stremio hides it); tt4 was played but never added.
        let ids: Vec<_> = p
            .data
            .progress
            .iter()
            .map(|x| x.video_id.as_str())
            .collect();
        assert_eq!(ids, ["tt1", "tt4:2:5"]);
        assert_eq!(p.data.progress[0].updated_at, 1_706_745_600);
        // Watched marks hold whether the item stayed in the library or not.
        let seen: Vec<_> = p.data.watched.iter().map(|w| w.item_id.as_str()).collect();
        assert_eq!(seen, ["tt3", "tt5"]);
    }

    fn merged(items: serde_json::Value) -> Store {
        let store = Store::open_in_memory().unwrap();
        let person = stremio_to_profile(&serde_json::json!({}), &items);
        merge_people(&store, 1, &[person], false).unwrap();
        store
    }

    /// Between two episodes Stremio already points at the next one, 1 ms in: here it waits in
    /// Continue watching as the next episode, not as one begun (R-LIB-5).
    #[test]
    fn stremios_next_episode_arrives_queued() {
        let store = merged(serde_json::json!([
            {"_id": "tt1", "type": "series", "name": "One", "removed": false, "temp": false,
             "state": {"timeOffset": 1, "duration": 2_700_000, "video_id": "tt1:1:5",
                       "lastWatched": "2026-02-01T00:00:00.000Z"}},
            {"_id": "tt2", "type": "series", "name": "Two", "removed": false, "temp": false,
             "state": {"timeOffset": 1000, "duration": 2_700_000, "video_id": "tt2:1:5",
                       "lastWatched": "2026-01-01T00:00:00.000Z"}},
        ]));
        let row: Vec<_> = store
            .continue_watching(1, 5)
            .unwrap()
            .into_iter()
            .map(|p| (p.video_id, p.position_secs))
            .collect();
        assert_eq!(row, [("tt1:1:5".into(), 0.0), ("tt2:1:5".into(), 1.0)]);
    }

    /// Stremio counts a film as watched from 70% and keeps its place until 90%: stopped in
    /// between, or halfway through a second time, it is on its Continue watching, and here too.
    #[test]
    fn a_film_seen_and_stopped_midway_is_on_the_row() {
        let film = |id: &str, offset: u32| {
            serde_json::json!({
                "_id": id, "type": "movie", "name": id, "removed": false, "temp": false,
                "state": {"timeOffset": offset, "duration": 100_000, "video_id": id,
                          "timesWatched": 1, "lastWatched": "2026-02-01T00:00:00.000Z"}
            })
        };
        let store = merged(serde_json::json!([
            film("tt75", 75_000),
            film("tt95", 95_000),
            film("tt0", 0)
        ]));
        let row = store.continue_watching(1, 5).unwrap();
        let row: Vec<&str> = row.iter().map(|p| p.video_id.as_str()).collect();
        assert_eq!(row, ["tt75"]);
        for id in ["tt75", "tt95", "tt0"] {
            assert!(store.is_seen(1, id).unwrap(), "{id}");
        }
    }

    fn person(name: &str, listed: &[&str]) -> ImportedProfile {
        ImportedProfile {
            data: ProfileData {
                name: name.into(),
                library: listed
                    .iter()
                    .map(|id| LibraryItem {
                        meta_id: (*id).into(),
                        meta_type: "movie".into(),
                        name: (*id).into(),
                        poster: None,
                        added_at: 1,
                    })
                    .collect(),
                ..Default::default()
            },
            ..Default::default()
        }
    }

    /// Restoring a family on a fresh install: the first person takes the device's empty
    /// profile, every other one gets their own. A first person with no history once left the
    /// device "fresh", so the second renamed that same profile and the first one was lost.
    #[test]
    fn restoring_on_a_fresh_install_keeps_every_person() {
        let store = Store::open_in_memory().unwrap();
        let active = store.profiles().unwrap()[0].id;
        let people = [
            person("Ana", &[]),
            person("Bia", &["tt1"]),
            person("Caio", &[]),
        ];
        let (reports, _) = merge_people(&store, active, &people, true).unwrap();
        assert_eq!(reports.len(), 3);
        let profiles = store.profiles().unwrap();
        let mut names: Vec<_> = profiles.iter().map(|p| p.name.as_str()).collect();
        names.sort_unstable();
        assert_eq!(names, ["Ana", "Bia", "Caio"]);
        let ana = profiles.iter().find(|p| p.name == "Ana").unwrap();
        assert_eq!(ana.id, active, "the first person took the device's profile");
        let bia = profiles.iter().find(|p| p.name == "Bia").unwrap();
        assert_eq!(store.library(bia.id).unwrap().len(), 1);
    }

    /// A restore brings back history, not the country a kids profile's titles are rated by.
    #[test]
    fn a_restore_leaves_a_kids_profiles_language_alone() {
        let store = Store::open_in_memory().unwrap();
        let bia = store.create_profile("Bia", PROFILE_COLOR, None).unwrap().id;
        store.set_account_kids(bia, true).unwrap();
        let lang = |lang: &str| serde_json::Map::from_iter([("lang".into(), lang.into())]);
        store.save_profile_prefs(bia, lang("pt-BR")).unwrap();
        let mut old = person("Bia", &[]);
        old.data.prefs = lang("en");
        old.data.prefs.insert("playNext".into(), false.into());
        let active = store.profiles().unwrap()[0].id;
        merge_people(&store, active, &[old], true).unwrap();
        let prefs = store.profile_prefs(bia).unwrap();
        assert_eq!(prefs["lang"], "pt-BR");
        assert_eq!(prefs["playNext"], false, "the rest comes back");
    }

    /// A restore never changes which profile is the main one. With no main profile recorded
    /// (a device that never signed in), the main one is the first in the list; restored places
    /// in the list once moved it, and with it the family lock and the "can't delete" guard: a
    /// child's profile could make itself the main one by importing a backup.
    #[test]
    fn a_restore_never_changes_the_main_profile() {
        let store = Store::open_in_memory().unwrap();
        let ana = store.profiles().unwrap()[0].id;
        store
            .add_to_library(ana, "tt0", "movie", "Mine", None)
            .unwrap();
        let bia = store.create_profile("Bia", "#8CA0C8", None).unwrap().id;
        assert_eq!(store.main_profile_id().unwrap(), Some(ana));
        let mut first = person("Bia", &["tt1"]);
        first.data.position = Some(0);
        let mut later = person(&store.profiles().unwrap()[0].name, &[]);
        later.data.position = Some(5);
        merge_people(&store, bia, &[first, later], true).unwrap();
        assert_eq!(store.main_profile_id().unwrap(), Some(ana));
        // Bia keeps her history and the rest of the restored order.
        assert_eq!(store.library(bia).unwrap().len(), 1);
    }

    /// On a fresh install the backup's order comes back as it was, its main profile first.
    #[test]
    fn a_fresh_install_takes_the_backups_order() {
        let store = Store::open_in_memory().unwrap();
        let active = store.profiles().unwrap()[0].id;
        let mut bia = person("Bia", &["tt1"]);
        bia.data.position = Some(1);
        let mut ana = person("Ana", &["tt2"]);
        ana.data.position = Some(0);
        merge_people(&store, active, &[bia, ana], true).unwrap();
        let main = store.main_profile_id().unwrap().unwrap();
        let profiles = store.profiles().unwrap();
        let main = profiles.iter().find(|p| p.id == main).unwrap();
        assert_eq!(main.name, "Ana");
    }

    /// Past the profile limit, or without a name, a person lands in the active profile; any
    /// other failure to create their profile (the database) is an error, not a silent merge.
    #[test]
    fn only_the_profile_limit_merges_into_the_active_profile() {
        let store = Store::open_in_memory().unwrap();
        let active = store.profiles().unwrap()[0].id;
        store
            .add_to_library(active, "tt0", "movie", "Mine", None)
            .unwrap();
        let people: Vec<_> = (0..8).map(|i| person(&format!("p{i}"), &["tt9"])).collect();
        let (reports, _) = merge_people(&store, active, &people, true).unwrap();
        assert_eq!(reports.len(), 8);
        assert_eq!(store.profiles().unwrap().len(), crate::store::MAX_PROFILES);
        assert!(
            store
                .library(active)
                .unwrap()
                .iter()
                .any(|i| i.meta_id == "tt9")
        );
        // A person without a name lands in the active profile too, and the rest still lands.
        let store = Store::open_in_memory().unwrap();
        store
            .add_to_library(active, "tt0", "movie", "Mine", None)
            .unwrap();
        let mut people = [person("   ", &["tt5"]), person("Dani", &["tt6"])];
        for (p, lang) in people.iter_mut().zip(["de", "fr"]) {
            p.data.prefs.insert("lang".into(), lang.into());
        }
        let (reports, _) = merge_people(&store, active, &people, true).unwrap();
        assert_eq!(reports.len(), 2);
        // Their history only: what somebody else chose never becomes the active person's.
        assert_eq!(store.language(active).unwrap(), None);
        let dani = store.profiles().unwrap().pop().unwrap();
        assert_eq!(store.language(dani.id).unwrap().as_deref(), Some("fr"));
        assert!(
            store
                .library(active)
                .unwrap()
                .iter()
                .any(|i| i.meta_id == "tt5")
        );
        assert_eq!(store.profiles().unwrap().len(), 2);
    }

    /// Everything goes to the active profile without `separate`, and each add-on address
    /// comes back once.
    #[test]
    fn without_separate_everyone_lands_in_the_active_profile() {
        let store = Store::open_in_memory().unwrap();
        let active = store.profiles().unwrap()[0].id;
        let mut a = person("Ana", &["tt1"]);
        a.addon_urls = vec![
            "https://x/manifest.json".into(),
            "https://y/manifest.json".into(),
        ];
        let mut b = person("Bia", &["tt2"]);
        b.addon_urls = vec!["https://y/manifest.json".into()];
        let (reports, urls) = merge_people(&store, active, &[a, b], false).unwrap();
        assert_eq!(reports.iter().map(|r| r.counts.library).sum::<usize>(), 2);
        assert_eq!(store.profiles().unwrap().len(), 1);
        assert_eq!(store.library(active).unwrap().len(), 2);
        assert_eq!(urls, ["https://x/manifest.json", "https://y/manifest.json"]);
        // The report reads as the confirmation screen expects it.
        assert_eq!(
            serde_json::to_value(&reports[0]).unwrap(),
            serde_json::json!({
                "name": "Ana", "library": 1, "progress": 0, "watched": 0,
                "lists": 0, "listsLeftOut": 0,
            })
        );
    }

    #[test]
    fn only_tutio_backups_are_read_and_their_addons_go_with_the_first_person() {
        assert!(matches!(
            read_backup("{"),
            Err(Error::Invalid(e)) if e.starts_with("backup_invalid: ")
        ));
        let other = serde_json::json!({
            "format": "other", "version": 1, "exportedAt": 1, "addons": [], "profiles": []
        });
        assert!(matches!(
            read_backup(&other.to_string()),
            Err(Error::Invalid(e)) if e == "backup_wrong_format"
        ));
        let store = Store::open_in_memory().unwrap();
        store.add_to_library(1, "tt1", "movie", "x", None).unwrap();
        let mut backup =
            read_backup(&serde_json::to_string(&store.export().unwrap()).unwrap()).unwrap();
        backup.profiles.push(ProfileData {
            name: "Bia".into(),
            ..Default::default()
        });
        let entries = [
            AddonEntry {
                transport_url: "https://a/manifest.json".into(),
                enabled: true,
            },
            AddonEntry {
                transport_url: "https://b/manifest.json".into(),
                enabled: false,
            },
        ];
        let people = backup_people(backup.profiles, &entries);
        assert_eq!(people.len(), 2);
        assert_eq!(
            people[0].addon_urls,
            ["https://a/manifest.json", "https://b/manifest.json"]
        );
        assert!(people[1].addon_urls.is_empty());
    }

    /// A stock add-on in the backup may not install (no internet yet): it is offered again at the
    /// next start. One the person had removed or switched off stays as they left it.
    #[test]
    fn a_restore_doesnt_give_up_on_a_stock_addon_it_couldnt_install() {
        use crate::{CINEMETA_URL, OPENSUBTITLES_URL};
        let restored = |addons: &[(&str, bool)]| {
            let st = Store::open_in_memory().unwrap();
            let backup = Backup {
                addons: (addons.iter())
                    .map(|&(url, enabled)| AddonEntry {
                        transport_url: url.into(),
                        enabled,
                    })
                    .collect(),
                settings: [
                    crate::keys::DEFAULTS_CINEMETA,
                    crate::keys::DEFAULTS_OPENSUBTITLES,
                ]
                .map(|k| (k.to_owned(), "1".to_owned()))
                .into(),
                ..Default::default()
            };
            restore_settings(&st, &backup, 1).unwrap();
            st.pending_default_addons(&[])
        };
        let other = ("https://a/manifest.json", true);
        assert_eq!(restored(&[(CINEMETA_URL, true), other]), [CINEMETA_URL]);
        assert_eq!(
            restored(&[(CINEMETA_URL, true), (OPENSUBTITLES_URL, true)]),
            [CINEMETA_URL, OPENSUBTITLES_URL]
        );
        assert!(restored(&[(OPENSUBTITLES_URL, false), other]).is_empty());
    }

    /// The family lock keeps the add-ons as they are: the report says how many it left out.
    #[tokio::test]
    async fn what_the_lock_keeps_out_is_counted() {
        let st = Store::open_in_memory().unwrap();
        let other = st.create_profile("Bia", "#fff", None).unwrap().id;
        st.set_setting(crate::keys::SYNC_SESSION, "{}").unwrap();
        st.set_setting(crate::keys::FAMILY_LOCK, "1").unwrap();
        st.upsert_addon(&crate::Addon {
            transport_url: "https://here.example/manifest.json".into(),
            manifest: serde_json::from_value(serde_json::json!({"id": "here", "name": "Here"}))
                .unwrap(),
            enabled: true,
        })
        .unwrap();
        let store = std::sync::Mutex::new(st);
        let person = ImportedProfile {
            addon_urls: ["here", "a", "b"]
                .map(|at| format!("https://{at}.example/manifest.json"))
                .into(),
            ..Default::default()
        };
        let client = crate::AddonClient::default();
        let report = apply_import(&client, &store, other, vec![person], false)
            .await
            .unwrap();
        assert_eq!(report.addons_locked, 2);
        assert_eq!((report.addons_added, report.addons_failed.len()), (0, 0));
        assert_eq!(store.lock().unwrap().addons().unwrap().len(), 1);
    }

    /// An add-on for each path under `/addon/`, whose manifest id is the path's first letter:
    /// `/addon/t1` and `/addon/t2` are two copies of `t`, set up apart.
    async fn addon_server() -> wiremock::MockServer {
        use wiremock::{Mock, MockServer, Request, ResponseTemplate, matchers::path_regex};
        let server = MockServer::start().await;
        Mock::given(path_regex("^/addon/"))
            .respond_with(|req: &Request| {
                let name = req.url.path_segments().unwrap().nth(1).unwrap().to_owned();
                ResponseTemplate::new(200).set_body_json(serde_json::json!({
                    "id": name[..1], "name": name, "resources": ["stream"], "types": ["movie"]
                }))
            })
            .mount(&server)
            .await;
        server
    }

    struct Addons {
        server: wiremock::MockServer,
        client: crate::AddonClient,
        store: std::sync::Mutex<Store>,
    }

    impl Addons {
        async fn new() -> Self {
            Self {
                server: addon_server().await,
                client: crate::AddonClient::default(),
                store: std::sync::Mutex::new(Store::open_in_memory().unwrap()),
            }
        }

        fn url(&self, name: &str) -> String {
            if name.starts_with("http") {
                return name.to_owned();
            }
            format!("{}/addon/{name}/manifest.json", self.server.uri())
        }

        /// As the Install button does.
        async fn install(&self, name: &str) {
            let addon = self.client.install(&self.url(name)).await.unwrap();
            let st = self.store.lock().unwrap();
            if st.install_addon(&addon).unwrap() {
                st.retire_older_copies(&addon, &[]).unwrap();
            }
        }

        async fn import(&self, names: &[&str]) -> ImportReport {
            let person = ImportedProfile {
                addon_urls: names.iter().map(|n| self.url(n)).collect(),
                ..Default::default()
            };
            apply_import(&self.client, &self.store, 1, vec![person], false)
                .await
                .unwrap()
        }

        async fn restore(&self, names: &[&str]) -> ImportReport {
            let backup = Backup {
                format: BACKUP_FORMAT.into(),
                version: 1,
                addons: (names.iter())
                    .map(|n| AddonEntry {
                        transport_url: self.url(n),
                        enabled: true,
                    })
                    .collect(),
                // The add-ons travel with the first person.
                profiles: vec![person("Ana", &[]).data],
                ..Default::default()
            };
            let json = serde_json::to_string(&backup).unwrap();
            restore_backup(&self.client, &self.store, 1, &json)
                .await
                .unwrap()
        }

        /// The installed ones, in order, by the name in their address.
        fn here(&self) -> Vec<String> {
            let addons = self.store.lock().unwrap().addons().unwrap();
            addons.into_iter().map(|a| a.manifest.name).collect()
        }
    }

    /// One add-on set up twice (two debrid services) is two in Stremio, which goes by the
    /// address: both come, from an import or a backup, and stay however often it is repeated.
    #[tokio::test]
    async fn two_copies_of_one_addon_come_together() {
        let a = Addons::new().await;
        assert_eq!(a.import(&["t1", "x1", "t2"]).await.addons_added, 3);
        assert_eq!(a.here(), ["t1", "x1", "t2"]);
        assert_eq!(a.import(&["t1", "x1", "t2"]).await.addons_added, 0);
        assert_eq!(a.here(), ["t1", "x1", "t2"]);
        // An earlier version kept only the last of them: the other still comes.
        a.store.lock().unwrap().remove_addon(&a.url("t1")).unwrap();
        assert_eq!(a.import(&["t1", "x1", "t2"]).await.addons_added, 1);
        assert_eq!(a.here(), ["x1", "t2", "t1"]);

        let a = Addons::new().await;
        assert_eq!(a.restore(&["t1", "t2"]).await.addons_added, 2);
        assert_eq!(a.here(), ["t1", "t2"]);
        // A third, set up by hand here, isn't lost to them either.
        let a = Addons::new().await;
        a.install("t3").await;
        a.import(&["t1", "t2"]).await;
        assert_eq!(a.here(), ["t3", "t1", "t2"]);
    }

    /// The person changed the add-on's key here; the other app still lists the old address.
    /// A backup is asked for on purpose, so it does put its own back.
    #[tokio::test]
    async fn an_import_never_brings_back_an_address_replaced_here() {
        let a = Addons::new().await;
        a.import(&["t1"]).await;
        a.install("t2").await;
        assert_eq!(a.here(), ["t2"]);
        let report = a.import(&["t1"]).await;
        assert_eq!((report.addons_added, report.addons_failed.len()), (0, 0));
        assert_eq!(a.here(), ["t2"]);
        assert!(
            !(a.store.lock().unwrap())
                .addon_was_removed(&a.url("t2"))
                .unwrap()
        );
        a.restore(&["t1"]).await;
        assert_eq!(a.here(), ["t1"]);
        // Only removed, with no other copy here: it comes back, as ever.
        a.store.lock().unwrap().remove_addon(&a.url("t1")).unwrap();
        assert_eq!(a.import(&["t1"]).await.addons_added, 1);
    }

    /// The order says who fills a title's page (R-ADD-3): the first import brings the other
    /// app's, and no later one touches what was chosen here.
    #[tokio::test]
    async fn the_first_import_brings_the_other_apps_order() {
        use crate::{CINEMETA_URL, OPENSUBTITLES_URL};
        let fresh = async || {
            let a = Addons::new().await;
            for (url, name) in [(CINEMETA_URL, "cinemeta"), (OPENSUBTITLES_URL, "subs")] {
                let manifest = serde_json::json!({"id": name, "name": name});
                let addon = crate::Addon {
                    transport_url: url.into(),
                    manifest: serde_json::from_value(manifest).unwrap(),
                    enabled: true,
                };
                let st = a.store.lock().unwrap();
                st.upsert_addon(&addon).unwrap();
                st.settle_default_addon(url).unwrap();
            }
            a
        };
        let a = fresh().await;
        a.store
            .lock()
            .unwrap()
            .set_addon_enabled(OPENSUBTITLES_URL, false)
            .unwrap();
        a.import(&["m1", CINEMETA_URL, OPENSUBTITLES_URL, "t1"])
            .await;
        assert_eq!(a.here(), ["m1", "cinemeta", "subs", "t1"]);
        let addons = a.store.lock().unwrap().addons().unwrap();
        assert!(!addons[2].enabled, "one switched off here stays off");
        // Moved by hand, then imported again with one more.
        let order = [&a.url("t1"), &a.url("m1")].map(|u| u.clone());
        a.store.lock().unwrap().reorder_addons(&order).unwrap();
        a.import(&["x1", "m1", CINEMETA_URL, OPENSUBTITLES_URL, "t1"])
            .await;
        assert_eq!(a.here(), ["t1", "m1", "cinemeta", "subs", "x1"]);

        // Cinemeta was removed there: it doesn't fill the pages here.
        let a = fresh().await;
        a.import(&["m1", "t1"]).await;
        assert_eq!(a.here(), ["m1", "t1", "cinemeta", "subs"]);
    }

    /// Free hosting that was asleep: the first call wakes it, the second is answered.
    #[tokio::test]
    async fn an_addon_that_doesnt_answer_at_first_is_asked_again() {
        use wiremock::matchers::path;
        use wiremock::{Mock, MockServer, ResponseTemplate};
        let server = MockServer::start().await;
        Mock::given(path("/a/manifest.json"))
            .respond_with(ResponseTemplate::new(503))
            .up_to_n_times(1)
            .mount(&server)
            .await;
        Mock::given(path("/a/manifest.json"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "id": "a", "name": "A", "resources": ["stream"], "types": ["movie"]
            })))
            .mount(&server)
            .await;
        let store = std::sync::Mutex::new(Store::open_in_memory().unwrap());
        let person = ImportedProfile {
            addon_urls: ["a", "gone"]
                .map(|at| format!("{}/{at}/manifest.json", server.uri()))
                .into(),
            ..Default::default()
        };
        let client = crate::AddonClient::default();
        let report = apply_import(&client, &store, 1, vec![person], false)
            .await
            .unwrap();
        assert_eq!(report.addons_added, 1);
        assert_eq!(report.addons_failed, ["127.0.0.1"]);
        assert_eq!(server.received_requests().await.unwrap().len(), 4);
    }

    /// Imports name add-ons by host only: their addresses often carry personal tokens.
    #[test]
    fn addons_are_named_by_host_only() {
        assert_eq!(
            addon_label("https://addon.example/debrid=KEY/manifest.json"),
            "addon.example"
        );
        assert_eq!(addon_label("http://127.0.0.1:7000/x"), "127.0.0.1");
        assert_eq!(addon_label("not a url"), "addon");
    }
}
