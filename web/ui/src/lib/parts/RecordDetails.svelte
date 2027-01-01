<script lang="ts">
  import { to } from '../address';
  import { ask } from '../api';
  import { namesOf } from '../entities';
  import { embeddingSays, expirySays, restoreCommand, waitExplained } from '../lifetime';
  import { byId, openedRecord, selectedDetails } from '../pages';
  import { Read } from '../read.svelte';
  import type { ScopeRequest } from '../scopes';
  import { names } from '../store.svelte';
  import { keyName, named } from '../title';
  import { exact } from '../time.svelte';
  import type { HistoryResult, Link, Memory } from '../types';
  import Copy from './Copy.svelte';
  import Icon from './Icon.svelte';
  import Mark from './Mark.svelte';
  import Note from './Note.svelte';
  import PrivacyLabel from './PrivacyLabel.svelte';
  import RecordLinks from './RecordLinks.svelte';
  import RecordSaid from './RecordSaid.svelte';
  import Trouble from './Trouble.svelte';
  import When from './When.svelte';

  let { id, selection, state: current = $bindable() }: { id: string; /** What the page beside it is limited to. */ selection?: ScopeRequest; /** The state of the record once it is read. */ state?: string } = $props();
  /** The record and those its lists name. */
  // svelte-ignore state_referenced_locally (the panel makes a new one for each record and selection)
  let shown = new Set([id]);
  // svelte-ignore state_referenced_locally
  const read = new Read(async () => {
    // Only the record somebody opened may be a forgotten one. What it is connected with is read as on every page.
    const record = await openedRecord(id, selection);
    if (!record) return { record, known: [], named: [] };
    const near = record.near_duplicates ?? [];
    const others = new Set([
      ...record.links.outgoing.map((link) => link.to), ...record.links.incoming.map((link) => link.from),
      ...(record.derived_from ?? []).map((source) => source.id), ...near.map((other) => other.id),
    ]);
    shown = new Set([id, ...others]);
    const [named, known] = await Promise.all([namesOf(record.entities), byId(others, selection)]);
    // Those in a scope that only its name opens.
    if (selection && known.length < others.size) known.push(...await selectedDetails([...others].filter((other) => !known.some((one) => one.id === other)), selection));
    return { record, known, named };
  }, { when: (change) => !change.ids.length || change.ids.some((other) => shown.has(other)) || !change.kind.startsWith('memory.') }).use();

  const record = $derived(read.value?.record);
  $effect(() => { current = record?.state; });
  // The stream does not say when an embedding is made.
  $effect(() => {
    if (record?.state !== 'live' || record.embedding.state !== 'pending') return;
    const timer = setInterval(read.soon, 5000);
    return () => clearInterval(timer);
  });
  const expiry = $derived(record && expirySays(record, exact));
  const wait = $derived(record && waitExplained(record, record.type ? names.types.get(record.type) : undefined));
  const embedding = $derived(record && embeddingSays(record));
  const known = $derived(new Map<string, Memory>((read.value?.known ?? []).map((other) => [other.id, other])));
  const called = $derived(new Map(read.value?.named));
  const relations = $derived.by(() => {
    if (!record) return [];
    const groups = new Map<string, { id: string; note?: string }[]>();
    const add = (link: Link, other: string, outgoing: boolean) => {
      const inverse = names.relations.get(link.relation)?.inverse;
      const name = outgoing ? link.relation : inverse || `${link.relation}, from`;
      groups.set(name, [...(groups.get(name) ?? []), { id: other, note: link.role }]);
    };
    // What an insight rests on has its own section, with the state of each source.
    for (const link of record.links.outgoing) if (!(record.derived_from?.length && link.relation === 'derived_from')) add(link, link.to, true);
    for (const link of record.links.incoming) add(link, link.from, false);
    return [...groups];
  });
  const things = $derived.by(() => {
    if (!record) return [];
    const all = new Map<string, { key: string; name: string; notes: string[] }>();
    const at = (key: string, name?: string | null) => {
      const thing = all.get(key) ?? { key, name: name || keyName(key), notes: [] };
      if (name) thing.name = name;
      all.set(key, thing);
      return thing;
    };
    for (const key of record.entities) at(key, called.get(key));
    for (const link of [...record.relations?.outgoing ?? [], ...record.relations?.incoming ?? []]) at(link.entity.key, link.entity.name).notes.push(link.role ? `${link.relation}, ${link.role}` : link.relation);
    return [...all.values()];
  });
  /** Those that no field shows already. */
  const others = $derived(things.filter((thing) => thing.notes.length || !Object.values(record?.fields ?? {}).includes(thing.key)));
  /** For the engine's own words; names of a store stay as they are. */
  const readable = (word: string) => word.replace(/_/g, ' ');

  let history = $state.raw<HistoryResult>();
  let historyError = $state('');
  let opened = $state(false);
  const version = $derived(record?.version);
  $effect(() => {
    if (!opened || !version) return;
    let stale = false;
    ask<HistoryResult>('history', { id }).then((answer) => { if (!stale) { history = answer; historyError = ''; } }, (error) => { if (!stale) historyError = (error as Error).message; });
    return () => { stale = true; };
  });
  let copied = $state(false);
  async function copy() {
    try { await navigator.clipboard.writeText(id); copied = true; setTimeout(() => { copied = false; }, 1500); } catch { /* The ID can be selected. */ }
  }
</script>

{#if !record}
  <div class="body">
    {#if read.error?.code === 'not_found'}<p>This record does not exist, or not any more.</p>{:else if read.value}<p>This record is in a scope that the search leaves out.</p>{:else}<Trouble {read} />{/if}
  </div>
{:else}
  <div class="body">
    <RecordSaid {record} {called} />

    {#if record.state === 'forgotten'}<section><h3>Restore it with</h3><Copy text={restoreCommand(id)} label="the command" /></section>{/if}

    {#if others.length}
      <section>
        <h3>Entities</h3>
        <ul>
          {#each others as thing (thing.key)}
            <li><a class="thing" href={to.entity(thing.key)}><Mark name={thing.key.split(':')[0]} /><span class="trunc">{thing.name}</span></a>{#if thing.notes.length}<span class="quiet small note">{thing.notes.join(', ')}</span>{/if}</li>
          {/each}
        </ul>
      </section>
    {/if}

    {#each relations as [name, items] (name)}<section><h3>{name}</h3><RecordLinks {items} {known} /></section>{/each}
    {#if record.near_duplicates?.length}
      <section><h3>Near-duplicates</h3><RecordLinks items={record.near_duplicates.map((other) => ({ id: other.id, note: `${Math.round(other.similarity * 100)} % alike` }))} {known} /></section>
    {/if}
    {#if record.derived_from?.length}
      <section><h3>Evidence</h3><RecordLinks items={record.derived_from.map((source) => ({ id: source.id, state: source.state, note: source.reason ? readable(source.reason) : undefined }))} {known} /></section>
    {/if}
    {#if record.references?.length}
      <section>
        <h3>References</h3>
        <ul>{#each record.references as reference (reference.locator)}<li class="wrap"><span><code>{reference.locator}</code>{#if reference.description}<br /><span class="quiet">{reference.description}</span>{/if}</span></li>{/each}</ul>
      </section>
    {/if}

    <dl class="facts">
      <dt>Scope</dt><dd class="wrap"><a href={to.list('scope', record.scope)}>{record.scope}</a> <PrivacyLabel scope={record.scope} level={record.privacy} /></dd>
      {#if record.type}<dt>Type</dt><dd><a class="named" href={names.types.has(record.type) ? to.table(record.type) : to.list('type', record.type)}><Mark name={record.type} size={16} /><span class="wrap">{record.type}</span></a></dd>{/if}
      {#if record.kind !== record.type}<dt>Kind</dt><dd><a class="named" href={to.list('kind', record.kind)}>{#if !record.type}<Mark name={record.kind} size={16} />{/if}<span class="wrap">{record.kind}</span></a></dd>{/if}
      <dt>State</dt><dd>{readable(record.state)}{record.pinned ? ', pinned' : ''}</dd>
      {#if record.topics.length}<dt>Topics</dt><dd class="wrap">{#each record.topics as topic, at (topic)}{at ? ', ' : ''}<a href={to.list('topic', topic)}>{topic}</a>{/each}</dd>{/if}
      <dt>Created</dt><dd><When at={record.created_at} /></dd>
      {#if record.updated_at !== record.created_at}<dt>Changed</dt><dd><When at={record.updated_at} /></dd>{/if}
      {#if expiry}<dt>Expires</dt><dd>{expiry}</dd>{/if}
      {#if wait}<dt>Forgetting</dt><dd>{wait}</dd>{/if}
      {#if record.forgotten_at}<dt>Forgotten</dt><dd>{exact(record.forgotten_at)}{record.forgotten_by === 'type' ? ', by its type' : record.forgotten_by === 'manual' ? ', manually' : ''}</dd>{/if}
      {#if record.observed_at}<dt>Observed</dt><dd><When at={record.observed_at} /></dd>{/if}
      {#if record.recorded_by}<dt>Recorded by</dt><dd class="wrap">{record.recorded_by}{record.origin ? `, from ${readable(record.origin)}` : ''}</dd>{/if}
      <dt>Source</dt><dd class="wrap">{record.source}</dd>
      {#if record.change_reason}<dt>Reason</dt><dd>{readable(record.change_reason)}</dd>{/if}
      {#if record.embedding.state === 'failed'}<dt>Embedding</dt><dd class="wrap"><Note tone="bad">Failed{record.embedding.error ? `: ${record.embedding.error.message}` : ''}</Note></dd>{:else if embedding}<dt>Embedding</dt><dd>{embedding}</dd>{/if}
      <dt>ID</dt><dd class="row"><code class="wrap">{id}</code><button class="btn plain icon small-icon" onclick={copy} aria-label={copied ? 'Copied' : 'Copy the ID'} title="Copy"><Icon name={copied ? 'check' : 'copy'} size={14} /></button></dd>
    </dl>

    {#if record.version > 1}
      <details bind:open={opened}>
        <summary>{record.version - 1} earlier {record.version === 2 ? 'version' : 'versions'}</summary>
        {#if historyError}<Note tone="bad">{historyError}</Note>{/if}
        <ul class="versions">
          {#each history?.versions ?? [] as version (version.version)}
            <li><span class="quiet small">Until {exact(version.replaced_at)}</span><span class="wrap">{names.title(named(version.snapshot)).title}</span></li>
          {/each}
        </ul>
      </details>
    {/if}
  </div>
{/if}

<style>
  .body { padding: 18px 20px 40px; display: flex; flex-direction: column; gap: 22px; }
  h3 { margin-bottom: 4px; }
  dl { display: grid; grid-template-columns: minmax(90px, max-content) minmax(0, 1fr); gap: 7px 16px; font-size: 13.5px; }
  dt { color: var(--muted); max-width: 150px; overflow-wrap: anywhere; }
  .facts { font-size: 13px; padding-top: 18px; border-top: 1px solid var(--border); }
  li { display: flex; align-items: center; gap: 8px; min-height: 30px; min-width: 0; }
  .thing { display: flex; align-items: center; gap: 8px; min-width: 0; color: var(--text); }
  .named { display: inline-flex; align-items: center; gap: 7px; max-width: 100%; }
  .note { margin-left: auto; text-align: right; }
  .small-icon { width: 24px; height: 24px; }
  summary { cursor: pointer; font-size: 13px; font-weight: 600; }
  .versions li { flex-direction: column; align-items: flex-start; gap: 0; padding: 6px 0; }
</style>
