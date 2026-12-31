<script lang="ts">
  import Icon from "./Icon.svelte";
  import { formatBytes, formatCount, kindLabel } from "../format";
  import type { ChildRow } from "../types";

  interface Props {
    selectedRows: ChildRow[];
    onReveal: () => void;
    onTrash: () => void;
    onOpen: () => void;
    onClear: () => void;
    busy: boolean;
  }

  let { selectedRows, onReveal, onTrash, onOpen, onClear, busy }: Props = $props();

  const single = $derived(selectedRows.length === 1 ? selectedRows[0] : null);
  const totalSize = $derived(selectedRows.reduce((sum, row) => sum + row.size, 0));
  const folderCount = $derived(selectedRows.filter((row) => row.kind === "dir").length);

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
</script>

{#if selectedRows.length > 0}
  <section class="details" aria-label="Selection">
    {#if single}
      <span class="kind-icon kind-{single.kind}"><Icon name={kindIcon(single.kind)} size={20} /></span>
      <div class="info">
        <div class="title-line">
          <span class="name" title={single.name}>{single.name}</span>
          <span class="kind">{kindLabel(single.kind)}</span>
          {#if single.cloudOnly}
            <span class="badge cloud"><Icon name="cloud" size={10} /> Cloud only</span>
          {/if}
          {#if single.unreadable}
            <span class="badge warn"><Icon name="warning" size={10} /> Couldn't read</span>
          {/if}
          {#if single.hardlinkDup}
            <span class="badge muted">Hard link · not recounted</span>
          {/if}
        </div>
        <div class="meta">
          <span><strong class="mono">{formatBytes(single.size)}</strong> on disk</span>
          <span class="dot">·</span>
          <span class="mono">{formatBytes(single.apparent)}</span>
          <span>apparent</span>
          {#if single.kind === "dir"}
            <span class="dot">·</span>
            <span>{formatCount(single.files)} files, {formatCount(single.dirs)} folders</span>
          {/if}
        </div>
      </div>
    {:else}
      <div class="info">
        <div class="title-line">
          <span class="name">{formatCount(selectedRows.length)} items selected</span>
        </div>
        <div class="meta">
          <span><strong class="mono">{formatBytes(totalSize)}</strong> on disk</span>
          {#if folderCount > 0}
            <span class="dot">·</span>
            <span>{folderCount === 1 ? "1 folder" : `${folderCount} folders`} (including contents)</span>
          {/if}
        </div>
      </div>
    {/if}

    <div class="actions">
      {#if single && single.kind === "dir"}
        <button type="button" class="btn small" onclick={onOpen} title="Open folder (Return)">
          <Icon name="open" size={13} /> Open
        </button>
      {/if}
      <button type="button" class="btn small" onclick={onReveal} title="Reveal in Finder (⇧⌘R)">
        <Icon name="reveal" size={13} /> Reveal
      </button>
      <button
        type="button"
        class="btn small danger-outline"
        onclick={onTrash}
        disabled={busy}
        title="Move to Trash (⌘⌫)"
      >
        <Icon name="trash" size={13} /> Move to Trash
      </button>
      <button type="button" class="btn ghost small" onclick={onClear} title="Clear selection (Esc)">
        <Icon name="x" size={13} />
      </button>
    </div>
  </section>
{/if}

<style>
  .details {
    display: flex;
    align-items: center;
    gap: 11px;
    padding: 8px 14px;
    min-height: 54px;
    background: var(--bg-elevated);
    border-top: 1px solid var(--border);
  }

  .kind-icon {
    display: grid;
    place-items: center;
    flex: none;
    width: 34px;
    height: 34px;
    border-radius: 9px;
    background: var(--bg-sunken);
  }

  .kind-dir {
    color: var(--icon-folder);
  }

  .kind-file,
  .kind-other {
    color: var(--icon-file);
  }

  .kind-symlink {
    color: var(--icon-link);
  }

  .info {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .title-line {
    display: flex;
    align-items: center;
    gap: 7px;
    min-width: 0;
  }

  .name {
    font-size: 13px;
    font-weight: 600;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    min-width: 0;
  }

  .kind {
    flex: none;
    font-size: 11.5px;
    color: var(--text-tertiary);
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

  .meta {
    display: flex;
    align-items: baseline;
    flex-wrap: wrap;
    column-gap: 5px;
    row-gap: 1px;
    font-size: 11.5px;
    color: var(--text-secondary);
    min-width: 0;
  }

  .meta strong {
    color: var(--text);
    font-weight: 600;
  }

  .dot {
    color: var(--text-tertiary);
  }

  .actions {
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
</style>
