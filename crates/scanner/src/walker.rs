//! Parallel walker.
//!
//! Rayon workers list directories and send one batch per directory to the
//! builder (the thread that called [`scan`]). The builder owns the tree, appends
//! each batch as a contiguous run of child nodes, queues subdirectories and
//! folds recursive totals once all batches are in.

use std::collections::{HashSet, VecDeque};
use std::ffi::{OsStr, OsString};
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

use rayon::ThreadPoolBuilder;

use crate::platform::{self, VolumePolicy};
use crate::tree::{flags, Node, NodeKind, Tree, NO_NODE, ROOT_ID};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScanOptions {
    /// Stay on the scanned file system. When scanning `/`, the Data volume is
    /// treated as part of the same file system so `/Users` and friends are
    /// included while other mounted volumes are not.
    pub one_filesystem: bool,
}

impl Default for ScanOptions {
    fn default() -> Self {
        Self {
            one_filesystem: true,
        }
    }
}

/// Snapshot of the scan so far. `bytes` is the allocated size of everything
/// discovered so far, not a recursive total of a finished tree.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScanProgress {
    pub dirs: u64,
    pub files: u64,
    pub bytes: u64,
    pub unreadable_dirs: u64,
    pub cloud_only: u64,
    pub elapsed_ms: u64,
}

#[derive(Debug, thiserror::Error)]
pub enum ScanError {
    #[error("Cannot read {path}: {source}")]
    Root {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("The file system tree is too large to index")]
    TooLarge,
    #[error("Could not start scanner threads: {0}")]
    Threads(String),
}

#[derive(Clone)]
struct DirJob {
    parent_id: u32,
    path: PathBuf,
}

struct RawEntry {
    name: OsString,
    size: u64,
    apparent: u64,
    kind: NodeKind,
    flags: u16,
    dev: u64,
    ino: u64,
}

struct Batch {
    job: DirJob,
    entries: Vec<RawEntry>,
    read_failed: bool,
}

struct Queue {
    jobs: VecDeque<DirJob>,
    done: bool,
}

struct Shared<'a> {
    queue: Mutex<Queue>,
    ready: Condvar,
    cancel: &'a AtomicBool,
    hardlinks: Mutex<HashSet<(u64, u64)>>,
    tx: mpsc::Sender<Batch>,
    policy: VolumePolicy,
}

/// Scan `root` and return the completed (or cancelled, partial) tree.
///
/// `cancel` is polled while scanning; setting it makes the scan stop and
/// return a tree with `cancelled = true`. `on_progress` is called from the
/// calling thread at most about every 50 ms.
pub fn scan<F>(
    root: &Path,
    options: &ScanOptions,
    cancel: &AtomicBool,
    mut on_progress: F,
) -> Result<Tree, ScanError>
where
    F: FnMut(ScanProgress) + Send,
{
    let started = Instant::now();
    let root = normalize_root(root);
    let root_display = root.display().to_string();
    let root_md = fs::symlink_metadata(&root).map_err(|source| ScanError::Root {
        path: root_display,
        source,
    })?;

    let root_name: OsString = root
        .file_name()
        .map(OsStr::to_os_string)
        .unwrap_or_else(|| root.as_os_str().to_os_string());

    let root_kind = kind_of(&root_md);
    let mut root_flags = 0u16;
    if platform::is_dataless(&root_md) {
        root_flags |= flags::CLOUD_ONLY;
    }
    let root_own_size = root_md.blocks().saturating_mul(512);
    let root_own_apparent = root_md.len();
    let root_node = Node {
        parent: NO_NODE,
        first_child: NO_NODE,
        child_count: 0,
        name_off: 0,
        name_len: 0,
        size: root_own_size,
        apparent: root_own_apparent,
        own_size: root_own_size,
        own_apparent: root_own_apparent,
        files: u32::from(root_kind != NodeKind::Dir),
        dirs: 0,
        dev: root_md.dev(),
        ino: root_md.ino(),
        kind: root_kind,
        flags: root_flags,
    };

    let mut tree = Tree::new(root.clone(), &root_name, root_node);
    if root_flags & flags::CLOUD_ONLY != 0 {
        tree.cloud_only = 1;
        tree.elapsed_ms = elapsed_ms(started);
        on_progress(ScanProgress {
            cloud_only: 1,
            elapsed_ms: tree.elapsed_ms,
            ..ScanProgress::default()
        });
        return Ok(tree);
    }
    // A file (or a symlink, which is never followed) is a one-node tree.
    if root_kind != NodeKind::Dir {
        tree.elapsed_ms = elapsed_ms(started);
        on_progress(ScanProgress {
            files: 1,
            bytes: root_own_size,
            elapsed_ms: tree.elapsed_ms,
            ..ScanProgress::default()
        });
        return Ok(tree);
    }

    let data_dev = if options.one_filesystem {
        platform::data_volume_dev(&root)
    } else {
        None
    };
    let policy = VolumePolicy::new(&root, root_md.dev(), data_dev, options.one_filesystem);

    let (tx, rx) = mpsc::channel::<Batch>();
    // Only the builder receives; the mutex lets the scope closure borrow it.
    let rx = Mutex::new(rx);
    let shared = Shared {
        queue: Mutex::new(Queue {
            jobs: VecDeque::new(),
            done: false,
        }),
        ready: Condvar::new(),
        cancel,
        hardlinks: Mutex::new(HashSet::new()),
        tx,
        policy,
    };

    let workers = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(2)
        .max(2);

    let mut progress = ScanProgress::default();
    let mut last_report = Instant::now();
    on_progress(progress);

    let root_job = DirJob {
        parent_id: ROOT_ID,
        path: root.clone(),
    };
    let mut outstanding = enqueue(&shared, vec![root_job]);
    let mut cancelled = false;
    let mut overflow = false;

    let pool = ThreadPoolBuilder::new()
        .num_threads(workers)
        .thread_name(|i| format!("scanner-{i}"))
        .build()
        .map_err(|e| ScanError::Threads(e.to_string()))?;

    pool.scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|_| worker_loop(&shared));
        }

        while outstanding > 0 {
            if cancel.load(Ordering::Relaxed) {
                cancelled = true;
                break;
            }
            let received = {
                let receiver = rx.lock().unwrap_or_else(|p| p.into_inner());
                receiver.recv_timeout(Duration::from_millis(40))
            };
            let batch = match received {
                Ok(batch) => batch,
                Err(RecvTimeoutError::Timeout) => {
                    if last_report.elapsed() >= Duration::from_millis(50) {
                        progress.elapsed_ms = elapsed_ms(started);
                        on_progress(progress);
                        last_report = Instant::now();
                    }
                    continue;
                }
                // Workers hold a sender for as long as the scope is alive, so
                // this only happens if every worker has exited.
                Err(RecvTimeoutError::Disconnected) => break,
            };
            outstanding -= 1;

            let mut new_jobs = Vec::new();
            apply_batch(
                &mut tree,
                batch,
                &shared,
                &mut progress,
                &mut new_jobs,
                &mut overflow,
            );
            if overflow {
                break;
            }
            outstanding += enqueue(&shared, new_jobs);

            if last_report.elapsed() >= Duration::from_millis(50) {
                progress.elapsed_ms = elapsed_ms(started);
                on_progress(progress);
                last_report = Instant::now();
            }
        }

        // Wake the workers so they can exit.
        {
            let mut queue = shared.queue.lock().unwrap_or_else(|p| p.into_inner());
            queue.done = true;
            drop(queue);
            shared.ready.notify_all();
        }
    });

    // The pool is dropped here: every worker has left its loop.
    if overflow {
        return Err(ScanError::TooLarge);
    }

    roll_up(&mut tree);
    tree.cancelled = cancelled;
    tree.elapsed_ms = elapsed_ms(started);
    progress.elapsed_ms = tree.elapsed_ms;
    on_progress(progress);
    Ok(tree)
}

fn elapsed_ms(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}

fn normalize_root(root: &Path) -> PathBuf {
    let absolute = if root.is_absolute() {
        root.to_path_buf()
    } else {
        match std::env::current_dir() {
            Ok(cwd) => cwd.join(root),
            Err(_) => root.to_path_buf(),
        }
    };
    absolute.components().collect()
}

fn kind_of(md: &fs::Metadata) -> NodeKind {
    let ft = md.file_type();
    if ft.is_dir() {
        NodeKind::Dir
    } else if ft.is_symlink() {
        NodeKind::Symlink
    } else if ft.is_file() {
        NodeKind::File
    } else {
        NodeKind::Other
    }
}

fn enqueue(shared: &Shared, jobs: Vec<DirJob>) -> usize {
    let count = jobs.len();
    if count > 0 {
        let mut queue = shared.queue.lock().unwrap_or_else(|p| p.into_inner());
        queue.jobs.extend(jobs);
        drop(queue);
        shared.ready.notify_all();
    }
    count
}

fn worker_loop(shared: &Shared) {
    loop {
        let job = {
            let mut queue = shared.queue.lock().unwrap_or_else(|p| p.into_inner());
            loop {
                if shared.cancel.load(Ordering::Relaxed) {
                    return;
                }
                if let Some(job) = queue.jobs.pop_front() {
                    break job;
                }
                if queue.done {
                    return;
                }
                queue = shared.ready.wait(queue).unwrap_or_else(|p| p.into_inner());
            }
        };
        if shared.cancel.load(Ordering::Relaxed) {
            return;
        }
        let batch = list_dir(&job, shared);
        if shared.tx.send(batch).is_err() {
            return;
        }
    }
}

fn list_dir(job: &DirJob, shared: &Shared) -> Batch {
    let read_dir = match fs::read_dir(&job.path) {
        Ok(read_dir) => read_dir,
        Err(_) => {
            return Batch {
                job: job.clone(),
                entries: Vec::new(),
                read_failed: true,
            }
        }
    };

    let mut entries = Vec::new();
    for entry in read_dir {
        let Ok(entry) = entry else {
            continue;
        };
        let name = entry.file_name();
        let Ok(md) = entry.metadata() else {
            // The entry vanished or cannot be inspected: keep it, marked.
            entries.push(RawEntry {
                name,
                size: 0,
                apparent: 0,
                kind: NodeKind::Other,
                flags: flags::UNREADABLE,
                dev: 0,
                ino: 0,
            });
            continue;
        };
        let file_type = entry.file_type().unwrap_or_else(|_| md.file_type());
        let kind = if file_type.is_dir() {
            NodeKind::Dir
        } else if file_type.is_symlink() {
            NodeKind::Symlink
        } else if file_type.is_file() {
            NodeKind::File
        } else {
            NodeKind::Other
        };

        let mut entry_flags = 0u16;
        if platform::is_dataless(&md) {
            entry_flags |= flags::CLOUD_ONLY;
        }
        let mut size = md.blocks().saturating_mul(512);
        let mut apparent = md.len();
        if kind != NodeKind::Dir && md.nlink() > 1 {
            let mut seen = shared.hardlinks.lock().unwrap_or_else(|p| p.into_inner());
            if !seen.insert((md.dev(), md.ino())) {
                size = 0;
                apparent = 0;
                entry_flags |= flags::HARDLINK_DUP;
            }
        }
        entries.push(RawEntry {
            name,
            size,
            apparent,
            kind,
            flags: entry_flags,
            dev: md.dev(),
            ino: md.ino(),
        });
    }

    Batch {
        job: job.clone(),
        entries,
        read_failed: false,
    }
}

fn apply_batch(
    tree: &mut Tree,
    batch: Batch,
    shared: &Shared,
    progress: &mut ScanProgress,
    new_jobs: &mut Vec<DirJob>,
    overflow: &mut bool,
) {
    let parent_id = batch.job.parent_id;
    let parent_index = parent_id as usize;
    if parent_index >= tree.nodes.len() {
        return;
    }
    if batch.read_failed {
        tree.nodes[parent_index].flags |= flags::UNREADABLE;
        tree.unreadable_dirs = tree.unreadable_dirs.saturating_add(1);
        progress.unreadable_dirs = progress.unreadable_dirs.saturating_add(1);
        return;
    }

    let first = tree.nodes.len();
    for entry in batch.entries {
        if tree.nodes.len() >= u32::MAX as usize {
            *overflow = true;
            break;
        }
        let Some((name_off, name_len)) = tree.push_name(&entry.name) else {
            *overflow = true;
            break;
        };
        let id = tree.nodes.len() as u32;
        let kind = entry.kind;

        if entry.flags & flags::CLOUD_ONLY != 0 {
            tree.cloud_only = tree.cloud_only.saturating_add(1);
            progress.cloud_only = progress.cloud_only.saturating_add(1);
        }
        if entry.flags & flags::HARDLINK_DUP != 0 {
            tree.hardlink_dups = tree.hardlink_dups.saturating_add(1);
        }
        if kind == NodeKind::Dir {
            progress.dirs = progress.dirs.saturating_add(1);
            // An entry whose metadata could not be read counts as unreadable
            // so totals are never presented as complete.
            if entry.flags & flags::UNREADABLE != 0 {
                tree.unreadable_dirs = tree.unreadable_dirs.saturating_add(1);
                progress.unreadable_dirs = progress.unreadable_dirs.saturating_add(1);
            }
        } else {
            progress.files = progress.files.saturating_add(1);
        }
        progress.bytes = progress.bytes.saturating_add(entry.size);

        tree.nodes.push(Node {
            parent: parent_id,
            first_child: NO_NODE,
            child_count: 0,
            name_off,
            name_len,
            size: entry.size,
            apparent: entry.apparent,
            own_size: entry.size,
            own_apparent: entry.apparent,
            files: u32::from(kind != NodeKind::Dir),
            dirs: 0,
            dev: entry.dev,
            ino: entry.ino,
            kind,
            flags: entry.flags,
        });

        // Only real directories are queued. Symlinks are never followed and
        // cloud-only directories are never listed (listing would download
        // them). Directories macOS refuses to open are marked unreadable when
        // their batch fails; TCC folder prompts (one per protected folder,
        // covering every subfolder once allowed) happen inside `read_dir`.
        if kind == NodeKind::Dir && entry.flags & (flags::CLOUD_ONLY | flags::UNREADABLE) == 0 {
            let child_path = batch.job.path.join(&entry.name);
            if shared.policy.allows_dir(&child_path, entry.dev) {
                new_jobs.push(DirJob {
                    parent_id: id,
                    path: child_path,
                });
            }
        }
    }

    let count = (tree.nodes.len() - first) as u32;
    if count > 0 {
        let parent = &mut tree.nodes[parent_index];
        parent.first_child = first as u32;
        parent.child_count = count;
    }
}

/// Fold child totals into their parents. Child ids are always greater than the
/// parent id, so one reverse pass is enough.
fn roll_up(tree: &mut Tree) {
    for id in (1..tree.nodes.len()).rev() {
        let node = &tree.nodes[id];
        let parent_index = node.parent as usize;
        if parent_index >= tree.nodes.len() || parent_index == id {
            continue;
        }
        let size = node.size;
        let apparent = node.apparent;
        let files = node.files;
        let dirs = node
            .dirs
            .saturating_add(u32::from(node.kind == NodeKind::Dir));
        let parent = &mut tree.nodes[parent_index];
        parent.size = parent.size.saturating_add(size);
        parent.apparent = parent.apparent.saturating_add(apparent);
        parent.files = parent.files.saturating_add(files);
        parent.dirs = parent.dirs.saturating_add(dirs);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_root_strips_trailing_slashes_and_dots() {
        assert_eq!(
            normalize_root(Path::new("/Users/me/")),
            PathBuf::from("/Users/me")
        );
        assert_eq!(normalize_root(Path::new("/")), PathBuf::from("/"));
        assert_eq!(
            normalize_root(Path::new("/Users/./me/")),
            PathBuf::from("/Users/me")
        );
    }

    #[test]
    fn default_options_use_one_filesystem() {
        assert!(ScanOptions::default().one_filesystem);
    }
}
