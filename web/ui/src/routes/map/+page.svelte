<script lang="ts">
  import { Hold } from '../../lib/hold.svelte';
  import { isCurrent } from '../../lib/map/layout';
  import { map } from '../../lib/map/map.svelte';
  import Plot from '../../lib/map/Plot.svelte';
  import type { MapRow } from '../../lib/map/projection';
  import { groupings, projections, settings, type Grouping } from '../../lib/map/settings.svelte';
  import Mark from '../../lib/parts/Mark.svelte';
  import Note from '../../lib/parts/Note.svelte';
  import Nothing from '../../lib/parts/Nothing.svelte';
  import PrivacyLabel from '../../lib/parts/PrivacyLabel.svelte';
  import Trouble from '../../lib/parts/Trouble.svelte';
  import Waiting from '../../lib/parts/Waiting.svelte';
  import { place } from '../../lib/place.svelte';
  import { searches } from '../../lib/search/searches.svelte';
  import { embeddings, names, notEmbedded, overview, scopes } from '../../lib/store.svelte';

  map.use();
  overview.use();
  embeddings.use();
  scopes.use();

  const layout = $derived(map.layout);
  const by = $derived(settings.color);
  const groupOf = (row: MapRow) => (by === 'type' ? row.type ?? row.kind : row[by]);
  const markSort = $derived(by === 'type' ? undefined : by);
  /** Records that are not current are left out until somebody asks for them, as on the other pages. */
  const gone = $derived(layout?.rows.filter((row) => !isCurrent(row)).length ?? 0);
  const rows = $derived((layout?.rows ?? []).filter((row) => settings.past || isCurrent(row)));
  const groups = $derived.by(() => {
    const counts = new Map<string, number>();
    for (const row of rows) counts.set(groupOf(row), (counts.get(groupOf(row)) ?? 0) + 1);
    return [...counts].map(([name, count]) => ({ name, count })).sort((a, b) => b.count - a.count || (a.name < b.name ? -1 : 1));
  });
  const list = new Hold(() => layout && groups, (group) => group.name);
  const tabs = $derived<Record<Grouping, string>>({ type: names.types.size ? 'Types' : 'Kinds', scope: 'Scopes', state: 'States' });

  const latest = $derived(searches.latest);
  const matches = $derived.by(() => { const ids = new Set(latest?.ids); return new Set(rows.flatMap((row) => (ids.has(row.id) ? [row.id] : []))); });
  const hiddenMatches = $derived.by(() => { const ids = new Set(latest?.ids); return settings.past ? 0 : (layout?.rows ?? []).filter((row) => !isCurrent(row) && ids.has(row.id)).length; });
  /** `matches` or `group name`: pointed at in the legend, or chosen there. */
  let over = $state<string>();
  let chosen = $state<string>();
  const single = $derived(over ?? chosen);
  const out = $derived(!single ? undefined : single === 'matches' ? (row: MapRow) => matches.has(row.id) : (row: MapRow) => groupOf(row) === single.slice(6));
  function colour(next: Grouping) { settings.color = next; if (chosen !== 'matches') chosen = undefined; list.apply(); }

  function showPast(on: boolean) {
    settings.past = on;
    list.apply();
    // What is chosen may have gone with them, and then nothing would stand out.
    if (chosen === 'matches' ? !matches.size : !groups.some(({ name }) => chosen === `group ${name}`)) chosen = undefined;
  }

  const reasons: Record<string, string> = { no_basis: 'there are too few records', generation_changed: 'the embeddings have just changed', incompatible_vector: 'it does not fit the embeddings', semantic_timeout: 'the embedding endpoint did not answer in time' };
  const pointless = $derived(!latest ? undefined : !latest.semantic ? 'It compared words only, so it has no place here.' : map.mode === 'umap' ? 'Its own place shows in PCA only.' : map.queryMissing ? `It has no place here: ${reasons[map.queryMissing] ?? map.queryMissing.replace(/_/g, ' ')}.` : undefined);

  /** Enough to have shifted what the layout says. */
  const stale = $derived(layout && layout.added >= Math.max(20, 0.05 * layout.rows.length));
  const status = $derived(embeddings.value);
  /** Not waiting and not failed: these records never get a point. */
  const leftOut = $derived.by(() => {
    const count = status?.excluded;
    const used = new Set(overview.value?.record_types.items.map(({ type }) => type));
    const which = notEmbedded().map(({ name }) => name).filter((name) => used.has(name)).join(', ');
    return count ? `${count} ${count === 1 ? 'record has' : 'records have'} no point, because the type is not embedded${which && `: ${which}`}.` : '';
  });
  const none = $derived(!status ? '' : !status.endpoint ? 'No embeddings are configured, so there is nothing to place.'
    : status.pending ? `${status.pending} ${status.pending === 1 ? 'record is' : 'records are'} waiting to be embedded.` : status.failed ? `${status.failed} ${status.failed === 1 ? 'record' : 'records'} could not be embedded.` : leftOut || 'No record has an embedding.');
  let tall = $state(0);
</script>

{#snippet hidden(text: string)}<p class="quiet small">{text}. <button class="btn link" onclick={() => showPast(true)}>Show</button></p>{/snippet}

<svelte:window bind:innerHeight={tall} />

{#if overview.value?.records === 0 && !map.total}<Nothing title="Map" line="Every record as a point, those that say something alike close together." />
{:else if !layout}<h1>Map</h1><Trouble read={map.read} />
{:else if !layout.rows.length}<h1>Map</h1><p class="quiet none">{none}</p>
{:else}
  <div class="map" style:--tall="{tall}px">
    <div class="picture">
      <div class="top">
        <h1 class="unseen">Map</h1>
        <p class="status" role="status">
          {#if map.read.error}<Note tone="bad">{map.read.error.message}</Note>
          {:else if map.working !== undefined}<span class="busy">Working out UMAP</span><progress value={map.working} aria-label="UMAP"></progress>
          {:else if settings.projection === 'umap' && (map.noUmap || map.failed)}<Note tone="warn">{map.noUmap ?? map.failed}</Note>
          {:else if !settings.live}<span class="quiet">{map.waiting.size ? `Paused, ${map.waiting.size}${map.unsure ? ' or more' : ''} ${map.waiting.size === 1 ? 'change waits' : 'changes wait'}` : map.unsure ? 'Paused, changes may wait' : 'Paused'}</span>
          {:else if stale}<span>{layout.added} added</span><button class="btn link" onclick={map.anew}>Lay out anew</button>
          {:else}<span class="quiet">{rows.length} {rows.length === 1 ? 'record' : 'records'}</span>{/if}
        </p>
        <div class="tools">
          <div class="modes" role="group" aria-label="Projection">{#each projections as mode (mode)}<button aria-pressed={settings.projection === mode} title={mode === 'pca' ? 'Keeps the large distances' : 'Keeps neighbours together'} onclick={() => { settings.projection = mode; }}>{mode.toUpperCase()}</button>{/each}</div>
          <label><input type="checkbox" bind:checked={settings.labels} />Labels</label>
          <label><input type="checkbox" bind:checked={() => settings.live, (on) => { settings.live = on; if (on) map.resume(); }} />Live</label>
          {#if gone}<label><input type="checkbox" bind:checked={() => settings.past, showPast} />{gone} not current</label>{/if}
        </div>
      </div>
      <div class="canvas">
        <Plot {layout} label="Map of {rows.length} records" past={settings.past} markOf={(row) => names.mark(groupOf(row), markSort)} {out} {matches} query={map.mode === 'pca' ? map.query : undefined}
          selected={place.record} labels={settings.labels} view={map.views[map.mode]} whole={map.whole} onview={map.move} onwhole={(whole) => { map.whole = whole; }} onopen={place.openRecord} />
      </div>
    </div>
    <aside aria-label="Legend">
      {#if latest}
        <section>
          <button class="group" aria-pressed={chosen === 'matches'} disabled={!matches.size} onpointerenter={() => { over = 'matches'; }} onpointerleave={() => { over = undefined; }} onclick={() => { chosen = chosen === 'matches' ? undefined : 'matches'; }}><span class="ring"></span><span class="trunc">Matches of “{latest.query}”</span><span class="count">{matches.size}</span></button>
          {#if hiddenMatches}{@render hidden(hiddenMatches === 1 ? '1 match is not current' : `${hiddenMatches} matches are not current`)}{/if}
          {#if pointless}<p class="quiet small">{pointless}</p>{/if}
        </section>
      {/if}
      <div class="tabs" role="group" aria-label="Coloured by">{#each groupings as one (one)}<button aria-pressed={by === one} onclick={() => colour(one)}>{tabs[one]}</button>{/each}</div>
      <ul {@attach list.guard}>
        {#each list.rows as group (group.name)}
          {const id = $derived(`group ${group.name}`)}
          <li><button class="group" aria-pressed={chosen === id} onpointerenter={() => { over = id; }} onpointerleave={() => { over = undefined; }} onclick={() => { chosen = chosen === id ? undefined : id; }}><Mark name={group.name} of={markSort} /><span class="trunc" title={group.name}>{group.name}</span>{#if by === 'scope'}<PrivacyLabel scope={group.name} />{/if}<span class="count">{group.count}</span></button></li>
        {/each}
      </ul>
      <Waiting {list} />
      {#if by === 'state' && gone && !settings.past}{@render hidden(gone === 1 ? '1 record is not current' : `${gone} records are not current`)}
      {:else if gone && settings.past}<p class="quiet small">Hollow points are not current.</p>{/if}
      {#if leftOut && status?.endpoint}<p class="quiet small">{leftOut}</p>{/if}
    </aside>
  </div>
{/if}

<style>
  :global(main#main:has(> .map)) { width: auto; margin: 0; padding: 0; }
  .map { display: grid; grid-template-columns: minmax(0, 1fr) 330px; height: calc(100vh - var(--top)); }
  .picture { min-width: 0; display: flex; flex-direction: column; }
  .top { display: flex; align-items: center; justify-content: space-between; gap: 16px; height: 48px; padding: 0 16px 0 24px; flex: none; }
  .status { display: flex; align-items: center; gap: 10px; min-width: 0; white-space: nowrap; }
  progress { width: 90px; height: 4px; appearance: none; border: 0; background: var(--border); }
  progress::-webkit-progress-bar { background: var(--border); }
  progress::-webkit-progress-value { background: var(--accent); }
  progress::-moz-progress-bar { background: var(--accent); }
  .tools { display: flex; align-items: center; gap: 18px; font-size: 13px; }
  .tools label { display: flex; align-items: center; gap: 7px; min-height: 32px; white-space: nowrap; }
  .modes { display: flex; flex: none; border: 1px solid var(--border-strong); border-radius: var(--r-s); overflow: hidden; }
  .modes button { height: 28px; padding: 0 11px; border: 0; background: var(--panel); color: var(--muted); font-size: 13px; }
  .modes button + button { border-left: 1px solid var(--border-strong); }
  .modes button:hover { background: var(--hover); }
  .modes button[aria-pressed='true'] { background: var(--hover); color: var(--text); font-weight: 600; }
  .modes button:focus-visible { outline-offset: -2px; }
  .canvas { flex: 1; min-height: 0; }
  aside { overflow-y: auto; padding: 20px 24px 40px; background: var(--panel); border-left: 1px solid var(--border); }
  aside section { margin-bottom: 16px; }
  .tabs { display: flex; gap: 18px; margin-bottom: 12px; }
  .tabs button { padding: 4px 0; border: 0; border-bottom: 2px solid transparent; background: none; color: var(--muted); }
  .tabs button:hover { color: var(--text); }
  .tabs button[aria-pressed='true'] { color: var(--text); font-weight: 600; border-color: var(--text); }
  ul { margin: 0 -10px; }
  section .group { margin: 0 -10px; width: calc(100% + 20px); }
  .group { display: flex; align-items: center; gap: 10px; width: 100%; min-height: 32px; padding: 0 10px; border: 0; border-radius: var(--r); background: none; text-align: left; }
  .group:hover { background: var(--hover); }
  .group[aria-pressed='true'] { background: var(--accent-soft); }
  .group:disabled { cursor: default; color: var(--muted); background: none; }
  .group .count { margin-left: auto; }
  .ring { flex: none; width: 14px; height: 14px; margin: 2px; border: 1.5px solid currentColor; border-radius: var(--r); }
  .none { margin-top: 8px; }
  @media (max-width: 1100px) { .map { grid-template-columns: minmax(0, 1fr) 250px; } aside { padding-inline: 20px; } }
  @media (max-width: 760px) {
    .map { display: flex; flex-direction: column; height: auto; }
    .top { flex-wrap: wrap; height: auto; gap: 2px 12px; padding: 8px 12px; }
    .tools { flex-wrap: wrap; gap: 0 14px; }
    .canvas { flex: none; height: calc(var(--tall) * 0.6); }
    aside { padding: 16px 12px 40px; border-left: 0; border-top: 1px solid var(--border); }
  }
</style>
