//! What async code needs from the platform: the monotonic clock, sleeping, time limits and
//! boxed futures. The core also runs in a browser (wasm32, the web version), where std's clock
//! traps and there is no tokio reactor, so these are the one place the two differ:
//!
//! - native: `std::time::Instant` and tokio's timers, exactly as before;
//! - wasm32: `performance.now()` (web-time) and the browser's `setTimeout` (gloo-timers), a time
//!   limit being the future raced against a sleep. Futures there are not `Send` (a browser's
//!   fetch lives on one thread), so [`BoxFuture`] drops that bound on wasm only.
//!
//! Use these, never `std::time::Instant`, `SystemTime` or `tokio::time`, in the core's code
//! (`tests/no_native_only_time.rs` checks it); the wall clock is [`crate::clock`]. They are
//! public for the apps' own loops that must also run on the web; `tests/wasm.rs` runs them
//! in a JavaScript engine.

use std::future::Future;
use std::time::Duration;

/// The monotonic clock: `std::time::Instant` on native.
pub use web_time::Instant;

/// How long an HTTP request may take when it sets no limit of its own: the apps' client limit
/// (`AddonClient::default`). A native client enforces its own limit for every request; a
/// browser's fetch has none, so there each request carries this one.
pub const REQUEST_LIMIT: Duration = Duration::from_secs(8);

/// A request that can't hang for ever on any platform: [`Limited::limited`] before `send()`.
/// Every request the core sends goes through it or sets its own `timeout`
/// (`tests/no_native_only_time.rs` checks it).
pub trait Limited {
    /// The client's own limit on native; [`REQUEST_LIMIT`] in a browser.
    fn limited(self) -> Self;
}

impl Limited for reqwest::RequestBuilder {
    #[cfg(not(target_arch = "wasm32"))]
    fn limited(self) -> Self {
        self
    }

    #[cfg(target_arch = "wasm32")]
    fn limited(self) -> Self {
        self.timeout(REQUEST_LIMIT)
    }
}

/// A boxed future that outlives its caller: `Send` on native, where the apps move it between
/// threads; not on wasm, where nothing can be.
#[cfg(not(target_arch = "wasm32"))]
pub type BoxFuture<T> = futures::future::BoxFuture<'static, T>;
#[cfg(target_arch = "wasm32")]
pub type BoxFuture<T> = futures::future::LocalBoxFuture<'static, T>;

/// Box a future as a [`BoxFuture`].
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn boxed<T, F: Future<Output = T> + Send + 'static>(f: F) -> BoxFuture<T> {
    futures::FutureExt::boxed(f)
}
#[cfg(target_arch = "wasm32")]
pub(crate) fn boxed<T, F: Future<Output = T> + 'static>(f: F) -> BoxFuture<T> {
    futures::FutureExt::boxed_local(f)
}

/// A time limit ran out before the future finished.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Elapsed;

/// Wait for `duration`.
#[cfg(not(target_arch = "wasm32"))]
pub async fn sleep(duration: Duration) {
    tokio::time::sleep(duration).await;
}

/// `f`'s output, or [`Elapsed`] when it takes longer than `limit`.
#[cfg(not(target_arch = "wasm32"))]
pub async fn timeout<F: Future>(limit: Duration, f: F) -> Result<F::Output, Elapsed> {
    tokio::time::timeout(limit, f).await.map_err(|_| Elapsed)
}

/// `f`'s output, or [`Elapsed`] when it isn't done by `deadline`.
#[cfg(not(target_arch = "wasm32"))]
pub async fn timeout_at<F: Future>(deadline: Instant, f: F) -> Result<F::Output, Elapsed> {
    tokio::time::timeout_at(deadline.into(), f)
        .await
        .map_err(|_| Elapsed)
}

#[cfg(target_arch = "wasm32")]
pub async fn sleep(duration: Duration) {
    // setTimeout fires at once when asked for more than 2^31 - 1 ms: a longer wait is cut to
    // that (about 24 days).
    let ms = u32::try_from(duration.as_millis())
        .unwrap_or(u32::MAX)
        .min(i32::MAX as u32);
    gloo_timers::future::TimeoutFuture::new(ms).await;
}

#[cfg(target_arch = "wasm32")]
pub async fn timeout<F: Future>(limit: Duration, f: F) -> Result<F::Output, Elapsed> {
    use futures::future::{Either, select};
    // The future is polled first, as tokio does: one ready at the limit still wins.
    match select(std::pin::pin!(f), std::pin::pin!(sleep(limit))).await {
        Either::Left((out, _)) => Ok(out),
        Either::Right(_) => Err(Elapsed),
    }
}

#[cfg(target_arch = "wasm32")]
pub async fn timeout_at<F: Future>(deadline: Instant, f: F) -> Result<F::Output, Elapsed> {
    timeout(deadline.saturating_duration_since(Instant::now()), f).await
}
