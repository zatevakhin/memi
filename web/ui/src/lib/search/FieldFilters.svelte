<script lang="ts">
  import { fieldsInUse, withField, type Filters } from '../filters';
  import Icon from '../parts/Icon.svelte';
  import type { ScopeRequest } from '../scopes';
  import type { TypeDef } from '../types';
  import FieldChoice from './FieldChoice.svelte';
  // The fields of a type, each opening its control. Those without a value anywhere are left out.
  type Props = { type: TypeDef; used?: Record<string, number>; filters: Filters; selection?: ScopeRequest; onchange: (filters: Filters) => void; open: string[]; onopen: (open: string[]) => void };
  let { type, used, filters, selection, onchange, open, onopen }: Props = $props();
  const fields = $derived(fieldsInUse(type, used));
</script>

<ul>
  {#each fields as name (name)}
    {const def = $derived(type.fields[name])}
    {const shown = $derived(open.includes(name))}
    <li>
      <button class="head" aria-expanded={shown} title={def.description} onclick={() => onopen(shown ? open.filter((other) => other !== name) : [...open, name])}>
        <span class={['fold', { shown }]}><Icon name="chevron" size={14} /></span><span class="trunc">{name}</span>
        {#if filters.fields[name]}<span class="set"><Icon name="check" size={14} /><span class="unseen">filtered</span></span>{/if}
      </button>
      {#if shown}<div class="body"><FieldChoice {name} {def} {selection} filter={filters.fields[name]} onchange={(filter) => onchange(withField(filters, name, filter))} /></div>{/if}
    </li>
  {/each}
</ul>

<style>
  .head { display: flex; align-items: center; gap: 6px; width: 100%; min-height: 32px; padding: 0 8px 0 4px; border: 0; border-radius: var(--r); background: none; text-align: left; }
  .head:hover { background: var(--hover); }
  .fold { color: var(--muted); transition: transform 0.12s; }
  .fold.shown { transform: rotate(90deg); }
  .set { margin-left: auto; color: var(--accent); }
  .body { padding: 2px 8px 10px 24px; }
</style>
