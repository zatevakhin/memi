<script lang="ts">
  import { untrack } from 'svelte';
  import { to } from '../address';
  import { Hold } from '../hold.svelte';
  import Icon from '../parts/Icon.svelte';
  import Mark from '../parts/Mark.svelte';
  import Nothing from '../parts/Nothing.svelte';
  import Trouble from '../parts/Trouble.svelte';
  import Waiting from '../parts/Waiting.svelte';
  import { catalog, names, overview } from '../store.svelte';
  import { sentences } from './columns';
  // The questions this store can answer, and a table for each type of record.
  overview.use();
  let text = $state('');
  const MANY = 8;
  const views = $derived(catalog.value?.views ?? []);
  /** Of types only: a kind can have the name of a type. */
  const counts = $derived(new Map((overview.value?.record_types.items ?? []).filter((group) => group.type).map((group) => [group.type, group.records])));
  type Table = { name: string; href: string; count: number; about?: string };
  /** A store without types has its kinds instead, which Search lists. */
  const tables = $derived<Table[]>((names.types.size
    ? [...names.types.values()].map((type) => ({ name: type.name, href: to.table(type.name), count: counts.get(type.name) ?? 0, about: type.description }))
    : (overview.value?.record_types.items ?? []).map((group) => ({ name: group.kind, href: to.list('kind', group.kind), count: group.records, about: names.kinds.get(group.kind)?.description })))
    .sort((a, b) => b.count - a.count || (a.name < b.name ? -1 : 1)));
  const words = $derived(text.toLowerCase().split(/\s+/).filter(Boolean));
  const has = (...texts: (string | undefined)[]) => { const all = texts.join(' ').toLowerCase(); return words.every((word) => all.includes(word)); };
  const list = new Hold(() => catalog.value && views.filter((view) => has(view.name, view.description, ...Object.keys(view.parameters))), (view) => `${view.name} ${view.scope}`);
  const rows = new Hold(() => (catalog.value && overview.value ? tables.filter((table) => has(table.name, table.about)) : undefined), (table) => table.href);
  // What was typed is answered at once.
  $effect.pre(() => { void text; untrack(() => { list.apply(); rows.apply(); }); });
</script>

{#if !catalog.value || !overview.value}<h1 class="unseen">Views</h1><Trouble read={catalog.error ? catalog : overview} />
{:else if !views.length && !tables.length}<Nothing title="Views" line="Saved questions, and a table for each type of record."><a class="packages" href={to.packages}>Packages</a></Nothing>
{:else}
  {#if views.length + tables.length > MANY}
    <label class="find"><Icon name="search" /><input type="search" placeholder="Find a view or a table" aria-label="Find a view or a table" bind:value={text} autocomplete="off" spellcheck="false" /></label>
  {/if}
  <div class={['columns', { single: !views.length || !tables.length }]}>
    {#if views.length}
      <section class="views">
        <div class="heading"><h1>Views</h1><Waiting {list} /></div>
        <ul {@attach list.guard}>
          {#each list.rows as view (`${view.name} ${view.scope}`)}
            {const said = $derived(sentences(view.description || view.name))}
            <li><a href={to.view(view)} title={view.name}><span class="said"><span class="title">{said.first}</span>{#if said.rest}<span class="quiet small">{said.rest}</span>{/if}</span><span class="quiet small asks">{Object.keys(view.parameters).join(', ')}</span></a></li>
          {/each}
        </ul>
        {#if !list.rows.length}<p class="quiet">No view has these words</p>{/if}
      </section>
    {:else}<h1 class="unseen">Views</h1>{/if}
    <section class="tables">
      {#if tables.length}
        <div class="heading"><h2>{names.types.size ? 'Tables' : 'Records'}</h2><Waiting list={rows} /></div>
        <ul {@attach rows.guard}>{#each rows.rows as table (table.href)}<li><a href={table.href} title={table.about}><Mark name={table.name} /><span class="trunc">{table.name}</span>{#if !views.length && table.about}<span class="trunc quiet small about">{table.about}</span>{/if}<span class="count">{table.count}</span></a></li>{/each}</ul>
        {#if !rows.rows.length}<p class="quiet">No table has these words</p>{/if}
      {/if}
      {#if !views.length}<p class="quiet none">This store has no saved views.</p>{/if}
      <p class="end"><a class="small packages" href={to.packages}>Packages</a></p>
    </section>
  </div>
{/if}

<style>
  .find { display: flex; align-items: center; gap: 10px; max-width: 420px; height: 38px; padding: 0 12px; margin-bottom: 24px; background: var(--panel); border: 1px solid var(--field-border); border-radius: var(--r); color: var(--muted); }
  .find:focus-within { outline: 2px solid var(--accent); outline-offset: -1px; }
  input { flex: 1; min-width: 0; height: 100%; border: 0; outline: none; background: none; color: var(--text); }
  .columns { display: grid; grid-template-columns: minmax(0, 1fr) 300px; gap: 36px 64px; align-items: start; }
  .single { grid-template-columns: minmax(0, 720px); }
  .heading { display: flex; align-items: baseline; justify-content: space-between; gap: 8px; min-height: 28px; }
  h1 { font-size: 16px; }
  ul { margin: 4px -12px 0; }
  a { color: var(--text); }
  li a { display: flex; align-items: center; gap: 12px; min-height: 36px; padding: 6px 12px; border-radius: var(--r); }
  li a:hover { background: var(--hover); text-decoration: none; }
  .said { display: flex; flex-direction: column; min-width: 0; }
  .title { font-weight: 500; }
  .asks { margin-left: auto; text-align: right; flex: none; max-width: 40%; }
  .tables li a { min-height: 32px; padding-block: 0; gap: 10px; }
  .count { margin-left: auto; }
  .about { flex: 0 1 auto; }
  .packages { color: var(--accent); }
  .end { margin-top: 6px; }
  .none { margin-top: 24px; }
  @media (max-width: 1100px) { .columns { grid-template-columns: minmax(0, 1fr) 250px; column-gap: 40px; } .single { grid-template-columns: minmax(0, 1fr); } }
  @media (max-width: 760px) { .columns { grid-template-columns: minmax(0, 1fr); } }
</style>
