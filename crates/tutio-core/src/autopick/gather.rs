//! Asking every add-on for a title's streams at once, without waiting on the slow ones.

use std::time::{Duration, Instant};

use futures::StreamExt;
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

impl Default for Timing {
    fn default() -> Self {
        Self {
            grace: Duration::from_millis(2500),
            grace_weak: Duration::from_secs(6),
            limit: Duration::from_secs(12),
        }
    }
}

/// Ask every addon that can serve `id` at once. Returns when all answered, `grace` after a
/// link that is `good` arrived, `grace_weak` after the first playable one did, or at `limit`.
pub async fn gather(
    client: &AddonClient,
    addons: &[Addon],
    kind: &str,
    id: &str,
    timing: Timing,
    good: impl Fn(&Stream) -> bool,
) -> Vec<Found> {
    let started = Instant::now();
    let mut jobs = addons
        .iter()
        .enumerate()
        .filter(|(_, a)| a.supports(Resource::Stream, kind, id))
        .map(|(position, a)| async move {
            let t0 = Instant::now();
            let r = client.streams(a, kind, id).await;
            (position, a, r, t0.elapsed())
        })
        .collect::<FuturesUnordered<_>>();
    let mut found = Vec::new();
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
                found.push(Found {
                    addon_url: addon.transport_url.clone(),
                    addon_name: addon.manifest.name.clone(),
                    position,
                    streams,
                    elapsed_ms: elapsed.as_millis() as u64,
                });
            }
            Ok(_) => {}
            Err(e) => tracing::debug!(addon = %addon.manifest.id, error = %e, "no streams"),
        }
    }
    // The order addons answered in is luck: keep the person's order.
    found.sort_by_key(|f| f.position);
    found
}
