//! Tonight (R-DESC-16): brings [`crate::taste::tonight`] what is at hand for an evening. Two
//! steps, like "For you" itself:
//!
//! - [`answer`] reads only this device: what "For you" gathered, the lists kept for a mood, the
//!   library, the lists and "Continue watching";
//! - [`refresh`] asks for what is missing: "For you"'s own titles when they are old, a mood's
//!   lists, and the pages of a few titles whose length nobody said yet.
//!
//! What leaves the device is what already did for "For you": a catalog by genre, a title's page
//! and, with "Titles and posters in your language" on, TMDB's best known titles of a genre, up
//! to a length when there is little time. A mood's lists are the same for everybody on the
//! device: they say nothing about who asked.

use std::collections::BTreeMap;

use super::*;
use crate::calendar::title_page_key;
use crate::store::Progress;
use crate::taste::How;
use crate::taste::suggest::Knows;
use crate::taste::tonight::{self, Mood, Open, Pick, Place, Saved, Table};

pub use crate::taste::tonight::Ask as Wish;

/// Catalog pages asked for a mood, and the titles kept of them.
const MOOD_CATALOGS: usize = 8;
const MOOD_TITLES: usize = 300;
/// Titles taken from each of TMDB's lists (each needs its IMDb id, asked once).
const PER_MIX: usize = 12;
/// Title pages read at a time for what is missing about the best ones. A second round only when
/// the first left fewer than [`ON_SCREEN`] answers.
const READ: usize = 12;
/// The answers a screen shows.
const ON_SCREEN: usize = 3;
/// Enough to turn a few down: more titles with an unknown length aren't looked up.
const PLENTY: usize = 6;
/// Titles a kids profile's answer looks at (each needs its age rating).
const TITLES_KIDS: usize = 60;
/// Under this, a film is a short: TMDB isn't asked for films that long.
const FILM: u32 = 60;
/// Lengths kept: a few thousand numbers.
const MAX_LENGTHS: usize = 3000;

/// One answer for tonight, and where to go on from when it was begun.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TonightPick {
    #[serde(flatten)]
    pub pick: Pick,
    /// Its place in "Continue watching".
    pub resume: Option<Progress>,
}

/// The answers for an evening, the ones to show first.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Tonight {
    pub picks: Vec<TonightPick>,
    pub knows: Knows,
    /// The moods this profile can ask for.
    pub moods: Vec<Mood>,
    /// Asking ([`refresh`]) may bring more or better ones.
    pub stale: bool,
    /// Asked, and nobody answered.
    pub offline: bool,
    /// No add-on that lists titles is on.
    pub no_catalogs: bool,
    /// It went through a kids profile's filter (see [`ForYou::kids`]).
    pub kids: bool,
    /// A kids profile that can be shown nothing, and why.
    pub blocked: Option<KidsBlock>,
}

/// An answer with what would make it better.
struct Laid {
    tonight: Tonight,
    /// "For you"'s own titles are missing or old.
    taste: bool,
    /// The lists this wish needs aren't there, or are a week old.
    lists: bool,
    /// The title pages that would say what is missing.
    read: Vec<(String, String)>,
}

impl Laid {
    fn nothing(from: Sources<'_>, profile: i64) -> Self {
        let status = from.tmdb.kids_status(from.store, profile);
        Self {
            tonight: Tonight {
                picks: Vec::new(),
                knows: Knows::Cold,
                moods: Mood::offered(status.kids),
                stale: status.blocked.is_none(),
                offline: false,
                no_catalogs: from.catalogs().is_empty(),
                kids: status.kids,
                blocked: status.blocked,
            },
            taste: false,
            lists: false,
            read: Vec::new(),
        }
    }
}

/// The answers from what this device has, without asking anybody for titles.
pub async fn answer(from: Sources<'_>, profile: i64, wish: Wish) -> Result<Tonight> {
    Ok(lay(from, profile, wish).await?.tonight)
}

/// Asks for what is missing, and answers again. Whatever can't be reached costs only itself.
pub async fn refresh(from: Sources<'_>, profile: i64, wish: Wish) -> Result<Tonight> {
    let before = lay(from, profile, wish).await?;
    if before.tonight.blocked.is_some() {
        return Ok(before.tonight);
    }
    let kids = before.tonight.kids;
    let (page, lists) = futures::join!(
        async {
            if before.taste {
                Some(super::refresh(from, profile).await)
            } else {
                None
            }
        },
        async {
            if before.lists {
                gather(from, allowed(wish, kids), kids).await
            } else {
                Ok(Asked::default())
            }
        }
    );
    let mut asked = lists?;
    if let Some(page) = page {
        asked.add(1, usize::from(!page?.offline));
    }
    for round in 0..2 {
        let laid = lay(from, profile, wish).await?;
        if laid.read.is_empty() || round > 0 && laid.tonight.picks.len() >= ON_SCREEN {
            break;
        }
        let (pages, told) = read_pages(from, profile, &laid.read).await?;
        asked.add(pages, told);
    }
    let mut answer = answer(from, profile, wish).await?;
    // With no add-on to ask, nobody failed to answer.
    answer.offline = asked.asked > 0 && asked.answered == 0 && !answer.no_catalogs;
    // Just asked: what is still missing waits for the next visit.
    answer.stale &= answer.offline || answer.kids != kids;
    Ok(answer)
}

/// How many were asked for something, and how many of them answered.
#[derive(Default)]
pub(super) struct Asked {
    asked: usize,
    answered: usize,
}

impl Asked {
    pub(super) fn add(&mut self, asked: usize, answered: usize) {
        self.asked += asked;
        self.answered += answered;
    }
}

/// The wish as this profile may have it: a mood a kids profile isn't offered isn't one.
fn allowed(wish: Wish, kids: bool) -> Wish {
    Wish {
        mood: wish.mood.filter(|m| !kids || m.for_kids()),
        ..wish
    }
}

async fn lay(from: Sources<'_>, profile: i64, wish: Wish) -> Result<Laid> {
    // The kids mark can change while a rating is waited for (see [`super::answer`]).
    for _ in 0..2 {
        if let Some(laid) = lay_once(from, profile, wish).await? {
            return Ok(laid);
        }
    }
    Ok(Laid::nothing(from, profile))
}

/// `None`: the kids mark changed before the answer was ready.
async fn lay_once(from: Sources<'_>, profile: i64, wish: Wish) -> Result<Option<Laid>> {
    if (from.tmdb.kids_status(from.store, profile).blocked).is_some() {
        return Ok(Some(Laid::nothing(from, profile)));
    }
    let reading = from.read(profile).await?;
    let kids = reading.kids;
    let wish = allowed(wish, kids);
    let known = known_to(&reading);
    let lengths = Lengths::kept(from);

    // What "For you" gathered for this taste, then what is there for anybody.
    let pool = from.pool(profile).filter(|(pool, _)| pool.kids == kids);
    let taste = if reading.taste.known < suggest::COLD_BELOW {
        // Too little to gather around: worth a look only while nobody told what it watched.
        let learnt = |e: &Evidence| !e.facts.is_empty();
        !reading.evidence.iter().filter(|e| e.liked()).all(learnt)
    } else {
        staleness(&reading, pool.as_ref(), &from.addon_list()).is_some()
    };
    let mut all = Merged::default();
    all.extend(pool.map(|(p, _)| p.candidates).unwrap_or_default());
    let mut lists = false;
    for list in lists_for(from, wish, kids) {
        let key = list.key();
        let (kept, fresh) = from.kept(&key)?;
        lists |= !fresh;
        let kept = match kept {
            Some(kept) => kept,
            None => from.kept(&poor_key(&key))?.0.unwrap_or_default(),
        };
        all.extend(kept);
    }
    let mut candidates = all.0;
    candidates.retain(|c| wish.wants(&c.facts));
    if kids {
        // Each needs its rating: only the ones that could be shown are asked about.
        candidates = suggest::best_of(
            candidates,
            &reading.evidence,
            &reading.taste,
            &known,
            TITLES_KIDS,
        );
        let title =
            |c: &Candidate| TitleRef::new(&c.meta.kind, &c.meta.id, c.meta.moviedb_id.as_deref());
        candidates = from
            .tmdb
            .kids_keep(from.store, profile, candidates, title)
            .await;
    }
    for c in &mut candidates {
        c.facts.minutes = c.facts.minutes.or_else(|| lengths.of(&c.meta.id));
    }

    let today = now();
    let mut read: Vec<(String, String)> = Vec::new();
    let mut saved = Vec::new();
    for e in reading.evidence.iter().filter(|e| e.how == How::Saved) {
        let mut facts = e.facts.clone();
        facts.minutes = facts.minutes.or_else(|| lengths.of(&e.id));
        // People save what is about to come out: only its page says whether it did.
        if facts.year.is_none_or(|y| y >= this_year()) {
            match from.page(&e.kind, &e.id) {
                Some(page) if is_out(page.released.as_deref(), today) => {
                    let mut told = Facts::of(&page);
                    told.fill(&facts);
                    facts = told;
                }
                Some(_) => continue,
                // Even if it was read once: pages are kept for these add-ons, and for a month.
                None => {
                    read.push((e.kind.clone(), e.id.clone()));
                    continue;
                }
            }
        }
        saved.push(Saved {
            title: titled(&e.id, &e.kind, &e.name, e.poster.clone(), facts),
            at: e.at,
        });
    }
    read.truncate(READ / 3);

    let watching = from
        .store
        .lock()
        .unwrap()
        .continue_watching(profile, Store::CONTINUE_WATCHING_CARDS)?;
    let watching = from
        .tmdb
        .kids_keep(from.store, profile, watching, |p| {
            TitleRef::new(&p.meta_type, &p.meta_id, None)
        })
        .await;
    let mut open = Vec::new();
    for p in watching.iter().filter(|p| !is_live(&p.meta_type)) {
        let page = from.page(&p.meta_type, &p.meta_id);
        let begun = p.position_secs > 0.0 && p.duration_secs > 0.0;
        let facts = reading.evidence.iter().find(|e| e.id == p.meta_id);
        let mut facts = facts.map(|e| e.facts.clone()).unwrap_or_default();
        if let Some(page) = &page {
            facts.fill(&Facts::of(page));
        }
        if !begun {
            // The player queues the next episode before anybody knows whether it is out.
            let video = |m: &Meta| {
                let video = m.videos.iter().find(|v| v.id == p.video_id)?;
                Some(is_out(video.released.as_deref(), today))
            };
            match page.as_ref().map(video) {
                Some(Some(true)) => {}
                Some(_) => continue,
                None => {
                    read.push((p.meta_type.clone(), p.meta_id.clone()));
                    continue;
                }
            }
            // As long as the episode before it, which is what was measured here.
            let measured = (p.duration_secs / 60.0).ceil() as u32;
            facts.minutes = Some(measured).filter(|m| *m > 0).or(facts.minutes);
        }
        let mut title = titled(&p.meta_id, &p.meta_type, &p.name, p.poster.clone(), facts);
        title.meta.background.clone_from(&p.background);
        let left = ((p.duration_secs - p.position_secs) / 60.0).ceil() as u32;
        open.push(Open {
            title,
            left: begun.then_some(left),
        });
    }
    let status = from.tmdb.kids_status(from.store, profile);
    if status.kids != kids {
        return Ok(None);
    }

    let table = Table {
        evidence: &reading.evidence,
        taste: &reading.taste,
        candidates: &candidates,
        saved: &saved,
        open: &open,
        known: &known,
        this_year: this_year(),
    };
    let mut picks = tonight::picks(&table, &wish);
    let asked = |id: &str| lengths.asked(id);
    if picks.len() < PLENTY || wish.minutes.is_none() {
        read.extend(tonight::unread(&table, &wish, asked, READ));
    }
    // What the first cards don't say yet: how long they are.
    let bare = |p: &&Pick| p.minutes.is_none() && !asked(&p.meta.id);
    let shown = picks.iter().take(PLENTY).filter(bare);
    read.extend(shown.map(|p| (p.meta.kind.clone(), p.meta.id.clone())));
    let mut once = HashSet::new();
    read.retain(|(_, id)| once.insert(id.clone()));
    read.truncate(READ);
    for p in &mut picks {
        from.dress(&mut p.meta);
    }
    // TMDB may have gone to rest over these very ratings: the titles are only hidden.
    let blocked = status.blocked.filter(|_| picks.is_empty());
    let no_catalogs = from.catalogs().is_empty();
    let picks = picks
        .into_iter()
        .map(|pick| TonightPick {
            resume: (pick.place == Place::Unfinished)
                .then(|| watching.iter().find(|p| p.meta_id == pick.meta.id))
                .flatten()
                .cloned(),
            pick,
        })
        .collect();
    Ok(Some(Laid {
        tonight: Tonight {
            picks,
            knows: Knows::of(&reading.taste),
            moods: Mood::offered(kids),
            stale: blocked.is_none() && (taste || lists || !read.is_empty()),
            offline: false,
            no_catalogs,
            kids,
            blocked,
        },
        taste,
        lists,
        read,
    }))
}

/// Channels go on whether anybody watches or not: nothing of them is left half way.
fn is_live(kind: &str) -> bool {
    matches!(kind, "tv" | "channel")
}

/// Whether something dated `released` can be watched; without a date nobody says it can't.
pub(super) fn is_out(released: Option<&str>, today: i64) -> bool {
    let at = released.and_then(date_secs);
    at.is_none_or(|at| crate::episodes::is_out(at, today))
}

/// A title of the profile's own as the interface draws it.
fn titled(id: &str, kind: &str, name: &str, poster: Option<String>, facts: Facts) -> Candidate {
    Candidate {
        meta: MetaPreview {
            id: id.to_owned(),
            kind: kind.to_owned(),
            name: name.to_owned(),
            poster,
            poster_shape: None,
            background: None,
            logo: None,
            description: None,
            release_info: facts.year.map(|y| y.to_string()),
            imdb_rating: None,
            genres: facts.genres.clone(),
            moviedb_id: None,
        },
        facts,
        fame: 0.0,
        after: Vec::new(),
    }
}

impl Sources<'_> {
    /// A title's page as this device last had it, however old.
    fn page(&self, kind: &str, id: &str) -> Option<Meta> {
        let key = title_page_key(kind, id, self.addons);
        let (json, _) = self.store.lock().unwrap().cache_get(&key).ok()??;
        serde_json::from_str(&json).ok()
    }

    /// Adds the artwork, the rating and the synopsis its page has and a list left out.
    fn dress(&self, meta: &mut MetaPreview) {
        if meta.background.is_some() && meta.logo.is_some() && meta.imdb_rating.is_some() {
            return;
        }
        let Some(page) = self.page(&meta.kind, &meta.id) else {
            return;
        };
        let bare = |meta: MetaPreview| Candidate {
            meta,
            facts: Facts::default(),
            fame: 0.0,
            after: Vec::new(),
        };
        let mut dressed = bare(meta.clone());
        dressed.join(bare(page.preview));
        *meta = dressed.meta;
    }
}

/// How long titles are, by id, as their pages said; 0 for one whose page doesn't say, which is
/// not asked again. The same for everybody on the device.
struct Lengths(BTreeMap<String, u32>);

impl Lengths {
    const KEY: &'static str = "lengths";

    fn kept(from: Sources<'_>) -> Self {
        let cached = from.store.lock().unwrap().cache_get(Self::KEY);
        let kept = cached.ok().flatten();
        Self(
            kept.and_then(|(json, _)| serde_json::from_str(&json).ok())
                .unwrap_or_default(),
        )
    }

    fn of(&self, id: &str) -> Option<u32> {
        self.0.get(id).copied().filter(|m| *m > 0)
    }

    fn asked(&self, id: &str) -> bool {
        self.0.contains_key(id)
    }

    fn keep(from: Sources<'_>, new: BTreeMap<String, u32>) {
        // Read again: another window may have kept some meanwhile.
        let mut all = Self::kept(from).0;
        if all.len() + new.len() > MAX_LENGTHS {
            all.clear();
        }
        all.extend(new);
        if let Ok(json) = serde_json::to_string(&all) {
            let _ = from.store.lock().unwrap().cache_put(Self::KEY, &json);
        }
    }
}

/// Reads the pages of `titles`, from this device or from the add-ons, and keeps what they say.
/// How many were asked for, and how many said something.
async fn read_pages(
    from: Sources<'_>,
    profile: i64,
    titles: &[(String, String)],
) -> Result<(usize, usize)> {
    let mine: HashSet<String> = {
        let store = from.store.lock().unwrap();
        let history = store.taste_history(profile)?;
        history.into_iter().map(|h| h.id).collect()
    };
    let told = Mutex::new(BTreeMap::new());
    let one = |(kind, id): &(String, String)| {
        let (kind, id, told, mine) = (kind.clone(), id.clone(), &told, &mine);
        async move {
            let page = match from.page(&kind, &id) {
                Some(page) => page,
                None => {
                    let asked = aggregate::first_meta(from.client, from.addons, &kind, &id).await;
                    let Ok(page) = asked else { return };
                    if let Ok(json) = serde_json::to_string(&page) {
                        // Whoever is picked opens at once.
                        let key = title_page_key(&kind, &id, from.addons);
                        let _ = from.store.lock().unwrap().cache_put(&key, &json);
                    }
                    page
                }
            };
            let mut facts = Facts::of(&page);
            told.lock()
                .unwrap()
                .insert(id.clone(), facts.minutes.unwrap_or(0));
            if mine.contains(&id) {
                let store = from.store.lock().unwrap();
                if let Some(old) = store.title_facts().ok().and_then(|mut all| all.remove(&id)) {
                    facts.fill(&old);
                }
                let _ = store.put_title_facts(&id, &facts);
            }
        }
    };
    let work = futures::stream::iter(titles.iter().map(one))
        .buffer_unordered(PAGES_PARALLEL)
        .collect::<Vec<()>>();
    let _ = rt::timeout(PAGES_DEADLINE, work).await;
    let told = told.into_inner().unwrap();
    let answered = told.len();
    if answered > 0 {
        Lengths::keep(from, told);
    }
    Ok((titles.len(), answered))
}

/// A list of titles kept for a wish, the same for everybody on the device.
struct List {
    /// Who tells: the add-ons' catalogs, or TMDB.
    tmdb: bool,
    wish: Wish,
    kids: bool,
    addons: String,
}

impl List {
    /// Among the titles offered to pick from ([`Store::cached_starters`]), so what is known of
    /// one turned down is found there ([`remember`]).
    fn key(&self) -> String {
        let mood = self.wish.mood.map_or("any", Mood::name);
        let kids = u8::from(self.kids);
        if self.tmdb {
            let minutes = self.wish.minutes.unwrap_or(0);
            format!("starters|tonight|tmdb|{mood}|{minutes}|{kids}")
        } else if self.wish.mood.is_none() {
            starters_key(self.kids, &self.addons)
        } else {
            format!("starters|tonight|{mood}|{kids}|{}", self.addons)
        }
    }
}

/// The lists that may hold what is wished for.
fn lists_for(from: Sources<'_>, wish: Wish, kids: bool) -> Vec<List> {
    let order: Vec<&str> = from
        .addons
        .iter()
        .map(|a| a.transport_url.as_str())
        .collect();
    let list = |tmdb| List {
        tmdb,
        wish,
        kids,
        addons: order.join(","),
    };
    let mut lists = Vec::new();
    if !from.catalogs().is_empty() {
        lists.push(list(false));
    }
    // Without a time or a mood, "For you" already asked TMDB better questions. TMDB only says
    // what exists: with no add-on to play it from, nobody asks.
    let told = from.tmdb.may_suggest(from.store) && !from.addons.is_empty();
    if told && !mixes(wish, kids).is_empty() {
        lists.push(list(true));
    }
    lists
}

impl Sources<'_> {
    /// A kept list, and whether it is recent enough not to be asked again.
    fn kept(&self, key: &str) -> Result<(Option<Vec<Candidate>>, bool)> {
        let cached = self.store.lock().unwrap().cache_get(key)?;
        let kept = cached.and_then(|(json, age)| {
            let list: Vec<Candidate> = serde_json::from_str(&json).ok()?;
            Some((list, age))
        });
        Ok(match kept {
            Some((list, age)) => (Some(list), age <= STARTERS_MAX_AGE),
            None => (None, false),
        })
    }
}

/// Asks for the lists of a wish that aren't there or are old, and keeps them.
async fn gather(from: Sources<'_>, wish: Wish, kids: bool) -> Result<Asked> {
    let mut total = Asked::default();
    let mut old = Vec::new();
    for list in lists_for(from, wish, kids) {
        if !from.kept(&list.key())?.1 {
            old.push(list);
        }
    }
    let one = |list: &List| {
        let (tmdb, key) = (list.tmdb, list.key());
        async move {
            let found = if tmdb {
                from_mixes(from, &mixes(wish, kids)).await
            } else if let Some(mood) = wish.mood {
                let catalogs = from.catalogs();
                let asks = plan(mood, &catalogs, kids);
                from_catalogs(from, &catalogs, &asks, &Known::default()).await
            } else {
                // The varied list "titles you like" is picked from.
                return Ok(starter_list(from, kids).await?.0);
            };
            let mut all = Merged::default();
            all.extend(found.candidates);
            let mut all = all.0;
            all.sort_by(|a, b| b.fame.total_cmp(&a.fame));
            all.truncate(MOOD_TITLES);
            let most = found.answered * 2 > found.asked || found.asked == 0;
            let key = if most { key } else { poor_key(&key) };
            if most || found.answered > 0 {
                let json = serde_json::to_string(&all)?;
                from.store.lock().unwrap().cache_put(&key, &json)?;
            }
            Ok::<Asked, crate::Error>(Asked {
                asked: found.asked,
                answered: found.answered,
            })
        }
    };
    for asked in futures::future::join_all(old.iter().map(one)).await {
        let asked = asked?;
        total.add(asked.asked, asked.answered);
    }
    Ok(total)
}

/// Which catalog pages hold a mood: its genres, films and series, the strongest first.
pub fn plan(mood: Mood, catalogs: &[DiscoverCatalog], kids: bool) -> Vec<Ask> {
    let mut asks = Vec::new();
    let mut genres = mood.genres().to_vec();
    if kids {
        // What a genre's list opens with is mostly not for children.
        genres.extend(["Animation", "Family"]);
    }
    for genre in genres {
        for kind in ["movie", "series"] {
            let of = of_genre(catalogs, kind, genre).take(2);
            push(&mut asks, of, MOOD_CATALOGS);
        }
    }
    asks
}

/// The lists worth asking TMDB for: the mood's first genres, and films no longer than the time
/// there is. Nothing in them comes from the profile.
pub(super) fn mixes(wish: Wish, kids: bool) -> Vec<Mix> {
    let genres = wish.mood.map(Mood::genres).unwrap_or_default();
    let family = |tv: bool| genres::to_tmdb("Family", tv).filter(|_| kids);
    let mix = |kind: &str, genre: Option<u32>, max_minutes: Option<u32>| {
        let mut genres: Vec<u32> = genre.into_iter().chain(family(kind == "series")).collect();
        genres.dedup();
        Mix {
            kind: kind.to_owned(),
            genres,
            max_minutes,
            ..Mix::default()
        }
    };
    let mut out = Vec::new();
    if wish.minutes.is_none_or(|m| m >= FILM) {
        let max = wish.minutes.map(|m| m + tonight::CREDITS);
        let of = genres.iter().filter_map(|g| genres::to_tmdb(g, false));
        out.extend(of.take(2).map(|g| mix("movie", Some(g), max)));
        if genres.is_empty() && max.is_some() {
            out.push(mix("movie", None, max));
        }
    }
    let series = genres.iter().find_map(|g| genres::to_tmdb(g, true));
    out.extend(series.map(|g| mix("series", Some(g), None)));
    out
}

/// TMDB's best known titles of each mix, by the id the add-ons play them by.
async fn from_mixes(from: Sources<'_>, mixes: &[Mix]) -> Gathered {
    let today = now();
    let (tmdb, store) = (from.tmdb, from.store);
    let lists = futures::future::join_all(mixes.iter().map(|mix| async move {
        let list = tmdb.mixed(store, mix).await?;
        let media = crate::tmdb::media(&mix.kind)?;
        let found = list.iter().filter_map(|l| suggested(media, l, None, today));
        Some(found.take(PER_MIX).collect::<Vec<_>>())
    }))
    .await;
    let (asked, answered) = (lists.len(), lists.iter().filter(|l| l.is_some()).count());
    let mut all = Merged::default();
    for list in lists.into_iter().flatten() {
        all.extend(list);
    }
    Gathered {
        asked,
        answered,
        candidates: with_imdb_ids(from, all.0).await,
    }
}
