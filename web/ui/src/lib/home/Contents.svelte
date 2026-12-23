<script lang="ts">
  import { untrack } from 'svelte';
  import { to } from '../address';
  import { notCurrent } from '../filters';
  import { Hold, type Still } from '../hold.svelte';
  import Mark from '../parts/Mark.svelte';
  import Waiting from '../parts/Waiting.svelte';
  import { names } from '../store.svelte';
  import type { Overview } from '../types';
  // The store's own types and kinds, largest first, and how many records are not current.
  let { overview, states, still }: { overview: Overview; states: Record<string, number>; still: Still } = $props();
  const FIRST = 8;
  type Row = { name: string; count: number; href: string; about?: string; quiet?: string };
  const records = $derived<Row[]>(overview.record_types.items.map((group) => group.type
    ? { name: group.type, count: group.records, href: to.list('type', group.type), about: names.types.get(group.type)?.description }
    : { name: group.kind, count: group.records, href: to.list('kind', group.kind), about: names.kinds.get(group.kind)?.description, quiet: names.types.has(group.kind) ? 'untyped' : undefined }));
  const entities = $derived<Row[]>(overview.entity_types.items.map((group) => (
    { name: group.type, count: group.entities, href: to.group('entity-type', group.type), about: names.entities.get(group.type)?.description })));
  const lists = { Records: new Hold(() => records, (row) => row.href, untrack(() => still)), Entities: new Hold(() => entities, (row) => row.href, untrack(() => still)) };
  // One more digit would push the entries after it, so it waits like an entry that comes or goes.
  const past = new Hold(() => notCurrent(states), ({ state, text }) => `${state} ${text.length}`, untrack(() => still));
  const both = { get waiting() { return lists.Records.waiting || past.waiting; }, apply: () => { lists.Records.apply(); past.apply(); } };
  const things = $derived(entities.reduce((sum, row) => sum + row.count, 0));
  let open = $state<Record<string, boolean>>({});
</script>

{#snippet block(title: keyof typeof lists, total: number)}
  {const list = $derived(lists[title])}
  {const rows = $derived(list.rows)}
  <section>
    <div class="heading"><h2>{title} <span class="count">{total}</span></h2><Waiting list={title === 'Records' ? both : list} /></div>
    {#if title === 'Records' && past.rows.length}
      <p class="past quiet small">{#each past.rows as { state, text }, n (state)}<span><a href={to.list('state', state)}>{text}</a>{n < past.rows.length - 1 ? ',' : ''}</span>{/each}</p>
    {/if}
    <ul>
      {#each open[title] ? rows : rows.slice(0, FIRST) as row (row.href)}
        <li><a href={row.href} title={row.about || undefined}><Mark name={row.name} /><span class="trunc">{row.name}</span>{#if row.quiet}<span class="quiet small">{row.quiet}</span>{/if}<span class="count">{row.count}</span></a></li>
      {/each}
    </ul>
    {#if rows.length > FIRST}
      <button class="btn link" aria-expanded={Boolean(open[title])} onclick={() => { open[title] = !open[title]; }}>{open[title] ? 'Fewer' : `${rows.length - FIRST} more`}</button>
    {/if}
  </section>
{/snippet}

{@render block('Records', overview.records)}
{#if entities.length}{@render block('Entities', things)}{/if}

<style>
  .heading { display: flex; align-items: baseline; justify-content: space-between; gap: 8px; }
  ul { margin: 4px -10px 0; }
  li a { display: flex; align-items: center; gap: 10px; min-height: 32px; padding: 0 10px; border-radius: var(--r); color: var(--text); }
  li a:hover { background: var(--hover); text-decoration: none; }
  .past { display: flex; flex-wrap: wrap; margin: 2px -4px 0; font-variant-numeric: tabular-nums; }
  .past span { white-space: nowrap; }
  .past a { display: inline-flex; align-items: center; min-height: 26px; padding: 0 1px 0 4px; border-radius: var(--r-s); color: inherit; }
  .past a:hover { color: var(--text); }
  @media (max-width: 760px) { .past a { min-height: 40px; padding: 0 0 0 8px; } .past { margin-inline: -8px; } }
  a .count { margin-left: auto; }
  h2 .count { font-weight: 400; margin-left: 4px; }
</style>
