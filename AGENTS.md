# Project: dCleaner
A fast, lightweight GUI disk usage analyzer, similar to ncdu.
Stack: Rust (stable), Tauri 2, Svelte 5, TypeScript, Vite.
Target: macOS (Apple Silicon and Intel), APFS. This is the only platform
that must work. Keep platform code in one module so others can be added.

## Architecture (do not change without asking)
- crates/scanner: all file system logic. No Tauri dependency.
- src-tauri: thin adapter (state, commands, validation).
- src: UI only. It never touches the file system directly.
- Tree: Vec<Node> arena with u32 ids, shared name buffer, children
  contiguous and after their parent. No PathBuf per node.
- Walker: rayon workers send directory batches to one builder thread.
- Platform specifics (SF_DATALESS, firmlink, /dev, one-filesystem volume
  policy) live in crates/scanner/src/platform.rs.
- IPC: start_scan, cancel_scan, get_children (paged), trash_nodes,
  reveal_node, get_sources. Progress uses tauri::ipc::Channel, max ~10/s.

## Scanning rules
- Disk usage = blocks() * 512 (std::os::unix::fs::MetadataExt).
  Keep apparent size separately.
- Count hardlinks once by (dev, ino). Never follow symlinks.
- APFS clones share blocks but each reports them, so totals can exceed
  real usage. Say so in the UI; do not try to correct it in v1.
- Firmlinks: when scanning "/", skip /System/Volumes/Data, or data is
  counted twice.
- One-filesystem option: the system volume "/" and the Data volume have
  different device ids. Treat both as one, or /Users gets skipped.
- Skip /dev. Mounts under /Volumes are excluded by one-filesystem.
- iCloud: check st_flags (std::os::macos::fs::MetadataExt) for
  SF_DATALESS (0x40000000). Never open or list a dataless item, since
  that can download it. Mark it as cloud-only.
- Bundles such as .app are normal directories the user can open.
- Permission errors (including privacy/TCC blocks) mark the node and the
  scan continues. Show how many folders were unreadable.
- Do not ask for Full Disk Access. Let the walker read protected locations
  normally so macOS shows its own standard allow prompt once per main
  folder (Desktop, Documents, Downloads, Photos/Photo Booth, Music, TV
  libraries; some ~/Library data gets no prompt and stays refused). The
  grant for a main folder covers all its subfolders, so never add
  per-subfolder prompting or skipping.
- A folder macOS refuses (declined prompt or real permission error) is
  marked unreadable, its subfolders are not queued, and the scan continues.
  Totals with unreadable folders are always labelled incomplete.
- At launch, list Desktop/Documents/Downloads as sources without stat'ing
  them; only probe /, the home folder and /Applications. Prompts must only
  appear once a scan actually reaches a protected folder.
- Keep names as OsString. The UI addresses nodes by (scan_id, id);
  reject stale scan ids.

## macOS app rules
- No in-app Full Disk Access dialog or System Settings deep link. Folder
  access is requested only by macOS itself when a scan touches a protected
  folder; the UI explains that choosing Allow once covers the folder and
  its subfolders, and offers Rescan after a denial was changed in System
  Settings > Privacy & Security. Never report partial totals as complete.
- TCC grants are tied to the code signature. Ad-hoc rebuilds change the
  hash, so grants do not stick across rebuilds; sign every build with the
  same identity (APPLE_SIGNING_IDENTITY or bundle.macOS.signingIdentity).
  Reset stale entries with tccutil reset <service> com.dcleaner.app.
- Delete = move to Trash only, after confirmation. Use the trash crate
  with DeleteMethod::NsFileManager, so no Finder automation is needed.
- Never trash the scan root. Re-check the item before acting. Report
  items macOS protects (SIP) as errors.
- Reveal in Finder with the official opener plugin.
- Use native conventions: menu bar, Cmd shortcuts, Cmd+Delete for Trash,
  light and dark mode.

## Hard rules
- No blocking work on the main thread.
- No unwrap/expect outside tests. No unsafe without asking.
- Minimal Tauri capabilities; no fs or shell access for the webview.
- Ask before adding a dependency and say why it is needed.
- Use Tauri 2 APIs only. Check the installed crate version or official
  docs when unsure; do not use Tauri 1 patterns (allowlist, etc.).

## Workflow
- Work on one milestone at a time. State a short plan first.
- Write tests with the code. Before finishing run:
  cargo fmt --check
  cargo clippy --all-targets -- -D warnings
  cargo test
  npm run check && npm run build
- CI runs on a macOS runner.
- Report what you ran, what passed, what is not done.
- Never delete or weaken a test to make it pass.
- Tests that delete files must work only inside a temporary directory.

## Build and release
- Release profile: lto = true, codegen-units = 1, strip = true,
  opt-level = 3
- Tauri bundles the .app only (`bundle.targets: ["app"]`); build the DMG
  with `scripts/make-dmg.sh` (wrapped by `npm run bundle:mac` and
  `npm run bundle:universal`) for universal-apple-darwin.
- The DMG is reproducible from repo files only: `scripts/dmg-background.swift`
  draws the Finder background, and `scripts/build-installer.sh` builds the
  `Install dCleaner.app` helper from `scripts/installer/Installer.swift`
  (universal, ad-hoc signed). The helper installs to /Applications and shows
  a one-click copy hint for `xattr -dr com.apple.quarantine /Applications/dCleaner.app`.
  Do not hand-edit DMGs in `target/`; change the scripts and rebuild.
- `scripts/make-dmg.sh` needs a GUI Finder session to save the window layout.
- Sharing outside this Mac needs Developer ID signing and notarization.
  Never commit certificates or passwords.
- Local builds without a signing identity are ad-hoc signed; that is fine
  for testing, but TCC grants will not persist across rebuilds.
- Mac App Store (sandbox) is out of scope.
