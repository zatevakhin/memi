<script lang="ts">
  import { untrack } from 'svelte';
  import { goto } from '$app/navigation';
  import { to } from '../address';
  import { namesOf } from '../entities';
  import { activeOf, checks } from '../filters';
  import { Hold } from '../hold.svelte';
  import { Late } from '../late.svelte';
  import ActiveFilters from '../parts/ActiveFilters.svelte';
  import Icon from '../parts/Icon.svelte';
  import Note from '../parts/Note.svelte';
  import Nothing from '../parts/Nothing.svelte';
  import RecordLine from '../parts/RecordLine.svelte';
  import ScopePicker from '../parts/ScopePicker.svelte';
  import Trouble from '../parts/Trouble.svelte';
  import Waiting from '../parts/Waiting.svelte';
  import { place } from '../place.svelte';
  import { status } from '../status/status.svelte';
  import { isEmpty, overview } from '../store.svelte';
  import type { Memory } from '../types';
  import Finding from './Finding.svelte';
  import Pairs from './Pairs.svelte';
  import Related from './Related.svelte';
  import { PAGE, searches, type Alike, type Search } from './searches.svelte';
  import SearchSide from './SearchSide.svelte';
  import Why from './Why.svelte';

  let { search }: { search: Search } = $props();
  // svelte-ignore state_referenced_locally (the page is made anew for another search)
  const { found: read, counts } = search;
  overview.use();
  read.use(() => search.question);
  counts.use(() => search.counted);

  const found = $derived(read.value);
  const current = $derived(found?.question === search.question);
  // Rows of an earlier question are not results. An answer that comes at once shows no step between.
  const late = new Late(() => found?.asked !== search.asked && !read.error);
  const old = $derived(late.now);
  const list = new Hold<Memory>(() => found?.records, (record) => record.id);
  const alike = new Hold<Alike>(() => found && (found.alike ?? []), (group) => group.id);
  // Another question shows its own answer, wherever the pointer rests.
  // By itself, or every new answer to the same question would run the effect and move the rows.
  const answered = $derived(found?.question);
  $effect.pre(() => { void answered; untrack(() => { list.apply(); alike.apply(); }); });
  const called = $derived(new Map(found?.called));
  const matches = $derived(new Map(found?.ranked?.matches.map((match) => [match.id, match])));
  const without = $derived(found?.ranked?.degraded.map((one) => one.signal) ?? []);
  const warned = $derived((found?.ranked?.warnings ?? []).filter((one) => one.code !== 'insight_support'));
  const leftOut = $derived(warned.filter((one) => one.code === 'insight_excluded').length);
  const check = $derived(search.filters.check);
  const off = $derived(status.value?.embedding.provider === 'disabled');
  const semanticList = $derived(check === 'near-duplicates' || check === 'embedding');
  const chosen = $derived(search.filters.type ?? search.filters.kind);
  const set = $derived(activeOf(search.filters).length);
  const total = $derived(counts.value?.question === search.counted && !search.query ? counts.value.total : undefined);
  /** What is there answers another question than the one that failed. */
  const failed = $derived(Boolean(read.error) && !current);
  const rows = $derived(found?.alike ? alike.rows.length : list.rows.length);
  const pairs = $derived(alike.rows.every((group) => group.others.length === 1));
  const many = $derived(found?.more ? `First ${rows}` : String(rows));
  const says = $derived(!rows ? (search.query || set || !search.scopes.all ? 'No record matches' : 'No records')
    : found?.alike ? `${many} ${pairs ? 'pair' : 'group'}${rows === 1 ? '' : 's'}`
    : found?.ranked ? (found.more ? `Best ${rows} matches` : rows === 1 ? '1 match' : `${rows} matches`)
    : total !== undefined ? `${total} ${total === 1 ? 'record' : 'records'}` : `${many} ${rows === 1 && !found?.more ? 'record' : 'records'}`);

  function change(next: Parameters<typeof searches.change>[1]) {
    const target = searches.change(place.path, next);
    if (target) void goto(`#${target}`, { reset: false });
  }
  function run(event: Event) {
    event.preventDefault();
    search.query = search.text.trim();
    search.shown = PAGE;
  }
  function toggle(id: string) { search.open = search.open.includes(id) ? search.open.filter((other) => other !== id) : [...search.open, id]; }

  // An entity the address names comes without its name.
  $effect(() => {
    const entity = search.filters.entity;
    if (!entity || entity.name) return;
    void namesOf([entity.key]).then(([named]) => {
      if (named?.[1] && search.filters.entity?.key === entity.key) search.filters = { ...search.filters, entity: { key: entity.key, name: named[1] } };
    }, () => { /* The key then stands for it. */ });
  });
  let filtering = $state(false);
</script>

{#if off && semanticList}<h1>Search</h1><p class="quiet">Embeddings are switched off. <a href={to.search}>Search records</a> by their words or type.</p>
{:else if isEmpty()}<Nothing title="Search" line={off ? 'Every record, found by its words or its type.' : 'Every record, found by its words, its meaning or its type.'} />
{:else}
<h1 class="unseen">Search</h1>
<form role="search" onsubmit={run}>
  <span class="ask"><Icon name="search" size={18} /><input type="search" aria-label={check ? `Find in: ${checks[check]}` : 'Search records'} placeholder={check ? 'Find in this list' : 'Search records'} bind:value={search.text} oninput={() => { if (!search.text) search.query = ''; }} autocomplete="off" spellcheck="false" />{#if search.text}<button type="button" class="btn plain icon" aria-label="Clear" title="Clear" onclick={(event) => { search.text = ''; search.query = ''; search.shown = PAGE; (event.currentTarget as HTMLElement).closest('form')?.querySelector('input')?.focus(); }}><Icon name="close" size={14} /></button>{/if}<button class="btn plain">Search</button></span>
  <ScopePicker bind:value={() => search.scopes, (scopes) => change({ scopes })} />
  <button type="button" class="btn narrow" aria-expanded={filtering} onclick={() => { filtering = !filtering; }}>Filters{#if set}<span class="count">{set}</span>{/if}<Icon name="down" size={14} /></button>
</form>

<div class="columns">
  <aside aria-label="Filters" class={{ filtering }}><SearchSide {search} change={(filters) => change({ filters })} /></aside>
  <div class="main">
    <ActiveFilters filters={search.filters} type={search.type} onchange={(filters) => change({ filters })} />
    <div class="heading">
      <h2 class="trunc">{#if old}{search.query ? `Searching for “${search.query}”` : 'Searching'}{:else if found && !failed}{says}{:else}&nbsp;{/if}</h2>
      <span class="unseen" role="status">{old ? 'Searching' : found && !failed ? says : ''}</span>
      {#if !failed}<Waiting list={found?.alike ? alike : list} />{/if}
    </div>
    {#if read.error}<Trouble {read} />{:else if !found}<Trouble {read} />{/if}
    {#if found && !failed}
      {#each found.ranked?.degraded ?? [] as one}
        {#if one.signal === 'semantic' && off}
          <p class="note quiet">Searched by words. Embeddings are switched off.</p>
        {:else if one.reason === 'reembedding'}
          <p class="note"><Note tone="warn">Search by meaning may be incomplete<span class="quiet">: the embedding index is changing</span></Note></p>
        {:else}
          <p class="note"><Note tone="warn">{one.signal === 'semantic' ? 'Searched by words only, not by meaning' : `The search ran without ${one.signal}`}<span class="quiet">: {one.message ?? one.reason.replace(/_/g, ' ')}</span></Note></p>
        {/if}
      {/each}
      {#if leftOut}<p class="note"><Note tone="warn">{leftOut === 1 ? '1 record is left out' : `${leftOut} records are left out`}: <a href={to.list('check', 'evidence')}>changed evidence</a></Note></p>{/if}
      {#each warned.filter((one) => one.code !== 'insight_excluded') as one (one.message)}<p class="note"><Note tone="warn">{one.message}</Note></p>{/each}
      <div class={['rows', { old }]} aria-busy={old} {@attach found.alike ? alike.guard : list.guard}>
        {#if found.alike}<Pairs groups={alike.rows} {called} />
        {:else}
          {#each list.rows as record (record.id)}
            {const match = $derived(matches.get(record.id))}
            {const opened = $derived(search.open.includes(record.id))}
            {#if match}
              <RecordLine {record} {called} query={old ? undefined : found.ranked?.query} leave={chosen ? ['type'] : []}>
                {#snippet end()}<button class="btn link small why" aria-expanded={opened} onclick={() => toggle(record.id)}>Why here</button>{/snippet}
                {#snippet below()}{#if record.support && record.support !== 'supported'}<Note tone="warn"><span class="small">Its evidence has changed</span></Note>{/if}{#if opened}<Why {match} {without} />{/if}{/snippet}
              </RecordLine>
            {:else if check}
              <RecordLine {record} {called}>{#snippet below()}<Finding {check} {record} others={found.others} />{/snippet}</RecordLine>
            {:else}<RecordLine {record} {called} leave={chosen ? ['type'] : []} about={search.filters.entity?.key} />{/if}
          {/each}
        {/if}
      </div>
      {#if found.more}<p class="more"><button class="btn" onclick={() => { search.shown += PAGE; }}>More</button></p>{/if}
      {#if found.ranked}<Related matches={found.ranked.matches} open={search.open.includes('related')} onopen={() => toggle('related')} />{/if}
    {/if}
  </div>
</div>
{/if}

<style>
  form { display: flex; gap: 12px; }
  .ask { flex: 1; min-width: 0; display: flex; align-items: center; gap: 10px; height: 46px; padding: 0 7px 0 16px; background: var(--panel); border: 1px solid var(--field-border); border-radius: var(--r); color: var(--muted); }
  .ask:focus-within { outline: 2px solid var(--accent); outline-offset: -1px; }
  .ask input { flex: 1; min-width: 0; height: 100%; border: 0; outline: none; background: none; color: var(--text); font-size: 15px; }
  .ask input::-webkit-search-cancel-button { display: none; }
  form > :global(.scope-trigger), .narrow { height: 46px; padding: 0 16px; }
  .narrow { display: none; }
  .columns { display: grid; grid-template-columns: minmax(0, 1fr) 260px; gap: 56px; margin-top: 28px; align-items: start; }
  aside { grid-column: 2; grid-row: 1; display: flex; flex-direction: column; gap: 24px; min-width: 0; }
  .main { min-width: 0; }
  .heading { display: flex; align-items: baseline; gap: 12px; min-height: 28px; }
  .main > :global(ul) { margin-bottom: 12px; }
  .rows { margin: 4px -12px 0; }
  .rows.old { opacity: 0.35; }
  .note { padding: 4px 0; }
  .more { margin-top: 12px; }
  .why { font-size: 12.5px; font-weight: 400; line-height: 1.45; }
  @media (max-width: 1100px) { .columns { grid-template-columns: minmax(0, 1fr) 220px; gap: 32px; } }
  @media (max-width: 760px) {
    form { flex-wrap: wrap; gap: 8px; }
    .ask { flex-basis: 100%; }
    form > :global(.scope-trigger), .narrow { height: 34px; flex: 1; min-width: 0; padding: 0 12px; }
    .narrow { display: flex; }
    .columns { grid-template-columns: minmax(0, 1fr); gap: 16px; margin-top: 16px; }
    aside:not(.filtering) { display: none; }
    aside { grid-area: auto; padding-bottom: 16px; border-bottom: 1px solid var(--border); }
  }
</style>
