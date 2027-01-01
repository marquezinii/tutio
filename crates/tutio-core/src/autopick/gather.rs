//! Asking every add-on for a title's streams at once, without waiting on the slow ones once
//! there is something to play.
//!
//! A gathering is shared: the title's page starts one before anybody presses play, and whoever
//! wants the sources joins it with their own patience ([`Gathering::wait`]). The waits count from
//! when each answer came, so a play pressed a few seconds later finds them already over.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures::StreamExt;
use futures::channel::oneshot;
use futures::stream::FuturesUnordered;

use super::Found;
use crate::addon::{Addon, AddonClient, Resource};
use crate::rt::{self, BoxFuture, Instant};
use crate::types::Stream;

/// How long [`Gathering::wait`] waits for slower addons once one has brought something to play.
/// Until then it waits for every addon, each request with its own time limit.
#[derive(Debug, Clone, Copy)]
pub struct Timing {
    /// After a link nothing slower could beat ([`Worth::Best`]).
    pub grace_best: Duration,
    /// After a link worth playing at once ([`Worth::Good`]).
    pub grace: Duration,
    /// After the first usable link, when none is that good yet: a fast addon that only has a
    /// cinema recording or a dub for someone else must not cut off a slower addon that has the
    /// real thing.
    pub grace_weak: Duration,
    /// Never longer than this in all, counted from when the addons were asked.
    pub limit: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            grace_best: Duration::from_secs(1),
            grace: Duration::from_millis(2500),
            grace_weak: Duration::from_secs(6),
            limit: Duration::from_secs(12),
        }
    }
}

/// What an addon's answer is worth to whoever waits ([`worth`](super::worth)), least first.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Worth {
    /// Nothing this device would try: no reason to stop waiting.
    #[default]
    Nothing,
    /// Something may play, but better may come.
    Usable,
    /// Worth playing at once.
    Good,
    /// All the person asked for: nothing slower could be better.
    Best,
}

/// A failed addon is asked once more after this long (it may have been a passing hiccup)...
const RETRY_AFTER: Duration = Duration::from_millis(1500);
/// ...unless it took this long to fail.
const RETRY_UNTIL: Duration = Duration::from_secs(12);

/// One title's sources, as the add-ons answer.
pub struct Gathering {
    started: Instant,
    state: Mutex<State>,
}

struct State {
    /// The answers that had links, in the order they came, and when.
    answers: Vec<(Instant, Found)>,
    /// The places of the addons whose answer is waited for with something to play in hand: one
    /// that is down isn't, nor is anybody's second try.
    awaited: Vec<usize>,
    /// Every request still out.
    pending: usize,
    /// The addons that gave no answer in the end, and when the last of them gave up.
    failed: Vec<(usize, Addon)>,
    failed_at: Option<Instant>,
    /// Told of every answer.
    waiting: Vec<oneshot::Sender<()>>,
}

impl State {
    fn tell(&mut self) {
        for w in self.waiting.drain(..) {
            // One that gave up waiting (its time ran out) is gone.
            let _ = w.send(());
        }
    }
}

/// Nobody waits for ever, even if the requests are dropped half way (the app is closing).
struct Finish(Arc<Gathering>);

impl Drop for Finish {
    fn drop(&mut self) {
        let mut state = self.0.state.lock().unwrap();
        state.awaited.clear();
        state.pending = 0;
        state.tell();
    }
}

/// One request's outcome: the addon's place, the addon, whether it was its second try.
type Answer = (usize, Addon, bool, crate::error::Result<Vec<Stream>>);

fn ask(
    client: &AddonClient,
    (kind, id): (&str, &str),
    position: usize,
    addon: Addon,
    again: bool,
) -> BoxFuture<Answer> {
    // It owns what it needs, so it can outlive its caller.
    let (client, kind, id) = (client.clone(), kind.to_owned(), id.to_owned());
    rt::boxed(async move {
        if again {
            rt::sleep(RETRY_AFTER).await;
        }
        let r = client.streams(&addon, &kind, &id).await;
        (position, addon, again, r)
    })
}

impl Gathering {
    /// Ask every addon that can serve `id` at once; one that fails is asked once more. Those in
    /// `down` (addresses) too, as they may be back, but nobody with something to play waits for
    /// them. The future does the asking: the caller runs it in the background, whoever waits.
    pub fn start(
        client: &AddonClient,
        addons: &[Addon],
        kind: &str,
        id: &str,
        down: &[String],
    ) -> (Arc<Self>, BoxFuture<()>) {
        let asked = || {
            let all = addons.iter().enumerate();
            all.filter(|(_, a)| a.supports(Resource::Stream, kind, id))
        };
        let jobs = asked()
            .map(|(position, a)| ask(client, (kind, id), position, a.clone(), false))
            .collect::<FuturesUnordered<_>>();
        let awaited = asked().filter(|(_, a)| !down.contains(&a.transport_url));
        let gathering = Arc::new(Self {
            started: Instant::now(),
            state: Mutex::new(State {
                answers: Vec::new(),
                awaited: awaited.map(|(position, _)| position).collect(),
                pending: jobs.len(),
                failed: Vec::new(),
                failed_at: None,
                waiting: Vec::new(),
            }),
        });
        let work = gathering.clone().hear(client, (kind, id), jobs);
        (gathering, work)
    }

    /// The addons that failed `after` ago or more asked again, once every other answered: one
    /// that was down when the title's page opened isn't lost to the play a minute later. Their
    /// answers join the rest, and nobody with something to play waits for them.
    pub fn ask_failed(
        self: &Arc<Self>,
        client: &AddonClient,
        kind: &str,
        id: &str,
        after: Duration,
    ) -> Option<BoxFuture<()>> {
        let mut state = self.state.lock().unwrap();
        let ready = state.failed_at.is_some_and(|at| at.elapsed() >= after);
        if state.pending > 0 || !ready {
            return None;
        }
        let jobs = std::mem::take(&mut state.failed)
            .into_iter()
            .map(|(position, addon)| ask(client, (kind, id), position, addon, false))
            .collect::<FuturesUnordered<_>>();
        state.pending = jobs.len();
        state.failed_at = None;
        drop(state);
        Some(self.clone().hear(client, (kind, id), jobs))
    }

    /// Takes in the answers of `jobs`, asking once more the ones that fail.
    fn hear(
        self: Arc<Self>,
        client: &AddonClient,
        (kind, id): (&str, &str),
        mut jobs: FuturesUnordered<BoxFuture<Answer>>,
    ) -> BoxFuture<()> {
        let done = Finish(self);
        let (client, kind, id) = (client.clone(), kind.to_owned(), id.to_owned());
        rt::boxed(async move {
            while let Some((position, addon, again, result)) = jobs.next().await {
                let mut state = done.0.state.lock().unwrap();
                state.awaited.retain(|p| *p != position);
                match result {
                    Ok(streams) if !streams.is_empty() => state.answers.push((
                        Instant::now(),
                        Found {
                            addon_url: addon.transport_url.clone(),
                            addon_name: addon.manifest.name.clone(),
                            position,
                            streams,
                        },
                    )),
                    Ok(_) => {}
                    Err(e) => {
                        tracing::debug!(addon = %addon.manifest.id, error = %e, "no streams");
                        if !again && done.0.started.elapsed() < RETRY_UNTIL {
                            jobs.push(ask(&client, (&kind, &id), position, addon, true));
                        } else {
                            state.failed.push((position, addon));
                            state.failed_at = Some(Instant::now());
                        }
                    }
                }
                state.pending = jobs.len();
                state.tell();
            }
        })
    }

    pub fn age(&self) -> Duration {
        self.started.elapsed()
    }

    /// Every addon answered (or gave up) and none had a link, or `useless` says so of what they
    /// had: worth no memory.
    pub fn came_to_nothing(&self, useless: impl FnOnce(&[Found]) -> bool) -> bool {
        let state = self.state.lock().unwrap();
        state.pending == 0 && (state.answers.is_empty() || useless(&Self::found(&state)))
    }

    /// Every addon had its say, and some never answered.
    pub fn unanswered(&self) -> bool {
        let state = self.state.lock().unwrap();
        state.pending == 0 && !state.failed.is_empty()
    }

    /// The answers that had links so far.
    pub fn so_far(&self) -> Vec<Found> {
        Self::found(&self.state.lock().unwrap())
    }

    /// The answers so far, in the person's addon order (the order they came in is luck).
    fn found(state: &State) -> Vec<Found> {
        let mut found: Vec<Found> = state.answers.iter().map(|(_, f)| f.clone()).collect();
        found.sort_by_key(|f| f.position);
        found
    }

    /// The sources, once waiting longer isn't worth it: every addon answered, or one brought
    /// something `worth` playing and the others had their time ([`Timing`]) since, or are down. With
    /// nothing worth playing yet there is no wait to cut short: any addon still asking may be
    /// the one that has it.
    pub async fn wait(&self, timing: Timing, worth: impl Fn(&Found) -> Worth) -> Vec<Found> {
        let (mut judged, mut deadline) = (0, None::<Instant>);
        loop {
            let answer = {
                let mut state = self.state.lock().unwrap();
                for (came, found) in &state.answers[judged..] {
                    let grace = match worth(found) {
                        Worth::Nothing => continue,
                        Worth::Usable => timing.grace_weak,
                        Worth::Good => timing.grace,
                        Worth::Best => timing.grace_best,
                    };
                    let until = (*came + grace).min(self.started + timing.limit);
                    deadline = Some(deadline.map_or(until, |d| d.min(until)));
                }
                judged = state.answers.len();
                let over = deadline
                    .is_some_and(|until| state.awaited.is_empty() || until <= Instant::now());
                if over || state.pending == 0 {
                    return Self::found(&state);
                }
                let (tell, told) = oneshot::channel();
                state.waiting.push(tell);
                told
            };
            match deadline {
                Some(until) => {
                    let _ = rt::timeout_at(until, answer).await;
                }
                None => {
                    let _ = answer.await;
                }
            }
        }
    }

    /// When the next answer comes, whatever it is, from this call on; never once every addon had
    /// its say.
    pub fn news(&self) -> impl Future<Output = ()> + use<> {
        let told = {
            let mut state = self.state.lock().unwrap();
            if state.pending == 0 {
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

    /// Everything, once every addon answered.
    pub async fn wait_for_all(&self) -> Vec<Found> {
        self.wait(Timing::default(), |_| Worth::Nothing).await
    }
}
