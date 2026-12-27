<script lang="ts">
  import { tick, untrack } from 'svelte';
  import { slide } from 'svelte/transition';
  import { goto } from '$app/navigation';
  import { to, unpart, type DefinitionSort } from '../address';
  import Icon from '../parts/Icon.svelte';
  import Trouble from '../parts/Trouble.svelte';
  import { place } from '../place.svelte';
  import { catalog, overview } from '../store.svelte';
  import { byEnds, definitionsOf, inDetails, matches, sorts, useOf, type Definition } from './definitions';
  import Entry from './Entry.svelte';
  import ReadyMade from './ReadyMade.svelte';

  overview.use();
  const [pkg, sort, name] = $derived(place.path.split('/').slice(2).map(unpart));
  let text = $state('');
  const words = $derived(text.toLowerCase().split(/\s+/).filter(Boolean));
  const packages = $derived((catalog.value?.packages ?? []).map((one) => {
    const all = definitionsOf(catalog.value!, one.name);
    // A package that is found by its own name shows what it defines.
    const whole = words.every((word) => `${one.name}\n${one.description}`.toLowerCase().includes(word));
    return { ...one, all, found: whole ? all : all.filter((definition) => matches(definition, words)) };
  }).filter((one) => !words.length || one.found.length));

  const local = $derived((catalog.value?.operations ?? []).filter((def) => def.scope).map((def) => ({ sort: 'operation' as const, name: def.name, def })).filter((def) => matches(def, words)));
  let open = $state.raw<string[]>([]);
  /** Entries somebody opened or closed. The others are open while the filter finds something in their details. */
  let turned = $state.raw<Record<string, boolean>>({});
  let named = $state('');
  const idOf = (pkg: string, { sort, name }: Pick<Definition, 'sort' | 'name'>) => `${pkg}/${sort}/${name}`;
  const isOpen = (id: string, definition: Definition) => turned[id] ?? inDetails(definition, words);
  const unfold = (name: string) => { if (!open.includes(name)) open = [...open, name]; };

  // An address that names a definition opens it and shows where it is. One set here follows what is open already.
  let followed: string | undefined;
  $effect(() => {
    const path = place.path;
    if (!catalog.value || path === followed) return;
    followed = path;
    untrack(() => {
      named = '';
      if (!pkg) return;
      unfold(pkg);
      if (!sort || !name) return;
      const id = named = idOf(pkg, { sort: sort as DefinitionSort, name });
      turned = { ...turned, [id]: true };
      void tick().then(() => setTimeout(() => document.getElementById(id)?.scrollIntoView({ block: 'start' }), 150));
    });
  });
  function follow(href: string) {
    followed = href.slice(1);
    named = '';
    void goto(href, { reset: false, replace: true });
  }
  function toggle(name: string) {
    const shut = !open.includes(name);
    open = shut ? [...open, name] : open.filter((other) => other !== name);
    follow(shut ? to.reference(name) : to.packages);
  }
  function turn(pkg: string, definition: Definition) {
    const id = idOf(pkg, definition);
    const shut = !isOpen(id, definition);
    turned = { ...turned, [id]: shut };
    unfold(pkg);
    follow(shut ? to.reference(pkg, definition.sort, definition.name) : to.reference(pkg));
  }
  const still = matchMedia('(prefers-reduced-motion: reduce)').matches;
  const counted = (all: Definition[]) => (Object.keys(sorts) as DefinitionSort[]).map((sort) => ({ sort, count: all.filter((one) => one.sort === sort).length })).filter(({ count }) => count)
    .map(({ sort, count }) => `${count} ${count === 1 ? sorts[sort].toLowerCase().replace(/s$/, '') : sorts[sort].toLowerCase()}`).join(', ');
  const ofRelations = (all: Definition[]) => byEnds(all.filter((one) => one.sort === 'relation'));
  /** What the numbers at the end of the lines count. */
  const heads: Partial<Record<DefinitionSort, string>> = { kind: 'Records', type: 'Records', entity: 'Entities' };
</script>

{#snippet entries(pkg: string, all: Definition[])}
  <ul>
    {#each all as definition (definition.name)}
      {const id = $derived(idOf(pkg, definition))}
      <Entry {id} {definition} use={overview.value && useOf(definition, overview.value)} shown={isOpen(id, definition)} named={named === id} still={still || words.length > 0} onturn={() => turn(pkg, definition)} />
    {/each}
  </ul>
{/snippet}

{#if !catalog.value}<h1 class="unseen">Packages</h1><Trouble read={catalog} />
{:else}
  <nav class="small"><a href={to.views}>Views</a></nav>
  <h1>Packages</h1>
  <!-- Another text opens and closes anew what it finds in the details. -->
  <label class="find"><Icon name="search" /><input type="search" placeholder="Find a name, description or value" aria-label="Find a definition" bind:value={text} oninput={() => { turned = Object.fromEntries(Object.entries(turned).filter(([, open]) => open)); }} autocomplete="off" spellcheck="false" /></label>
  <div class="packages">
    {#each packages as one (one.name)}
      {const shown = $derived(words.length > 0 || open.includes(one.name))}
      <section aria-label={one.name}>
        <button class="head" aria-expanded={shown} disabled={words.length > 0} onclick={() => toggle(one.name)}>
          <span class={['fold', { shown }]}><Icon name="chevron" size={14} /></span>
          <span class="title">{one.name} <span class="count">version {one.version}</span></span>
          <span class="quiet small bound">{one.bindings?.length ? `for ${one.bindings.join(', ')}` : ''}</span>
          <span class="quiet about">{one.description}</span>
          <span class="quiet small about">{words.length ? `${one.found.length} of ${one.all.length} definitions` : counted(one.all)}</span>
        </button>
        {#if shown}
          <div class="body" transition:slide={{ duration: still || words.length ? 0 : 120 }}>
            {#each Object.keys(sorts) as DefinitionSort[] as sort (sort)}
              {const all = $derived(one.found.filter((definition) => definition.sort === sort))}
              {#if all.length}
                <div class="sort"><h2>{sorts[sort]}</h2>{#if heads[sort]}<span class="quiet small">{heads[sort]}</span>{/if}</div>
                {#if sort === 'relation'}
                  {#each ofRelations(all) as group (`${group.from}\n${group.to}`)}
                    <h3 class="wrap">{group.from} <span aria-hidden="true">&rarr;</span><span class="unseen">to</span> {group.to}</h3>
                    {@render entries(one.name, group.relations)}
                  {/each}
                {:else}{@render entries(one.name, all)}{/if}
              {/if}
            {/each}
          </div>
        {/if}
      </section>
    {/each}
    {#if local.length}
      <section aria-label="Local operations">
        <div class="body">
          <div class="sort"><h2>Local operations</h2></div>
          <ul>
            {#each local as definition (`${definition.name} ${definition.def.scope}`)}
              {const id = $derived(`local/operation/${definition.name}/${encodeURIComponent(definition.def.scope ?? '')}`)}
              <Entry {id} {definition} shown={isOpen(id, definition)} named={false} {still} onturn={() => { turned = { ...turned, [id]: !isOpen(id, definition) }; }} />
            {/each}
          </ul>
        </div>
      </section>
    {:else if !packages.length}<p class="quiet">Nothing is defined with these words</p>{/if}
  </div>
  <p class="ready"><ReadyMade /></p>
{/if}

<style>
  nav { margin-bottom: 8px; }
  .find { display: flex; align-items: center; gap: 10px; max-width: 420px; height: 38px; padding: 0 12px; margin: 18px 0 16px; background: var(--panel); border: 1px solid var(--field-border); border-radius: var(--r); color: var(--muted); }
  .find:focus-within { outline: 2px solid var(--accent); outline-offset: -1px; }
  input { flex: 1; min-width: 0; height: 100%; border: 0; outline: none; background: none; color: var(--text); }
  .packages { max-width: 1000px; margin: 0 -12px; }
  .ready { display: flex; flex-wrap: wrap; align-items: baseline; gap: 0 10px; margin-top: 24px; }
  .head { display: grid; grid-template-columns: 18px minmax(0, 1fr) auto; gap: 1px 10px; align-items: baseline; width: 100%; padding: 10px 12px; border: 0; border-radius: var(--r); background: none; color: var(--text); text-align: left; }
  .head:hover:not(:disabled) { background: var(--hover); }
  .head:disabled { cursor: default; }
  .fold { align-self: center; color: var(--muted); transition: transform 0.12s; }
  .fold.shown { transform: rotate(90deg); }
  .title { font-size: 15px; font-weight: 600; }
  .title .count { font-weight: 400; margin-left: 6px; }
  .bound { text-align: right; overflow-wrap: anywhere; }
  .about { grid-column: 2 / 4; }
  /* The names of all entries take the same width, so that the descriptions form one column. */
  .body { --name: 260px; padding: 0 0 24px 28px; }
  .sort { display: flex; align-items: baseline; justify-content: space-between; padding: 16px 12px 4px; }
  h2 { font-size: 14px; }
  h3 { padding: 8px 12px 2px 36px; font-size: 12.5px; font-weight: 400; color: var(--muted); }
  @media (max-width: 760px) { .body { padding-left: 0; } .bound { grid-column: 2 / 4; text-align: left; } }
</style>
