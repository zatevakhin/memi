<script lang="ts">
  import { findEntities } from '../entities';
  import { Hold } from '../hold.svelte';
  import Mark from '../parts/Mark.svelte';
  import Trouble from '../parts/Trouble.svelte';
  import Waiting from '../parts/Waiting.svelte';
  import { Read } from '../read.svelte';
  import type { ScopeRequest } from '../scopes';
  import { keyName } from '../title';
  import type { Entities, FieldDef } from '../types';
  import type { Given } from './views.svelte';
  // Something to choose from for a parameter that still lacks a value: the most used entities, or the values it accepts.
  let { name, def, selection, onchoose }: { name: string; def: FieldDef; selection: ScopeRequest; onchoose: (given: Given) => void } = $props();
  const entities = new Read<Pick<Entities, 'entities' | 'total'>>(async () => (def.type === 'entity' ? findEntities(def.accepts ?? [], '', selection, 24) : { entities: [], total: 0 })).use(() => JSON.stringify([name, def.accepts, selection]));
  const list = new Hold(() => entities.value?.entities, (entity) => entity.id);
  const values = $derived(def.type === 'boolean' ? [true, false] : def.type === 'enum' ? def.values ?? [] : []);
</script>

{#if def.type === 'entity' || values.length}
  <section class="choices" aria-label="Choose {name}">
    {#if def.type === 'entity' && !entities.value}<Trouble read={entities} />{/if}
    {#if def.type === 'entity' && entities.value && !entities.value.total}<p class="quiet">The store has none yet.</p>{/if}
    <ul {@attach list.guard}>
      {#each list.rows as entity (entity.id)}
        <li><button title={entity.key} onclick={() => onchoose({ value: entity.key, called: entity.name ?? undefined })}><Mark name={entity.type} /><span class="trunc">{entity.name || keyName(entity.key)}</span><span class="count">{entity.live}</span></button></li>
      {/each}
      {#each values as value (value)}<li><button onclick={() => onchoose({ value })}>{value === true ? 'yes' : value === false ? 'no' : value}</button></li>{/each}
    </ul>
    {#if entities.value && entities.value.total > list.rows.length}<p class="quiet small">{entities.value.total - list.rows.length} more, found by name under {name}</p>{/if}
    <Waiting {list} />
  </section>
{/if}

<style>
  ul { display: grid; grid-template-columns: repeat(auto-fill, minmax(230px, 1fr)); gap: 0 16px; margin: 0 -10px; max-width: 1000px; }
  button { display: flex; align-items: center; gap: 10px; width: 100%; min-height: 34px; padding: 0 10px; border: 0; border-radius: var(--r); background: none; text-align: left; }
  button:hover { background: var(--hover); }
  .count { margin-left: auto; }
</style>
