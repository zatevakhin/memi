<script lang="ts">
  import { untrack } from 'svelte';
  import { DEFAULT, type Line } from '../../lib/context/briefing';
  import { context, MORE } from '../../lib/context/task.svelte';
  import { Hold } from '../../lib/hold.svelte';
  import { Late } from '../../lib/late.svelte';
  import Icon from '../../lib/parts/Icon.svelte';
  import Mark from '../../lib/parts/Mark.svelte';
  import Note from '../../lib/parts/Note.svelte';
  import Nothing from '../../lib/parts/Nothing.svelte';
  import PrivacyLabel from '../../lib/parts/PrivacyLabel.svelte';
  import PrivacyNotice from '../../lib/parts/PrivacyNotice.svelte';
  import ScopePicker from '../../lib/parts/ScopePicker.svelte';
  import Trouble from '../../lib/parts/Trouble.svelte';
  import Waiting from '../../lib/parts/Waiting.svelte';
  import { place } from '../../lib/place.svelte';
  import { reasonsOf } from '../../lib/search/why';
  import { names, overview } from '../../lib/store.svelte';
  import { named } from '../../lib/title';

  overview.use();
  const { read } = context;
  read.use(() => context.question);
  // The answer changes as a whole, so it is held as one row.
  const held = new Hold(() => read.value && [read.value], (one) => `${one.answer.text} ${one.needs} ${one.answer.warnings.length}`);
  const answered = $derived(read.value?.question);
  $effect.pre(() => { void answered; untrack(held.apply); });
  const found = $derived(held.rows[0]);
  const late = new Late(() => found?.asked !== context.asked && !read.error);
  const stale = $derived(found?.asked !== context.asked);
  const warnings = $derived(read.value?.asked === context.asked ? read.value?.answer.warnings : undefined);

  const number = (value: number) => value.toLocaleString('en-US');
  const without = $derived(found?.answer.degraded?.map((one) => one.signal) ?? []);
  const pinnedMissing = $derived(found?.missing.slice(0, found.pinned.missing) ?? []);
  const otherMissing = $derived(found?.missing.slice(found.pinned.missing) ?? []);
  const others = $derived(Math.max(0, Math.min(context.listed, (found?.missing.length ?? 0)) - (found?.pinned.missing ?? 0)));
  let allPinned = $state(false);
  const FEW = 5;
  const sections: Record<string, string> = { pinned: 'Pinned', insights: 'Insight', recent: 'Recent and important', recall: 'Matches the task', qualification: 'Qualifies another record' };
  const reasonOf = ({ item }: Line) => {
    const match = found?.matches.get(item.id);
    const strongest = item.section === 'recall' && match ? reasonsOf(match, without).find((one) => one.part && ['Words', 'Meaning', 'Names'].includes(one.name)) : undefined;
    return strongest?.says ?? sections[item.section] ?? item.section.replace(/_/g, ' ');
  };
  const titleOf = ({ item }: Line) => { const record = found?.records.get(item.id); return record ? names.title(named(record)).title : item.summary; };
  const markOf = ({ item }: Line) => found?.records.get(item.id)?.type ?? item.kind;
  const where = (line: Line) => [markOf(line), overview.value?.scopes.total === 1 ? '' : line.item.scope].filter(Boolean).join(', ');

  let copied = $state(false);
  async function copy() {
    try { await navigator.clipboard.writeText(found!.answer.text); copied = true; setTimeout(() => { copied = false; }, 1500); } catch { /* It can be selected. */ }
  }
  const run = (event: Event) => { event.preventDefault(); context.ask(); };
</script>

{#snippet title(line: Line)}
  <span class="title"><span class="trunc">{titleOf(line)}</span><PrivacyLabel scope={line.item.scope} /></span>
{/snippet}

{#snippet missing(line: Line)}
  <li><a href={place.recordHref(line.item.id)} data-sveltekit-reset="false"><Mark name={markOf(line)} />{@render title(line)}<span class="trunc quiet small">{where(line)}</span><span class="count" title="Characters">{number(line.characters)}</span></a></li>
{/snippet}

{#if overview.value?.records === 0 && !overview.value.warnings?.some(({ code }) => code === 'privacy') && !found?.lines.length}<Nothing title="Context" line="What an agent would read for a task, and what would not fit." />
{:else}
<h1 class="unseen">Context</h1>
<PrivacyNotice {warnings} />
<form onsubmit={run}>
  <span class="ask"><input type="text" aria-label="Task" placeholder="A task, or nothing for the start of a session" bind:value={context.text} autocomplete="off" spellcheck="false" />{#if context.text}<button type="button" class="btn plain icon" aria-label="Clear" title="Clear" onclick={() => { context.text = ''; context.ask(); }}><Icon name="close" size={14} /></button>{/if}<button class="btn plain">Show</button></span>
  <ScopePicker bind:value={context.scopes} />
  <label class="size"><span class="quiet">Characters</span><input type="number" min="0" max="4294967295" step="1" placeholder={String(DEFAULT)} bind:value={() => context.characters, (value) => { context.characters = value === null || value === undefined ? '' : String(value); }} onchange={(event) => { if (event.currentTarget.reportValidity()) context.ask(); }} /></label>
</form>

{#if read.error && (stale || !found)}<div class="gap"><Trouble {read} /></div>
{:else if !found}<div class="gap"><Trouble {read} /></div>
{:else}
  <div class={['answer', { old: late.now }]} aria-busy={late.now} {@attach held.guard}>
    <div class="heading">
      <h2 class="wrap">{late.now ? 'Asking' : found.task ? `For \u201c${found.task}\u201d` : 'At the start of a session'}</h2>
      <Waiting list={held} />
    </div>
    <p class="full">
      <meter min="0" max={found.size} value={found.answer.used_chars} aria-label="Characters used"></meter>
      <span>{number(found.answer.used_chars)} of {number(found.size)} characters</span>
      <span class="quiet">{found.lines.length} {found.lines.length === 1 ? 'record' : 'records'}</span>
      <span class="quiet" title={found.answer.searched_scopes.slice(0, 60).join('\n')}>{found.answer.searched_scopes.length} {found.answer.searched_scopes.length === 1 ? 'scope' : 'scopes'} searched</span>
    </p>
    {#each found.answer.degraded ?? [] as one (one.signal)}
      <p class="note"><Note tone="warn">{one.signal === 'semantic' ? 'Searched by words only, not by meaning' : `Searched without ${one.signal}`}<span class="quiet">: {one.message ?? one.reason.replace(/_/g, ' ')}</span></Note></p>
    {/each}
    {#each found.excluded as id (id)}
      {const record = $derived(found.records.get(id))}
      <p class="note"><Note tone="warn">Left out, its evidence has changed: <a href={place.recordHref(id)} data-sveltekit-reset="false">{record ? names.title(named(record)).title : id} <PrivacyLabel scope={record?.scope} /></a></Note></p>
    {/each}
    {#each found.answer.warnings.filter((one) => one.code !== 'insight_excluded' && one.code !== 'privacy') as one, n (n)}<p class="note"><Note tone="warn">{one.message}</Note></p>{/each}

    {#if !found.lines.length && !found.missing.length}
      <p class="none">{found.task ? 'No record matches this task.' : 'Nothing is pinned, no insight is there and nothing recent is important. An agent starts with nothing.'}</p>
    {:else}
      {#if !found.lines.length}<p class="note"><Note tone="warn">Nothing fits in {number(found.size)} characters</Note></p>{/if}
      {#if pinnedMissing.length}
        <section aria-labelledby="pinned-missing">
          <div class="heading"><h3 id="pinned-missing"><Note tone="warn">{pinnedMissing.length} of {found.pinned.total} pinned records {pinnedMissing.length === 1 ? 'does' : 'do'} not fit</Note></h3><span class="small quiet">All pinned need {number(found.pinned.needs)} characters</span><button class="btn link small" onclick={() => context.resize(found.pinned.needs)}>Use {number(found.pinned.needs)}</button></div>
          <ul>{#each allPinned ? pinnedMissing : pinnedMissing.slice(0, FEW) as line (line.item.id)}{@render missing(line)}{/each}</ul>
          {#if pinnedMissing.length > FEW}<button class="btn link small" aria-expanded={allPinned} onclick={() => { allPinned = !allPinned; }}>{allPinned ? 'Fewer' : `${pinnedMissing.length - FEW} more`}</button>{/if}
        </section>
      {/if}
      {#if otherMissing.length}
        <section aria-labelledby="other-missing">
          <div class="heading"><h3 id="other-missing" class="plain">{number(otherMissing.length)} {found.task ? (otherMissing.length === 1 ? 'weaker match does' : 'weaker matches do') : pinnedMissing.length ? (otherMissing.length === 1 ? 'other does' : 'others do') : otherMissing.length === 1 ? 'record does' : 'records do'} not fit</h3><button class="btn link small" aria-expanded={others > 0} onclick={() => { context.listed = others ? 0 : found.pinned.missing + MORE; }}>{others ? 'Hide' : 'Show'}</button><span class="small quiet">Everything needs {number(found.needs)} characters</span><button class="btn link small" onclick={() => context.resize(found.needs)}>Use {number(found.needs)}</button></div>
          {#if others}
            <ul>{#each otherMissing.slice(0, others) as line (line.item.id)}{@render missing(line)}{/each}</ul>
            {#if otherMissing.length > others}<button class="btn link small" onclick={() => { context.listed += MORE; }}>More</button>{/if}
          {/if}
        </section>
      {/if}
      {#if found.lines.length}
        <section aria-labelledby="reads">
          <div class="heading"><h3 id="reads">What the agent reads</h3><button class="btn link small" onclick={copy}>{copied ? 'Copied' : 'Copy'}</button></div>
          <ol class="lines">
            {#each found.lines as line (line.item.id)}
              <li>
                <code class="wrap">{line.text}</code>
                <a href={place.recordHref(line.item.id)} data-sveltekit-reset="false" class={{ here: place.record === line.item.id }}>
                   <Mark name={markOf(line)} />{@render title(line)}<span class="count" title="Characters">{number(line.characters)}</span>
                  <span class="trunc quiet small sub"><span class="reason">{reasonOf(line)}</span> · {where(line)}</span>
                </a>
              </li>
            {/each}
          </ol>
        </section>
      {/if}
    {/if}
  </div>
{/if}
{/if}

<style>
  form { display: flex; gap: 12px; }
  .ask, .size { display: flex; align-items: center; gap: 10px; height: 46px; background: var(--panel); border: 1px solid var(--field-border); border-radius: var(--r); color: var(--muted); }
  .ask { flex: 1; min-width: 0; padding: 0 7px 0 16px; }
  .size { padding: 0 6px 0 14px; font-size: 13px; border-color: var(--border-strong); border-radius: var(--r-s); }
  .ask:focus-within, .size:focus-within { outline: 2px solid var(--accent); outline-offset: -1px; }
  input { min-width: 0; height: 100%; border: 0; outline: none; background: none; color: var(--text); }
  .ask input { flex: 1; font-size: 15px; }
  .size input { width: 84px; }
  form > :global(.scope-trigger) { height: 46px; padding: 0 16px; }
  .gap, .answer { margin-top: 28px; }
  .answer.old { opacity: 0.35; }
  .heading { display: flex; flex-wrap: wrap; align-items: baseline; gap: 2px 14px; }
  .full { display: flex; flex-wrap: wrap; align-items: center; gap: 6px 16px; margin-top: 6px; }
  meter { width: 160px; height: 6px; appearance: none; border: 0; background: var(--border); border-radius: 2px; overflow: hidden; }
  meter::-webkit-meter-bar { height: 6px; border: 0; border-radius: 2px; background: var(--border); }
  meter::-webkit-meter-optimum-value { background: var(--accent); }
  meter::-moz-meter-bar { background: var(--accent); }
  .note { padding: 4px 0; }
  .full + .note { margin-top: 10px; }
  .none { margin-top: 20px; }
  section { margin-top: 24px; }
  h3 { font-size: 14px; }
  .plain { font-weight: 500; }
  ul { margin: 2px -12px 0; }
  ul a { display: flex; align-items: center; gap: 12px; min-height: 32px; padding: 0 12px; border-radius: var(--r); color: var(--text); }
  ul a:hover { background: var(--hover); text-decoration: none; }
  .title { display: flex; min-width: 0; gap: 6px; align-items: baseline; }
  .title :global(.privacy-label) { flex: none; }
  ul .quiet { flex: 0 0 auto; max-width: 45%; }
  .count { margin-left: auto; }
  .lines { margin: 6px 0 0; padding: 0; list-style: none; border-top: 1px solid var(--border); }
  .lines li { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 400px); gap: 24px; border-bottom: 1px solid var(--border); }
  .lines li:hover, .lines li:has(.here) { background: var(--hover); }
  .lines code { padding: 9px 0 9px 12px; line-height: 1.5; }
  .lines a { display: grid; grid-template-columns: 18px minmax(0, 1fr) auto; column-gap: 12px; align-content: start; align-items: baseline; padding: 8px 12px; color: var(--text); user-select: none; }
  .lines a:hover { text-decoration: none; }
  .lines a :global(.mark) { align-self: center; grid-row: span 2; }
  .lines .title { font-weight: 500; }
  .sub { grid-column: 2 / 4; }
  .reason { color: var(--text); }
  @media (max-width: 1100px) { .lines li { grid-template-columns: minmax(0, 1fr) minmax(0, 300px); gap: 16px; } }
  @media (max-width: 760px) {
    form { flex-wrap: wrap; gap: 8px; }
    .ask { flex-basis: 100%; }
    form > :global(.scope-trigger), .size { height: 34px; flex: 1; min-width: 0; padding: 0 12px; }
    .size input { flex: 1; width: 60px; }
    .answer { margin-top: 16px; }
    .lines li { grid-template-columns: minmax(0, 1fr); gap: 0; }
    .lines code { padding: 9px 12px 0; }
    ul .quiet { display: none; }
  }
</style>
