<script lang="ts">
  import Mark from '../parts/Mark.svelte';
  import PrivacyLabel from '../parts/PrivacyLabel.svelte';
  import When from '../parts/When.svelte';
  import { place } from '../place.svelte';
  import { names } from '../store.svelte';
  import { factsOf, named, type Called } from '../title';
  import type { Memory } from '../types';
  import type { Alike } from './searches.svelte';
  // Records that say nearly the same, side by side.
  let { groups, called }: { groups: Alike[]; called: Called } = $props();
  /** So many of a group are shown until asked for the rest. */
  const FEW = 3;
  let open = $state.raw<string[]>([]);
</script>

{#snippet half(record: Memory, like?: Memory)}
  {const title = $derived(names.title(named(record)).title)}
  {const same = $derived(like !== undefined && names.title(named(like)).title === title)}
  {const facts = $derived(factsOf(record, title, record.type ? names.types.get(record.type) : undefined, undefined, called))}
  <a href={place.recordHref(record.id)} data-sveltekit-reset="false">
    <span class="badge"><Mark name={record.type ?? record.kind} /></span><span class="named"><span class={['title', { same }]}>{title}</span><PrivacyLabel scope={record.scope} /></span>
    <span class="quiet small sub">{record.type ?? record.kind}, {record.scope} · <When at={record.updated_at} />{#if facts}{' · '}{facts}{/if}</span>
  </a>
{/snippet}

{#each groups as { id, one, others } (id)}
  <div class="group" role="group" aria-label="Nearly the same">
    {@render half(one)}
    <div>{#each others.length > FEW + 1 && !open.includes(id) ? others.slice(0, FEW) : others as { record, similarity } (record.id)}<div class="other">{@render half(record, one)}<span class="alike"><strong>{Math.round(similarity * 100)} %</strong> alike</span></div>{/each}{#if others.length > FEW + 1 && !open.includes(id)}<button class="btn link" onclick={() => { open = [...open, id]; }}>{others.length - FEW} more</button>{/if}</div>
  </div>
{/each}

<style>
  .group { display: grid; grid-template-columns: minmax(0, 5fr) minmax(0, 6fr); column-gap: 12px; align-items: start; padding: 6px 0; border-top: 1px solid var(--border); }
  .group:first-child { border-top-color: transparent; }
  .other { display: grid; grid-template-columns: minmax(0, 1fr) 88px; align-items: start; }
  a { display: grid; grid-template-columns: 18px minmax(0, 1fr); column-gap: 12px; padding: 7px 12px; border-radius: var(--r); color: var(--text); }
  a:hover { background: var(--hover); text-decoration: none; }
  .badge { padding-top: 1px; }
  .named { display: flex; align-items: baseline; gap: 6px; }
  .named :global(.privacy-label) { flex: none; }
  .title { font-weight: 500; overflow-wrap: anywhere; display: -webkit-box; -webkit-line-clamp: 3; line-clamp: 3; -webkit-box-orient: vertical; overflow: hidden; }
  .same { -webkit-line-clamp: 1; line-clamp: 1; font-weight: 400; color: var(--muted); }
  .sub { grid-column: 2; display: -webkit-box; -webkit-line-clamp: 2; line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden; overflow-wrap: anywhere; }
  .alike { padding: 8px 12px 0 0; text-align: right; white-space: nowrap; font-size: 12.5px; color: var(--muted); }
  .btn { margin: 2px 0 6px 42px; font-size: 13px; }
  strong { font-weight: 600; color: var(--text); }
  @media (max-width: 760px) {
    .group { grid-template-columns: minmax(0, 1fr); padding: 8px 0; }
  }
</style>
