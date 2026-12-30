<script lang="ts">
  import { untrack } from 'svelte';
  import { to } from '../address';
  import { ApiError, ask } from '../api';
  import { namesIn } from '../entities';
  import { Hold } from '../hold.svelte';
  import { Late } from '../late.svelte';
  import { firstOf, type Page } from '../pages';
  import Icon from '../parts/Icon.svelte';
  import PrivacyLabel from '../parts/PrivacyLabel.svelte';
  import PrivacyNotice from '../parts/PrivacyNotice.svelte';
  import RecordLine from '../parts/RecordLine.svelte';
  import ScopePicker from '../parts/ScopePicker.svelte';
  import Trouble from '../parts/Trouble.svelte';
  import Waiting from '../parts/Waiting.svelte';
  import { pins } from '../pins.svelte';
  import { Read } from '../read.svelte';
  import { scopeRequest } from '../scopes';
  import { PAGE } from '../search/searches.svelte';
  import { names } from '../store.svelte';
  import type { CatalogResult, ComputedResult, Memory, Overview, ViewDef } from '../types';
  import Choices from './Choices.svelte';
  import { sentences } from './columns';
  import Parameter from './Parameter.svelte';
  import RecordTable from './RecordTable.svelte';
  import { askedOf, parametersOf, type Given } from './views.svelte';

  let { view }: { view: ViewDef } = $props();
  const asked = $derived(askedOf(view));
  const selection = $derived(view.scope ? { scopes: [view.scope] } : scopeRequest(asked.scopes));
  const { values, missing } = $derived(parametersOf(view, asked.given));
  const computed = $derived(view.implementation === 'lua');
  const request = $derived({ view: view.name, ...selection, ...(Object.keys(values).length ? { parameters: values } : {}) });
  const scopeQuestion = $derived(JSON.stringify(selection));
  const omitted = new Read(async () => {
    const asked = scopeQuestion;
    const { warnings } = await ask<Pick<Overview, 'warnings'>>('overview', selection);
    return { asked, warnings };
  }).use(() => scopeQuestion);
  const about = $derived(JSON.stringify([request, view.version, computed, view.available]));
  const question = $derived(JSON.stringify([about, missing.length, asked.shown, names.types.size]));

  const notFound = (error: unknown, name: string) => error instanceof ApiError && error.code === 'not_found' && error.details?.view === name;
  type Answer = Page & { question: string; /** The question without how many rows. */ about: string; type?: string; called: [string, string | null][]; unavailable?: true };
  const read = new Read<Answer | undefined>(async () => {
    if (computed || missing.length) return undefined;
    const now = { question, about };
    const name = view.name;
    const [page, full] = await Promise.all([
      firstOf('query', request, asked.shown).catch((error) => { if (!notFound(error, name)) throw error; }),
      // Only the definition of the view itself says which type its columns belong to.
      ask<CatalogResult>('catalog', { view: name, ...(view.scope ? { scope: view.scope } : {}) }).catch(() => ({ views: [] })),
    ]);
    if (!page) return { ...now, items: [], more: false, called: [], unavailable: true };
    const type = full.views?.[0]?.query?.type ?? page.items[0]?.type ?? undefined;
    return { ...page, ...now, type, called: await namesIn(page.items, names.types) };
  }).use(() => question);

  let runOn = $state('');
  let pending = $state(false);
  let runNumber = 0;
  const program = new Read(async () => {
    const forQuestion = about;
    const { view: name } = request;
    const result = await ask<ComputedResult>('query', { ...request, max_answer_bytes: 1048576 }).catch((error) => { if (!notFound(error, name)) throw error; });
    if (!result) return { forQuestion, result: undefined };
    if (!Object.hasOwn(result, 'value')) throw new Error('The computed view has changed.');
    return { forQuestion, result };
  });
  const completed = $derived(program.value?.forQuestion === about ? program.value : undefined);
  const result = $derived(completed?.result);
  async function run() {
    const number = ++runNumber;
    runOn = about;
    pending = true;
    await program.again();
    if (number === runNumber) pending = false;
  }
  const source = new Read(async () => {
    const detail = await ask<CatalogResult>('catalog', { view: view.name, scope: view.scope });
    return detail.views?.[0];
  });

  const answer = $derived(missing.length ? undefined : read.value);
  // Rows for other parameters are no answer to these.
  const late = new Late(() => Boolean(answer) && answer?.about !== about && !read.error);
  const list = new Hold<Memory>(() => answer?.items, (record) => record.id);
  // By itself, or every new answer to the same question would run the effect and move the rows.
  const answered = $derived(answer?.question);
  $effect.pre(() => { void answered; untrack(list.apply); });
  const type = $derived(answer?.type ? names.types.get(answer.type) : undefined);
  const said = $derived(sentences(view.description || view.name));
  const pin = $derived(view.scope ? `${view.name} ${view.scope}` : view.name);
  const pinned = $derived(pins.names.includes(pin));
  function set(name: string, given?: Given) {
    const { [name]: _, ...others } = asked.given;
    asked.given = given ? { ...others, [name]: given } : others;
    asked.shown = PAGE;
    runOn = '';
  }
</script>

<PrivacyNotice warnings={result ? result.warnings : answer?.about === about && !answer.unavailable ? answer.warnings : omitted.value?.asked === scopeQuestion ? omitted.value?.warnings : undefined} />
<nav class="small"><a href={to.views}>Views</a></nav>
<div>
  <div class="heading">
    <h1 class="wrap">{said.first}</h1>
    <button class="btn" aria-pressed={pinned} aria-label={pinned ? 'Unpin from Home' : 'Pin to Home'} onclick={() => pins.toggle(pin)}><Icon name="pin" />{pinned ? 'Pinned' : 'Pin'}</button>
  </div>
  {#if said.rest}<p class="quiet rest">{said.rest}</p>{/if}
  <p class="small facts"><code class="quiet">{view.name}</code>{#if computed}<span class="quiet">Computed view</span>{/if}{#if view.package}<a href={to.reference(view.package, 'view', view.name)}>Definition</a>{:else if view.scope}<span class="quiet">{view.scope}</span><PrivacyLabel scope={view.scope} />{/if}</p>
  {#if computed && view.scope}
    {#key view.version}<details ontoggle={(event) => { if (event.currentTarget.open) void source.again(); }}>
      <summary>Source</summary>
      {#if source.value?.lua !== undefined && source.value.version === view.version && !source.error}<pre>{source.value.lua}</pre>{:else}<Trouble read={source} />{/if}
    </details>{/key}
  {/if}

  {#if view.available === false}
    <p class="quiet status">Lua execution is unavailable.</p>
  {:else}
  <div class="form">
    {#each Object.entries(view.parameters) as [name, def] (name)}<Parameter {name} {def} given={asked.given[name]} {selection} onchange={(given) => set(name, given)} />{/each}
    {#if !view.scope}<div class="scopes"><ScopePicker bind:value={() => asked.scopes, (scopes) => { asked.scopes = scopes; asked.shown = PAGE; runOn = ''; }} /></div>{/if}
    {#if computed}<button class="btn" disabled={missing.length > 0} onclick={run}>Run</button>{/if}
  </div>

  {#if missing.length}
    {#key missing[0][0]}<Choices name={missing[0][0]} def={missing[0][1]} {selection} onchoose={(given) => set(missing[0][0], given)} />{/key}
  {:else if computed}
    {#if runOn === about}
      {#if pending}<p class="quiet" role="status">Running...</p>
      {:else if program.error || !completed}<Trouble read={program} />
      {:else if !result}<p class="quiet status">This view is not available in the selected scopes.</p>
      {:else}
        <section aria-label="Computed result">
          <h2>Result</h2>
          <pre>{JSON.stringify(result.value, null, 2)}</pre>
          {#each result.warnings.filter(({ code }) => code !== 'privacy') as warning}<p class="small quiet">{warning.message}</p>{/each}
        </section>
      {/if}
    {/if}
  {:else if !answer || read.error}<Trouble {read} />
  {:else}
    <div class="count-line"><h2 class={{ old: late.now }}>{answer.more ? `First ${list.rows.length}` : list.rows.length || 'No'} {list.rows.length === 1 && !answer.more ? 'record' : 'records'}</h2><Waiting {list} /></div>
    <div class={{ old: late.now }} aria-busy={late.now} {@attach list.guard}>
      {#if type && list.rows.length}
        <RecordTable label={said.first} records={list.rows} {type} called={answer.called} columns={view.columns?.length ? view.columns : Object.keys(type.fields).filter((name) => answer.items.some((record) => record.fields[name] !== undefined))} fixed={Boolean(view.columns?.length)} />
      {:else}<div class="lines">{#each list.rows as record (record.id)}<RecordLine {record} called={new Map(answer.called)} />{/each}</div>{/if}
    </div>
    {#if answer.more}<p class="more"><button class="btn" onclick={() => { asked.shown += PAGE; }}>More</button></p>{/if}
  {/if}
  {/if}
</div>

<style>
  nav { margin-bottom: 8px; }
  .heading { display: flex; align-items: flex-start; justify-content: space-between; gap: 24px; }
  h1 { max-width: 760px; }
  .rest { margin-top: 4px; max-width: 760px; }
  .facts { display: flex; flex-wrap: wrap; gap: 4px 16px; margin-top: 6px; }
  .form { display: flex; flex-wrap: wrap; align-items: flex-end; gap: 12px 16px; margin: 20px 0 24px; }
  .scopes { margin-left: auto; }
  .count-line { display: flex; align-items: baseline; gap: 12px; min-height: 28px; margin-bottom: 4px; }
  .old { opacity: 0.35; }
  .lines { margin: 0 -12px; }
  .more, .status, details { margin-top: 14px; }
  summary { cursor: pointer; }
  pre { margin: 6px 0 0; padding: 10px 12px; max-width: 100%; overflow-wrap: anywhere; white-space: pre-wrap; font: 12.5px/1.5 var(--mono); background: var(--subtle); border-radius: var(--r-s); }
  @media (max-width: 760px) { .form :global(.parameter) { width: 100%; } .scopes { margin-left: 0; } }
</style>
