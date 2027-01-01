<script lang="ts">
  import { to } from '../address';
  import { stateSays } from '../lifetime';
  import { names } from '../store.svelte';
  import { cut, keyName, named, valueText } from '../title';
  import type { Memory } from '../types';
  import Name from './Name.svelte';
  import Note from './Note.svelte';
  import PrivacyLabel from './PrivacyLabel.svelte';
  // What a record says: its title, its text and its fields. `called` has the names of its entities.
  type Props = { record: Memory; called: Map<string, string | null>; /** Cuts a long text until asked for all. */ brief?: boolean; /** A page about one entity has its name and says so once. */ of?: { key: string; title: string }; heading?: 'h1' | 'h2' };
  let { record, called, brief = false, of, heading = 'h2' }: Props = $props();
  const type = $derived(record.type ? names.types.get(record.type) : undefined);
  const short = $derived(names.title(named(record)).title);
  /** The title in full: a cut one is the start of a field or of the text, which then need not follow again. */
  const title = $derived.by(() => {
    if (!short.endsWith('\u2026')) return short;
    const all = [...Object.values(record.fields).filter((value) => typeof value === 'string'), record.text ?? ''];
    return all.map((value) => value.trim()).find((value) => !value.includes('\n') && cut(value) === short) ?? short;
  });
  /** The authored text, unless the title already says all of it. */
  const text = $derived.by(() => {
    const text = record.text?.trim() ?? '';
    return !text || text === title || cut(text) === title ? '' : text;
  });
  const plain = (text: string) => text.toLowerCase().replace(/[-_\s]+/g, ' ');
  const said = $derived(of !== undefined && [of.title, of.key, keyName(of.key)].some((name) => plain(name) === plain(title)));
  const fields = $derived.by(() => {
    if (!record.type) return [];
    const issues = record.validation.issues ?? [];
    const all = [...new Set([...Object.keys(type?.fields ?? {}), ...Object.keys(record.fields)])];
    return all.map((name) => ({ name, def: type?.fields[name], value: record.fields[name], issue: issues.find((issue) => issue.field === name) }))
      .filter(({ def, value, issue }) => issue || (value !== of?.key && value !== undefined && value !== null && valueText(value, def) !== title));
  });
  const LONG = 700;
  let all = $state(false);
  const folded = $derived(brief && !all && (text.length > LONG || text.split('\n').length > 14));
</script>

<section class="said">
  <PrivacyLabel scope={record.scope} />
  {#if !said}<svelte:element this={heading} class={['title wrap', { long: title.length > 120 }]}>{title}</svelte:element>{/if}
  {#if record.state !== 'live'}<Note tone="warn">{stateSays(record)}{record.status_reason && record.forgotten_by !== 'type' ? `: ${record.status_reason}` : ''}</Note>{/if}
  {#if record.support === 'needs_review' || record.support === 'unsupported'}<Note tone="warn">Its evidence has changed</Note>{/if}
  {#if text}<p class={['text wrap', { folded }]}>{text}</p>{/if}
  {#if folded}<button class="btn link" onclick={() => { all = true; }}>All of the text</button>{/if}
</section>
{#if fields.length}
  <dl>
    {#each fields as { name, def, value, issue } (name)}
      <dt title={def?.description}><Name {name} /></dt>
      <dd class="wrap">
        {#if issue}<Note tone="warn">{issue.code === 'missing_required' || issue.rejected === undefined ? 'Missing' : `Not accepted: ${valueText(issue.rejected)}`}</Note>
        {:else if def?.type === 'entity' && typeof value === 'string'}<a href={to.entity(value)}>{called.get(value) || keyName(value)}</a>
        {:else}{valueText(value, def)}{/if}
      </dd>
    {/each}
  </dl>
{/if}

<style>
  .said { display: flex; flex-direction: column; align-items: flex-start; gap: 8px; }
  .title { font-size: 17px; line-height: 1.35; }
  .text { white-space: pre-wrap; }
  .long { font-size: 14px; font-weight: 500; line-height: 1.5; }
  .folded { display: -webkit-box; -webkit-line-clamp: 12; line-clamp: 12; -webkit-box-orient: vertical; overflow: hidden; }
  dl { display: grid; grid-template-columns: minmax(90px, max-content) minmax(0, 1fr); gap: 7px 16px; font-size: 13.5px; }
  dt { color: var(--muted); max-width: 150px; overflow-wrap: break-word; }
</style>
