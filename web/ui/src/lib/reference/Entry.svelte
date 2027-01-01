<script lang="ts">
  import { slide } from 'svelte/transition';
  import { to } from '../address';
  import { ask } from '../api';
  import Icon from '../parts/Icon.svelte';
  import Mark from '../parts/Mark.svelte';
  import type { CatalogResult } from '../types';
  import { hasDetails, type Definition, type Use } from './definitions';
  import Fields from './Fields.svelte';
  import Settings from './Settings.svelte';
  import { settingsOf } from './settings';
  // One definition: a line, and below it the technical details once it is opened.
  type Props = { id: string; definition: Definition; use?: Use; shown: boolean; /** The address led here. */ named: boolean; still: boolean; onturn: () => void };
  let { id, definition, use, shown, named, still, onturn }: Props = $props();
  const { sort, name, def } = $derived(definition);
  const more = $derived(hasDetails(definition, use));
  const thing = $derived(sort === 'entity' ? ['entity', 'entities'] : ['record', 'records']);
  const unused = $derived(use?.count === 0 && !use.typed);

  let body = $state<{ version?: number; text: string }>();
  let failure = $state<string>();
  async function inspect() {
    if (definition.sort !== 'view' && definition.sort !== 'operation') return;
    const { sort, name, def } = definition;
    failure = undefined;
    try {
      const answer = await ask<CatalogResult>('catalog', { [sort]: name, ...(def.scope ? { scope: def.scope } : {}) });
      const detail = (sort === 'operation' ? answer.operations : answer.views)?.[0];
      const text = detail?.lua ?? JSON.stringify(detail?.query, null, 2);
      if (text !== undefined) body = { version: detail?.version, text };
    } catch (error) { failure = (error as Error).message; }
  }
</script>

{#snippet label()}{#if sort === 'type' || sort === 'kind' || sort === 'entity'}<Mark {name} />{/if}<span class="wrap">{name}</span>{/snippet}

<li {id} class={{ named, unused }}>
  <div class={['line', { more }]}>
    {#if more}<button class="name" aria-expanded={shown} onclick={onturn}><span class={['fold', { shown }]}><Icon name="chevron" size={14} /></span>{@render label()}</button>
    {:else}<span class="name"><span class="fold"></span>{@render label()}</span>{/if}
    <span class="quiet wrap about">{def.description}{#if sort === 'operation' && def.scope}{' '}<span class="small">for {def.scope}</span>{/if}</span>
    <span class="use small">
      {#if sort === 'view'}<a href={to.view(def)}>Open</a>
      {:else if use}
        {#if use.typed && use.types?.length === 1}<a href={use.types[0].href} title="Records with the type {use.types[0].name}">{use.typed} typed</a>
        {:else if use.typed}<span class="quiet through">{use.typed} typed</span>{/if}
        {#if use.count}<a href={use.href} aria-label="{use.count} {thing[use.count === 1 ? 0 : 1]}">{use.count}</a>
        {:else if use.count === undefined}<a href={use.href} title="This store has too many groups to count them all">List</a>
        {:else if !use.typed}<span class="quiet">0</span>{/if}
      {/if}
    </span>
  </div>
  {#if more && shown}
    <div class="details" transition:slide={{ duration: still ? 0 : 120 }}>
      {#if definition.sort === 'kind'}
        <dl><dt>Types</dt><dd class="types">{#each use?.types ?? [] as type (type.name)}<a class="wrap" href={type.href}>{type.name} <span class="count">{type.count}</span></a>{/each}</dd></dl>
      {:else if definition.sort === 'type'}
        <dl><dt>Kind</dt><dd>{definition.def.kind}</dd><dt>Behavior</dt><dd>{definition.def.behavior}</dd></dl>
        {const settings = $derived(settingsOf(definition.def))}
        {#if Object.keys(definition.def.fields).length}<h4>Fields</h4><Fields fields={definition.def.fields} identity={definition.def.identity} />{/if}
        {#if settings.length}<h4>Settings</h4><Settings rows={settings} />{/if}
      {:else if definition.sort === 'entity'}
        <dl>
          {#if definition.def.case}<dt>Case</dt><dd>{definition.def.case}</dd>{/if}
          {#if definition.def.pattern}<dt>Keys like</dt><dd><code class="wrap">{definition.def.pattern}</code></dd>{/if}
          {#if definition.def.examples?.length}<dt>Such as</dt><dd class="wrap">{definition.def.examples.join(', ')}</dd>{/if}
        </dl>
      {:else if definition.sort === 'relation'}
        <dl>
          {#if definition.def.inverse}<dt>Read backwards</dt><dd class="wrap">{definition.def.inverse}</dd>{/if}
          {#if definition.def.roles?.length}<dt>Roles</dt><dd class="wrap">{definition.def.roles.join(', ')}</dd>{/if}
        </dl>
      {:else if definition.sort === 'view' || definition.sort === 'operation'}
        {#if definition.def.implementation === 'lua'}
          <dl><dt>{definition.sort === 'operation' ? 'Operation' : 'Computed view'}</dt><dd>{definition.def.available === false ? 'Unavailable (Lua execution disabled)' : 'Available'}</dd></dl>
        {/if}
        {#if definition.def.columns?.length}<dl><dt>Columns</dt><dd class="wrap">{definition.def.columns.join(', ')}</dd></dl>{/if}
        {#if Object.keys(definition.def.parameters).length}<h4>Parameters</h4><Fields fields={definition.def.parameters} />{/if}
        {#if failure}<p class="quiet" role="alert">{failure}</p>{/if}
        {#if body && body.version === definition.def.version}<pre>{body.text}</pre>{:else}<button class="btn link small query" onclick={inspect}>{definition.def.implementation === 'lua' ? 'Source' : 'Query'}</button>{/if}
      {/if}
    </div>
  {/if}
</li>

<style>
  li { border-radius: var(--r); scroll-margin-top: calc(var(--top) + 8px); }
  .named { background: var(--accent-soft); }
  .line { position: relative; display: grid; grid-template-columns: var(--name) minmax(0, 1fr) minmax(64px, auto); column-gap: 20px; align-items: baseline; padding: 5px 12px; border-radius: var(--r); }
  .more:hover { background: var(--hover); }
  .name { display: flex; align-items: flex-start; gap: 10px; min-width: 0; padding: 0; border: 0; background: none; color: var(--text); font-weight: 500; text-align: left; }
  /* The whole line opens the entry; the link at its end stays above it. */
  button.name::after { content: ''; position: absolute; inset: 0; border-radius: var(--r); }
  button.name:focus-visible { outline: none; }
  button.name:focus-visible::after { outline: 2px solid var(--accent); outline-offset: -2px; }
  .name > :global(.mark) { margin-top: 1px; }
  .name > .wrap { align-self: baseline; }
  .fold { flex: none; width: 14px; height: 14px; margin-top: 3px; color: var(--muted); transition: transform 0.12s; }
  .fold.shown { transform: rotate(90deg); }
  .use { display: flex; justify-content: flex-end; gap: 10px; font-variant-numeric: tabular-nums; }
  .use > :not(.through) { position: relative; z-index: 1; }
  .unused .name { color: var(--muted); font-weight: 400; }
  .unused .name > :global(.mark) { opacity: 0.5; }
  .details { display: flex; flex-direction: column; gap: 8px; padding: 4px 12px 16px 36px; font-size: 13px; }
  dl { display: grid; grid-template-columns: calc(var(--name) - 24px) minmax(0, 1fr); gap: 5px 20px; }
  dt { color: var(--muted); }
  .types { display: flex; flex-wrap: wrap; gap: 4px 16px; }
  h4 { margin: 4px 0 -2px; font-size: 13px; font-weight: 600; }
  .query { align-self: flex-start; }
  pre { margin: 0; padding: 10px 12px; white-space: pre-wrap; overflow-wrap: anywhere; font: 12.5px/1.5 var(--mono); background: var(--subtle); border-radius: var(--r-s); }
  @media (max-width: 760px) {
    .line { grid-template-columns: minmax(0, 1fr) auto; column-gap: 12px; padding-block: 6px; }
    .about { grid-row: 2; grid-column: 1 / 3; padding-left: 24px; }
    dl { grid-template-columns: 110px minmax(0, 1fr); gap: 4px 12px; }
  }
</style>
