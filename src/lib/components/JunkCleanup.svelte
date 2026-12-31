<script lang="ts">
  import { onMount } from "svelte";
  import { SvelteSet } from "svelte/reactivity";
  import Icon from "./Icon.svelte";
  import ConfirmTrashDialog from "./ConfirmTrashDialog.svelte";
  import { formatBytes, formatCount } from "../format";
  import * as api from "../api";
  import type { JunkCandidate, JunkScan, TrashDialogItem } from "../types";

  interface Props {
    onToast: (kind: "ok" | "err", text: string) => void;
  }

  let { onToast }: Props = $props();

  type Filter = "all" | "installed" | "orphan";

  let scan = $state<JunkScan | null>(null);
  let loading = $state(true);
  let error = $state<string | null>(null);
  let filter = $state<Filter>("all");
  let busy = $state(false);
  let pending = $state<JunkCandidate[] | null>(null);
  const selected = new SvelteSet<number>();

  const candidates = $derived(scan?.candidates ?? []);
  const sorted = $derived([...candidates].sort((a, b) => b.size - a.size));
  const visible = $derived(
    sorted.filter((item) => (filter === "all" ? true : filter === "orphan" ? item.orphan : !item.orphan)),
  );
  const totalSize = $derived(candidates.reduce((sum, item) => sum + item.size, 0));
  const orphanCount = $derived(candidates.filter((item) => item.orphan).length);
  const orphanSize = $derived(
    candidates.filter((item) => item.orphan).reduce((sum, item) => sum + item.size, 0),
  );
  const installedCount = $derived(candidates.length - orphanCount);
  const maxSize = $derived(sorted[0]?.size ?? 0);
  const selectedRows = $derived(candidates.filter((item) => selected.has(item.id)));
  const selectedSize = $derived(selectedRows.reduce((sum, item) => sum + item.size, 0));
  const allVisibleSelected = $derived(
    visible.length > 0 && visible.every((item) => selected.has(item.id)),
  );
  const dialogItems = $derived<TrashDialogItem[]>(
    (pending ?? []).map((item) => ({
      id: item.id,
      name: item.name,
      size: item.size,
      kind: item.isDir ? "dir" : "file",
    })),
  );

  function errorMessage(err: unknown): string {
    if (typeof err === "string") return err;
    if (err instanceof Error) return err.message;
    return String(err);
  }

  async function runScan() {
    loading = true;
    error = null;
    pending = null;
    selected.clear();
    try {
      scan = await api.scanJunkRoot();
    } catch (err) {
      error = errorMessage(err);
      scan = null;
    } finally {
      loading = false;
    }
  }

  onMount(() => {
    void runScan();
  });

  function toggle(id: number) {
    if (selected.has(id)) selected.delete(id);
    else selected.add(id);
  }

  function toggleAllVisible() {
    if (allVisibleSelected) {
      for (const item of visible) selected.delete(item.id);
    } else {
      for (const item of visible) selected.add(item.id);
    }
  }

  function requestTrash() {
    if (busy || pending || selectedRows.length === 0) return;
    pending = selectedRows;
  }

  function cancelTrash() {
    if (busy) return;
    pending = null;
  }

  function failureText(failures: { name: string; error: string | null }[]): string {
    const first = failures[0];
    if (!first) return "Nothing was moved.";
    const detail = first.error ?? "unknown error";
    const label = first.name ? `“${first.name}”` : "The item";
    if (failures.length === 1) return `${label} could not be moved to the Trash: ${detail}`;
    return `${failures.length} items could not be moved to the Trash. ${label}: ${detail}`;
  }

  async function confirmTrash() {
    const current = scan;
    const items = pending;
    if (!current || !items || busy) return;
    busy = true;
    try {
      const report = await api.trashJunkItems(
        current.scanId,
        items.map((item) => item.id),
      );
      if (scan?.scanId === current.scanId) {
        scan = {
          scanId: report.scanId,
          candidates: report.candidates,
          unreadableDirs: report.unreadableDirs,
        };
      }
      const failures = report.results.filter((result) => !result.ok);
      if (failures.length === 0) {
        onToast(
          "ok",
          report.trashed === 1
            ? "Moved 1 item to the Trash."
            : `Moved ${formatCount(report.trashed)} items to the Trash.`,
        );
      } else if (report.trashed === 0) {
        onToast("err", failureText(failures));
      } else {
        onToast(
          "err",
          `Moved ${formatCount(report.trashed)} to the Trash, but ${formatCount(failures.length)} failed. ${failureText(failures)}`,
        );
      }
      pending = null;
      selected.clear();
    } catch (err) {
      onToast("err", errorMessage(err));
    } finally {
      busy = false;
    }
  }

  async function reveal(item: JunkCandidate) {
    const current = scan;
    if (!current) return;
    try {
      await api.revealJunkItem(current.scanId, item.id);
    } catch (err) {
      onToast("err", errorMessage(err));
    }
  }

  function revealSelected() {
    const row = selectedRows[0];
    if (selectedRows.length === 1 && row) void reveal(row);
  }

  function shortPath(path: string): string {
    const marker = "/Library/";
    const index = path.indexOf(marker);
    return index >= 0 ? `~/Library/${path.slice(index + marker.length)}` : path;
  }

  function itemIcon(item: JunkCandidate): string {
    return item.isDir ? "folder" : "file";
  }
</script>

<div class="junk">
  <header class="junk-head">
    <div class="head-text">
      <h1>App Junk</h1>
      <p>Caches, logs and leftovers in ~/Library</p>
    </div>
    <button
      type="button"
      class="btn small"
      onclick={() => void runScan()}
      disabled={loading || busy}
      title="Scan ~/Library again"
    >
      <Icon name="refresh" size={13} />
      Rescan
    </button>
  </header>

  {#if loading}
    <div class="state">
      <span class="spinner" aria-hidden="true"></span>
      <p class="state-title">Scanning ~/Library…</p>
      <p class="state-text">Looking for app caches, logs and leftovers of removed apps.</p>
    </div>
  {:else if error}
    <div class="state">
      <span class="state-icon warn"><Icon name="alert" size={26} /></span>
      <p class="state-title">Could not scan ~/Library</p>
      <p class="state-text">{error}</p>
      <button type="button" class="btn small" onclick={() => void runScan()}>
        <Icon name="refresh" size={12} /> Try again
      </button>
    </div>
  {:else if scan}
    {#if scan.unreadableDirs > 0}
      <div class="notice" role="status">
        <span class="notice-icon"><Icon name="lock" size={15} /></span>
        <div class="notice-text">
          <strong>
            {formatCount(scan.unreadableDirs)}
            {scan.unreadableDirs === 1 ? "folder couldn't be read" : "folders couldn't be read"}, so
            these totals may be incomplete.
          </strong>
          <span>Allow access when macOS asks, then rescan.</span>
        </div>
      </div>
    {/if}

    {#if candidates.length === 0}
      <div class="state">
        <span class="state-icon ok"><Icon name="check" size={26} /></span>
        <p class="state-title">No app junk found</p>
        <p class="state-text">
          ~/Library doesn't contain caches, logs or removed-app leftovers matched to apps right
          now.
        </p>
      </div>
    {:else}
      <div class="stats">
        <div class="stat">
          <span class="stat-label">Reclaimable</span>
          <span class="stat-value mono">{formatBytes(totalSize)}</span>
          <span class="stat-hint"
            >{formatCount(candidates.length)}
            {candidates.length === 1 ? "item" : "items"}</span
          >
        </div>
        <div class="stat">
          <span class="stat-label">Removed apps</span>
          <span class="stat-value mono">{formatBytes(orphanSize)}</span>
          <span class="stat-hint"
            >{formatCount(orphanCount)}
            {orphanCount === 1 ? "leftover" : "leftovers"}</span
          >
        </div>
        <div class="stat">
          <span class="stat-label">Installed apps</span>
          <span class="stat-value mono">{formatCount(installedCount)}</span>
          <span class="stat-hint">caches and logs still in use</span>
        </div>
      </div>

      <div class="toolbar">
        <div class="filters" role="group" aria-label="Filter junk">
          <button
            type="button"
            class={["chip", filter === "all" ? "active" : ""]}
            onclick={() => (filter = "all")}
          >
            All <span class="count">{formatCount(candidates.length)}</span>
          </button>
          <button
            type="button"
            class={["chip", filter === "installed" ? "active" : ""]}
            onclick={() => (filter = "installed")}
          >
            Installed <span class="count">{formatCount(installedCount)}</span>
          </button>
          <button
            type="button"
            class={["chip", filter === "orphan" ? "active" : ""]}
            onclick={() => (filter = "orphan")}
          >
            Removed apps <span class="count">{formatCount(orphanCount)}</span>
          </button>
        </div>
        <button
          type="button"
          class="btn ghost small"
          onclick={toggleAllVisible}
          disabled={visible.length === 0}
        >
          {allVisibleSelected ? "Deselect all" : "Select all"}
        </button>
      </div>

      <div class="list-wrap">
        <div class="thead">
          <span class="th">Name</span>
          <span class="th">App</span>
          <span class="th">Kind</span>
          <span class="th size-th">On disk</span>
        </div>
        <div class="tbody">
          {#if visible.length === 0}
            <div class="empty-filter">No items match this filter.</div>
          {:else}
            {#each visible as item (item.id)}
              <button
                type="button"
                class={["row", selected.has(item.id) ? "selected" : ""]}
                aria-pressed={selected.has(item.id)}
                title={`${shortPath(item.path)}\n${formatBytes(item.size)} on disk · ${formatBytes(item.apparent)} apparent`}
                onclick={() => toggle(item.id)}
              >
                <span class="cell name-cell">
                  <span class={["check", selected.has(item.id) ? "on" : ""]} aria-hidden="true">
                    {#if selected.has(item.id)}<Icon name="check" size={10} strokeWidth={3} />{/if}
                  </span>
                  <span class={["kind-icon", item.isDir ? "folder" : ""]}>
                    <Icon name={itemIcon(item)} size={16} />
                  </span>
                  <span class="name-group">
                    <span class="name-line">
                      <span class="name-text">{item.name}</span>
                      {#if item.orphan}
                        <span class="badge orphan">Removed app</span>
                      {/if}
                    </span>
                    <span class="path-text">{shortPath(item.path)}</span>
                  </span>
                </span>
                <span class="cell app-cell" title={item.bundleId ?? item.appName}>{item.appName}</span>
                <span class="cell kind-cell"><span class="kind-chip">{item.kind}</span></span>
                <span class="cell size-cell">
                  {#if maxSize > 0 && item.size > 0}
                    <span
                      class="bar"
                      style={`width:${Math.max(2, (item.size / maxSize) * 100)}%`}
                      aria-hidden="true"
                    ></span>
                  {/if}
                  <span class="num">{formatBytes(item.size)}</span>
                </span>
              </button>
            {/each}
          {/if}
        </div>
      </div>

      {#if selectedRows.length > 0}
        <footer class="selection">
          <div class="sel-info">
            <strong>
              {formatCount(selectedRows.length)}
              {selectedRows.length === 1 ? "item" : "items"} selected
            </strong>
            <span class="sel-size mono">{formatBytes(selectedSize)} on disk</span>
          </div>
          <div class="sel-actions">
            {#if selectedRows.length === 1}
              <button type="button" class="btn small" onclick={revealSelected} title="Reveal in Finder">
                <Icon name="reveal" size={13} /> Reveal
              </button>
            {/if}
            <button
              type="button"
              class="btn small danger-outline"
              onclick={requestTrash}
              disabled={busy}
            >
              <Icon name="trash" size={13} /> Move to Trash
            </button>
            <button
              type="button"
              class="btn ghost small"
              onclick={() => selected.clear()}
              title="Clear selection"
              aria-label="Clear selection"
            >
              <Icon name="x" size={13} />
            </button>
          </div>
        </footer>
      {/if}
    {/if}
  {/if}
</div>

{#if pending}
  <ConfirmTrashDialog
    items={dialogItems}
    {busy}
    onCancel={cancelTrash}
    onConfirm={() => void confirmTrash()}
  />
{/if}

<style>
  .junk {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    background: var(--bg-elevated);
  }

  .junk-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 12px 14px;
    border-bottom: 1px solid var(--border);
    flex: none;
  }

  .head-text h1 {
    margin: 0;
    font-size: 15px;
    font-weight: 650;
    letter-spacing: -0.01em;
  }

  .head-text p {
    margin: 2px 0 0;
    font-size: 11.5px;
    color: var(--text-tertiary);
  }

  .stats {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 8px;
    padding: 12px 14px 8px;
    flex: none;
  }

  .stat {
    display: flex;
    flex-direction: column;
    gap: 1px;
    padding: 9px 12px;
    border-radius: 11px;
    border: 1px solid var(--border);
    background: color-mix(in srgb, var(--bg-elevated) 55%, var(--bg) 45%);
    min-width: 0;
  }

  .stat-label {
    font-size: 10.5px;
    font-weight: 600;
    letter-spacing: 0.05em;
    text-transform: uppercase;
    color: var(--text-tertiary);
  }

  .stat-value {
    font-size: 17px;
    font-weight: 650;
    letter-spacing: -0.01em;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .stat-hint {
    font-size: 11px;
    color: var(--text-tertiary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .notice {
    display: flex;
    align-items: center;
    gap: 10px;
    margin: 4px 14px 8px;
    padding: 8px 12px;
    border-radius: 10px;
    background: var(--warning-bg);
    border: 1px solid var(--warning-border);
    flex: none;
  }

  .notice-icon {
    display: grid;
    place-items: center;
    flex: none;
    color: var(--warning);
  }

  .notice-text {
    display: flex;
    flex-direction: column;
    gap: 1px;
    min-width: 0;
    font-size: 12px;
    line-height: 1.4;
    color: var(--text-secondary);
  }

  .notice-text strong {
    font-weight: 600;
    color: var(--text);
  }

  .toolbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 4px 14px 8px;
    flex: none;
  }

  .filters {
    display: inline-flex;
    gap: 2px;
    padding: 2px;
    border-radius: 8px;
    background: var(--bg-sunken);
    border: 1px solid var(--border);
  }

  .chip {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 24px;
    padding: 0 9px;
    border: 0;
    border-radius: 6px;
    background: transparent;
    color: var(--text-secondary);
    font-size: 12px;
    font-weight: 500;
    white-space: nowrap;
    cursor: default;
  }

  .chip:hover {
    color: var(--text);
  }

  .chip.active {
    background: var(--bg-elevated);
    color: var(--text);
    box-shadow: 0 1px 2px rgba(0, 0, 0, 0.12);
  }

  .count {
    font-size: 10.5px;
    color: var(--text-tertiary);
    font-variant-numeric: tabular-nums;
  }

  .list-wrap {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    border-top: 1px solid var(--border);
  }

  .thead,
  .row {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 140px 112px 120px;
    align-items: center;
    column-gap: 8px;
    padding: 0 14px;
  }

  .thead {
    flex: none;
    height: 27px;
    background: color-mix(in srgb, var(--bg-elevated) 88%, var(--bg) 12%);
    border-bottom: 1px solid var(--border);
  }

  .th {
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.02em;
    color: var(--text-tertiary);
    white-space: nowrap;
    min-width: 0;
  }

  .size-th {
    text-align: right;
  }

  .tbody {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    overflow-x: hidden;
  }

  .row {
    width: 100%;
    padding-top: 6px;
    padding-bottom: 6px;
    border: 0;
    background: transparent;
    color: var(--text);
    text-align: left;
    cursor: default;
  }

  .row:hover {
    background: var(--hover);
  }

  .row.selected,
  .row.selected:hover {
    background: var(--selection);
  }

  .cell {
    display: flex;
    align-items: center;
    min-width: 0;
    font-size: 12.5px;
  }

  .name-cell {
    gap: 7px;
  }

  .check {
    display: grid;
    place-items: center;
    flex: none;
    width: 16px;
    height: 16px;
    border-radius: 4px;
    border: 1px solid var(--border-strong);
    background: var(--bg-elevated);
    color: #fff;
  }

  .check.on {
    background: var(--accent);
    border-color: transparent;
  }

  .kind-icon {
    display: grid;
    place-items: center;
    flex: none;
    width: 20px;
    height: 20px;
    color: var(--icon-file);
  }

  .kind-icon.folder {
    color: var(--icon-folder);
  }

  .name-group {
    display: flex;
    flex-direction: column;
    gap: 1px;
    min-width: 0;
    flex: 1;
  }

  .name-line {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }

  .name-text {
    font-weight: 500;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    min-width: 0;
  }

  .path-text {
    font-family: var(--mono);
    font-size: 10.5px;
    color: var(--text-tertiary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    min-width: 0;
  }

  .badge {
    display: inline-flex;
    align-items: center;
    flex: none;
    height: 17px;
    padding: 0 5px;
    border-radius: 5px;
    font-size: 10.5px;
    font-weight: 500;
    white-space: nowrap;
  }

  .badge.orphan {
    color: var(--warning);
    background: var(--warning-bg);
  }

  .app-cell {
    font-size: 12px;
    color: var(--text-secondary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .kind-chip {
    display: inline-block;
    max-width: 100%;
    padding: 1px 6px;
    border-radius: 5px;
    background: var(--hover);
    color: var(--text-secondary);
    font-size: 10.5px;
    font-weight: 500;
    text-transform: capitalize;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .size-cell {
    position: relative;
    justify-content: flex-end;
    padding: 0 6px;
    margin: 0 -6px;
    border-radius: 5px;
    overflow: hidden;
  }

  .bar {
    position: absolute;
    right: 0;
    top: 3px;
    bottom: 3px;
    border-radius: 4px;
    background: var(--bar);
    pointer-events: none;
    max-width: 100%;
  }

  .row.selected .bar {
    background: var(--selection-strong);
  }

  .num {
    position: relative;
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
    font-size: 12px;
  }

  .empty-filter {
    padding: 36px 20px;
    text-align: center;
    font-size: 12.5px;
    color: var(--text-secondary);
  }

  .selection {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 8px 14px;
    border-top: 1px solid var(--border);
    background: var(--bg-elevated);
    flex: none;
  }

  .sel-info {
    display: flex;
    align-items: baseline;
    gap: 8px;
    min-width: 0;
  }

  .sel-info strong {
    font-size: 12.5px;
    font-weight: 600;
    white-space: nowrap;
  }

  .sel-size {
    font-size: 11.5px;
    color: var(--text-secondary);
    white-space: nowrap;
  }

  .sel-actions {
    display: flex;
    align-items: center;
    gap: 6px;
    flex: none;
  }

  .danger-outline {
    color: var(--danger);
    border-color: var(--danger-border);
  }

  .danger-outline:hover:not(:disabled) {
    background: var(--danger-soft);
  }

  .state {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 8px;
    padding: 64px 32px;
    text-align: center;
    color: var(--text-secondary);
    flex: 1;
  }

  .state-icon {
    display: grid;
    place-items: center;
    width: 52px;
    height: 52px;
    border-radius: 14px;
    background: var(--hover);
    color: var(--text-tertiary);
    margin-bottom: 4px;
  }

  .state-icon.warn {
    color: var(--warning);
    background: var(--warning-bg);
  }

  .state-icon.ok {
    color: var(--success);
    background: var(--bg-sunken);
  }

  .state-title {
    margin: 0;
    font-size: 14px;
    font-weight: 600;
    color: var(--text);
  }

  .state-text {
    margin: 0 0 6px;
    max-width: 440px;
    font-size: 12.5px;
    line-height: 1.5;
    color: var(--text-secondary);
  }

  .spinner {
    width: 18px;
    height: 18px;
    border-radius: 50%;
    border: 2px solid var(--border);
    border-top-color: var(--accent);
    animation: spin 0.8s linear infinite;
  }

  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .spinner {
      animation-duration: 2.4s;
    }
  }
</style>
