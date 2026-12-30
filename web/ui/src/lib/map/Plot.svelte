<script lang="ts">
  import type { Mark } from '../marks';
  import { byId } from '../pages';
  import Icon from '../parts/Icon.svelte';
  import MarkBadge from '../parts/Mark.svelte';
  import PrivacyLabel from '../parts/PrivacyLabel.svelte';
  import { names } from '../store.svelte';
  import { theme } from '../theme.svelte';
  import { named } from '../title';
  import { widthOf } from '../graph/text';
  import { isCurrent, type Layout } from './layout';
  import { fit, nearest, pan, toScreen, towards, zoom, type MapRow, type Point, type View } from './projection';
  import { placeNames } from './regions';

  type Props = {
    layout: Layout; label: string; markOf: (row: MapRow) => Mark;
    /** Rows that stand out; without it all do. */ out?: (row: MapRow) => boolean;
    /** Whether records that are not current are shown. */ past: boolean;
    matches: ReadonlySet<string>; query?: Point; selected: string | null; labels: boolean;
    view?: View; whole: boolean; onview: (view?: View) => void; onwhole: (whole: boolean) => void; onopen: (id: string) => void;
  };
  let { layout, label, markOf, out, past, matches, query, selected, labels, view: moved, whole, onview, onwhole, onopen }: Props = $props();
  let width = $state(0);
  let height = $state(0);
  let ratio = $state(1);
  let canvas = $state<HTMLCanvasElement>();
  const size = $derived({ width, height });
  const first = $derived.by(() => {
    const box = whole ? layout.all : layout.bulk;
    return query ? { x0: Math.min(box.x0, query.x), y0: Math.min(box.y0, query.y), x1: Math.max(box.x1, query.x), y1: Math.max(box.y1, query.y) } : box;
  });
  const home = $derived(fit(layout.bulk, size).scale);
  const view = $derived(moved ?? fit(first, size));
  /** Marks are as large as the points leave room for, and grow with the zoom until their letters can be read. */
  const side = $derived(Math.round(Math.min(18, Math.max(5, Math.min(13, Math.sqrt((width * height) / Math.max(1, layout.rows.length)) * 0.17)) * Math.max(1, view.scale / home) ** 0.55)));

  // Colours are the page's own, read again when the theme turns.
  let turned = $state(0);
  $effect(() => {
    const [dark, sharp] = [matchMedia('(prefers-color-scheme: dark)'), matchMedia(`(resolution: ${ratio}dppx)`)];
    const turn = () => { turned++; };
    const sharpen = () => { ratio = devicePixelRatio || 1; };
    sharpen();
    dark.addEventListener('change', turn);
    sharp.addEventListener('change', sharpen);
    return () => { dark.removeEventListener('change', turn); sharp.removeEventListener('change', sharpen); };
  });
  const colours = $derived.by(() => {
    void theme.value; void turned;
    const style = getComputedStyle(document.documentElement);
    const of = (name: string) => style.getPropertyValue(`--${name}`).trim();
    return { marks: Array.from({ length: 10 }, (_, slot) => of(`mark-${slot}`)), ink: of('mark-ink'), bg: of('bg'), text: of('text'), accent: of('accent'), tone: 0.045, font: getComputedStyle(document.body).fontFamily };
  });
  const marks = $derived(layout.rows.map(markOf));
  const shown = $derived(layout.rows.map((row) => past || isCurrent(row)));
  const stands = $derived(layout.rows.map((row, n) => shown[n] && (!out || out(row))));

  let pointed = $state<string>();
  const at = $derived(pointed === undefined ? -1 : layout.rows.findIndex((row, n) => shown[n] && row.id === pointed));

  const tones = $derived(layout.shades.map((polygons) => {
    const path = new Path2D();
    for (const polygon of polygons) { for (let n = 0; n < polygon.length; n += 2) path[n ? 'lineTo' : 'moveTo'](polygon[n], polygon[n + 1]); path.closePath(); }
    return path;
  }));

  function draw(context: CanvasRenderingContext2D) {
    context.setTransform(ratio, 0, 0, ratio, 0, 0);
    context.clearRect(0, 0, width, height);
    const half = side / 2;
    const round = Math.min(3, side / 4);
    const place = (row: number) => toScreen(view, size, layout.x[row], layout.y[row]);
    const inside = ({ x, y }: Point) => x > -side && y > -side && x < width + side && y < height + side;
    const square = (x: number, y: number, by: number) => { context.beginPath(); context.roundRect(x - half - by, y - half - by, side + 2 * by, side + 2 * by, round + by); };
    context.textAlign = 'center';
    context.textBaseline = 'middle';
    const point = (row: number) => {
      const { x, y } = place(row);
      if (!inside({ x, y })) return;
      const mark = marks[row];
      // What is not current is hollow, whatever the colours stand for.
      const hollow = !isCurrent(layout.rows[row]);
      const line = Math.max(1, side / 8);
      context.fillStyle = hollow ? colours.bg : colours.marks[mark.slot];
      if (side < 8) {
        context.fillRect(x - half, y - half, side, side);
        if (hollow) { context.strokeStyle = colours.marks[mark.slot]; context.lineWidth = line; context.strokeRect(x - (half - line / 2), y - (half - line / 2), side - line, side - line); }
        return;
      }
      square(x, y, 0);
      context.fill();
      context.strokeStyle = colours.bg;
      context.lineWidth = 1;
      context.stroke();
      if (hollow) { square(x, y, -line / 2); context.strokeStyle = colours.marks[mark.slot]; context.lineWidth = line; context.stroke(); }
      if (side < 13) return;
      context.fillStyle = hollow ? colours.text : colours.ink;
      context.font = `600 ${Math.round(side * (mark.letter.length > 1 ? 0.5 : 0.62))}px ${colours.font}`;
      context.fillText(mark.letter, x, y + 0.5);
    };
    // Where records are dense, in units of the layout: one path per tone, so that its cells join without seams.
    context.save();
    context.translate(width / 2 - view.x * view.scale, height / 2 + view.y * view.scale);
    context.scale(view.scale, -view.scale);
    context.fillStyle = colours.text;
    context.globalAlpha = colours.tone;
    for (const tone of tones) context.fill(tone);
    context.restore();
    context.globalAlpha = 0.14;
    stands.forEach((stand, row) => { if (shown[row] && !stand) point(row); });
    context.globalAlpha = 1;
    // Current ones on top.
    for (const current of [false, true]) stands.forEach((stand, row) => { if (stand && isCurrent(layout.rows[row]) === current) point(row); });
    const ring = (row: number, by: number, line: number, colour: string) => {
      const { x, y } = place(row);
      if (!inside({ x, y })) return;
      square(x, y, by);
      context.strokeStyle = colour;
      context.lineWidth = line;
      context.stroke();
    };
    if (matches.size) layout.rows.forEach((row, n) => { if (matches.has(row.id)) ring(n, 2.5, 1.5, colours.text); });
    if (query) {
      const { x, y } = toScreen(view, size, query.x, query.y);
      for (const [line, colour] of [[6, colours.bg], [2.5, colours.accent]] as const) {
        context.strokeStyle = colour;
        context.lineWidth = line;
        context.beginPath();
        context.moveTo(x - 9, y); context.lineTo(x + 9, y); context.moveTo(x, y - 9); context.lineTo(x, y + 9);
        context.stroke();
      }
    }
    const open = layout.rows.findIndex((row, n) => shown[n] && row.id === selected);
    if (open >= 0) ring(open, 3, 2.5, colours.accent);
    if (at >= 0 && at !== open) ring(at, 2.5, 2, colours.accent);
  }
  $effect(() => {
    if (!canvas || !width || !height) return;
    const [w, h] = [Math.round(width * ratio), Math.round(height * ratio)];
    // Setting the size clears the canvas, even to the same.
    if (canvas.width !== w) canvas.width = w;
    if (canvas.height !== h) canvas.height = h;
    const context = canvas.getContext('2d');
    if (context) draw(context);
  });

  const measure = (text: string, broad: boolean) => widthOf(text, broad ? 14 : 12.5, 600);
  const placed = $derived(labels && width ? placeNames(layout.regions, view, home, size, measure) : []);

  // What a record is called: a typed one without a summary of its own is named by its fields, which the map does not carry.
  const read = new Map<string, string>();
  let called = $state.raw<{ id: string; title: string }>();
  $effect(() => {
    const row = layout.rows[at];
    if (!row) return;
    const known = row.type ? read.get(row.id) : names.title({ summary: row.summary, type: null }).title;
    if (known !== undefined) { called = { id: row.id, title: known }; return; }
    let gone = false;
    byId([row.id]).then(([record]) => {
      const title = record ? names.title(named(record)).title : row.summary;
      if (read.size > 500) read.clear();
      read.set(row.id, title);
      if (!gone) called = { id: row.id, title };
    }, () => { if (!gone) called = { id: row.id, title: row.summary }; });
    return () => { gone = true; };
  });
  const tip = $derived.by(() => {
    const row = layout.rows[at];
    if (!row || called?.id !== row.id) return undefined;
    const where = toScreen(view, size, layout.x[at], layout.y[at]);
    return { row, title: called.title, x: Math.min(width, Math.max(0, where.x)), y: Math.min(height, Math.max(0, where.y)) };
  });

  const local = (event: { clientX: number; clientY: number }): Point => { const box = canvas!.getBoundingClientRect(); return { x: event.clientX - box.left, y: event.clientY - box.top }; };
  const under = (point: Point, radius: number) => { const row = nearest(layout, view, size, point, Math.max(radius, side / 2 + 3), (one) => stands[one]); return row < 0 ? undefined : layout.rows[row].id; };
  const middle = $derived({ x: width / 2, y: height / 2 });
  const closer = (by: number, point = middle) => onview(zoom(view, size, point, by, home));
  const fitted = (all: boolean) => { onwhole(all); onview(undefined); };

  const wheeled = (element: HTMLCanvasElement) => {
    const wheel = (event: WheelEvent) => {
      event.preventDefault();
      pointed = undefined;
      closer(Math.exp(-event.deltaY * (event.deltaMode === 1 ? 16 : 1) * (event.ctrlKey ? 0.01 : 0.0015)), local(event));
    };
    // The listener has to be active to keep the page from scrolling.
    element.addEventListener('wheel', wheel, { passive: false });
    return () => element.removeEventListener('wheel', wheel);
  };
  const pointers = new Map<number, Point>();
  let start: Point | undefined;
  let dragged = $state(false);
  function down(event: PointerEvent) {
    if (event.button) return;
    const now = local(event);
    pointers.set(event.pointerId, now);
    canvas!.setPointerCapture(event.pointerId);
    if (pointers.size === 1) start = now; else { start = undefined; dragged = true; }
  }
  function move(event: PointerEvent) {
    const now = local(event);
    const before = pointers.get(event.pointerId);
    if (!before) { if (event.pointerType === 'mouse') pointed = under(now, 6); return; }
    if (pointers.size === 2) {
      const other = [...pointers].find(([id]) => id !== event.pointerId)![1];
      const [mid, was] = [{ x: (now.x + other.x) / 2, y: (now.y + other.y) / 2 }, { x: (before.x + other.x) / 2, y: (before.y + other.y) / 2 }];
      const by = Math.hypot(now.x - other.x, now.y - other.y) / Math.max(1, Math.hypot(before.x - other.x, before.y - other.y));
      onview(zoom(pan(view, mid.x - was.x, mid.y - was.y), size, mid, by, home));
      pointers.set(event.pointerId, now);
      return;
    }
    // A click that trembles is still a click.
    if (!dragged && start && Math.hypot(now.x - start.x, now.y - start.y) < 5) return;
    dragged = true;
    pointed = undefined;
    pointers.set(event.pointerId, now);
    onview(pan(view, now.x - before.x, now.y - before.y));
  }
  function up(event: PointerEvent) {
    const held = pointers.delete(event.pointerId);
    if (pointers.size) return;
    if (held && !dragged && event.type === 'pointerup') {
      const id = under(local(event), event.pointerType === 'mouse' ? 6 : 16);
      if (id) onopen(id);
    }
    dragged = false;
  }

  let guided = $state(false);
  function step(dx: number, dy: number) {
    const allowed = (row: number) => stands[row];
    const row = at < 0 ? nearest(layout, view, size, middle, Math.hypot(width, height), allowed) : towards(layout, { x: layout.x[at], y: layout.y[at] }, dx, dy, allowed);
    if (row < 0) return;
    pointed = layout.rows[row].id;
    const where = toScreen(view, size, layout.x[row], layout.y[row]);
    if (where.x < 40 || where.y < 40 || where.x > width - 40 || where.y > height - 40) onview({ ...view, x: layout.x[row], y: layout.y[row] });
  }
  function key(event: KeyboardEvent) {
    if (event.ctrlKey || event.metaKey || event.altKey) return;
    const arrows: Record<string, [number, number]> = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, 1], ArrowDown: [0, -1] };
    const arrow = arrows[event.key];
    if (arrow && event.shiftKey) step(...arrow);
    else if (arrow) onview(pan(view, -arrow[0] * 60, arrow[1] * 60));
    else if (event.key === '+' || event.key === '=') closer(1.25);
    else if (event.key === '-') closer(0.8);
    else if (event.key === '0') fitted(false);
    else if (event.key === 'Enter' && at >= 0) onopen(layout.rows[at].id);
    else if (event.key === 'Escape' && at >= 0) pointed = undefined;
    else return;
    event.preventDefault();
  }
</script>

<div class="plot" bind:clientWidth={width} bind:clientHeight={height}>
  <!-- svelte-ignore a11y_no_interactive_element_to_noninteractive_role (a picture that is moved by keys and pointer) -->
  <canvas
    bind:this={canvas} class={{ dragged, pointing: pointed }} tabindex="0" role="application" aria-label={label} aria-describedby="map-keys"
    data-view="{view.x.toPrecision(6)} {view.y.toPrecision(6)} {view.scale.toPrecision(6)}"
    onpointerdown={down} onpointermove={move} onpointerup={up} onpointercancel={up} onpointerleave={() => { pointed = undefined; }}
    onkeydown={key} onfocus={(event) => { guided = event.currentTarget.matches(':focus-visible'); }} onblur={() => { guided = false; pointed = undefined; }} {@attach wheeled}
  ></canvas>
  <svg {width} {height} class="names" aria-hidden="true">
    {#each placed as one (one.key)}<text class={{ broad: one.broad }} x={Math.round(one.x)} y={Math.round(one.y)}>{one.text}</text>{/each}
  </svg>
  {#if tip}
    <div class="at" style:left="{tip.x}px" style:top="{tip.y}px" style:translate="{tip.x > width / 2 ? `calc(-100% - ${side / 2 + 8}px)` : `${side / 2 + 8}px`} {tip.y > height / 2 ? '-100%' : '0'}">
      <strong>{tip.title}</strong>
      <span class="row small"><MarkBadge name={tip.row.type ?? tip.row.kind} size={16} /><span class="trunc">{[tip.row.type ?? tip.row.kind, tip.row.scope, ...(tip.row.state === 'live' ? [] : [tip.row.state])].join(', ')}</span><PrivacyLabel scope={tip.row.scope} /></span>
    </div>
  {/if}
  <span class="unseen" aria-live="polite">{guided && tip ? `${tip.title}, ${tip.row.type ?? tip.row.kind}, ${tip.row.scope}` : ''}</span>
  <p id="map-keys" class={['keys small', { unseen: !guided }]}>Arrows move, + and - zoom, 0 fits. Shift and an arrow goes to a record, Enter opens it.</p>
  <div class="zoom">
    <button class="btn plain icon" aria-label="Zoom in" title="Zoom in" onclick={() => closer(1.25)}><Icon name="plus" /></button>
    <button class="btn plain icon" aria-label="Zoom out" title="Zoom out" onclick={() => closer(0.8)}><Icon name="minus" /></button>
    <button class="btn plain icon" aria-label="Fit all" title={whole && !moved ? 'Fit most' : 'Fit all'} aria-pressed={whole && !moved} onclick={() => fitted(!(whole && !moved))}><Icon name="fit" /></button>
  </div>
</div>

<style>
  .plot { position: relative; overflow: hidden; width: 100%; height: 100%; }
  canvas { position: absolute; inset: 0; width: 100%; height: 100%; cursor: grab; touch-action: none; user-select: none; }
  canvas.pointing { cursor: pointer; }
  canvas.dragged { cursor: grabbing; }
  canvas:focus-visible { outline-offset: -2px; }
  .names { position: absolute; inset: 0; pointer-events: none; }
  .names text { fill: var(--text); stroke: var(--bg); stroke-width: 4px; stroke-linejoin: round; paint-order: stroke; font-size: 12.5px; font-weight: 600; text-anchor: middle; dominant-baseline: central; }
  .names .broad { font-size: 14px; }
  .at { position: absolute; z-index: 3; width: max-content; max-width: min(320px, 60%); padding: 7px 10px; display: flex; flex-direction: column; gap: 4px; background: var(--panel); border: 1px solid var(--border-strong); border-radius: var(--r); box-shadow: var(--pop); pointer-events: none; }
  .at strong { font-weight: 500; font-size: 13.5px; line-height: 1.35; overflow-wrap: anywhere; display: -webkit-box; -webkit-line-clamp: 3; line-clamp: 3; -webkit-box-orient: vertical; overflow: hidden; }
  .at .row { color: var(--muted); }
  .keys { position: absolute; left: 16px; bottom: 14px; margin: 0; padding: 2px 6px; background: var(--bg); color: var(--muted); }
  .zoom { position: absolute; right: 12px; bottom: 8px; display: flex; gap: 2px; background: var(--bg); border-radius: var(--r); }
  .zoom [aria-pressed='true'] { background: var(--hover); color: var(--text); }
</style>
