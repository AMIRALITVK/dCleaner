//! Installed-app discovery and classification of `~/Library` junk entries.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::ErrorKind;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use crate::platform;

mod plist;
use self::plist::{parse_plist, MAX_PLIST_BYTES};

/// Apps found as `.app` bundles. Map keys are lowercase.
#[derive(Default)]
pub struct InstalledApps {
    ids: HashMap<String, String>,
    names: HashMap<String, String>,
}

impl InstalledApps {
    /// Display name of the installed app that owns `lower` (a lowercase bundle
    /// id), matching the id itself or its longest installed id prefix (helper
    /// bundles such as `com.vendor.app.helper` belong to `com.vendor.app`).
    fn display_for_bundle(&self, lower: &str) -> Option<&str> {
        if let Some(name) = self.ids.get(lower) {
            return Some(name.as_str());
        }
        self.ids
            .iter()
            .filter(|(id, _)| {
                lower.len() > id.len()
                    && lower.starts_with(id.as_str())
                    && lower.as_bytes().get(id.len()) == Some(&b'.')
            })
            .max_by_key(|(id, _)| id.len())
            .map(|(_, name)| name.as_str())
    }

    fn display_for_name(&self, lower: &str) -> Option<&str> {
        self.names.get(lower).map(String::as_str)
    }

    fn add_bundle(&mut self, app_dir: &Path) {
        let Some(file_name) = app_dir.file_name().and_then(|n| n.to_str()) else {
            return;
        };
        let Some(stem) = file_name.strip_suffix(".app") else {
            return;
        };
        let values = read_plist(&app_dir.join("Contents/Info.plist"));
        let display = values
            .get("CFBundleDisplayName")
            .or_else(|| values.get("CFBundleName"))
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| stem.to_string());
        if let Some(id) = values
            .get("CFBundleIdentifier")
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
        {
            self.ids
                .entry(id.to_ascii_lowercase())
                .or_insert_with(|| display.clone());
        }
        let mut names = vec![stem.to_string()];
        for key in ["CFBundleName", "CFBundleDisplayName", "CFBundleExecutable"] {
            if let Some(value) = values.get(key).map(|s| s.trim()).filter(|s| !s.is_empty()) {
                names.push(value.to_string());
            }
        }
        for name in names {
            self.names
                .entry(name.to_ascii_lowercase())
                .or_insert_with(|| display.clone());
        }
    }
}

fn read_plist(path: &Path) -> HashMap<String, String> {
    let Ok(md) = fs::symlink_metadata(path) else {
        return HashMap::new();
    };
    if !md.file_type().is_file() || md.len() > MAX_PLIST_BYTES {
        return HashMap::new();
    }
    match fs::read(path) {
        Ok(data) => parse_plist(&data),
        Err(_) => HashMap::new(),
    }
}

/// Collect `.app` bundles from the application folders. `depth` 1 also looks
/// one level down (for example `/Applications/Utilities`).
pub fn collect_installed_apps(roots: &[PathBuf]) -> InstalledApps {
    let mut apps = InstalledApps::default();
    for root in roots {
        collect_apps_in(root, 0, &mut apps);
    }
    apps
}

fn collect_apps_in(dir: &Path, depth: usize, apps: &mut InstalledApps) {
    if depth > 1 {
        return;
    }
    let Ok(read) = fs::read_dir(dir) else {
        return;
    };
    for entry in read.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if name.starts_with('.') {
            continue;
        }
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        // Symlinks are never followed.
        if !file_type.is_dir() {
            continue;
        }
        if name.ends_with(".app") {
            apps.add_bundle(&entry.path());
        } else if depth == 0 {
            collect_apps_in(&entry.path(), 1, apps);
        }
    }
}

/// A reverse-DNS style identifier such as `com.vendor.App` or
/// `com.vendor.App.helper`. UUIDs, plain names and versions do not match.
pub(super) fn looks_like_bundle_id(value: &str) -> bool {
    if value.len() < 3 || value.len() > 255 {
        return false;
    }
    let first = value.as_bytes().first().copied().unwrap_or_default();
    if !first.is_ascii_alphanumeric() {
        return false;
    }
    let mut segments = 0usize;
    let mut has_alpha = false;
    for part in value.split('.') {
        if part.is_empty() {
            return false;
        }
        if !part
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        {
            return false;
        }
        has_alpha |= part.chars().any(|c| c.is_ascii_alphabetic());
        segments += 1;
    }
    segments >= 2 && has_alpha
}

/// Apple's own identifiers are system data, never "removed app" leftovers.
pub(super) fn is_system_id(lower: &str) -> bool {
    lower == "com.apple" || lower.contains("com.apple.")
}

fn short_bundle_name(value: &str) -> String {
    value
        .rsplit('.')
        .find(|part| !part.is_empty())
        .unwrap_or(value)
        .to_string()
}

fn is_team_id(value: &str) -> bool {
    value.len() == 10
        && value
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
}

/// Strip the `group.` prefix and an optional leading Apple team id from a
/// group container name. Returns `None` when the name has neither form.
pub(super) fn group_container_id(name: &str) -> Option<String> {
    let rest = if let Some(stripped) = name.strip_prefix("group.") {
        stripped
    } else {
        let (first, rest) = name.split_once('.')?;
        if !is_team_id(first) {
            return None;
        }
        rest.strip_prefix("group.").unwrap_or(rest)
    };
    Some(rest.to_string())
}

/// Classify a Library entry that should be a bundle identifier. Returns `None`
/// for names that are not bundle-like or belong to Apple.
fn classify_bundle(candidate: &str, apps: &InstalledApps) -> Option<Classified> {
    if !looks_like_bundle_id(candidate) {
        return None;
    }
    let lower = candidate.to_ascii_lowercase();
    if is_system_id(&lower) {
        return None;
    }
    if let Some(app) = apps.display_for_bundle(&lower) {
        return Some(Classified {
            orphan: false,
            app: app.to_string(),
            bundle_id: Some(candidate.to_string()),
        });
    }
    Some(Classified {
        orphan: true,
        app: short_bundle_name(candidate),
        bundle_id: Some(candidate.to_string()),
    })
}

/// Classify an entry of Caches, Logs, HTTPStorages or WebKit. In Caches and
/// Logs a plain entry matching an installed app name (for example `Slack`)
/// also belongs to that app; other plain names are ignored.
fn classify_named(name: &str, allow_name_match: bool, apps: &InstalledApps) -> Option<Classified> {
    if let Some(classified) = classify_bundle(name, apps) {
        return Some(classified);
    }
    if !allow_name_match {
        return None;
    }
    let lower = name.to_ascii_lowercase();
    apps.display_for_name(&lower).map(|app| Classified {
        orphan: false,
        app: app.to_string(),
        bundle_id: None,
    })
}

/// Classify an entry of Application Support / Containers / Application Scripts
/// as junk only when it belongs to a removed app (its bundle id does not match
/// any installed app).
fn classify_app_support(candidate: &str, apps: &InstalledApps) -> Option<Classified> {
    if !looks_like_bundle_id(candidate) {
        return None;
    }
    let classified = classify_bundle(candidate, apps)?;
    if !classified.orphan {
        return None;
    }
    Some(classified)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JunkKind {
    Cache,
    Logs,
    HttpStorage,
    WebKit,
    SavedState,
    Preferences,
    AppSupport,
    ApplicationScripts,
    Container,
    CrashReports,
    Developer,
    GroupContainer,
}

impl JunkKind {
    pub fn as_str(self) -> &'static str {
        match self {
            JunkKind::Cache => "cache",
            JunkKind::Logs => "logs",
            JunkKind::HttpStorage => "http storage",
            JunkKind::WebKit => "webkit data",
            JunkKind::SavedState => "saved state",
            JunkKind::Preferences => "preferences",
            JunkKind::AppSupport => "app support",
            JunkKind::ApplicationScripts => "application scripts",
            JunkKind::Container => "container",
            JunkKind::CrashReports => "crash reports",
            JunkKind::Developer => "developer",
            JunkKind::GroupContainer => "group container",
        }
    }
}

/// A collected candidate for the junk scan. Its path may be on disk but that
/// does not mean it can be opened: permission errors are counted separately.
#[derive(Clone)]
pub struct CandidateInfo {
    pub path: PathBuf,
    pub name: String,
    pub kind: JunkKind,
    pub orphan: bool,
    pub app: String,
    pub bundle_id: Option<String>,
    pub is_dir: bool,
    pub size: u64,
    pub apparent: u64,
    pub dev: u64,
    pub ino: u64,
}

/// Collect every candidate for the junk scan. Returns the candidates and the
/// number of folders that could not be read (totals are incomplete then).
pub fn collect_candidates(home: &Path, apps: &InstalledApps) -> (Vec<CandidateInfo>, u64) {
    let mut col = Collector::new(apps);
    let library = home.join("Library");

    // Caches and logs: installed apps and removed apps. HTTP storage and
    // WebKit data are only matched by bundle identifier.
    for (dir, kind, allow_name, skip) in [
        ("Caches", JunkKind::Cache, true, None),
        ("Logs", JunkKind::Logs, true, Some("DiagnosticReports")),
        ("HTTPStorages", JunkKind::HttpStorage, false, None),
        ("WebKit", JunkKind::WebKit, false, None),
    ] {
        let base = library.join(dir);
        for_each_entry(&mut col, &base, skip, |apps, name, _ft| {
            classify_named(name, allow_name, apps).map(|c| (kind, c))
        });
    }

    // Saved Application State/<bundle-id>.savedState
    let base = library.join("Saved Application State");
    for_each_entry(&mut col, &base, None, |apps, name, _ft| {
        let candidate = name.strip_suffix(".savedState")?;
        classify_bundle(candidate, apps).map(|c| (JunkKind::SavedState, c))
    });

    // Preferences/<bundle-id>.plist
    let base = library.join("Preferences");
    for_each_entry(&mut col, &base, None, |apps, name, ft| {
        if !ft.is_file() {
            return None;
        }
        let candidate = name.strip_suffix(".plist")?;
        classify_bundle(candidate, apps).map(|c| (JunkKind::Preferences, c))
    });

    // Application Support: only leftovers of removed apps are junk. Data of
    // installed apps is user data and is never listed.
    for (dir, kind) in [
        ("Application Support", JunkKind::AppSupport),
        ("Application Scripts", JunkKind::ApplicationScripts),
        ("Containers", JunkKind::Container),
    ] {
        let base = library.join(dir);
        for_each_entry(&mut col, &base, None, |apps, name, _ft| {
            classify_app_support(name, apps).map(|c| (kind, c))
        });
    }

    // Group Containers: strip `group.` and any team id prefix before matching.
    let base = library.join("Group Containers");
    for_each_entry(&mut col, &base, None, |apps, name, _ft| {
        let candidate = group_container_id(name)?;
        let classified = classify_bundle(&candidate, apps)?;
        classified
            .orphan
            .then_some((JunkKind::GroupContainer, classified))
    });

    // Crash reports are junk regardless of the app that produced them.
    let reports = library.join("Logs/DiagnosticReports");
    if is_directory(&reports) {
        col.add(
            reports,
            "DiagnosticReports".to_string(),
            JunkKind::CrashReports,
            Classified::system("Diagnostic reports"),
            true,
        );
    }

    // Developer caches are only listed when they exist.
    for (rel, app, name) in [
        ("Developer/Xcode/DerivedData", "Xcode", "DerivedData"),
        (
            "Developer/Xcode/iOS DeviceSupport",
            "Xcode",
            "iOS DeviceSupport",
        ),
        (
            "Developer/Xcode/watchOS DeviceSupport",
            "Xcode",
            "watchOS DeviceSupport",
        ),
        (
            "Developer/CoreSimulator/Caches",
            "Simulator",
            "CoreSimulator Caches",
        ),
    ] {
        let path = library.join(rel);
        if is_directory(&path) {
            col.add(
                path,
                name.to_string(),
                JunkKind::Developer,
                Classified::system(app),
                true,
            );
        }
    }

    (col.candidates, col.unreadable_dirs)
}

/// Visit the normal entries of a Library subfolder, skipping hidden names,
/// symlinks and special files. `classify` turns an entry into junk, if it is.
fn for_each_entry(
    col: &mut Collector,
    base: &Path,
    skip: Option<&str>,
    mut classify: impl FnMut(&InstalledApps, &str, &fs::FileType) -> Option<(JunkKind, Classified)>,
) {
    let Some(read) = col.read_dir(base) else {
        return;
    };
    for entry in read.flatten() {
        let file_name = entry.file_name();
        let Some(name) = file_name.to_str() else {
            continue;
        };
        if name.starts_with('.') || skip == Some(name) {
            continue;
        }
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_symlink() || !(file_type.is_dir() || file_type.is_file()) {
            continue;
        }
        if let Some((kind, classified)) = classify(col.apps, name, &file_type) {
            col.add(
                entry.path(),
                name.to_string(),
                kind,
                classified,
                file_type.is_dir(),
            );
        }
    }
}

/// Recursive disk usage and apparent size of a candidate. Symlinks are never
/// followed, cloud-only items are never opened, and hard-linked files are
/// counted once across the whole junk scan.
fn measure(
    path: &Path,
    md: &fs::Metadata,
    seen_links: &mut HashSet<(u64, u64)>,
    unreadable: &mut u64,
) -> (u64, u64) {
    if platform::is_dataless(md) {
        return (0, 0);
    }
    let mut size = md.blocks().saturating_mul(512);
    let mut apparent = md.len();
    if md.file_type().is_dir() {
        walk_dir(path, seen_links, unreadable, &mut size, &mut apparent);
    } else if md.nlink() > 1 && !seen_links.insert((md.dev(), md.ino())) {
        return (0, 0);
    }
    (size, apparent)
}

fn walk_dir(
    path: &Path,
    seen_links: &mut HashSet<(u64, u64)>,
    unreadable: &mut u64,
    size: &mut u64,
    apparent: &mut u64,
) {
    let read = match fs::read_dir(path) {
        Ok(read) => read,
        Err(err) => {
            if err.kind() == ErrorKind::PermissionDenied {
                *unreadable = unreadable.saturating_add(1);
            }
            return;
        }
    };
    for entry in read.flatten() {
        let child = entry.path();
        let Ok(md) = fs::symlink_metadata(&child) else {
            continue;
        };
        if platform::is_dataless(&md) {
            continue;
        }
        if md.file_type().is_dir() {
            *size = size.saturating_add(md.blocks().saturating_mul(512));
            *apparent = apparent.saturating_add(md.len());
            walk_dir(&child, seen_links, unreadable, size, apparent);
        } else {
            let (mut add_size, mut add_apparent) = (md.blocks().saturating_mul(512), md.len());
            if md.nlink() > 1 && !seen_links.insert((md.dev(), md.ino())) {
                add_size = 0;
                add_apparent = 0;
            }
            *size = size.saturating_add(add_size);
            *apparent = apparent.saturating_add(add_apparent);
        }
    }
}

fn is_directory(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .map(|md| md.file_type().is_dir())
        .unwrap_or(false)
}

/// An entry classified by bundle id / orphan status.
#[derive(Clone, Debug)]
struct Classified {
    orphan: bool,
    app: String,
    bundle_id: Option<String>,
}

impl Classified {
    /// Junk that belongs to a system feature or tool rather than a removed app.
    fn system(app: &str) -> Self {
        Self {
            orphan: false,
            app: app.to_string(),
            bundle_id: None,
        }
    }
}

/// Shared state for `collect_candidates`.
struct Collector<'a> {
    apps: &'a InstalledApps,
    candidates: Vec<CandidateInfo>,
    seen: HashSet<PathBuf>,
    seen_links: HashSet<(u64, u64)>,
    unreadable_dirs: u64,
}

impl<'a> Collector<'a> {
    fn new(apps: &'a InstalledApps) -> Self {
        Self {
            apps,
            candidates: Vec::new(),
            seen: HashSet::new(),
            seen_links: HashSet::new(),
            unreadable_dirs: 0,
        }
    }

    fn add(
        &mut self,
        path: PathBuf,
        name: String,
        kind: JunkKind,
        classified: Classified,
        is_dir: bool,
    ) {
        let Ok(md) = fs::symlink_metadata(&path) else {
            return;
        };
        if !self.seen.insert(path.clone()) {
            return;
        }
        let (size, apparent) = measure(&path, &md, &mut self.seen_links, &mut self.unreadable_dirs);
        self.candidates.push(CandidateInfo {
            path,
            name,
            kind,
            orphan: classified.orphan,
            app: classified.app,
            bundle_id: classified.bundle_id,
            is_dir,
            size,
            apparent,
            dev: md.dev(),
            ino: md.ino(),
        });
    }

    fn read_dir(&mut self, dir: &Path) -> Option<fs::ReadDir> {
        match fs::read_dir(dir) {
            Ok(read) => Some(read),
            Err(err) => {
                if err.kind() == ErrorKind::PermissionDenied {
                    self.unreadable_dirs = self.unreadable_dirs.saturating_add(1);
                }
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;
    use std::sync::atomic::{AtomicU32, Ordering};

    static COUNTER: AtomicU32 = AtomicU32::new(0);

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(tag: &str) -> Self {
            let n = COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "dcleaner-junk-test-{}-{}-{}",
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
    fn bundle_ids_are_recognized() {
        for good in [
            "com.example.App",
            "com.example.App.helper",
            "group.com.example.App",
            "org.swift.swiftpm",
            "TEAMID1234.com.example.App",
        ] {
            assert!(looks_like_bundle_id(good), "{good} should match");
        }
        for bad in [
            "",
            "Slack",
            "1234",
            "1.2.3",
            "com.example.App ",
            "com..example",
            ".com.example",
            "com.example/App",
            "105602C0-7910-4568-9CF7-A3CA20F8E9A9",
        ] {
            assert!(!looks_like_bundle_id(bad), "{bad} should not match");
        }
        assert!(is_system_id("com.apple.safari"));
        assert!(is_system_id("group.com.apple.podcasts"));
        assert!(!is_system_id("com.example.apple"));
    }

    #[test]
    fn group_container_ids_strip_group_and_team_prefixes() {
        assert_eq!(
            group_container_id("group.com.example.App").as_deref(),
            Some("com.example.App")
        );
        assert_eq!(
            group_container_id("ABCDE12345.com.example.App").as_deref(),
            Some("com.example.App")
        );
        assert_eq!(
            group_container_id("ABCDE12345.group.com.example.App").as_deref(),
            Some("com.example.App")
        );
        assert_eq!(group_container_id("com.apple.bird"), None);
        assert_eq!(
            group_container_id("105602C0-7910-4568-9CF7-A3CA20F8E9A9"),
            None
        );
        assert_eq!(group_container_id("group."), Some(String::new()));
    }

    #[test]
    fn installed_matching_handles_helpers_and_names() {
        let mut apps = InstalledApps::default();
        apps.ids
            .insert("com.example.main".to_string(), "Main".to_string());
        apps.names.insert("main".to_string(), "Main".to_string());
        assert_eq!(
            apps.display_for_bundle("com.example.main.helper"),
            Some("Main")
        );
        assert_eq!(apps.display_for_bundle("com.other.app"), None);
        assert_eq!(apps.display_for_name("main"), Some("Main"));
    }

    #[test]
    fn collects_junk_with_recursive_sizes_and_identities() {
        let home = TempDir::new("collect");
        let library = home.path.join("Library");
        let write = |rel: &str, data: &[u8]| -> PathBuf {
            let path = library.join(rel);
            fs::create_dir_all(path.parent().expect("parent")).expect("create parent");
            fs::write(&path, data).expect("write");
            path
        };

        let installed_cache = write("Caches/com.example.main/data.bin", &vec![b'a'; 4096]);
        write("Caches/com.gone.app/data.bin", &vec![b'b'; 4096]);
        write("Logs/com.gone.app/today.log", b"log line");
        write("Logs/DiagnosticReports/crash.ips", b"crash");
        write("HTTPStorages/com.gone.app/http.bin", b"http");
        write("WebKit/com.example.main/data.bin", b"webkit");
        write(
            "Saved Application State/com.gone.app.savedState/state",
            b"state",
        );
        write("Preferences/com.gone.app.plist", b"plist");
        write("Application Support/com.example.main/db", b"keep me");
        let orphan_support = write("Application Support/com.gone.app/data", &vec![b'c'; 2048]);
        write("Containers/com.gone.app/container", b"container");
        write("Group Containers/group.com.gone.app/share", b"shared");

        let mut apps = InstalledApps::default();
        apps.ids
            .insert("com.example.main".to_string(), "Main".to_string());
        apps.names.insert("main".to_string(), "Main".to_string());

        let (candidates, unreadable) = collect_candidates(&home.path, &apps);
        assert_eq!(unreadable, 0);

        let by_path = |path: &Path| candidates.iter().find(|c| c.path == path);

        let cache = candidates
            .iter()
            .find(|c| c.path == library.join("Caches/com.example.main"))
            .expect("installed cache");
        assert_eq!(cache.kind, JunkKind::Cache);
        assert!(!cache.orphan);
        assert_eq!(cache.app, "Main");
        assert!(cache.is_dir);
        assert!(cache.apparent >= 4096);
        let md = fs::symlink_metadata(&cache.path).expect("cache metadata");
        assert_eq!((cache.dev, cache.ino), (md.dev(), md.ino()));

        let gone = by_path(&library.join("Caches/com.gone.app")).expect("orphan cache");
        assert!(gone.orphan);
        assert_eq!(gone.app, "app");
        assert!(gone.size > 0);

        // Data of an installed app is never listed as junk.
        assert!(!candidates
            .iter()
            .any(|c| c.path == library.join("Application Support/com.example.main")));
        assert!(by_path(orphan_support.parent().expect("support dir")).is_some());

        assert!(candidates
            .iter()
            .any(|c| c.path == library.join("Logs/com.gone.app") && c.kind == JunkKind::Logs));
        assert!(candidates
            .iter()
            .any(|c| c.kind == JunkKind::HttpStorage && c.orphan));
        assert!(candidates
            .iter()
            .any(|c| c.path == library.join("WebKit/com.example.main") && !c.orphan));
        assert!(candidates
            .iter()
            .any(|c| c.kind == JunkKind::SavedState && c.orphan));
        assert!(candidates
            .iter()
            .any(|c| c.kind == JunkKind::Preferences && c.orphan && !c.is_dir));
        assert!(candidates
            .iter()
            .any(|c| c.path == library.join("Containers/com.gone.app")
                && c.kind == JunkKind::Container));
        assert!(candidates
            .iter()
            .any(|c| c.kind == JunkKind::GroupContainer && c.orphan));
        assert!(candidates
            .iter()
            .any(|c| c.path == library.join("Logs/DiagnosticReports")
                && c.kind == JunkKind::CrashReports));

        // A symlink inside a cache folder is never followed.
        let outside = home.path.join("outside.bin");
        fs::write(&outside, vec![b'x'; 1_000_000]).expect("write outside");
        symlink(
            &outside,
            installed_cache.parent().expect("cache dir").join("link"),
        )
        .expect("create symlink");
        let (again, _) = collect_candidates(&home.path, &apps);
        let cache_again = again
            .iter()
            .find(|c| c.path == library.join("Caches/com.example.main"))
            .expect("cache again");
        assert!(
            cache_again.apparent < 1_000_000,
            "symlink target was counted: {}",
            cache_again.apparent
        );
    }
}
