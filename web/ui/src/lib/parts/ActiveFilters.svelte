<script lang="ts">
  import { activeOf, type Filters } from '../filters';
  import type { TypeDef } from '../types';
  import Icon from './Icon.svelte';
  // The filters in effect, each removable by itself. `leave` names those the page shows elsewhere.
  let { filters, type, leave = [], onchange }: { filters: Filters; type?: TypeDef; leave?: string[]; onchange: (filters: Filters) => void } = $props();
  const active = $derived(activeOf(filters, type).filter((one) => !leave.includes(one.key)));
</script>

{#if active.length}
  <ul aria-label="Filters in effect">
    {#each active as { key, label, value, without } (key)}
      <li><span class="trunc"><span class="quiet">{label}</span> {value}</span><button aria-label="Remove {label} {value}" title="Remove" onclick={() => onchange(without)}><Icon name="close" size={13} /></button></li>
    {/each}
  </ul>
{/if}

<style>
  ul { display: flex; flex-wrap: wrap; gap: 6px; min-width: 0; }
  li { display: flex; align-items: center; min-width: 0; max-width: 100%; height: 28px; padding-left: 9px; border-radius: var(--r-s); background: var(--accent-soft); font-size: 13px; }
  button { display: grid; place-items: center; width: 28px; height: 28px; flex: none; padding: 0; border: 0; border-radius: var(--r-s); background: none; color: var(--muted); }
  button:hover { color: var(--text); }
</style>
