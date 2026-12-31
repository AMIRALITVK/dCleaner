//! Moving items to the macOS Trash.
//!
//! Only the system Trash is used, via `NSFileManager` (`trashItemAtURL:`), so
//! no Finder automation or extra permissions are needed. Every item is
//! re-checked on disk (same device and inode as during the scan) right before
//! it is moved.

use std::fs;
use std::io::ErrorKind;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

use crate::tree::Tree;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TrashError {
    #[error("The scan root cannot be moved to the Trash")]
    Root,
    #[error("The item no longer exists at this location")]
    NotFound,
    #[error("The item changed on disk since it was scanned. Rescan before deleting it")]
    Changed,
    #[error("{0}")]
    Failed(String),
}

/// Check that `path` still refers to the same item that was scanned.
pub fn verify_unchanged(path: &Path, dev: u64, ino: u64) -> Result<(), TrashError> {
    if path == Path::new("/") {
        return Err(TrashError::Root);
    }
    match fs::symlink_metadata(path) {
        Ok(md) => {
            if md.dev() == dev && md.ino() == ino {
                Ok(())
            } else {
                Err(TrashError::Changed)
            }
        }
        Err(err) if err.kind() == ErrorKind::NotFound => Err(TrashError::NotFound),
        Err(err) => Err(TrashError::Failed(err.to_string())),
    }
}

/// Re-check `path` and move it to the Trash with `NSFileManager`.
pub fn trash_verified(path: &Path, dev: u64, ino: u64) -> Result<(), TrashError> {
    verify_unchanged(path, dev, ino)?;
    move_to_trash(path)
}

#[cfg(target_os = "macos")]
fn move_to_trash(path: &Path) -> Result<(), TrashError> {
    use trash::macos::{DeleteMethod, TrashContextExtMacos};
    let mut ctx = trash::TrashContext::new();
    ctx.set_delete_method(DeleteMethod::NsFileManager);
    ctx.delete(path)
        .map_err(|err| TrashError::Failed(err.to_string()))
}

#[cfg(not(target_os = "macos"))]
fn move_to_trash(_path: &Path) -> Result<(), TrashError> {
    Err(TrashError::Failed(
        "Trash is only implemented for macOS".to_string(),
    ))
}

/// Resolve a node to the path and identity that should be trashed. Returns an
/// error for the scan root, unknown nodes and nodes that are already gone.
pub fn node_identity(tree: &Tree, id: u32) -> Result<(std::path::PathBuf, u64, u64), TrashError> {
    if id == crate::tree::ROOT_ID {
        return Err(TrashError::Root);
    }
    let node = tree.node(id).ok_or(TrashError::NotFound)?;
    if node.is_trashed() {
        return Err(TrashError::NotFound);
    }
    let path = tree.path(id).ok_or(TrashError::NotFound)?;
    if path == tree.root_path() {
        return Err(TrashError::Root);
    }
    Ok((path, node.dev, node.ino))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};

    static COUNTER: AtomicU32 = AtomicU32::new(0);

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(tag: &str) -> Self {
            let n = COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "dcleaner-scanner-trash-{}-{}-{}",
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

    #[test]
    fn verify_unchanged_accepts_the_same_item() {
        let dir = TempDir::new("same");
        let file = dir.path.join("file.txt");
        fs::write(&file, b"hello").expect("write");
        let md = fs::symlink_metadata(&file).expect("lstat");
        assert_eq!(verify_unchanged(&file, md.dev(), md.ino()), Ok(()));
    }

    #[test]
    fn verify_unchanged_detects_a_replaced_item() {
        let dir = TempDir::new("replaced");
        let file = dir.path.join("file.txt");
        fs::write(&file, b"one").expect("write");
        let md = fs::symlink_metadata(&file).expect("lstat");
        // Replace the file with a different inode.
        fs::remove_file(&file).expect("remove");
        fs::write(&file, b"two").expect("write again");
        let result = verify_unchanged(&file, md.dev(), md.ino());
        if let Ok(new_md) = fs::symlink_metadata(&file) {
            if new_md.ino() == md.ino() {
                // The file system reused the inode number immediately; nothing
                // to detect in that case.
                return;
            }
        }
        assert_eq!(result, Err(TrashError::Changed));
    }

    #[test]
    fn verify_unchanged_reports_missing_items_and_refuses_root() {
        let dir = TempDir::new("missing");
        let missing = dir.path.join("nope");
        assert_eq!(verify_unchanged(&missing, 1, 1), Err(TrashError::NotFound));
        assert_eq!(
            verify_unchanged(Path::new("/"), 1, 1),
            Err(TrashError::Root)
        );
    }
}
