<script lang="ts">
  import { untrack } from 'svelte';
  import { goto } from '$app/navigation';
  import { to } from '../address';
  import type { Line } from '../changes';
  import { noFilters, type Check } from '../filters';
  import { keyName } from '../title';
  import { Hold, Still } from '../hold.svelte';
  import ChangeLine from '../home/ChangeLine.svelte';
  import Icon from '../parts/Icon.svelte';
  import Mark from '../parts/Mark.svelte';
  import RecordSaid from '../parts/RecordSaid.svelte';
  import Trouble from '../parts/Trouble.svelte';
  import Waiting from '../parts/Waiting.svelte';
  import { place } from '../place.svelte';
  import Finding from '../search/Finding.svelte';
  import RecordLine from '../parts/RecordLine.svelte';
  import { searches } from '../search/searches.svelte';
  import { catalog, names, overview } from '../store.svelte';
  import { sentences } from '../table/columns';
  import { fillIn, takes } from '../table/views.svelte';
  import type { ViewDef } from '../types';
  import EntityRecords from './EntityRecords.svelte';
  import EntityRelationsList from './EntityRelations.svelte';
  import { FEW, visited } from './visited.svelte';

  /** `at` is the key in the address; it may be an alias. */
  let { at }: { at: string } = $props();
  overview.use();
  // svelte-ignore state_referenced_locally (the page is made anew for another entity)
  const state = visited(at);
  const { read, changes, relations } = state;
  read.use(() => String(names.types.size));
  changes.use(() => String(state.shown));
  relations.use(() => String(state.limit));

  const page = $derived(read.value);
  const entity = $derived(page?.entity);
  const title = $derived(entity ? entity.name || keyName(entity.key) : keyName(at));
  const views = $derived(entity ? (catalog.value?.views ?? []).flatMap((view) => takes(view, entity.type).slice(0, 1).map((parameter) => ({ view, parameter }))) : []);

  // The lists stand above each other, so they hold still together while the pointer is on any of them.
  const still = new Still();
  const groups = new Hold(() => page?.groups, (group) => `${group.type} ${group.kind}`, still);
  const beside = new Still();
  const checked = new Hold(() => page?.found, ({ check, records }) => `${check} ${records.map((record) => record.id).join()}`, beside);
  const known = new Hold(() => page?.known, (record) => record.id, still);
  const related = new Hold(() => relations.value && (relations.value.total ? ['relations'] : []), (one) => one, still);
  /** What has no heading of its own to say so waits beside the records. */
  const parts = [groups, known, related, checked];
  const above = { get waiting() { return parts.reduce((sum, list) => sum + list.waiting, 0); }, apply: () => { for (const list of parts) list.apply(); } };

  const lines = new Hold<Line>(() => changes.value?.lines, (line) => line.key, still);
  // What the reader asked for comes at once.
  const lengthened = $derived(changes.value?.asked);
  $effect.pre(() => { void lengthened; untrack(lines.apply); });

  const ready = $derived(page && changes.value && relations.value);

  function openView(view: ViewDef, parameter: string) {
    if (entity) fillIn(view, parameter, { value: entity.key, called: entity.name ?? undefined });
  }
  function openCheck(event: MouseEvent, check: Check) {
    if (!entity) return;
    event.preventDefault();
    const target = `/search/check/${check}`;
    searches.give(target, { filters: { ...noFilters, check, entity: { key: entity.key, name: title } } });
    void goto(`#${target}`);
  }
  const heading: Record<Check, string> = { incomplete: 'Incomplete', evidence: 'Changed evidence', 'near-duplicates': 'Near-duplicates', embedding: 'Not embedded' };
</script>

{#if read.error?.code === 'not_found'}
  <h1>Not found</h1>
  <p class="quiet gone">The store has nothing about <code class="wrap">{at}</code>.</p>
{:else if !ready || !page || !entity}<h1 class="unseen">{keyName(at)}</h1><Trouble read={read.error ? read : changes.error ? changes : relations} />
{:else}
  <div class="heading">
    <div class="name">
      <h1><Mark name={entity.type} size={24} /><span class="wrap">{title}</span></h1>
      <p class="facts small"><a href={to.group('entity-type', entity.type)}>{entity.type}</a><code class="quiet wrap">{entity.key}</code>{#if entity.aliases.length}<span class="quiet wrap">Also {entity.aliases.map(keyName).join(', ')}</span>{/if}</p>
    </div>
    <a class="btn" href={to.node('entity', entity.key)}><Icon name="graph" />Show in Graph</a>
  </div>
  {#if entity.description}<p class="about wrap">{entity.description}</p>{/if}

  <div class="columns">
    <div class="main" {@attach still.guard}>
      {#if known.rows.length}
        <section class="known" aria-label="What is known">{#each known.rows as record (record.id)}<div class="one"><RecordSaid {record} called={new Map(page.called)} brief of={{ key: entity.key, title }} heading="h2" /><a class="small" href={place.recordHref(record.id)} data-sveltekit-reset="false">History and details</a></div>{/each}</section>
      {/if}
      <section aria-labelledby="records">
        <div class="row"><h2 id="records">Records <span class="count">{entity.live}</span></h2><Waiting list={above} /></div>
        {#each groups.rows as group (`${group.type} ${group.kind}`)}<EntityRecords {entity} {group} {still} listed={state.listed(group, entity.key, groups.rows.length === 1 ? 12 : 5)} />
        {:else}<p class="quiet">No current records</p>{/each}
      </section>
      {#if relations.value && related.rows.length}
        <section aria-labelledby="relations"><EntityRelationsList found={relations.value} {still} onmore={() => { state.limit += 50; }} /></section>
      {/if}
      <section aria-labelledby="happened">
        <div class="row"><h2 id="happened">What happened</h2><Waiting list={lines} /></div>
        <div class="rows">{#each lines.rows as line (line.key)}<ChangeLine {line} scope />{:else}<p class="quiet none">No changes recorded.</p>{/each}</div>
        {#if changes.value?.more}<button class="btn link" onclick={() => { state.shown += 30; }}>Earlier</button>{/if}
      </section>
    </div>
    {#if checked.rows.length || views.length}
      <aside {@attach beside.guard}>
        {#each checked.rows as { check, records } (check)}
          <section>
            <h2 class={['found', { quiet: check === 'near-duplicates' }]}><Icon name={check === 'near-duplicates' ? 'copy' : 'warning'} />{heading[check]}</h2>
            <div class="rows">{#each records.slice(0, FEW) as record (record.id)}{#if check === 'near-duplicates'}<RecordLine {record} leave={['type', 'scope']} says="" time={false} />{:else}<RecordLine {record} leave={['type', 'scope']} says="" time={false}>{#snippet below()}<Finding {check} {record} others={page.others} />{/snippet}</RecordLine>{/if}{/each}</div>
            {#if records.length > FEW || check === 'near-duplicates'}<a class="small" href={to.list('check', check)} onclick={(event) => openCheck(event, check)}>{check === 'near-duplicates' ? 'Compare' : 'All'}</a>{/if}
          </section>
        {/each}
        {#if views.length}
          <section>
            <h2>Views</h2>
            <ul>{#each views as { view, parameter } (`${view.name} ${view.scope}`)}<li><a href={to.view(view)} title={view.name} onclick={() => openView(view, parameter)}>{sentences(view.description || view.name).first}</a></li>{/each}</ul>
          </section>
        {/if}
      </aside>
    {/if}
  </div>
{/if}

<style>
  .heading { display: flex; align-items: flex-start; justify-content: space-between; gap: 16px; }
  .name { min-width: 0; }
  h1 { display: flex; align-items: center; gap: 12px; }
  .facts { display: flex; flex-wrap: wrap; gap: 2px 16px; margin-top: 6px; }
  .about { margin-top: 12px; max-width: 760px; }
  .gone { margin-top: 8px; }
  .columns { display: grid; grid-template-columns: minmax(0, 1fr) 300px; gap: 36px 64px; margin-top: 28px; align-items: start; }
  .columns:not(:has(aside)) { grid-template-columns: minmax(0, 820px); }
  .main, aside { display: flex; flex-direction: column; gap: 32px; min-width: 0; }
  aside { gap: 28px; }
  h2 .count { font-weight: 400; margin-left: 4px; }
  .known { display: flex; flex-direction: column; gap: 20px; }
  .one { display: flex; flex-direction: column; gap: 12px; max-width: 760px; }
  .known :global(.title) { font-size: 16px; }
  .rows { margin: 4px -12px 0; }
  .none { padding: 4px 12px; }
  .row { justify-content: space-between; }
  aside h2 { font-size: 14px; }
  .found { display: flex; align-items: center; gap: 8px; color: var(--warn); }
  .found.quiet { color: var(--muted); }
  aside :global(.title) { white-space: normal; display: -webkit-box; -webkit-line-clamp: 2; line-clamp: 2; -webkit-box-orient: vertical; }
  ul { margin: 4px -12px 0; }
  li a { display: block; padding: 7px 12px; border-radius: var(--r); color: var(--text); }
  li a:hover { background: var(--hover); text-decoration: none; }
  @media (max-width: 1100px) { .columns { grid-template-columns: minmax(0, 1fr) 250px; column-gap: 40px; } }
  @media (max-width: 760px) {
    .columns, .columns:not(:has(aside)) { grid-template-columns: minmax(0, 1fr); }
    .heading .btn { width: 30px; padding: 0; font-size: 0; gap: 0; flex: none; }
  }
</style>
