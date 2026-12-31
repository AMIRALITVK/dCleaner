<script lang="ts">
  import Icon from "./Icon.svelte";
  import { formatBytes, formatCount, formatDuration } from "../format";
  import type { ScanSummary } from "../types";

  interface Props {
    summary: ScanSummary | null;
    onRescan: () => void;
  }

  let { summary, onRescan }: Props = $props();
</script>

{#if summary}
  <footer class="status" aria-label="Scan totals">
    <div class="left">
      <span class="stat" title="Total allocated blocks of everything scanned">
        <span class="label">On disk</span>
        <span class="value mono">{formatBytes(summary.totalSize)}</span>
      </span>
      <span class="sep" aria-hidden="true"></span>
      <span class="stat" title="Sum of file lengths, before block rounding">
        <span class="label">Apparent</span>
        <span class="value mono">{formatBytes(summary.totalApparent)}</span>
      </span>
      <span class="sep" aria-hidden="true"></span>
      <span class="stat" title="Non-directory entries and folders below the scan root">
        <span class="label">Items</span>
        <span class="value mono">{formatCount(summary.files)} files · {formatCount(summary.dirs)} folders</span>
      </span>
      <span class="sep" aria-hidden="true"></span>
      <span class="stat">
        <span class="label">Scanned in</span>
        <span class="value mono">{formatDuration(summary.elapsedMs)}</span>
      </span>
      {#if summary.cloudOnly > 0}
        <span class="sep" aria-hidden="true"></span>
        <span class="stat warn" title="iCloud items that are not downloaded. They were never opened or listed.">
          <Icon name="cloud" size={12} />
          <span class="value mono">{formatCount(summary.cloudOnly)} cloud only</span>
        </span>
      {/if}
      {#if summary.hardlinkDups > 0}
        <span class="sep" aria-hidden="true"></span>
        <span class="stat" title="Hard links share blocks with another file that was already counted">
          <Icon name="link" size={12} />
          <span class="value mono">{formatCount(summary.hardlinkDups)} hard links not recounted</span>
        </span>
      {/if}
      {#if summary.unreadableDirs > 0}
        <span class="sep" aria-hidden="true"></span>
        <button type="button" class="stat warn as-button" onclick={onRescan} title="Rescan to pick up new folder permissions">
          <Icon name="lock" size={12} />
          <span class="value mono">
            {formatCount(summary.unreadableDirs)}
            {summary.unreadableDirs === 1 ? "folder" : "folders"} unreadable
          </span>
        </button>
      {/if}
    </div>
    <div class="right" title="APFS clones share blocks between files, but each file reports those blocks. Totals can therefore exceed real disk usage.">
      <Icon name="info" size={12} />
      <span>APFS clones share blocks, so totals can exceed real disk usage.</span>
    </div>
  </footer>
{/if}

<style>
  .status {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 14px;
    height: 28px;
    padding: 0 14px;
    flex: none;
    background: color-mix(in srgb, var(--bg-elevated) 70%, var(--bg) 30%);
    border-top: 1px solid var(--border);
    font-size: 11px;
    color: var(--text-secondary);
    overflow: hidden;
    white-space: nowrap;
  }

  .left {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    overflow: hidden;
  }

  .stat {
    display: inline-flex;
    align-items: baseline;
    gap: 4px;
    min-width: 0;
    flex: none;
  }

  .stat.warn {
    color: var(--warning);
  }

  .as-button {
    border: 0;
    padding: 0;
    background: transparent;
    cursor: default;
    font-size: 11px;
    height: 20px;
    align-items: center;
  }

  .as-button:hover .value {
    text-decoration: underline;
  }

  .label {
    color: var(--text-tertiary);
  }

  .value {
    color: var(--text);
    font-weight: 500;
  }

  .warn .value {
    color: var(--warning);
  }

  .sep {
    width: 1px;
    height: 11px;
    background: var(--border);
    flex: none;
  }

  .right {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    flex: 0 1 auto;
    min-width: 0;
    color: var(--text-tertiary);
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .right :global(svg) {
    flex: none;
  }

  @media (max-width: 1120px) {
    .right {
      display: none;
    }
  }
</style>
