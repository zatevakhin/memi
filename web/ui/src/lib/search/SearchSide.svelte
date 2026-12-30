<script lang="ts">
  import { states, type Filters, type State } from '../filters';
  import EntityPick from '../parts/EntityPick.svelte';
  import Mark from '../parts/Mark.svelte';
  import Pick from '../parts/Pick.svelte';
  import Select from '../parts/Select.svelte';
  import { names, overview } from '../store.svelte';
  import FieldFilters from './FieldFilters.svelte';
  import type { Search } from './searches.svelte';
  // What the list can be limited to, with what the store has.
  let { search, change }: { search: Search; change: (filters: Filters) => void } = $props();
  overview.use();
  const FIRST = 8;
  const filters = $derived(search.filters);
  const counts = $derived(search.counts.value);
  /** The counts are those of live records without a query; otherwise they would not be those of the list. */
  const exact = $derived(!search.query && !filters.check && (!filters.state || filters.state === 'live'));
  const chosen = $derived(filters.type ?? filters.kind);
  const groups = $derived(counts?.groups ?? []);
  let all = $state(false);
  const topics = $derived(overview.value?.topics.items ?? []);
  const uid = $props.id();
  const title = (state: string) => state[0].toUpperCase() + state.slice(1);
</script>

{#if chosen || groups.length}
<section>
  {#if chosen}
    <h2 class="row"><Mark name={chosen} /><span class="trunc">{chosen}</span>{#if filters.kind && names.types.has(filters.kind)}<span class="quiet small">untyped</span>{/if}<button class="btn link" onclick={() => change({ ...filters, type: undefined, kind: undefined, fields: {} })}>{names.types.size ? 'All types' : 'All kinds'}</button></h2>
  {:else}
    <h2>{names.types.size ? 'Types' : 'Kinds'}</h2>
    <ul>
      {#each all ? groups : groups.slice(0, FIRST) as group (`${group.type} ${group.kind}`)}
        {const name = $derived(group.type ?? group.kind)}
        <li><button class="type" title={(group.type ? names.types.get(name) : names.kinds.get(name))?.description} onclick={() => change({ ...filters, fields: {}, type: group.type ?? undefined, kind: group.type ? undefined : group.kind })}><Mark {name} /><span class="trunc">{name}</span>{#if !group.type && names.types.has(name)}<span class="quiet small">untyped</span>{/if}{#if exact}<span class="count">{group.records}</span>{/if}</button></li>
      {/each}
    </ul>
    {#if groups.length > FIRST}<button class="btn link" aria-expanded={all} onclick={() => { all = !all; }}>{all ? 'Fewer' : `${groups.length - FIRST} more`}</button>{/if}
  {/if}
  {#if search.type}
    <div class="fields"><FieldFilters type={search.type} used={counts?.fields} {filters} selection={search.selection} onchange={change} open={search.open} onopen={(open) => { search.open = open; }} /></div>
  {/if}
</section>
{/if}

<section class="others">
  <label for="{uid}-about">About</label>
  <EntityPick id="{uid}-about" label="About" empty="Anything" chosen={filters.entity} selection={search.selection} onpick={(entity) => change({ ...filters, entity })} />
  {#if topics.length || filters.topic}
    <label for="{uid}-topic">Topic</label>
    <Pick id="{uid}-topic" label="Topic" empty="Any" chosen={filters.topic} onpick={(option) => change({ ...filters, topic: option?.value })}
      find={async (text) => {
        const wanted = text.toLowerCase();
        const found = topics.filter(({ topic }) => topic.toLowerCase().includes(wanted));
        const options = found.slice(0, 40).map(({ topic, records }) => ({ value: topic, title: topic, count: records }));
        // Records that are not current can have a topic the overview does not name.
        return wanted && !options.some((option) => option.value.toLowerCase() === wanted) ? { options: [...options, { value: text, title: text }], total: found.length + 1 } : { options, total: found.length };
      }} />
  {/if}
  {#if filters.check === undefined}
    <label for="{uid}-state">State</label>
    <Select id="{uid}-state" label="State" value={filters.state ?? 'live'} options={states.map((state) => ({ value: state, title: title(state) }))} onchange={(state) => change({ ...filters, state: state === 'live' ? undefined : state as State })} />
  {/if}
</section>

<style>
  h2 { font-size: 14px; margin-bottom: 4px; }
  ul { margin: 0 -10px; }
  .type { display: flex; align-items: center; gap: 10px; width: 100%; min-height: 32px; padding: 0 10px; border: 0; border-radius: var(--r); background: none; text-align: left; }
  .type:hover { background: var(--hover); }
  .type .count { margin-left: auto; }
  h2 .btn { margin-left: auto; font-weight: 400; line-height: 20px; }
  .fields { margin: 4px -8px 0 -4px; }
  .others { display: grid; grid-template-columns: 52px minmax(0, 1fr); gap: 8px 10px; align-items: center; font-size: 13px; }
  .others label { color: var(--muted); }
</style>
