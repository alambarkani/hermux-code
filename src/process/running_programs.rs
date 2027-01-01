use std::sync::{Condvar, Mutex, PoisonError};
use std::time::Duration;

static RUNNING: ProgramCount = ProgramCount::new();

/// Waits until the programs of extensions have ended, but no longer than the limit. Whoever ends a
/// program does so on a thread, which would stop together with the editor and leave it running.
pub fn wait_until_all_ended(limit: Duration) {
    RUNNING.wait_until_none(limit);
}

/// Counts a program until it is dropped.
pub(super) struct Running(&'static ProgramCount);

impl Running {
    pub fn new() -> Self {
        RUNNING.start()
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        *self.0.count.lock().unwrap_or_else(PoisonError::into_inner) -= 1;
        self.0.ended.notify_all();
    }
}

struct ProgramCount {
    count: Mutex<usize>,
    ended: Condvar,
}

impl ProgramCount {
    const fn new() -> Self {
        Self { count: Mutex::new(0), ended: Condvar::new() }
    }

    fn start(&'static self) -> Running {
        *self.count.lock().unwrap_or_else(PoisonError::into_inner) += 1;
        Running(self)
    }

    fn wait_until_none(&self, limit: Duration) {
        let count = self.count.lock().unwrap_or_else(PoisonError::into_inner);
        let _ = self.ended.wait_timeout_while(count, limit, |count| *count > 0);
    }
}

#[cfg(test)]
mod tests {
    use std::thread;
    use std::time::Instant;

    use super::*;

    #[test]
    fn the_end_waits_for_programs_but_not_forever() {
        static COUNT: ProgramCount = ProgramCount::new();
        let waited = |limit: u64| {
            let started = Instant::now();
            COUNT.wait_until_none(Duration::from_millis(limit));
            started.elapsed()
        };
        assert!(waited(10_000) < Duration::from_secs(5));
        let (first, second) = (COUNT.start(), COUNT.start());
        drop(first);
        assert!(waited(50) >= Duration::from_millis(50));
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(50));
            drop(second);
        });
        assert!(waited(10_000) < Duration::from_secs(5));
    }
}
