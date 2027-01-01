//! Generation-based cancellation token shared between the UI and the sender worker.
//!
//! Every `bump()` starts a new generation. A job remembers the generation it was
//! created for and becomes cancelled as soon as the generation changes. This fixes
//! the Python version's bug where a worker was already sleeping (or being closed)
//! and still typed the text after "Stop" or after the window was closed.

use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

#[derive(Debug)]
pub struct CancelToken {
    generation: Mutex<u64>,
    cv: Condvar,
}

impl Default for CancelToken {
    fn default() -> Self {
        Self::new()
    }
}

impl CancelToken {
    pub fn new() -> Self {
        Self {
            generation: Mutex::new(0),
            cv: Condvar::new(),
        }
    }

    pub fn current(&self) -> u64 {
        *self.generation.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Invalidates everything tied to the previous generation (cancels a pending
    /// delay, aborts an in-progress send, wakes waiters) and returns the new generation.
    pub fn bump(&self) -> u64 {
        let mut g = self.generation.lock().unwrap_or_else(|e| e.into_inner());
        *g += 1;
        let new = *g;
        self.cv.notify_all();
        new
    }

    pub fn is_cancelled(&self, generation: u64) -> bool {
        self.current() != generation
    }

    /// Sleeps up to `duration`, waking early if the generation changes.
    /// Returns `true` if the whole duration elapsed without cancellation.
    pub fn wait(&self, duration: Duration, generation: u64) -> bool {
        let deadline = Instant::now() + duration;
        let mut g = self.generation.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if *g != generation {
                return false;
            }
            let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
                return true;
            };
            if remaining.is_zero() {
                return true;
            }
            let (guard, _timeout) = self
                .cv
                .wait_timeout(g, remaining)
                .unwrap_or_else(|e| e.into_inner());
            g = guard;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wait_completes_for_current_generation() {
        let token = CancelToken::new();
        let generation = token.bump();
        let start = Instant::now();
        assert!(token.wait(Duration::from_millis(30), generation));
        assert!(start.elapsed() >= Duration::from_millis(25));
        assert!(!token.is_cancelled(generation));
    }

    #[test]
    fn bump_wakes_waiter_and_cancels() {
        let token = std::sync::Arc::new(CancelToken::new());
        let generation = token.bump();
        let t2 = token.clone();
        let handle = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(20));
            t2.bump();
        });
        let start = Instant::now();
        assert!(!token.wait(Duration::from_secs(5), generation));
        assert!(start.elapsed() < Duration::from_secs(1));
        assert!(token.is_cancelled(generation));
        handle.join().unwrap();
    }

    #[test]
    fn zero_duration_checks_cancellation() {
        let token = CancelToken::new();
        let generation = token.bump();
        assert!(token.wait(Duration::ZERO, generation));
        token.bump();
        assert!(!token.wait(Duration::ZERO, generation));
    }
}
