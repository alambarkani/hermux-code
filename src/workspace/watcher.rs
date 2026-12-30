use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::Result;
use crossbeam_channel::{Receiver, unbounded};
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};

/// Changes are collected for this long so that a build or checkout causes one refresh.
const SETTLE_TIME: Duration = Duration::from_millis(250);
const LONGEST_DELAY: Duration = Duration::from_secs(2);

/// Reports files changed by other programs.
pub struct WorkspaceWatcher {
    _watcher: RecommendedWatcher,
    receiver: Receiver<PathBuf>,
    changed: HashSet<PathBuf>,
    first_change: Option<Instant>,
    last_change: Option<Instant>,
}

impl WorkspaceWatcher {
    pub fn new(root: &Path, wake: impl Fn() + Send + 'static) -> Result<Self> {
        let (sender, receiver) = unbounded();
        let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
            let Ok(event) = event else {
                return;
            };
            if matches!(event.kind, EventKind::Access(_)) {
                return;
            }
            let mut sent = false;
            for path in event.paths.into_iter().filter(|path| is_relevant(path)) {
                sent |= sender.send(path).is_ok();
            }
            if sent {
                wake();
            }
        })?;
        watcher.watch(root, RecursiveMode::Recursive)?;
        Ok(Self {
            _watcher: watcher,
            receiver,
            changed: HashSet::new(),
            first_change: None,
            last_change: None,
        })
    }

    /// Returns the changed paths once things have settled.
    pub fn poll(&mut self) -> Option<HashSet<PathBuf>> {
        for path in self.receiver.try_iter() {
            self.changed.insert(path);
            let now = Instant::now();
            self.first_change.get_or_insert(now);
            self.last_change = Some(now);
        }
        let settled = self.last_change?.elapsed() >= SETTLE_TIME
            || self.first_change?.elapsed() >= LONGEST_DELAY;
        if !settled {
            return None;
        }
        self.first_change = None;
        self.last_change = None;
        Some(std::mem::take(&mut self.changed))
    }

    pub fn is_settling(&self) -> bool {
        self.last_change.is_some()
    }
}

/// Git rewrites many internal files, but only these tell that the state shown has changed.
fn is_relevant(path: &Path) -> bool {
    let mut parts = path.iter().skip_while(|part| *part != ".git").skip(1);
    let Some(inside_git) = parts.next() else {
        return path.file_name().is_none_or(|name| name != ".git");
    };
    matches!(inside_git.to_str(), Some("HEAD" | "index" | "refs" | "MERGE_HEAD"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn git_internals_are_ignored_except_for_state_files() {
        assert!(is_relevant(Path::new("repo/src/main.rs")));
        assert!(is_relevant(Path::new("repo/.git/index")));
        assert!(!is_relevant(Path::new("repo/.git/index.lock")));
        assert!(!is_relevant(Path::new("repo/.git/objects/ab/cd")));
    }
}
