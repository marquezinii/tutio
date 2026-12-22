//! Browsing: catalogs, title pages, search and the calendar, cached in the database the way
//! the apps cache them (rows paint from the last good answer at once and refresh behind it).

use std::rc::Rc;
use std::time::Duration;

use futures::StreamExt;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use tutio_core::aggregate::{self, AddonResult, CatalogRef, Outcome};
use tutio_core::episodes::{self, Calendar};
use tutio_core::for_you::{self, ForYou, Sources};
use tutio_core::store::FollowedSeries;
use tutio_core::tmdb_service::TitleRef;
use tutio_core::types::{Meta, MetaPreview};
use tutio_core::{Addon, rt};

use crate::{Web, arg, err};

/// How long a catalog page is fresh: a slightly old list does no harm.
const CATALOG_MAX_AGE: i64 = 15 * 60;
/// How long a title page is fresh.
const META_MAX_AGE: i64 = 6 * 3600;
/// An old title page can miss new episodes: the refresh gets a moment before the old copy is
/// shown.
const META_WAIT: Duration = Duration::from_millis(2500);
/// Add-on requests at once for the calendar: it must never crowd out the page's own.
const CALENDAR_PARALLEL: usize = 3;

/// One page of a catalog: the titles shown, and how many the add-on sent (the next page's
/// `skip` counts those, also the ones a kids profile doesn't see).
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CatalogPage {
    pub(crate) items: Vec<MetaPreview>,
    pub(crate) sent: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SearchRow {
    catalog: CatalogRef,
    result: AddonResult<Vec<MetaPreview>>,
}

/// A title of a list, as the kids filter asks about it.
fn title_ref(m: &MetaPreview) -> TitleRef {
    TitleRef::new(&m.kind, &m.id, m.moviedb_id.as_deref())
}

/// Where a title page is cached. The key includes the add-on order, so reordering add-ons
/// changes which metadata wins. The calendar reads the same entries.
fn meta_key(kind: &str, id: &str, addons: &[Addon]) -> String {
    let order: Vec<&str> = addons.iter().map(|a| a.transport_url.as_str()).collect();
    format!("meta|{kind}|{id}|{}", order.join(","))
}

impl Web {
    /// Serves the last good answer at once and refreshes it in the background when it is older
    /// than `max_age` seconds; fetches before answering only when nothing is cached yet. With a
    /// `wait`, an old copy is served only once the refresh took longer than that.
    async fn cached<T, F>(
        self: &Rc<Self>,
        key: String,
        max_age: i64,
        wait: Duration,
        fetch: F,
    ) -> Result<T, String>
    where
        T: Serialize + DeserializeOwned + 'static,
        F: Future<Output = Result<T, String>> + 'static,
    {
        let hit = self.store.lock().unwrap().cache_get(&key).ok().flatten();
        if let Some((json, age)) = hit
            && let Ok(value) = serde_json::from_str::<T>(&json)
        {
            if age > max_age {
                let (tx, rx) = futures::channel::oneshot::channel();
                let web = self.clone();
                // The task saves the answer itself: past the wait it keeps running on its own.
                self.host.spawn(Box::pin(async move {
                    let Ok(fresh) = fetch.await else { return };
                    if let Ok(json) = serde_json::to_string(&fresh) {
                        let _ = web.store.lock().unwrap().cache_put(&key, &json);
                    }
                    let _ = tx.send(fresh);
                }));
                if !wait.is_zero()
                    && let Ok(Ok(fresh)) = rt::timeout(wait, rx).await
                {
                    return Ok(fresh);
                }
            }
            return Ok(value);
        }
        let fresh = fetch.await?;
        if let Ok(json) = serde_json::to_string(&fresh) {
            let _ = self.store.lock().unwrap().cache_put(&key, &json);
        }
        Ok(fresh)
    }

    /// A catalog page (cached a quarter of an hour), as the active profile may see it.
    pub(crate) async fn catalog(self: &Rc<Self>, a: &Value) -> Result<CatalogPage, String> {
        let transport_url: String = arg(a, "transportUrl")?;
        let (kind, id): (String, String) = (arg(a, "kind")?, arg(a, "id")?);
        let skip = arg::<Option<u32>>(a, "skip")?.filter(|s| *s > 0);
        let genre: Option<String> = arg(a, "genre")?;
        let addon = self
            .addons
            .lock()
            .unwrap()
            .iter()
            .find(|x| x.transport_url == transport_url)
            .cloned()
            .ok_or("addon is not installed")?;
        let key = format!(
            "catalog|{transport_url}|{kind}|{id}|{}|{}",
            skip.unwrap_or(0),
            genre.as_deref().unwrap_or("")
        );
        let client = self.client.clone();
        let fetch = async move {
            let skip = skip.map(|s| s.to_string());
            let mut extra: Vec<(&str, &str)> = Vec::new();
            if let Some(g) = genre.as_deref() {
                extra.push(("genre", g));
            }
            if let Some(s) = skip.as_deref() {
                extra.push(("skip", s));
            }
            client
                .catalog(&addon, &kind, &id, &extra)
                .await
                .map_err(err)
        };
        let list: Vec<MetaPreview> = self
            .cached(key, CATALOG_MAX_AGE, Duration::ZERO, fetch)
            .await?;
        let sent = list.len();
        // A kids profile sees only what is rated for children (R-PROF-10).
        Ok(CatalogPage {
            items: self.kids_keep(list, title_ref).await,
            sent,
        })
    }

    /// A title page, from the first add-on that has it.
    pub(crate) async fn meta(self: &Rc<Self>, kind: String, id: String) -> Result<Meta, String> {
        // A title page opened directly (a link, Continue watching) is checked too.
        self.tmdb
            .check_kids_title(&self.store, self.profile(), &kind, &id)
            .await?;
        let addons = self.enabled_addons();
        let key = meta_key(&kind, &id, &addons);
        let client = self.client.clone();
        let fetch = async move {
            aggregate::first_meta(&client, &addons, &kind, &id)
                .await
                .map_err(err)
        };
        self.cached(key, META_MAX_AGE, META_WAIT, fetch).await
    }

    pub(crate) async fn search(&self, query: &str) -> Vec<SearchRow> {
        let query = query.trim();
        if query.is_empty() {
            return Vec::new();
        }
        let addons = self.enabled_addons();
        let mut rows = Vec::new();
        for (catalog, mut result) in aggregate::search(&self.client, &addons, query).await {
            if let Outcome::Ok { data } = &mut result.outcome {
                *data = self.kids_keep(std::mem::take(data), title_ref).await;
            }
            rows.push(SearchRow { catalog, result });
        }
        rows
    }

    /// The "For you" page: from what the browser keeps, or asking for new titles first.
    pub(crate) async fn for_you(&self, refresh: bool) -> Result<ForYou, String> {
        let (addons, profile) = (self.enabled_addons(), self.profile());
        let from = self.suggestion_sources(&addons);
        if refresh {
            for_you::refresh(from, profile).await.map_err(err)
        } else {
            for_you::answer(from, profile).await.map_err(err)
        }
    }

    pub(crate) async fn taste_starters(&self) -> Result<Vec<MetaPreview>, String> {
        let (addons, profile) = (self.enabled_addons(), self.profile());
        for_you::starters(self.suggestion_sources(&addons), profile)
            .await
            .map_err(err)
    }

    fn suggestion_sources<'a>(&'a self, addons: &'a [Addon]) -> Sources<'a> {
        Sources {
            store: &self.store,
            client: &self.client,
            addons,
            tmdb: &self.tmdb,
        }
    }

    /// The followed series' episodes of the last week and the next month (R-DESC-1).
    pub(crate) async fn calendar(&self) -> Result<Calendar, String> {
        let followed = self
            .store
            .lock()
            .unwrap()
            .followed_series(self.profile(), episodes::MAX_FOLLOWED)
            .map_err(err)?;
        // A kids profile follows only titles rated for children (R-PROF-10).
        let followed = self
            .kids_keep(followed, |s| TitleRef::new(&s.meta_type, &s.meta_id, None))
            .await;
        let addons = self.enabled_addons();
        let addons = &addons;
        let pages: Vec<(FollowedSeries, Meta)> = futures::stream::iter(followed)
            .map(|series| async move {
                let meta = self.title_page(addons, &series).await?;
                Some((series, meta))
            })
            .buffer_unordered(CALENDAR_PARALLEL)
            .filter_map(|x| async move { x })
            .collect()
            .await;
        Ok(episodes::calendar(&pages))
    }

    /// A series' title page for the calendar: the cached one while fresh, else asked again (at
    /// most once an hour, `episodes::should_ask_title_page`); an old copy when the add-ons
    /// can't answer now.
    async fn title_page(&self, addons: &[Addon], series: &FollowedSeries) -> Option<Meta> {
        let key = meta_key(&series.meta_type, &series.meta_id, addons);
        let asked_key = format!("metaasked|{key}");
        let (cached, asked) = {
            let st = self.store.lock().unwrap();
            (
                st.cache_get(&key).ok().flatten(),
                st.cache_get(&asked_key).ok().flatten(),
            )
        };
        let cached =
            cached.and_then(|(json, age)| Some((serde_json::from_str::<Meta>(&json).ok()?, age)));
        if !episodes::should_ask_title_page(
            cached.as_ref().map(|(_, age)| *age),
            asked.map(|(_, age)| age),
        ) {
            return cached.map(|(meta, _)| meta);
        }
        let _ = self.store.lock().unwrap().cache_put(&asked_key, "1");
        match aggregate::first_meta(&self.client, addons, &series.meta_type, &series.meta_id).await
        {
            Ok(meta) => {
                if let Ok(json) = serde_json::to_string(&meta) {
                    let _ = self.store.lock().unwrap().cache_put(&key, &json);
                }
                Some(meta)
            }
            Err(_) => cached.map(|(meta, _)| meta),
        }
    }
}
