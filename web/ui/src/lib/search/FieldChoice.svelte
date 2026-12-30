<script lang="ts">
  import type { FieldFilter } from '../filters';
  import EntityPick from '../parts/EntityPick.svelte';
  import type { ScopeRequest } from '../scopes';
  import type { FieldDef } from '../types';
  // The control one field of a type is filtered with.
  let { name, def, filter, selection, onchange }: { name: string; def: FieldDef; filter?: FieldFilter; selection?: ScopeRequest; onchange: (filter?: FieldFilter) => void } = $props();
  const any = $derived(filter && 'any' in filter ? filter.any : []);
  const is = $derived(filter && 'is' in filter ? filter : undefined);
  const range = $derived(filter && !('any' in filter) && !('is' in filter) && !('missing' in filter) ? filter : {});
  const input = $derived(def.type === 'integer' || def.type === 'number' ? 'number' : 'date');
  const uid = $props.id();
  // A number is taken when it is complete, a day when it is picked.
  const setRange = (end: 'from' | 'to') => (event: Event) => onchange({ ...range, [end]: (event.currentTarget as HTMLInputElement).value || undefined });
</script>

<div class={['choice', { many: (def.values?.length ?? 0) > 12 }]}>
  {#if def.type === 'enum'}
    {#each def.values ?? [] as value (value)}
      <label class="option"><input type="checkbox" checked={any.includes(value)} onchange={(event) => onchange({ any: event.currentTarget.checked ? [...any, value] : any.filter((other) => other !== value) })} /><span class="trunc" title={value}>{value}</span></label>
    {/each}
  {:else if def.type === 'boolean'}
    {#each [true, false] as value (value)}
      <label class="option"><input type="checkbox" checked={is?.is === value} onchange={(event) => onchange(event.currentTarget.checked ? { is: value } : undefined)} />{value ? 'yes' : 'no'}</label>
    {/each}
  {:else if def.type === 'entity'}
    <EntityPick label={name} empty="Any" accepts={def.accepts} {selection} chosen={is ? { key: String(is.is), name: is.called } : undefined} onpick={(entity) => onchange(entity && { is: entity.key, called: entity.name })} />
  {:else if def.type === 'string'}
    <input class="field" type="text" aria-label="{name}, exactly" placeholder="Exact value" value={is ? String(is.is) : ''} onchange={(event) => onchange(event.currentTarget.value ? { is: event.currentTarget.value } : undefined)} />
  {:else}
    <div class="range">
      <label for="{uid}-from">From</label><input id="{uid}-from" class="field" type={input} step={def.type === 'integer' ? 1 : 'any'} value={range.from ?? ''} onchange={setRange('from')} aria-label="{name} from" />
      <label for="{uid}-to">To</label><input id="{uid}-to" class="field" type={input} step={def.type === 'integer' ? 1 : 'any'} value={range.to ?? ''} onchange={setRange('to')} aria-label="{name} to" />
    </div>
  {/if}
  {#if !def.required}
    <label class="option"><input type="checkbox" checked={Boolean(filter && 'missing' in filter)} onchange={(event) => onchange(event.currentTarget.checked ? { missing: true } : undefined)} /><span class="quiet">not set</span></label>
  {/if}
</div>

<style>
  .choice { display: flex; flex-direction: column; gap: 2px; padding: 2px; }
  .many { max-height: 360px; overflow-y: auto; }
  .option { display: flex; align-items: center; gap: 8px; min-height: 28px; font-size: 13px; }
  .choice > .field { width: 100%; }
  .range { display: grid; grid-template-columns: auto minmax(0, 1fr); gap: 6px 10px; align-items: center; font-size: 13px; }
  .range label { color: var(--muted); }
</style>
