//! How far along reading a lot of files is, for a page to show while it goes on in the background.

use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

pub struct Progress {
    done: AtomicUsize,
    /// 0: nothing under way.
    total: AtomicUsize,
}

/// Charts read for the MD5 of their notes (only those that weren't before).
pub static LIBRARY: Progress = Progress::new();
/// Songs whose replays are read.
pub static REPLAYS: Progress = Progress::new();
/// Charts of the plays that Weak spots adds up.
pub static PLAYS: Progress = Progress::new();

impl Progress {
    const fn new() -> Self {
        Self { done: AtomicUsize::new(0), total: AtomicUsize::new(0) }
    }

    /// Starts on `total` things; it's over when what this returns goes.
    pub fn start(&self, total: usize) -> Running<'_> {
        self.done.store(0, Relaxed);
        self.total.store(total, Relaxed);
        Running(self)
    }

    /// (done, of how many), while it's under way.
    pub fn now(&self) -> Option<(usize, usize)> {
        let total = self.total.load(Relaxed);
        (total > 0).then(|| (self.done.load(Relaxed).min(total), total))
    }
}

pub struct Running<'a>(&'a Progress);

impl Running<'_> {
    /// One more is done.
    pub fn one(&self) {
        self.0.done.fetch_add(1, Relaxed);
    }
}

impl Drop for Running<'_> {
    fn drop(&mut self) {
        self.0.total.store(0, Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_while_its_under_way() {
        let p = Progress::new();
        assert_eq!(p.now(), None);
        let r = p.start(2);
        assert_eq!(p.now(), Some((0, 2)));
        r.one();
        assert_eq!(p.now(), Some((1, 2)));
        drop(r);
        assert_eq!(p.now(), None);
        // Again, from nothing.
        let _r = p.start(5);
        assert_eq!(p.now(), Some((0, 5)));
    }
}
