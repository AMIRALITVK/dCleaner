<script lang="ts">
  import Icon from "./Icon.svelte";
  import type { Source } from "../types";

  interface Props {
    sources: Source[];
    error: string | null;
    onScan: (path: string, sourceId: string | null) => void;
    onDismissError: () => void;
  }

  let { sources, error, onScan, onDismissError }: Props = $props();
</script>

<div class="welcome">
  <div class="inner">
    <div class="hero">
      <div class="hero-mark" aria-hidden="true">
        <Icon name="scan" size={30} strokeWidth={1.7} />
      </div>
      <h1>See what's using your disk space</h1>
      <p class="lede">
        Pick a location to scan. dCleaner reads directory entries and file metadata only, so your
        files stay untouched — and nothing leaves your Mac.
      </p>
    </div>

    {#if error}
      <div class="error-banner" role="alert">
        <Icon name="alert" size={16} />
        <div class="error-text">
          <strong>The scan could not start.</strong>
          <span>{error}</span>
        </div>
        <button type="button" class="btn ghost small" onclick={onDismissError} aria-label="Dismiss error">
          <Icon name="x" size={13} />
        </button>
      </div>
    {/if}

    <section class="start" aria-label="Start a scan">
      <h2>Start with</h2>
      <div class="cards">
        {#each sources as source (source.id)}
          <button type="button" class="card" onclick={() => onScan(source.path, source.id)} title={`Scan ${source.path}`}>
            <span class="card-icon"><Icon name={source.icon} size={20} /></span>
            <span class="card-text">
              <span class="card-label">{source.label}</span>
              <span class="card-hint">{source.hint}</span>
            </span>
            <span class="card-go" aria-hidden="true"><Icon name="chevron-right" size={14} strokeWidth={2.2} /></span>
          </button>
        {/each}
      </div>
      {#if sources.length === 0}
        <p class="no-sources">No standard locations were found. Type a folder path in the sidebar to scan it.</p>
      {/if}
    </section>

    <div class="notes">
      <div class="note">
        <span class="note-icon"><Icon name="lock" size={16} /></span>
        <div>
          <h3>Allow each folder once</h3>
          <p>
            The first time a scan reaches a protected folder such as Desktop, Documents,
            Downloads, Photos or Music, macOS asks whether dCleaner may read it. Choose
            <em>Allow</em> once: that permission covers the folder and every subfolder inside it.
            Folders you decline are marked <em>Couldn't read</em> and totals are shown as
            incomplete — never as complete.
          </p>
        </div>
      </div>
      <div class="note">
        <span class="note-icon"><Icon name="cloud" size={16} /></span>
        <div>
          <h3>iCloud files are never downloaded</h3>
          <p>
            Items stored only in iCloud are detected from their file flags and marked
            <em>Cloud only</em>. dCleaner never opens or lists them, so scanning won't trigger
            downloads.
          </p>
        </div>
      </div>
      <div class="note">
        <span class="note-icon"><Icon name="info" size={16} /></span>
        <div>
          <h3>How sizes are measured</h3>
          <p>
            "On disk" is the space actually allocated in blocks. "Apparent" is the sum of file
            lengths. Hard links are counted once. APFS clones share blocks, so totals can exceed
            real disk usage.
          </p>
        </div>
      </div>
    </div>
  </div>
</div>

<style>
  .welcome {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    background: var(--bg);
  }

  .inner {
    max-width: 760px;
    margin: 0 auto;
    padding: 44px 32px 36px;
  }

  .hero {
    text-align: center;
    display: flex;
    flex-direction: column;
    align-items: center;
  }

  .hero-mark {
    display: grid;
    place-items: center;
    width: 62px;
    height: 62px;
    border-radius: 16px;
    color: #fff;
    background: linear-gradient(145deg, #38bdf8, #6366f1);
    box-shadow: 0 6px 18px rgba(99, 102, 241, 0.28);
    margin-bottom: 16px;
  }

  h1 {
    margin: 0;
    font-size: 23px;
    font-weight: 700;
    letter-spacing: -0.02em;
  }

  .lede {
    margin: 8px 0 0;
    max-width: 500px;
    font-size: 13px;
    line-height: 1.55;
    color: var(--text-secondary);
  }

  .error-banner {
    display: flex;
    align-items: flex-start;
    gap: 9px;
    margin-top: 22px;
    padding: 10px 12px;
    border-radius: 10px;
    background: var(--danger-soft);
    border: 1px solid var(--danger-border);
    color: var(--danger);
  }

  .error-banner :global(svg) {
    flex: none;
    margin-top: 1px;
  }

  .error-text {
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
    font-size: 12.5px;
    line-height: 1.45;
    overflow-wrap: anywhere;
  }

  .error-text span {
    color: var(--text);
  }

  .start {
    margin-top: 30px;
  }

  .start h2 {
    margin: 0 0 9px;
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--text-tertiary);
  }

  .cards {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(220px, 1fr));
    gap: 8px;
  }

  .card {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 11px;
    border-radius: 11px;
    border: 1px solid var(--border);
    background: var(--bg-elevated);
    text-align: left;
    cursor: default;
    transition: border-color 0.12s ease, background 0.12s ease, transform 0.12s ease;
  }

  .card:hover {
    border-color: var(--accent);
    background: color-mix(in srgb, var(--bg-elevated) 94%, var(--accent) 6%);
  }

  .card:active {
    transform: scale(0.99);
  }

  .card-icon {
    display: grid;
    place-items: center;
    flex: none;
    width: 34px;
    height: 34px;
    border-radius: 9px;
    color: var(--accent);
    background: var(--accent-soft);
  }

  .card-text {
    display: flex;
    flex-direction: column;
    gap: 1px;
    min-width: 0;
    flex: 1;
  }

  .card-label {
    font-size: 13px;
    font-weight: 600;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .card-hint {
    font-size: 11px;
    color: var(--text-tertiary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .card-go {
    display: grid;
    place-items: center;
    flex: none;
    color: var(--text-tertiary);
  }

  .card:hover .card-go {
    color: var(--accent);
  }

  .no-sources {
    margin: 0;
    font-size: 12.5px;
    color: var(--text-secondary);
  }

  .notes {
    display: grid;
    grid-template-columns: 1fr;
    gap: 8px;
    margin-top: 28px;
  }

  .note {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    padding: 11px 13px;
    border-radius: 11px;
    background: color-mix(in srgb, var(--bg-elevated) 55%, var(--bg) 45%);
    border: 1px solid var(--border);
  }

  .note-icon {
    display: grid;
    place-items: center;
    flex: none;
    width: 26px;
    height: 26px;
    border-radius: 7px;
    background: var(--hover);
    color: var(--text-secondary);
    margin-top: 1px;
  }

  .note h3 {
    margin: 0 0 2px;
    font-size: 12.5px;
    font-weight: 600;
  }

  .note p {
    margin: 0;
    font-size: 12px;
    line-height: 1.5;
    color: var(--text-secondary);
  }

  .note em {
    font-style: normal;
    font-weight: 600;
    color: var(--text);
  }

</style>
