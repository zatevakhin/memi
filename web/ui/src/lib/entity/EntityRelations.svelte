<script lang="ts">
  import { untrack } from 'svelte';
  import { to } from '../address';
  import { Hold, type Still } from '../hold.svelte';
  import Mark from '../parts/Mark.svelte';
  import Name from '../parts/Name.svelte';
  import Waiting from '../parts/Waiting.svelte';
  import { byId } from '../pages';
  import { place } from '../place.svelte';
  import { names } from '../store.svelte';
  import { keyName, named } from '../title';
  import type { EntityRelation, EntityRelations, Memory } from '../types';
  // What an entity is related to, under the name of each relation as read from this side.
  let { found, onmore, still }: { found: EntityRelations & { known: Memory[]; asked: number }; onmore: () => void; still: Still } = $props();
  const FEW = 3;
  const idOf = (one: EntityRelation) => [one.relation, one.from, one.to, one.role, one.since].join(' ');
  const list = new Hold(() => found.relations, idOf, untrack(() => still));
  const rest = new Hold<number>(() => (found.total > found.relations.length ? [found.total - found.relations.length] : []), () => 'rest', untrack(() => still));
  const both = { get waiting() { return list.waiting || rest.waiting; }, apply: () => { list.apply(); rest.apply(); } };
  const lengthened = $derived(found.asked);
  $effect.pre(() => { void lengthened; untrack(both.apply); });
  const groups = $derived.by(() => {
    const all = new Map<string, EntityRelation[]>();
    for (const one of list.rows) {
      const name = one.outgoing ? one.relation : names.relations.get(one.relation)?.inverse || `${one.relation}, from`;
      all.set(name, [...(all.get(name) ?? []), one]);
    }
    return [...all];
  });
  /** Relations with every record they come from, and those records. */
  let whole = $state.raw<string[]>([]);
  let more = $state.raw<Memory[]>([]);
  async function open(one: EntityRelation) {
    // Without an answer the links are there and say less.
    more = [...more, ...await byId(one.supported_by!.slice(FEW)).catch(() => [])];
    whole = [...whole, idOf(one)];
  }
  const known = $derived(new Map([...more, ...found.known].map((record) => [record.id, record])));
  const markOf = (one: EntityRelation) => (one.other.key ? one.other.key.split(':')[0] : one.other.memory_kind ?? '');
  const titleOf = (one: EntityRelation) => (one.other.key ? one.other.name || keyName(one.other.key) : one.other.summary ?? 'Unavailable');
  const hrefOf = (one: EntityRelation) => (one.other.key ? to.entity(one.other.key) : place.recordHref(one.other.id));
  const when = ({ since, until }: EntityRelation) => (since && until ? `${since} to ${until}` : since ? `since ${since}` : until ? `until ${until}` : '');
</script>

<div class="row"><h2 id="relations">Relations <span class="count">{found.total}</span></h2><Waiting list={both} /></div>
<div>
  {#each groups as [name, items] (name)}
    <div class="group">
      <h3 title={names.relations.get(items[0].relation)?.description}><Name {name} /></h3>
      <ul>
        {#each items as one (idOf(one))}
          <li>
            <a class="other" href={hrefOf(one)} data-sveltekit-reset={one.other.key ? undefined : 'false'}><Mark name={markOf(one)} /><span class="trunc">{titleOf(one)}</span></a>
            <span class="quiet small">{[one.role, when(one)].filter(Boolean).join(', ')}</span>
            {#if one.supported_by?.length}
              {const all = $derived(whole.includes(idOf(one)))}
              <span class={['small from', { all }]}><span class="quiet">from</span> {#each all ? one.supported_by : one.supported_by.slice(0, FEW) as id, n (id)}{n ? ', ' : ''}<a href={place.recordHref(id)} data-sveltekit-reset="false">{known.has(id) ? names.title(named(known.get(id)!)).title : 'a record'}</a>{/each}{#if !all && one.supported_by.length > FEW}{' '}<span class="quiet">and</span> <button class="btn link small" onclick={() => open(one)}>{one.supported_by.length - FEW} more</button>{/if}</span>
            {/if}
          </li>
        {/each}
      </ul>
    </div>
  {/each}
</div>
{#each rest.rows as count (0)}<button class="btn link" onclick={onmore}>{count} more</button>{/each}

<style>
  .group { display: grid; grid-template-columns: 170px minmax(0, 1fr); gap: 0 16px; margin-top: 8px; }
  h3 { font-weight: 400; color: var(--muted); padding-top: 7px; overflow-wrap: break-word; min-width: 0; }
  li { display: flex; align-items: center; gap: 12px; min-height: 34px; min-width: 0; }
  .other { display: flex; align-items: center; gap: 10px; min-width: 0; color: var(--text); flex: 0 1 auto; }
  .from { margin-left: auto; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; max-width: 55%; }
  .from.all { white-space: normal; }
  .from .btn { display: inline; }
  .row { display: flex; align-items: baseline; justify-content: space-between; gap: 12px; }
  .count { font-weight: 400; margin-left: 4px; }
  @media (max-width: 760px) {
    .group { grid-template-columns: minmax(0, 1fr); margin-top: 14px; }
    li { flex-wrap: wrap; gap: 0 12px; padding: 5px 0; }
    .from { margin-left: 28px; max-width: calc(100% - 28px); }
  }
</style>
