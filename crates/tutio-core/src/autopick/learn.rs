//! What automatic mode learns from each play here, and what that is worth in the ranking.
//!
//! A source shows its picture when everything it depends on holds: the server behind the add-on,
//! this network letting it through, this device decoding its format. A play that works says that
//! all of them held; one that fails says only that something didn't. So the blame is shared by
//! how likely each was to be the one ([`start_lessons`]): torrents of three add-ons failing on a
//! hotel's Wi-Fi are the Wi-Fi's doing, and none of the add-ons is worse for it at home.
//!
//! Everything is a record like an add-on's ([`AddonStat`]), kept by [`super::History`] on this
//! device alone. Pure: no database, no network, no clock (`docs/autopick.md`, *What it learns*).

use super::{AddonStat, Check, History, Prefs, Traits, Verdict, addon_key, server_key, traits};
use crate::types::Stream;

/// One outcome for a record. The two counts are shares of one play: a failure that may have been
/// somebody else's counts in part.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Heard {
    pub ok: f64,
    pub fail: f64,
    /// Time to picture, when it is known (0: it isn't).
    pub ms: u64,
}

impl Heard {
    /// It worked, its picture after `ms`, or it didn't.
    pub fn of(ok: bool, ms: u64) -> Self {
        Self {
            ok: f64::from(ok),
            fail: f64::from(!ok),
            ms: if ok { ms } else { 0 },
        }
    }

    /// Worth `share` of a play.
    fn scaled(self, share: f64) -> Self {
        Self {
            ok: self.ok * share,
            fail: self.fail * share,
            ..self
        }
    }

    /// Something was at fault, this with the chance `blame`.
    fn blamed(blame: f64) -> Self {
        Self {
            ok: 1.0 - blame,
            fail: blame,
            ms: 0,
        }
    }
}

impl AddonStat {
    /// The record after `heard`: what it had counts a tenth less with every play, so that a
    /// server that broke or was mended shows within a few.
    pub fn after(self, heard: Heard) -> Self {
        let kept = 0.9f64.powf(heard.ok + heard.fail);
        let avg_ms = match (heard.ms > 0, self.avg_ms > 0.0) {
            (false, _) => self.avg_ms,
            (true, false) => heard.ms as f64,
            (true, true) => self.avg_ms * 0.7 + heard.ms as f64 * 0.3,
        };
        Self {
            ok: self.ok * kept + heard.ok,
            fail: self.fail * kept + heard.fail,
            avg_ms,
        }
    }
}

/// A condition of a play, before anything was seen of it here: how often it holds, and how many
/// plays it takes to say otherwise.
#[derive(Debug, Clone, Copy)]
struct Usually {
    holds: f64,
    weight: f64,
}

impl Usually {
    const fn new(holds: f64, weight: f64) -> Self {
        Self { holds, weight }
    }

    fn with(self, seen: Option<&AddonStat>) -> f64 {
        let seen = seen.copied().unwrap_or_default();
        self.counting(seen.ok, seen.fail)
    }

    fn counting(self, ok: f64, fail: f64) -> f64 {
        // `(ok + weight * holds) / (ok + fail + weight)`, written so that nothing seen is exactly
        // what it usually is.
        let moved = ok * (1.0 - self.holds) - fail * self.holds;
        self.holds + moved / (ok + fail + self.weight)
    }
}

/// A network lets a source through that plays elsewhere: a hotel stops torrents, a provider some
/// addresses.
const PASSES: Usually = Usually::new(0.95, 1.5);
/// A network, or a server, sends film as fast as it goes by.
const KEEPS_UP: Usually = Usually::new(0.92, 1.0);

/// Whether a source plays, before anything was seen of it here.
const UNKNOWN: f64 = 0.5;

/// What a certainty lost or gained is worth in points, as for an add-on's record.
const WORTH: f64 = 40.0;

/// A format some devices can't decode, or not in time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Av1,
    Hevc10,
    /// Dolby Vision with no HDR10 layer.
    DolbyVision,
    /// 4K, in any codec.
    Uhd,
}

impl Format {
    pub(crate) const ALL: [Format; 4] = [Self::Av1, Self::Hevc10, Self::DolbyVision, Self::Uhd];

    /// The key of its record.
    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Av1 => "#av1",
            Self::Hevc10 => "#hevc10",
            Self::DolbyVision => "#dv",
            Self::Uhd => "#2160",
        }
    }

    /// How often a device like this decodes it: what the ranking's own points for it say
    /// (`mobile` in `parts`), so that the first plays here take those back or confirm them.
    fn usually(self, mobile: bool) -> Usually {
        let holds = match (self, mobile) {
            (Self::Av1 | Self::DolbyVision, true) => 0.75,
            (Self::Hevc10, true) | (Self::DolbyVision, false) => 0.90,
            _ => 0.97,
        };
        Usually::new(holds, 3.0)
    }

    fn of(t: &Traits, resolution: u32) -> impl Iterator<Item = Format> {
        let has = [t.av1, t.hevc_10bit, t.dolby_vision_only, resolution >= 2160];
        Self::ALL
            .into_iter()
            .zip(has)
            .filter_map(|(f, on)| on.then_some(f))
    }
}

/// Where a source comes from, as its records are kept.
#[derive(Debug, Clone, Copy)]
pub struct Via<'a> {
    pub addon_url: &'a str,
    pub torrent: bool,
    /// [`super::servers`].
    pub servers: &'a [String],
}

impl Via<'_> {
    /// Who answers for it: the server behind the add-on, else the add-on.
    fn keys(&self) -> Vec<String> {
        if self.servers.is_empty() {
            return vec![addon_key(self.addon_url, self.torrent)];
        }
        let key = |name: &String| server_key(self.addon_url, self.torrent, name);
        self.servers.iter().map(key).collect()
    }
}

/// What sets a record that holds on one network apart.
pub const NETWORK_MARK: &str = "@";

fn on_network(network: &str, key: &str) -> String {
    format!("{NETWORK_MARK}{network}|{key}")
}

/// Records of film that kept up, by how many bits a second it takes, are kept by octaves: below
/// 2 Mb/s, 2 to 4, up to 64 and more.
const PACES: usize = 7;

fn pace_of(kbps: u32) -> usize {
    ((kbps.max(1000) as f64 / 1000.0).log2() as usize).min(PACES - 1)
}

fn pace_key(scope: &str, pace: usize) -> String {
    format!("{scope}|^{pace}")
}

impl History {
    /// How often a source's server plays here, starting from what its add-on as a whole
    /// suggests; `None` when neither has a record.
    pub(super) fn plays(&self, via: Via<'_>) -> Option<f64> {
        let addon = self.addon(via.addon_url, via.torrent);
        let server = self.server(via.addon_url, via.torrent, via.servers);
        rate(addon, server)
    }

    /// How often this network lets such a source through.
    fn passes(&self, via: Via<'_>) -> f64 {
        PASSES.with(self.on_this_network(via))
    }

    fn on_this_network(&self, via: Via<'_>) -> Option<&AddonStat> {
        let network = self.network.as_deref()?;
        let mut keys = via.keys().into_iter();
        keys.find_map(|k| self.addons.get(&on_network(network, &k)))
    }

    /// How much of a play one more failure here says of the server. A network that never let it
    /// through, when it plays on others, has one reason for it however often somebody tries: each
    /// failure says half as much as the one before.
    fn news(&self, via: Via<'_>) -> f64 {
        let plays_elsewhere = self.plays(via).is_some_and(|plays| plays > UNKNOWN);
        let here = self.on_this_network(via).copied().unwrap_or_default();
        // Only a picture that came leaves a time.
        if self.network.is_none() || !plays_elsewhere || here.avg_ms > 0.0 {
            return 1.0;
        }
        0.5f64.powf(1.0 + here.ok + here.fail)
    }

    fn decodes(&self, format: Format, mobile: bool) -> f64 {
        format.usually(mobile).with(self.addons.get(format.key()))
    }

    /// How often film of this pace kept up from `scope`. One that did says that a lighter one
    /// would have too, and one that stopped, that a heavier one would have stopped as well: so
    /// every play teaches of all paces, and the chance only ever falls as the pace grows.
    fn keeps_up(&self, scope: &str, pace: usize) -> f64 {
        let (mut ok, mut fail) = (0.0, 0.0);
        for other in 0..PACES {
            if let Some(r) = self.addons.get(&pace_key(scope, other)) {
                ok += if other >= pace { r.ok } else { 0.0 };
                fail += if other <= pace { r.fail } else { 0.0 };
            }
        }
        KEEPS_UP.counting(ok, fail)
    }

    /// Who has a say in how fast a source comes: this network, and its server.
    fn pace_scopes(&self, via: Via<'_>) -> Vec<String> {
        let network = self.network.as_deref().map(|n| on_network(n, "pace"));
        let server = via.keys().into_iter().next();
        network.into_iter().chain(server).collect()
    }

    /// How often such a source plays on this device and this network; `None` when nothing is
    /// known of it.
    pub(super) fn chance(&self, via: Via<'_>) -> Option<f64> {
        let here = (self.passes(via) / PASSES.holds).min(1.0);
        self.plays(via).map(|plays| plays * here)
    }

    /// What was learned here about a source besides its server's record, in points: 0 when
    /// nothing was. `kbps`: what its film takes ([`kbps`]).
    pub(super) fn points(
        &self,
        via: Via<'_>,
        t: &Traits,
        resolution: u32,
        kbps: u32,
        mobile: bool,
    ) -> f64 {
        let mut sure = self.passes(via) - PASSES.holds;
        for f in Format::of(t, resolution) {
            sure += self.decodes(f, mobile) - f.usually(mobile).holds;
        }
        let pace = pace_of(kbps);
        for scope in self.pace_scopes(via) {
            sure += self.keeps_up(&scope, pace) - KEEPS_UP.holds;
        }
        WORTH * sure
    }

    /// Time to picture of such a source here, when some played (else 0): on this network once a
    /// few did, before that its server's or its add-on's anywhere.
    pub(super) fn avg_ms(&self, via: Via<'_>) -> f64 {
        let server = self.server(via.addon_url, via.torrent, via.servers);
        let anywhere = [server, self.addon(via.addon_url, via.torrent)]
            .into_iter()
            .flatten()
            .map(|r| r.avg_ms)
            .find(|ms| *ms > 0.0)
            .unwrap_or(0.0);
        match self.on_this_network(via).filter(|r| r.avg_ms > 0.0) {
            Some(here) => (here.avg_ms * here.ok + anywhere * 2.0) / (here.ok + 2.0),
            None => anywhere,
        }
    }
}

/// An add-on's record and that of the server behind it, as one chance.
pub(super) fn rate(addon: Option<&AddonStat>, server: Option<&AddonStat>) -> Option<f64> {
    if addon.is_none() && server.is_none() {
        return None;
    }
    let addon = addon.copied().unwrap_or_default();
    let server = server.copied().unwrap_or_default();
    Some((server.ok + 2.0 * addon.rate()) / (server.ok + server.fail + 2.0))
}

/// How long an episode and a film usually last, when nobody says.
const EPISODE_SECS: f64 = 45.0 * 60.0;
const FILM_SECS: f64 = 115.0 * 60.0;

/// How many kilobits a second the film takes: by the file itself when it was looked at, else by
/// the size on the label and the title's length, else what its picture usually takes.
pub(super) fn kbps(t: &Traits, resolution: u32, prefs: &Prefs, check: Option<&Check>) -> u32 {
    let usual = if prefs.episode.is_some() {
        EPISODE_SECS
    } else {
        FILM_SECS
    };
    check
        .and_then(Check::needs_kbps)
        .or_else(|| label_kbps(t, prefs.episode.is_some(), prefs.secs.unwrap_or(usual)))
        .unwrap_or(usual_kbps(resolution))
}

/// By the size on the label, for a file that lasts `secs`. The size of a pack says nothing of one
/// `episode`'s: a torrent that names no episode is one, and so is a copy of it on a debrid
/// service, which names its season.
fn label_kbps(t: &Traits, episode: bool, secs: f64) -> Option<u32> {
    let whole = t.torrent || !t.episodes.seasons.is_empty();
    let pack = episode && whole && t.episodes.episodes.is_empty();
    let gb = t.size_gb.filter(|_| !pack && secs >= 60.0)?;
    Some((gb * 8.0 * 1024.0 * 1024.0 / secs) as u32)
}

/// What film in this picture usually takes.
pub(super) fn usual_kbps(resolution: u32) -> u32 {
    match resolution {
        2160 => 16_000,
        1440 => 9_000,
        720 => 2_500,
        480 => 1_200,
        _ => 5_000,
    }
}

/// How a source started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Start {
    /// Its picture came, after so many milliseconds (0: nobody knows how many).
    Played(u64),
    Failed,
    /// The file came, and this device can't show it.
    Undecoded,
}

/// What a source's start teaches: the records it changes, by key. `history` is what was known
/// before it.
pub fn start_lessons(
    history: &History,
    via: Via<'_>,
    t: &Traits,
    mobile: bool,
    start: Start,
) -> Vec<(String, Heard)> {
    let formats: Vec<Format> = Format::of(t, t.resolution).collect();
    let decodes: Vec<f64> = formats
        .iter()
        .map(|f| history.decodes(*f, mobile))
        .collect();
    let decoded: f64 = decodes.iter().product();
    // Of all that had to hold, how likely one that holds so often was the one that didn't.
    let blame = |holds: f64, all: f64| Heard::blamed(((1.0 - holds) / (1.0 - all)).min(1.0));
    let (origin, passed, all) = match start {
        Start::Played(ms) => (Some(Heard::of(true, ms)), Heard::of(true, ms), 1.0),
        Start::Failed => {
            let plays = history.plays(via).unwrap_or(UNKNOWN);
            // Without a network's name there is nothing to tell it from the server.
            let passes = history
                .network
                .as_ref()
                .map_or(1.0, |_| history.passes(via));
            let all = plays * passes * decoded;
            let origin = blame(plays, all).scaled(history.news(via));
            (Some(origin), blame(passes, all), all)
        }
        // The file came: its server and the network did their part.
        Start::Undecoded => (None, Heard::default(), decoded),
    };
    let mut lessons: Vec<(String, Heard)> = formats
        .iter()
        .zip(&decodes)
        .map(|(f, holds)| {
            let heard = match start {
                Start::Played(_) => Heard::of(true, 0),
                _ => blame(*holds, all),
            };
            (f.key().to_owned(), heard)
        })
        .collect();
    let Some(heard) = origin else {
        return lessons;
    };
    if let Some(network) = history.network.as_deref() {
        let keys = via.keys().into_iter();
        lessons.extend(keys.map(|k| (on_network(network, &k), passed)));
    }
    let servers = via.servers.iter();
    lessons.extend(servers.map(|name| (server_key(via.addon_url, via.torrent, name), heard)));
    // A server already known to be failing says nothing new about its add-on.
    let server = history.server(via.addon_url, via.torrent, via.servers);
    let known = server.is_some_and(|s| s.fail >= 0.5 && s.fail > s.ok);
    if !known || matches!(start, Start::Played(_)) {
        lessons.push((addon_key(via.addon_url, via.torrent), heard));
    }
    lessons
}

/// How many plays it is worth that this device can't keep up with a picture, whoever decodes it:
/// measured, film after film and on every way there is, and not guessed from a start that failed.
const MEASURED: f64 = 3.0;

/// What that teaches: of the picture's formats alone, whoever it came from. Not `sure` after one film,
/// when the device may just have been busy: it is worth one play then, as any other failure.
pub fn heavy_lessons(
    history: &History,
    t: &Traits,
    mobile: bool,
    sure: bool,
) -> Vec<(String, Heard)> {
    let anybody = Via {
        addon_url: "",
        torrent: false,
        servers: &[],
    };
    start_lessons(history, anybody, t, mobile, Start::Undecoded)
        .into_iter()
        .map(|(key, heard)| (key, heard.scaled(if sure { MEASURED } else { 1.0 })))
        .collect()
}

/// How a source went on once it played.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Run {
    /// What the film takes, in kilobits a second.
    pub kbps: u32,
    /// How long it was watched.
    pub secs: f64,
    /// How often it stopped to wait for data, and for how long in all: not after a jump, which
    /// always waits.
    pub waits: u32,
    pub waited: f64,
}

impl Run {
    /// A play of `s`, whose file lasts `length` seconds, before anything is known of how it went.
    pub fn of(s: &Stream, episode: bool, length: f64) -> Self {
        let t = traits(s);
        let kbps = label_kbps(&t, episode, length).unwrap_or(usual_kbps(t.resolution));
        Self {
            kbps,
            ..Self::default()
        }
    }

    /// Whether it kept up; `None` when too little of it was seen to tell.
    fn kept_up(&self) -> Option<bool> {
        let share = self.waited / (self.secs + self.waited).max(1.0);
        if self.waits >= 2 && (share >= 0.02 || self.waited >= 20.0) {
            Some(false)
        } else if self.secs >= 180.0 && self.waits <= 1 && self.waited < 5.0 {
            Some(true)
        } else {
            None
        }
    }
}

/// What a source's run teaches of the speed of this network and of its server.
pub fn run_lessons(history: &History, via: Via<'_>, run: Run) -> Vec<(String, Heard)> {
    match run.kept_up() {
        Some(kept_up) if run.kbps > 0 => pace_lessons(history, via, run.kbps, kept_up),
        _ => Vec::new(),
    }
}

fn pace_lessons(history: &History, via: Via<'_>, kbps: u32, kept_up: bool) -> Vec<(String, Heard)> {
    let pace = pace_of(kbps);
    let scopes = history.pace_scopes(via);
    let holds: Vec<f64> = scopes.iter().map(|s| history.keeps_up(s, pace)).collect();
    let all: f64 = holds.iter().product();
    let lesson = |(scope, holds): (&String, &f64)| {
        let heard = if kept_up {
            Heard::of(true, 0)
        } else {
            Heard::blamed(((1.0 - holds) / (1.0 - all)).min(1.0))
        };
        (pace_key(scope, pace), heard)
    };
    scopes.iter().zip(&holds).map(lesson).collect()
}

/// What a look at a file teaches ([`Check`]) when the player never came to that source: whether
/// its server answers, and how fast. This is how an add-on that failed here last week shows that
/// it works again, without anybody having to sit through the try. Half a play's worth, and what
/// goes well only takes back what went wrong before: a file that opens may still never play, or
/// start fast and stop later, so a look alone makes no add-on trusted and no network fast.
pub fn look_lessons(history: &History, via: Via<'_>, check: &Check) -> Vec<(String, Heard)> {
    let start = match check.verdict {
        Verdict::Plays => Start::Played(0),
        Verdict::Dead => Start::Failed,
        // Too many requests just now, or this device's own network: neither is the server's.
        Verdict::Busy | Verdict::Silent => return Vec::new(),
    };
    let mut lessons = start_lessons(history, via, &Traits::default(), false, start);
    if check.verdict == Verdict::Plays {
        // The nearer to what nobody knows, the smaller the step: it never goes past it.
        let short = |plays: f64| ((UNKNOWN - plays) * 10.0).clamp(0.0, 1.0);
        let server = history.plays(via).map_or(0.0, short);
        let network = f64::from(history.passes(via) < PASSES.holds);
        for (key, heard) in &mut lessons {
            let on_network = key.starts_with(NETWORK_MARK);
            *heard = heard.scaled(if on_network { network } else { server });
        }
        lessons.retain(|(_, heard)| heard.ok > 0.0);
    }
    if let (Some(kbps), Some(pace)) = (check.needs_kbps(), check.pace())
        && pace < 1.0
    {
        lessons.extend(pace_lessons(history, via, kbps, false));
    }
    for (_, heard) in &mut lessons {
        *heard = heard.scaled(0.5);
    }
    lessons
}

#[cfg(test)]
mod tests {
    use super::*;

    const WEB: Via<'static> = Via {
        addon_url: "a",
        torrent: false,
        servers: &[],
    };

    fn on(network: &str) -> History {
        History {
            network: Some(network.into()),
            ..History::default()
        }
    }

    fn hear(history: &mut History, lessons: Vec<(String, Heard)>) {
        for (key, heard) in lessons {
            let old = history.addons.get(&key).copied().unwrap_or_default();
            history.addons.insert(key, old.after(heard));
        }
    }

    fn start(history: &mut History, via: Via<'_>, label: &str, start: Start) {
        let t = read(label);
        let lessons = start_lessons(history, via, &t, true, start);
        hear(history, lessons);
    }

    fn read(label: &str) -> Traits {
        traits(&serde_json::from_value(serde_json::json!({ "name": label })).unwrap())
    }

    /// Nothing learned, nothing changed: every install starts as the ranking always was.
    #[test]
    fn nothing_learned_is_worth_nothing() {
        let t = read("AV1 2160p DV");
        for history in [History::default(), on("home")] {
            assert_eq!(history.points(WEB, &t, 2160, 20_000, true), 0.0);
            assert_eq!(history.points(WEB, &read("1080p"), 1080, 5000, false), 0.0);
            assert_eq!(history.avg_ms(WEB), 0.0);
            assert_eq!(history.chance(WEB), None);
        }
    }

    /// An add-on that plays well at home and fails at the hotel: the hotel is to blame, and the
    /// add-on is as good as ever back home.
    #[test]
    fn a_network_takes_the_blame_for_what_works_elsewhere() {
        let mut history = on("home");
        for _ in 0..8 {
            start(&mut history, WEB, "1080p", Start::Played(2000));
        }
        let before = history.chance(WEB).unwrap();
        history.network = Some("hotel".into());
        for _ in 0..3 {
            start(&mut history, WEB, "1080p", Start::Failed);
        }
        let hotel = history.chance(WEB).unwrap();
        assert!(history.points(WEB, &read("1080p"), 1080, 5000, false) < -8.0);
        history.network = Some("home".into());
        let home = history.chance(WEB).unwrap();
        assert!(home > hotel + 0.1, "{home} at home, {hotel} there");
        // Two evenings back home, and it never happened.
        for _ in 0..2 {
            start(&mut history, WEB, "1080p", Start::Played(2000));
        }
        let home = history.chance(WEB).unwrap();
        assert!(before - home < 0.15, "{home}, {before} before");
    }

    /// However long the stay: a hotel that never let the add-on through says little of it.
    #[test]
    fn a_bad_network_does_not_spoil_home() {
        let mut history = on("home");
        for _ in 0..12 {
            start(&mut history, WEB, "1080p", Start::Played(2000));
        }
        let before = history.chance(WEB).unwrap();
        history.network = Some("hotel".into());
        for failures in 1..=20 {
            start(&mut history, WEB, "1080p", Start::Failed);
            history.network = Some("home".into());
            let home = history.chance(WEB).unwrap();
            assert!(home > before - 0.1, "{home} after {failures}");
            history.network = Some("hotel".into());
        }
        assert!(history.chance(WEB).unwrap() < 0.4);
        // Where it did play, its failures are its own.
        history.network = Some("home".into());
        for _ in 0..6 {
            start(&mut history, WEB, "1080p", Start::Failed);
        }
        let broken = history.chance(WEB).unwrap();
        assert!(broken < 0.6, "{broken}");
    }

    /// The first failure of an add-on nobody knows is mostly its own.
    #[test]
    fn an_unknown_add_on_answers_for_itself() {
        let lessons = start_lessons(&on("home"), WEB, &read("1080p"), false, Start::Failed);
        let of = |key: &str| lessons.iter().find(|(k, _)| k == key).unwrap().1;
        assert!(of("a|direct").fail > 0.9);
        assert!(of("@home|a|direct").fail < 0.1);
        for (_, heard) in lessons {
            assert!((heard.ok + heard.fail - 1.0).abs() < 1e-9);
        }
    }

    /// 4K comes 8 points before 1080p where the best picture was asked for. One film that was too heavy
    /// doesn't take all of them, as the device may just have been busy; once the next one says so too,
    /// they are gone, and so is AV1's place beside H.264. Nothing is said of its add-on.
    #[test]
    fn a_picture_too_heavy_for_this_device_gives_way_to_a_lighter_one() {
        for label in ["2160p HEVC 10bit", "2160p x264", "1080p AV1"] {
            let mut h = on("home");
            let t = read(label);
            let before = h.points(WEB, &t, t.resolution, 5_000, false);
            let mut evening = |sure| {
                start(&mut h, WEB, label, Start::Played(900));
                let lessons = heavy_lessons(&h, &t, false, sure);
                let formats = lessons.iter().all(|(key, _)| key.starts_with('#'));
                assert!(formats, "{label}");
                hear(&mut h, lessons);
                before - h.points(WEB, &t, t.resolution, 5_000, false)
            };
            let (once, again) = (evening(false), evening(true));
            assert!((5.0..7.5).contains(&once), "{label}: {once}");
            assert!((12.0..30.0).contains(&again), "{label}: {again}");
        }
        // With nothing heavy about it there is nothing to avoid.
        let plain = read("1080p x264");
        assert_eq!(heavy_lessons(&on("home"), &plain, false, true), []);
    }

    /// AV1 starts with a doubt on a phone; a phone that plays it loses the doubt, one that
    /// doesn't stops being offered it, and its add-on isn't blamed.
    #[test]
    fn a_device_shows_what_it_decodes() {
        let av1 = read("1080p AV1");
        let points = |h: &History| h.points(WEB, &av1, 1080, 5000, true);
        let mut plays = History::default();
        let mut fails = History::default();
        for _ in 0..4 {
            start(&mut plays, WEB, "1080p AV1", Start::Played(2000));
            start(&mut fails, WEB, "1080p AV1", Start::Undecoded);
        }
        assert!(points(&plays) > 4.0, "{}", points(&plays));
        assert!(points(&fails) < -12.0, "{}", points(&fails));
        assert!(!fails.addons.contains_key("a|direct"));
        let plain = fails.points(WEB, &read("1080p"), 1080, 5000, true);
        assert!(plain.abs() < 1e-9, "{plain}");
    }

    /// What stops at 8 Mb/s stops at 30 too, and says nothing of 2; what keeps up at 8 keeps up
    /// at 2, and says nothing of 30.
    #[test]
    fn a_pace_teaches_of_the_heavier_or_of_the_lighter() {
        let run = |waits: u32| Run {
            kbps: 9000,
            secs: 1800.0,
            waits,
            waited: 15.0 * waits as f64,
        };
        let points = |h: &History, kbps| h.points(WEB, &read("1080p"), 1080, kbps, false);
        let mut slow = on("mobile");
        let lessons = run_lessons(&slow, WEB, run(4));
        hear(&mut slow, lessons);
        assert!(points(&slow, 30_000) <= points(&slow, 9000) && points(&slow, 9000) < -5.0);
        assert!(points(&slow, 2000) >= 0.0);
        let mut fast = on("home");
        let lessons = run_lessons(&fast, WEB, run(0));
        hear(&mut fast, lessons);
        assert!(points(&fast, 2000) > 0.0 && points(&fast, 9000) > 0.0);
        assert!(points(&fast, 30_000).abs() < 1e-9);
        // One stop, or a minute watched, says nothing.
        assert!(run_lessons(&slow, WEB, run(1)).is_empty());
        let short = Run {
            secs: 60.0,
            ..run(0)
        };
        assert!(run_lessons(&slow, WEB, short).is_empty());
    }

    /// A server that failed here last week and answers a look comes back without anybody
    /// sitting through the try; silence and "too many requests" teach nothing.
    #[test]
    fn a_look_brings_a_mended_server_back() {
        let servers = ["nyx".to_owned()];
        let via = Via {
            servers: &servers,
            ..WEB
        };
        let look = |verdict| Check {
            verdict,
            facts: super::super::container::Facts {
                secs: 6000.0,
                ..Default::default()
            },
            size: 6_000_000_000,
            kbps: 4000,
            first_ms: 300,
        };
        let mut history = on("home");
        for _ in 0..3 {
            start(&mut history, via, "1080p", Start::Failed);
        }
        let broken = history.chance(via).unwrap();
        for _ in 0..4 {
            let lessons = look_lessons(&history, via, &look(Verdict::Plays));
            assert!(
                lessons
                    .iter()
                    .any(|(k, h)| k == "a|direct|~nyx|^3" && h.fail > 0.0)
            );
            hear(&mut history, lessons);
        }
        assert!(history.chance(via).unwrap() > broken + 0.25);
        for verdict in [Verdict::Busy, Verdict::Silent] {
            assert!(look_lessons(&history, via, &look(verdict)).is_empty());
        }
    }

    /// Files that open and never play: a look can't speak louder than the player. Nor does it
    /// make an add-on trusted that never played here, or a network fast.
    #[test]
    fn a_look_is_no_player() {
        let fine = Check {
            verdict: Verdict::Plays,
            facts: super::super::container::Facts {
                secs: 6000.0,
                ..Default::default()
            },
            size: 6_000_000_000,
            kbps: 90_000,
            first_ms: 300,
        };
        let look = |history: &mut History| {
            let lessons = look_lessons(history, WEB, &fine);
            hear(history, lessons);
        };
        let mut never = on("home");
        let mut unknown = on("home");
        for _ in 0..12 {
            start(&mut never, WEB, "1080p", Start::Failed);
            for _ in 0..3 {
                look(&mut never);
                look(&mut unknown);
            }
        }
        let chance = never.chance(WEB).unwrap();
        assert!(chance <= 0.5, "{chance}");
        assert!(unknown.chance(WEB).is_none_or(|plays| plays <= 0.5));
        assert_eq!(unknown.points(WEB, &read("1080p"), 1080, 8000, false), 0.0);
    }

    /// Two hours in 12 GB, an episode in 1 GB; a season's size is nobody's.
    #[test]
    fn a_pace_is_read_from_the_size_and_the_length() {
        let film = Prefs::default();
        let episode = Prefs {
            episode: Some((1, 2)),
            secs: Some(1500.0),
            ..Prefs::default()
        };
        let of = |label: &str, prefs: &Prefs| {
            let s: Stream =
                serde_json::from_value(serde_json::json!({ "title": label, "infoHash": "a" }))
                    .unwrap();
            kbps(&traits(&s), 1080, prefs, None)
        };
        assert!((14_000..15_500).contains(&of("Film 1080p 💾 12 GB", &film)));
        assert!((5000..6000).contains(&of("Show S01E02 1080p 💾 1 GB", &episode)));
        assert_eq!(of("Show S01 1080p 💾 40 GB", &episode), usual_kbps(1080));
        // A debrid copy of the pack, whose label is the pack's; an episode's own file.
        let web = |label: &str| {
            let s: Stream = serde_json::from_value(
                serde_json::json!({ "title": label, "url": "https://a.example/1" }),
            )
            .unwrap();
            kbps(&traits(&s), 1080, &episode, None)
        };
        assert_eq!(web("Show S01 1080p 💾 40 GB"), usual_kbps(1080));
        assert!((5000..6000).contains(&web("Episode 2 1080p 💾 1 GB")));
        assert_eq!(of("Film 1080p", &film), usual_kbps(1080));
        assert_eq!((pace_of(0), pace_of(5000), pace_of(900_000)), (0, 2, 6));
    }
}
