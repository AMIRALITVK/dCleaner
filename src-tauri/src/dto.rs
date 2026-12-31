//! Data transfer objects between the Tauri commands/channel and the UI.
//! Field names are camelCase on the wire.

use serde::{Deserialize, Serialize};

use scanner::{flags, Node, ScanProgress, SortKey, Tree};

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ScanOptionsDto {
    pub one_filesystem: bool,
}

impl Default for ScanOptionsDto {
    fn default() -> Self {
        Self {
            one_filesystem: true,
        }
    }
}

impl From<ScanOptionsDto> for scanner::ScanOptions {
    fn from(value: ScanOptionsDto) -> Self {
        Self {
            one_filesystem: value.one_filesystem,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SortKeyDto {
    SizeDesc,
    SizeAsc,
    ApparentDesc,
    NameAsc,
    NameDesc,
}

impl From<SortKeyDto> for SortKey {
    fn from(value: SortKeyDto) -> Self {
        match value {
            SortKeyDto::SizeDesc => SortKey::SizeDesc,
            SortKeyDto::SizeAsc => SortKey::SizeAsc,
            SortKeyDto::ApparentDesc => SortKey::ApparentDesc,
            SortKeyDto::NameAsc => SortKey::NameAsc,
            SortKeyDto::NameDesc => SortKey::NameDesc,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChildRow {
    pub id: u32,
    /// Lossy UTF-8 rendering of the on-disk name, for display only.
    pub name: String,
    /// Recursive disk usage in bytes (allocated blocks * 512).
    pub size: u64,
    /// Recursive apparent size in bytes.
    pub apparent: u64,
    pub kind: &'static str,
    pub unreadable: bool,
    pub cloud_only: bool,
    pub hardlink_dup: bool,
    pub has_children: bool,
    pub dirs: u32,
    pub files: u32,
}

impl ChildRow {
    pub fn from_tree(tree: &Tree, id: u32, node: &Node) -> Self {
        Self {
            id,
            name: tree
                .name(id)
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            size: node.size,
            apparent: node.apparent,
            kind: node.kind.as_str(),
            unreadable: node.has_flag(flags::UNREADABLE),
            cloud_only: node.has_flag(flags::CLOUD_ONLY),
            hardlink_dup: node.has_flag(flags::HARDLINK_DUP),
            has_children: tree.has_children(id),
            dirs: node.dirs,
            files: node.files,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderInfo {
    pub id: u32,
    pub name: String,
    /// "dir" for folders; a single-file scan root reports its own kind here.
    pub kind: &'static str,
    pub size: u64,
    pub apparent: u64,
    pub dirs: u32,
    pub files: u32,
    pub unreadable: bool,
    pub cloud_only: bool,
}

impl FolderInfo {
    pub fn from_tree(tree: &Tree, id: u32, node: &Node) -> Self {
        Self {
            id,
            name: tree
                .name(id)
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            kind: node.kind.as_str(),
            size: node.size,
            apparent: node.apparent,
            dirs: node.dirs,
            files: node.files,
            unreadable: node.has_flag(flags::UNREADABLE),
            cloud_only: node.has_flag(flags::CLOUD_ONLY),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChildrenPage {
    /// Total number of live children of the folder (not just this page).
    pub total: u32,
    pub offset: u32,
    pub items: Vec<ChildRow>,
    pub folder: FolderInfo,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanSummary {
    pub scan_id: String,
    pub root_path: String,
    pub root_name: String,
    pub total_size: u64,
    pub total_apparent: u64,
    /// Directories below the root.
    pub dirs: u64,
    /// Non-directory entries.
    pub files: u64,
    pub unreadable_dirs: u64,
    pub cloud_only: u64,
    pub hardlink_dups: u64,
    pub elapsed_ms: u64,
    /// The scan was stopped early; totals are partial.
    pub cancelled: bool,
    pub one_filesystem: bool,
}

/// Display name for the scan root. The file system has no name for "/", so the
/// volume name shown in the sidebar and breadcrumb is used instead.
fn root_display_name(tree: &Tree) -> String {
    if tree.root_path() == std::path::Path::new("/") {
        return "Macintosh HD".to_string();
    }
    tree.name(scanner::ROOT_ID)
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

pub fn summary_from_tree(scan_id: &str, tree: &Tree, one_filesystem: bool) -> ScanSummary {
    let root = tree.node(scanner::ROOT_ID);
    ScanSummary {
        scan_id: scan_id.to_string(),
        root_path: tree.root_path().display().to_string(),
        root_name: root_display_name(tree),
        total_size: root.map(|n| n.size).unwrap_or(0),
        total_apparent: root.map(|n| n.apparent).unwrap_or(0),
        dirs: u64::from(root.map(|n| n.dirs).unwrap_or(0)),
        files: u64::from(root.map(|n| n.files).unwrap_or(0)),
        unreadable_dirs: tree.unreadable_dirs,
        cloud_only: tree.cloud_only,
        hardlink_dups: tree.hardlink_dups,
        elapsed_ms: tree.elapsed_ms,
        cancelled: tree.cancelled,
        one_filesystem,
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ScanEvent {
    Progress {
        scan_id: String,
        dirs: u64,
        files: u64,
        bytes: u64,
        unreadable_dirs: u64,
        cloud_only: u64,
        elapsed_ms: u64,
    },
    Finished {
        summary: ScanSummary,
    },
    Failed {
        scan_id: String,
        message: String,
    },
}

impl ScanEvent {
    pub fn progress(scan_id: &str, progress: ScanProgress) -> Self {
        Self::Progress {
            scan_id: scan_id.to_string(),
            dirs: progress.dirs,
            files: progress.files,
            bytes: progress.bytes,
            unreadable_dirs: progress.unreadable_dirs,
            cloud_only: progress.cloud_only,
            elapsed_ms: progress.elapsed_ms,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrashItemResult {
    pub id: u32,
    pub name: String,
    pub ok: bool,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrashReport {
    pub results: Vec<TrashItemResult>,
    pub trashed: u32,
    pub failed: u32,
    /// Summary of the scan after the successful removals were subtracted.
    pub summary: ScanSummary,
}

/// A sidebar location the user can start a scan from.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceDto {
    pub id: String,
    pub label: String,
    pub path: String,
    pub hint: String,
    pub icon: &'static str,
}

/// A junk candidate found in the user's Library folder.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JunkCandidate {
    pub id: u32,
    pub name: String,
    pub kind: String,
    pub size: u64,
    pub apparent: u64,
    pub app_name: String,
    pub bundle_id: Option<String>,
    pub orphan: bool,
    pub path: String,
    pub is_dir: bool,
}

/// One junk scan. `scan_id` scopes the ids of its candidates.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JunkScan {
    pub scan_id: String,
    pub candidates: Vec<JunkCandidate>,
    /// Folders that could not be read; totals are incomplete when above zero.
    pub unreadable_dirs: u64,
}

/// Outcome of moving selected junk candidates to the Trash. `candidates`
/// holds what is left after the successful removals.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JunkTrashReport {
    pub results: Vec<TrashItemResult>,
    pub trashed: u32,
    pub failed: u32,
    pub scan_id: String,
    pub candidates: Vec<JunkCandidate>,
    pub unreadable_dirs: u64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use scanner::ScanProgress;

    fn summary() -> ScanSummary {
        ScanSummary {
            scan_id: "scan-1".to_string(),
            root_path: "/Users/me".to_string(),
            root_name: "me".to_string(),
            total_size: 100,
            total_apparent: 200,
            dirs: 3,
            files: 4,
            unreadable_dirs: 1,
            cloud_only: 2,
            hardlink_dups: 0,
            elapsed_ms: 15,
            cancelled: false,
            one_filesystem: true,
        }
    }

    #[test]
    fn scan_options_default_to_one_filesystem() {
        let empty: ScanOptionsDto = serde_json::from_str("{}").expect("empty options");
        assert!(empty.one_filesystem);
        let off: ScanOptionsDto =
            serde_json::from_str(r#"{"oneFilesystem": false}"#).expect("options");
        assert!(!off.one_filesystem);
        let options: scanner::ScanOptions = off.into();
        assert!(!options.one_filesystem);
    }

    #[test]
    fn sort_keys_use_camel_case() {
        let key: SortKeyDto = serde_json::from_str(r#""sizeDesc""#).expect("sort key");
        assert_eq!(SortKey::from(key), SortKey::SizeDesc);
        let key: SortKeyDto = serde_json::from_str(r#""apparentDesc""#).expect("sort key");
        assert_eq!(SortKey::from(key), SortKey::ApparentDesc);
        let key: SortKeyDto = serde_json::from_str(r#""nameAsc""#).expect("sort key");
        assert_eq!(SortKey::from(key), SortKey::NameAsc);
        assert!(serde_json::from_str::<SortKeyDto>(r#""bogus""#).is_err());
    }

    #[test]
    fn scan_events_serialize_with_a_type_tag_and_camel_case_fields() {
        let progress = serde_json::to_value(ScanEvent::progress(
            "scan-7",
            ScanProgress {
                dirs: 1,
                files: 2,
                bytes: 3,
                unreadable_dirs: 4,
                cloud_only: 5,
                elapsed_ms: 6,
            },
        ))
        .expect("progress json");
        assert_eq!(progress["type"], "progress");
        assert_eq!(progress["scanId"], "scan-7");
        assert_eq!(progress["unreadableDirs"], 4);
        assert_eq!(progress["cloudOnly"], 5);
        assert_eq!(progress["elapsedMs"], 6);

        let finished = serde_json::to_value(ScanEvent::Finished { summary: summary() })
            .expect("finished json");
        assert_eq!(finished["type"], "finished");
        assert_eq!(finished["summary"]["scanId"], "scan-1");
        assert_eq!(finished["summary"]["totalSize"], 100);
        assert_eq!(finished["summary"]["oneFilesystem"], true);

        let failed = serde_json::to_value(ScanEvent::Failed {
            scan_id: "scan-9".to_string(),
            message: "boom".to_string(),
        })
        .expect("failed json");
        assert_eq!(failed["type"], "failed");
        assert_eq!(failed["scanId"], "scan-9");
        assert_eq!(failed["message"], "boom");
    }
}
