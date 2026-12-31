use std::ffi::{OsStr, OsString};
use std::fs;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::{symlink, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use scanner::{flags, scan, NodeKind, ScanError, ScanOptions, SortKey, Tree, ROOT_ID};

static COUNTER: AtomicU32 = AtomicU32::new(0);

/// Self-cleaning temporary directory. Every test that creates or removes files
/// does so only inside one of these.
struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(tag: &str) -> Self {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "dcleaner-scanner-test-{}-{}-{}",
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
        restore_permissions(&self.path);
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn restore_permissions(path: &Path) {
    if let Ok(md) = fs::symlink_metadata(path) {
        if md.is_dir() {
            let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o755));
            if let Ok(entries) = fs::read_dir(path) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    if let Ok(md) = fs::symlink_metadata(&p) {
                        if md.is_dir() {
                            restore_permissions(&p);
                        }
                    }
                }
            }
        }
    }
}

fn write(path: &Path, bytes: usize) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent");
    }
    fs::write(path, vec![b'x'; bytes]).expect("write file");
}

fn own_disk_usage(path: &Path) -> u64 {
    fs::symlink_metadata(path)
        .expect("lstat")
        .blocks()
        .saturating_mul(512)
}

fn run_scan(root: &Path) -> Tree {
    let cancel = AtomicBool::new(false);
    scan(root, &ScanOptions::default(), &cancel, |_| {}).expect("scan should succeed")
}

fn find_child(tree: &Tree, parent: u32, name: &str) -> u32 {
    let ids = tree.children(parent, SortKey::NameAsc).expect("children");
    for id in ids {
        if tree.name(id) == Some(OsStr::new(name)) {
            return id;
        }
    }
    panic!("child {name} not found under {parent}");
}

#[test]
fn nested_totals_match_allocated_blocks_and_apparent_sizes() {
    let dir = TempDir::new("nested");
    let root = dir.path();
    write(&root.join("a.txt"), 1000);
    write(&root.join("sub/b.bin"), 5000);
    write(&root.join("sub/deeper/c.bin"), 20000);
    write(&root.join("sub/deeper/.hidden"), 10);
    fs::create_dir_all(root.join("empty")).expect("empty dir");

    let tree = run_scan(root);

    let mut expected_size = 0u64;
    let mut expected_apparent = 0u64;
    for rel in [
        "",
        "a.txt",
        "sub",
        "sub/b.bin",
        "sub/deeper",
        "sub/deeper/c.bin",
        "sub/deeper/.hidden",
        "empty",
    ] {
        let p = root.join(rel);
        expected_size += own_disk_usage(&p);
        expected_apparent += fs::symlink_metadata(&p).expect("lstat").len();
    }

    let top = tree.node(ROOT_ID).expect("root node");
    assert_eq!(top.kind, NodeKind::Dir);
    assert_eq!(top.size, expected_size);
    assert_eq!(top.apparent, expected_apparent);
    // 4 non-directory entries, 3 directories below the root.
    assert_eq!(top.files, 4);
    assert_eq!(top.dirs, 3);
    assert_eq!(tree.name(ROOT_ID), root.file_name());
    assert_eq!(tree.path(ROOT_ID).as_deref(), Some(root));
    assert_eq!(tree.root_path(), root);
    assert_eq!(tree.len(), 8);
    assert!(!tree.cancelled);
    assert_eq!(tree.unreadable_dirs, 0);
    assert_eq!(tree.cloud_only, 0);
    assert_eq!(tree.hardlink_dups, 0);

    // Children are contiguous and directly after their parent.
    let sub = find_child(&tree, ROOT_ID, "sub");
    let sub_node = tree.node(sub).expect("sub node");
    assert_eq!(sub_node.kind, NodeKind::Dir);
    let sub_children = tree.children(sub, SortKey::NameAsc).expect("sub children");
    assert_eq!(sub_children.len(), 2);
    let first = *sub_children.iter().min().expect("first child");
    let last = *sub_children.iter().max().expect("last child");
    assert_eq!(last - first, 1);
    assert!(first > sub);

    // Paths are rebuilt from parent links and the shared name buffer.
    let c = find_child(&tree, find_child(&tree, sub, "deeper"), "c.bin");
    assert_eq!(tree.path(c), Some(root.join("sub/deeper/c.bin")));
    let hidden = find_child(&tree, find_child(&tree, sub, "deeper"), ".hidden");
    assert_eq!(tree.name(hidden), Some(OsStr::new(".hidden")));
    assert!(tree.node(hidden).expect("hidden").size > 0);

    // The root's recursive total is the sum of its children's totals plus its own blocks.
    let children = tree
        .children(ROOT_ID, SortKey::SizeDesc)
        .expect("root children");
    let child_sum: u64 = children
        .iter()
        .map(|&id| tree.node(id).expect("child").size)
        .sum();
    let root_own = fs::symlink_metadata(root).expect("lstat").blocks() * 512;
    assert_eq!(top.size, child_sum + root_own);
}

#[test]
fn hardlinks_are_counted_once() {
    let dir = TempDir::new("hardlink");
    let root = dir.path();
    write(&root.join("original.bin"), 8192);
    fs::hard_link(root.join("original.bin"), root.join("link.bin")).expect("hard link");

    let tree = run_scan(root);
    let original = find_child(&tree, ROOT_ID, "original.bin");
    let link = find_child(&tree, ROOT_ID, "link.bin");
    let o = tree.node(original).expect("original");
    let l = tree.node(link).expect("link");
    let allocated = own_disk_usage(&root.join("original.bin"));
    assert!(allocated >= 8192);
    assert_eq!(o.size, allocated);
    assert_eq!(o.apparent, 8192);
    assert_eq!(l.size, 0);
    assert_eq!(l.apparent, 0);
    assert!(l.has_flag(flags::HARDLINK_DUP));
    assert!(!o.has_flag(flags::HARDLINK_DUP));
    assert_eq!(tree.hardlink_dups, 1);

    let top = tree.node(ROOT_ID).expect("root");
    assert_eq!(top.size, allocated + own_disk_usage(root));
    assert_eq!(
        top.apparent,
        8192 + fs::symlink_metadata(root).expect("lstat").len()
    );
    // Both names are still listed.
    assert_eq!(top.files, 2);
}

#[test]
fn symlinks_are_never_followed() {
    let dir = TempDir::new("symlink");
    let root = dir.path();
    write(&root.join("real/data.bin"), 4096);
    symlink(root.join("real"), root.join("alias")).expect("dir symlink");
    symlink(root.join("real/data.bin"), root.join("file-alias")).expect("file symlink");

    let tree = run_scan(root);
    let alias = find_child(&tree, ROOT_ID, "alias");
    let alias_node = tree.node(alias).expect("alias");
    assert_eq!(alias_node.kind, NodeKind::Symlink);
    assert!(!tree.has_children(alias));
    assert_eq!(tree.children(alias, SortKey::NameAsc), Some(Vec::new()));

    let file_alias = find_child(&tree, ROOT_ID, "file-alias");
    assert_eq!(
        tree.node(file_alias).expect("file alias").kind,
        NodeKind::Symlink
    );

    // real/data.bin must be counted exactly once (not again through either link).
    let real = find_child(&tree, ROOT_ID, "real");
    let expected = own_disk_usage(&root.join("real/data.bin"))
        + own_disk_usage(&root.join("real"))
        + own_disk_usage(&root.join("alias"))
        + own_disk_usage(&root.join("file-alias"))
        + own_disk_usage(root);
    let top = tree.node(ROOT_ID).expect("root");
    assert_eq!(top.size, expected);
    // One real file (data.bin) inside `real`, and three non-directories at the top level.
    assert_eq!(tree.node(real).expect("real").files, 1);
    assert_eq!(top.files, 3);
}

#[test]
fn unreadable_directory_is_flagged_and_scan_continues() {
    let dir = TempDir::new("unreadable");
    let root = dir.path();
    write(&root.join("visible.txt"), 123);
    write(&root.join("locked/secret.txt"), 456);

    fs::set_permissions(root.join("locked"), fs::Permissions::from_mode(0o000)).expect("chmod");

    // Permission bits do not stop a privileged user; nothing to assert then.
    if fs::read_dir(root.join("locked")).is_ok() {
        return;
    }

    let tree = run_scan(root);
    let locked = find_child(&tree, ROOT_ID, "locked");
    let node = tree.node(locked).expect("locked node");
    assert!(node.has_flag(flags::UNREADABLE));
    assert_eq!(tree.unreadable_dirs, 1);
    assert_eq!(tree.children(locked, SortKey::NameAsc), Some(Vec::new()));
    assert!(tree.node(ROOT_ID).expect("root").size > 0);
    let visible = find_child(&tree, ROOT_ID, "visible.txt");
    assert_eq!(
        tree.node(visible).expect("visible").size,
        own_disk_usage(&root.join("visible.txt"))
    );
}

#[test]
fn protected_folder_names_are_scanned_with_all_their_subfolders() {
    let dir = TempDir::new("main-dirs");
    let root = dir.path();
    write(&root.join("Documents/reports/2026/q4.txt"), 300);
    write(&root.join("Desktop/notes/todo.txt"), 200);
    write(&root.join("Downloads/archive/file.bin"), 400);

    let tree = run_scan(root);

    assert_eq!(tree.unreadable_dirs, 0);
    for (main, sub) in [
        ("Documents", "reports/2026/q4.txt"),
        ("Desktop", "notes/todo.txt"),
        ("Downloads", "archive/file.bin"),
    ] {
        let mut id = find_child(&tree, ROOT_ID, main);
        let mut path = root.join(main);
        for part in sub.split('/') {
            id = find_child(&tree, id, part);
            path = path.join(part);
        }
        assert_eq!(
            tree.node(id).expect("file node").size,
            own_disk_usage(&path),
            "{main}/{sub} should be included"
        );
    }
}

#[test]
fn root_can_be_a_single_file() {
    let dir = TempDir::new("single");
    let file = dir.path().join("only.txt");
    write(&file, 2048);

    let tree = run_scan(&file);
    assert_eq!(tree.len(), 1);
    let root = tree.node(ROOT_ID).expect("root");
    assert_eq!(root.kind, NodeKind::File);
    assert_eq!(root.size, own_disk_usage(&file));
    assert_eq!(root.apparent, 2048);
    assert_eq!(root.files, 1);
    assert_eq!(tree.children(ROOT_ID, SortKey::NameAsc), Some(Vec::new()));
    assert_eq!(tree.name(ROOT_ID), Some(OsStr::new("only.txt")));
}

#[test]
fn missing_root_is_an_error() {
    let dir = TempDir::new("missing");
    let cancel = AtomicBool::new(false);
    let result = scan(
        &dir.path().join("does-not-exist"),
        &ScanOptions::default(),
        &cancel,
        |_| {},
    );
    assert!(matches!(result, Err(ScanError::Root { .. })));
}

#[test]
fn non_utf8_names_round_trip_through_the_name_buffer() {
    let dir = TempDir::new("nonutf8");
    let root = dir.path();
    let raw = OsString::from_vec(vec![b'b', b'a', b'd', 0xFF, b'.', b'b', b'i', b'n']);
    let file = root.join(&raw);
    // APFS refuses non-UTF-8 names; on a file system that allows them the name
    // must come back byte for byte.
    if fs::write(&file, vec![b'x'; 77]).is_err() {
        return;
    }

    let tree = run_scan(root);
    let children = tree.children(ROOT_ID, SortKey::NameAsc).expect("children");
    let found = children
        .iter()
        .find(|&&id| {
            tree.name(id)
                .map(|n| n.as_bytes() == raw.as_bytes())
                .unwrap_or(false)
        })
        .copied();
    let found = found.expect("non-utf8 name must be preserved byte for byte");
    assert_eq!(tree.path(found), Some(file));
}

#[test]
fn many_directories_are_all_visited() {
    let dir = TempDir::new("many");
    let root = dir.path();
    for i in 0..40 {
        for j in 0..3 {
            write(&root.join(format!("d{i:02}/f{j}.bin")), 100 + i * 10 + j);
        }
    }

    let tree = run_scan(root);
    let top = tree.node(ROOT_ID).expect("root");
    assert_eq!(top.dirs, 40);
    assert_eq!(top.files, 120);
    let mut expected = own_disk_usage(root);
    for i in 0..40 {
        let d = root.join(format!("d{i:02}"));
        expected += own_disk_usage(&d);
        for j in 0..3 {
            expected += own_disk_usage(&d.join(format!("f{j}.bin")));
        }
    }
    assert_eq!(top.size, expected);
    assert_eq!(tree.len(), 1 + 40 + 120);
    assert_eq!(
        tree.children(ROOT_ID, SortKey::SizeDesc)
            .expect("children")
            .len(),
        40
    );
}

#[test]
fn cancellation_returns_a_partial_tree_marked_cancelled() {
    let dir = TempDir::new("cancel");
    let root = dir.path();
    for i in 0..60 {
        write(&root.join(format!("d{i:02}/f.bin")), 64);
    }

    let cancel = AtomicBool::new(false);
    let mut calls = 0u32;
    let tree = scan(root, &ScanOptions::default(), &cancel, |_| {
        calls += 1;
        // Cancel right after the initial progress report, before any worker can finish.
        cancel.store(true, Ordering::Relaxed);
    })
    .expect("cancelled scan still returns a tree");
    assert!(tree.cancelled);
    assert!(calls >= 2, "progress must be reported at start and end");
    assert!(tree.node(ROOT_ID).is_some());
}

#[test]
fn progress_reports_growing_totals() {
    let dir = TempDir::new("progress");
    let root = dir.path();
    for i in 0..30 {
        write(&root.join(format!("d{i:02}/f.bin")), 512);
    }
    let cancel = AtomicBool::new(false);
    let mut reports = Vec::new();
    let tree = scan(root, &ScanOptions::default(), &cancel, |p| reports.push(p)).expect("scan");
    let last = reports.last().copied().unwrap_or_default();
    assert_eq!(last.dirs, 30);
    assert_eq!(last.files, 30);
    assert_eq!(last.unreadable_dirs, 0);
    assert!(reports.len() >= 2);
    assert!(last.bytes > 0);
    assert_eq!(tree.node(ROOT_ID).expect("root").dirs, 30);
}

#[test]
fn trashing_a_scanned_node_updates_totals_without_touching_disk() {
    let dir = TempDir::new("mark");
    let root = dir.path();
    write(&root.join("keep.bin"), 1000);
    write(&root.join("sub/drop.bin"), 4000);

    let mut tree = run_scan(root);
    let before = tree.node(ROOT_ID).expect("root").size;
    let sub = find_child(&tree, ROOT_ID, "sub");
    let removed = tree.mark_trashed(sub).expect("mark trashed");
    let after = tree.node(ROOT_ID).expect("root").size;
    assert_eq!(after, before - removed.size);
    assert!(after >= 1000);
    // The file is still on disk: only the tree bookkeeping changed.
    assert!(root.join("sub/drop.bin").exists());
    assert_eq!(
        tree.children(ROOT_ID, SortKey::NameAsc),
        Some(vec![find_child(&tree, ROOT_ID, "keep.bin")])
    );
    assert!(tree.mark_trashed(ROOT_ID).is_err());
}
