//! Platform-specific file system rules.
//!
//! Everything that depends on macOS details (dataless iCloud flags, the Data
//! volume behind the `/` firmlink, `/dev`) lives in this module so another
//! platform can be added without touching the walker or the tree.

use std::fs::Metadata;
use std::path::Path;

/// `SF_DATALESS` from `<sys/stat.h>`: the file's data is only in the cloud.
pub const SF_DATALESS: u32 = 0x4000_0000;

/// The mount point of the Data volume hidden behind the `/` firmlink.
pub const DATA_VOLUME_PATH: &str = "/System/Volumes/Data";

/// Device nodes and similar kernel file systems are never interesting to scan.
pub const DEV_PATH: &str = "/dev";

/// True when the raw `st_flags` value marks a dataless (cloud-only) item.
pub fn is_dataless_flags(st_flags: u32) -> bool {
    st_flags & SF_DATALESS != 0
}

#[cfg(target_os = "macos")]
pub fn is_dataless(metadata: &Metadata) -> bool {
    use std::os::macos::fs::MetadataExt;
    is_dataless_flags(metadata.st_flags())
}

#[cfg(not(target_os = "macos"))]
pub fn is_dataless(_metadata: &Metadata) -> bool {
    false
}

/// Device id of the Data volume, when scanning `/`. The Data volume has a
/// different device id from the sealed system volume, but both are part of the
/// same APFS container and must be treated as one file system.
pub fn data_volume_dev(root: &Path) -> Option<u64> {
    if !is_system_root(root) {
        return None;
    }
    use std::os::unix::fs::MetadataExt;
    std::fs::symlink_metadata(DATA_VOLUME_PATH)
        .ok()
        .map(|m| m.dev())
}

pub fn is_system_root(root: &Path) -> bool {
    root == Path::new("/")
}

/// Directories that are never descended into, regardless of options:
/// `/dev` always, and `/System/Volumes/Data` when scanning `/` (it is the same
/// data as `/Users`, `/Applications`, ... reached through the firmlink).
pub fn is_always_skipped_dir(path: &Path, root: &Path) -> bool {
    path == Path::new(DEV_PATH) || (is_system_root(root) && path == Path::new(DATA_VOLUME_PATH))
}

/// Decides which directories may be descended into.
#[derive(Clone, Copy, Debug)]
pub struct VolumePolicy {
    one_filesystem: bool,
    root_dev: u64,
    data_dev: Option<u64>,
    root_is_system: bool,
}

impl VolumePolicy {
    /// `data_dev` is the Data volume's device id, which only matters when the
    /// scan root is `/`.
    pub fn new(root: &Path, root_dev: u64, data_dev: Option<u64>, one_filesystem: bool) -> Self {
        Self {
            one_filesystem,
            root_dev,
            data_dev,
            root_is_system: is_system_root(root),
        }
    }

    /// `path` is a child directory about to be queued, `dev` is its device id.
    pub fn allows_dir(&self, path: &Path, dev: u64) -> bool {
        if path == Path::new(DEV_PATH) {
            return false;
        }
        if self.root_is_system && path == Path::new(DATA_VOLUME_PATH) {
            return false;
        }
        if !self.one_filesystem {
            return true;
        }
        dev == self.root_dev || (self.root_is_system && Some(dev) == self.data_dev)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dataless_flag_detection() {
        assert!(is_dataless_flags(SF_DATALESS));
        assert!(is_dataless_flags(SF_DATALESS | 0x2));
        assert!(!is_dataless_flags(0));
        assert!(!is_dataless_flags(0x0000_0002));
    }

    #[test]
    fn system_root_detection() {
        assert!(is_system_root(Path::new("/")));
        assert!(!is_system_root(Path::new("/System")));
        assert!(!is_system_root(Path::new("/Users")));
    }

    #[test]
    fn always_skipped_paths() {
        let root = Path::new("/");
        assert!(is_always_skipped_dir(Path::new("/dev"), root));
        assert!(is_always_skipped_dir(
            Path::new("/System/Volumes/Data"),
            root
        ));
        assert!(!is_always_skipped_dir(
            Path::new("/System/Volumes/Data"),
            Path::new("/System")
        ));
        assert!(!is_always_skipped_dir(Path::new("/Users"), root));
        // /dev below some other root is not the /dev device directory.
        assert!(!is_always_skipped_dir(Path::new("/Users/me/dev"), root));
    }

    #[test]
    fn one_filesystem_allows_root_and_data_volume_devices() {
        let root = Path::new("/");
        let policy = VolumePolicy::new(root, 10, Some(20), true);
        assert!(policy.allows_dir(Path::new("/Users"), 20));
        assert!(policy.allows_dir(Path::new("/System/Library"), 10));
        // External volumes mounted below /Volumes are excluded.
        assert!(!policy.allows_dir(Path::new("/Volumes/Backup"), 30));
        // The Data volume mount point itself is a firmlink duplicate.
        assert!(!policy.allows_dir(Path::new("/System/Volumes/Data"), 20));
        // /dev is always skipped, even if its device matched.
        assert!(!policy.allows_dir(Path::new("/dev"), 10));
    }

    #[test]
    fn one_filesystem_on_non_root_scan_only_allows_root_device() {
        let policy = VolumePolicy::new(Path::new("/Users/me"), 20, None, true);
        assert!(policy.allows_dir(Path::new("/Users/me/Documents"), 20));
        assert!(!policy.allows_dir(Path::new("/Users/me/other-mount"), 30));
        // The Data volume path is only special when scanning "/".
        assert!(policy.allows_dir(Path::new("/System/Volumes/Data"), 20));
    }

    #[test]
    fn without_one_filesystem_all_mounts_are_allowed_except_skipped_paths() {
        let policy = VolumePolicy::new(Path::new("/"), 10, Some(20), false);
        assert!(policy.allows_dir(Path::new("/Volumes/Backup"), 30));
        assert!(policy.allows_dir(Path::new("/Users"), 20));
        assert!(!policy.allows_dir(Path::new("/dev"), 10));
        assert!(!policy.allows_dir(Path::new("/System/Volumes/Data"), 20));

        let policy = VolumePolicy::new(Path::new("/Users/me"), 20, None, false);
        assert!(policy.allows_dir(Path::new("/Users/me/other-mount"), 30));
        assert!(policy.allows_dir(Path::new("/Users/me/dev"), 30));
    }
}
