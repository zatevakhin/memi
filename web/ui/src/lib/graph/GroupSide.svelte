<script lang="ts">
  import { untrack } from 'svelte';
  import { to } from '../address';
  import { ask } from '../api';
  import { Hold } from '../hold.svelte';
  import Mark from '../parts/Mark.svelte';
  import PrivacyLabel from '../parts/PrivacyLabel.svelte';
  import type { ScopeRequest } from '../scopes';
  import Trouble from '../parts/Trouble.svelte';
  import Waiting from '../parts/Waiting.svelte';
  import { Read } from '../read.svelte';
  import { names } from '../store.svelte';
  import { named } from '../title';
  import type { Named, QueryResult } from '../types';
  import EntityList from './EntityList.svelte';
  import type { Connection, Group, Shape } from './shape';

  let { group, shape, selection, asked }: { group: Group; shape: Shape; selection: ScopeRequest; /** What the overview was asked for. */ asked: string } = $props();
  const FIRST = 8;
  const about = $derived(group.sort === 'type' ? names.types.get(group.name)?.description : group.sort === 'kind' ? names.kinds.get(group.name)?.description : group.sort === 'entity-type' ? names.entities.get(group.name)?.description : undefined);
  // The overview names the most connected members of types; a topic or scope shows its newest records.
  const listed = $derived(group.sort === 'topic' || group.sort === 'scope');
  const newest = new Read(async () => (listed ? (await ask<QueryResult>('query', group.sort === 'topic' ? { topics: [group.name], ...selection, limit: FIRST } : { scopes: [group.name], limit: FIRST })).items : [])).use(() => asked);

  /** The entity type this badge is or stands for. */
  const things = $derived(group.sort === 'entity-type' ? group.name : group.stands);
  type Row = { id: string; href: string; mark: string; title: string; scope?: string; count?: number };
  const rows = $derived<Row[] | undefined>(listed
    ? newest.value?.map((record) => ({ id: record.id, scope: record.scope, href: to.node('record', record.id), mark: record.type ?? record.kind, title: names.title(named(record)).title }))
    : group.members.map((member) => {
        const record: Named = { summary: member.label, type: group.sort === 'type' ? group.name : null, fields: member.fields, text: member.text };
        return { id: member.id, scope: member.scope, href: to.node('record', member.id), mark: group.name, title: names.title(record).title, count: member.connections };
      }));
  const href = $derived(group.sort === 'entity-type' ? undefined : to.list(group.sort, group.name));

  const groups = $derived(new Map(shape.groups.map((other) => [other.id, other])));
  const connections = $derived(shape.lines.filter((line) => line.a === group.id || line.b === group.id)
    .flatMap((line) => [...line.named, ...line.weak]).sort((a, b) => Number(!a.name) - Number(!b.name) || b.count - a.count));
  let all = $state(false);
  const list = new Hold(() => rows, (row) => row.id);
  const ways = new Hold(() => connections, (one) => `${one.from}\n${one.to}\n${one.via}\n${one.name}`);
  // Other scopes have rows of their own.
  $effect.pre(() => { void asked; untrack(() => { list.apply(); ways.apply(); }); });
  const wayOf = (connection: Connection) => {
    const out = connection.from === group.id;
    return { out, other: groups.get(out ? connection.to : connection.from)!, name: connection.name || (connection.via === 'shared' ? 'shared records' : 'mentions') };
  };
</script>

<h1><Mark name={group.name} of={group.sort === 'scope' ? 'scope' : undefined} size={22} /><span class="wrap">{group.name}</span>{#if group.sort === 'scope'}<PrivacyLabel scope={group.name} />{/if}{#if group.sort === 'kind' && names.types.has(group.name)}<span class="quiet small">untyped</span>{/if}{#if !group.stands}<span class="count">{group.count}</span>{/if}</h1>
{#if group.stands}<p class="both"><a {href}>{group.count} {group.count === 1 ? 'record' : 'records'}</a>, {group.entities} {group.entities === 1 ? 'entity' : 'entities'}{#if group.stands !== group.name}{' '}<span class="quiet wrap">of type {group.stands}</span>{/if}</p>{/if}
{#if about}<p class="wrap">{about}</p>{/if}
{#if things}<section><EntityList type={things} members={group.members} count={group.entities ?? 0} {selection} {asked} /></section>
{:else}
<section>
  <h2>{listed ? 'Newest' : 'Most connected'}</h2>
  {#if !rows}<Trouble read={newest} />{/if}
  <ul {@attach list.guard}>
    {#each list.rows as row (row.id)}<li><a href={row.href} data-sveltekit-reset="false"><Mark name={row.mark} /><span class="trunc" title={row.title}>{row.title}</span><PrivacyLabel scope={row.scope} />{#if row.count !== undefined}<span class="count">{row.count}</span>{/if}</a></li>{/each}
  </ul>
  <div class="foot">{#if href}<a class="small" {href}>All {group.count}</a>{/if}<Waiting {list} /></div>
</section>
{/if}
{#if connections.length}
  <section>
    <h2>Connections</h2>
    <ul {@attach ways.guard}>
      {#each all ? ways.rows : ways.rows.slice(0, 10) as connection (`${connection.from}\n${connection.to}\n${connection.via}\n${connection.name}`)}
        {const way = $derived(wayOf(connection))}
        <li><a href={to.group(way.other.sort, way.other.name)} data-sveltekit-reset="false">
          <span class="arrow" aria-label={way.out ? 'to' : 'from'}>{connection.via === 'shared' ? '' : way.out ? '\u2192' : '\u2190'}</span>
          <span class="trunc" title={way.name}>{way.name}</span><Mark name={way.other.name} size={16} /><span class="trunc other">{way.other.name}</span>{#if way.other.sort === 'scope'}<PrivacyLabel scope={way.other.name} />{/if}{#if way.other.sort === 'kind' && names.types.has(way.other.name)}<span class="quiet small">untyped</span>{/if}<span class="count">{connection.count}</span>
        </a></li>
      {/each}
    </ul>
    <div class="foot">{#if ways.rows.length > 10 && !all}<button class="btn link" onclick={() => { all = true; }}>{ways.rows.length - 10} more</button>{/if}<Waiting list={ways} /></div>
  </section>
{/if}

<style>
  h1 { display: flex; align-items: center; gap: 10px; font-size: 17px; }
  h1 .count { font-weight: 400; font-size: 13px; letter-spacing: 0; }
  h2 { font-size: 13.5px; margin-bottom: 2px; }
  p { margin-top: 8px; color: var(--muted); }
  .both { color: var(--text); font-variant-numeric: tabular-nums; }
  section { margin-top: 20px; }
  .foot { display: flex; align-items: baseline; justify-content: space-between; gap: 8px; }
  ul { margin: 0 -10px; }
  li a { display: flex; align-items: center; gap: 8px; min-height: 32px; padding: 0 10px; border-radius: var(--r); color: var(--text); font-size: 13.5px; }
  li a:hover { background: var(--hover); text-decoration: none; }
  li .count { margin-left: auto; }
  .arrow { width: 14px; color: var(--muted); }
  .other { color: var(--muted); }
</style>
