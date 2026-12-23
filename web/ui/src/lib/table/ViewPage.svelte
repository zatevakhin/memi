<script lang="ts">
  import { untrack } from 'svelte';
  import { to } from '../address';
  import { ask } from '../api';
  import { namesIn } from '../entities';
  import { Hold } from '../hold.svelte';
  import { Late } from '../late.svelte';
  import { firstOf, type Page } from '../pages';
  import Icon from '../parts/Icon.svelte';
  import RecordLine from '../parts/RecordLine.svelte';
  import ScopePicker from '../parts/ScopePicker.svelte';
  import Trouble from '../parts/Trouble.svelte';
  import Waiting from '../parts/Waiting.svelte';
  import { pins } from '../pins.svelte';
  import { Read } from '../read.svelte';
  import { selectionPatterns } from '../scopes';
  import { PAGE } from '../search/searches.svelte';
  import { names, overview } from '../store.svelte';
  import type { CatalogResult, Memory, ViewDef } from '../types';
  import Choices from './Choices.svelte';
  import { sentences } from './columns';
  import Parameter from './Parameter.svelte';
  import RecordTable from './RecordTable.svelte';
  import { askedOf, parametersOf, type Given } from './views.svelte';

  let { view }: { view: ViewDef } = $props();
  overview.use();
  const asked = $derived(askedOf(view));
  const scopes = $derived(view.scope ? [view.scope] : selectionPatterns(asked.scopes));
  const { values, missing } = $derived(parametersOf(view, asked.given));
  const about = $derived(JSON.stringify([view.name, scopes, values]));
  const question = $derived(JSON.stringify([about, missing.length, asked.shown, names.types.size]));

  type Answer = Page & { question: string; /** The question without how many rows. */ about: string; type?: string; called: [string, string | null][] };
  const read = new Read<Answer | undefined>(async () => {
    if (missing.length) return undefined;
    const now = { question, about };
    const [page, full] = await Promise.all([
      firstOf('query', { view: view.name, scopes, ...(Object.keys(values).length ? { parameters: values } : {}) }, asked.shown),
      // Only the definition of the view itself says which type its columns belong to.
      ask<CatalogResult>('catalog', { view: view.name, ...(view.scope ? { scope: view.scope } : {}) }).catch(() => ({ views: [] })),
    ]);
    const type = (full.views?.[0] as { query?: { type?: string } } | undefined)?.query?.type ?? page.items[0]?.type ?? undefined;
    return { ...page, ...now, type, called: await namesIn(page.items, names.types) };
  }).use(() => question);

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
  }
</script>

<nav class="small"><a href={to.views}>Views</a></nav>
<div>
  <div class="heading">
    <h1 class="wrap">{said.first}</h1>
    <button class="btn" aria-pressed={pinned} aria-label={pinned ? 'Unpin from Home' : 'Pin to Home'} onclick={() => pins.toggle(pin)}><Icon name="pin" />{pinned ? 'Pinned' : 'Pin'}</button>
  </div>
  {#if said.rest}<p class="quiet rest">{said.rest}</p>{/if}
  <p class="small facts"><code class="quiet">{view.name}</code>{#if view.package}<a href={to.reference(view.package, 'view', view.name)}>Definition</a>{:else if view.scope}<span class="quiet">{view.scope}</span>{/if}</p>

  <div class="form">
    {#each Object.entries(view.parameters) as [name, def] (name)}<Parameter {name} {def} given={asked.given[name]} scopes={view.scope ? scopes : undefined} onchange={(given) => set(name, given)} />{/each}
    {#if !view.scope}<div class="scopes"><ScopePicker bind:value={() => asked.scopes, (scopes) => { asked.scopes = scopes; asked.shown = PAGE; }} /></div>{/if}
  </div>

  {#if missing.length}
    {#key missing[0][0]}<Choices name={missing[0][0]} def={missing[0][1]} scopes={view.scope ? scopes : undefined} onchoose={(given) => set(missing[0][0], given)} />{/key}
  {:else if !answer || (read.error && answer.question !== question)}<Trouble {read} />
  {:else}
    <div class="count-line"><h2 class={{ old: late.now }}>{answer.more ? `First ${list.rows.length}` : list.rows.length || 'No'} {list.rows.length === 1 && !answer.more ? 'record' : 'records'}</h2><Waiting {list} /></div>
    <div class={{ old: late.now }} aria-busy={late.now} {@attach list.guard}>
      {#if type && list.rows.length}
        <RecordTable label={said.first} records={list.rows} {type} called={answer.called} columns={view.columns?.length ? view.columns : Object.keys(type.fields).filter((name) => answer.items.some((record) => record.fields[name] !== undefined))} fixed={Boolean(view.columns?.length)} />
      {:else}<div class="lines">{#each list.rows as record (record.id)}<RecordLine {record} called={new Map(answer.called)} />{/each}</div>{/if}
    </div>
    {#if answer.more}<p class="more"><button class="btn" onclick={() => { asked.shown += PAGE; }}>More</button></p>{/if}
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
  .more { margin-top: 14px; }
  @media (max-width: 760px) { .form :global(.parameter) { width: 100%; } .scopes { margin-left: 0; } }
</style>
