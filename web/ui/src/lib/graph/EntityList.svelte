<script lang="ts">
  import { untrack } from 'svelte';
  import { to } from '../address';
  import { mostConnected } from '../entities';
  import { Hold } from '../hold.svelte';
  import Mark from '../parts/Mark.svelte';
  import Trouble from '../parts/Trouble.svelte';
  import Waiting from '../parts/Waiting.svelte';
  import { Read } from '../read.svelte';
  import type { ScopeRequest } from '../scopes';
  import { keyName } from '../title';
  import type { Member } from '../types';
  // Every entity of a type, the most connected first. The overview has the first ones; the rest is read when it is asked for.
  let { type, members, count, selection, asked }: { type: string; members: Member[]; count: number; selection: ScopeRequest; /** What the overview was asked for. */ asked: string } = $props();
  const STEP = 100;
  let steps = $state(0);
  const read = new Read(async () => (steps ? { steps, of: asked, ...(await mostConnected(type, selection.scopes, steps * STEP, selection.exclude_scopes)) } : undefined)).use(() => `${steps} ${asked}`);
  /** An answer for other scopes is not of this list. */
  const found = $derived(steps && read.value?.of === asked ? read.value : undefined);

  type Row = { id: string; key: string; title: string; connections?: number; past: boolean };
  const latest = $derived<Row[]>(found
    ? found.entities.map(({ id, key, name, connections, live, memories }) => ({ id, key, title: name || keyName(key), connections, past: !live && memories > 0 }))
    : members.map(({ id, key = id, label, connections, past = false }) => ({ id, key, title: label === key ? keyName(key) : label, connections, past })));
  const list = new Hold(() => latest, (row) => `${row.id} ${row.past}`);
  // Other scopes and what the reader asked for come at once.
  const lengthened = $derived(found?.steps);
  $effect.pre(() => { void asked; void lengthened; untrack(list.apply); });
  const parts = $derived([list.rows.filter((row) => !row.past), list.rows.filter((row) => row.past)]);
  const total = $derived(found?.total ?? count);
  const left = $derived(Math.max(0, total - latest.length));
  const next = $derived(Math.min(left, ((found?.steps ?? 0) + 1) * STEP - latest.length));
</script>

<h2>Most connected{#if left}<span class="count">{latest.length} of {total}</span>{/if}</h2>
<div {@attach list.guard}>
  {#each parts as rows, past (past)}
    {#if rows.length}
      {#if past}<p class="quiet small">Only in records that are not current</p>{/if}
      <ul class={{ past }}>
        {#each rows as row (row.id)}<li><a href={to.node('entity', row.key)} data-sveltekit-reset="false"><Mark name={type} /><span class="trunc" title={row.title}>{row.title}</span>{#if row.connections !== undefined}<span class="count" title={row.connections === 1 ? '1 connection' : `${row.connections} connections`}>{row.connections}</span>{/if}</a></li>{/each}
      </ul>
    {/if}
  {/each}
</div>
{#if read.error || (steps && !found)}<Trouble {read} />{/if}
<div class="foot">{#if left && next > 0}<button class="btn link" onclick={() => { steps = (found?.steps ?? 0) + 1; }}>{next} more</button>{/if}<Waiting {list} /></div>

<style>
  h2 { display: flex; align-items: baseline; justify-content: space-between; font-size: 13.5px; margin-bottom: 2px; }
  h2 .count { font-weight: 400; }
  p { margin-top: 10px; }
  .foot { display: flex; align-items: baseline; justify-content: space-between; gap: 8px; }
  ul { margin: 0 -10px; }
  a { display: flex; align-items: center; gap: 8px; min-height: 32px; padding: 0 10px; border-radius: var(--r); color: var(--text); font-size: 13.5px; }
  a:hover { background: var(--hover); text-decoration: none; }
  a .count { margin-left: auto; }
  .past a { color: var(--muted); }
  .past a > :global(.mark) { opacity: 0.5; }
</style>
