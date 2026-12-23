<script lang="ts">
  import { to } from '../address';
  import { noFilters } from '../filters';
  import { untrack } from 'svelte';
  import { Hold, type Still } from '../hold.svelte';
  import Mark from '../parts/Mark.svelte';
  import RecordLine from '../parts/RecordLine.svelte';
  import Trouble from '../parts/Trouble.svelte';
  import Waiting from '../parts/Waiting.svelte';
  import { searches } from '../search/searches.svelte';
  import { names } from '../store.svelte';
  import type { Memory, Tally } from '../types';
  import type { Listed } from './visited.svelte';
  // The current records of one type that are about an entity, newest change first.
  type Props = { entity: { key: string; name: string | null }; group: Tally['groups'][number]; listed: Listed; still: Still };
  let { entity, group, listed, still }: Props = $props();
  const name = $derived(group.type ?? group.kind);
  // svelte-ignore state_referenced_locally (the list is made anew for another type)
  const { read } = listed;
  read.use(() => String(listed.shown));
  const list = new Hold<Memory>(() => read.value?.items, (record) => record.id, untrack(() => still));
  // The link to the rest takes a line too.
  const rest = new Hold<number>(() => read.value && (group.records > read.value.items.length ? [group.records - read.value.items.length] : []), () => 'rest', untrack(() => still));
  const both = { get waiting() { return list.waiting || rest.waiting; }, apply: () => { list.apply(); rest.apply(); } };
  // What the reader asked for comes at once.
  const lengthened = $derived(read.value?.asked);
  $effect.pre(() => { void lengthened; untrack(both.apply); });
  const called = $derived(new Map(read.value?.called));
  const href = $derived(group.type ? to.list('type', group.type) : to.list('kind', group.kind));
  const fill = () => searches.give(href.slice(1), { filters: { ...noFilters, ...(group.type ? { type: group.type } : { kind: group.kind }), entity: { key: entity.key, name: entity.name ?? undefined } } });
</script>

<div class="group">
  <h3><a {href} title="Open in Search" onclick={fill}><Mark {name} /><span class="trunc">{name}</span>{#if !group.type && names.types.has(name)}<span class="quiet small">untyped</span>{/if}<span class="count">{group.records}</span></a><Waiting list={both} /></h3>
  {#if !read.value}<div class="wait" style:height="{Math.min(listed.shown, group.records) * 52}px"><Trouble {read} /></div>{/if}
  <div class="rows">{#each list.rows as record (record.id)}<RecordLine {record} {called} leave={['type']} about={entity.key} />{/each}</div>
  {#each rest.rows as count (0)}<button class="btn link" onclick={() => { listed.shown += 20; }}>{Math.min(20, count)} more</button>{/each}
</div>

<style>
  .group + :global(.group) { margin-top: 20px; }
  .group { margin-top: 10px; }
  h3 { display: flex; align-items: center; justify-content: space-between; }
  h3 a { display: flex; align-items: center; gap: 8px; min-width: 0; color: var(--text); }
  .count { font-weight: 400; }
  .rows { margin: 2px -12px 0; }
</style>
