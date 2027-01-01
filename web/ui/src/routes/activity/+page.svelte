<script lang="ts">
  import { untrack } from 'svelte';
  import EventLine from '../../lib/activity/EventLine.svelte';
  import { filter } from '../../lib/activity/filter.svelte';
  import { days, happened, happenings } from '../../lib/activity/happened';
  import { Still } from '../../lib/hold.svelte';
  import { Late } from '../../lib/late.svelte';
  import { live, Stream } from '../../lib/live.svelte';
  import Icon from '../../lib/parts/Icon.svelte';
  import Note from '../../lib/parts/Note.svelte';
  import Nothing from '../../lib/parts/Nothing.svelte';
  import PrivacyNotice from '../../lib/parts/PrivacyNotice.svelte';
  import Pick, { type Option } from '../../lib/parts/Pick.svelte';
  import ScopePicker from '../../lib/parts/ScopePicker.svelte';
  import Select from '../../lib/parts/Select.svelte';
  import type { Change } from '../../lib/types';
  import { catalog, isEmpty, names, overview } from '../../lib/store.svelte';
  import { clock, dayAndTime, dayName, exact } from '../../lib/time.svelte';

  overview.use();
  const stream = $derived(filter.query ? new Stream(filter.query) : live);
  $effect(() => { const mine = stream; if (mine !== live) return untrack(() => mine.start()); });

  // New lines wait while the reader is on a line or further down, and the lines there stay.
  const still = new Still();
  let down = $state(false);
  const held = $derived(still.held || down);
  let shown = $state.raw<{ stream?: Stream; events: Change[]; reset?: number; awaitingSnapshot?: boolean }>(live.status === 'waiting' ? { events: [] } : { stream: live, events: live.events, reset: live.reset });
  $effect.pre(() => {
    const next = { stream, events: stream.events, reset: stream.reset, awaitingSnapshot: stream.status === 'waiting' };
    const previous = untrack(() => shown);
    if (previous.stream !== stream || previous.reset !== next.reset || (stream.status === 'up' && (previous.awaitingSnapshot || !held))) shown = next;
  });
  const last = $derived(shown.events.at(-1)?.seq ?? 0);
  const waiting = $derived(shown.stream === stream ? stream.events.filter((event) => event.seq > last).length : 0);
  const apply = () => { shown = { stream, events: stream.events, reset: stream.reset }; scrollTo({ top: 0 }); };

  const lines = $derived(happened(shown.events));
  const late = new Late(() => shown.stream !== stream);
  const scoped = $derived(overview.value?.scopes.total !== 1);

  /** What the store has comes first, then what its packages define. */
  const types = $derived.by(() => {
    const used = (overview.value?.record_types.items ?? []).map((group) => (group.type ? { by: 'type', name: group.type } : { by: 'untyped', name: group.kind }));
    const all = [...used, ...[...names.types.keys()].map((name) => ({ by: 'type', name })), ...[...names.kinds.keys()].map((name) => ({ by: 'untyped', name }))];
    return [...new Map(all.map(({ by, name }): [string, Option] => [`${by} ${name}`, { value: `${by} ${name}`, title: name, mark: name, quiet: by === 'type' || !names.types.size ? undefined : names.types.has(name) ? 'untyped' : 'kind' }])).values()];
  });
  const find = async (text: string) => { const found = types.filter((one) => one.title.toLowerCase().includes(text.toLowerCase())); return { options: found.slice(0, 40), total: found.length }; };
  const choose = (option?: Option) => {
    const [by, ...name] = option?.value.split(' ') ?? [];
    filter.type = option && { by: by as 'type' | 'untyped', name: name.join(' ') };
  };
  const label = $derived(names.types.size ? 'Types' : 'Kinds');
</script>

<svelte:window onscroll={() => { down = scrollY > 8; }} />

{#if isEmpty()}<Nothing title="Activity" line="Every change to the store, as it happens." />
{:else}
  <h1 class="unseen">Activity</h1>
  <div class="tools">
    <ScopePicker bind:value={filter.scopes} />
    <div class="pick"><Pick {label} inside empty="All" chosen={filter.type?.name} mark={filter.type?.name} {find} onpick={choose} /></div>
    <div class="pick"><Select label="Changes" inside value={filter.what || 'all'} options={[{ value: 'all', title: 'All' }, ...happenings]} onchange={(what) => { filter.what = what === 'all' ? '' : what; }} /></div>
    <label title="Embedding, and comparing for near-duplicates"><input type="checkbox" bind:checked={filter.technical} />Background work</label>
    <span class="sign small" role="status">
      {#if stream.status === 'up'}<Note tone="ok"><span class="up">Connected</span></Note>
      {:else if stream.status === 'down'}<span class="off"><Icon name="offline" />Disconnected, trying again</span>{/if}
    </span>
  </div>
  <div class="new" aria-live="polite">{#if waiting}<button class="btn" onclick={apply}>{waiting} new</button>{/if}</div>
  <PrivacyNotice warnings={stream.warnings} />
  {#if stream.gap}<p class="gap"><Note tone="warn">Some changes after <time datetime={stream.gap} title={exact(stream.gap)}>{dayAndTime(stream.gap)}</time> may be missing</Note></p>{/if}
  {#if lines.length}
    <div class={['list', { old: late.now }]} aria-busy={late.now} {@attach still.guard}>
      {#each days(lines) as day (day.day)}
        <h2 class="small quiet">{dayName(day.lines[0].time, clock.now)}</h2>
        <ul>{#each day.lines as event (event.seq)}<li><EventLine {event} {scoped} /></li>{/each}</ul>
      {/each}
    </div>
    {#if stream.coversFrom && shown.stream === stream}<p class="quiet small end">Older changes are not listed.</p>{/if}
  {:else if shown.stream === stream && stream.status !== 'waiting' && catalog.value}
    <p class="none">{filter.limited ? 'No such change is recorded.' : 'No changes are recorded.'}{#if filter.limited}{' '}<button class="btn link" onclick={filter.clear}>Show all</button>{/if}</p>
  {/if}
{/if}

<style>
  .tools { display: flex; flex-wrap: wrap; align-items: center; gap: 10px 12px; font-size: 13px; }
  .pick, .tools > :global(.scope-trigger) { width: 190px; }
  .pick { display: flex; }
  .pick > :global(*) { flex: 1; min-width: 0; }
  label { display: flex; align-items: center; gap: 7px; min-height: 32px; margin-left: 6px; white-space: nowrap; }
  .sign { display: flex; margin-left: auto; color: var(--muted); }
  .off { display: flex; align-items: center; gap: 6px; color: var(--bad); }
  /* Takes no room, so that it can come and go. */
  .new { position: sticky; top: calc(var(--top) + 8px); z-index: 10; height: 0; display: flex; justify-content: center; }
  .new .btn { box-shadow: var(--pop); color: var(--accent); }
  .gap { margin-top: 20px; }
  /* The first column holds the times, 48px or what they need, and the 12px before them. */
  .list { display: grid; grid-template-columns: minmax(60px, auto) minmax(0, 1fr); column-gap: 12px; margin: 12px -12px 0; }
  .list > *, li { grid-column: 1 / -1; }
  ul, li { display: grid; grid-template-columns: subgrid; min-width: 0; }
  .list.old { opacity: 0.35; }
  h2 { padding: 16px 12px 4px; font-weight: 500; }
  .end { padding: 12px 0; }
  .none { margin-top: 28px; }
  @media (max-width: 760px) {
    .tools { gap: 8px; }
    .pick, .tools > :global(.scope-trigger) { flex: 1 1 40%; width: auto; min-width: 0; }
    .pick + .pick { flex-basis: 96px; }
    label { margin-left: 0; }
    /* The icon alone; read out it still has its word. */
    .up { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); }
  }
</style>
