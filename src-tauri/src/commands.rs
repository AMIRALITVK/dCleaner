//! Thin Tauri command layer: validate arguments, move blocking work off the
//! main thread and delegate to [`ScanManager`].

use std::path::{Path, PathBuf};
use std::sync::Arc;

use tauri::ipc::Channel;
use tauri::{AppHandle, State};
use tauri_plugin_opener::OpenerExt;

use crate::dto::{
    ChildrenPage, JunkScan, JunkTrashReport, ScanEvent, ScanOptionsDto, SortKeyDto, SourceDto,
    TrashReport,
};
use crate::junk_manager::JunkManager;
use crate::scan_manager::{sort_key_from_dto, EventSink, ScanManager};

async fn blocking<T, F>(work: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, String> + Send + 'static,
{
    match tauri::async_runtime::spawn_blocking(work).await {
        Ok(result) => result,
        Err(err) => Err(format!("Background task failed: {err}")),
    }
}

/// Start a scan. Events (progress, finished, failed) arrive on `on_progress`;
/// the command returns the new scan id immediately.
#[tauri::command]
pub async fn start_scan(
    manager: State<'_, Arc<ScanManager>>,
    root: String,
    options: ScanOptionsDto,
    on_progress: Channel<ScanEvent>,
) -> Result<String, String> {
    let manager = Arc::clone(&manager);
    blocking(move || {
        let sink: EventSink = Box::new(move |event| {
            let _ = on_progress.send(event);
        });
        manager.start_scan(&root, &options.into(), sink)
    })
    .await
}

/// Request cancellation of a running scan. Returns false if it already ended.
#[tauri::command]
pub async fn cancel_scan(
    manager: State<'_, Arc<ScanManager>>,
    scan_id: String,
) -> Result<bool, String> {
    let manager = Arc::clone(&manager);
    blocking(move || manager.cancel_scan(&scan_id)).await
}

/// One page of a folder's children, sorted then sliced.
#[tauri::command]
pub async fn get_children(
    manager: State<'_, Arc<ScanManager>>,
    scan_id: String,
    node_id: u32,
    offset: u32,
    limit: u32,
    sort: SortKeyDto,
) -> Result<ChildrenPage, String> {
    let manager = Arc::clone(&manager);
    let sort = sort_key_from_dto(sort);
    blocking(move || manager.get_children(&scan_id, node_id, offset, limit, sort)).await
}

/// Move items to the Trash after re-checking each one. The scan root is never
/// accepted.
#[tauri::command]
pub async fn trash_nodes(
    manager: State<'_, Arc<ScanManager>>,
    scan_id: String,
    ids: Vec<u32>,
) -> Result<TrashReport, String> {
    let manager = Arc::clone(&manager);
    blocking(move || manager.trash_nodes(&scan_id, &ids)).await
}

/// Reveal an item in Finder using the official opener plugin.
#[tauri::command]
pub async fn reveal_node(
    app: AppHandle,
    manager: State<'_, Arc<ScanManager>>,
    scan_id: String,
    node_id: u32,
) -> Result<(), String> {
    let manager = Arc::clone(&manager);
    blocking(move || {
        let path = manager.node_path(&scan_id, node_id)?;
        app.opener()
            .reveal_item_in_dir(&path)
            .map_err(|err| format!("Could not reveal the item in Finder: {err}"))
    })
    .await
}

/// Sidebar locations. All file system checks run off the main thread and
/// deliberately avoid stat'ing protected folders (Desktop, Documents,
/// Downloads) at launch: touching them would make macOS show its per-folder
/// permission prompts before the user starts a scan. The prompts are requested
/// by the scanner when a scan actually reaches one of those folders.
#[tauri::command]
pub async fn get_sources() -> Result<Vec<SourceDto>, String> {
    blocking(|| {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .ok_or_else(|| "Could not determine your home folder.".to_string())?;
        Ok(sources_for_home(&home, |path| path.is_dir()))
    })
    .await
}

/// Discover app caches, logs and removed-app leftovers under `~/Library`.
#[tauri::command]
pub async fn scan_junk_root(junk: State<'_, Arc<JunkManager>>) -> Result<JunkScan, String> {
    let junk = Arc::clone(&junk);
    blocking(move || {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .ok_or_else(|| "Could not determine your home folder.".to_string())?;
        let roots = [PathBuf::from("/Applications"), home.join("Applications")];
        let installed = scanner::junk::collect_installed_apps(&roots);
        let (candidates, unreadable_dirs) = scanner::junk::collect_candidates(&home, &installed);
        Ok(junk.store(&home, candidates, unreadable_dirs))
    })
    .await
}

/// Move selected junk candidates to the Trash after re-checking each one.
#[tauri::command]
pub async fn trash_junk_items(
    junk: State<'_, Arc<JunkManager>>,
    scan_id: String,
    ids: Vec<u32>,
) -> Result<JunkTrashReport, String> {
    let junk = Arc::clone(&junk);
    blocking(move || junk.trash_items(&scan_id, &ids)).await
}

/// Reveal a junk candidate item in Finder using the official opener plugin.
#[tauri::command]
pub async fn reveal_junk_item(
    junk: State<'_, Arc<JunkManager>>,
    app: AppHandle,
    scan_id: String,
    id: u32,
) -> Result<(), String> {
    let junk = Arc::clone(&junk);
    blocking(move || {
        let path = junk.reveal_path(&scan_id, id)?;
        app.opener()
            .reveal_item_in_dir(&path)
            .map_err(|err| format!("Could not reveal the item in Finder: {err}"))
    })
    .await
}

/// `exists` is only ever called for `/`, the home folder and `/Applications`.
/// The per-user folders (Desktop, Documents, Downloads) are listed whenever
/// the home folder exists, without stat'ing them: touching those folders
/// before a scan would make macOS show a permission prompt at launch.
fn sources_for_home(home: &Path, mut exists: impl FnMut(&Path) -> bool) -> Vec<SourceDto> {
    let mut sources = Vec::new();
    if exists(Path::new("/")) {
        sources.push(SourceDto {
            id: "root".to_string(),
            label: "Macintosh HD".to_string(),
            path: "/".to_string(),
            hint: "System and data volume".to_string(),
            icon: "volume",
        });
    }
    let home_exists = exists(home);
    if home_exists {
        sources.push(SourceDto {
            id: "home".to_string(),
            label: "Home".to_string(),
            path: home.display().to_string(),
            hint: "Your personal files".to_string(),
            icon: "home",
        });
    }
    if exists(Path::new("/Applications")) {
        sources.push(SourceDto {
            id: "applications".to_string(),
            label: "Applications".to_string(),
            path: "/Applications".to_string(),
            hint: "Installed apps and their data".to_string(),
            icon: "apps",
        });
    }
    if home_exists {
        for (id, label, dir, icon) in [
            ("desktop", "Desktop", "Desktop", "desktop"),
            ("documents", "Documents", "Documents", "documents"),
            ("downloads", "Downloads", "Downloads", "downloads"),
        ] {
            let path = home.join(dir);
            sources.push(SourceDto {
                id: id.to_string(),
                label: label.to_string(),
                path: path.display().to_string(),
                hint: format!("~/{dir}"),
                icon,
            });
        }
    }
    sources
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sources_include_user_folders_without_probing_them() {
        let home = Path::new("/Users/tester");
        let mut probed: Vec<PathBuf> = Vec::new();
        let all = sources_for_home(home, |path| {
            probed.push(path.to_path_buf());
            true
        });
        let ids: Vec<&str> = all.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(
            ids,
            vec![
                "root",
                "home",
                "applications",
                "desktop",
                "documents",
                "downloads"
            ]
        );
        let home_source = all.iter().find(|s| s.id == "home").expect("home source");
        assert_eq!(home_source.path, "/Users/tester");
        assert_eq!(home_source.icon, "home");
        let downloads = all
            .iter()
            .find(|s| s.id == "downloads")
            .expect("downloads source");
        assert_eq!(downloads.path, "/Users/tester/Downloads");
        assert_eq!(downloads.hint, "~/Downloads");

        // Protected folders must never be stat'ed at launch: touching them
        // would trigger macOS permission prompts before a scan starts.
        for path in &probed {
            assert!(
                !path.ends_with("Desktop")
                    && !path.ends_with("Documents")
                    && !path.ends_with("Downloads"),
                "protected folder was probed: {}",
                path.display()
            );
        }

        // Without a home folder the user folders are left out.
        let no_home = sources_for_home(home, |path| {
            path == Path::new("/") || path == Path::new("/Applications")
        });
        let ids: Vec<&str> = no_home.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, vec!["root", "applications"]);

        let none = sources_for_home(home, |_| false);
        assert!(none.is_empty());
    }
}
