//! Which sources are looked at ([`check`](super::check)) before one is chosen, and what was seen.
//!
//! The budget is small on purpose. Add-ons are often one person's server: some let one viewer
//! in at a time, and some take a burst of requests for an attack and shut the address out, for
//! days. So: only once somebody pressed play, one look at a time per server, two in all, four a
//! title, never at the server the player is about to open, and none where the last one said
//! "too many requests".

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures::channel::oneshot;

use crate::addon::AddonClient;
use crate::rt::{BoxFuture, Instant};
use crate::types::{Stream, StreamSource};

use super::traits::maybe_debrid;
use super::{Candidate, Check, Prefs, Verdict, may_pass, source_key};

/// Looks at once, each at another server.
const AT_ONCE: usize = 2;
/// Looks for one title's choice.
const A_TITLE: usize = 4;
/// How far down the order it is worth looking.
const REACH: usize = 6;
/// What was seen holds this long: links expire, servers recover.
const HOLDS: Duration = Duration::from_secs(3 * 60);
/// No answer holds only for the choice at hand: a network that was gone for a moment must not
/// leave the best sources last once it is back.
const SILENCE_HOLDS: Duration = Duration::from_secs(20);
/// How long a server that had too many requests is left alone.
const REST: Duration = Duration::from_secs(10 * 60);

/// What was seen of the sources, on this device, lately.
#[derive(Default)]
pub struct Looks {
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// By [`source_key`].
    seen: HashMap<String, (Instant, Check)>,
    /// By [`source_key`]: whose server, and what stops the look when it is dropped.
    running: HashMap<String, (String, oneshot::Sender<()>)>,
    /// Servers to leave alone, and since when.
    busy: HashMap<String, Instant>,
    /// Told when a look ends.
    waiting: Vec<oneshot::Sender<()>>,
    /// How many ended.
    ended: u64,
    /// By [`source_key`]: whose the sources looked at are, until what was seen of them is told
    /// ([`Looks::untold`]).
    whose: HashMap<String, Whose>,
}

/// The add-on a source looked at came from, and the names of the server behind it.
#[derive(Debug, Clone, PartialEq)]
pub struct Whose {
    pub addon_url: String,
    pub servers: Vec<String>,
}

/// The server a source is on, when a look may tell something of it: a web address. Not a debrid
/// one: the service answers for those, and only asking may start a download on the person's
/// account.
fn server(s: &Stream) -> Option<String> {
    let StreamSource::Http(url) = s.source() else {
        return None;
    };
    if maybe_debrid(s) {
        return None;
    }
    let url = url::Url::parse(url).ok()?;
    let web = matches!(url.scheme(), "http" | "https");
    let (host, port) = (url.host_str()?, url.port_or_known_default()?);
    web.then(|| format!("{host}:{port}"))
}

/// Whether the two are on one server that may let in only one viewer at a time.
pub(super) fn same_server(a: &Stream, b: &Stream) -> bool {
    server(a).is_some_and(|a| Some(a) == server(b))
}

/// Whether a look could tell something of this source.
pub fn may_look(s: &Stream) -> bool {
    server(s).is_some()
}

impl Looks {
    /// What was seen lately, for the ranking ([`History::checks`](super::History::checks)).
    pub fn seen(&self) -> HashMap<String, Check> {
        let mut state = self.state.lock().unwrap();
        state.seen.retain(|_, (at, _)| at.elapsed() < HOLDS);
        // One no longer believed still counts in the budget.
        let believed = state.seen.iter().filter(|(_, (at, check))| {
            check.verdict != Verdict::Silent || at.elapsed() < SILENCE_HOLDS
        });
        believed.map(|(k, (_, c))| (k.clone(), c.clone())).collect()
    }

    /// Looks at the first of `order` (best first) nobody looked at yet, as far as the budget
    /// goes. The requests run through `spawn`. Never at the servers of `playing`.
    pub fn look(
        self: &Arc<Self>,
        client: &AddonClient,
        order: &[Candidate],
        playing: &[Option<&Stream>],
        spawn: &impl Fn(BoxFuture<()>),
    ) {
        let playing: Vec<String> = playing.iter().flatten().filter_map(|s| server(s)).collect();
        let mut state = self.state.lock().unwrap();
        state.busy.retain(|_, at| at.elapsed() < REST);
        // The title's own: every look at one of its sources, over or not.
        let mut spent = {
            let mut keys = order.iter().map(|c| source_key(&c.stream));
            let state = &*state;
            let known = |k: &String| state.seen.contains_key(k) || state.running.contains_key(k);
            keys.by_ref().filter(known).count()
        };
        for c in order.iter().take(REACH) {
            if state.running.len() >= AT_ONCE || spent >= A_TITLE {
                return;
            }
            let key = source_key(&c.stream);
            let Some(server) = server(&c.stream) else {
                continue;
            };
            let taken = state.running.values().any(|(s, _)| *s == server)
                || state.busy.contains_key(&server)
                || playing.contains(&server);
            if taken || state.seen.contains_key(&key) {
                continue;
            }
            spent += 1;
            let (stop, stopped) = oneshot::channel();
            state.running.insert(key.clone(), (server.clone(), stop));
            let whose = Whose {
                addon_url: c.addon_url.clone(),
                servers: c.servers.clone(),
            };
            state.whose.insert(key.clone(), whose);
            spawn(
                self.clone()
                    .one(client.clone(), c.stream.clone(), key, server, stopped),
            );
        }
    }

    /// The player opens `s` now: a look still under way at its server would be a second viewer.
    pub fn make_way(&self, s: &Stream) {
        if let Some(server) = server(s) {
            let mut state = self.state.lock().unwrap();
            state.running.retain(|_, (at, _)| *at != server);
        }
    }

    /// Whether a source being looked at would pass the best of `order`, seen to be as good as
    /// its label.
    pub fn may_pass(&self, order: &[Candidate], prefs: &Prefs) -> bool {
        let Some((best, rest)) = order.split_first() else {
            return false;
        };
        let state = self.state.lock().unwrap();
        rest.iter()
            .take(REACH)
            .any(|c| state.running.contains_key(&source_key(&c.stream)) && may_pass(c, best, prefs))
    }

    /// The player opened the source called `key`: how that went says more than the look did.
    pub fn told(&self, key: &str) {
        self.state.lock().unwrap().whose.remove(key);
    }

    /// What was seen of sources the player never came to, each once: it says of their servers
    /// what nobody had to sit through ([`super::learn::look_lessons`]).
    pub fn untold(&self) -> Vec<(Whose, Check)> {
        let mut state = self.state.lock().unwrap();
        let State { seen, whose, .. } = &mut *state;
        let over: Vec<String> = whose
            .keys()
            .filter(|k| seen.contains_key(*k))
            .cloned()
            .collect();
        over.iter()
            .filter_map(|k| Some((whose.remove(k)?, seen[k].1.clone())))
            .collect()
    }

    /// Forgets what was seen and whose it was, and stops the looks under way. The servers that
    /// asked to be left alone still are.
    pub fn clear(&self) {
        let mut state = self.state.lock().unwrap();
        state.seen.clear();
        state.whose.clear();
        state.running.clear();
    }

    /// Whether no look is under way.
    pub fn idle(&self) -> bool {
        self.state.lock().unwrap().running.is_empty()
    }

    /// How many looks ended so far: whoever holds what [`Looks::seen`] said knows by it whether
    /// there is more to know.
    pub fn ended(&self) -> u64 {
        self.state.lock().unwrap().ended
    }

    /// When the next look under way ends, from this call on; never without one.
    pub fn news(&self) -> impl Future<Output = ()> + use<> {
        let told = {
            let mut state = self.state.lock().unwrap();
            if state.running.is_empty() {
                None
            } else {
                let (tell, told) = oneshot::channel();
                state.waiting.push(tell);
                Some(told)
            }
        };
        async move {
            match told {
                Some(told) => drop(told.await),
                None => futures::future::pending().await,
            }
        }
    }

    fn end(&self, key: String, server: String, check: Option<Check>) {
        let mut state = self.state.lock().unwrap();
        state.ended += 1;
        if check.is_none() {
            state.whose.remove(&key);
        }
        // One stopped on the way was taken out already, and has nothing to say.
        if state.running.remove(&key).is_some()
            && let Some(check) = check
        {
            if check.verdict == Verdict::Busy {
                state.busy.insert(server, Instant::now());
            }
            state.seen.insert(key, (Instant::now(), check));
        }
        for w in state.waiting.drain(..) {
            let _ = w.send(());
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn one(
        self: Arc<Self>,
        client: AddonClient,
        stream: Stream,
        key: String,
        server: String,
        stopped: oneshot::Receiver<()>,
    ) -> BoxFuture<()> {
        use futures::future::{Either, select};
        crate::rt::boxed(async move {
            let look = std::pin::pin!(super::check::check(&client, &stream));
            let check = match select(look, stopped).await {
                Either::Left((check, _)) => check,
                Either::Right(_) => None,
            };
            self.end(key, server, check);
        })
    }

    /// A browser's page may not read other sites' files: there nothing is ever looked at.
    #[cfg(target_arch = "wasm32")]
    fn one(
        self: Arc<Self>,
        _: AddonClient,
        _: Stream,
        key: String,
        server: String,
        _: oneshot::Receiver<()>,
    ) -> BoxFuture<()> {
        crate::rt::boxed(async move { self.end(key, server, None) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::autopick::container::Facts;

    /// The network went away while files were looked at, and came back.
    #[test]
    fn silence_is_soon_forgotten() {
        let looks = Looks::default();
        let ago = |secs| Instant::now().checked_sub(Duration::from_secs(secs));
        for (key, verdict, secs) in [
            ("silent now", Verdict::Silent, 1),
            ("silent then", Verdict::Silent, 30),
            ("dead", Verdict::Dead, 30),
            ("dead long ago", Verdict::Dead, 200),
        ] {
            let check = Check {
                verdict,
                facts: Facts::default(),
                size: 0,
                kbps: 0,
                first_ms: 0,
            };
            let mut state = looks.state.lock().unwrap();
            state.seen.insert(key.into(), (ago(secs).unwrap(), check));
        }
        let mut seen: Vec<String> = looks.seen().into_keys().collect();
        seen.sort();
        assert_eq!(seen, ["dead", "silent now"]);
        let kept = looks.state.lock().unwrap().seen.len();
        assert_eq!(kept, 3, "none is asked twice");
    }

    #[test]
    fn only_plain_web_sources_are_looked_at() {
        let may = |name: &str, url: &str, hash: Option<&str>| {
            let json = serde_json::json!({ "name": name, "url": url, "infoHash": hash });
            may_look(&serde_json::from_value(json).unwrap())
        };
        assert!(may("Site\n1080p", "https://site.example/film.mp4", None));
        assert!(may("[HDR10+] 4K", "https://site.example/film.mp4", None));
        assert!(may("[RDX] 1080p", "https://site.example/film.mp4", None));
        for (name, url) in [
            ("[RD+] Torrentio\n1080p", "https://a.example/1"),
            ("[RD download] Torrentio", "https://a.example/1"),
            // Says nothing of its copy: asking may start a download.
            ("[RD] Some add-on\n1080p", "https://a.example/1"),
            ("[TB⏳] Comet", "https://a.example/1"),
            ("Real-Debrid 1080p", "https://a.example/1"),
            ("1080p", "https://a.example/resolve/realdebrid/key/1"),
            ("1080p", "magnet:?xt=urn:btih:aa"),
            ("1080p", "ftp://a.example/1"),
        ] {
            assert!(!may(name, url, None), "{name} {url}");
        }
        assert!(!may("1080p", "https://a.example/1", Some("aa")));
    }
}
