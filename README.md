# dCleaner

A fast, lightweight disk usage analyzer for macOS, in the spirit of `ncdu` but
with a native window, sidebar and size list. Built with Rust, Tauri 2, Svelte 5,
TypeScript and Vite. Target platform: macOS 11+ on Apple Silicon and Intel (APFS).

## What it does

- Scans a folder, your home folder, Applications or the whole system volume and
  shows what is using space, largest first.
- **On disk** is the space actually allocated (`blocks * 512`). **Apparent** is
  the sum of file lengths; both are shown.
- Hard links are counted once per `(device, inode)`.
- Symbolic links are never followed.
- When scanning Macintosh HD (`/`), the `/System/Volumes/Data` firmlink is
  skipped so data is not counted twice. With **One filesystem** on (default),
  the system and Data volumes are treated as one volume, so `/Users` is included
  and other mounted volumes under `/Volumes` are skipped. `/dev` is always
  skipped.
- iCloud items that are not downloaded (`SF_DATALESS`) are never opened or
  listed. They are marked **Cloud only** and counted.
- Bundles such as `.app` are ordinary folders you can open.
- Folders that macOS does not allow reading are marked **Couldn't read**, the
  scan continues, and the totals are clearly labelled as incomplete.
- **Move to Trash** (⌘⌫) always asks for confirmation, re-checks each item on
  disk, never touches the scan root, uses `NSFileManager` through the `trash`
  crate (no Finder automation) and reports protected items as errors.
- **Reveal in Finder** (⇧⌘R) uses the official opener plugin.

## Permissions: one allow per folder

dCleaner does not ask for Full Disk Access. It relies on the normal macOS
folder permissions, which apply to a folder and everything inside it:

- At startup dCleaner does not touch protected folders, so there are no
  permission prompts just for opening the app.
- The first time a scan reaches a protected folder — for example Desktop,
  Documents, Downloads, the Photos library or `~/Music/Music` — macOS shows
  its standard prompt ("dCleaner would like to access files in your
  Documents folder"). Choose **Allow** once.
- That single grant covers the folder and **all subfolders inside it**, so
  dCleaner does not ask again while scanning deeper. The grant is remembered
  for later launches of the same build.
- Some data macOS never offers without Full Disk Access (parts of
  `~/Library`, such as other apps' containers) is simply marked *Couldn't
  read* on current macOS versions.
- If you choose **Don't Allow**, that folder is marked *Couldn't read*, its
  subfolders are not scanned, and the totals are labelled incomplete. To
  change a decision later, turn dCleaner back on in **System Settings ›
  Privacy & Security › Files and Folders** (or the matching pane), then
  rescan with ⌘R.

### Why grants must be signed to stick

macOS (TCC) ties every folder grant to the app's code signature. An ad-hoc
signed development build gets a new hash on every rebuild, so macOS treats it
as a new app and asks for the folders again. For grants that survive
rebuilds, sign every build with the same identity (a Developer ID
certificate, or a local self-signed "Code Signing" certificate from Keychain
Access) and pass it to Tauri:

```sh
APPLE_SIGNING_IDENTITY="Your Signing Identity" \
  npm run tauri build -- --target universal-apple-darwin
```

If you switch signing identity, reset old entries for the bundle id once, for
example `tccutil reset SystemPolicyDocumentsFolder com.dcleaner.app`, then
allow access again when dCleaner next scans that folder. Never commit
certificates or passwords.

## Project layout

```
crates/scanner   All file system logic. No Tauri dependency.
  tree.rs        Vec<Node> arena with u32 ids, shared name buffer, children
                 contiguous after their parent. No PathBuf per node.
  walker.rs      Rayon workers send directory batches to one builder thread;
                 all parallel work runs inside one rayon::ThreadPool scope.
  platform.rs    macOS specifics: SF_DATALESS, firmlink and /dev skipping,
                 one-filesystem volume policy.
  trash.rs       Re-check before trashing; Trash via NsFileManager.
src-tauri        Thin Tauri adapter: state, validation, commands, native menu.
  scan_manager.rs  Scan state, paging, sorting, trash report. No Tauri types,
                   unit-tested without starting an app.
  commands.rs      start_scan, cancel_scan, get_children, trash_nodes,
                   reveal_node, get_sources.
  menu.rs          Native macOS menu bar.
  dto.rs           camelCase IPC data transfer objects.
src              Svelte 5 + TypeScript UI. Never touches the file system.
```

IPC surface: the five scan commands plus the `get_sources` helper for the
sidebar locations. Scan progress, completion and failure travel over a
`tauri::ipc::Channel` at most ~10 times per second. The webview capability only
allows `core:event:default` (menu and drag-and-drop events); there is no file
system, shell or opener access for the webview.

## Keyboard shortcuts

| Shortcut | Action |
| --- | --- |
| ⌘R | Rescan the current location |
| ⌘. | Cancel the running scan |
| ⌘↑ or ⌘[ | Enclosing folder |
| ↑ / ↓ | Move the selection |
| Return | Open the selected folder |
| ⌘A | Select all listed items |
| ⌘⌫ | Move selection to the Trash (after confirmation) |
| ⇧⌘R | Reveal selection in Finder |
| Esc | Clear selection / close dialog or menu |

You can also drop a folder from Finder onto the window, or type a path
(`~/Pictures`, `/Volumes/Backup`) in the sidebar.

## Development

```sh
npm install
npm run tauri dev        # run the app
npm run bundle:mac       # bundle dCleaner.app and dCleaner.dmg for this Mac
npm run bundle:universal # same, universal (Apple Silicon + Intel)
npm run bundle:dmg       # rebuild just the DMG from the last .app build
```

The DMG is built by `scripts/make-dmg.sh` (requires Xcode command line tools
for `swiftc`). It contains a branded Finder window with `dCleaner.app`, an
Applications shortcut, and a small `Install dCleaner.app` helper. The helper
copies dCleaner into Applications, strips the macOS quarantine flag, and shows
the same command in a hint box that copies it with one click:

```sh
xattr -dr com.apple.quarantine /Applications/dCleaner.app
```

The `.app` comes from Tauri (`bundle.targets` is `["app"]`); the DMG is not
produced by a plain `tauri build`. Builds are ad-hoc signed when no
`APPLE_SIGNING_IDENTITY` is set, so macOS may show Gatekeeper's "can't be
opened" message for a downloaded DMG; the hint box in the helper covers that
case. The helper app can itself be quarantined: right-click it and choose Open
if macOS blocks it. Sharing outside your Mac requires Developer ID signing and
notarization. Never commit certificates or passwords.

## Checks

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
npm run check && npm run build
```

Tests that move files to the Trash or change permissions work only inside a
temporary directory. The live "move to Trash" step uses `NSFileManager` and is
covered by the `trash` crate rather than by tests, so the suite never puts
temporary folders in your real Trash.

## Known limits

- APFS clones share blocks between files, but each file reports those blocks,
  so totals can exceed real disk usage. The UI says so; v1 does not correct it.
- Sparse files report their allocated blocks on disk, so "On disk" can be much
  smaller than "Apparent".
- The list loads 500 rows at a time; use "Load more" or keep scrolling.
- Mac App Store (sandboxed) distribution is out of scope.
