<script lang="ts">
  import { Popover } from 'bits-ui';
  import { untrack } from 'svelte';
  import { goto } from '$app/navigation';
  import { to } from '../address';
  import { fieldsInUse } from '../filters';
  import { Hold } from '../hold.svelte';
  import { Late } from '../late.svelte';
  import ActiveFilters from '../parts/ActiveFilters.svelte';
  import Icon from '../parts/Icon.svelte';
  import Mark from '../parts/Mark.svelte';
  import PrivacyNotice from '../parts/PrivacyNotice.svelte';
  import ScopePicker from '../parts/ScopePicker.svelte';
  import Trouble from '../parts/Trouble.svelte';
  import Waiting from '../parts/Waiting.svelte';
  import FieldFilters from '../search/FieldFilters.svelte';
  import { PAGE, searches, type Search } from '../search/searches.svelte';
  import type { Memory, TypeDef } from '../types';
  import RecordTable from './RecordTable.svelte';
  // Every record of a type, its fields as columns.
  let { type, search }: { type: TypeDef; search: Search } = $props();
  // svelte-ignore state_referenced_locally (the page is made anew for another type)
  const { found: read, counts } = search;
  read.use(() => search.question);
  counts.use(() => search.counted);
  const found = $derived(read.value);
  const list = new Hold<Memory>(() => found?.records, (record) => record.id);
  // By itself, or every new answer to the same question would run the effect and move the rows.
  const answered = $derived(found?.question);
  $effect.pre(() => { void answered; untrack(list.apply); });
  // Rows and counts of an earlier filter are no answer to this one.
  const late = new Late(() => Boolean(found) && found?.asked !== search.asked && !read.error);
  const counting = new Late(() => Boolean(counts.value) && counts.value?.question !== search.counted && !counts.error);
  const total = $derived(counts.value?.total);
  const set = (next: Partial<Pick<Search, 'filters' | 'scopes' | 'sort'>>) => Object.assign(search, next, { shown: PAGE });
  function findIn() {
    const target = to.list('type', type.name).slice(1);
    searches.give(target, { filters: search.filters, scopes: search.scopes });
    void goto(`#${target}`);
  }
</script>

<PrivacyNotice warnings={counts.value?.question === search.counted ? counts.value?.warnings : undefined} />
{#if !found || !counts.value}<h1 class="unseen">{type.name}</h1><Trouble read={read.error ? read : counts} />
{:else}
<nav class="small"><a href={to.views}>Views</a></nav>
<div>
  <h1><Mark name={type.name} size={22} /><span class="wrap">{type.name}</span>{#if total !== undefined && !(counts.error && counts.value.question !== search.counted)}<span class={['count', { old: counting.now }]}>{total}</span>{/if}</h1>
  <p class="about"><span class="quiet">{type.description}</span> <a class="small" href={to.reference(type.package, 'type', type.name)}>Definition</a></p>
  <div class="tools">
    <Popover.Root>
      <Popover.Trigger class="btn"><Icon name="plus" size={14} />Filter</Popover.Trigger>
      <Popover.Portal>
        <Popover.Content class="popover table-filter" align="start" sideOffset={6} collisionPadding={8} aria-label="Filter">
          <FieldFilters {type} used={counts.value?.fields} filters={search.filters} selection={search.selection} onchange={(filters) => set({ filters })} open={search.open} onopen={(open) => { search.open = open; }} />
        </Popover.Content>
      </Popover.Portal>
    </Popover.Root>
    <ActiveFilters filters={search.filters} {type} leave={['type']} onchange={(filters) => set({ filters })} />
    <Waiting {list} />
    <button class="btn plain end" onclick={findIn} aria-label="Search in these"><Icon name="search" /><span class="wide">Search in these</span></button>
    <ScopePicker bind:value={() => search.scopes, (scopes) => set({ scopes })} />
  </div>
  {#if read.error && found.question !== search.question}<Trouble {read} />
  {:else if !list.rows.length}<p class={['quiet', { old: late.now }]}>{Object.keys(search.filters.fields).length || !search.scopes.all ? 'No record matches' : 'No records'}</p>
  {:else}
    <div class={{ old: late.now }} aria-busy={late.now} {@attach list.guard}>
      <RecordTable label={type.name} records={list.rows} {type} called={found.called} columns={fieldsInUse(type, counts.value.fields)} used={counts.value.fields} sort={search.sort} onsort={(sort) => set({ sort })} />
    </div>
    {#if found.more}<p class="more"><button class="btn" onclick={() => { search.shown += PAGE; }}>More</button></p>{/if}
  {/if}
</div>
{/if}

<style>
  nav { margin-bottom: 8px; }
  h1 { display: flex; align-items: center; gap: 10px; }
  h1 .count { font-weight: 400; font-size: 14px; letter-spacing: 0; }
  .about { margin-top: 6px; max-width: 900px; }
  .tools { display: flex; flex-wrap: wrap; align-items: center; gap: 8px 10px; margin: 18px 0 10px; }
  .old { opacity: 0.35; }
  .end { margin-left: auto; }
  .more { margin-top: 14px; }
  @media (max-width: 760px) { .wide { display: none; } }
  :global(.table-filter) { width: min(330px, calc(100vw - 16px)); max-height: min(70vh, 560px); overflow-y: auto; padding: 6px; }
</style>
