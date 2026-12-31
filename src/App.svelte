<script lang="ts">
  import { onMount } from "svelte";
  import { listen } from "@tauri-apps/api/event";
  import { getCurrentWebview } from "@tauri-apps/api/webview";
  import { SvelteSet } from "svelte/reactivity";
  import Sidebar from "./lib/components/Sidebar.svelte";
  import Breadcrumbs from "./lib/components/Breadcrumbs.svelte";
  import FileTable from "./lib/components/FileTable.svelte";
  import DetailsBar from "./lib/components/DetailsBar.svelte";
  import StatusBar from "./lib/components/StatusBar.svelte";
  import ScanProgress from "./lib/components/ScanProgress.svelte";
  import Welcome from "./lib/components/Welcome.svelte";
  import JunkCleanup from "./lib/components/JunkCleanup.svelte";
  import ConfirmTrashDialog from "./lib/components/ConfirmTrashDialog.svelte";
  import Icon from "./lib/components/Icon.svelte";
  import * as api from "./lib/api";
  import { formatCount } from "./lib/format";
  import type {
    ChildRow,
    Crumb,
    FolderInfo,
    ScanEvent,
    ScanProgress as Progress,
    ScanSummary,
    SortKey,
    Source,
    TrashDialogItem,
  } from "./lib/types";

  /** Rows fetched per page; the table asks for more as the user scrolls. */
  const CHUNK = 500;

  type Phase = "idle" | "scanning" | "ready";

  interface Toast {
    kind: "ok" | "err";
    text: string;
  }

  interface ContextMenuState {
    x: number;
    y: number;
    row: ChildRow;
  }

  // ---- sources and scan state -------------------------------------------
  let view = $state<"files" | "junk">("files");
  let sources = $state<Source[]>([]);
  let phase = $state<Phase>("idle");
  let scanId = $state<string | null>(null);
  let scanningScanId = $state<string | null>(null);
  let progress = $state<Progress | null>(null);
  let summary = $state<ScanSummary | null>(null);
  let scanError = $state<string | null>(null);
  let activeSourceId = $state<string | null>(null);
  let rootLabel = $state("");
  let oneFilesystem = $state(true);
  let customPath = $state("");
  let dismissedBanner = $state(false);

  // Each startScan call gets a generation; events from older generations are
  // ignored, so a superseded scan can never overwrite newer state.
  let scanGen = 0;

  // ---- current folder ----------------------------------------------------
  let stack = $state<Crumb[]>([]);
  let rows = $state<ChildRow[]>([]);
  let total = $state(0);
  let folder = $state<FolderInfo | null>(null);
  let currentFolderId = $state(0);
  let loading = $state(false);
  let loadingMore = $state(false);
  let sort = $state<SortKey>("sizeDesc");
  let anchorIndex = $state(-1);
  const selected = new SvelteSet<number>();
  // Guards against an older page response landing after a newer request.
  let requestSeq = 0;

  // ---- dialogs, context menu, toast --------------------------------------
  let trashDialog = $state<TrashDialogItem[] | null>(null);
  let trashBusy = $state(false);
  let menu = $state<ContextMenuState | null>(null);
  let toast = $state<Toast | null>(null);
  let toastTimer: ReturnType<typeof setTimeout> | undefined;

  const selectedRows = $derived(rows.filter((row) => selected.has(row.id)));
  const hasNotice = $derived(
    phase === "ready" && !dismissedBanner && summary !== null && (summary.cancelled || summary.unreadableDirs > 0),
  );
  const menuPos = $derived(
    menu
      ? {
          left: Math.max(8, Math.min(menu.x, window.innerWidth - 200)),
          top: Math.max(8, Math.min(menu.y, window.innerHeight - 140)),
        }
      : { left: 0, top: 0 },
  );

  // ---- helpers -----------------------------------------------------------
  function errorMessage(err: unknown): string {
    if (typeof err === "string") return err;
    if (err instanceof Error) return err.message;
    return String(err);
  }

  function labelForPath(path: string): string {
    if (path === "/") return "Macintosh HD";
    if (path === "~") return "Home";
    const parts = path.replace(/\/+$/, "").split("/").filter(Boolean);
    return parts[parts.length - 1] ?? path;
  }

  function showToast(kind: Toast["kind"], text: string) {
    if (toastTimer) clearTimeout(toastTimer);
    toast = { kind, text };
    toastTimer = setTimeout(() => {
      toast = null;
      toastTimer = undefined;
    }, kind === "err" ? 7000 : 4000);
  }

  function closeMenu() {
    menu = null;
  }

  // ---- scanning ----------------------------------------------------------
  function handleScanEvent(gen: number, event: ScanEvent) {
    if (gen !== scanGen) return;
    switch (event.type) {
      case "progress":
        if (phase !== "scanning") return;
        progress = {
          dirs: event.dirs,
          files: event.files,
          bytes: event.bytes,
          unreadableDirs: event.unreadableDirs,
          cloudOnly: event.cloudOnly,
          elapsedMs: event.elapsedMs,
        };
        break;
      case "failed":
        if (phase !== "scanning") return;
        phase = "idle";
        scanningScanId = null;
        rootLabel = "";
        scanError = event.message;
        break;
      case "finished": {
        const finished = event.summary;
        scanId = finished.scanId;
        scanningScanId = null;
        summary = finished;
        progress = null;
        dismissedBanner = false;
        phase = "ready";
        rootLabel = finished.rootName;
        stack = [{ id: 0, name: finished.rootName || labelForPath(finished.rootPath) }];
        currentFolderId = 0;
        void fetchFirstPage(0);
        break;
      }
    }
  }

  async function startScan(path: string, sourceId: string | null) {
    const trimmed = path.trim();
    if (trimmed.length === 0) return;
    const gen = ++scanGen;

    view = "files";
    closeMenu();
    trashDialog = null;
    toast = null;
    phase = "scanning";
    scanId = null;
    scanningScanId = null;
    summary = null;
    progress = null;
    scanError = null;
    dismissedBanner = false;
    activeSourceId = sourceId;
    rootLabel = labelForPath(trimmed);
    rows = [];
    total = 0;
    folder = null;
    stack = [];
    currentFolderId = 0;
    selected.clear();
    anchorIndex = -1;
    requestSeq += 1;
    loading = false;
    loadingMore = false;

    try {
      const id = await api.startScan(trimmed, { oneFilesystem }, (event) => handleScanEvent(gen, event));
      if (gen !== scanGen) return;
      if (phase === "scanning" && scanningScanId === null) {
        scanningScanId = id;
      }
    } catch (err) {
      if (gen !== scanGen) return;
      phase = "idle";
      rootLabel = "";
      scanError = errorMessage(err);
    }
  }

  async function cancelCurrentScan() {
    const id = scanningScanId;
    if (!id || phase !== "scanning") return;
    try {
      await api.cancelScan(id);
    } catch (err) {
      // A finished or superseded scan cannot be cancelled; only surface real
      // problems while this scan is still the active one.
      if (phase === "scanning" && scanningScanId === id) {
        showToast("err", errorMessage(err));
      }
    }
  }

  function rescan() {
    if (phase !== "ready" || !summary) return;
    void startScan(summary.rootPath, activeSourceId);
  }

  // ---- folder navigation -------------------------------------------------
  async function fetchFirstPage(nodeId: number) {
    const id = scanId;
    if (!id) return;
    const seq = ++requestSeq;
    loading = true;
    loadingMore = false;
    currentFolderId = nodeId;
    selected.clear();
    anchorIndex = -1;
    closeMenu();
    // Drop the previous folder's rows right away so they are never shown under
    // the new breadcrumb (or clicked while the request is in flight).
    rows = [];
    total = 0;
    folder = null;
    try {
      const page = await api.getChildren(id, nodeId, 0, CHUNK, sort);
      if (seq !== requestSeq) return;
      rows = page.items;
      total = page.total;
      folder = page.folder;
    } catch (err) {
      if (seq !== requestSeq) return;
      rows = [];
      total = 0;
      folder = null;
      showToast("err", errorMessage(err));
    } finally {
      if (seq === requestSeq) loading = false;
    }
  }

  async function loadMore() {
    const id = scanId;
    if (!id || phase !== "ready" || loading || loadingMore || rows.length >= total) return;
    const seq = requestSeq;
    loadingMore = true;
    try {
      const page = await api.getChildren(id, currentFolderId, rows.length, CHUNK, sort);
      if (seq !== requestSeq) return;
      const seen = new Set(rows.map((row) => row.id));
      rows = rows.concat(page.items.filter((row) => !seen.has(row.id)));
      total = page.total;
      folder = page.folder;
    } catch (err) {
      if (seq === requestSeq) showToast("err", errorMessage(err));
    } finally {
      if (seq === requestSeq) loadingMore = false;
    }
  }

  function navigateTo(index: number) {
    if (index < 0 || index >= stack.length) return;
    if (index === stack.length - 1) return;
    stack = stack.slice(0, index + 1);
    const crumb = stack[index];
    if (crumb) void fetchFirstPage(crumb.id);
  }

  function openRow(row: ChildRow) {
    if (row.kind !== "dir") return;
    closeMenu();
    stack = [...stack, { id: row.id, name: row.name }];
    void fetchFirstPage(row.id);
  }

  function openSelected() {
    if (selectedRows.length !== 1) return;
    const row = selectedRows[0];
    if (row) openRow(row);
  }

  function goUp() {
    if (phase !== "ready") return;
    navigateTo(stack.length - 2);
  }

  function setSort(next: SortKey) {
    if (sort === next) return;
    sort = next;
    if (phase === "ready" && scanId) {
      void fetchFirstPage(currentFolderId);
    }
  }

  function handleSortColumn(column: "size" | "apparent" | "name") {
    if (column === "size") {
      setSort(sort === "sizeDesc" ? "sizeAsc" : "sizeDesc");
    } else if (column === "name") {
      setSort(sort === "nameAsc" ? "nameDesc" : "nameAsc");
    } else {
      setSort("apparentDesc");
    }
  }

  // ---- selection ---------------------------------------------------------
  function handleRowClick(row: ChildRow, index: number, event: MouseEvent) {
    closeMenu();
    if (event.shiftKey && anchorIndex >= 0) {
      const start = Math.min(anchorIndex, index);
      const end = Math.max(anchorIndex, index);
      if (!(event.metaKey || event.ctrlKey)) selected.clear();
      for (let i = start; i <= end; i += 1) {
        const item = rows[i];
        if (item) selected.add(item.id);
      }
      anchorIndex = index;
      return;
    }
    if (event.metaKey || event.ctrlKey) {
      if (selected.has(row.id)) selected.delete(row.id);
      else selected.add(row.id);
      anchorIndex = index;
      return;
    }
    selected.clear();
    selected.add(row.id);
    anchorIndex = index;
  }

  function handleRowContext(row: ChildRow, index: number, event: MouseEvent) {
    event.preventDefault();
    if (!selected.has(row.id)) {
      selected.clear();
      selected.add(row.id);
      anchorIndex = index;
    }
    menu = { x: event.clientX, y: event.clientY, row };
  }

  function handleWindowPointerDown(event: PointerEvent) {
    if (!menu) return;
    const target = event.target as HTMLElement | null;
    if (target && target.closest(".context-menu")) return;
    closeMenu();
  }

  function selectAllLoaded() {
    if (phase !== "ready") return;
    selected.clear();
    for (const row of rows) selected.add(row.id);
  }

  function moveSelection(delta: number) {
    if (phase !== "ready" || loading || rows.length === 0) return;
    let next: number;
    if (anchorIndex < 0) {
      next = delta > 0 ? 0 : rows.length - 1;
    } else {
      next = Math.max(0, Math.min(rows.length - 1, anchorIndex + delta));
    }
    const row = rows[next];
    if (!row) return;
    anchorIndex = next;
    selected.clear();
    selected.add(row.id);
    const el = document.querySelector(`[data-row-id="${row.id}"]`);
    if (el instanceof HTMLElement) el.scrollIntoView({ block: "nearest" });
    if (next >= rows.length - 1 && rows.length < total) void loadMore();
  }

  // ---- trash and reveal --------------------------------------------------
  function requestTrash() {
    if (trashBusy || trashDialog) return;
    const items = selectedRows;
    if (items.length === 0) return;
    closeMenu();
    trashDialog = items.map((row) => ({ id: row.id, name: row.name, size: row.size, kind: row.kind }));
  }

  function cancelTrash() {
    if (trashBusy) return;
    trashDialog = null;
  }

  function trashFailureText(failures: { name: string; error: string | null }[]): string {
    const first = failures[0];
    if (!first) return "Nothing was moved.";
    const detail = first.error ?? "unknown error";
    const label = first.name ? `“${first.name}”` : "The item";
    if (failures.length === 1) return `${label} could not be moved to the Trash: ${detail}`;
    return `${failures.length} items could not be moved to the Trash. ${label}: ${detail}`;
  }

  async function confirmTrash() {
    const id = scanId;
    const pending = trashDialog;
    if (!id || !pending || trashBusy) return;
    trashBusy = true;
    try {
      const report = await api.trashNodes(id, pending.map((item) => item.id));
      if (scanId !== id) {
        trashDialog = null;
        return;
      }
      summary = report.summary;
      const failures = report.results.filter((result) => !result.ok);
      if (failures.length === 0) {
        showToast(
          "ok",
          report.trashed === 1 ? "Moved 1 item to the Trash." : `Moved ${formatCount(report.trashed)} items to the Trash.`,
        );
      } else if (report.trashed === 0) {
        showToast("err", trashFailureText(failures));
      } else {
        showToast(
          "err",
          `Moved ${formatCount(report.trashed)} to the Trash, but ${formatCount(failures.length)} failed. ${trashFailureText(failures)}`,
        );
      }
      trashDialog = null;
      await fetchFirstPage(currentFolderId);
    } catch (err) {
      showToast("err", errorMessage(err));
    } finally {
      trashBusy = false;
    }
  }

  async function revealSelected() {
    const id = scanId;
    const items = selectedRows;
    if (!id || items.length === 0) return;
    closeMenu();
    try {
      for (const item of items) {
        await api.revealNode(id, item.id);
      }
    } catch (err) {
      showToast("err", errorMessage(err));
    }
  }

  function menuOpen() {
    const row = menu?.row;
    closeMenu();
    if (row) openRow(row);
  }

  function menuReveal() {
    closeMenu();
    void revealSelected();
  }

  function menuTrash() {
    closeMenu();
    requestTrash();
  }

  // ---- keyboard and native menu -----------------------------------------
  function handleKeydown(event: KeyboardEvent) {
    const target = event.target as HTMLElement | null;
    const typing =
      target !== null &&
      (target.tagName === "INPUT" || target.tagName === "TEXTAREA" || target.isContentEditable);

    if (event.key === "Escape") {
      if (trashDialog) {
        if (!trashBusy) trashDialog = null;
        return;
      }
      if (menu) {
        closeMenu();
        return;
      }
      if (typing) {
        target?.blur();
        return;
      }
      if (phase === "ready") selected.clear();
      return;
    }

    if (typing || trashDialog) return;
    if (phase !== "ready") return;

    const mod = event.metaKey || event.ctrlKey;

    if (mod && (event.key === "Backspace" || event.key === "Delete")) {
      event.preventDefault();
      requestTrash();
      return;
    }
    if (event.key === "Enter") {
      if (selectedRows.length === 1) {
        event.preventDefault();
        openSelected();
      }
      return;
    }
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      moveSelection(event.key === "ArrowDown" ? 1 : -1);
      return;
    }
    if (mod && event.key === "ArrowUp") {
      event.preventDefault();
      goUp();
      return;
    }
    if (mod && event.key === "[") {
      event.preventDefault();
      goUp();
    }
  }

  function handleMenuAction(action: string) {
    switch (action) {
      case "rescan":
        rescan();
        break;
      case "cancel-scan":
        void cancelCurrentScan();
        break;
      case "go-up":
        goUp();
        break;
      case "go-home": {
        const home = sources.find((source) => source.id === "home");
        if (home) void startScan(home.path, home.id);
        break;
      }
      case "go-root":
        void startScan("/", "root");
        break;
      case "reveal":
        void revealSelected();
        break;
      case "trash":
        requestTrash();
        break;
      case "select-all":
        selectAllLoaded();
        break;
    }
  }

  onMount(() => {
    let disposed = false;
    const cleanups: Array<() => void> = [];

    void (async () => {
      try {
        const list = await api.getSources();
        if (disposed) return;
        sources = list;
      } catch {
        // Without sources the sidebar still offers the custom path field.
      }
    })();

    void (async () => {
      try {
        const un = await getCurrentWebview().onDragDropEvent((event) => {
          if (event.payload.type === "drop") {
            const path = event.payload.paths[0];
            if (path) void startScan(path, null);
          }
        });
        if (disposed) un();
        else cleanups.push(un);
      } catch {
        // Drag and drop is a convenience; ignore if unavailable.
      }
    })();

    void (async () => {
      try {
        const un = await listen<string>("menu-action", (event) => handleMenuAction(event.payload));
        if (disposed) un();
        else cleanups.push(un);
      } catch {
        // Menu shortcuts are optional; keyboard handling still works.
      }
    })();

    return () => {
      disposed = true;
      for (const cleanup of cleanups) cleanup();
      if (toastTimer) clearTimeout(toastTimer);
    };
  });
</script>

<svelte:window onkeydown={handleKeydown} onpointerdown={handleWindowPointerDown} />

<div class="app">
  <Sidebar
    {sources}
    {activeSourceId}
    {phase}
    scanId={scanningScanId}
    {progress}
    {summary}
    scanRootLabel={phase === "scanning" ? rootLabel : null}
    junkActive={view === "junk"}
    bind:oneFilesystem
    bind:customPath
    onScan={(path, sourceId) => void startScan(path, sourceId)}
    onCancel={() => void cancelCurrentScan()}
    onJunkCleanup={() => (view = "junk")}
  />

  <main class="main">
    {#if view === "junk"}
      <JunkCleanup onToast={showToast} />
    {:else if phase === "idle"}
      <Welcome
        {sources}
        error={scanError}
        onScan={(path, sourceId) => void startScan(path, sourceId)}
        onDismissError={() => (scanError = null)}
      />
    {:else if phase === "scanning"}
      <ScanProgress {progress} scanId={scanningScanId} rootLabel={rootLabel} onCancel={() => void cancelCurrentScan()} />
    {:else}
      <header class="topbar">
        <div class="nav">
          <button
            type="button"
            class="btn ghost icon-btn"
            onclick={goUp}
            disabled={stack.length <= 1}
            title="Enclosing folder (⌘↑)"
            aria-label="Enclosing folder"
          >
            <Icon name="up" size={15} />
          </button>
          <Breadcrumbs {stack} onNavigate={navigateTo} />
        </div>
        <div class="top-actions">
          <button type="button" class="btn small" onclick={rescan} title="Scan this location again (⌘R)">
            <Icon name="refresh" size={13} />
            Rescan
          </button>
        </div>
      </header>

      {#if hasNotice && summary}
        <div class="notice" role="status">
          <span class={["notice-icon", summary.unreadableDirs > 0 && !summary.cancelled ? "warn" : ""]}>
            <Icon name={summary.cancelled ? "stop" : "lock"} size={15} />
          </span>
          <div class="notice-text">
            {#if summary.cancelled}
              <strong>This scan was stopped early, so every total here is partial.</strong>
              {#if summary.unreadableDirs > 0}
                <span>
                  {formatCount(summary.unreadableDirs)}
                  {summary.unreadableDirs === 1 ? "folder" : "folders"} also couldn't be read.
                </span>
              {/if}
            {:else}
              <strong>
                {formatCount(summary.unreadableDirs)}
                {summary.unreadableDirs === 1 ? "folder couldn't be read" : "folders couldn't be read"}, so totals are
                incomplete.
              </strong>
              <span>macOS may be protecting them. Allow access when macOS asks, then rescan.</span>
            {/if}
          </div>
          <div class="notice-actions">
            <button type="button" class="btn small" onclick={rescan}>
              <Icon name="refresh" size={12} /> Rescan
            </button>
            <button
              type="button"
              class="btn ghost small"
              onclick={() => (dismissedBanner = true)}
              aria-label="Dismiss notice"
            >
              <Icon name="x" size={13} />
            </button>
          </div>
        </div>
      {/if}

      <FileTable
        {rows}
        {total}
        {loading}
        {loadingMore}
        {sort}
        {selected}
        {folder}
        folderId={currentFolderId}
        onSort={handleSortColumn}
        onRowClick={handleRowClick}
        onRowOpen={(row) => openRow(row)}
        onRowContext={handleRowContext}
        onLoadMore={() => void loadMore()}
        onScrollNearEnd={() => void loadMore()}
        onRescan={rescan}
      />

      <DetailsBar
        {selectedRows}
        busy={trashBusy}
        onReveal={() => void revealSelected()}
        onTrash={requestTrash}
        onOpen={openSelected}
        onClear={() => selected.clear()}
      />

      <StatusBar {summary} onRescan={rescan} />
    {/if}
  </main>
</div>

{#if trashDialog}
  <ConfirmTrashDialog items={trashDialog} busy={trashBusy} onCancel={cancelTrash} onConfirm={() => void confirmTrash()} />
{/if}

{#if menu}
  <div class="context-menu" role="menu" tabindex="-1" style={`left:${menuPos.left}px; top:${menuPos.top}px`}>
    {#if menu.row.kind === "dir"}
      <button type="button" class="menu-item" role="menuitem" onclick={menuOpen}>
        <Icon name="open" size={14} /> Open
      </button>
    {/if}
    <button type="button" class="menu-item" role="menuitem" onclick={menuReveal}>
      <Icon name="reveal" size={14} /> Reveal in Finder
    </button>
    <div class="menu-sep" role="separator"></div>
    <button type="button" class="menu-item danger" role="menuitem" onclick={menuTrash}>
      <Icon name="trash" size={14} /> Move to Trash
    </button>
  </div>
{/if}

{#if toast}
  <div class="toast {toast.kind}" role="status" aria-live="polite">
    <Icon name={toast.kind === "ok" ? "check" : "alert"} size={15} />
    <span class="toast-text">{toast.text}</span>
    <button type="button" class="toast-close" onclick={() => (toast = null)} aria-label="Dismiss">
      <Icon name="x" size={12} />
    </button>
  </div>
{/if}

<style>
  .app {
    display: flex;
    height: 100%;
    width: 100%;
    overflow: hidden;
    background: var(--bg);
  }

  .main {
    flex: 1;
    min-width: 0;
    height: 100%;
    display: flex;
    flex-direction: column;
    background: var(--bg-elevated);
  }

  .topbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    height: 46px;
    padding: 0 12px 0 8px;
    flex: none;
    background: var(--bg-elevated);
  }

  .nav {
    display: flex;
    align-items: center;
    gap: 4px;
    min-width: 0;
    flex: 1;
  }

  .icon-btn {
    width: 28px;
    padding: 0;
    flex: none;
    color: var(--text-secondary);
  }

  .top-actions {
    display: flex;
    align-items: center;
    gap: 6px;
    flex: none;
  }

  .notice {
    display: flex;
    align-items: center;
    gap: 10px;
    margin: 0 12px 10px;
    padding: 9px 10px 9px 12px;
    border-radius: 10px;
    background: var(--warning-bg);
    border: 1px solid var(--warning-border);
    flex: none;
  }

  .notice-icon {
    display: grid;
    place-items: center;
    flex: none;
    color: var(--text-secondary);
  }

  .notice-icon.warn {
    color: var(--warning);
  }

  .notice-text {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 1px;
    font-size: 12px;
    line-height: 1.4;
    color: var(--text-secondary);
  }

  .notice-text strong {
    font-weight: 600;
    color: var(--text);
  }

  .notice-actions {
    display: flex;
    align-items: center;
    gap: 4px;
    flex: none;
  }

  .context-menu {
    position: fixed;
    z-index: 60;
    min-width: 188px;
    padding: 4px;
    border-radius: 9px;
    background: var(--bg-elevated);
    box-shadow: var(--shadow);
    outline: none;
  }

  .menu-item {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    height: 26px;
    padding: 0 8px;
    border: 0;
    border-radius: 5px;
    background: transparent;
    color: var(--text);
    font-size: 12.5px;
    text-align: left;
    cursor: default;
    white-space: nowrap;
  }

  .menu-item:hover {
    background: var(--accent);
    color: #fff;
  }

  .menu-item.danger {
    color: var(--danger);
  }

  .menu-item.danger:hover {
    background: var(--danger);
    color: #fff;
  }

  .menu-sep {
    height: 1px;
    margin: 4px 6px;
    background: var(--border);
  }

  .toast {
    position: fixed;
    right: 16px;
    bottom: 40px;
    z-index: 70;
    display: flex;
    align-items: flex-start;
    gap: 8px;
    max-width: min(460px, calc(100vw - 32px));
    padding: 10px 10px 10px 12px;
    border-radius: 10px;
    background: var(--bg-elevated);
    box-shadow: var(--shadow);
    font-size: 12.5px;
    line-height: 1.45;
    color: var(--text);
  }

  .toast.ok {
    border: 1px solid var(--border);
  }

  .toast.ok :global(svg) {
    color: var(--success);
    flex: none;
    margin-top: 1px;
  }

  .toast.err {
    border: 1px solid var(--danger-border);
  }

  .toast.err :global(svg) {
    color: var(--danger);
    flex: none;
    margin-top: 1px;
  }

  .toast-text {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
  }

  .toast-close {
    display: grid;
    place-items: center;
    flex: none;
    width: 20px;
    height: 20px;
    border: 0;
    border-radius: 5px;
    background: transparent;
    color: var(--text-tertiary);
    cursor: default;
  }

  .toast-close:hover {
    background: var(--hover);
    color: var(--text);
  }
</style>
