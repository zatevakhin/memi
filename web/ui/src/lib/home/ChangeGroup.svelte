<script lang="ts">
  import { untrack } from 'svelte';
  import { slide } from 'svelte/transition';
  import { lineTitle, tally, type Group } from '../changes';
  import { Hold, type Still } from '../hold.svelte';
  import Icon from '../parts/Icon.svelte';
  import Mark from '../parts/Mark.svelte';
  import Waiting from '../parts/Waiting.svelte';
  import When from '../parts/When.svelte';
  import { names } from '../store.svelte';
  import ChangeLine from './ChangeLine.svelte';
  // The changes of one scope or type; it opens in place.
  let { group, still }: { group: Group; still: Still } = $props();
  const FIRST = 20;
  let open = $state(false);
  let all = $state(false);
  const list = new Hold(() => group.lines, (line) => line.key, untrack(() => still));
  const newest = $derived(group.lines[0]);
  const calm = matchMedia('(prefers-reduced-motion: reduce)').matches;
</script>

<button class="head" aria-expanded={open} onclick={() => { if (!open) list.apply(); open = !open; }}>
  <span class={['fold', { open }]}><Icon name="chevron" size={14} /></span>
  <span class="first">
    {#if group.by === 'type'}<Mark name={group.name} />{/if}
    <span class="trunc name">{group.name}</span>
    <span class="trunc quiet small">{tally(group.lines)}</span>
  </span>
  <When at={newest.time} />
  <span class="trunc quiet small newest">{lineTitle(newest, names.title).title}</span>
</button>
{#if open}
  <div class="lines" transition:slide={{ duration: calm ? 0 : 120 }}>
    {#each all ? list.rows : list.rows.slice(0, FIRST) as line (line.key)}<ChangeLine {line} scope={false} />{/each}
    <div class="foot">
      {#if !all && list.rows.length > FIRST}<button class="btn link" onclick={() => { all = true; }}>{list.rows.length - FIRST} more</button>{/if}
      <Waiting {list} />
    </div>
  </div>
{/if}

<style>
  .head { display: grid; grid-template-columns: 18px minmax(0, 1fr) auto; column-gap: 12px; align-items: baseline; width: 100%; padding: 8px 12px; border: 0; border-radius: var(--r); background: none; text-align: left; }
  .head:hover { background: var(--hover); }
  .fold { grid-row: span 2; align-self: center; display: grid; place-items: center; color: var(--muted); transition: transform 0.12s; }
  .fold.open { transform: rotate(90deg); }
  .first { display: flex; align-items: center; gap: 10px; min-width: 0; }
  .name { font-weight: 500; flex: 0 1 auto; }
  .name + .trunc { flex: 1 1 0; min-width: 48px; }
  .newest { grid-column: 2 / 4; }
  .head :global(time) { color: var(--muted); font-size: 12.5px; }
  .lines { padding-left: 18px; padding-bottom: 6px; }
  .foot { display: flex; gap: 16px; min-height: 22px; padding: 0 12px 0 42px; }
</style>
