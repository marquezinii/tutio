//! Asking every add-on for a title's streams at once, without waiting on the slow ones.

use std::time::{Duration, Instant};

use futures::StreamExt;
use futures::stream::FuturesUnordered;

use super::Found;
use super::traits::playable;
use crate::addon::{Addon, AddonClient, Resource};

/// Ask every addon that can serve `id` at once. Returns when all answered, or `grace` after
/// the first addon with streams answered (slow addons don't hold up playback), or at `limit`.
pub async fn gather(
    client: &AddonClient,
    addons: &[Addon],
    kind: &str,
    id: &str,
    grace: Duration,
    limit: Duration,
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
    let mut deadline = started + limit;
    let mut started_grace = false;
    loop {
        let next = tokio::time::timeout_at(deadline.into(), jobs.next()).await;
        let Ok(Some((position, addon, result, elapsed))) = next else {
            break;
        };
        match result {
            Ok(streams) if !streams.is_empty() => {
                // Only links Tutio can play start the countdown for slower add-ons.
                if streams.iter().any(playable) && !started_grace {
                    started_grace = true;
                    deadline = deadline.min(Instant::now() + grace);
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
    found
}
