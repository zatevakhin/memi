<script lang="ts">
  import { place } from '../place.svelte';
  import { names } from '../store.svelte';
  import { named } from '../title';
  import type { Memory } from '../types';
  import Mark from './Mark.svelte';
  import PrivacyLabel from './PrivacyLabel.svelte';
  // Records another one points to, each opening in the panel.
  type Item = { id: string; note?: string; /** What the server says of it, also when no list has it. */ state?: string };
  let { items, known }: { items: Item[]; known: Map<string, Memory> | undefined } = $props();
  const FIRST = 6;
  let all = $state(false);
</script>

<ul>
  {#each all ? items : items.slice(0, FIRST) as item (item.id)}
    {const record = $derived(known?.get(item.id))}
    <li>
      {#if record}
        <a href={place.recordHref(item.id)} data-sveltekit-reset="false"><Mark name={record.type ?? record.kind} /><span class="trunc">{names.title(named(record)).title}</span><PrivacyLabel scope={record.scope} /></a>
        {#if record.state !== 'live'}<span class="quiet small">{record.state}</span>{/if}
      {:else if known && item.state === 'forgotten'}<a href={place.recordHref(item.id)} data-sveltekit-reset="false"><span class="trunc">Forgotten record <code>{item.id.slice(-8)}</code></span></a>
      {:else if known}<span class="quiet">Unavailable <code>{item.id.slice(-8)}</code></span>
      {:else}<span class="quiet">&nbsp;</span>{/if}
      {#if item.note}<span class="quiet small note">{item.note}</span>{/if}
    </li>
  {/each}
</ul>
{#if items.length > FIRST && !all}<button class="btn link" onclick={() => { all = true; }}>{items.length - FIRST} more</button>{/if}

<style>
  li { display: flex; align-items: center; gap: 8px; min-height: 30px; min-width: 0; }
  a { display: flex; align-items: center; gap: 8px; min-width: 0; color: var(--text); }
  .note { margin-left: auto; flex: none; }
</style>
