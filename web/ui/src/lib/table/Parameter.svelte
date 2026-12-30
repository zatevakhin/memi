<script lang="ts">
  import EntityPick from '../parts/EntityPick.svelte';
  import Select from '../parts/Select.svelte';
  import type { ScopeRequest } from '../scopes';
  import { localTime } from '../title';
  import type { FieldDef } from '../types';
  import type { Given } from './views.svelte';
  // The control for one parameter of a view.
  let { name, def, given, selection, onchange }: { name: string; def: FieldDef; given?: Given; selection: ScopeRequest; onchange: (given?: Given) => void } = $props();
  const uid = $props.id();
  const value = $derived(given?.value ?? def.default);
  const local = (at: unknown) => (typeof at === 'string' ? localTime(new Date(at)) : '');
  const set = (parse: (text: string) => unknown) => (event: Event) => { const text = (event.currentTarget as HTMLInputElement).value; onchange(text === '' ? undefined : { value: parse(text) }); };
</script>

<div class="parameter">
  <label for={uid} title={def.description}>{name}</label>
  {#if def.type === 'entity'}
    <EntityPick id={uid} label={name} accepts={def.accepts} {selection} chosen={typeof value === 'string' ? { key: value, name: given?.called } : undefined} onpick={(entity) => onchange(entity && { value: entity.key, called: entity.name })} />
  {:else if def.type === 'enum' || def.type === 'boolean'}
    <Select id={uid} label={name} value={value === undefined ? undefined : String(value)} onchange={(text) => onchange({ value: def.type === 'boolean' ? text === 'true' : text })}
      options={def.type === 'boolean' ? [{ value: 'true', title: 'yes' }, { value: 'false', title: 'no' }] : (def.values ?? []).map((option) => ({ value: option, title: option }))} />
  {:else if def.type === 'datetime'}<input id={uid} class="field" type="datetime-local" value={local(value)} onchange={set((text) => new Date(text).toISOString())} />
  {:else if def.type === 'date'}<input id={uid} class="field" type="date" value={value ?? ''} onchange={set((text) => text)} />
  {:else if def.type === 'string'}<input id={uid} class="field" type="text" value={value ?? ''} onchange={set((text) => text)} />
  {:else}<input id={uid} class="field" type="number" step={def.type === 'integer' ? 1 : 'any'} value={value ?? ''} onchange={set(Number)} />{/if}
</div>

<style>
  .parameter { display: flex; flex-direction: column; gap: 4px; width: 260px; max-width: 100%; }
  /* It grows along a row, not down this column. */
  .parameter > :global(.pick-trigger) { flex: none; }
  label { font-size: 13px; color: var(--muted); }
</style>
