//! The line in front of TMDB: a few requests at once, in the order they came.
//!
//! async-lock's semaphore gives a free place to whoever asks first, before those already
//! waiting. The cards ask in batches of dozens, each one asking as another ends: they took every
//! place as it came free, and a title opened meanwhile waited for all of them.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use futures::channel::oneshot;

#[derive(Default)]
struct Line {
    free: usize,
    /// Who waits, the first to come first. Each is handed a [`Turn`]; one that gave up
    /// meanwhile is passed over.
    waiting: VecDeque<oneshot::Sender<Turn>>,
}

pub(super) struct Gate(Arc<Mutex<Line>>);

/// A place past the gate, handed to the next in line when dropped.
pub(super) struct Turn(Arc<Mutex<Line>>);

impl Gate {
    pub(super) fn new(places: usize) -> Self {
        Self(Arc::new(Mutex::new(Line {
            free: places,
            ..Line::default()
        })))
    }

    pub(super) async fn acquire(&self) -> Turn {
        let mine = {
            let mut line = self.0.lock().unwrap_or_else(|e| e.into_inner());
            if line.free > 0 {
                line.free -= 1;
                return Turn(self.0.clone());
            }
            let (next, mine) = oneshot::channel();
            line.waiting.push_back(next);
            mine
        };
        // Whoever takes a sender out of the line sends a turn with it.
        mine.await.expect("the line outlives who waits in it")
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        let next = {
            let mut line = self.0.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                match line.waiting.pop_front() {
                    Some(next) if next.is_canceled() => {}
                    Some(next) => break next,
                    None => {
                        line.free += 1;
                        return;
                    }
                }
            }
        };
        // Given up right now: the turn comes back unsent, and dropping it hands it on.
        let _ = next.send(Turn(self.0.clone()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::FutureExt;

    /// First come, first served, also against whoever comes as a place gets free.
    #[test]
    fn turns_are_given_in_the_order_they_were_asked_for() {
        let gate = Gate::new(1);
        let first = gate.acquire().now_or_never().unwrap();
        let (mut second, mut third) = (Box::pin(gate.acquire()), Box::pin(gate.acquire()));
        assert!((&mut second).now_or_never().is_none());
        assert!((&mut third).now_or_never().is_none());
        drop(first);
        assert!(gate.acquire().now_or_never().is_none(), "behind the others");
        assert!((&mut third).now_or_never().is_none());
        let second = second.now_or_never().unwrap();
        drop(second);
        drop(third.now_or_never().unwrap());
        assert!(gate.acquire().now_or_never().is_some());
    }

    /// Who stops waiting (a time limit, a page left) loses no place for the others: neither
    /// before its turn nor once it was handed one.
    #[test]
    fn a_turn_nobody_takes_goes_to_the_next() {
        let gate = Gate::new(1);
        for handed in [false, true] {
            let first = gate.acquire().now_or_never().unwrap();
            let (mut gone, mut next) = (Box::pin(gate.acquire()), Box::pin(gate.acquire()));
            assert!((&mut gone).now_or_never().is_none());
            assert!((&mut next).now_or_never().is_none());
            if handed {
                drop(first);
                drop(gone);
            } else {
                drop(gone);
                drop(first);
            }
            drop(next.now_or_never().expect("its turn"));
        }
        assert_eq!(gate.0.lock().unwrap().free, 1);
    }
}
