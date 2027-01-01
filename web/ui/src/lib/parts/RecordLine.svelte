<script lang="ts">
  import type { Snippet } from 'svelte';
  import { stateSays, tooPrivate, waitSays } from '../lifetime';
  import { place } from '../place.svelte';
  import { excerptOf, piecesOf } from '../search/why';
  import { names, overview } from '../store.svelte';
  import { factsOf, named, type Called } from '../title';
  import type { Memory } from '../types';
  import Mark from './Mark.svelte';
  import PrivacyLabel from './PrivacyLabel.svelte';
  import When from './When.svelte';
  // One record in a list: what it is called, and quietly what it is and what else it says.
  type Props = {
    record: Memory; query?: string;
    /** What the list says about all of its records already. */ leave?: ('type' | 'scope')[];
    /** Shown instead of what the title leaves out. */ says?: string;
    /** The entity the list is about. */ about?: string;
    /** Names of the entities in its fields. */ called?: Called;
    time?: boolean; end?: Snippet; below?: Snippet;
  };
  let { record, query = '', leave = [], says, about, called, time = true, end, below }: Props = $props();
  const title = $derived(names.title(named(record), called));
  const mark = $derived(record.type ?? record.kind);
  const facts = $derived([leave.includes('type') ? '' : mark, leave.includes('scope') || overview.value?.scopes.total === 1 ? '' : record.scope].filter(Boolean).join(', '));
  /** Where the words of the query stand in the text, unless the title shows them; else what the title leaves out. */
  const rest = $derived.by(() => {
    if (says !== undefined) return says;
    const text = record.text?.trim() ?? '';
    return (query && !text.startsWith(title.title.replace(/\u2026$/, '')) && excerptOf(text, query)) || title.rest || factsOf(record, title.title, record.type ? names.types.get(record.type) : undefined, about, called);
  });
</script>

{#snippet words(text: string)}{#if query}{#each piecesOf(text, query) as piece, n (n)}{#if piece.hit}<mark>{piece.text}</mark>{:else}{piece.text}{/if}{/each}{:else}{text}{/if}{/snippet}

<div class="line">
  <a class={{ bare: leave.includes('type') }} href={place.recordHref(record.id)} data-sveltekit-reset="false">
    {#if !leave.includes('type')}<span class="badge"><Mark name={mark} /></span>{/if}
    <span class="title"><span class="trunc">{@render words(title.title)}</span><PrivacyLabel scope={record.scope} /></span>
    {#if facts || rest || record.state !== 'live'}<span class={['trunc quiet small sub', { whole: tooPrivate(record) }]}>{#if record.state !== 'live'}<span class="state">{stateSays(record)}</span>{/if}{#if waitSays(record)}<span class="state">{waitSays(record)}</span>{/if}{#if facts}<span>{facts}</span>{/if}{#if rest}<span>{@render words(rest)}</span>{/if}</span>{/if}
  </a>
  <span class="end">{#if time}<When at={record.updated_at} />{/if}{@render end?.()}</span>
  {#if below}<div class="below">{@render below()}</div>{/if}
</div>

<style>
  .line { display: grid; grid-template-columns: minmax(0, 1fr) auto; align-items: center; border-radius: var(--r); }
  .line:hover { background: var(--hover); }
  a { display: grid; grid-template-columns: 18px minmax(0, 1fr); column-gap: 12px; align-items: baseline; padding: 7px 12px; border-radius: var(--r); color: var(--text); min-height: 36px; align-content: center; }
  a:hover { text-decoration: none; }
  a.bare { grid-template-columns: minmax(0, 1fr); }
  .bare > .sub { grid-column: 1; }
  .bare ~ .below { padding-left: 12px; }
  .badge { align-self: center; grid-row: span 2; }
  .title { display: flex; gap: 6px; align-items: baseline; font-weight: 500; }
  .title :global(.privacy-label) { flex: none; }
  .sub { grid-column: 2; }
  .sub > span:not(:last-child)::after { content: '\00b7'; margin: 0 6px; color: var(--muted); }
  .sub.whole { white-space: normal; }
  .state { color: var(--text); }
  .end { display: flex; flex-direction: column; align-items: flex-end; padding-right: 12px; color: var(--muted); font-size: 12.5px; }
  .below { grid-column: 1 / 3; padding: 0 12px 10px 42px; min-width: 0; }
  @media (max-width: 760px) { .title .trunc { white-space: normal; overflow-wrap: anywhere; display: -webkit-box; -webkit-line-clamp: 2; line-clamp: 2; -webkit-box-orient: vertical; }
    /* Why a record is not live takes the room of the rest, which then goes below it. */
    .sub:has(.state) { white-space: normal; }
    .sub:has(.state) > span { display: inline-block; max-width: 100%; overflow-wrap: anywhere; }
  }
  mark { background: var(--accent-soft); color: inherit; border-radius: 2px; }
</style>
