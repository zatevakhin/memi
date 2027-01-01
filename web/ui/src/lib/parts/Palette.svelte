<script lang="ts">
  import { Command, Dialog } from 'bits-ui';
  import { goto } from '$app/navigation';
  import { pages, to } from '../address';
  import { ask } from '../api';
  import { Late } from '../late.svelte';
  import { live } from '../live.svelte';
  import { place } from '../place.svelte';
  import { privacy } from '../privacy.svelte';
  import { searches } from '../search/searches.svelte';
  import { catalog, names } from '../store.svelte';
  import { keyName } from '../title';
  import type { Entities, Memory, QueryResult, RecallResult } from '../types';
  import { named } from '../title';
  import Icon from './Icon.svelte';
  import Mark from './Mark.svelte';
  import PrivacyLabel from './PrivacyLabel.svelte';

  let { open = $bindable(false) }: { open?: boolean } = $props();

  type Found = { key: string; mark?: string; title: string; quiet: string; scope?: string; /** Found for another text. */ old?: boolean; go: () => unknown };
  type Section = { name: string; found: Found[]; /** How many match, when only the first ones are listed. */ total?: number };

  const FIRST = 6;
  let text = $state('');
  let records = $state.raw<Memory[]>([]);
  let entities = $state.raw<Entities['entities']>([]);
  let things = $state(0);
  let answered = $state('');
  let failed = $state('');
  const needle = $derived(text.trim());
  const old = $derived(answered !== needle);
  // Longer than typing usually waits, so that the rows do not blink with every letter.
  const late = new Late(() => old, 400);
  /** Enter was pressed before the answer to this text. */
  let wanted = '';
  let tries = $state(0);
  let revision = $state(-1);
  $effect(() => live.listen((change) => { if (!change && failed) tries++; }));

  $effect(() => {
    const asked = needle;
    const current = privacy.revision;
    void tries;
    wanted = '';
    if (!open || !asked) { records = []; entities = []; answered = ''; failed = ''; return; }
    const stop = new AbortController();
    // Words in the order of recall, then parts of words. Keywords only: typing must not reach the embedding service.
    const timer = setTimeout(async () => {
      try {
        const [ranked, exact, matching] = await Promise.all([
          ask<RecallResult>('recall', { query: asked, scopes: ['*'], mode: 'keyword', limit: 8 }, stop.signal).catch(() => ({ results: [] })),
          ask<QueryResult>('query', { text_contains: asked, scopes: ['*'], limit: 8 }, stop.signal),
          ask<Entities>('entities', { match: asked, limit: FIRST }, stop.signal),
        ]);
        const ids = [...new Set([...ranked.results, ...exact.items].map((record) => record.id))].slice(0, 8);
        const known = new Map(exact.items.map((record) => [record.id, record]));
        const missing = ids.filter((id) => !known.has(id));
        if (missing.length) for (const record of (await ask<{ memories: Memory[] }>('get', { ids: missing, scopes: ['*'] }, stop.signal)).memories) known.set(record.id, record);
        if (stop.signal.aborted || current !== privacy.revision) return;
        revision = current;
        records = ids.flatMap((id) => known.get(id) ?? []);
        entities = matching.entities;
        things = matching.total;
        failed = '';
        answered = asked;
        if (wanted === asked) choose(sections[0].found[0]);
      } catch (error) {
        if (!stop.signal.aborted) { records = []; entities = []; failed = (error as Error).message; answered = asked; wanted = ''; }
      }
    }, 120);
    return () => { clearTimeout(timer); stop.abort(); };
  });

  const sections = $derived.by(() => {
    const has = (name: string) => name.toLowerCase().includes(needle.toLowerCase());
    const types = needle ? (catalog.value?.types ?? []).filter((type) => has(type.name)) : [];
    const views = needle ? (catalog.value?.views ?? []).filter((view) => has(view.name) || has(view.description)) : [];
    const current = revision === privacy.revision;
    const all: Section[] = [
      { name: 'Entities', total: things, found: current ? entities.map((entity) => ({ key: `e:${entity.id}`, mark: entity.type, title: entity.name || keyName(entity.key), quiet: entity.type, old, go: () => goto(to.entity(entity.key)) })) : [] },
      { name: 'Records', found: current ? records.map((record) => ({ key: `r:${record.id}`, mark: record.type ?? record.kind, title: names.title(named(record)).title, quiet: `${record.type ?? record.kind}, ${record.scope}`, scope: record.scope, old, go: () => place.openRecord(record.id) })) : [] },
      { name: 'Types', total: types.length, found: types.slice(0, FIRST).map((type) => ({ key: `t:${type.name}`, mark: type.name, title: type.name, quiet: type.description, go: () => goto(to.table(type.name)) })) },
      { name: 'Views', total: views.length, found: views.slice(0, FIRST).map((view) => ({ key: `v:${view.name} ${view.scope}`, title: view.description || view.name, quiet: view.name, go: () => goto(to.view(view)) })) },
      { name: 'Pages', found: pages.filter((item) => !needle || has(item.name)).map((item): Found => ({ key: `p:${item.path}`, title: item.name, quiet: '', go: () => goto(`#${item.path}`) })).concat(!needle || has('Server status embeddings settings') ? [{ key: 'p:server', title: 'Server', quiet: 'status and settings', go: place.openServer }] : []) },
    ];
    // Everything that matches, ranked, with filters: the page takes the words over without showing them in its address.
    if (needle) all.splice(2, 0, { name: 'Search', found: [{ key: 's', title: `All records for \u201c${needle}\u201d`, quiet: '', go: () => { searches.give('/search', { query: needle }); return goto(to.search); } }] });
    return all.filter((section) => section.found.length);
  });

  /** The first result is chosen until the reader moves on, so that Enter opens it. */
  let at = $state('');
  $effect(() => { at = sections[0]?.found[0]?.key ?? ''; });

  function enter(event: KeyboardEvent) {
    if (event.key !== 'Enter' || event.isComposing || !old) return;
    // A row the reader has moved to is a choice, unless it was found for another text.
    const rows = sections.flatMap((section) => section.found);
    if (at !== rows[0]?.key && !rows.find((found) => found.key === at)?.old) return;
    event.preventDefault();
    wanted = needle;
  }

  let went = false;
  // Pages open it by setting `open`, which `onOpenChange` does not report.
  $effect.pre(() => { if (open) { text = ''; went = false; } });
  function choose(found: Found) {
    if (found.old) return;
    went = true;
    open = false;
    void found.go();
  }
</script>

<Dialog.Root bind:open>
  <Dialog.Portal>
    <Dialog.Overlay class="overlay" />
    <Dialog.Content class="palette" onCloseAutoFocus={(event) => { if (went) event.preventDefault(); }}>
      <Dialog.Title class="unseen">Search</Dialog.Title>
      <Command.Root bind:value={at} shouldFilter={false} loop label="Search" onkeydown={enter}>
        <div class="ask"><Icon name="search" /><Command.Input bind:value={text} placeholder="Search records, entities, types and views" autocomplete="off" spellcheck="false" /></div>
        <Command.List class="palette-list">
          {#each sections as section (section.name)}
            <Command.Group value={section.name}>
              <Command.GroupHeading class="palette-heading">{section.name}{#if (section.total ?? 0) > section.found.length}, <span class="count">first {section.found.length} of {section.total}</span>{/if}</Command.GroupHeading>
              <Command.GroupItems>
                {#each section.found as found (found.key)}
                  <Command.Item value={found.key} class={found.old && late.now ? 'palette-item old' : 'palette-item'} onSelect={() => choose(found)}>
                    {#if found.mark}<Mark name={found.mark} />{/if}
                     <span class="trunc title">{found.title}</span><PrivacyLabel scope={found.scope} /><span class="trunc quiet small rest">{found.quiet}</span>
                  </Command.Item>
                {/each}
              </Command.GroupItems>
            </Command.Group>
          {/each}
        </Command.List>
        {#if failed}<p class="none">{failed}</p>
        {:else if needle && answered === needle && !sections.length}<p class="none quiet">Nothing found</p>{/if}
      </Command.Root>
    </Dialog.Content>
  </Dialog.Portal>
</Dialog.Root>

<style>
  :global(.palette) {
    position: fixed; z-index: 41; left: 50%; top: 60px; transform: translateX(-50%); width: min(620px, calc(100vw - 24px));
    background: var(--panel); border: 1px solid var(--border-strong); border-radius: var(--r); box-shadow: var(--float); overflow: hidden;
  }
  :global(.palette:focus) { outline: none; }
  .ask { display: flex; align-items: center; gap: 10px; padding: 0 16px; color: var(--muted); border-bottom: 1px solid var(--border); }
  .ask :global(input) { flex: 1; min-width: 0; height: 48px; border: 0; outline: none; background: none; color: var(--text); font-size: 16px; }
  :global(.palette-list) { max-height: min(60vh, 520px); overflow-y: auto; padding: 4px 6px 8px; }
  :global(.palette-heading) { padding: 10px 10px 4px; font-size: 12.5px; color: var(--muted); }
  :global(.palette-item) { display: flex; align-items: center; gap: 10px; min-height: 36px; padding: 0 10px; border-radius: var(--r-s); cursor: pointer; }
  :global(.palette-item[data-selected]) { background: var(--accent-soft); }
  :global(.palette-item.old) { opacity: 0.35; }
  .title { flex: 0 1 auto; }
  .rest { flex: none; max-width: 40%; }
  .none { padding: 4px 16px 16px; }
</style>
