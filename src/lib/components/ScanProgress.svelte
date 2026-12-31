<script lang="ts">
  import Icon from "./Icon.svelte";
  import { formatBytes, formatCount, formatDuration } from "../format";
  import type { ScanProgress } from "../types";

  interface Props {
    progress: ScanProgress | null;
    scanId: string | null;
    rootLabel: string;
    onCancel: () => void;
  }

  let { progress, scanId, rootLabel, onCancel }: Props = $props();
</script>

<div class="scanning">
  <div class="card">
    <div class="ring" aria-hidden="true"></div>
    <h1 class="title">Scanning <span class="path">{rootLabel}</span></h1>
    <p class="subtitle">Measuring allocated blocks for every folder and file…</p>

    <div class="big-number mono">{formatBytes(progress?.bytes ?? 0)}</div>
    <div class="big-label">found so far</div>

    <dl class="grid">
      <div>
        <dt>Folders</dt>
        <dd class="mono">{formatCount(progress?.dirs ?? 0)}</dd>
      </div>
      <div>
        <dt>Files</dt>
        <dd class="mono">{formatCount(progress?.files ?? 0)}</dd>
      </div>
      <div>
        <dt>Elapsed</dt>
        <dd class="mono">{formatDuration(progress?.elapsedMs ?? 0)}</dd>
      </div>
      <div>
        <dt>Unreadable</dt>
        <dd class={["mono", (progress?.unreadableDirs ?? 0) > 0 ? "warn" : ""]}>
          {formatCount(progress?.unreadableDirs ?? 0)}
        </dd>
      </div>
      <div>
        <dt>Cloud only</dt>
        <dd class="mono">{formatCount(progress?.cloudOnly ?? 0)}</dd>
      </div>
    </dl>

    <button type="button" class="btn cancel" onclick={onCancel} disabled={!scanId}>
      <Icon name="stop" size={13} />
      Cancel scan
    </button>

    <p class="note">
      Only directory entries and metadata are read. iCloud items that are not downloaded are never
      opened or listed, so scanning does not trigger downloads.
    </p>
  </div>
</div>

<style>
  .scanning {
    flex: 1;
    min-height: 0;
    display: grid;
    place-items: center;
    padding: 24px;
    overflow: auto;
  }

  .card {
    display: flex;
    flex-direction: column;
    align-items: center;
    width: min(520px, 100%);
    padding: 34px 34px 26px;
    border-radius: 16px;
    background: var(--bg-elevated);
    border: 1px solid var(--border);
    box-shadow: 0 8px 30px rgba(0, 0, 0, 0.08);
    text-align: center;
  }

  .ring {
    width: 42px;
    height: 42px;
    border-radius: 50%;
    border: 3px solid var(--border);
    border-top-color: var(--accent);
    animation: spin 0.9s linear infinite;
    margin-bottom: 16px;
  }

  .title {
    margin: 0;
    font-size: 17px;
    font-weight: 650;
    letter-spacing: -0.01em;
    line-height: 1.35;
    max-width: 100%;
    overflow-wrap: anywhere;
  }

  .path {
    color: var(--accent);
    font-weight: 600;
  }

  .subtitle {
    margin: 6px 0 20px;
    font-size: 12.5px;
    color: var(--text-secondary);
  }

  .big-number {
    font-size: 34px;
    font-weight: 600;
    letter-spacing: -0.02em;
    line-height: 1.1;
  }

  .big-label {
    margin-top: 3px;
    font-size: 11.5px;
    color: var(--text-tertiary);
    text-transform: uppercase;
    letter-spacing: 0.06em;
  }

  .grid {
    display: grid;
    grid-template-columns: repeat(5, minmax(0, 1fr));
    gap: 8px;
    width: 100%;
    margin: 22px 0 22px;
    padding: 12px 10px;
    border-radius: 10px;
    background: var(--bg-sunken);
  }

  .grid > div {
    display: flex;
    flex-direction: column;
    gap: 3px;
    min-width: 0;
  }

  .grid dt {
    font-size: 10.5px;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--text-tertiary);
  }

  .grid dd {
    margin: 0;
    font-size: 13px;
    font-weight: 600;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .grid dd.warn {
    color: var(--warning);
  }

  .cancel {
    height: 30px;
    padding: 0 16px;
  }

  .note {
    margin: 20px 0 0;
    font-size: 11.5px;
    line-height: 1.5;
    color: var(--text-tertiary);
    max-width: 400px;
  }

  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .ring {
      animation-duration: 2.6s;
    }
  }
</style>
