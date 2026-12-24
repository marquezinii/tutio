//! Asking every add-on for a title's streams at once, without waiting on the slow ones once
//! there is something to play.

use std::time::Duration;

use futures::StreamExt;
use futures::stream::FuturesUnordered;

use super::Found;
use crate::addon::{Addon, AddonClient, Resource};
use crate::rt::{self, BoxFuture, Instant};
use crate::types::Stream;

/// How long [`gather`] waits for slower addons once one has brought something to play. Until
/// then it waits for every addon, each request with its own time limit.
#[derive(Debug, Clone, Copy)]
pub struct Timing {
    /// After a link worth playing at once arrived ([`good_enough`](super::good_enough)).
    pub grace: Duration,
    /// After the first usable link arrived, when none is that good yet: a fast addon that
    /// only has a cinema recording or a dub for someone else must not cut off a slower addon
    /// that has the real thing.
    pub grace_weak: Duration,
    /// Never longer than this in all; no addon that failed is asked again after it.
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
    /// The addons still asking when the wait ended (a second try for one that failed among
    /// them): their links, as they come (each request has its own time limit). Nobody waits on it: the
    /// caller keeps them for the title's next batch or next try.
    pub late: Option<BoxFuture<Vec<Found>>>,
}

/// A failed addon is asked once more after this long (it may have been a passing hiccup).
const RETRY_AFTER: Duration = Duration::from_millis(1500);

type Answer = (usize, Addon, crate::error::Result<Vec<Stream>>);

/// Ask every addon that can serve `id` at once; one that fails is asked once more. Returns when
/// all answered, or once a `usable` link (one this device would try) is in: `grace` after one
/// that is also `good` arrived, `grace_weak` after the first one did, or at `limit`. The addons
/// that hadn't answered by then go on in [`Gathered::late`].
pub async fn gather(
    client: &AddonClient,
    addons: &[Addon],
    kind: &str,
    id: &str,
    timing: Timing,
    usable: impl Fn(&Stream) -> bool,
    good: impl Fn(&Stream) -> bool,
) -> Gathered {
    let started = Instant::now();
    // Each request owns what it needs, so the slow ones can outlive this call.
    let ask = |position: usize, addon: Addon, after: Duration| -> BoxFuture<Answer> {
        let (client, kind, id) = (client.clone(), kind.to_owned(), id.to_owned());
        rt::boxed(async move {
            if !after.is_zero() {
                rt::sleep(after).await;
            }
            let r = client.streams(&addon, &kind, &id).await;
            (position, addon, r)
        })
    };
    let mut jobs = addons
        .iter()
        .enumerate()
        .filter(|(_, a)| a.supports(Resource::Stream, kind, id))
        .map(|(position, a)| ask(position, a.clone(), Duration::ZERO))
        .collect::<FuturesUnordered<_>>();
    let mut found = Vec::new();
    // The addons already asked again, by position.
    let mut retried = Vec::new();
    let mut deadline = started + timing.limit;
    let (mut weak, mut strong) = (false, false);
    // Requests still on their first try: with something to play, a retry isn't waited for.
    let mut first = jobs.len();
    loop {
        if (weak || strong) && first == 0 {
            break;
        }
        // With nothing to play yet there is no wait to cut short: any addon still asking may
        // be the one that has it.
        let next = if weak || strong {
            rt::timeout_at(deadline, jobs.next()).await.ok().flatten()
        } else {
            jobs.next().await
        };
        let Some((position, addon, result)) = next else {
            break;
        };
        if !retried.contains(&position) {
            first -= 1;
        }
        match result {
            Ok(streams) if !streams.is_empty() => {
                // Only links this device would try start the countdown for slower add-ons.
                if !strong && streams.iter().any(|s| usable(s) && good(s)) {
                    strong = true;
                    deadline = deadline.min(Instant::now() + timing.grace);
                } else if !weak && streams.iter().any(&usable) {
                    weak = true;
                    deadline = deadline.min(Instant::now() + timing.grace_weak);
                }
                found.push(answer(position, &addon, streams));
            }
            Ok(_) => {}
            Err(e) => {
                tracing::debug!(addon = %addon.manifest.id, error = %e, "no streams");
                if started.elapsed() < timing.limit && !retried.contains(&position) {
                    retried.push(position);
                    jobs.push(ask(position, addon, RETRY_AFTER));
                }
            }
        }
    }
    // The order addons answered in is luck: keep the person's order.
    found.sort_by_key(|f| f.position);
    let late = (!jobs.is_empty()).then(|| {
        rt::boxed(async move {
            let mut late = Vec::new();
            while let Some((position, addon, result)) = jobs.next().await {
                match result {
                    Ok(streams) if !streams.is_empty() => {
                        late.push(answer(position, &addon, streams));
                    }
                    Ok(_) => {}
                    Err(e) => tracing::debug!(addon = %addon.manifest.id, error = %e, "no streams"),
                }
            }
            late.sort_by_key(|f| f.position);
            late
        })
    });
    Gathered { found, late }
}

fn answer(position: usize, addon: &Addon, streams: Vec<Stream>) -> Found {
    Found {
        addon_url: addon.transport_url.clone(),
        addon_name: addon.manifest.name.clone(),
        position,
        streams,
    }
}
