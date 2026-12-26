//! TMDB as the apps ask it: a few requests at once, a rest after failures in a row, TMDB's id
//! for a title (known, or looked up once and remembered), and the answers built on it, each
//! cached in the store: titles and art in the app's language, trailers, who is in a title, a
//! person's page, and the ratings a kids profile is filtered by (R-PROF-10). Every app
//! (`tutio-shell`, `tutio-web`) keeps one [`TmdbService`] and calls these; the rules are here
//! once.
//!
//! The interface asks in batches for the cards it shows and lays the answers over the add-on's
//! data when drawing: what is stored and synced (library, progress, seen marks) keeps the
//! add-on's own names, so another device in another language never gets these. Answers are
//! cached by TMDB's own id (`tmdb2|pt-BR|movie|771`), never by the add-on's: an add-on that
//! sends a wrong TMDB id for an IMDb id only mislabels its own card.

mod gate;
mod saga;

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::Duration;

use futures::StreamExt;
use gate::Gate;
use serde::{Deserialize, Serialize};

use crate::kids::{self, Ratings};
use crate::relevance::Known;
use crate::rt::{self, Instant};
use crate::store::Store;
use crate::tmdb::{
    self, CastMember, CastOf, CreditCandidate, EpisodeRef, Lang, Listed, Localized, Mix, Person,
    PersonCredit, Renown, SeasonCast, TitleCast, Tmdb, Trailers,
};
use crate::{Error, keys};

/// Requests to TMDB at once, across every batch.
pub const PARALLEL: usize = 6;
/// Failures in a row after which TMDB rests (offline, the token revoked): every card would
/// otherwise wait on its own timeout.
pub const GIVE_UP_AFTER: u32 = 4;
/// How long TMDB isn't asked after giving up (it refuses, or lets requests run out of time).
/// Then one more failure is enough to rest again, so a revoked token costs a few requests every
/// few minutes, and only while cards ask.
const REST: Duration = Duration::from_secs(5 * 60);
/// The rest when requests failed at once without reaching TMDB: no internet, often just for the
/// moment Wi-Fi takes to connect. Trying again costs nothing then. Also when a kids profile's list
/// got no answer in its time ([`KIDS_DEADLINE`]).
const OFFLINE_REST: Duration = Duration::from_secs(20);
/// How long "TMDB doesn't know this IMDb id" is believed: new releases get their IMDb link on
/// TMDB days after they show up in catalogs.
pub const UNKNOWN_MAX_AGE: i64 = 2 * 24 * 3600;
/// Localized answers and ratings are kept a month (the cache's own limit): they rarely change.
const MAX_AGE: i64 = 30 * 24 * 3600;
/// A localized answer without a poster or a synopsis is believed for a week, and one without a
/// title either for two days: a new release gets its translation while it is in every "New" row.
const PARTIAL_MAX_AGE: i64 = 7 * 24 * 3600;
const UNTRANSLATED_MAX_AGE: i64 = 2 * 24 * 3600;
/// How long an answer kept longer than that waits for the newer one: the cards hold their art a
/// little longer (`HOLD_MS`, packages/ui/src/lib/localize.svelte.ts).
const OLD_ANSWER_WAIT: Duration = Duration::from_millis(800);
/// Trailers are kept a week: new ones (a dubbed one, the final trailer) arrive around a premiere.
const TRAILERS_MAX_AGE: i64 = 7 * 24 * 3600;
/// "TMDB has no rating for it" is believed for two days: new releases get theirs later.
const UNRATED_MAX_AGE: i64 = 2 * 24 * 3600;
/// A person's page is kept a week (a new role shows up within that).
const PERSON_MAX_AGE: i64 = 7 * 24 * 3600;
/// Who a name is on a title is kept a month.
const NAME_MAX_AGE: i64 = 30 * 24 * 3600;
/// "Nobody is listed yet" (a title's cast, an episode's guests) is believed for two days: they
/// are filled in around the premiere.
const NO_CAST_MAX_AGE: i64 = 2 * 24 * 3600;
/// How long a batch of titles waits for the ratings a kids profile needs. What isn't known by
/// then is hidden this time and asked again next time (finished lookups keep their answers).
const KIDS_DEADLINE: Duration = Duration::from_secs(4);
/// How long a search waits to hear how well known its titles are: the results are already
/// there, so past this they show in the order the names and the add-ons give.
const RENOWN_DEADLINE: Duration = Duration::from_millis(700);
/// How well known a title is changes within days around a premiere.
const RENOWN_MAX_AGE: i64 = 2 * 24 * 3600;

/// A title as the interface knows it, for asking TMDB about it.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TitleRef {
    pub kind: String,
    pub id: String,
    /// TMDB's id when the add-on sent it (Cinemeta's `moviedb_id`).
    #[serde(default)]
    pub tmdb_id: Option<String>,
}

impl TitleRef {
    pub fn new(kind: &str, id: &str, tmdb_id: Option<&str>) -> Self {
        Self {
            kind: kind.to_owned(),
            id: id.to_owned(),
            tmdb_id: tmdb_id.map(str::to_owned),
        }
    }
}

/// Whether TMDB is being asked: failures in a row past [`GIVE_UP_AFTER`] make it rest for a
/// while, a success forgets them.
#[derive(Debug, Default)]
pub struct Breaker {
    failures: u32,
    resting_until: Option<Instant>,
}

impl Breaker {
    pub fn allows(&self, now: Instant) -> bool {
        self.resting_until.is_none_or(|until| now >= until)
    }

    pub fn succeeded(&mut self) {
        *self = Self::default();
    }

    /// Counts a failure, which makes it `rest` once there are too many; true when this one makes
    /// it give up after asking normally (to log once, not for every request that was already out).
    pub fn failed(&mut self, now: Instant, rest: Duration) -> bool {
        self.failures += 1;
        if self.failures < GIVE_UP_AFTER {
            return false;
        }
        let was_asking = self.resting_until.is_none();
        // A request that was still out never cuts a longer rest short.
        self.resting_until = self.resting_until.max(Some(now + rest));
        // After the rest, the first failure sends it back to rest.
        self.failures = GIVE_UP_AFTER - 1;
        was_asking
    }

    #[cfg(test)]
    fn failures(&self) -> u32 {
        self.failures
    }
}

/// How long to rest after `e`. Running out of time isn't being offline: a network that blocks
/// TMDB would make every screen wait again and again.
fn rest_after(e: &Error) -> Duration {
    match e {
        Error::Http(_, e) if !e.is_timeout() => OFFLINE_REST,
        _ => REST,
    }
}

/// Why a kids profile can be shown nothing: its titles' ratings come from TMDB.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum KidsBlock {
    /// This build has no TMDB access.
    NoTmdb,
    /// "Titles and posters in your language" is off.
    Off,
    /// TMDB doesn't answer for now.
    Resting,
}

/// Whether the profile in use is a kids profile, and when it is, why nothing can be shown (the
/// interface explains it).
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct KidsStatus {
    pub kids: bool,
    pub blocked: Option<KidsBlock>,
}

/// TMDB for one app: the client (`None` when the build has no token), the gate and the breaker.
pub struct TmdbService {
    tmdb: Option<Tmdb>,
    gate: Gate,
    breaker: Mutex<Breaker>,
    /// Searches in a row that TMDB kept waiting for nothing: on a connection too slow for it,
    /// search stops asking for a while. Apart from `breaker`, whose requests may take longer.
    too_slow: Mutex<Breaker>,
    /// Answers TMDB gave, whatever they said: how a list whose time is up knows a TMDB that says
    /// nothing from one busy with other lists.
    answers: AtomicUsize,
}

impl std::fmt::Debug for TmdbService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TmdbService")
            .field("available", &self.tmdb.is_some())
            .finish()
    }
}

pub fn id_key(item: &TitleRef) -> String {
    format!("tmdbid|{}|{}", item.kind, item.id)
}

/// TMDB's id for an item without asking the network: sent along, `tmdb:123`, or found before
/// (kept, it never changes; `0` remembers for a while that TMDB doesn't know the title).
/// `Some(None)`: no TMDB title; `None`: needs a lookup. An id of 0 is no id (TMDB starts at 1).
pub fn known_id(store: &Store, item: &TitleRef) -> Option<Option<u64>> {
    if tmdb::media(&item.kind).is_none() {
        return Some(None);
    }
    let sent = item.tmdb_id.as_deref().and_then(|s| s.trim().parse().ok());
    if let Some(id) = sent.filter(|&id: &u64| id != 0) {
        return Some(Some(id));
    }
    if let Some(rest) = item.id.strip_prefix("tmdb:") {
        let id = rest.split(':').next().and_then(|n| n.parse().ok());
        return Some(id.filter(|&id: &u64| id != 0));
    }
    // Only IMDb ids can be looked up. Said here, without a request: an answer that never left
    // the device would count as TMDB answering while it is down (see `TmdbService::tally`).
    if !tmdb::is_imdb(&item.id) {
        return Some(None);
    }
    let (v, age) = store.cache_get(&id_key(item)).ok()??;
    id_from_cache(&v, age)
}

/// A remembered lookup: the id, or `0` for "TMDB doesn't know it" while that is recent enough
/// to believe.
pub fn id_from_cache(value: &str, age: i64) -> Option<Option<u64>> {
    match value.parse::<u64>().ok()? {
        0 if age > UNKNOWN_MAX_AGE => None,
        0 => Some(None),
        id => Some(Some(id)),
    }
}

/// `tmdb2`: the answers kept under `tmdb` have no name for a title made in the app's language.
fn answer_key(locale: &str, kind: &str, id: u64) -> Option<String> {
    Some(format!("tmdb2|{locale}|{}|{id}", tmdb::media(kind)?))
}

/// The answer kept, and whether it is still believed. One that isn't serves while TMDB can't
/// be asked again, never past the month.
fn cached_answer(store: &Store, locale: &str, kind: &str, id: u64) -> Option<(Localized, bool)> {
    let (json, age) = store.cache_get(&answer_key(locale, kind, id)?).ok()??;
    let answer: Localized = serde_json::from_str(&json).ok()?;
    // A missing name or logo says nothing by itself: many titles are never translated.
    let believed = match (&answer.name, &answer.description, &answer.poster) {
        (_, Some(_), Some(_)) => MAX_AGE,
        (None, None, None) => UNTRANSLATED_MAX_AGE,
        _ => PARTIAL_MAX_AGE,
    };
    (age <= MAX_AGE).then_some((answer, age <= believed))
}

fn trailers_key(locale: &str, kind: &str, id: u64) -> Option<String> {
    Some(format!("trailers|{locale}|{}|{id}", tmdb::media(kind)?))
}

fn ratings_key(kind: &str, id: u64) -> Option<String> {
    Some(format!("ratings|{}|{id}", tmdb::media(kind)?))
}

fn imdb_key(title: &CreditCandidate) -> String {
    format!("imdbid|{}|{}", title.media, title.tmdb_id)
}

fn cached_ratings(store: &Store, kind: &str, id: u64) -> Option<Ratings> {
    let (json, age) = store.cache_get(&ratings_key(kind, id)?).ok()??;
    let ratings: Ratings = serde_json::from_str(&json).ok()?;
    let max = if ratings.0.is_empty() {
        UNRATED_MAX_AGE
    } else {
        MAX_AGE
    };
    (age <= max).then_some(ratings)
}

fn put(store: &Mutex<Store>, key: &str, value: &str) {
    let _ = store.lock().unwrap().cache_put(key, value);
}

impl TmdbService {
    pub fn new(tmdb: Option<Tmdb>) -> Self {
        Self {
            tmdb,
            gate: Gate::new(PARALLEL),
            breaker: Mutex::default(),
            too_slow: Mutex::default(),
            answers: AtomicUsize::new(0),
        }
    }

    /// The build has a TMDB token: Settings offers the switch only then.
    pub fn available(&self) -> bool {
        self.tmdb.is_some()
    }

    fn allows(&self) -> bool {
        self.breaker.lock().unwrap().allows(Instant::now())
    }

    /// Counts a TMDB answer: failures in a row make it rest ([`Breaker`]). Only the service
    /// failing counts (network, refused token, rate limit, server errors). An id TMDB doesn't
    /// have (404, 422: an add-on may send a wrong one) is that title's answer, "nothing in this
    /// language", so one add-on can't switch the feature off for everybody's cards.
    pub fn tally<T: Default>(&self, r: crate::Result<T>) -> Option<T> {
        if !matches!(r, Err(Error::Http(..))) {
            self.answers.fetch_add(1, Relaxed);
        }
        match r {
            Ok(v) => {
                self.breaker.lock().unwrap().succeeded();
                Some(v)
            }
            Err(Error::Status(_, 404 | 422)) => Some(T::default()),
            Err(e) => {
                if self
                    .breaker
                    .lock()
                    .unwrap()
                    .failed(Instant::now(), rest_after(&e))
                {
                    tracing::warn!(error = %e, "TMDB keeps failing: titles stay as the add-ons send them for a while");
                }
                None
            }
        }
    }

    /// Counts the `requests` a list gave up on, TMDB having said nothing to anyone meanwhile:
    /// their own time limit, longer than a list waits, never gets to count them. The rest is the
    /// short one: a connection only waking up is as silent as a network that blocks TMDB.
    fn unanswered(&self, requests: usize) {
        let mut breaker = self.breaker.lock().unwrap();
        for _ in 0..requests {
            breaker.failed(Instant::now(), OFFLINE_REST);
        }
    }

    /// The failures in a row counted so far.
    #[cfg(test)]
    fn failures(&self) -> u32 {
        self.breaker.lock().unwrap().failures()
    }

    /// TMDB's id for an item: known here, or looked up (and remembered). `None`: TMDB couldn't
    /// be asked; `Some(None)`: TMDB doesn't know the title.
    async fn resolve_id(
        &self,
        store: &Mutex<Store>,
        tmdb: &Tmdb,
        item: &TitleRef,
    ) -> Option<Option<u64>> {
        let known = known_id(&store.lock().unwrap(), item);
        match known {
            Some(id) => Some(id),
            None => {
                let found = self.tally(tmdb.find(&item.kind, &item.id).await)?;
                put(store, &id_key(item), &found.unwrap_or(0).to_string());
                Some(found)
            }
        }
    }

    /// The same for one title a screen asks about: a known id costs no turn.
    async fn id_in_turn(
        &self,
        store: &Mutex<Store>,
        tmdb: &Tmdb,
        item: &TitleRef,
    ) -> Option<Option<u64>> {
        let known = known_id(&store.lock().unwrap(), item);
        if known.is_some() {
            return known;
        }
        let _turn = self.gate.acquire().await;
        if !self.allows() {
            return None;
        }
        self.resolve_id(store, tmdb, item).await
    }

    /// One answer per item, in order: what changes in `locale` (all fields empty when nothing
    /// official exists in that language), or `None` when it couldn't be asked (offline, TMDB
    /// down, no token): the UI shows the add-on's data and asks again another time.
    pub async fn localize(
        &self,
        store: &Mutex<Store>,
        items: &[TitleRef],
        locale: &str,
    ) -> Vec<Option<Localized>> {
        let (Some(tmdb), Some(lang)) = (self.tmdb.as_ref(), Lang::from_locale(locale)) else {
            return items.iter().map(|_| None).collect();
        };
        let mut answers: Vec<Option<Localized>> = vec![None; items.len()];
        let mut missing = Vec::new();
        {
            let store = store.lock().unwrap();
            for (i, item) in items.iter().enumerate() {
                match known_id(&store, item) {
                    // Not a movie or series, or TMDB doesn't know it: nothing changes.
                    Some(None) => answers[i] = Some(Localized::default()),
                    Some(Some(id)) => match cached_answer(&store, locale, &item.kind, id) {
                        Some((answer, true)) => answers[i] = Some(answer),
                        // An old one stands in unless a newer one comes, soon.
                        Some((old, false)) => {
                            answers[i] = Some(old);
                            missing.push((i, true));
                        }
                        None => missing.push((i, false)),
                    },
                    None => missing.push((i, false)),
                }
            }
        }
        if missing.is_empty() {
            return answers;
        }
        let fetched: Vec<(usize, Option<Localized>)> = futures::stream::iter(missing)
            .map(|(i, has_old)| {
                let (lang, item) = (&lang, &items[i]);
                let ask = async move {
                    let _turn = self.gate.acquire().await;
                    self.localize_one(store, tmdb, lang, locale, item).await
                };
                async move {
                    let answer = if has_old {
                        rt::timeout(OLD_ANSWER_WAIT, ask).await.ok().flatten()
                    } else {
                        ask.await
                    };
                    (i, answer)
                }
            })
            .buffer_unordered(PARALLEL)
            .collect()
            .await;
        for (i, answer) in fetched {
            if answer.is_some() {
                answers[i] = answer;
            }
        }
        answers
    }

    async fn localize_one(
        &self,
        store: &Mutex<Store>,
        tmdb: &Tmdb,
        lang: &Lang,
        locale: &str,
        item: &TitleRef,
    ) -> Option<Localized> {
        if !self.allows() {
            return None;
        }
        // Unknown to TMDB: nothing to change.
        let Some(id) = self.resolve_id(store, tmdb, item).await? else {
            return Some(Localized::default());
        };
        // Another batch may have fetched it meanwhile.
        let kept = cached_answer(&store.lock().unwrap(), locale, &item.kind, id);
        if let Some((answer, true)) = kept {
            return Some(answer);
        }
        let answer = self.tally(tmdb.localize(&item.kind, id, lang).await)?;
        if let (Some(key), Ok(json)) = (
            answer_key(locale, &item.kind, id),
            serde_json::to_string(&answer),
        ) {
            put(store, &key, &json);
        }
        Some(answer)
    }

    /// A title's trailers from TMDB: in `locale`'s language (dubbed or subtitled) and in
    /// English. Asked once per title page (kept a week). `None` when TMDB can't be asked (no
    /// token, offline, resting): the page keeps the add-on's own trailers.
    pub async fn trailers(
        &self,
        store: &Mutex<Store>,
        item: &TitleRef,
        locale: &str,
    ) -> Option<Trailers> {
        let tmdb = self.tmdb.as_ref()?;
        if tmdb::media(&item.kind).is_none() {
            return Some(Trailers::default());
        }
        let _turn = self.gate.acquire().await;
        if !self.allows() {
            return None;
        }
        let Some(id) = self.resolve_id(store, tmdb, item).await? else {
            return Some(Trailers::default());
        };
        let Some(key) = trailers_key(locale, &item.kind, id) else {
            return Some(Trailers::default());
        };
        let cached = store.lock().unwrap().cache_get(&key).ok().flatten();
        if let Some((json, age)) = cached
            && age <= TRAILERS_MAX_AGE
            && let Ok(found) = serde_json::from_str(&json)
        {
            return Some(found);
        }
        let lang = Lang::from_locale(locale);
        let found = self.tally(tmdb.trailers(&item.kind, id, lang.as_ref()).await)?;
        if let Ok(json) = serde_json::to_string(&found) {
            put(store, &key, &json);
        }
        Some(found)
    }

    /// `name`'s page as credited on `title` (`known`: TMDB's id for them, when the cast gave
    /// it), in `locale` (the biography; titles are localized card by card), as `profile` may
    /// see it (a kids profile keeps only the titles rated for children). `None` when TMDB can't
    /// be asked now or doesn't know the person.
    pub async fn person(
        &self,
        store: &Mutex<Store>,
        profile: i64,
        name: &str,
        known: Option<u64>,
        title: &TitleRef,
        locale: &str,
    ) -> Option<Person> {
        let tmdb = self.tmdb.as_ref()?;
        let lang = Lang::from_locale(locale);
        let id = match known.filter(|&id| id != 0) {
            Some(id) => id,
            None => self.person_id(store, tmdb, name, title).await??,
        };
        let tag = if lang.is_some() { locale } else { "en" };
        let key = format!("person|{id}|{tag}");
        let cached = store.lock().unwrap().cache_get(&key).ok().flatten();
        if let Some((json, age)) = cached
            && age <= PERSON_MAX_AGE
            && let Ok(found) = serde_json::from_str(&json)
        {
            return Some(self.person_for(store, profile, found).await);
        }
        let details = {
            let _turn = self.gate.acquire().await;
            if !self.allows() {
                return None;
            }
            self.tally(tmdb.person(id).await)
        }?;
        let (mut person, candidates) = tmdb::pick_person(&details, lang.as_ref());
        let looked_up: Vec<Option<Option<PersonCredit>>> = futures::stream::iter(candidates)
            .map(|c| self.with_imdb(store, tmdb, c))
            .buffered(PARALLEL)
            .collect()
            .await;
        // A lookup that couldn't be made leaves that title out for now: the page isn't kept,
        // so the next visit asks again.
        let complete = looked_up.iter().all(Option::is_some);
        person.credits = looked_up.into_iter().flatten().flatten().collect();
        if complete && let Ok(json) = serde_json::to_string(&person) {
            put(store, &key, &json);
        }
        Some(self.person_for(store, profile, person).await)
    }

    /// The page as `profile` may see it. The cache keeps the whole page, so the filter follows
    /// whoever is watching.
    async fn person_for(&self, store: &Mutex<Store>, profile: i64, mut person: Person) -> Person {
        // Two of TMDB's titles can have one IMDb id: the same card twice, the best known stays.
        let mut seen = std::collections::HashSet::new();
        person
            .credits
            .retain(|c| seen.insert((c.kind.clone(), c.id.clone())));
        person.credits = self
            .kids_keep(store, profile, std::mem::take(&mut person.credits), |c| {
                TitleRef {
                    kind: c.kind.clone(),
                    id: c.id.clone(),
                    tmdb_id: Some(c.tmdb_id.to_string()),
                }
            })
            .await;
        person
    }

    /// TMDB's id for `name`: on the title's credits (its cast, then its crew), else the best
    /// known person with exactly that name. Remembered per title and name (0: nobody found).
    /// `None`: TMDB couldn't be asked; `Some(None)`: it knows nobody by that name.
    async fn person_id(
        &self,
        store: &Mutex<Store>,
        tmdb: &Tmdb,
        name: &str,
        title: &TitleRef,
    ) -> Option<Option<u64>> {
        let folded = tmdb::same_name_key(name);
        if folded.is_empty() {
            return Some(None);
        }
        let key = format!("personid|{}|{}|{folded}", title.kind, title.id);
        let cached = store.lock().unwrap().cache_get(&key).ok().flatten();
        if let Some((value, age)) = cached
            && let Ok(id) = value.parse::<u64>()
            && (id != 0 && age <= NAME_MAX_AGE || age <= UNKNOWN_MAX_AGE)
        {
            return Some((id != 0).then_some(id));
        }
        let _turn = self.gate.acquire().await;
        if !self.allows() {
            return None;
        }
        let on_title = match self.resolve_id(store, tmdb, title).await? {
            Some(tid) => {
                tmdb::find_person(&self.tally(tmdb.credits(&title.kind, tid).await)?, name)
            }
            None => None,
        };
        let found = match on_title {
            Some(id) => Some(id),
            None => self.tally(tmdb.search_person(name).await)?,
        };
        put(store, &key, &found.unwrap_or(0).to_string());
        Some(found)
    }

    /// The candidate with its IMDb id: `Some(None)` when TMDB has none (left out of the page),
    /// `None` when TMDB couldn't be asked. Ids are kept (they never change); "none" for a while.
    async fn with_imdb(
        &self,
        store: &Mutex<Store>,
        tmdb: &Tmdb,
        c: CreditCandidate,
    ) -> Option<Option<PersonCredit>> {
        let key = imdb_key(&c);
        let cached = store.lock().unwrap().cache_get(&key).ok().flatten();
        let known = match cached {
            Some((v, _)) if !v.is_empty() => Some(Some(v)),
            Some((_, age)) if age <= UNKNOWN_MAX_AGE => Some(None),
            _ => None,
        };
        let imdb = match known {
            Some(id) => id,
            None => {
                let _turn = self.gate.acquire().await;
                if !self.allows() {
                    return None;
                }
                let found = self.tally(tmdb.imdb_of(c.media, c.tmdb_id).await)?;
                let store = store.lock().unwrap();
                let _ = store.cache_put(&key, found.as_deref().unwrap_or(""));
                // The localized titles find this card's TMDB id without asking again.
                if let Some(imdb) = &found {
                    let kind = if c.media == "tv" { "series" } else { "movie" };
                    let _ =
                        store.cache_put(&format!("tmdbid|{kind}|{imdb}"), &c.tmdb_id.to_string());
                }
                found
            }
        };
        Some(imdb.map(|id| c.with_imdb(id)))
    }

    /// Who is in `title` (R-DESC-6): a movie's or a whole series' cast; with `episode`, that
    /// season's (the series' when TMDB has none for it), and the episode's own guests when TMDB
    /// and the add-on mean the same episode. `None` when there is nobody to show: TMDB can't be
    /// asked, doesn't know the title or lists no one.
    pub async fn title_cast(
        &self,
        store: &Mutex<Store>,
        title: &TitleRef,
        episode: Option<&EpisodeRef>,
    ) -> Option<TitleCast> {
        let tmdb = self.tmdb.as_ref()?;
        let media = tmdb::media(&title.kind)?;
        let id = self.id_in_turn(store, tmdb, title).await??;
        // Season 0 is extras to TMDB, and every episode to an add-on that numbers no seasons:
        // no season's cast to show there.
        let episode = episode.filter(|e| media == "tv" && e.season > 0);
        let season = match episode {
            Some(e) => {
                self.kept(
                    store,
                    &format!("cast|tv|{id}|{}", e.season),
                    |s: &SeasonCast| !s.cast.is_empty() && s.has_guests(e.episode),
                    async { Ok(tmdb::pick_season(&tmdb.season(id, e.season).await?)) },
                )
                .await
            }
            None => None,
        }
        .unwrap_or_default();
        let guests = episode.map_or(&[][..], |e| season.guests(e));
        let found = if season.cast.is_empty() {
            let cast = self
                .kept(
                    store,
                    &format!("cast|{media}|{id}"),
                    |c: &Vec<CastMember>| !c.is_empty(),
                    async { Ok(tmdb::pick_cast(&tmdb.credits(&title.kind, id).await?)) },
                )
                .await
                .unwrap_or_default();
            TitleCast::new(guests, cast, CastOf::Title)
        } else {
            TitleCast::new(guests, season.cast.clone(), CastOf::Season)
        };
        (!found.is_empty()).then_some(found)
    }

    /// The answer kept under `key`, else `ask`'s (kept in turn): believed for a month, or two
    /// days while it isn't `complete`. One that TMDB can't refresh now still serves (offline),
    /// never past the month (TMDB's terms allow six).
    async fn kept<T: Default + Serialize + serde::de::DeserializeOwned>(
        &self,
        store: &Mutex<Store>,
        key: &str,
        complete: impl Fn(&T) -> bool,
        ask: impl Future<Output = crate::Result<T>>,
    ) -> Option<T> {
        let believed = |found: &T, age| age <= NO_CAST_MAX_AGE || complete(found);
        self.kept_while(store, key, believed, ask).await
    }

    /// The same, asked again once it isn't `believed` at its age (in seconds).
    async fn kept_while<T: Default + Serialize + serde::de::DeserializeOwned>(
        &self,
        store: &Mutex<Store>,
        key: &str,
        believed: impl Fn(&T, i64) -> bool,
        ask: impl Future<Output = crate::Result<T>>,
    ) -> Option<T> {
        // The answer, and whether it is still believed.
        let read = || -> Option<(T, bool)> {
            let (json, age) = store.lock().unwrap().cache_get(key).ok()??;
            let found: T = serde_json::from_str(&json).ok()?;
            let believed = believed(&found, age);
            (age <= MAX_AGE).then_some((found, believed))
        };
        if let Some((found, true)) = read() {
            return Some(found);
        }
        let _turn = self.gate.acquire().await;
        // Another screen may have asked for it while this one waited its turn.
        let old = match read() {
            Some((found, true)) => return Some(found),
            old => old.map(|(found, _)| found),
        };
        if !self.allows() {
            return old;
        }
        let Some(found) = self.tally(ask.await) else {
            return old;
        };
        if let Ok(json) = serde_json::to_string(&found) {
            put(store, key, &json);
        }
        Some(found)
    }

    /// See [`KidsStatus`], for `profile`.
    pub fn kids_status(&self, store: &Mutex<Store>, profile: i64) -> KidsStatus {
        let (kids, ui) = {
            let st = store.lock().unwrap_or_else(|e| e.into_inner());
            match st.is_kids(profile) {
                Ok(kids) => (kids, st.setting(keys::UI).ok().flatten()),
                Err(e) => {
                    tracing::warn!(profile, error = %e, "could not read kids flag; failing closed");
                    return KidsStatus {
                        kids: true,
                        blocked: Some(KidsBlock::Resting),
                    };
                }
            }
        };
        if !kids {
            return KidsStatus {
                kids: false,
                blocked: None,
            };
        }
        let blocked = if self.tmdb.is_none() {
            Some(KidsBlock::NoTmdb)
        } else if !kids::tmdb_switch_on(ui.as_deref()) {
            Some(KidsBlock::Off)
        } else if !self.allows() {
            Some(KidsBlock::Resting)
        } else {
            None
        };
        KidsStatus {
            kids: true,
            blocked,
        }
    }

    /// For a kids profile, which of `items` it may see (in order); `None` for anyone else.
    /// Unknown ratings, titles TMDB doesn't know and answers past the deadline are hidden.
    pub async fn kids_allowed(
        &self,
        store: &Mutex<Store>,
        profile: i64,
        items: &[TitleRef],
    ) -> Option<Vec<bool>> {
        let status = self.kids_status(store, profile);
        if !status.kids {
            return None;
        }
        let mut allowed = vec![false; items.len()];
        let (Some(tmdb), None) = (self.tmdb.as_ref(), status.blocked) else {
            return Some(allowed);
        };
        let country = {
            let st = store.lock().unwrap();
            let language = st.rating_language(profile).ok().flatten();
            kids::country_for(language.as_deref().unwrap_or("en"))
        };
        let items: Vec<TitleRef> = items
            .iter()
            .map(|i| TitleRef {
                id: kids::title_of(&i.id).to_owned(),
                ..i.clone()
            })
            .collect();
        let mut missing = Vec::new();
        {
            let st = store.lock().unwrap();
            for (i, item) in items.iter().enumerate() {
                match known_id(&st, item) {
                    Some(None) => {}
                    Some(Some(id)) => match cached_ratings(&st, &item.kind, id) {
                        Some(r) => allowed[i] = kids::for_children(&r, &country),
                        None => missing.push(i),
                    },
                    None => missing.push(i),
                }
            }
        }
        if missing.is_empty() {
            return Some(allowed);
        }
        let found = Mutex::new(Vec::new());
        let (unknown, answers) = (missing.len(), self.answers.load(Relaxed));
        let work = futures::stream::iter(missing)
            .map(|i| {
                let (item, found) = (&items[i], &found);
                async move {
                    if let Some(r) = self.ratings_of(store, tmdb, item).await {
                        found.lock().unwrap().push((i, r));
                    }
                }
            })
            .buffer_unordered(PARALLEL)
            .collect::<Vec<()>>();
        let late = rt::timeout(KIDS_DEADLINE, work).await.is_err();
        for (i, r) in found.into_inner().unwrap() {
            allowed[i] = kids::for_children(&r, &country);
        }
        // Nothing to show and not a word from TMDB: that is why, and the profile is told. A list
        // with something to show doesn't make the others hide theirs.
        if late && self.answers.load(Relaxed) == answers && !allowed.contains(&true) {
            self.unanswered(unknown.min(PARALLEL));
        }
        Some(allowed)
    }

    /// The ratings of one title, cached or asked (`None`: TMDB couldn't be asked). A title TMDB
    /// doesn't know has none.
    async fn ratings_of(
        &self,
        store: &Mutex<Store>,
        tmdb: &Tmdb,
        item: &TitleRef,
    ) -> Option<Ratings> {
        let _turn = self.gate.acquire().await;
        if !self.allows() {
            return None;
        }
        let Some(id) = self.resolve_id(store, tmdb, item).await? else {
            return Some(Ratings::default());
        };
        if let Some(r) = cached_ratings(&store.lock().unwrap(), &item.kind, id) {
            return Some(r);
        }
        let ratings = self.tally(tmdb.ratings(&item.kind, id).await)?;
        if let (Some(key), Ok(json)) =
            (ratings_key(&item.kind, id), serde_json::to_string(&ratings))
        {
            put(store, &key, &json);
        }
        Some(ratings)
    }

    /// Refuses `kind`/`id` for a kids profile that may not see it (`kids_blocked`): a title
    /// page opened directly, a source asked for from Continue watching.
    pub async fn check_kids_title(
        &self,
        store: &Mutex<Store>,
        profile: i64,
        kind: &str,
        id: &str,
    ) -> Result<(), &'static str> {
        let item = TitleRef::new(kind, id, None);
        match self
            .kids_allowed(store, profile, std::slice::from_ref(&item))
            .await
        {
            Some(allowed) if !allowed[0] => Err("kids_blocked"),
            _ => Ok(()),
        }
    }

    /// Keeps the entries of `list` a kids profile may see (all of them for anyone else).
    pub async fn kids_keep<T>(
        &self,
        store: &Mutex<Store>,
        profile: i64,
        list: Vec<T>,
        title: impl Fn(&T) -> TitleRef,
    ) -> Vec<T> {
        let refs: Vec<TitleRef> = list.iter().map(&title).collect();
        match self.kids_allowed(store, profile, &refs).await {
            None => list,
            Some(allowed) => list
                .into_iter()
                .zip(allowed)
                .filter_map(|(x, ok)| ok.then_some(x))
                .collect(),
        }
    }
}

// ---- suggestions (the Discover page, R-DESC-5) ------------------------------------------------

/// What TMDB recommends after a title, and its lists by genre, are kept a week.
const SUGGESTIONS_MAX_AGE: i64 = 7 * 24 * 3600;

impl TmdbService {
    /// Whether TMDB may be asked for suggestions now: the build has a token, "Titles and posters
    /// in your language" is on (the one switch for asking TMDB anything) and it isn't resting.
    pub fn may_suggest(&self, store: &Mutex<Store>) -> bool {
        self.switched_on(store) && self.allows()
    }

    /// The build has a token and the switch is on: what is kept may be shown, resting or not.
    fn switched_on(&self, store: &Mutex<Store>) -> bool {
        let ui = store.lock().unwrap().setting(keys::UI).ok().flatten();
        self.available() && kids::tmdb_switch_on(ui.as_deref())
    }

    /// The answer kept under `key`, else asked (and kept). `None`: it couldn't be asked.
    async fn kept_a_week<T, F>(&self, store: &Mutex<Store>, key: &str, ask: F) -> Option<T>
    where
        T: Serialize + serde::de::DeserializeOwned + Default,
        F: Future<Output = crate::Result<T>>,
    {
        let cached = store.lock().unwrap().cache_get(key).ok().flatten();
        if let Some((json, age)) = cached
            && age <= SUGGESTIONS_MAX_AGE
            && let Ok(found) = serde_json::from_str(&json)
        {
            return Some(found);
        }
        let _turn = self.gate.acquire().await;
        if !self.allows() {
            return None;
        }
        let found = self.tally(ask.await)?;
        if let Ok(json) = serde_json::to_string(&found) {
            put(store, key, &json);
        }
        Some(found)
    }

    /// What TMDB recommends after `item` (nothing for a title or a kind it doesn't have). It
    /// learns that title's id, and nothing else. `None`: it couldn't be asked.
    pub async fn recommended(&self, store: &Mutex<Store>, item: &TitleRef) -> Option<Vec<Listed>> {
        let tmdb = self.tmdb.as_ref()?;
        let Some(media) = tmdb::media(&item.kind) else {
            return Some(Vec::new());
        };
        let id = {
            let _turn = self.gate.acquire().await;
            if !self.allows() {
                return None;
            }
            self.resolve_id(store, tmdb, item).await?
        };
        let Some(id) = id else {
            return Some(Vec::new());
        };
        let key = format!("recs|{media}|{id}");
        self.kept_a_week(store, &key, tmdb.recommendations(&item.kind, id))
            .await
    }

    /// The best known titles of a mix of genres, decade, language and length.
    pub async fn mixed(&self, store: &Mutex<Store>, mix: &Mix) -> Option<Vec<Listed>> {
        let tmdb = self.tmdb.as_ref()?;
        let key = format!(
            "mix|{}|{:?}|{}|{}|{}",
            mix.kind,
            mix.genres,
            mix.decade.unwrap_or(0),
            mix.language.as_deref().unwrap_or(""),
            mix.max_minutes.unwrap_or(0)
        );
        self.kept_a_week(store, &key, tmdb.discover(mix)).await
    }

    /// The titles of `name`, as credited on `title`, with TMDB's kind of each (none when it
    /// knows nobody by that name). `None`: it couldn't be asked.
    pub async fn titles_with(
        &self,
        store: &Mutex<Store>,
        name: &str,
        title: &TitleRef,
    ) -> Option<Vec<(String, Listed)>> {
        let tmdb = self.tmdb.as_ref()?;
        let Some(id) = self.person_id(store, tmdb, name, title).await? else {
            return Some(Vec::new());
        };
        self.kept_a_week(store, &format!("films|{id}"), tmdb.filmography(id))
            .await
    }

    /// The IMDb id of each of TMDB's titles (its kind and number), in order; `None` for one that
    /// has none, or that couldn't be asked now. Kept for good once known.
    pub async fn imdb_ids(
        &self,
        store: &Mutex<Store>,
        titles: Vec<(&'static str, u64)>,
    ) -> Vec<Option<String>> {
        let found = self.imdb_answers(store, titles).await;
        found.into_iter().map(Option::flatten).collect()
    }

    /// The same, telling the two apart: `Some(None)` has none, `None` couldn't be asked. An old
    /// "none" that can't be asked about again is still what TMDB said.
    async fn imdb_answers(
        &self,
        store: &Mutex<Store>,
        titles: Vec<(&'static str, u64)>,
    ) -> Vec<Option<Option<String>>> {
        let Some(tmdb) = self.tmdb.as_ref() else {
            return vec![None; titles.len()];
        };
        let titles: Vec<CreditCandidate> = titles
            .into_iter()
            .map(|(media, tmdb_id)| CreditCandidate {
                media,
                tmdb_id,
                name: String::new(),
                poster: None,
                year: None,
            })
            .collect();
        futures::stream::iter(titles)
            .map(|title| async move {
                let key = imdb_key(&title);
                let found = self.with_imdb(store, tmdb, title).await;
                found.map(|credit| credit.map(|c| c.id)).or_else(|| {
                    let (kept, _) = store.lock().unwrap().cache_get(&key).ok()??;
                    kept.is_empty().then_some(None)
                })
            })
            .buffered(PARALLEL)
            .collect()
            .await
    }
}

/// How well known the titles of a search are ([`crate::relevance`] uses it).
impl TmdbService {
    /// What TMDB says about these titles, for ordering a search (R-DESC-4). Asked only with a
    /// token in the build and "Titles and posters in your language" on, for a moment at most;
    /// empty when it couldn't be asked or answered for less than half of them (half a picture
    /// would put the wrong title first). What was answered is kept, so the next letter typed
    /// finds it here.
    pub async fn renown(&self, store: &Mutex<Store>, profile: i64, items: &[TitleRef]) -> Known {
        let Some(tmdb) = self.tmdb.as_ref() else {
            return Known::new();
        };
        let (locale, mut known, missing) = {
            let st = store.lock().unwrap();
            if !kids::tmdb_switch_on(st.setting(keys::UI).ok().flatten().as_deref()) {
                return Known::new();
            }
            let language = st.language(profile).ok().flatten();
            let locale = language.unwrap_or_else(|| "en".to_owned());
            let mut known = Known::new();
            let mut missing = Vec::new();
            for item in items {
                match cached_renown(&st, &locale, item) {
                    Some(r) => {
                        known.insert((item.kind.clone(), item.id.clone()), r);
                    }
                    None => missing.push(item),
                }
            }
            (locale, known, missing)
        };
        let now = Instant::now();
        if !missing.is_empty() && self.allows() && self.too_slow.lock().unwrap().allows(now) {
            let found = Mutex::new(Vec::new());
            // Collected before they run: a closure the stream still holds would tie the whole
            // future to one lifetime, which Tauri's commands can't take.
            let asked: Vec<_> = missing
                .into_iter()
                .map(|item| {
                    let (locale, found) = (&locale, &found);
                    async move {
                        if let Some(r) = self.renown_of(store, tmdb, item, locale).await {
                            found.lock().unwrap().push((item, r));
                        }
                    }
                })
                .collect();
            let work = futures::stream::iter(asked)
                .buffer_unordered(PARALLEL)
                .collect::<Vec<()>>();
            let in_time = rt::timeout(RENOWN_DEADLINE, work).await.is_ok();
            let found = found.into_inner().unwrap();
            let mut too_slow = self.too_slow.lock().unwrap();
            if in_time || !found.is_empty() {
                too_slow.succeeded();
            } else if too_slow.failed(Instant::now(), REST) {
                tracing::info!("TMDB is too slow for search: ordered without it for a while");
            }
            for (item, r) in found {
                known.insert((item.kind.clone(), item.id.clone()), r);
            }
        }
        if known.len() * 2 < items.len() {
            return Known::new();
        }
        known
    }

    /// One title's renown, asked (`None`: TMDB couldn't be asked, or the id is one only the
    /// add-on knows).
    async fn renown_of(
        &self,
        store: &Mutex<Store>,
        tmdb: &Tmdb,
        item: &TitleRef,
        locale: &str,
    ) -> Option<Renown> {
        let imdb = tmdb::imdb_id(Some(&item.id));
        let id = known_id(&store.lock().unwrap(), item);
        let _turn = self.gate.acquire().await;
        if !self.allows() {
            return None;
        }
        let renown = match (imdb, id) {
            (Some(imdb), _) => {
                let found = self.tally(tmdb.renown_by_imdb(&item.kind, &imdb, locale).await)?;
                // The same answer the localized titles look up: they won't ask again.
                if id.is_none() {
                    let id = found.as_ref().map_or(0, |(id, _)| *id);
                    put(store, &id_key(item), &id.to_string());
                }
                found.map(|(_, r)| r).unwrap_or_default()
            }
            (None, Some(Some(id))) => self.tally(tmdb.renown(&item.kind, id, locale).await)?,
            _ => return None,
        };
        if let Ok(json) = serde_json::to_string(&renown) {
            put(store, &renown_key(locale, item), &json);
        }
        Some(renown)
    }
}

fn renown_key(locale: &str, item: &TitleRef) -> String {
    format!("renown|{locale}|{}|{}", item.kind, item.id)
}

fn cached_renown(store: &Store, locale: &str, item: &TitleRef) -> Option<Renown> {
    let (json, age) = store.cache_get(&renown_key(locale, item)).ok()??;
    (age <= RENOWN_MAX_AGE).then(|| serde_json::from_str(&json).ok())?
}

#[cfg(test)]
mod tests;
