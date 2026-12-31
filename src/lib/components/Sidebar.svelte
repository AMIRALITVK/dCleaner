<script lang="ts">
  import Icon from "./Icon.svelte";
  import { formatBytes, formatCount, formatDuration } from "../format";
  import type { ScanProgress, ScanSummary, Source } from "../types";

  interface Props {
    sources: Source[];
    activeSourceId: string | null;
    phase: "idle" | "scanning" | "ready";
    scanId: string | null;
    progress: ScanProgress | null;
    summary: ScanSummary | null;
    scanRootLabel: string | null;
    junkActive?: boolean;
    oneFilesystem?: boolean;
    customPath?: string;
    onScan: (path: string, sourceId: string | null) => void;
    onCancel: () => void;
    onJunkCleanup: () => void;
  }

  let {
    sources,
    activeSourceId,
    phase,
    scanId,
    progress,
    summary,
    scanRootLabel,
    junkActive = false,
    oneFilesystem = $bindable(true),
    customPath = $bindable(""),
    onScan,
    onCancel,
    onJunkCleanup,
  }: Props = $props();

  let customInput = $state<HTMLInputElement | null>(null);

  function submitCustom(event: SubmitEvent) {
    event.preventDefault();
    const value = customPath.trim();
    if (value.length === 0) {
      customInput?.focus();
      return;
    }
    onScan(value, null);
  }
</script>

<aside class="sidebar">
  <header class="brand">
    <div class="brand-mark" aria-hidden="true">
      <Icon name="scan" size={17} strokeWidth={2} />
    </div>
    <div class="brand-text">
      <span class="brand-name">dCleaner</span>
      <span class="brand-sub">Disk usage analyzer</span>
    </div>
  </header>

  <div class="sidebar-scroll">
    <section class="section">
      <h2 class="section-title">Locations</h2>
      <ul class="source-list">
        {#each sources as source (source.id)}
          <li>
            <button
              type="button"
              class={["source", activeSourceId === source.id ? "active" : ""]}
              title={`Scan ${source.path}`}
              onclick={() => onScan(source.path, source.id)}
            >
              <span class="source-icon"><Icon name={source.icon} size={16} /></span>
              <span class="source-text">
                <span class="source-label">{source.label}</span>
                <span class="source-hint">{source.hint}</span>
              </span>
            </button>
          </li>
        {/each}
      </ul>
    </section>

    <section class="section">
      <h2 class="section-title">Custom path</h2>
      <form class="custom-form" onsubmit={submitCustom}>
        <input
          bind:this={customInput}
          class="path-input"
          type="text"
          bind:value={customPath}
          placeholder="~/Pictures or /Volumes/…"
          spellcheck="false"
          autocomplete="off"
          autocapitalize="off"
          aria-label="Folder path to scan"
        />
        <button type="submit" class="btn primary small scan-btn" disabled={customPath.trim().length === 0}>
          Scan
        </button>
      </form>
      <p class="field-hint">Or drag a folder from Finder onto this window.</p>
    </section>

    <section class="section">
      <h2 class="section-title">Options</h2>
      <label class="option">
        <input type="checkbox" bind:checked={oneFilesystem} />
        <span class="option-text">
          <span class="option-label">One filesystem</span>
          <span class="option-hint">
            Stay on the scanned volume. When scanning Macintosh HD, the system and Data volumes are
            treated as one, so your home folder is included and other mounted volumes are skipped.
          </span>
        </span>
      </label>
    </section>

    <section class="section">
      <h2 class="section-title">Cleanup</h2>
      <ul class="source-list">
        <li>
          <button
            type="button"
            class={["source", junkActive ? "active" : ""]}
            title="Find app caches, logs and removed-app leftovers in ~/Library"
            onclick={onJunkCleanup}
          >
            <span class="source-icon"><Icon name="trash" size={16} /></span>
            <span class="source-text">
              <span class="source-label">App Junk</span>
              <span class="source-hint">Caches, logs &amp; leftovers</span>
            </span>
          </button>
        </li>
      </ul>
    </section>
  </div>

  <footer class="sidebar-footer">
    {#if phase === "scanning"}
      <div class="scan-card" aria-live="polite">
        <div class="scan-head">
          <span class="spinner" aria-hidden="true"></span>
          <span class="scan-title">Scanning…</span>
        </div>
        <p class="scan-path" title={scanRootLabel ?? ""}>{scanRootLabel ?? ""}</p>
        <dl class="stats">
          <div><dt>Found</dt><dd class="mono">{formatBytes(progress?.bytes ?? 0)}</dd></div>
          <div><dt>Folders</dt><dd class="mono">{formatCount(progress?.dirs ?? 0)}</dd></div>
          <div><dt>Files</dt><dd class="mono">{formatCount(progress?.files ?? 0)}</dd></div>
          <div><dt>Elapsed</dt><dd class="mono">{formatDuration(progress?.elapsedMs ?? 0)}</dd></div>
        </dl>
        <button type="button" class="btn small cancel-btn" onclick={onCancel} disabled={!scanId}>
          <Icon name="stop" size={12} />
          Cancel scan
        </button>
      </div>
    {:else if phase === "ready" && summary}
      <div class="scan-card">
        <div class="scan-head">
          <Icon name="volume" size={14} />
          <span class="scan-title" title={summary.rootPath}>{summary.rootName}</span>
        </div>
        <dl class="stats">
          <div><dt>On disk</dt><dd class="mono">{formatBytes(summary.totalSize)}</dd></div>
          <div><dt>Apparent</dt><dd class="mono">{formatBytes(summary.totalApparent)}</dd></div>
          <div>
            <dt>Items</dt>
            <dd class="mono">{formatCount(summary.files)} files · {formatCount(summary.dirs)} folders</dd>
          </div>
          <div><dt>Elapsed</dt><dd class="mono">{formatDuration(summary.elapsedMs)}</dd></div>
          {#if summary.cloudOnly > 0}
            <div>
              <dt>Cloud only</dt>
              <dd class="mono warn-text">{formatCount(summary.cloudOnly)}</dd>
            </div>
          {/if}
          {#if summary.hardlinkDups > 0}
            <div>
              <dt>Hard links</dt>
              <dd class="mono" title="Extra names for files whose blocks were already counted">
                {formatCount(summary.hardlinkDups)} not recounted
              </dd>
            </div>
          {/if}
        </dl>
        {#if summary.cancelled}
          <p class="partial-note">Cancelled early — these totals are partial.</p>
        {/if}
      </div>
    {:else}
      <p class="footer-hint">Nothing scanned yet. Pick a location to see what is using space.</p>
    {/if}
  </footer>
</aside>

<style>
  .sidebar {
    display: flex;
    flex-direction: column;
    width: 248px;
    min-width: 248px;
    height: 100%;
    background: var(--sidebar-bg);
    border-right: 1px solid var(--border);
    backdrop-filter: saturate(180%) blur(20px);
    -webkit-backdrop-filter: saturate(180%) blur(20px);
  }

  .brand {
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 16px 16px 10px;
  }

  .brand-mark {
    display: grid;
    place-items: center;
    width: 30px;
    height: 30px;
    border-radius: 8px;
    color: #fff;
    background: linear-gradient(145deg, #38bdf8, #6366f1);
    box-shadow: 0 1px 2px rgba(0, 0, 0, 0.2);
  }

  .brand-text {
    display: flex;
    flex-direction: column;
    line-height: 1.2;
  }

  .brand-name {
    font-size: 14px;
    font-weight: 700;
    letter-spacing: -0.01em;
  }

  .brand-sub {
    font-size: 11px;
    color: var(--text-tertiary);
  }

  .sidebar-scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 4px 10px 10px;
  }

  .section {
    margin-top: 12px;
  }

  .section-title {
    margin: 0 0 5px;
    padding: 0 8px;
    font-size: 10.5px;
    font-weight: 600;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--text-tertiary);
  }

  .source-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 1px;
  }

  .source {
    display: flex;
    align-items: center;
    gap: 9px;
    width: 100%;
    padding: 5px 8px;
    border: 0;
    border-radius: 7px;
    background: transparent;
    text-align: left;
    cursor: default;
  }

  .source:hover {
    background: var(--hover);
  }

  .source.active {
    background: var(--accent-soft);
  }

  .source.active .source-icon,
  .source.active .source-label {
    color: var(--accent);
  }

  .source-icon {
    display: grid;
    place-items: center;
    width: 22px;
    height: 22px;
    color: var(--text-secondary);
    flex: none;
  }

  .source-text {
    display: flex;
    flex-direction: column;
    min-width: 0;
    line-height: 1.25;
  }

  .source-label {
    font-size: 13px;
    font-weight: 500;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .source-hint {
    font-size: 11px;
    color: var(--text-tertiary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .custom-form {
    display: flex;
    gap: 5px;
    padding: 0 4px;
  }

  .path-input {
    flex: 1;
    min-width: 0;
    height: 26px;
    padding: 0 8px;
    border-radius: 7px;
    border: 1px solid var(--border);
    background: var(--bg-elevated);
    color: var(--text);
    font-size: 12px;
  }

  .path-input::placeholder {
    color: var(--text-tertiary);
  }

  .scan-btn {
    flex: none;
    height: 26px;
  }

  .field-hint {
    margin: 6px 8px 0;
    font-size: 11px;
    color: var(--text-tertiary);
    line-height: 1.35;
  }

  .option {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    padding: 4px 8px;
  }

  .option input {
    margin: 2px 0 0;
    accent-color: var(--accent);
  }

  .option-text {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .option-label {
    font-size: 12.5px;
    font-weight: 500;
  }

  .option-hint {
    font-size: 11px;
    line-height: 1.4;
    color: var(--text-tertiary);
  }

  .sidebar-footer {
    padding: 10px 12px 12px;
    border-top: 1px solid var(--border);
  }

  .footer-hint {
    margin: 0;
    font-size: 11.5px;
    line-height: 1.45;
    color: var(--text-tertiary);
  }

  .scan-card {
    display: flex;
    flex-direction: column;
    gap: 7px;
    padding: 9px 10px;
    border-radius: 9px;
    background: var(--bg-elevated);
    border: 1px solid var(--border);
  }

  .scan-head {
    display: flex;
    align-items: center;
    gap: 7px;
    color: var(--text);
    min-width: 0;
  }

  .scan-title {
    font-size: 12.5px;
    font-weight: 600;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .scan-path {
    margin: 0;
    font-size: 11px;
    color: var(--text-tertiary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    direction: rtl;
    text-align: left;
  }

  .stats {
    margin: 0;
    display: flex;
    flex-direction: column;
    gap: 3px;
  }

  .stats > div {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 10px;
  }

  .stats dt {
    font-size: 11.5px;
    color: var(--text-secondary);
    flex: none;
  }

  .stats dd {
    margin: 0;
    font-size: 11.5px;
    text-align: right;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .warn-text {
    color: var(--warning);
    font-weight: 600;
  }

  .partial-note {
    margin: 0;
    font-size: 11px;
    color: var(--warning);
  }

  .cancel-btn {
    margin-top: 2px;
  }

  .spinner {
    width: 13px;
    height: 13px;
    flex: none;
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
