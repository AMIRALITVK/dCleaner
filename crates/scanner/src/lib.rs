//! File system scanning and tree storage for dCleaner.
//!
//! This crate has no Tauri dependency. All file system logic lives here;
//! platform-specific rules (macOS dataless flags, the Data volume firmlink,
//! `/dev`) are isolated in [`platform`].

pub mod junk;
pub mod platform;
pub mod trash;
pub mod tree;
pub mod walker;

pub use trash::{trash_verified, verify_unchanged, TrashError};
pub use tree::{
    flags, Node, NodeKind, RemovedTotals, SortKey, TrashTreeError, Tree, NO_NODE, ROOT_ID,
};
pub use walker::{scan, ScanError, ScanOptions, ScanProgress};
