<script lang="ts">
  import { to } from '../address';
  import { names } from '../store.svelte';
  import { fan, MIDDLE, ROW } from './fan';
  import type { MemberPicture, Neighbour, Ties } from './member';
  import Stage from './Stage.svelte';
  import { fitText, widthOf } from './text';

  type Props = { member: MemberPicture; id: string; width: number; height: number; /** Opens the list of a bunch or a state. */ onmore: (id: string) => void };
  let { member, id, width, height, onmore }: Props = $props();
  const picture = $derived(fan(member.bunches, width, height, member.past.length));
  const narrow = $derived(width < 620);
  const bunches = $derived(new Map(member.bunches.map((bunch) => [bunch.id, bunch])));
  let moved = $state.raw(new Map<string, { x: number; y: number }>());

  const titleOf = (one: Neighbour) => {
    const title = one.record ? names.title(one.record).title : one.label ?? `Unavailable ${one.id.slice(-8)}`;
    const level = one.scope && names.scopePrivacy.get(one.scope);
    return level && level !== 'normal' ? `${level} - ${title}` : title;
  };
  const middle = $derived.by(() => {
    const text = fitText(titleOf(member.middle), narrow ? width - 70 : MIDDLE - 44, 14, 600);
    const w = Math.ceil(widthOf(text, 14, 600)) + 44;
    const shift = moved.get('') ?? { x: 0, y: 0 };
    return { text, w, x: (narrow ? 8 + w / 2 : picture.middle.x) + shift.x, y: picture.middle.y + shift.y };
  });
  const rows = $derived(picture.rows.map((row) => {
    const bunch = bunches.get(row.bunch)!;
    const key = row.kind === 'item' ? `${row.bunch} ${row.item.id}` : `${row.bunch} ${row.kind}`;
    const shift = moved.get(key) ?? { x: 0, y: 0 };
    return { ...row, key, tie: bunch, x: row.at.x + shift.x, y: row.at.y + shift.y };
  }));
  /** What is not current, one node for each state. */
  const past = $derived(member.past.map(({ id, text }, n) => {
    const w = Math.ceil(widthOf(text, 13)) + 28;
    const { x, y } = picture.single[n];
    return { id, text, w, x: narrow ? x : x - w / 2, y };
  }));
  const open = (event: KeyboardEvent, id: string) => { if (event.key === 'Enter' || event.key === ' ') { event.preventDefault(); onmore(id); } };
  /** From the middle to the inner end of a row. */
  function pathOf(row: (typeof rows)[number]) {
    if (narrow) return `M20 ${middle.y + 16}V${row.y - 6}q0 6 6 6H36`;
    const start = middle.x + (row.side * middle.w) / 2;
    const end = row.side === 1 ? row.x : row.x + picture.room;
    const bend = (end - start) * 0.5;
    return `M${start} ${middle.y}C${start + bend} ${middle.y} ${end - bend} ${row.y} ${end - row.side * 4} ${row.y}`;
  }
  const arrow = (tie: Ties) => (tie.direction === 'out' ? '\u2192 ' : tie.direction === 'in' ? '\u2190 ' : '');
  const side = (row: (typeof rows)[number]) => (!narrow && row.side === -1 ? -1 : 1);
</script>

<Stage {width} height={picture.height} label="What this is connected with" bounds={{ x0: 0, y0: 0, x1: width, y1: picture.height }} fits="{id} {width}x{height}"
  ondrag={(key, dx, dy) => { const old = moved.get(key) ?? { x: 0, y: 0 }; moved = new Map(moved).set(key, { x: old.x + dx, y: old.y + dy }); }}>
  <g aria-hidden="true">
    {#each rows as row (row.key)}{#if row.kind !== 'name'}<path class={['line', row.tie.style]} d={pathOf(row)} />{/if}{/each}
    {#each past as one, n (one.id)}<path class="line past" d={narrow ? `M20 ${middle.y + 16}V${one.y - 6}q0 6 6 6H${one.x}` : `M${n ? picture.middle.x : middle.x} ${n ? past[n - 1].y : middle.y}L${picture.middle.x} ${one.y}`} />{/each}
  </g>
  <g transform="translate({middle.x - middle.w / 2} {middle.y - 17})" data-node="" class="middle">
    <title>{titleOf(member.middle)}</title>
    <rect class="back" width={middle.w} height="34" rx="4" />
    {#if member.middle.mark}{const mark = $derived(names.mark(member.middle.mark))}<rect x="7" y="7" width="20" height="20" rx="3" fill="var(--mark-{mark.slot})" /><text class="letter" x="17" y="17" font-size={mark.letter.length > 1 ? 10 : 12}>{mark.letter}</text>{/if}
    <text class="own" x="35" y="17">{middle.text}</text>
  </g>
  {#each rows as row (row.key)}
    {const s = $derived(side(row))}
    {const x = $derived(s === 1 ? 0 : picture.room)}
    {#if row.kind === 'name'}
      <text class="tie" x={row.x + x} y={row.y + 3} text-anchor={s === 1 ? 'start' : 'end'}>{arrow(row.tie)}{fitText(row.tie.name || 'more', picture.room - 50, 12.5)}<tspan class="count" dx="6">{row.tie.items.length + row.tie.beyond}</tspan></text>
    {:else if row.kind === 'more'}
      <g class="item" role="button" tabindex="0" transform="translate({row.x} {row.y - ROW / 2})" onclick={() => onmore(row.bunch)} onkeydown={(event) => open(event, row.bunch)}>
        <rect class="hit" width={picture.room} height={ROW} rx="4" /><text class="more" x={s === 1 ? 34 : picture.room - 34} y={ROW / 2} text-anchor={s === 1 ? 'start' : 'end'}>{row.count} more</text>
      </g>
    {:else}
      {const title = $derived(titleOf(row.item))}
      {const mark = $derived(row.item.mark ? names.mark(row.item.mark) : undefined)}
      {const quiet = $derived(row.item.similarity ? `${Math.round(row.item.similarity * 100)} %` : '')}
      {const text = $derived(fitText(title, picture.room - 44 - (quiet ? widthOf(quiet, 12) + 8 : 0), 13.5))}
      <svelte:element
        this={mark ? 'a' : 'g'} xmlns="http://www.w3.org/2000/svg" class={['item', { gone: !mark }]} data-node={row.key} draggable="false" href={mark ? to.node(row.item.sort, row.item.id) : undefined} data-sveltekit-reset="false"
        aria-label="{title}, {row.item.mark ?? ''}, {arrow(row.tie) && (row.tie.direction === 'out' ? 'to: ' : 'from: ')}{row.tie.name}" transform="translate({row.x} {row.y - ROW / 2})"
      >
        <title>{title}</title>
        <rect class="hit" width={picture.room} height={ROW} rx="4" />
        {#if mark}<rect x={s === 1 ? 6 : picture.room - 26} y="6" width="20" height="20" rx="3" fill="var(--mark-{mark.slot})" /><text class="letter" x={s === 1 ? 16 : picture.room - 16} y="16" font-size={mark.letter.length > 1 ? 10 : 12}>{mark.letter}</text>
        {:else}<rect class="none" x={s === 1 ? 6.5 : picture.room - 25.5} y="6.5" width="19" height="19" rx="3" />{/if}
        <text class="name" x={s === 1 ? 34 : picture.room - 34} y="16" text-anchor={s === 1 ? 'start' : 'end'}>{text}{#if quiet}<tspan class="count" dx="8">{quiet}</tspan>{/if}</text>
      </svelte:element>
    {/if}
  {/each}
  {#each past as one (one.id)}
    <g class="item past" role="button" tabindex="0" transform="translate({one.x} {one.y - 15})" onclick={() => onmore(one.id)} onkeydown={(event) => open(event, one.id)}>
      <rect class="hit" width={one.w} height="30" rx="15" /><text x={one.w / 2} y="15">{one.text}</text>
    </g>
  {/each}
</Stage>

<style>
  .line { fill: none; stroke: var(--line); }
  .line.mention { stroke: var(--line-faint); }
  .line.near { stroke-dasharray: 2 4; }
  .line.past { stroke-dasharray: 5 4; }
  text { dominant-baseline: central; }
  .back { fill: var(--panel); stroke: var(--accent); stroke-width: 1.5; }
  .own { font-size: 14px; font-weight: 600; fill: var(--text); }
  .letter { fill: var(--mark-ink); font-weight: 600; text-anchor: middle; }
  .tie { fill: var(--muted); font-size: 12.5px; }
  .count { fill: var(--muted); font-size: 12px; }
  .name { fill: var(--text); font-size: 13.5px; }
  .more { fill: var(--accent); font-size: 13px; }
  .hit { fill: var(--bg); }
  .item { outline: none; cursor: pointer; }
  .past .hit { stroke: var(--line); stroke-dasharray: 5 4; }
  .past text { fill: var(--muted); font-size: 13px; text-anchor: middle; }
  .gone { cursor: default; }
  .gone .name { fill: var(--muted); }
  .none { fill: none; stroke: var(--line); stroke-dasharray: 3 2; }
  .item:hover { text-decoration: none; }
  .item:not(.gone):hover .hit { fill: var(--hover); }
  .item:focus-visible .hit { stroke: var(--accent); stroke-width: 2; stroke-dasharray: none; }
</style>
