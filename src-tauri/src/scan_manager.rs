//! Scan state shared by the Tauri commands.
//!
//! Kept free of Tauri types (events go through an [`EventSink`] closure) so it
//! can be unit tested without starting an app.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use scanner::trash::{node_identity, trash_verified};
use scanner::{scan, ScanOptions, SortKey, TrashError, TrashTreeError, Tree};

use crate::dto::{
    summary_from_tree, ChildRow, ChildrenPage, FolderInfo, ScanEvent, SortKeyDto, TrashItemResult,
    TrashReport,
};

pub const STALE_SCAN: &str = "This scan is no longer current. Start a new scan.";
const STILL_RUNNING: &str = "The scan is still running.";
const NODE_GONE: &str = "That item is not available in this scan anymore. Rescan to refresh.";

/// Receives progress and completion events for a scan. Called from the scan
/// thread, never while the manager lock is held.
pub type EventSink = Box<dyn Fn(ScanEvent) + Send>;

struct ActiveScan {
    scan_id: String,
    cancel: Arc<AtomicBool>,
}

struct FinishedScan {
    scan_id: String,
    tree: Tree,
    one_filesystem: bool,
}

struct Inner {
    active: Option<ActiveScan>,
    finished: Option<FinishedScan>,
}

pub struct ScanManager {
    inner: Mutex<Inner>,
    idle: Condvar,
    counter: AtomicU64,
}

impl Default for ScanManager {
    fn default() -> Self {
        Self::new()
    }
}

impl ScanManager {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(Inner {
                active: None,
                finished: None,
            }),
            idle: Condvar::new(),
            counter: AtomicU64::new(0),
        }
    }

    /// Start scanning `root` in the background. Any scan still running is
    /// cancelled. Returns the new scan id immediately.
    pub fn start_scan(
        self: &Arc<Self>,
        root: &str,
        options: &ScanOptions,
        sink: EventSink,
    ) -> Result<String, String> {
        let root_path = resolve_root(root)?;
        // Fail fast on a missing root instead of reporting it asynchronously.
        if let Err(err) = std::fs::symlink_metadata(&root_path) {
            return Err(format!("Cannot read {}: {err}", root_path.display()));
        }

        let scan_id = format!("scan-{}", self.counter.fetch_add(1, Ordering::Relaxed) + 1);
        let cancel = Arc::new(AtomicBool::new(false));
        {
            let mut inner = lock(&self.inner);
            if let Some(previous) = inner.active.take() {
                previous.cancel.store(true, Ordering::Relaxed);
            }
            inner.active = Some(ActiveScan {
                scan_id: scan_id.clone(),
                cancel: Arc::clone(&cancel),
            });
        }

        let manager = Arc::clone(self);
        let thread_scan_id = scan_id.clone();
        let thread_options = options.clone();
        let spawned = std::thread::Builder::new()
            .name("dcleaner-scan".to_string())
            .spawn(move || {
                manager.run_scan(thread_scan_id, root_path, thread_options, cancel, sink);
            });
        if let Err(err) = spawned {
            let mut inner = lock(&self.inner);
            if inner
                .active
                .as_ref()
                .map(|a| a.scan_id == scan_id)
                .unwrap_or(false)
            {
                inner.active = None;
            }
            drop(inner);
            self.idle.notify_all();
            return Err(format!("Could not start the scan: {err}"));
        }
        Ok(scan_id)
    }

    fn run_scan(
        self: Arc<Self>,
        scan_id: String,
        root: PathBuf,
        options: ScanOptions,
        cancel: Arc<AtomicBool>,
        sink: EventSink,
    ) {
        // The sink is behind a mutex so the progress closure can borrow it and
        // still be `Send`, as the scanner requires.
        let sink = Mutex::new(sink);
        let mut last_emit: Option<Instant> = None;
        let result = scan(&root, &options, &cancel, |progress| {
            let now = Instant::now();
            let due = last_emit
                .map(|last| now.duration_since(last) >= Duration::from_millis(100))
                .unwrap_or(true);
            if due {
                last_emit = Some(now);
                let sink = lock(&sink);
                (sink)(ScanEvent::progress(&scan_id, progress));
            }
        });

        match result {
            Ok(tree) => {
                let summary = summary_from_tree(&scan_id, &tree, options.one_filesystem);
                let is_current = {
                    let mut inner = lock(&self.inner);
                    let current = inner
                        .active
                        .as_ref()
                        .map(|a| a.scan_id == scan_id)
                        .unwrap_or(false);
                    if current {
                        // Store the tree before telling the UI, so an immediate
                        // get_children call finds it.
                        inner.finished = Some(FinishedScan {
                            scan_id: scan_id.clone(),
                            tree,
                            one_filesystem: options.one_filesystem,
                        });
                        inner.active = None;
                    }
                    current
                };
                if is_current {
                    let sink = lock(&sink);
                    (sink)(ScanEvent::Finished { summary });
                }
            }
            Err(err) => {
                let is_current = {
                    let mut inner = lock(&self.inner);
                    let current = inner
                        .active
                        .as_ref()
                        .map(|a| a.scan_id == scan_id)
                        .unwrap_or(false);
                    if current {
                        inner.active = None;
                    }
                    current
                };
                if is_current {
                    let sink = lock(&sink);
                    (sink)(ScanEvent::Failed {
                        scan_id,
                        message: err.to_string(),
                    });
                }
            }
        }
        self.idle.notify_all();
    }

    /// Ask the running scan `scan_id` to stop. Returns `Ok(true)` if it was
    /// running, `Ok(false)` if it had already finished.
    pub fn cancel_scan(&self, scan_id: &str) -> Result<bool, String> {
        let inner = lock(&self.inner);
        if let Some(active) = inner.active.as_ref() {
            if active.scan_id == scan_id {
                active.cancel.store(true, Ordering::Relaxed);
                return Ok(true);
            }
            return Err(STALE_SCAN.to_string());
        }
        if inner
            .finished
            .as_ref()
            .map(|f| f.scan_id == scan_id)
            .unwrap_or(false)
        {
            return Ok(false);
        }
        Err(STALE_SCAN.to_string())
    }

    /// One page of a folder's children. `sort` is applied to the whole folder
    /// before paging.
    pub fn get_children(
        &self,
        scan_id: &str,
        node_id: u32,
        offset: u32,
        limit: u32,
        sort: SortKey,
    ) -> Result<ChildrenPage, String> {
        let inner = lock(&self.inner);
        let finished = finished_for(&inner, scan_id)?;
        let tree = &finished.tree;
        let ids = tree
            .children(node_id, sort)
            .ok_or_else(|| NODE_GONE.to_string())?;
        let folder_node = tree.node(node_id).ok_or_else(|| NODE_GONE.to_string())?;
        let folder = FolderInfo::from_tree(tree, node_id, folder_node);
        let total = u32::try_from(ids.len()).unwrap_or(u32::MAX);
        let limit = limit.clamp(1, 1000) as usize;
        let offset_usize = offset as usize;
        let items = if offset_usize >= ids.len() {
            Vec::new()
        } else {
            let end = offset_usize.saturating_add(limit).min(ids.len());
            ids[offset_usize..end]
                .iter()
                .filter_map(|&id| {
                    tree.node(id)
                        .map(|node| ChildRow::from_tree(tree, id, node))
                })
                .collect()
        };
        Ok(ChildrenPage {
            total,
            offset,
            items,
            folder,
        })
    }

    /// Move the given nodes to the macOS Trash one by one. Each item is
    /// re-checked on disk first; failures (missing, changed, protected by the
    /// system) are reported per item and do not stop the others.
    pub fn trash_nodes(&self, scan_id: &str, ids: &[u32]) -> Result<TrashReport, String> {
        let mut inner = lock(&self.inner);
        let finished = finished_for_mut(&mut inner, scan_id)?;
        let one_filesystem = finished.one_filesystem;
        let tree = &mut finished.tree;

        let mut seen: HashSet<u32> = HashSet::new();
        let mut results: Vec<TrashItemResult> = Vec::new();
        let mut trashed = 0u32;
        let mut failed = 0u32;

        for &id in ids {
            if !seen.insert(id) {
                continue;
            }
            let name = tree
                .name(id)
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();

            let outcome: Result<(), String> = (|| {
                let (path, dev, ino) = node_identity(tree, id).map_err(|e| e.to_string())?;
                if path == tree.root_path() {
                    return Err(TrashError::Root.to_string());
                }
                trash_verified(&path, dev, ino).map_err(|e| e.to_string())?;
                tree.mark_trashed(id).map(|_| ()).map_err(|e| match e {
                    TrashTreeError::Root => TrashError::Root.to_string(),
                    TrashTreeError::NotFound => "The item is no longer in this scan".to_string(),
                    TrashTreeError::AlreadyTrashed => "The item was already removed".to_string(),
                })
            })();

            match outcome {
                Ok(()) => {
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

        let summary = summary_from_tree(scan_id, tree, one_filesystem);
        Ok(TrashReport {
            results,
            trashed,
            failed,
            summary,
        })
    }

    /// Absolute path of a live node, used for Reveal in Finder.
    pub fn node_path(&self, scan_id: &str, node_id: u32) -> Result<PathBuf, String> {
        let inner = lock(&self.inner);
        let finished = finished_for(&inner, scan_id)?;
        let node = finished
            .tree
            .node(node_id)
            .ok_or_else(|| NODE_GONE.to_string())?;
        if node.is_trashed() {
            return Err(NODE_GONE.to_string());
        }
        finished
            .tree
            .path(node_id)
            .ok_or_else(|| NODE_GONE.to_string())
    }

    /// Wait until no scan is running.
    #[cfg(test)]
    pub fn wait_until_idle(&self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        let mut inner = lock(&self.inner);
        loop {
            if inner.active.is_none() {
                return true;
            }
            let now = Instant::now();
            if now >= deadline {
                return false;
            }
            let (guard, _) = self
                .idle
                .wait_timeout(inner, deadline - now)
                .unwrap_or_else(|p| p.into_inner());
            inner = guard;
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ScanLookup {
    Running,
    Ready,
    Stale,
}

/// Decide what a `scan_id` refers to, given the ids of the running scan and
/// the last finished scan. While a scan is running, only its own id is known:
/// the previous scan is stale for every command even though its tree is kept
/// until the new scan produces one.
fn lookup_scan(active_id: Option<&str>, finished_id: Option<&str>, scan_id: &str) -> ScanLookup {
    if let Some(active) = active_id {
        return if active == scan_id {
            ScanLookup::Running
        } else {
            ScanLookup::Stale
        };
    }
    match finished_id {
        Some(finished) if finished == scan_id => ScanLookup::Ready,
        _ => ScanLookup::Stale,
    }
}

fn finished_for<'a>(inner: &'a Inner, scan_id: &str) -> Result<&'a FinishedScan, String> {
    let active = inner.active.as_ref().map(|a| a.scan_id.as_str());
    let finished = inner.finished.as_ref().map(|f| f.scan_id.as_str());
    match lookup_scan(active, finished, scan_id) {
        ScanLookup::Running => Err(STILL_RUNNING.to_string()),
        ScanLookup::Stale => Err(STALE_SCAN.to_string()),
        ScanLookup::Ready => inner
            .finished
            .as_ref()
            .ok_or_else(|| STALE_SCAN.to_string()),
    }
}

fn finished_for_mut<'a>(
    inner: &'a mut Inner,
    scan_id: &str,
) -> Result<&'a mut FinishedScan, String> {
    let active = inner.active.as_ref().map(|a| a.scan_id.as_str());
    let finished = inner.finished.as_ref().map(|f| f.scan_id.as_str());
    match lookup_scan(active, finished, scan_id) {
        ScanLookup::Running => Err(STILL_RUNNING.to_string()),
        ScanLookup::Stale => Err(STALE_SCAN.to_string()),
        ScanLookup::Ready => inner
            .finished
            .as_mut()
            .ok_or_else(|| STALE_SCAN.to_string()),
    }
}

/// Expand a leading `~` and make the path absolute without resolving symlinks.
fn resolve_root(input: &str) -> Result<PathBuf, String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err("Enter a folder to scan.".to_string());
    }
    let expanded: PathBuf = if trimmed == "~" || trimmed.starts_with("~/") {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .ok_or_else(|| "Could not determine your home folder.".to_string())?;
        if trimmed == "~" {
            home
        } else {
            home.join(&trimmed[2..])
        }
    } else {
        PathBuf::from(trimmed)
    };
    std::path::absolute(&expanded).map_err(|err| format!("Invalid path: {err}"))
}

/// Parse the sort key sent by the UI. Kept here so commands stay thin.
pub fn sort_key_from_dto(dto: SortKeyDto) -> SortKey {
    dto.into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dto::ScanSummary;
    use std::fs;
    use std::path::Path;
    use std::sync::atomic::AtomicU32;

    static COUNTER: AtomicU32 = AtomicU32::new(0);

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(tag: &str) -> Self {
            let n = COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "dcleaner-manager-test-{}-{}-{}",
                tag,
                std::process::id(),
                n
            ));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).expect("create temp dir");
            Self { path }
        }

        fn path(&self) -> &Path {
            &self.path
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn make_files(root: &Path, names: &[&str]) {
        for (i, name) in names.iter().enumerate() {
            let path = root.join(name);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).expect("create parent");
            }
            fs::write(&path, vec![b'x'; 100 + i * 10]).expect("write");
        }
    }

    type Events = Arc<Mutex<Vec<ScanEvent>>>;

    fn sink() -> (Events, EventSink) {
        let events: Events = Arc::new(Mutex::new(Vec::new()));
        let sink_events = Arc::clone(&events);
        let sink: EventSink = Box::new(move |event| {
            sink_events
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .push(event);
        });
        (events, sink)
    }

    fn finished_summary(events: &Events) -> Option<ScanSummary> {
        let events = events.lock().unwrap_or_else(|p| p.into_inner());
        events.iter().rev().find_map(|event| match event {
            ScanEvent::Finished { summary } => Some(summary.clone()),
            _ => None,
        })
    }

    fn wait(manager: &Arc<ScanManager>) {
        assert!(
            manager.wait_until_idle(Duration::from_secs(20)),
            "scan did not finish in time"
        );
    }

    #[test]
    fn scan_runs_and_serves_paged_children() {
        let dir = TempDir::new("paged");
        make_files(
            dir.path(),
            &["a.bin", "b.bin", "c.bin", "d.bin", "sub/e.bin"],
        );

        let manager = Arc::new(ScanManager::new());
        let (events, sink) = sink();
        let scan_id = manager
            .start_scan(
                &dir.path().display().to_string(),
                &ScanOptions::default(),
                sink,
            )
            .expect("start scan");
        wait(&manager);

        let summary = finished_summary(&events).expect("finished event");
        assert_eq!(summary.scan_id, scan_id);
        assert!(!summary.cancelled);
        assert!(summary.total_size > 0);
        assert_eq!(summary.files, 5);
        assert_eq!(summary.dirs, 1);
        assert!(summary.one_filesystem);
        assert_eq!(
            summary.root_name,
            dir.path().file_name().unwrap_or_default().to_string_lossy()
        );

        let page = manager
            .get_children(&scan_id, 0, 0, 2, SortKey::SizeDesc)
            .expect("first page");
        assert_eq!(page.total, 5);
        assert_eq!(page.offset, 0);
        assert_eq!(page.items.len(), 2);
        assert_eq!(page.folder.id, 0);
        assert_eq!(page.folder.size, summary.total_size);
        assert_eq!(page.folder.files, 5);
        // Size-descending order holds across pages.
        let rest = manager
            .get_children(&scan_id, 0, 2, 10, SortKey::SizeDesc)
            .expect("second page");
        assert_eq!(rest.total, 5);
        assert_eq!(rest.items.len(), 3);
        let all_sizes: Vec<u64> = page
            .items
            .iter()
            .chain(rest.items.iter())
            .map(|row| row.size)
            .collect();
        let mut sorted = all_sizes.clone();
        sorted.sort_unstable_by(|a, b| b.cmp(a));
        assert_eq!(all_sizes, sorted);

        // The first page also carries the top-level dir row.
        let sub = page
            .items
            .iter()
            .chain(rest.items.iter())
            .find(|row| row.name == "sub")
            .expect("sub row");
        assert_eq!(sub.kind, "dir");
        assert!(sub.has_children);
        let sub_page = manager
            .get_children(&scan_id, sub.id, 0, 50, SortKey::NameAsc)
            .expect("sub page");
        assert_eq!(sub_page.total, 1);
        assert_eq!(
            sub_page.items.first().map(|r| r.name.as_str()),
            Some("e.bin")
        );

        // Out-of-range offsets return an empty page, not an error.
        let empty = manager
            .get_children(&scan_id, 0, 99, 10, SortKey::SizeDesc)
            .expect("offset past end");
        assert_eq!(empty.items.len(), 0);
        assert_eq!(empty.total, 5);

        // Unknown node ids are rejected.
        assert!(manager
            .get_children(&scan_id, 9999, 0, 10, SortKey::SizeDesc)
            .is_err());
    }

    #[test]
    fn stale_scan_ids_are_rejected_everywhere() {
        let first = TempDir::new("stale-a");
        let second = TempDir::new("stale-b");
        make_files(first.path(), &["one.bin"]);
        make_files(second.path(), &["two.bin", "three.bin"]);

        let manager = Arc::new(ScanManager::new());
        let (_, sink_a) = sink();
        let scan_a = manager
            .start_scan(
                &first.path().display().to_string(),
                &ScanOptions::default(),
                sink_a,
            )
            .expect("scan a");
        wait(&manager);

        let (events_b, sink_b) = sink();
        let scan_b = manager
            .start_scan(
                &second.path().display().to_string(),
                &ScanOptions::default(),
                sink_b,
            )
            .expect("scan b");
        wait(&manager);
        assert!(finished_summary(&events_b).is_some());

        assert!(matches!(
            manager.get_children(&scan_a, 0, 0, 10, SortKey::SizeDesc),
            Err(ref msg) if msg == STALE_SCAN
        ));
        assert!(matches!(manager.cancel_scan(&scan_a), Err(ref msg) if msg == STALE_SCAN));
        assert!(matches!(
            manager.trash_nodes(&scan_a, &[1]),
            Err(ref msg) if msg == STALE_SCAN
        ));
        assert!(matches!(manager.node_path(&scan_a, 0), Err(ref msg) if msg == STALE_SCAN));
        // A made-up id is stale too.
        assert!(manager
            .get_children("scan-unknown", 0, 0, 10, SortKey::SizeDesc)
            .is_err());

        // The current scan works.
        let page = manager
            .get_children(&scan_b, 0, 0, 10, SortKey::NameAsc)
            .expect("scan b page");
        assert_eq!(page.total, 2);
        assert_eq!(
            manager.node_path(&scan_b, 0).ok().as_deref(),
            Some(second.path())
        );
    }

    #[test]
    fn missing_or_empty_root_is_rejected_synchronously() {
        let manager = Arc::new(ScanManager::new());
        let (_, sink_a) = sink();
        let missing = std::env::temp_dir().join("dcleaner-definitely-missing-root-dir");
        let err = manager
            .start_scan(
                &missing.display().to_string(),
                &ScanOptions::default(),
                sink_a,
            )
            .err()
            .unwrap_or_default();
        assert!(err.contains("Cannot read"), "unexpected error: {err}");

        let (_, sink_b) = sink();
        assert!(manager
            .start_scan("   ", &ScanOptions::default(), sink_b)
            .is_err());
    }

    #[test]
    fn scan_root_is_never_trashed() {
        let dir = TempDir::new("root-trash");
        make_files(dir.path(), &["keep.bin"]);
        let manager = Arc::new(ScanManager::new());
        let (events, sink) = sink();
        let scan_id = manager
            .start_scan(
                &dir.path().display().to_string(),
                &ScanOptions::default(),
                sink,
            )
            .expect("start scan");
        wait(&manager);
        let before = finished_summary(&events).expect("summary");

        let report = manager.trash_nodes(&scan_id, &[0]).expect("trash report");
        assert_eq!(report.trashed, 0);
        assert_eq!(report.failed, 1);
        assert_eq!(report.results.len(), 1);
        assert!(!report.results[0].ok);
        assert!(report
            .results
            .first()
            .and_then(|r| r.error.as_deref())
            .unwrap_or_default()
            .contains("scan root"));
        // Nothing changed, on disk or in the tree.
        assert!(dir.path().join("keep.bin").exists());
        assert_eq!(report.summary.total_size, before.total_size);
        assert_eq!(report.summary.files, before.files);
    }

    #[test]
    fn unknown_and_duplicate_ids_are_reported_once() {
        let dir = TempDir::new("unknown-trash");
        make_files(dir.path(), &["a.bin"]);
        let manager = Arc::new(ScanManager::new());
        let (_, sink) = sink();
        let scan_id = manager
            .start_scan(
                &dir.path().display().to_string(),
                &ScanOptions::default(),
                sink,
            )
            .expect("start scan");
        wait(&manager);

        let report = manager
            .trash_nodes(&scan_id, &[9999, 0, 9999])
            .expect("trash report");
        assert_eq!(report.results.len(), 2, "duplicate ids are collapsed");
        assert_eq!(report.failed, 2);
        assert_eq!(report.trashed, 0);
        // The scanned file is still on disk.
        assert!(dir.path().join("a.bin").exists());
    }

    #[test]
    fn empty_trash_request_changes_nothing() {
        let dir = TempDir::new("empty-trash");
        make_files(dir.path(), &["a.bin"]);
        let manager = Arc::new(ScanManager::new());
        let (events, sink) = sink();
        let scan_id = manager
            .start_scan(
                &dir.path().display().to_string(),
                &ScanOptions::default(),
                sink,
            )
            .expect("start scan");
        wait(&manager);
        let before = finished_summary(&events).expect("summary");
        let report = manager.trash_nodes(&scan_id, &[]).expect("trash report");
        assert_eq!(report.results.len(), 0);
        assert_eq!(report.trashed, 0);
        assert_eq!(report.failed, 0);
        assert_eq!(report.summary.total_size, before.total_size);
    }

    #[test]
    fn cancel_rejects_stale_ids_and_stops_active_scan() {
        let dir = TempDir::new("cancel");
        let names: Vec<String> = (0..300).map(|i| format!("d{i:03}/f.bin")).collect();
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        make_files(dir.path(), &refs);

        let manager = Arc::new(ScanManager::new());
        let (events, sink) = sink();
        let scan_id = manager
            .start_scan(
                &dir.path().display().to_string(),
                &ScanOptions::default(),
                sink,
            )
            .expect("start scan");
        assert!(matches!(manager.cancel_scan("scan-nope"), Err(ref msg) if msg == STALE_SCAN));
        let was_active = manager.cancel_scan(&scan_id).expect("cancel");
        wait(&manager);

        let summary = finished_summary(&events).expect("finished event even when cancelled");
        assert_eq!(summary.scan_id, scan_id);
        if was_active {
            // Either the cancel was observed (partial totals) or the scan had
            // already completed every directory before the flag was seen.
            assert!(summary.cancelled || summary.dirs == 300);
        } else {
            assert!(!summary.cancelled);
            assert_eq!(summary.dirs, 300);
        }
        // Cancelling a finished scan is a no-op, not an error.
        assert_eq!(manager.cancel_scan(&scan_id), Ok(false));
    }

    #[test]
    fn lookup_rejects_the_previous_scan_while_a_new_one_runs() {
        // Nothing scanned yet.
        assert_eq!(lookup_scan(None, None, "scan-1"), ScanLookup::Stale);
        // The running scan is reported as running, not ready.
        assert_eq!(
            lookup_scan(Some("scan-2"), Some("scan-1"), "scan-2"),
            ScanLookup::Running
        );
        // The previous scan is stale as soon as a new one starts, even though
        // its finished tree is still kept.
        assert_eq!(
            lookup_scan(Some("scan-2"), Some("scan-1"), "scan-1"),
            ScanLookup::Stale
        );
        assert_eq!(
            lookup_scan(Some("scan-2"), None, "scan-1"),
            ScanLookup::Stale
        );
        // Once nothing is running, only the last finished scan is ready.
        assert_eq!(
            lookup_scan(None, Some("scan-2"), "scan-2"),
            ScanLookup::Ready
        );
        assert_eq!(
            lookup_scan(None, Some("scan-2"), "scan-1"),
            ScanLookup::Stale
        );
    }
}
