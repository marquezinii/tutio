//! Asking every add-on for a title's streams at once, without waiting on the slow ones.

use std::time::{Duration, Instant};

use futures::StreamExt;
use futures::future::{BoxFuture, FutureExt};
use futures::stream::FuturesUnordered;

use super::Found;
use super::traits::playable;
use crate::addon::{Addon, AddonClient, Resource};
use crate::types::Stream;

/// How long [`gather`] waits for slower addons.
#[derive(Debug, Clone, Copy)]
pub struct Timing {
    /// After a link worth playing at once arrived ([`good_enough`](super::good_enough)).
    pub grace: Duration,
    /// After the first playable link arrived, when none is that good yet: a fast addon that
    /// only has a cinema recording or a dub for someone else must not cut off a slower addon
    /// that has the real thing.
    pub grace_weak: Duration,
    /// Never longer than this in all.
    pub limit: Duration,
}

impl Timing {
    /// For a gathering nobody waits on (the next episode's, during this one's credits): every
    /// addon gets until the limit.
    pub fn patient() -> Self {
        let limit = Self::default().limit;
        Self {
            grace: limit,
            grace_weak: limit,
            limit,
        }
    }
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            grace: Duration::from_millis(2500),
            grace_weak: Duration::from_secs(6),
            limit: Duration::from_secs(12),
        }
    }
}

/// What [`gather`] heard inside its window, and what is still on its way.
pub struct Gathered {
    /// The addons that answered with links in time, in the person's order.
    pub found: Vec<Found>,
    /// The addons still asking when the wait ended, and one more try for those that failed:
    /// their links, as they come (each request has its own time limit). Nobody waits on it: the
    /// caller keeps them for the title's next batch or next try.
    pub late: Option<BoxFuture<'static, Vec<Found>>>,
}

/// A failed addon is asked once more after this long (it may have been a passing hiccup).
const RETRY_AFTER: Duration = Duration::from_millis(1500);

type Answer = (usize, Addon, crate::error::Result<Vec<Stream>>, Duration);

/// Ask every addon that can serve `id` at once. Returns when all answered, `grace` after a
/// link that is `good` arrived, `grace_weak` after the first playable one did, or at `limit`;
/// the addons that hadn't answered by then go on in [`Gathered::late`].
pub async fn gather(
    client: &AddonClient,
    addons: &[Addon],
    kind: &str,
    id: &str,
    timing: Timing,
    good: impl Fn(&Stream) -> bool,
) -> Gathered {
    let started = Instant::now();
    // Each request owns what it needs, so the slow ones can outlive this call.
    let ask = |position: usize, addon: Addon, after: Duration| -> BoxFuture<'static, Answer> {
        let (client, kind, id) = (client.clone(), kind.to_owned(), id.to_owned());
        async move {
            if !after.is_zero() {
                tokio::time::sleep(after).await;
            }
            let t0 = Instant::now();
            let r = client.streams(&addon, &kind, &id).await;
            (position, addon, r, t0.elapsed())
        }
        .boxed()
    };
    let mut jobs = addons
        .iter()
        .enumerate()
        .filter(|(_, a)| a.supports(Resource::Stream, kind, id))
        .map(|(position, a)| ask(position, a.clone(), Duration::ZERO))
        .collect::<FuturesUnordered<_>>();
    let mut found = Vec::new();
    let mut failed = Vec::new();
    let mut deadline = started + timing.limit;
    let (mut weak, mut strong) = (false, false);
    loop {
        let next = tokio::time::timeout_at(deadline.into(), jobs.next()).await;
        let Ok(Some((position, addon, result, elapsed))) = next else {
            break;
        };
        match result {
            Ok(streams) if !streams.is_empty() => {
                // Only links Tutio can play start the countdown for slower add-ons.
                if !strong && streams.iter().any(|s| playable(s) && good(s)) {
                    strong = true;
                    deadline = deadline.min(Instant::now() + timing.grace);
                } else if !weak && streams.iter().any(playable) {
                    weak = true;
                    deadline = deadline.min(Instant::now() + timing.grace_weak);
                }
                found.push(answer(position, &addon, streams, elapsed));
            }
            Ok(_) => {}
            Err(e) => {
                tracing::debug!(addon = %addon.manifest.id, error = %e, "no streams");
                failed.push((position, addon));
            }
        }
    }
    // The order addons answered in is luck: keep the person's order.
    found.sort_by_key(|f| f.position);
    for (position, addon) in failed {
        jobs.push(ask(position, addon, RETRY_AFTER));
    }
    let late = (!jobs.is_empty()).then(|| {
        async move {
            let mut late = Vec::new();
            while let Some((position, addon, result, elapsed)) = jobs.next().await {
                match result {
                    Ok(streams) if !streams.is_empty() => {
                        late.push(answer(position, &addon, streams, elapsed));
                    }
                    Ok(_) => {}
                    Err(e) => tracing::debug!(addon = %addon.manifest.id, error = %e, "no streams"),
                }
            }
            late.sort_by_key(|f| f.position);
            late
        }
        .boxed()
    });
    Gathered { found, late }
}

fn answer(position: usize, addon: &Addon, streams: Vec<Stream>, elapsed: Duration) -> Found {
    Found {
        addon_url: addon.transport_url.clone(),
        addon_name: addon.manifest.name.clone(),
        position,
        streams,
        elapsed_ms: elapsed.as_millis() as u64,
    }
}
