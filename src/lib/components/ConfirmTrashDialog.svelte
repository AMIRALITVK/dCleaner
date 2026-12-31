<script lang="ts">
  import Icon from "./Icon.svelte";
  import { formatBytes, formatCount } from "../format";
  import type { TrashDialogItem } from "../types";

  interface Props {
    items: TrashDialogItem[];
    busy: boolean;
    onCancel: () => void;
    onConfirm: () => void;
  }

  let { items, busy, onCancel, onConfirm }: Props = $props();

  let cancelButton = $state<HTMLButtonElement | null>(null);

  const totalSize = $derived(items.reduce((sum, item) => sum + item.size, 0));
  const folderCount = $derived(items.filter((item) => item.kind === "dir").length);

  // Default to the safe choice: focus Cancel when the dialog opens.
  $effect(() => {
    if (cancelButton) cancelButton.focus();
  });

  function kindIcon(kind: TrashDialogItem["kind"]): string {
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

<div class="layer">
  <button
    type="button"
    class="backdrop"
    aria-label="Cancel"
    onclick={onCancel}
    disabled={busy}
  ></button>
  <div class="dialog" role="dialog" aria-modal="true" aria-labelledby="trash-title" aria-describedby="trash-desc">
    <div class="dialog-head">
      <span class="dialog-icon" aria-hidden="true"><Icon name="trash" size={20} /></span>
      <div>
        <h2 id="trash-title">Move to Trash?</h2>
        <p id="trash-desc" class="desc">
          {items.length === 1 ? "This item will be moved" : `These ${formatCount(items.length)} items will be moved`}
          to the Trash. You can put {items.length === 1 ? "it" : "them"} back from the Trash later.
        </p>
      </div>
    </div>

    <ul class="items">
      {#each items as item (item.id)}
        <li>
          <span class={["item-icon", item.kind === "dir" ? "folder" : ""]}><Icon name={kindIcon(item.kind)} size={15} /></span>
          <span class="item-name" title={item.name}>{item.name}</span>
          <span class="item-size mono">{formatBytes(item.size)}</span>
        </li>
      {/each}
    </ul>

    <div class="totals">
      <span>{items.length === 1 ? "1 item" : `${formatCount(items.length)} items`}{#if folderCount > 0} · {folderCount === 1 ? "1 folder" : `${folderCount} folders`} (including contents){/if}</span>
      <span class="mono total-size">{formatBytes(totalSize)}</span>
    </div>

    <p class="warning">
      <Icon name="info" size={13} />
      <span>
        Items macOS protects (such as system files) are not deleted and will be reported as errors.
        Nothing is removed permanently.
      </span>
    </p>

    <div class="actions">
      <button type="button" class="btn" bind:this={cancelButton} onclick={onCancel} disabled={busy}>
        Cancel
      </button>
      <button type="button" class="btn danger" onclick={onConfirm} disabled={busy}>
        {#if busy}
          <span class="spinner" aria-hidden="true"></span>
          Moving…
        {:else}
          <Icon name="trash" size={13} />
          Move to Trash
        {/if}
      </button>
    </div>
  </div>
</div>

<style>
  .layer {
    position: fixed;
    inset: 0;
    z-index: 50;
    display: grid;
    place-items: center;
    padding: 24px;
  }

  .backdrop {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    border: 0;
    padding: 0;
    background: rgba(0, 0, 0, 0.32);
    cursor: default;
  }

  .dialog {
    position: relative;
    width: min(480px, 100%);
    max-height: calc(100vh - 48px);
    display: flex;
    flex-direction: column;
    padding: 20px 20px 16px;
    border-radius: 14px;
    background: var(--bg-elevated);
    box-shadow: var(--shadow);
    overflow: hidden;
  }

  .dialog-head {
    display: flex;
    align-items: flex-start;
    gap: 12px;
  }

  .dialog-icon {
    display: grid;
    place-items: center;
    flex: none;
    width: 38px;
    height: 38px;
    border-radius: 10px;
    color: var(--danger);
    background: var(--danger-soft);
  }

  h2 {
    margin: 1px 0 3px;
    font-size: 15px;
    font-weight: 650;
    letter-spacing: -0.01em;
  }

  .desc {
    margin: 0;
    font-size: 12.5px;
    line-height: 1.45;
    color: var(--text-secondary);
  }

  .items {
    list-style: none;
    margin: 14px 0 0;
    padding: 4px 0;
    max-height: 190px;
    overflow-y: auto;
    border-radius: 9px;
    background: var(--bg-sunken);
    border: 1px solid var(--border);
  }

  .items li {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 4px 10px;
    min-width: 0;
  }

  .item-icon {
    display: grid;
    place-items: center;
    flex: none;
    width: 18px;
    height: 18px;
    color: var(--icon-file);
  }

  .item-icon.folder {
    color: var(--icon-folder);
  }

  .item-name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 12.5px;
  }

  .item-size {
    flex: none;
    font-size: 12px;
    color: var(--text-secondary);
  }

  .totals {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 12px;
    margin-top: 9px;
    padding: 0 2px;
    font-size: 12px;
    color: var(--text-secondary);
  }

  .total-size {
    font-size: 13px;
    font-weight: 600;
    color: var(--text);
    white-space: nowrap;
  }

  .warning {
    display: flex;
    align-items: flex-start;
    gap: 7px;
    margin: 12px 0 0;
    padding: 8px 10px;
    border-radius: 8px;
    background: var(--warning-bg);
    color: var(--warning);
    font-size: 11.5px;
    line-height: 1.45;
  }

  .warning :global(svg) {
    flex: none;
    margin-top: 1px;
  }

  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 16px;
  }

  .actions .btn {
    height: 30px;
    padding: 0 14px;
  }

  .spinner {
    width: 11px;
    height: 11px;
    border-radius: 50%;
    border: 1.5px solid rgba(255, 255, 255, 0.4);
    border-top-color: #fff;
    animation: spin 0.8s linear infinite;
  }

  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
</style>
