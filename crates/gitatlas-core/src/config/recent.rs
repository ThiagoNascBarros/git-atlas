//! Recently opened repositories.

use std::{
    io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
};

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::support::fs::{read_json, write_json};

const MAX_UNPINNED: usize = 30;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecentEntry {
    pub path: PathBuf,
    pub opened: Timestamp,
    #[serde(default)]
    pub pinned: bool,
}

/// List stored on disk.
///
/// Clones share a lock, so concurrent changes in the same process are not lost.
#[derive(Debug, Clone)]
pub struct RecentStore {
    file: PathBuf,
    lock: Arc<Mutex<()>>,
}

impl RecentStore {
    pub fn new(file: impl Into<PathBuf>) -> Self {
        Self { file: file.into(), lock: Arc::default() }
    }

    /// The pinned ones first, and each part from the most recent to the oldest.
    pub fn list(&self) -> io::Result<Vec<RecentEntry>> {
        read_json(&self.file)
    }

    /// Records that `path` was opened now, keeping the pinned mark.
    pub fn touch(&self, path: &Path, now: Timestamp) -> io::Result<()> {
        self.update(|entries| {
            let pinned = entries.iter().any(|entry| entry.path == path && entry.pinned);
            entries.retain(|entry| entry.path != path);
            entries.push(RecentEntry { path: path.to_path_buf(), opened: now, pinned });
        })
    }

    pub fn set_pinned(&self, path: &Path, pinned: bool) -> io::Result<()> {
        self.update(|entries| {
            for entry in entries.iter_mut().filter(|entry| entry.path == path) {
                entry.pinned = pinned;
            }
        })
    }

    pub fn remove(&self, path: &Path) -> io::Result<()> {
        self.update(|entries| entries.retain(|entry| entry.path != path))
    }

    fn update(&self, change: impl FnOnce(&mut Vec<RecentEntry>)) -> io::Result<()> {
        // The lock protects no in-memory data, so an earlier panic does not invalidate it.
        let _guard = self.lock.lock().unwrap_or_else(PoisonError::into_inner);
        let mut entries = self.list()?;
        change(&mut entries);
        entries.sort_by_key(|entry| std::cmp::Reverse((entry.pinned, entry.opened)));
        let mut unpinned = 0;
        entries.retain(|entry| {
            unpinned += usize::from(!entry.pinned);
            entry.pinned || unpinned <= MAX_UNPINNED
        });
        write_json(&self.file, &entries)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> Timestamp {
        text.parse().unwrap()
    }

    fn store() -> (tempfile::TempDir, RecentStore) {
        let dir = tempfile::tempdir().unwrap();
        let store = RecentStore::new(dir.path().join("sub/recent.json"));
        (dir, store)
    }

    #[test]
    fn pinned_ones_stay_on_top() {
        let (_dir, store) = store();
        store.touch(Path::new("/a"), at("2026-01-01T00:00:00Z")).unwrap();
        store.set_pinned(Path::new("/a"), true).unwrap();
        store.touch(Path::new("/b"), at("2026-01-02T00:00:00Z")).unwrap();
        store.touch(Path::new("/a"), at("2026-01-03T00:00:00Z")).unwrap();
        store.touch(Path::new("/b"), at("2026-01-04T00:00:00Z")).unwrap();

        let entries = store.list().unwrap();
        let summary: Vec<_> =
            entries.iter().map(|e| (e.path.to_str().unwrap(), e.pinned)).collect();
        assert_eq!(summary, [("/a", true), ("/b", false)]);
    }

    #[test]
    fn old_unpinned_entries_are_dropped_but_pinned_stay() {
        let (_dir, store) = store();
        store.touch(Path::new("/fixo"), at("2020-01-01T00:00:00Z")).unwrap();
        store.set_pinned(Path::new("/fixo"), true).unwrap();
        for n in 0..40 {
            let when = at("2026-01-01T00:00:00Z") + jiff::SignedDuration::from_mins(n);
            store.touch(Path::new(&format!("/p{n}")), when).unwrap();
        }
        let entries = store.list().unwrap();
        assert_eq!(entries.len(), MAX_UNPINNED + 1);
        assert_eq!(entries[0].path, Path::new("/fixo"));
    }

    #[test]
    fn simultaneous_changes_are_all_kept() {
        let (_dir, store) = store();
        std::thread::scope(|scope| {
            for n in 0..20 {
                let store = store.clone();
                scope.spawn(move || {
                    store.touch(Path::new(&format!("/p{n}")), Timestamp::now()).unwrap();
                });
            }
        });
        assert_eq!(store.list().unwrap().len(), 20);
    }
}
