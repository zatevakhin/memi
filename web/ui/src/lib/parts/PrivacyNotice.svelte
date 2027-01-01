<script lang="ts">
  import { omittedIn, privacy } from '../privacy.svelte';
  import type { Warning } from '../types';
  import Icon from './Icon.svelte';

  /** What a page left out. Privacy in the top bar says it; only Home has a `row`, one quiet line as wide as the search it stands below. */
  let { warnings, row = false }: { warnings?: Warning[]; row?: boolean } = $props();
  const omitted = $derived(omittedIn(warnings));
  $effect(() => {
    if (row) return;
    const mine = omitted;
    privacy.omitted = mine;
    return () => { if (privacy.omitted === mine) privacy.omitted = []; };
  });
</script>

{#if omitted.length && row}
  <button class="row across" onclick={() => privacy.show(omitted)}><Icon name="hidden" /><span>{#each omitted as { level, says }, n (level)}{n ? ' and ' : ''}<strong>{says}</strong>{/each} not shown</span><span class="show">Show</span></button>
{/if}

<style>
  .across {
    width: 100%; min-height: 34px; margin-top: 14px; padding: 6px 12px; text-align: left; font-size: 13px;
    color: var(--muted); background: var(--panel); border: 1px solid var(--border-strong); border-radius: var(--r); text-wrap: balance;
  }
  .across:hover { background: var(--hover); }
  strong { font-weight: 600; color: var(--text); white-space: nowrap; }
  .show { margin-left: auto; color: var(--accent); font-weight: 500; }
</style>
