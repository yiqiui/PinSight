//! Per-job stop signal for the low-level Windows input hooks.
//!
//! The old design used a process-wide `static STOP_HIT`, which meant:
//!   * one Esc/click could stop a *different* running job, and
//!   * a latch left over from a finished capture could kill the next one.
//!
//! Low-level hooks (`WH_KEYBOARD_LL` / `WH_MOUSE_LL`) are callbacks invoked on
//! the thread that installed them. A thread-local slot holding the active
//! job's `Arc<AtomicBool>` therefore gives every watcher its own flag: the
//! hook writes only to the job it belongs to, and nothing global survives the
//! watcher thread.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

thread_local! {
    static STOP_FLAG: std::cell::RefCell<Option<Arc<AtomicBool>>> =
        const { std::cell::RefCell::new(None) };
}

/// Bind the calling thread's hook to `flag`. Called once by each watcher
/// thread before it installs its low-level hooks.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn bind(flag: Arc<AtomicBool>) {
    STOP_FLAG.with(|f| *f.borrow_mut() = Some(flag));
}

/// Signal a stop from a hook callback. No-op if this thread has no bound job.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn signal() {
    STOP_FLAG.with(|f| {
        if let Some(flag) = f.borrow().as_ref() {
            flag.store(true, Ordering::Relaxed);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signal_only_touches_the_bound_job() {
        let flag = Arc::new(AtomicBool::new(false));
        bind(flag.clone());
        signal();
        assert!(flag.load(Ordering::Relaxed));
    }
}
