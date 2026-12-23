<script lang="ts">
  import { valueText } from '../title';
  import type { FieldDef } from '../types';
  // Fields of a type or parameters of a view, as they are defined: name, what it takes, what it means.
  let { fields, identity = [] }: { fields: Record<string, FieldDef>; identity?: string[] } = $props();
  const takes = (name: string, field: FieldDef) => [
    field.accepts?.length ? `${field.type} of ${field.accepts.join(', ')}` : field.type, field.required ? 'required' : '', identity.includes(name) ? 'identifies the record' : '',
    field.default !== undefined && field.default !== null ? `default ${valueText(field.default)}` : '',
  ].filter(Boolean).join(', ');
</script>

<dl>
  {#each Object.entries(fields) as [name, field] (name)}
    <dt><code class="wrap">{name}</code></dt>
    <dd class="quiet wrap">{takes(name, field)}</dd>
    <dd class="wrap">{field.description}{#if field.values?.length}<span class="values">{field.values.join(', ')}</span>{/if}</dd>
  {/each}
</dl>

<style>
  dl { display: grid; grid-template-columns: calc(var(--name) - 24px) minmax(0, 2fr) minmax(0, 3fr); gap: 5px 20px; align-items: baseline; }
  .values { display: block; }
  @media (max-width: 760px) { dl { grid-template-columns: minmax(0, 1fr); gap: 0; } dt { margin-top: 8px; } }
</style>
