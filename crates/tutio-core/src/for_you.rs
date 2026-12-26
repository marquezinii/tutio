//! The Discover page's "For you" (R-DESC-5, R-DESC-7 to R-DESC-10): gathers the titles a profile's taste is
//! worked out from and the ones it could like, and asks [`crate::taste`] for the page. Every app
//! (`tutio-shell`, `tutio-web`) calls these functions; the rules are here and there.
//!
//! Two steps, so the page paints at once and works offline:
//!
//! - [`answer`] reads only this device: the profile's history as it is now, and the titles
//!   gathered before ([`Pool`]). What was watched, saved or refused a second ago already counts.
//! - [`refresh`] asks the add-ons and, when it may be asked, TMDB, for titles that fit
//!   ([`plan`]), keeps them, and answers again.
//!
//! What leaves the device: the requests an add-on gets when somebody browses (a catalog by
//! genre, a title's page) and, with "Titles and posters in your language" on, questions to TMDB
//! about a few titles the profile liked, someone in them, and one or two lists by genre, decade
//! or language. Never the history, the weights, or whose they are.

pub mod tonight;

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::time::Duration;

use futures::StreamExt;
use serde::{Deserialize, Serialize};

use crate::addon::Resource;
use crate::aggregate::{self, DiscoverCatalog};
use crate::clock::{date_secs, now};
use crate::error::Result;
use crate::rt;
use crate::store::{Store, TasteMark};
use crate::taste::suggest::{self, Candidate, Known, Page};
use crate::taste::{self, Evidence, Facts, Opinion, Taste, TitleHistory, genres};
use crate::tmdb::{Listed, Mix};
use crate::tmdb_service::{KidsBlock, TitleRef, TmdbService};
use crate::types::{Meta, MetaPreview};
use crate::{Addon, AddonClient};

/// Title pages asked for per refresh, for titles of the history nothing is known about. The
/// strongest go first; a long imported history is learnt over a few visits.
const PAGES: usize = 30;
const PAGES_PARALLEL: usize = 4;
/// How long the pages may hold the page back: what came by then is kept.
const PAGES_DEADLINE: Duration = Duration::from_secs(6);
/// Catalog pages asked for per refresh; fewer when TMDB answers too.
const CATALOGS: usize = 14;
const CATALOGS_WITH_TMDB: usize = 9;
const CATALOGS_PARALLEL: usize = 5;
const CATALOG_LIMIT: Duration = Duration::from_secs(6);
/// The profile's titles TMDB is asked for more like.
const SEEDS: usize = 5;
/// TMDB titles whose IMDb id is looked up per refresh, best first (each is asked once).
const LOOKUPS: usize = 60;
/// Titles kept to suggest from. A kids profile's are fewer: each needs its age rating.
const POOL: usize = 400;
const POOL_KIDS: usize = 120;
/// Titles of the history a kids profile's page goes by (each needs its rating too).
const EVIDENCE_KIDS: usize = 60;
/// After this long the gathered titles are asked again.
const MAX_AGE: i64 = 24 * 3600;
/// The titles to pick from are the same for everybody on the device, for a week.
const STARTERS_MAX_AGE: i64 = 7 * 24 * 3600;
/// Titles offered to pick from.
const STARTERS: usize = 30;
/// A synopsis longer than this is cut in what is kept: only the best match shows it.
const MAX_SYNOPSIS: usize = 500;

/// What the page needs from the app around it.
#[derive(Clone, Copy)]
pub struct Sources<'a> {
    pub store: &'a Mutex<Store>,
    pub client: &'a AddonClient,
    /// Installed and enabled, in the person's order.
    pub addons: &'a [Addon],
    pub tmdb: &'a TmdbService,
}

/// The titles gathered for a profile.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Pool {
    candidates: Vec<Candidate>,
    /// The profile's titles they were gathered around.
    seeds: Vec<String>,
    /// Titles of the history whose page nobody had, or says nothing about taste: not a reason
    /// to ask again at every visit.
    unknown: Vec<String>,
    /// The add-ons that were on ([`Sources::addon_list`]): what one gave goes with it.
    addons: Vec<String>,
    /// Gathered while the profile was a kids profile.
    kids: bool,
}

/// Why the page should be asked again ([`refresh`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Stale {
    /// Nothing was gathered for this profile yet.
    Never,
    /// The profile liked something since that nothing was gathered around, or the add-ons
    /// aren't the same any more.
    Taste,
    /// It is a day old.
    Age,
}

/// The "For you" page of a profile.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ForYou {
    #[serde(flatten)]
    pub page: Page,
    pub stale: Option<Stale>,
    /// Asked, and nobody answered: what shows is what was kept.
    pub offline: bool,
    /// No add-on that lists titles is on: there is nowhere to take suggestions from.
    pub no_catalogs: bool,
    /// It went through a kids profile's filter. The interface may still think otherwise for a
    /// moment after a sync: what it keeps in memory goes by this.
    pub kids: bool,
    /// A kids profile that can be shown nothing, and why (`KidsStatus::blocked`).
    pub blocked: Option<KidsBlock>,
}

/// A profile's titles and taste, read from the store.
struct Reading {
    history: Vec<TitleHistory>,
    evidence: Vec<Evidence>,
    taste: Taste,
    /// The evidence went through a kids profile's filter.
    kids: bool,
}

/// Good to a day around New Year, which is all it is used for.
fn this_year() -> u16 {
    u16::try_from(1970 + now() / 31_556_952).unwrap_or(u16::MAX)
}

impl Sources<'_> {
    fn is_kids(&self, profile: i64) -> bool {
        self.tmdb.kids_status(self.store, profile).kids
    }

    /// The history and what it says, with what is known about its titles so far. A kids
    /// profile's goes through its filter as well: a reason names a title.
    async fn read(&self, profile: i64) -> Result<Reading> {
        let (history, mut evidence) = {
            let store = self.store.lock().unwrap();
            let history = store.taste_history(profile)?;
            let facts = store.title_facts()?;
            let evidence = taste::weigh(&history, |id| facts.get(id), now());
            (history, evidence)
        };
        let kids = self.is_kids(profile);
        if kids {
            evidence.truncate(EVIDENCE_KIDS);
            evidence = self
                .tmdb
                .kids_keep(self.store, profile, evidence, |e| {
                    TitleRef::new(&e.kind, &e.id, None)
                })
                .await;
        }
        let taste = Taste::read(&evidence);
        Ok(Reading {
            history,
            evidence,
            taste,
            kids,
        })
    }

    fn pool(&self, profile: i64) -> Option<(Pool, i64)> {
        let (json, age) = self.store.lock().unwrap().taste_pool(profile).ok()??;
        Some((serde_json::from_str(&json).ok()?, age))
    }

    /// Whether some add-on has the pages of titles like this one.
    pub(crate) fn describes(&self, kind: &str, id: &str) -> bool {
        (self.addons.iter()).any(|a| a.supports(Resource::Meta, kind, id))
    }

    fn catalogs(&self) -> Vec<DiscoverCatalog> {
        aggregate::discover_catalogs(self.addons)
    }

    /// Which add-ons are on, whatever their order: another order takes nobody's titles away.
    fn addon_list(&self) -> Vec<String> {
        let mut list: Vec<String> = self
            .addons
            .iter()
            .map(|a| a.transport_url.clone())
            .collect();
        list.sort_unstable();
        list
    }
}

/// What a profile already has something to do with.
fn known_to(reading: &Reading) -> Known {
    let years: HashMap<&str, Option<u16>> = reading
        .evidence
        .iter()
        .map(|e| (e.id.as_str(), e.facts.year))
        .collect();
    let mut known = Known::default();
    for h in &reading.history {
        let year = years.get(h.id.as_str()).copied().flatten();
        known.add(&h.id, &h.name, &h.kind, year);
    }
    known
}

/// Whether what was gathered still answers for the taste and the add-ons as they are now.
fn staleness(reading: &Reading, pool: Option<&(Pool, i64)>, addons: &[String]) -> Option<Stale> {
    let Some((pool, age)) = pool else {
        return Some(Stale::Never);
    };
    let has = |list: &[String], id: &str| list.iter().any(|x| x == id);
    let new_seed = suggest::seeds(&reading.evidence, &reading.taste, 3)
        .iter()
        .any(|e| !has(&pool.seeds, &e.id));
    let unread = reading
        .evidence
        .iter()
        .filter(|e| e.liked())
        .take(10)
        .any(|e| e.facts.is_empty() && !has(&pool.unknown, &e.id));
    if new_seed || unread || pool.addons != addons {
        Some(Stale::Taste)
    } else if *age > MAX_AGE {
        Some(Stale::Age)
    } else {
        None
    }
}

/// The page from what this device has, without asking anybody for titles (a kids profile's
/// filter may still ask TMDB for a rating it doesn't have).
pub async fn answer(from: Sources<'_>, profile: i64) -> Result<ForYou> {
    // A sync can put the kids mark on or take it off while a rating is waited for: half of the
    // page would be filtered and the other half not. It is made again, once.
    for _ in 0..2 {
        if let Some(page) = answer_once(from, profile).await? {
            return Ok(page);
        }
    }
    // Changed again meanwhile: nothing to show, and the page asks again.
    let status = from.tmdb.kids_status(from.store, profile);
    Ok(ForYou {
        page: suggest::page(&[], &Taste::read(&[]), &[], &Known::default(), this_year()),
        stale: Some(Stale::Never),
        offline: false,
        no_catalogs: from.catalogs().is_empty(),
        kids: status.kids,
        blocked: status.blocked,
    })
}

/// `None`: the kids mark changed before the page was ready.
async fn answer_once(from: Sources<'_>, profile: i64) -> Result<Option<ForYou>> {
    let blocked = from.tmdb.kids_status(from.store, profile).blocked;
    let reading = from.read(profile).await?;
    // Gathered before the kids mark was put on or taken off: not this profile's any more.
    let pool = from
        .pool(profile)
        .filter(|(pool, _)| pool.kids == reading.kids);
    let stale = staleness(&reading, pool.as_ref(), &from.addon_list());
    let candidates = pool.map(|(p, _)| p.candidates).unwrap_or_default();
    let candidates = from
        .tmdb
        .kids_keep(from.store, profile, candidates, |c| {
            TitleRef::new(&c.meta.kind, &c.meta.id, c.meta.moviedb_id.as_deref())
        })
        .await;
    if from.is_kids(profile) != reading.kids {
        return Ok(None);
    }
    let page = suggest::page(
        &reading.evidence,
        &reading.taste,
        &candidates,
        &known_to(&reading),
        this_year(),
    );
    Ok(Some(ForYou {
        page,
        stale,
        offline: false,
        no_catalogs: from.catalogs().is_empty(),
        kids: reading.kids,
        blocked,
    }))
}

/// Learns what is missing about the profile's titles, gathers new ones that fit its taste,
/// and answers. Whatever can't be reached costs only itself; with nobody answering, what was
/// kept stays and the page says it is offline.
pub async fn refresh(from: Sources<'_>, profile: i64) -> Result<ForYou> {
    if from.tmdb.kids_status(from.store, profile).blocked.is_some() {
        return answer(from, profile).await;
    }
    let learnt = learn(from, profile).await?;
    let reading = from.read(profile).await?;
    if reading.taste.known < suggest::COLD_BELOW {
        // Nothing to look for yet: the page asks for a few titles first ([`starters`]).
        let mut page = answer(from, profile).await?;
        page.offline = learnt.asked > 0 && learnt.answered == 0;
        return Ok(page);
    }
    let kids = reading.kids;
    let known = known_to(&reading);
    let with_tmdb = from.tmdb.may_suggest(from.store);
    let seeds = suggest::seeds(&reading.evidence, &reading.taste, SEEDS);
    let catalogs = from.catalogs();
    let max = if with_tmdb {
        CATALOGS_WITH_TMDB
    } else {
        CATALOGS
    };
    let asks = plan(&reading.taste, &catalogs, kids, max);
    let (listed, suggested) =
        futures::join!(from_catalogs(from, &catalogs, &asks, &known), async {
            if with_tmdb {
                from_tmdb(from, &reading, &seeds, &known).await
            } else {
                Gathered::default()
            }
        });
    let asked = listed.asked + suggested.asked;
    let answered = listed.answered + suggested.answered;
    let mut all = Merged::default();
    all.extend(listed.candidates);
    all.extend(suggested.candidates);
    let addons = from.addon_list();
    let old = from
        .pool(profile)
        .map(|(p, _)| p)
        .filter(|p| p.kids == kids);
    let others = old.as_ref().is_some_and(|p| p.addons != addons);
    if answered < asked && !others {
        // Somebody didn't answer: what they gave last time still stands. Not with other add-ons:
        // nobody knows which title came from the one that is gone.
        all.extend(old.map(|p| p.candidates).unwrap_or_default());
    }
    // Gathered for a kids profile that no longer is one (or the other way round): not kept, so
    // the next answer asks for its own. The last add-on gone leaves nobody to ask, and nothing.
    if (answered > 0 || asked == 0 && others) && from.is_kids(profile) == kids {
        let candidates = suggest::best_of(
            all.0,
            &reading.evidence,
            &reading.taste,
            &known,
            if kids { POOL_KIDS } else { POOL },
        );
        let pool = Pool {
            candidates,
            seeds: seeds.iter().map(|e| e.id.clone()).collect(),
            unknown: learnt.unknown,
            addons,
            kids,
        };
        let json = serde_json::to_string(&pool)?;
        let store = from.store.lock().unwrap();
        // A profile deleted meanwhile has nowhere to keep it, and nobody to show it to.
        let _ = store.put_taste_pool(profile, &json);
        let _ = store.prune_title_facts();
    }
    let mut page = answer(from, profile).await?;
    page.offline = asked > 0 && answered == 0;
    if page.stale == Some(Stale::Taste) && answered > 0 && page.kids == kids {
        // Just gathered: what is still missing waits for the next visit.
        page.stale = None;
    }
    Ok(page)
}

/// Where the titles to pick from are kept, for the add-ons in `order` (a kids profile's apart).
fn starters_key(kids: bool, order: &str) -> String {
    format!("starters|{}|{order}", u8::from(kids))
}

/// Where a list most catalogs are missing from is kept: it serves, but the next visit asks for a
/// better one.
fn poor_key(key: &str) -> String {
    format!("starters|poor|{key}")
}

/// The titles to pick from as the catalogs gave them, kept for a week, and who was asked now.
async fn starter_list(from: Sources<'_>, kids: bool) -> Result<(tonight::Asked, Vec<Candidate>)> {
    let catalogs = from.catalogs();
    let order: Vec<&str> = from
        .addons
        .iter()
        .map(|a| a.transport_url.as_str())
        .collect();
    let key = starters_key(kids, &order.join(","));
    let cached = from.store.lock().unwrap().cache_get(&key)?;
    let kept = cached.and_then(|(json, age)| {
        let list: Vec<Candidate> = serde_json::from_str(&json).ok()?;
        Some((list, age))
    });
    let mut asked = tonight::Asked::default();
    let candidates = match kept {
        Some((list, age)) if age <= STARTERS_MAX_AGE => list,
        kept => {
            let asks = starter_plan(&catalogs, kids);
            let found = from_catalogs(from, &catalogs, &asks, &Known::default()).await;
            asked.add(found.asked, found.answered);
            let mut all = Merged::default();
            all.extend(found.candidates);
            let most = found.answered * 2 > found.asked && !all.0.is_empty();
            match kept {
                Some((list, _)) if !most => list,
                _ => {
                    // As the catalogs gave it: the kids filter runs on the way out, never before
                    // this, so what is kept is the same whatever the mark does meanwhile. A pick
                    // is looked up in a poor list too ([`remember`]).
                    let key = if most { key } else { poor_key(&key) };
                    if let Ok(json) = serde_json::to_string(&all.0) {
                        let _ = from.store.lock().unwrap().cache_put(&key, &json);
                    }
                    all.0
                }
            }
        }
    };
    Ok((asked, candidates))
}

/// Titles to pick from ("titles you like"): varied and well known, the same for everybody on
/// this device but for what a profile already turned down (and a kids profile's filter).
pub async fn starters(from: Sources<'_>, profile: i64) -> Result<Vec<MetaPreview>> {
    let kids = from.is_kids(profile);
    let (_, candidates) = starter_list(from, kids).await?;
    let refused: HashSet<String> = from
        .store
        .lock()
        .unwrap()
        .taste_marks(profile)?
        .into_iter()
        .filter(|m| m.opinion == Opinion::NotInterested)
        .map(|m| m.meta_id)
        .collect();
    let candidates: Vec<Candidate> = candidates
        .into_iter()
        .filter(|c| !refused.contains(&c.meta.id))
        .collect();
    // A kids profile loses the ones not rated for children: more go in, so enough come out.
    let max = STARTERS * if kids { 3 } else { 1 };
    let first = suggest::starters(&candidates, this_year(), max);
    let mut list = from
        .tmdb
        .kids_keep(from.store, profile, first, |m| {
            TitleRef::new(&m.kind, &m.id, m.moviedb_id.as_deref())
        })
        .await;
    list.truncate(STARTERS);
    Ok(list)
}

/// What the profile said about titles, the last ones first, to show them ("titles you like",
/// "not interested"). Through a kids profile's filter, like every list of titles: it may have
/// said it before it was one, or have it from a backup. What is hidden is still kept
/// ([`Store::taste_marks`], for the backup and for the day the kids mark comes off).
pub async fn marks(
    store: &Mutex<Store>,
    tmdb: &TmdbService,
    profile: i64,
) -> Result<Vec<TasteMark>> {
    let list = store.lock().unwrap().taste_marks(profile)?;
    let title = |m: &TasteMark| TitleRef::new(&m.meta_type, &m.meta_id, None);
    Ok(tmdb.kids_keep(store, profile, list, title).await)
}

/// Records what the profile says about a title (R-DESC-8): the page drops it, or goes by it,
/// from the next answer on.
pub fn say(store: &Store, profile: i64, mark: &TasteMark) -> Result<()> {
    remember(store, profile, &mark.meta_id)?;
    store.set_taste_mark(profile, mark)
}

/// Remembers what was gathered about `id` before the page drops it: "not interested" pushes
/// similar titles down, and a pick counts, only when it is known what the title is like.
fn remember(store: &Store, profile: i64, id: &str) -> Result<()> {
    if store.title_facts()?.contains_key(id) {
        return Ok(());
    }
    let gathered = store
        .taste_pool(profile)?
        .and_then(|(json, _)| serde_json::from_str::<Pool>(&json).ok())
        .map(|p| p.candidates)
        .unwrap_or_default();
    let offered = store
        .cached_starters()?
        .into_iter()
        .filter_map(|json| serde_json::from_str::<Vec<Candidate>>(&json).ok())
        .flatten();
    match gathered
        .into_iter()
        .chain(offered)
        .find(|c| c.meta.id == id)
    {
        Some(c) => store.put_title_facts(id, &c.facts),
        None => Ok(()),
    }
}

/// What [`learn`] asked for, how much of it was answered, and the titles nobody could tell
/// anything about.
struct Learnt {
    asked: usize,
    answered: usize,
    unknown: Vec<String>,
}

/// Reads what isn't known yet about the profile's strongest titles: from the title pages this
/// device keeps, then from the add-ons. A page saved since a title was read is read again: a
/// series that was finished may have a new season.
async fn learn(from: Sources<'_>, profile: i64) -> Result<Learnt> {
    let mut unknown = Vec::new();
    let missing: Vec<(String, String)> = {
        let store = from.store.lock().unwrap();
        let history = store.taste_history(profile)?;
        let facts = store.title_facts()?;
        let mut missing = Vec::new();
        for e in taste::weigh(&history, |id| facts.get(id), now()) {
            let page = store
                .unread_title_page(&e.kind, &e.id)?
                .and_then(|json| serde_json::from_str::<Meta>(&json).ok());
            let known = facts.get(&e.id);
            let read = match (known, page) {
                (Some(old), Some(page)) => {
                    let mut new = Facts::of(&page);
                    new.fill(old);
                    Some(new)
                }
                (Some(_), None) => None,
                // Older versions saved pages without their country: read from one, it would be
                // missing for good.
                (None, Some(page)) if page.country.is_some() => Some(Facts::of(&page)),
                // One no add-on describes (its own was removed) would take a place in every
                // refresh; installing one that does makes the page ask again.
                (None, _) if !from.describes(&e.kind, &e.id) => {
                    unknown.push(e.id);
                    continue;
                }
                (None, _) => {
                    missing.push((e.kind, e.id));
                    continue;
                }
            };
            if let Some(new) = &read {
                store.put_title_facts(&e.id, new)?;
            }
            if read.as_ref().or(known).is_some_and(Facts::is_empty) {
                unknown.push(e.id);
            }
        }
        missing
    };
    let asked: Vec<(String, String)> = missing.into_iter().take(PAGES).collect();
    // Who answered, and whether the page says something about taste.
    let told = Mutex::new(HashMap::new());
    let work = futures::stream::iter(asked.clone())
        .map(|(kind, id)| {
            let told = &told;
            async move {
                let page = aggregate::first_meta(from.client, from.addons, &kind, &id).await;
                if let Ok(meta) = page {
                    let facts = Facts::of(&meta);
                    let _ = from.store.lock().unwrap().put_title_facts(&id, &facts);
                    told.lock().unwrap().insert(id, !facts.is_empty());
                }
            }
        })
        .buffer_unordered(PAGES_PARALLEL)
        .collect::<Vec<()>>();
    let _ = rt::timeout(PAGES_DEADLINE, work).await;
    let told = told.into_inner().unwrap();
    let count = asked.len();
    let ids = asked.into_iter().map(|(_, id)| id);
    unknown.extend(ids.filter(|id| told.get(id) != Some(&true)));
    Ok(Learnt {
        asked: count,
        answered: told.len(),
        unknown,
    })
}

/// One catalog page to ask for: which catalog (its place in the list given) and the genre as
/// that add-on writes it.
#[derive(Debug, Clone, PartialEq)]
pub struct Ask {
    pub catalog: usize,
    pub genre: Option<String>,
}

/// The catalogs of `kind` that list a genre, with their own word for it.
fn of_genre<'a>(
    catalogs: &'a [DiscoverCatalog],
    kind: &'a str,
    genre: &'a str,
) -> impl Iterator<Item = Ask> + 'a {
    catalogs
        .iter()
        .enumerate()
        .filter(move |(_, c)| c.kind == kind)
        .filter_map(move |(catalog, c)| {
            // Its own option for exactly this genre, else one that includes it.
            let exact = c.genres.iter().find(|g| genres::read(g) == [genre]);
            let option =
                exact.or_else(|| c.genres.iter().find(|g| genres::read(g).contains(&genre)))?;
            Some(Ask {
                catalog,
                genre: Some(option.clone()),
            })
        })
}

/// The first catalog of `kind` that needs no filter: what is popular there.
fn popular(catalogs: &[DiscoverCatalog], kind: &str) -> Option<Ask> {
    catalogs
        .iter()
        .position(|c| c.kind == kind && !c.genre_required)
        .map(|catalog| Ask {
            catalog,
            genre: None,
        })
}

fn push(asks: &mut Vec<Ask>, new: impl IntoIterator<Item = Ask>, max: usize) {
    for ask in new {
        if asks.len() < max && !asks.contains(&ask) {
            asks.push(ask);
        }
    }
}

/// Which catalog pages could hold what this taste likes: what is popular, and the genres that
/// pull most, for films and series, at most `max` pages.
pub fn plan(taste: &Taste, catalogs: &[DiscoverCatalog], kids: bool, max: usize) -> Vec<Ask> {
    let mut asks = Vec::new();
    let mut kinds = ["movie", "series"];
    if taste.kind("series") > taste.kind("movie") {
        kinds.reverse();
    }
    let mut wanted: Vec<&str> = taste.top_genres().into_iter().take(5).collect();
    if kids {
        // What is popular is mostly not for children: ask where they are.
        for g in ["Animation", "Family"] {
            if !wanted.contains(&g) {
                wanted.push(g);
            }
        }
    } else {
        for kind in kinds {
            push(&mut asks, popular(catalogs, kind), max);
        }
    }
    // The strongest genre in every list first, then the next one.
    for genre in wanted {
        for kind in kinds {
            push(&mut asks, of_genre(catalogs, kind, genre).take(2), max);
        }
    }
    asks
}

/// Catalog pages for people we know nothing about: a bit of everything.
fn starter_plan(catalogs: &[DiscoverCatalog], kids: bool) -> Vec<Ask> {
    let mut asks = Vec::new();
    if kids {
        for genre in ["Animation", "Family", "Adventure", "Fantasy"] {
            for kind in ["movie", "series"] {
                push(&mut asks, of_genre(catalogs, kind, genre).take(1), CATALOGS);
            }
        }
        return asks;
    }
    for kind in ["movie", "series"] {
        push(&mut asks, popular(catalogs, kind), CATALOGS);
    }
    let varied = [
        "Crime",
        "Comedy",
        "Animation",
        "Horror",
        "Romance",
        "Sci-Fi",
        "Documentary",
        "Action",
        "Drama",
        "Thriller",
        "Fantasy",
        "History",
    ];
    for (i, genre) in varied.into_iter().enumerate() {
        let kind = if i % 2 == 0 { "series" } else { "movie" };
        push(&mut asks, of_genre(catalogs, kind, genre).take(1), CATALOGS);
    }
    asks
}

/// What was asked, what came back, and the titles in it.
#[derive(Default)]
struct Gathered {
    asked: usize,
    answered: usize,
    candidates: Vec<Candidate>,
}

/// The same title from two lists is one candidate that knows what both said.
#[derive(Default)]
struct Merged(Vec<Candidate>);

impl Merged {
    fn extend(&mut self, more: Vec<Candidate>) {
        let mut at: HashMap<String, usize> = self
            .0
            .iter()
            .enumerate()
            .map(|(i, c)| (c.meta.id.clone(), i))
            .collect();
        for c in more {
            match at.get(&c.meta.id) {
                Some(&i) => self.0[i].join(c),
                None => {
                    at.insert(c.meta.id.clone(), self.0.len());
                    self.0.push(c);
                }
            }
        }
    }
}

/// A catalog's items as candidates: the first ones are the best known.
pub fn listed(metas: Vec<Meta>, genre: Option<&str>) -> Vec<Candidate> {
    let n = metas.len().max(1) as f64;
    let top = if genre.is_none() { 1.0 } else { 0.85 };
    metas
        .into_iter()
        .enumerate()
        .map(|(i, m)| {
            let mut facts = Facts::of(&m);
            if facts.genres.is_empty() {
                // An add-on that doesn't say: it listed it under this one.
                facts.genres = genre.map(|g| genres::read_all(&[g])).unwrap_or_default();
            }
            let mut meta = m.preview;
            if let Some(text) = meta.description.as_mut()
                && let Some((cut, _)) = text.char_indices().nth(MAX_SYNOPSIS)
            {
                text.truncate(cut);
                text.push('…');
            }
            Candidate {
                meta,
                facts,
                fame: top * (1.0 - 0.7 * i as f64 / n),
                after: Vec::new(),
            }
        })
        .collect()
}

/// Asks for `asks`. A page made mostly of titles the profile already knows is followed by the
/// next one, when the catalog has pages.
async fn from_catalogs(
    from: Sources<'_>,
    catalogs: &[DiscoverCatalog],
    asks: &[Ask],
    known: &Known,
) -> Gathered {
    let one = |ask: &Ask| {
        let c = &catalogs[ask.catalog];
        let genre = ask.genre.clone();
        async move {
            let addon = from
                .addons
                .iter()
                .find(|a| a.transport_url == c.transport_url)?;
            let ask = |extra: Vec<(&'static str, String)>| async move {
                let extra: Vec<(&str, &str)> =
                    extra.iter().map(|(k, v)| (*k, v.as_str())).collect();
                from.client
                    .catalog_full(addon, &c.kind, &c.id, &extra, CATALOG_LIMIT)
                    .await
                    .ok()
            };
            let by_genre: Vec<(&'static str, String)> =
                genre.iter().map(|g| ("genre", g.clone())).collect();
            let mut metas = ask(by_genre.clone()).await?;
            let sent = metas.len();
            let old = metas
                .iter()
                .filter(|m| {
                    let year = taste::year_of(m.preview.release_info.as_deref());
                    known.has(&m.preview, year)
                })
                .count();
            if c.paged && old * 2 > sent {
                let mut next = by_genre;
                next.push(("skip", sent.to_string()));
                metas.extend(ask(next).await.unwrap_or_default());
            }
            // Dated in the future: nothing to watch yet. Without a date, nobody says it isn't out.
            let today = now();
            let out = |m: &Meta| m.released.as_deref().and_then(date_secs) <= Some(today);
            metas.retain(out);
            Some(listed(metas, genre.as_deref()))
        }
    };
    let pages: Vec<Option<Vec<Candidate>>> = futures::stream::iter(asks)
        .map(one)
        .buffered(CATALOGS_PARALLEL)
        .collect()
        .await;
    Gathered {
        asked: asks.len(),
        answered: pages.iter().filter(|p| p.is_some()).count(),
        candidates: pages.into_iter().flatten().flatten().collect(),
    }
}

/// A title of TMDB's lists as a candidate, still under TMDB's id.
fn suggested(media: &str, l: &Listed, after: Option<&str>, today: i64) -> Option<Candidate> {
    // Not out yet, or without a date: nothing to watch.
    if date_secs(l.released()?)? > today {
        return None;
    }
    let mut meta = l.preview(media, &format!("tmdb:{media}:{}", l.id))?;
    meta.genres = genres::from_tmdb(&l.genre_ids);
    let facts = Facts {
        genres: meta.genres.clone(),
        year: taste::year_of(meta.release_info.as_deref()),
        // TMDB has its own code for Cantonese.
        origin: l
            .original_language
            .as_deref()
            .map(|o| if o == "cn" { "zh" } else { o }.to_owned()),
        ..Facts::default()
    };
    Some(Candidate {
        meta,
        facts,
        // 20,000 votes is everybody's film; 50 is a rarity.
        fame: ((l.vote_count as f64 + 1.0).ln() / 20_000f64.ln()).min(1.0),
        after: after.map(str::to_owned).into_iter().collect(),
    })
}

/// The lists worth asking TMDB for, for the kind of title the profile watches most: its
/// strongest genre (in its decade, when one stands out), and the language it goes for.
fn mixes(taste: &Taste) -> Vec<Mix> {
    let series = taste.kind("series") > taste.kind("movie");
    let kind = if series { "series" } else { "movie" };
    let mut out = Vec::new();
    let genre = taste
        .top_genres()
        .into_iter()
        .find_map(|g| genres::to_tmdb(g, series));
    if let Some(genre) = genre {
        out.push(Mix {
            kind: kind.to_owned(),
            genres: vec![genre],
            decade: taste.top_decade(),
            ..Mix::default()
        });
    }
    if let Some(origin) = taste.top_origin() {
        out.push(Mix {
            kind: kind.to_owned(),
            language: Some(origin.to_owned()),
            ..Mix::default()
        });
    }
    out
}

/// Asks TMDB: what it recommends after the profile's strongest titles, more with the person
/// it comes back to most, and one or two lists. Only titles with an IMDb id stay (the id the
/// add-ons play by, ADR 0006).
async fn from_tmdb(
    from: Sources<'_>,
    reading: &Reading,
    seeds: &[&Evidence],
    known: &Known,
) -> Gathered {
    let today = now();
    let (tmdb, store) = (from.tmdb, from.store);
    // Not about a kind TMDB doesn't have (an add-on's "anime"): it would never answer.
    let seeds = seeds
        .iter()
        .filter_map(|e| Some((e, crate::tmdb::media(&e.kind)?)));
    let after = futures::future::join_all(seeds.map(|(e, media)| async move {
        let title = TitleRef::new(&e.kind, &e.id, None);
        let list = tmdb.recommended(store, &title).await?;
        let found = list
            .iter()
            .filter_map(|l| suggested(media, l, Some(&e.id), today));
        Some(found.collect::<Vec<_>>())
    }));
    let wanted = mixes(&reading.taste);
    let mixed = futures::future::join_all(wanted.iter().map(|mix| async move {
        let list = tmdb.mixed(store, mix).await?;
        let media = crate::tmdb::media(&mix.kind)?;
        let found = list.iter().filter_map(|l| suggested(media, l, None, today));
        Some(found.collect::<Vec<_>>())
    }));
    let people = reading.taste.top_people();
    let with = futures::future::join_all(people.first().map(|p| async move {
        let title = &reading.evidence[*p.titles.first()?];
        let title = TitleRef::new(&title.kind, &title.id, None);
        let list = tmdb.titles_with(store, &p.name, &title).await?;
        let found = list.iter().filter_map(|(media, l)| {
            let mut c = suggested(media, l, None, today)?;
            // Known for sure: it comes from their own credits, and is what they did in this one.
            if l.job.as_deref() == Some("Director") {
                c.facts.director = vec![p.name.clone()];
            }
            if l.job.is_none() || l.character.is_some() {
                c.facts.cast = vec![p.name.clone()];
            }
            Some(c)
        });
        Some(found.collect::<Vec<_>>())
    }));
    let (after, mixed, with) = futures::join!(after, mixed, with);
    let lists: Vec<Option<Vec<Candidate>>> = after.into_iter().chain(with).chain(mixed).collect();
    let (asked, answered) = (lists.len(), lists.iter().filter(|l| l.is_some()).count());
    let mut all = Merged::default();
    for list in lists.into_iter().flatten() {
        all.extend(list);
    }
    let best = suggest::best_of(all.0, &reading.evidence, &reading.taste, known, LOOKUPS);
    Gathered {
        asked,
        answered,
        candidates: with_imdb_ids(from, best).await,
    }
}

/// TMDB's titles under their IMDb id, without the ones that have none.
async fn with_imdb_ids(from: Sources<'_>, titles: Vec<Candidate>) -> Vec<Candidate> {
    let ids: Vec<(&'static str, u64)> = titles
        .iter()
        .map(|c| {
            let media = if c.meta.kind == "series" {
                "tv"
            } else {
                "movie"
            };
            let id = c.meta.moviedb_id.as_deref().and_then(|id| id.parse().ok());
            (media, id.unwrap_or(0))
        })
        .collect();
    let imdb = from.tmdb.imdb_ids(from.store, ids).await;
    titles
        .into_iter()
        .zip(imdb)
        .filter_map(|(mut c, id)| {
            c.meta.id = id?;
            Some(c)
        })
        .collect()
}

#[cfg(test)]
mod tests;
