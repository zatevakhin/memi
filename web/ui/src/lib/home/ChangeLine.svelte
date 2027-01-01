<script lang="ts">
  import { to } from '../address';
  import { lineTitle, type Line } from '../changes';
  import Mark from '../parts/Mark.svelte';
  import PrivacyLabel from '../parts/PrivacyLabel.svelte';
  import When from '../parts/When.svelte';
  import { place } from '../place.svelte';
  import { names } from '../store.svelte';
  // What happened to one record, entity or definition.
  let { line, scope }: { line: Line; scope: boolean } = $props();
  const record = $derived(line.record);
  const title = $derived(lineTitle(line, names.title));
  const mark = $derived(record ? record.type ?? record.kind : line.entity?.key.split(':')[0]);
  const facts = $derived([mark, scope ? line.scope : null].filter(Boolean).join(', '));
</script>

{#snippet body()}
  <span class="mark">{#if mark}<Mark name={mark} />{/if}</span>
  <span class="title"><span class="trunc">{title.title}</span><PrivacyLabel scope={line.scope} /></span>
  <When at={line.time} />
  <span class="trunc quiet small sub"><span class="what">{line.what}</span>{#if facts}<span>{facts}</span>{/if}{#if title.rest}<span class="rest">{title.rest}</span>{/if}</span>
{/snippet}

{#if record}<a class="line" href={place.recordHref(record.id)} data-sveltekit-reset="false">{@render body()}</a>
{:else if line.entity}<a class="line" href={to.entity(line.entity.key)}>{@render body()}</a>
{:else}<div class="line">{@render body()}</div>{/if}

<style>
  .line { display: grid; grid-template-columns: 18px minmax(0, 1fr) auto; column-gap: 12px; align-items: baseline; padding: 8px 12px; border-radius: var(--r); color: var(--text); }
  a.line:hover { background: var(--hover); text-decoration: none; }
  .mark { align-self: center; grid-row: span 2; }
  .title { display: flex; gap: 6px; align-items: baseline; font-weight: 500; }
  .title :global(.privacy-label) { flex: none; }
  .line :global(time) { color: var(--muted); font-size: 12.5px; }
  .sub { grid-column: 2 / 4; }
  .sub span + span::before { content: '\00b7'; margin: 0 6px; }
  .what { color: var(--text); }
</style>
