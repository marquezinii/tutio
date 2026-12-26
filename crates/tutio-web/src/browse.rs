//! Browsing: catalogs, title pages, search and the calendar, cached in the database the way
//! the apps cache them (rows paint from the last good answer at once and refresh behind it).

use std::rc::Rc;
use std::time::Duration;

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use tutio_core::aggregate;
use tutio_core::calendar::{self, title_page_key};
use tutio_core::episodes::Calendar;
use tutio_core::for_you::tonight::{self, Tonight, Wish};
use tutio_core::for_you::{self, ForYou, Sources};
use tutio_core::search::{self, SearchResults};
use tutio_core::tmdb_service::TitleRef;
use tutio_core::types::{Meta, MetaPreview};
use tutio_core::{Addon, rt};

use crate::{Web, arg, err};

/// How long a catalog page is fresh.
const CATALOG_MAX_AGE: i64 = 15 * 60;
/// How long a title page is fresh.
const META_MAX_AGE: i64 = 6 * 3600;
/// An old title page can miss new episodes: the refresh gets a moment before the old copy is
/// shown.
const META_WAIT: Duration = Duration::from_millis(2500);

/// One page of a catalog: the titles shown, and how many the add-on sent (the next page's
/// `skip` counts those, also the ones a kids profile doesn't see).
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CatalogPage {
    pub(crate) items: Vec<MetaPreview>,
    pub(crate) sent: usize,
}

/// A title of a list, as the kids filter asks about it.
fn title_ref(m: &MetaPreview) -> TitleRef {
    TitleRef::new(&m.kind, &m.id, m.moviedb_id.as_deref())
}

impl Web {
    /// Serves the last good answer at once and refreshes it in the background when it is older
    /// than `max_age` seconds; fetches before answering only when nothing is cached yet. `wait`
    /// says, from its age in seconds, how long an old copy lets the refresh go first.
    pub(crate) async fn cached<T, F>(
        self: &Rc<Self>,
        key: String,
        max_age: i64,
        wait: fn(i64) -> Duration,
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
                let era = self.era.get();
                // The task saves the answer itself: past the wait it keeps running on its own.
                self.host.spawn(Box::pin(async move {
                    let Ok(fresh) = fetch.await else { return };
                    // Not in the database of whoever came after a sign-out.
                    if era == web.era.get()
                        && let Ok(json) = serde_json::to_string(&fresh)
                    {
                        let _ = web.store.lock().unwrap().cache_put(&key, &json);
                    }
                    let _ = tx.send(fresh);
                }));
                let wait = wait(age);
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
            .cached(key, CATALOG_MAX_AGE, aggregate::catalog_wait, fetch)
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
        let key = title_page_key(&kind, &id, &addons);
        let client = self.client.clone();
        let fetch = async move {
            aggregate::first_meta(&client, &addons, &kind, &id)
                .await
                .map_err(err)
        };
        self.cached(key, META_MAX_AGE, |_| META_WAIT, fetch).await
    }

    /// Every add-on that searches, the most relevant first, and the title that stands out
    /// (R-DESC-4; the rules are `tutio_core::search`'s).
    pub(crate) async fn search(&self, query: &str) -> SearchResults {
        let addons = self.enabled_addons();
        let (tmdb, store) = (&self.tmdb, &self.store);
        search::search(&self.client, &addons, tmdb, store, self.profile(), query).await
    }

    /// The "For you" page: from what the browser keeps, or asking for new titles first.
    pub(crate) async fn for_you(&self, refresh: bool) -> Result<ForYou, String> {
        let (addons, profile) = (self.enabled_addons(), self.profile());
        let from = self.title_sources(&addons);
        if refresh {
            for_you::refresh(from, profile).await.map_err(err)
        } else {
            for_you::answer(from, profile).await.map_err(err)
        }
    }

    /// Titles for tonight (R-DESC-16), the same two ways.
    pub(crate) async fn tonight(&self, wish: Wish, refresh: bool) -> Result<Tonight, String> {
        let (addons, profile) = (self.enabled_addons(), self.profile());
        let from = self.title_sources(&addons);
        if refresh {
            tonight::refresh(from, profile, wish).await.map_err(err)
        } else {
            tonight::answer(from, profile, wish).await.map_err(err)
        }
    }

    pub(crate) async fn taste_starters(&self) -> Result<Vec<MetaPreview>, String> {
        let (addons, profile) = (self.enabled_addons(), self.profile());
        for_you::starters(self.title_sources(&addons), profile)
            .await
            .map_err(err)
    }

    fn title_sources<'a>(&'a self, addons: &'a [Addon]) -> Sources<'a> {
        Sources {
            store: &self.store,
            client: &self.client,
            addons,
            tmdb: &self.tmdb,
        }
    }

    /// The followed series' episodes of the last week and the next month (R-DESC-1); with
    /// `retry`, series that couldn't be loaded a moment ago too.
    pub(crate) async fn calendar(&self, retry: bool) -> Result<Calendar, String> {
        let (addons, profile) = (self.enabled_addons(), self.profile());
        calendar::calendar(self.title_sources(&addons), profile, retry)
            .await
            .map_err(err)
    }
}
