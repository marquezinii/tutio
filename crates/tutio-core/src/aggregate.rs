//! Fan-out helpers that query many addons at once without letting a slow or broken
//! addon hold up the others.

use futures::stream::{FuturesUnordered, Stream as FutStream};
use serde::Serialize;

use crate::addon::{Addon, AddonClient, Resource};
use crate::error::{Error, Result};
use crate::types::{Meta, MetaPreview, Stream};

/// One addon's answer, tagged so the UI can show results as they arrive.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AddonResult<T> {
    pub addon_id: String,
    pub addon_name: String,
    /// Transport URL: identifies the addon for the source history (and stays on this device).
    pub addon_url: String,
    #[serde(flatten)]
    pub outcome: Outcome<T>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase", tag = "status")]
pub enum Outcome<T> {
    Ok { data: T },
    Err { message: String },
}

impl<T> AddonResult<T> {
    fn new(addon: &Addon, result: Result<T>) -> Self {
        Self {
            addon_id: addon.manifest.id.clone(),
            addon_name: addon.manifest.name.clone(),
            addon_url: addon.transport_url.clone(),
            outcome: match result {
                Ok(data) => Outcome::Ok { data },
                Err(e) => Outcome::Err {
                    message: redact(&e.to_string(), &addon.transport_url),
                },
            },
        }
    }
}

/// Addon URLs often embed a personal key (debrid tokens, account configs). Errors are shown in
/// the UI and logs, so the addon's base URL is replaced by a placeholder.
fn redact(message: &str, transport_url: &str) -> String {
    let base = transport_url.trim_end_matches("manifest.json");
    if base.len() > 8 {
        message.replace(base, "<addon>/")
    } else {
        message.to_owned()
    }
}

/// A catalog that can be shown as a row on the home board.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CatalogRef {
    pub transport_url: String,
    pub addon_name: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub id: String,
    pub name: String,
}

/// A catalog the Explore page can browse: optionally filtered by genre (or year) and paged.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DiscoverCatalog {
    pub transport_url: String,
    pub addon_name: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub id: String,
    pub name: String,
    /// Values the addon accepts for `genre` (genres, or years for "New" catalogs).
    pub genres: Vec<String>,
    /// The catalog only answers with a genre picked (e.g. Cinemeta's "New" by year).
    pub genre_required: bool,
    /// The catalog accepts `skip`, so the page can keep loading as the person scrolls.
    pub paged: bool,
}

/// Every catalog the Explore page can show: browsable ones plus those whose only required
/// extra is `genre`. Catalogs that need ids or a search query are left out.
pub fn discover_catalogs(addons: &[Addon]) -> Vec<DiscoverCatalog> {
    addons
        .iter()
        .flat_map(|a| {
            a.manifest.catalogs.iter().filter_map(move |c| {
                let required: Vec<&str> = c
                    .extra
                    .iter()
                    .filter(|e| e.is_required)
                    .map(|e| e.name.as_str())
                    .chain(c.extra_required.iter().map(String::as_str))
                    .collect();
                if required.iter().any(|r| *r != "genre") {
                    return None;
                }
                let genres = c
                    .extra
                    .iter()
                    .find(|e| e.name == "genre")
                    .and_then(|e| e.options.clone())
                    .unwrap_or_default();
                let genre_required = !required.is_empty();
                if genre_required && genres.is_empty() {
                    return None;
                }
                Some(DiscoverCatalog {
                    transport_url: a.transport_url.clone(),
                    addon_name: a.manifest.name.clone(),
                    kind: c.kind.clone(),
                    id: c.id.clone(),
                    name: c.name.clone().unwrap_or_else(|| c.id.clone()),
                    genres,
                    genre_required,
                    paged: c.supports_extra("skip"),
                })
            })
        })
        .collect()
}

/// Every catalog that needs no extra parameters, in addon order.
pub fn board_catalogs(addons: &[Addon]) -> Vec<CatalogRef> {
    addons
        .iter()
        .flat_map(|a| {
            a.manifest
                .catalogs
                .iter()
                .filter(|c| c.is_browsable())
                .map(move |c| CatalogRef {
                    transport_url: a.transport_url.clone(),
                    addon_name: a.manifest.name.clone(),
                    kind: c.kind.clone(),
                    id: c.id.clone(),
                    name: c.name.clone().unwrap_or_else(|| c.id.clone()),
                })
        })
        .collect()
}

/// Streams from every addon that supports the item, yielded in completion order.
pub fn streams_from_all<'a>(
    client: &'a AddonClient,
    addons: &'a [Addon],
    kind: &'a str,
    id: &'a str,
) -> impl FutStream<Item = AddonResult<Vec<Stream>>> + 'a {
    addons
        .iter()
        .filter(move |a| a.supports(Resource::Stream, kind, id))
        .map(move |a| async move { AddonResult::new(a, client.streams(a, kind, id).await) })
        .collect::<FuturesUnordered<_>>()
}

/// Full metadata from the first addon (in user order) that can provide it.
pub async fn first_meta(
    client: &AddonClient,
    addons: &[Addon],
    kind: &str,
    id: &str,
) -> Result<Meta> {
    let mut last_err = None;
    for addon in addons
        .iter()
        .filter(|a| a.supports(Resource::Meta, kind, id))
    {
        match client.meta(addon, kind, id).await {
            Ok(meta) => return Ok(meta),
            Err(e) => {
                tracing::warn!(addon = %addon.manifest.id, error = %e, "meta request failed");
                last_err = Some(e);
            }
        }
    }
    Err(last_err.unwrap_or_else(|| Error::InvalidUrl(format!("no addon provides meta for {id}"))))
}

/// Search every catalog that supports the `search` extra, in parallel.
pub async fn search(
    client: &AddonClient,
    addons: &[Addon],
    query: &str,
) -> Vec<(CatalogRef, AddonResult<Vec<MetaPreview>>)> {
    let jobs = addons.iter().flat_map(|a| {
        a.manifest
            .catalogs
            .iter()
            .filter(|c| c.supports_extra("search"))
            .map(move |c| async move {
                let r = client
                    .catalog(a, &c.kind, &c.id, &[("search", query)])
                    .await;
                (
                    CatalogRef {
                        transport_url: a.transport_url.clone(),
                        addon_name: a.manifest.name.clone(),
                        kind: c.kind.clone(),
                        id: c.id.clone(),
                        name: c.name.clone().unwrap_or_else(|| c.id.clone()),
                    },
                    AddonResult::new(a, r),
                )
            })
    });
    futures::future::join_all(jobs).await
}
