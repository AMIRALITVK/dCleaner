//! Arena tree storage.
//!
//! Nodes live in a `Vec<Node>` addressed by `u32` ids. Names are kept in one
//! shared byte buffer. A directory's children are appended as one contiguous
//! run at the end of the arena when that directory is listed, so child ids are
//! always greater than the parent id and form the range
//! `first_child .. first_child + child_count`.

use std::cmp::Ordering;
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

/// Sentinel for "no node" / "no child".
pub const NO_NODE: u32 = u32::MAX;
/// The scan root always has this id.
pub const ROOT_ID: u32 = 0;

/// Bit flags stored in [`Node::flags`].
pub mod flags {
    /// The directory could not be listed, or the entry could not be inspected.
    pub const UNREADABLE: u16 = 1 << 0;
    /// iCloud item with `SF_DATALESS`; it was never opened or listed.
    pub const CLOUD_ONLY: u16 = 1 << 1;
    /// A hard link whose blocks were already counted under another name.
    pub const HARDLINK_DUP: u16 = 1 << 2;
    /// Removed from the tree after being moved to the Trash.
    pub const TRASHED: u16 = 1 << 3;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum NodeKind {
    Dir,
    File,
    Symlink,
    Other,
}

impl NodeKind {
    pub fn as_str(self) -> &'static str {
        match self {
            NodeKind::Dir => "dir",
            NodeKind::File => "file",
            NodeKind::Symlink => "symlink",
            NodeKind::Other => "other",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Node {
    pub parent: u32,
    pub first_child: u32,
    pub child_count: u32,
    pub name_off: u32,
    pub name_len: u32,
    /// Recursive disk usage: allocated blocks * 512.
    pub size: u64,
    /// Recursive apparent size (sum of `st_size`).
    pub apparent: u64,
    /// Disk usage of this item alone (files: their blocks, dirs: the directory inode's blocks).
    pub own_size: u64,
    /// Apparent size of this item alone.
    pub own_apparent: u64,
    /// Recursive count of non-directory entries.
    pub files: u32,
    /// Recursive count of directories below this node (not counting itself).
    pub dirs: u32,
    pub dev: u64,
    pub ino: u64,
    pub kind: NodeKind,
    pub flags: u16,
}

impl Node {
    pub fn has_flag(&self, flag: u16) -> bool {
        self.flags & flag != 0
    }

    pub fn is_trashed(&self) -> bool {
        self.has_flag(flags::TRASHED)
    }
}

/// Ordering for `get_children` style queries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortKey {
    SizeDesc,
    SizeAsc,
    ApparentDesc,
    NameAsc,
    NameDesc,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RemovedTotals {
    pub size: u64,
    pub apparent: u64,
    pub files: u32,
    pub dirs: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrashTreeError {
    /// The scan root can never be removed.
    Root,
    NotFound,
    AlreadyTrashed,
}

pub struct Tree {
    pub(crate) nodes: Vec<Node>,
    pub(crate) names: Vec<u8>,
    root_path: PathBuf,
    /// Number of directories whose contents could not be listed.
    pub unreadable_dirs: u64,
    /// Number of items marked cloud-only (`SF_DATALESS`).
    pub cloud_only: u64,
    /// Number of hard link entries that were not counted again.
    pub hardlink_dups: u64,
    pub elapsed_ms: u64,
    /// True when the scan was stopped before it finished; totals are partial.
    pub cancelled: bool,
}

impl Tree {
    pub(crate) fn new(root_path: PathBuf, root_name: &OsStr, root: Node) -> Self {
        let mut names = Vec::new();
        let bytes = root_name.as_bytes();
        names.extend_from_slice(bytes);
        let mut root = root;
        root.name_off = 0;
        root.name_len = bytes.len() as u32;
        Self {
            nodes: vec![root],
            names,
            root_path,
            unreadable_dirs: 0,
            cloud_only: 0,
            hardlink_dups: 0,
            elapsed_ms: 0,
            cancelled: false,
        }
    }

    pub(crate) fn push_name(&mut self, name: &OsStr) -> Option<(u32, u32)> {
        let bytes = name.as_bytes();
        let off = self.names.len();
        let end = off.checked_add(bytes.len())?;
        if end > u32::MAX as usize {
            return None;
        }
        self.names.extend_from_slice(bytes);
        Some((off as u32, bytes.len() as u32))
    }

    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    pub fn root_path(&self) -> &Path {
        &self.root_path
    }

    pub fn node(&self, id: u32) -> Option<&Node> {
        self.nodes.get(id as usize)
    }

    pub fn name(&self, id: u32) -> Option<&OsStr> {
        let node = self.node(id)?;
        let start = node.name_off as usize;
        let end = start.checked_add(node.name_len as usize)?;
        self.names.get(start..end).map(OsStr::from_bytes)
    }

    /// True when the node exists and was removed from the tree by trashing it.
    pub fn is_trashed(&self, id: u32) -> bool {
        self.node(id).map(Node::is_trashed).unwrap_or(false)
    }

    /// Rebuild the absolute path of a node by walking up to the root.
    pub fn path(&self, id: u32) -> Option<PathBuf> {
        self.node(id)?;
        if id == ROOT_ID {
            return Some(self.root_path.clone());
        }
        let mut parts: Vec<&OsStr> = Vec::new();
        let mut cur = id;
        let mut guard = 0usize;
        while cur != ROOT_ID {
            if guard > self.nodes.len() {
                return None;
            }
            guard += 1;
            parts.push(self.name(cur)?);
            cur = self.node(cur)?.parent;
        }
        let mut path = self.root_path.clone();
        for part in parts.iter().rev() {
            path.push(part);
        }
        Some(path)
    }

    /// Non-trashed children of `id`, sorted. `None` if `id` is not a live node.
    pub fn children(&self, id: u32, sort: SortKey) -> Option<Vec<u32>> {
        let node = self.node(id)?;
        if node.is_trashed() {
            return None;
        }
        let mut ids: Vec<u32> = Vec::new();
        if node.first_child != NO_NODE && node.child_count > 0 {
            let start = node.first_child as usize;
            let end = start.checked_add(node.child_count as usize)?;
            let range = self.nodes.get(start..end)?;
            for (offset, child) in range.iter().enumerate() {
                if !child.is_trashed() {
                    ids.push(start as u32 + offset as u32);
                }
            }
        }
        self.sort_ids(&mut ids, sort);
        Some(ids)
    }

    /// Whether a live node has at least one live child.
    pub fn has_children(&self, id: u32) -> bool {
        let Some(node) = self.node(id) else {
            return false;
        };
        if node.first_child == NO_NODE || node.child_count == 0 {
            return false;
        }
        let start = node.first_child as usize;
        let Some(range) = start
            .checked_add(node.child_count as usize)
            .and_then(|end| self.nodes.get(start..end))
        else {
            return false;
        };
        range.iter().any(|child| !child.is_trashed())
    }

    fn sort_ids(&self, ids: &mut [u32], sort: SortKey) {
        match sort {
            SortKey::SizeDesc => ids.sort_by(|&a, &b| {
                self.size_of(b)
                    .cmp(&self.size_of(a))
                    .then_with(|| self.cmp_names(a, b))
            }),
            SortKey::SizeAsc => ids.sort_by(|&a, &b| {
                self.size_of(a)
                    .cmp(&self.size_of(b))
                    .then_with(|| self.cmp_names(a, b))
            }),
            SortKey::ApparentDesc => ids.sort_by(|&a, &b| {
                self.apparent_of(b)
                    .cmp(&self.apparent_of(a))
                    .then_with(|| self.cmp_names(a, b))
            }),
            SortKey::NameAsc => ids.sort_by(|&a, &b| self.cmp_names(a, b)),
            SortKey::NameDesc => ids.sort_by(|&a, &b| self.cmp_names(b, a)),
        }
    }

    fn size_of(&self, id: u32) -> u64 {
        self.nodes.get(id as usize).map(|n| n.size).unwrap_or(0)
    }

    fn apparent_of(&self, id: u32) -> u64 {
        self.nodes.get(id as usize).map(|n| n.apparent).unwrap_or(0)
    }

    fn raw_name(&self, id: u32) -> &[u8] {
        let Some(node) = self.nodes.get(id as usize) else {
            return &[];
        };
        let start = node.name_off as usize;
        let end = start.saturating_add(node.name_len as usize);
        self.names.get(start..end).unwrap_or(&[])
    }

    fn cmp_names(&self, a: u32, b: u32) -> Ordering {
        let na = self.raw_name(a);
        let nb = self.raw_name(b);
        fold_ascii(na).cmp(fold_ascii(nb)).then_with(|| na.cmp(nb))
    }

    /// Remove a node's subtree from the tree's totals after it was moved to
    /// the Trash. The arena slots stay allocated but are flagged as trashed.
    pub fn mark_trashed(&mut self, id: u32) -> Result<RemovedTotals, TrashTreeError> {
        if id == ROOT_ID {
            return Err(TrashTreeError::Root);
        }
        let node = self
            .nodes
            .get(id as usize)
            .ok_or(TrashTreeError::NotFound)?;
        if node.is_trashed() {
            return Err(TrashTreeError::AlreadyTrashed);
        }
        // Reject nodes below an already trashed ancestor.
        let mut cur = node.parent;
        while cur != NO_NODE && cur != ROOT_ID {
            let parent = self
                .nodes
                .get(cur as usize)
                .ok_or(TrashTreeError::NotFound)?;
            if parent.is_trashed() {
                return Err(TrashTreeError::AlreadyTrashed);
            }
            cur = parent.parent;
        }

        // Sum the live part of the subtree. Descendants may already be trashed
        // individually, in which case they were subtracted before.
        let mut totals = RemovedTotals::default();
        let mut stack = vec![id];
        while let Some(nid) = stack.pop() {
            let Some(n) = self.nodes.get(nid as usize) else {
                continue;
            };
            if n.is_trashed() {
                continue;
            }
            totals.size = totals.size.saturating_add(n.own_size);
            totals.apparent = totals.apparent.saturating_add(n.own_apparent);
            if n.kind == NodeKind::Dir {
                totals.dirs = totals.dirs.saturating_add(1);
            } else {
                totals.files = totals.files.saturating_add(1);
            }
            if n.first_child != NO_NODE && n.child_count > 0 {
                let start = n.first_child as usize;
                let end = start.saturating_add(n.child_count as usize);
                for c in start..end.min(self.nodes.len()) {
                    stack.push(c as u32);
                }
            }
        }

        // Flag the whole subtree as trashed so it can never be reached again.
        let mut stack = vec![id];
        while let Some(nid) = stack.pop() {
            let Some(n) = self.nodes.get_mut(nid as usize) else {
                continue;
            };
            if n.is_trashed() {
                continue;
            }
            n.flags |= flags::TRASHED;
            if n.first_child != NO_NODE && n.child_count > 0 {
                let start = n.first_child as usize;
                let end = start.saturating_add(n.child_count as usize);
                for c in start..end.min(self.nodes.len()) {
                    stack.push(c as u32);
                }
            }
        }

        // Subtract the removed totals from every ancestor, including the root.
        let mut cur = self
            .nodes
            .get(id as usize)
            .map(|n| n.parent)
            .unwrap_or(NO_NODE);
        while cur != NO_NODE {
            let Some(parent) = self.nodes.get_mut(cur as usize) else {
                break;
            };
            parent.size = parent.size.saturating_sub(totals.size);
            parent.apparent = parent.apparent.saturating_sub(totals.apparent);
            parent.files = parent.files.saturating_sub(totals.files);
            parent.dirs = parent.dirs.saturating_sub(totals.dirs);
            if cur == ROOT_ID {
                break;
            }
            cur = parent.parent;
        }

        Ok(totals)
    }
}

fn fold_ascii(bytes: &[u8]) -> impl Iterator<Item = u8> + '_ {
    bytes.iter().map(|b| b.to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(kind: NodeKind) -> Node {
        Node {
            parent: NO_NODE,
            first_child: NO_NODE,
            child_count: 0,
            name_off: 0,
            name_len: 0,
            size: 0,
            apparent: 0,
            own_size: 0,
            own_apparent: 0,
            files: 0,
            dirs: 0,
            dev: 0,
            ino: 0,
            kind,
            flags: 0,
        }
    }

    /// Build: root -> { B (dir) -> { c, d }, A (file), E (file) }
    fn sample() -> Tree {
        let mut root = node(NodeKind::Dir);
        root.size = 100;
        root.apparent = 1000;
        root.files = 4;
        root.dirs = 1;
        let mut tree = Tree::new(PathBuf::from("/tmp/root"), OsStr::new("root"), root);
        // children of root: B, A, E (intentionally unsorted)
        let b = tree.push_name(OsStr::new("B")).unwrap_or((0, 0));
        tree.nodes.push(Node {
            parent: ROOT_ID,
            first_child: NO_NODE,
            child_count: 0,
            name_off: b.0,
            name_len: b.1,
            size: 50,
            apparent: 500,
            own_size: 10,
            own_apparent: 100,
            files: 2,
            dirs: 0,
            kind: NodeKind::Dir,
            ..node(NodeKind::Dir)
        });
        let a = tree.push_name(OsStr::new("a.txt")).unwrap_or((0, 0));
        tree.nodes.push(Node {
            parent: ROOT_ID,
            name_off: a.0,
            name_len: a.1,
            size: 30,
            apparent: 300,
            own_size: 30,
            own_apparent: 300,
            files: 1,
            kind: NodeKind::File,
            ..node(NodeKind::File)
        });
        let e = tree.push_name(OsStr::new("E")).unwrap_or((0, 0));
        tree.nodes.push(Node {
            parent: ROOT_ID,
            name_off: e.0,
            name_len: e.1,
            size: 20,
            apparent: 200,
            own_size: 20,
            own_apparent: 200,
            files: 1,
            kind: NodeKind::File,
            ..node(NodeKind::File)
        });
        tree.nodes[0].first_child = 1;
        tree.nodes[0].child_count = 3;
        // children of B: c, d
        let c = tree.push_name(OsStr::new("c")).unwrap_or((0, 0));
        tree.nodes.push(Node {
            parent: 1,
            name_off: c.0,
            name_len: c.1,
            size: 25,
            apparent: 250,
            own_size: 25,
            own_apparent: 250,
            files: 1,
            kind: NodeKind::File,
            ..node(NodeKind::File)
        });
        let d = tree.push_name(OsStr::new("d")).unwrap_or((0, 0));
        tree.nodes.push(Node {
            parent: 1,
            name_off: d.0,
            name_len: d.1,
            size: 15,
            apparent: 150,
            own_size: 15,
            own_apparent: 150,
            files: 1,
            kind: NodeKind::File,
            ..node(NodeKind::File)
        });
        tree.nodes[1].first_child = 4;
        tree.nodes[1].child_count = 2;
        tree
    }

    #[test]
    fn name_lookup_and_paths() {
        let tree = sample();
        assert_eq!(tree.name(ROOT_ID), Some(OsStr::new("root")));
        assert_eq!(tree.name(2), Some(OsStr::new("a.txt")));
        assert_eq!(tree.name(999), None);
        assert_eq!(tree.path(ROOT_ID), Some(PathBuf::from("/tmp/root")));
        assert_eq!(tree.path(5), Some(PathBuf::from("/tmp/root/B/d")));
        assert_eq!(tree.path(999), None);
    }

    #[test]
    fn children_are_sorted_and_paged_by_caller() {
        let tree = sample();
        let by_size = tree
            .children(ROOT_ID, SortKey::SizeDesc)
            .unwrap_or_default();
        assert_eq!(by_size, vec![1, 2, 3]);
        let by_size_asc = tree.children(ROOT_ID, SortKey::SizeAsc).unwrap_or_default();
        assert_eq!(by_size_asc, vec![3, 2, 1]);
        let by_apparent = tree
            .children(ROOT_ID, SortKey::ApparentDesc)
            .unwrap_or_default();
        assert_eq!(by_apparent, vec![1, 2, 3]);
        // Case-insensitive name order: a.txt, B, E
        let by_name = tree.children(ROOT_ID, SortKey::NameAsc).unwrap_or_default();
        assert_eq!(by_name, vec![2, 1, 3]);
        let by_name_desc = tree
            .children(ROOT_ID, SortKey::NameDesc)
            .unwrap_or_default();
        assert_eq!(by_name_desc, vec![3, 1, 2]);
        assert_eq!(tree.children(4, SortKey::SizeDesc), Some(vec![]));
        assert_eq!(tree.children(999, SortKey::SizeDesc), None);
    }

    #[test]
    fn has_children_reflects_live_children() {
        let mut tree = sample();
        assert!(tree.has_children(ROOT_ID));
        assert!(tree.has_children(1));
        assert!(!tree.has_children(2));
        let _ = tree.mark_trashed(4);
        let _ = tree.mark_trashed(5);
        assert!(!tree.has_children(1));
    }

    #[test]
    fn mark_trashed_updates_ancestors_and_hides_node() {
        let mut tree = sample();
        // Trash d (15 bytes, 1 file) below B.
        let removed = tree.mark_trashed(5).unwrap_or_default();
        assert_eq!(
            removed,
            RemovedTotals {
                size: 15,
                apparent: 150,
                files: 1,
                dirs: 0
            }
        );
        let b = tree.node(1).expect("B");
        assert_eq!((b.size, b.apparent, b.files, b.dirs), (35, 350, 1, 0));
        let root = tree.node(ROOT_ID).expect("root");
        assert_eq!(
            (root.size, root.apparent, root.files, root.dirs),
            (85, 850, 3, 1)
        );
        assert_eq!(tree.children(1, SortKey::NameAsc), Some(vec![4]));
        assert!(tree.is_trashed(5));
        assert_eq!(tree.children(5, SortKey::NameAsc), None);
        // Trashing it again is rejected.
        assert_eq!(tree.mark_trashed(5), Err(TrashTreeError::AlreadyTrashed));
    }

    #[test]
    fn mark_trashed_directory_subtracts_whole_live_subtree() {
        let mut tree = sample();
        // Remove c first, then B: only the live part of B is subtracted.
        let _ = tree.mark_trashed(4);
        let removed = tree.mark_trashed(1).unwrap_or_default();
        assert_eq!(
            removed,
            RemovedTotals {
                size: 50 - 25,
                apparent: 500 - 250,
                files: 1,
                dirs: 1
            }
        );
        let root = tree.node(ROOT_ID).expect("root");
        assert_eq!(
            (root.size, root.apparent, root.files, root.dirs),
            (50, 500, 2, 0)
        );
        assert_eq!(tree.children(ROOT_ID, SortKey::NameAsc), Some(vec![2, 3]));
        // A child of a trashed directory is already considered gone.
        assert_eq!(tree.mark_trashed(5), Err(TrashTreeError::AlreadyTrashed));
    }

    #[test]
    fn root_and_unknown_nodes_cannot_be_trashed() {
        let mut tree = sample();
        assert_eq!(tree.mark_trashed(ROOT_ID), Err(TrashTreeError::Root));
        assert_eq!(tree.mark_trashed(999), Err(TrashTreeError::NotFound));
    }
}
