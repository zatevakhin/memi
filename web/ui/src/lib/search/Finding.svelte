<script lang="ts">
  import type { Check } from '../filters';
  import Note from '../parts/Note.svelte';
  import { place } from '../place.svelte';
  import { names } from '../store.svelte';
  import { named } from '../title';
  import type { Memory } from '../types';
  import { lacks, sourceSays } from './findings';
  // What a check found on one record.
  let { check, record, others }: { check: Check; record: Memory; others: Memory[] } = $props();
  const { missing, rejected } = $derived(lacks(record, record.type ? names.types.get(record.type) : undefined));
  const sources = $derived((record.derived_from ?? []).map((source) => ({ ...source, says: sourceSays(source), record: others.find((other) => other.id === source.id) })).filter((source) => source.says));
</script>

<div class="finding small">
  {#if check === 'incomplete'}
    {#if missing.length}<Note tone="warn"><span class="quiet">Missing</span> {missing.join(', ')}</Note>{/if}
    {#each rejected as { field, value } (field)}<Note tone="warn"><span class="quiet">Not accepted</span> {field}: {value}</Note>{/each}
  {:else if check === 'evidence'}
    {#each sources as source (source.id)}
      <Note tone="warn">{#if source.record}<a class="wrap" href={place.recordHref(source.id)} data-sveltekit-reset="false">{names.title(named(source.record)).title}</a>{:else}<span class="quiet">A record <code>{source.id.slice(-8)}</code></span>{/if} <span class="quiet">{source.says}</span></Note>
    {/each}
  {:else if check === 'embedding' && record.embedding.error}<Note tone="bad"><span class="wrap">{record.embedding.error.message}</span></Note>{/if}
</div>

<style>.finding { display: flex; flex-direction: column; align-items: flex-start; gap: 3px; }</style>
