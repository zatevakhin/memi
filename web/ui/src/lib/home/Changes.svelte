<script lang="ts">
  import { untrack } from 'svelte';
  import { groupLines, linesOf, type Group, type Line } from '../changes';
  import { Hold, type Still } from '../hold.svelte';
  import { live } from '../live.svelte';
  import Waiting from '../parts/Waiting.svelte';
  import { dayAndTime, exact } from '../time.svelte';
  import { visit } from '../visit.svelte';
  import ChangeGroup from './ChangeGroup.svelte';
  import ChangeLine from './ChangeLine.svelte';

  let { still, short = false }: { still: Still; short?: boolean } = $props();
  type Row = Group | Line;
  /** Short where pinned views follow, so that the first of them is in sight. */
  const most = $derived(short ? 5 : 12);
  const EARLIER = 6;

  const since = $derived(visit.since);
  const fresh = $derived(since ? linesOf(live.events.filter((event) => event.time > since)) : []);
  const recent = $derived(linesOf(live.events));
  const incomplete = $derived(Boolean(since && fresh.length && live.coversFrom && live.coversFrom > since));
  const rows = $derived<Row[]>(!since ? recent.slice(0, most) : fresh.length ? groupLines(fresh) ?? fresh : recent.slice(0, Math.min(most, EARLIER)));
  const list = new Hold<Row>(() => rows, (row) => row.key, untrack(() => still));
  // Another visit has its own list.
  $effect.pre(() => { void since; untrack(list.apply); });
  /** Whether the rows are those from before the visit. They stay so until the reader takes in what is new. */
  const nothing = $derived(Boolean(since) && !list.rows.some((row) => ('lines' in row ? row.lines[0] : row).time > since!));
  let all = $state(false);
  const shown = $derived(all ? list.rows : list.rows.slice(0, most));
</script>

<section aria-labelledby="changes">
  <div class="heading">
    <h2 id="changes">{since ? 'Since your last visit' : 'Recent changes'}</h2>
    {#if since}<time class="quiet small" datetime={since} title={exact(since)}>{dayAndTime(since)}</time>{/if}
    <Waiting {list} />
  </div>
  {#if nothing}<p class="quiet none">Nothing new.{#if list.rows.length}{' '}The changes before:{/if}</p>{/if}
  {#if !since && !list.rows.length}<p class="quiet none">No changes recorded.</p>{/if}
  <div class="rows">
    {#each shown as row (row.key)}{#if 'lines' in row}<ChangeGroup group={row} {still} />{:else}<ChangeLine line={row} scope />{/if}{/each}
  </div>
  {#if list.rows.length > shown.length}<p class="end"><button class="btn link" onclick={() => { all = true; }}>{list.rows.length - shown.length} more</button></p>{/if}
  {#if incomplete && live.coversFrom}<p class="end quiet small">There are more changes. This list is complete from <time datetime={live.coversFrom} title={exact(live.coversFrom)}>{dayAndTime(live.coversFrom)}</time>.</p>{/if}
</section>

<style>
  .heading { display: flex; align-items: baseline; gap: 10px; min-height: 28px; }
  .heading :global(span:last-child) { margin-left: auto; }
  .rows { margin: 4px -12px 0; }
  .none, .end { padding: 4px 0; }
</style>
