<script lang="ts">
  import { untrack } from 'svelte';
  import { to } from '../address';
  import { ask } from '../api';
  import { Hold, type Still } from '../hold.svelte';
  import Icon from '../parts/Icon.svelte';
  import Mark from '../parts/Mark.svelte';
  import PrivacyLabel from '../parts/PrivacyLabel.svelte';
  import Trouble from '../parts/Trouble.svelte';
  import Waiting from '../parts/Waiting.svelte';
  import { pins } from '../pins.svelte';
  import { place } from '../place.svelte';
  import { Read } from '../read.svelte';
  import { catalog, names, scopes } from '../store.svelte';
  import { sentences } from '../table/columns';
  import { parametersOf } from '../table/views.svelte';
  import { named } from '../title';
  import type { QueryResult } from '../types';

  /** The name of the view and, for one of a scope, that scope. */
  let { pin, still }: { pin: string; still: Still } = $props();
  const [name, scope] = $derived(pin.split(' '));
  const view = $derived(catalog.value?.views?.find((view) => view.name === name && (view.scope ?? '') === (scope ?? '')));
  /** It cannot run without what somebody has to choose first. */
  const asked = $derived(view && parametersOf(view, {}));
  const rows = new Read(async () => (view && view.implementation !== 'lua' && asked && !asked.missing.length
    ? ask<QueryResult>('query', { view: name, scopes: view.scope ? [view.scope] : ['*'], pin: true, limit: 5, ...(Object.keys(asked.values).length ? { parameters: asked.values } : {}) }) : undefined)).use(() => JSON.stringify([view, asked?.values]));
  const title = $derived(sentences(view?.description || name).first);
  const list = new Hold(() => rows.value?.items, (record) => record.id, untrack(() => still));
</script>

{#if !scope || scopes.value?.scopes?.some((row) => row.scope === scope && row.live !== undefined)}
<section>
  <div class="heading">
    {#if view}<h2 class="trunc"><a href={to.view(view)}>{title}</a></h2>{:else}<h2 class="trunc">{name}</h2>{/if}
    <span class="waiting"><Waiting {list} /></span>
    <button class="btn plain icon" onclick={() => pins.toggle(pin)} aria-label="Unpin {title}" title="Unpin"><Icon name="close" size={14} /></button>
  </div>
  {#if !view}<p class="quiet">This view is no longer available.</p>
  {:else if view.implementation === 'lua'}<p class="quiet">{view.available === false ? 'Lua execution is unavailable.' : 'Open the view to run it.'}</p>
  {:else if asked?.missing.length}<p class="quiet"><a href={to.view(view)}>Choose {asked.missing.map(([name]) => name).join(' and ')}</a></p>
  {:else if !rows.value}<Trouble read={rows} />
  {:else if !list.rows.length}<p class="quiet">No records</p>
  {:else}
    <ul>
      {#each list.rows as record (record.id)}
        {const title = $derived(names.title(named(record)))}
        <li><a href={place.recordHref(record.id)} data-sveltekit-reset="false"><Mark name={record.type ?? record.kind} /><span class="trunc title">{title.title}</span><PrivacyLabel scope={record.scope} /><span class="trunc quiet small rest">{title.rest}</span></a></li>
      {/each}
    </ul>
    {#if rows.value.next_cursor}<a class="small" href={to.view(view)}>All records</a>{/if}
  {/if}
</section>
{/if}

<style>
  .heading { display: flex; align-items: center; justify-content: space-between; gap: 8px; min-height: 30px; }
  h2 a { color: var(--text); }
  ul { margin: 2px -12px 0; }
  li a { display: flex; align-items: center; gap: 12px; min-height: 34px; padding: 0 12px; border-radius: var(--r); color: var(--text); }
  li a:hover { background: var(--hover); text-decoration: none; }
  .title { flex: 0 1 auto; font-weight: 500; }
  .rest { flex: 1 1 0; }
</style>
