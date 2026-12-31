<script lang="ts">
  import Icon from "./Icon.svelte";
  import type { Crumb } from "../types";

  interface Props {
    stack: Crumb[];
    onNavigate: (index: number) => void;
  }

  let { stack, onNavigate }: Props = $props();
</script>

<nav class="breadcrumbs" aria-label="Folder path">
  <ol>
    {#each stack as crumb, index (crumb.id)}
      <li>
        {#if index > 0}
          <span class="sep" aria-hidden="true"><Icon name="chevron-right" size={12} strokeWidth={2.2} /></span>
        {/if}
        <button
          type="button"
          class={["crumb", index === stack.length - 1 ? "current" : ""]}
          title={crumb.name}
          aria-current={index === stack.length - 1 ? "location" : undefined}
          onclick={() => onNavigate(index)}
        >
          {#if index === 0}
            <Icon name="folder" size={14} />
          {/if}
          <span class="crumb-text">{crumb.name}</span>
        </button>
      </li>
    {/each}
  </ol>
</nav>

<style>
  .breadcrumbs {
    min-width: 0;
    overflow: hidden;
  }

  ol {
    display: flex;
    align-items: center;
    list-style: none;
    margin: 0;
    padding: 0;
    min-width: 0;
  }

  li {
    display: flex;
    align-items: center;
    min-width: 0;
    flex: 0 1 auto;
  }

  li:last-child {
    flex: 0 1 auto;
  }

  .sep {
    display: grid;
    place-items: center;
    color: var(--text-tertiary);
    flex: none;
    margin: 0 1px;
  }

  .crumb {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 26px;
    padding: 0 7px;
    border: 0;
    border-radius: 6px;
    background: transparent;
    color: var(--text-secondary);
    font-size: 13px;
    min-width: 0;
    cursor: default;
  }

  .crumb:hover {
    background: var(--hover);
    color: var(--text);
  }

  .crumb.current {
    color: var(--text);
    font-weight: 600;
  }

  .crumb-text {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    max-width: 190px;
  }
</style>
