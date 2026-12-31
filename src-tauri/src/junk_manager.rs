//! State for the junk cleanup view: the latest junk scan and the verified
//! trash / reveal operations on its candidates.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};

use scanner::junk::CandidateInfo;
use scanner::trash::trash_verified;

use crate::dto::{JunkCandidate, JunkScan, JunkTrashReport, TrashItemResult};
use crate::scan_manager::STALE_SCAN;

const ITEM_GONE: &str = "That item is not available in this scan anymore. Rescan to refresh.";
const OUTSIDE_LIBRARY: &str = "Only items inside ~/Library can be moved to the Trash.";

struct JunkState {
    scan_id: String,
    library: PathBuf,
    candidates: Vec<CandidateInfo>,
    removed: HashSet<u32>,
    unreadable_dirs: u64,
}

impl JunkState {
    fn remaining(&self) -> Vec<JunkCandidate> {
        self.candidates
            .iter()
            .enumerate()
            .filter(|(index, _)| !self.removed.contains(&(index_as_u32(*index))))
            .map(|(index, candidate)| candidate_dto(index_as_u32(index), candidate))
            .collect()
    }
}

fn index_as_u32(index: usize) -> u32 {
    u32::try_from(index).unwrap_or(u32::MAX)
}

fn candidate_dto(id: u32, candidate: &CandidateInfo) -> JunkCandidate {
    JunkCandidate {
        id,
        name: candidate.name.clone(),
        kind: candidate.kind.as_str().to_string(),
        size: candidate.size,
        apparent: candidate.apparent,
        app_name: candidate.app.clone(),
        bundle_id: candidate.bundle_id.clone(),
        orphan: candidate.orphan,
        path: candidate.path.display().to_string(),
        is_dir: candidate.is_dir,
    }
}

pub struct JunkManager {
    state: Mutex<Option<JunkState>>,
    counter: AtomicU64,
}

impl Default for JunkManager {
    fn default() -> Self {
        Self::new()
    }
}

impl JunkManager {
    pub fn new() -> Self {
        Self {
            state: Mutex::new(None),
            counter: AtomicU64::new(0),
        }
    }

    /// Store a fresh junk scan and return its UI form. A new scan replaces the
    /// previous one, so ids from the old scan become stale.
    pub fn store(
        &self,
        home: &Path,
        candidates: Vec<CandidateInfo>,
        unreadable_dirs: u64,
    ) -> JunkScan {
        let scan_id = format!("junk-{}", self.counter.fetch_add(1, Ordering::Relaxed) + 1);
        let state = JunkState {
            scan_id: scan_id.clone(),
            library: home.join("Library"),
            candidates,
            removed: HashSet::new(),
            unreadable_dirs,
        };
        let scan = JunkScan {
            scan_id,
            candidates: state.remaining(),
            unreadable_dirs,
        };
        *lock(&self.state) = Some(state);
        scan
    }

    /// Move the given candidates to the Trash. Each item is re-checked on disk
    /// (same device and inode as during the junk scan) right before it is
    /// moved, and must still live inside `~/Library`.
    pub fn trash_items(&self, scan_id: &str, ids: &[u32]) -> Result<JunkTrashReport, String> {
        let mut guard = lock(&self.state);
        let state = guard.as_mut().ok_or_else(|| STALE_SCAN.to_string())?;
        if state.scan_id != scan_id {
            return Err(STALE_SCAN.to_string());
        }

        let mut seen = HashSet::new();
        let mut results = Vec::new();
        let mut trashed = 0u32;
        let mut failed = 0u32;

        for &id in ids {
            if !seen.insert(id) {
                continue;
            }
            let Some(candidate) = usize::try_from(id)
                .ok()
                .and_then(|index| state.candidates.get(index))
            else {
                failed = failed.saturating_add(1);
                results.push(TrashItemResult {
                    id,
                    name: String::new(),
                    ok: false,
                    error: Some(ITEM_GONE.to_string()),
                });
                continue;
            };
            let name = candidate.name.clone();
            let path = candidate.path.clone();
            let (dev, ino) = (candidate.dev, candidate.ino);

            let outcome = if state.removed.contains(&id) {
                Err(ITEM_GONE.to_string())
            } else if !path.starts_with(&state.library) || path == state.library {
                Err(OUTSIDE_LIBRARY.to_string())
            } else {
                trash_verified(&path, dev, ino).map_err(|err| err.to_string())
            };

            match outcome {
                Ok(()) => {
                    state.removed.insert(id);
                    trashed = trashed.saturating_add(1);
                    results.push(TrashItemResult {
                        id,
                        name,
                        ok: true,
                        error: None,
                    });
                }
                Err(message) => {
                    failed = failed.saturating_add(1);
                    results.push(TrashItemResult {
                        id,
                        name,
                        ok: false,
                        error: Some(message),
                    });
                }
            }
        }

        Ok(JunkTrashReport {
            results,
            trashed,
            failed,
            scan_id: scan_id.to_string(),
            candidates: state.remaining(),
            unreadable_dirs: state.unreadable_dirs,
        })
    }

    /// Absolute path of a live junk candidate, used for Reveal in Finder.
    pub fn reveal_path(&self, scan_id: &str, id: u32) -> Result<PathBuf, String> {
        let guard = lock(&self.state);
        let state = guard.as_ref().ok_or_else(|| STALE_SCAN.to_string())?;
        if state.scan_id != scan_id {
            return Err(STALE_SCAN.to_string());
        }
        if state.removed.contains(&id) {
            return Err(ITEM_GONE.to_string());
        }
        usize::try_from(id)
            .ok()
            .and_then(|index| state.candidates.get(index))
            .map(|candidate| candidate.path.clone())
            .ok_or_else(|| ITEM_GONE.to_string())
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::MetadataExt;
    use std::sync::atomic::AtomicU32;

    static COUNTER: AtomicU32 = AtomicU32::new(0);

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(tag: &str) -> Self {
            let n = COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "dcleaner-junk-manager-test-{}-{}-{}",
                tag,
                std::process::id(),
                n
            ));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).expect("create temp dir");
            Self { path }
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn candidate(path: &Path, name: &str) -> CandidateInfo {
        let md = fs::symlink_metadata(path).expect("metadata");
        CandidateInfo {
            path: path.to_path_buf(),
            name: name.to_string(),
            kind: scanner::junk::JunkKind::Cache,
            orphan: true,
            app: "Gone".to_string(),
            bundle_id: Some("com.gone.app".to_string()),
            is_dir: md.file_type().is_dir(),
            size: md.blocks().saturating_mul(512),
            apparent: md.len(),
            dev: md.dev(),
            ino: md.ino(),
        }
    }

    #[test]
    fn stores_scans_and_rejects_stale_ids() {
        let home = TempDir::new("stale");
        let cache = home.path.join("Library/Caches/com.gone.app");
        fs::create_dir_all(&cache).expect("cache dir");
        let manager = JunkManager::new();
        let first = manager.store(&home.path, vec![candidate(&cache, "com.gone.app")], 0);
        assert_eq!(first.scan_id, "junk-1");
        assert_eq!(first.candidates.len(), 1);
        assert_eq!(first.candidates[0].id, 0);
        assert_eq!(first.candidates[0].app_name, "Gone");
        assert!(first.candidates[0].orphan);

        let second = manager.store(&home.path, Vec::new(), 1);
        assert_eq!(second.scan_id, "junk-2");
        assert_eq!(second.unreadable_dirs, 1);

        assert!(matches!(
            manager.reveal_path(&first.scan_id, 0),
            Err(ref msg) if msg == STALE_SCAN
        ));
        assert!(matches!(
            manager.trash_items(&first.scan_id, &[0]),
            Err(ref msg) if msg == STALE_SCAN
        ));
        assert!(manager.reveal_path(&second.scan_id, 0).is_err());
    }

    #[test]
    fn reveal_returns_candidate_paths() {
        let home = TempDir::new("reveal");
        let cache = home.path.join("Library/Caches/com.gone.app");
        fs::create_dir_all(&cache).expect("cache dir");
        let manager = JunkManager::new();
        let scan = manager.store(&home.path, vec![candidate(&cache, "com.gone.app")], 0);
        assert_eq!(
            manager.reveal_path(&scan.scan_id, 0).ok().as_deref(),
            Some(cache.as_path())
        );
    }

    #[test]
    fn trash_refuses_items_outside_the_library() {
        let home = TempDir::new("outside");
        let library_cache = home.path.join("Library/Caches/com.gone.app");
        let elsewhere = home.path.join("Documents/com.gone.app");
        fs::create_dir_all(&library_cache).expect("library cache");
        fs::create_dir_all(&elsewhere).expect("elsewhere dir");
        fs::write(elsewhere.join("keep.txt"), b"keep").expect("write keep");

        let manager = JunkManager::new();
        let scan = manager.store(&home.path, vec![candidate(&elsewhere, "com.gone.app")], 0);
        let report = manager.trash_items(&scan.scan_id, &[0]).expect("report");
        assert_eq!(report.trashed, 0);
        assert_eq!(report.failed, 1);
        assert!(report.results[0]
            .error
            .as_deref()
            .unwrap_or_default()
            .contains("~/Library"));
        // The guard ran before anything was moved.
        assert!(elsewhere.join("keep.txt").exists());
        assert_eq!(report.candidates.len(), 1);
    }

    #[test]
    fn trash_reports_unknown_and_duplicate_ids_once() {
        let home = TempDir::new("unknown");
        let manager = JunkManager::new();
        let scan = manager.store(&home.path, Vec::new(), 0);
        let report = manager.trash_items(&scan.scan_id, &[7, 7]).expect("report");
        assert_eq!(report.results.len(), 1);
        assert_eq!(report.failed, 1);
        assert!(report.results[0]
            .error
            .as_deref()
            .unwrap_or_default()
            .contains("not available"));
    }
}
