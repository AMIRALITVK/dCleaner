<script lang="ts">
  import type { SvelteSet } from "svelte/reactivity";
  import Icon from "./Icon.svelte";
  import { formatBytes, formatCount, formatPercent } from "../format";
  import type { ChildRow, FolderInfo, SortKey } from "../types";

  interface Props {
    rows: ChildRow[];
    total: number;
    loading: boolean;
    loadingMore: boolean;
    sort: SortKey;
    selected: SvelteSet<number>;
    folder: FolderInfo | null;
    folderId: number;
    onSort: (column: "size" | "apparent" | "name") => void;
    onRowClick: (row: ChildRow, index: number, event: MouseEvent) => void;
    onRowOpen: (row: ChildRow) => void;
    onRowContext: (row: ChildRow, index: number, event: MouseEvent) => void;
    onLoadMore: () => void;
    onScrollNearEnd: () => void;
    onRescan: () => void;
  }

  let {
    rows,
    total,
    loading,
    loadingMore,
    sort,
    selected,
    folder,
    folderId,
    onSort,
    onRowClick,
    onRowOpen,
    onRowContext,
    onLoadMore,
    onScrollNearEnd,
    onRescan,
  }: Props = $props();

  let scroller = $state<HTMLDivElement | null>(null);

  // Jump back to the top when the folder or the ordering changes.
  $effect(() => {
    const _folder = folderId;
    const _sort = sort;
    void _folder;
    void _sort;
    if (scroller) scroller.scrollTop = 0;
  });

  const sizeSort: SortKey = $derived(sort === "sizeDesc" ? "sizeAsc" : "sizeDesc");
  const nameSort: SortKey = $derived(sort === "nameAsc" ? "nameDesc" : "nameAsc");
  const apparentActive = $derived(sort === "apparentDesc");

  function kindIcon(kind: ChildRow["kind"]): string {
    switch (kind) {
      case "dir":
        return "folder";
      case "symlink":
        return "link";
      case "file":
        return "file";
      default:
        return "other";
    }
  }

  function share(row: ChildRow): number {
    if (!folder || folder.size <= 0 || row.size <= 0) return 0;
    return Math.min(100, (row.size / folder.size) * 100);
  }

  function itemsLabel(row: ChildRow): string {
    if (row.kind !== "dir") return "—";
    const count = row.files + row.dirs;
    if (count === 0) return row.hasChildren ? "…" : "Empty";
    return `${formatCount(count)} ${count === 1 ? "item" : "items"}`;
  }

  function itemsTitle(row: ChildRow): string {
    if (row.kind !== "dir") return "";
    return `${formatCount(row.files)} files, ${formatCount(row.dirs)} folders`;
  }

  function rowTitle(row: ChildRow): string {
    const parts = [row.name];
    if (row.kind === "dir") {
      parts.push(`${formatCount(row.files)} files, ${formatCount(row.dirs)} folders`);
    }
    parts.push(`${formatBytes(row.size)} on disk`);
    parts.push(`${formatBytes(row.apparent)} apparent`);
    if (row.cloudOnly) parts.push("Cloud only (not downloaded)");
    if (row.unreadable) parts.push("Could not be read");
    if (row.hardlinkDup) parts.push("Hard link: blocks already counted under another name");
    return parts.join(" · ");
  }

  function handleScroll(event: Event) {
    const el = event.currentTarget as HTMLDivElement;
    if (el.scrollHeight - el.scrollTop - el.clientHeight < 240) {
      onScrollNearEnd();
    }
  }
</script>

<div class="table" bind:this={scroller} onscroll={handleScroll}>
  <div class="thead" role="presentation">
    <button
      type="button"
      class={["th", "name-th", sort === "nameAsc" || sort === "nameDesc" ? "active" : ""]}
      onclick={() => onSort("name")}
      title={`Sort by name (${nameSort === "nameAsc" ? "A to Z" : "Z to A"})`}
    >
      <span>Name</span>
      {#if sort === "nameAsc"}
        <Icon name="chevron-up" size={12} strokeWidth={2.2} />
      {:else if sort === "nameDesc"}
        <Icon name="chevron-down" size={12} strokeWidth={2.2} />
      {/if}
    </button>
    <button
      type="button"
      class={["th", "num-th", sort === "sizeDesc" || sort === "sizeAsc" ? "active" : ""]}
      onclick={() => onSort("size")}
      title={`Sort by disk usage (${sizeSort === "sizeAsc" ? "smallest first" : "largest first"})`}
    >
      <span>On disk</span>
      {#if sort === "sizeDesc"}
        <Icon name="chevron-down" size={12} strokeWidth={2.2} />
      {:else if sort === "sizeAsc"}
        <Icon name="chevron-up" size={12} strokeWidth={2.2} />
      {/if}
    </button>
    <button
      type="button"
      class={["th", "num-th", apparentActive ? "active" : ""]}
      onclick={() => onSort("apparent")}
      title="Sort by apparent size (largest first)"
    >
      <span>Apparent</span>
      {#if apparentActive}
        <Icon name="chevron-down" size={12} strokeWidth={2.2} />
      {/if}
    </button>
    <span class="th num-th static-th" title="Files and folders inside (recursive)">Items</span>
  </div>

  <div class="tbody">
    {#if loading && rows.length === 0}
      <div class="state">
        <span class="spinner" aria-hidden="true"></span>
        <p class="state-title">Loading folder…</p>
      </div>
    {:else if rows.length === 0}
      <div class="state">
        {#if folder?.cloudOnly}
          <span class="state-icon cloud"><Icon name="cloud" size={26} /></span>
          <p class="state-title">Stored only in iCloud</p>
          <p class="state-text">
            This folder's data is in iCloud and was not downloaded or listed, so its contents are
            not included in the totals.
          </p>
        {:else if folder && folder.kind !== "dir"}
          <span class="state-icon"><Icon name={folder.kind === "symlink" ? "link" : "file"} size={26} /></span>
          <p class="state-title">Nothing to list</p>
          <p class="state-text">
            This scan is a single {folder.kind === "symlink" ? "symbolic link" : "file"}. Its size is
            included in the totals and shown in the sidebar.
          </p>
        {:else if folder?.unreadable}
          <span class="state-icon warn"><Icon name="lock" size={26} /></span>
          <p class="state-title">This folder couldn't be read</p>
          <p class="state-text">
            macOS did not allow dCleaner to list its contents, so the totals here are incomplete.
            Allow dCleaner when macOS asks for this folder (or enable it in System Settings ›
            Privacy &amp; Security › Files and Folders), then rescan.
          </p>
          <button type="button" class="btn small" onclick={onRescan}>
            <Icon name="refresh" size={12} />
            Rescan
          </button>
        {:else}
          <span class="state-icon"><Icon name="folder" size={26} /></span>
          <p class="state-title">This folder is empty</p>
        {/if}
      </div>
    {:else}
      {#each rows as row, i (row.id)}
        <button
          type="button"
          class={["row", selected.has(row.id) ? "selected" : "", i % 2 === 1 ? "even" : ""]}
          data-row-id={row.id}
          title={rowTitle(row)}
          onclick={(event) => onRowClick(row, i, event)}
          ondblclick={() => onRowOpen(row)}
          oncontextmenu={(event) => onRowContext(row, i, event)}
        >
          <span class="cell name-cell">
            <span class="kind-icon kind-{row.kind}"><Icon name={kindIcon(row.kind)} size={16} /></span>
            <span class="name-text">{row.name}</span>
            {#if row.cloudOnly}
              <span class="badge cloud"><Icon name="cloud" size={10} /> Cloud only</span>
            {/if}
            {#if row.unreadable}
              <span class="badge warn"><Icon name="warning" size={10} /> Couldn't read</span>
            {/if}
            {#if row.hardlinkDup}
              <span class="badge muted">Hard link</span>
            {/if}
            {#if row.kind === "dir" && row.hasChildren}
              <span class="chevron" aria-hidden="true"><Icon name="chevron-right" size={12} /></span>
            {/if}
          </span>
          <span class="cell size-cell">
            {#if share(row) > 0}
              <span class="bar" style={`width:${share(row)}%`} aria-hidden="true"></span>
            {/if}
            <span class="num">{formatBytes(row.size)}</span>
          </span>
          <span class="cell num-cell">
            <span class="num muted">{formatBytes(row.apparent)}</span>
          </span>
          <span class="cell num-cell" title={itemsTitle(row)}>
            <span class="num muted">{itemsLabel(row)}</span>
          </span>
        </button>
      {/each}

      {#if rows.length < total}
        <div class="more">
          <button type="button" class="btn small" onclick={onLoadMore} disabled={loadingMore}>
            {#if loadingMore}
              <span class="spinner small" aria-hidden="true"></span>
              Loading…
            {:else}
              Load more
            {/if}
          </button>
          <span class="more-count mono">
            Showing {formatCount(rows.length)} of {formatCount(total)} · {formatPercent(rows.length, total)}
          </span>
        </div>
      {/if}
    {/if}
  </div>
</div>

<style>
  .table {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    overflow-x: hidden;
    background: var(--bg-elevated);
    border-top: 1px solid var(--border);
  }

  .thead,
  .row {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 128px 116px 108px;
    align-items: center;
    column-gap: 8px;
    padding: 0 14px;
  }

  .thead {
    position: sticky;
    top: 0;
    z-index: 2;
    height: 27px;
    background: color-mix(in srgb, var(--bg-elevated) 88%, var(--bg) 12%);
    backdrop-filter: blur(12px);
    -webkit-backdrop-filter: blur(12px);
    border-bottom: 1px solid var(--border);
  }

  .th {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    height: 100%;
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--text-tertiary);
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.02em;
    white-space: nowrap;
    cursor: default;
    min-width: 0;
  }

  button.th:hover {
    color: var(--text);
  }

  .th.active {
    color: var(--text);
  }

  .num-th {
    justify-content: flex-end;
    text-align: right;
  }

  .static-th {
    cursor: default;
  }

  .row {
    width: 100%;
    height: 29px;
    border: 0;
    background: transparent;
    text-align: left;
    color: var(--text);
    cursor: default;
    border-radius: 0;
  }

  .row.even {
    background: var(--row-alt);
  }

  .row:hover {
    background: var(--hover);
  }

  .row.selected,
  .row.selected:hover {
    background: var(--selection);
  }

  .row.selected:focus-visible {
    outline-offset: -2px;
  }

  .cell {
    display: flex;
    align-items: center;
    min-width: 0;
    height: 100%;
    font-size: 12.5px;
  }

  .name-cell {
    gap: 7px;
    overflow: hidden;
  }

  .kind-icon {
    display: grid;
    place-items: center;
    flex: none;
    width: 18px;
    height: 18px;
  }

  .kind-dir {
    color: var(--icon-folder);
  }

  .kind-file {
    color: var(--icon-file);
  }

  .kind-symlink {
    color: var(--icon-link);
  }

  .kind-other {
    color: var(--icon-file);
  }

  .name-text {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    min-width: 0;
    flex: 0 1 auto;
  }

  .row.selected .name-text {
    font-weight: 500;
  }

  .badge {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    flex: none;
    height: 17px;
    padding: 0 5px;
    border-radius: 5px;
    font-size: 10.5px;
    font-weight: 500;
    white-space: nowrap;
  }

  .badge.cloud {
    color: var(--accent);
    background: var(--accent-soft);
  }

  .badge.warn {
    color: var(--warning);
    background: var(--warning-bg);
  }

  .badge.muted {
    color: var(--text-tertiary);
    background: var(--hover);
  }

  .chevron {
    display: grid;
    place-items: center;
    flex: none;
    color: var(--text-tertiary);
    margin-left: auto;
    opacity: 0;
  }

  .row:hover .chevron,
  .row.selected .chevron {
    opacity: 1;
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
    top: 4px;
    bottom: 4px;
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
    font-size: 12.5px;
  }

  .num.muted {
    color: var(--text-secondary);
  }

  .num-cell {
    justify-content: flex-end;
    text-align: right;
    white-space: nowrap;
    overflow: hidden;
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

  .state-icon.cloud {
    color: var(--accent);
    background: var(--accent-soft);
  }

  .state-icon.warn {
    color: var(--warning);
    background: var(--warning-bg);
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

  .more {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 10px;
    padding: 14px;
  }

  .more-count {
    font-size: 11.5px;
    color: var(--text-tertiary);
  }

  .spinner {
    width: 18px;
    height: 18px;
    border-radius: 50%;
    border: 2px solid var(--border);
    border-top-color: var(--accent);
    animation: spin 0.8s linear infinite;
  }

  .spinner.small {
    width: 11px;
    height: 11px;
    border-width: 1.5px;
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
