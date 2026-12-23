<script lang="ts">
  import { to } from '../address';
  import { names } from '../store.svelte';
  import { edgeOf, LOOP, placeNames, type Named, type Point } from './layout';
  import { BADGE, type Picture } from './picture.svelte';
  import { lineName, type Group, type Line, type Shape } from './shape';
  import Stage from './Stage.svelte';
  import { fitText, widthOf } from './text';
  import type { Snippet } from 'svelte';

  type Props = { shape: Shape; picture: Picture; width: number; height: number; chosen?: string; label: string; corner?: Snippet };
  let { shape, picture, width, height, chosen, label, corner }: Props = $props();
  const NAMED = 9;
  let over = $state<string>();
  const active = $derived(over ?? chosen);
  const groups = $derived(new Map(shape.groups.map((group) => [group.id, group])));
  const shown = $derived([...picture.badges.values()].flatMap((badge) => { const group = groups.get(badge.box.id); return group ? [{ ...badge, group }] : []; }));
  const boxes = $derived(new Map(shown.map(({ box }) => [box.id, box])));
  const lines = $derived(shape.lines.filter((line) => boxes.has(line.a) && boxes.has(line.b)));
  const touches = (line: Line, id: string | undefined) => line.a === id || line.b === id;
  const near = $derived(new Set(lines.filter((line) => touches(line, active)).flatMap((line) => [line.a, line.b])));

  /** Names that are on show: those of the chosen badge, otherwise the strongest. */
  const labels = $derived.by(() => {
    const wanted = (active ? lines.filter((line) => touches(line, active)) : lines.slice(0, NAMED)).filter((line) => line.named.length);
    const texts = new Map(wanted.map((line) => [line.id, fitText(lineName(line), 190, 12)]));
    const named: Named[] = wanted.map((line) => ({ id: line.id, a: line.a, b: line.b, w: Math.ceil(widthOf(texts.get(line.id)!, 12)) + 10, h: 18 }));
    const places = placeNames(named, [...boxes.values()], picture.at, width >= 620);
    return named.flatMap(({ id, w }) => { const at = places.get(id); return at ? [{ id, w, at, text: texts.get(id)! }] : []; });
  });

  function pathOf(line: Line) {
    const [a, b] = [picture.at.get(line.a)!, picture.at.get(line.b)!];
    if (line.a === line.b) { const top = a.y - boxes.get(line.a)!.h / 2; return `M${a.x - 9} ${top}C${a.x - 26} ${top - LOOP * 1.25} ${a.x + 26} ${top - LOOP * 1.25} ${a.x + 9} ${top}`; }
    return `M${a.x} ${a.y}L${b.x} ${b.y}`;
  }
  /** An arrowhead where the strongest connection arrives. */
  function headOf(line: Line) {
    const { from, to } = line.named[0];
    const tip = (x: number, y: number, angle: number) => `translate(${x} ${y}) rotate(${(angle * 180) / Math.PI})`;
    const target = picture.at.get(to)!;
    if (from === to) return tip(target.x + 9, target.y - boxes.get(to)!.h / 2, 1.95);
    const source: Point = picture.at.get(from)!;
    const end = edgeOf(boxes.get(to)!, target, source);
    return tip(end.x, end.y, Math.atan2(target.y - source.y, target.x - source.x));
  }
  const about = (group: Group) => {
    const own = shape.lines.filter((line) => touches(line, group.id));
    return `${group.name}${group.sort === 'kind' && names.types.has(group.name) ? ', untyped' : ''}, ${group.count}${shape.cut && group.id !== chosen ? '' : `, ${own.length} ${own.length === 1 ? 'connection' : 'connections'}`}`;
  };
</script>

<Stage {width} {height} {label} bounds={picture.bounds} fits="{width}x{height}" ondrag={(id, dx, dy) => picture.move(id, dx, dy)} {corner}>
  <g class={['lines', { quiet: active }]} aria-hidden="true">
    {#each lines as line (line.id)}
      <path class={['line', { weak: !line.named.length, on: touches(line, active) }]} d={pathOf(line)} />
    {/each}
    {#each lines as line (line.id)}{#if touches(line, active) && line.named.length}<path class="head" d="M0 0L-8 -3.5L-8 3.5z" transform={headOf(line)} />{/if}{/each}
  </g>
  {#each shown as { box, name, group } (box.id)}
    {const at = $derived(picture.at.get(box.id) ?? { x: 0, y: 0 })}
    {const mark = $derived(names.mark(group.name, group.sort === 'scope' ? 'scope' : undefined))}
    <a
      class={['badge', { faded: active && !near.has(box.id) && box.id !== active, chosen: box.id === chosen }]} data-node={box.id} draggable="false"
      href={to.group(group.sort, group.name)} data-sveltekit-reset="false" aria-label={about(group)} aria-current={box.id === chosen ? 'true' : undefined}
      onpointerenter={(event) => { if (event.pointerType === 'mouse') over = box.id; }} onpointerleave={() => { over = undefined; }}
      onfocus={(event) => { if (event.currentTarget.matches(':focus-visible')) over = box.id; }} onblur={() => { over = undefined; }}
    >
      <title>{group.name}</title>
      <g transform="translate({at.x - box.w / 2} {at.y - box.h / 2})">
      <rect class="back" width={box.w} height={box.h} rx="4" />
      <rect x="6" y={(box.h - BADGE) / 2} width={BADGE} height={BADGE} rx="3" fill="var(--mark-{mark.slot})" />
      <text class="letter" x={6 + BADGE / 2} y={box.h / 2} font-size={mark.letter.length > 1 ? 10 : 12}>{mark.letter}</text>
      <text class="name" x={6 + BADGE + 8} y={box.h / 2}>{name}<tspan class="count" dx="7">{group.count}</tspan></text>
      </g>
    </a>
  {/each}
  <g aria-hidden="true" class="labels">
    {#each labels as { id, at, w, text } (id)}
      <rect x={at.x - w / 2} y={at.y - 9} width={w} height="18" /><text class={{ on: active }} x={at.x} y={at.y}>{text}</text>
    {/each}
  </g>
</Stage>

<style>
  .line { fill: none; stroke: var(--line); stroke-width: 1; transition: opacity 0.12s; }
  .line.weak { stroke: var(--line-faint); }
  .quiet .line { opacity: 0.35; }
  .quiet .line.on { opacity: 1; stroke: var(--text); stroke-width: 1.3; }
  .quiet .line.weak.on { stroke: var(--line); stroke-width: 1; }
  .head { fill: var(--text); }
  text { dominant-baseline: central; }
  .badge { cursor: pointer; outline: none; transition: opacity 0.12s; }
  .badge:hover { text-decoration: none; }
  .faded { opacity: 0.4; }
  .back { fill: var(--panel); stroke: var(--border); }
  .badge:hover .back { stroke: var(--border-strong); }
  .chosen .back { stroke: var(--accent); stroke-width: 1.5; }
  .badge:focus-visible .back { stroke: var(--accent); stroke-width: 2.5; }
  .letter { fill: var(--mark-ink); font-weight: 600; text-anchor: middle; }
  .name { fill: var(--text); font-size: 13.5px; font-weight: 500; }
  .count { fill: var(--muted); font-size: 12.5px; font-weight: 400; }
  .labels { pointer-events: none; }
  .labels rect { fill: var(--bg); }
  .labels text { fill: var(--muted); font-size: 12px; text-anchor: middle; }
  .labels .on { fill: var(--text); }
</style>
