<script lang="ts">
  import type { Snippet } from 'svelte';
  import Icon from '../parts/Icon.svelte';
  import type { Rect } from './layout';

  type Props = {
    width: number; height: number; label: string;
    /** What Fit shows; a change of `fits` fits again. */
    bounds: Rect; fits: string;
    ondrag?: (id: string, dx: number, dy: number) => void;
    children: Snippet; corner?: Snippet;
  };
  let { width, height, label, bounds, fits, ondrag, children, corner }: Props = $props();
  let view = $state.raw({ x: 0, y: 0, k: 1 });
  let svg: SVGSVGElement;

  function fit() {
    const [w, h] = [bounds.x1 - bounds.x0, bounds.y1 - bounds.y0];
    if (!(w > 0 && h > 0)) return;
    const k = Math.min(1, width / w, height / h);
    // At full size the picture stays as it was laid out, when it is inside.
    const within = k === 1 && bounds.x0 >= 0 && bounds.y0 >= 0 && bounds.x1 <= width && bounds.y1 <= height;
    view = within ? { x: 0, y: 0, k: 1 } : { k, x: (width - w * k) / 2 - bounds.x0 * k, y: (height - h * k) / 2 - bounds.y0 * k };
  }
  let fitted = '';
  $effect.pre(() => { if (fits !== fitted) { fitted = fits; fit(); } });

  function zoom(by: number, x = width / 2, y = height / 2) {
    const k = Math.min(3, Math.max(0.3, view.k * by));
    view = { k, x: x - ((x - view.x) * k) / view.k, y: y - ((y - view.y) * k) / view.k };
  }
  function wheel(event: WheelEvent) {
    event.preventDefault();
    const box = svg.getBoundingClientRect();
    const lines = event.deltaMode === 1 ? 16 : 1;
    zoom(Math.exp(-event.deltaY * lines * (event.ctrlKey ? 0.01 : 0.0015)), event.clientX - box.left, event.clientY - box.top);
  }
  // The listener has to be active to keep the page from scrolling.
  const wheeled = (element: SVGSVGElement) => {
    element.addEventListener('wheel', wheel, { passive: false });
    return () => element.removeEventListener('wheel', wheel);
  };

  const pointers = new Map<number, { x: number; y: number }>();
  let held: { node?: string; moved: boolean; x: number; y: number } | undefined;
  let dragging = $state(false);

  function down(event: PointerEvent) {
    if (event.button) return;
    pointers.set(event.pointerId, { x: event.clientX, y: event.clientY });
    held = { node: (event.target as Element).closest<SVGElement>('[data-node]')?.dataset.node, moved: pointers.size > 1, x: event.clientX, y: event.clientY };
  }
  function move(event: PointerEvent) {
    const before = pointers.get(event.pointerId);
    if (!before || !held) return;
    const now = { x: event.clientX, y: event.clientY };
    if (pointers.size === 2) {
      const other = [...pointers].find(([id]) => id !== event.pointerId)![1];
      const box = svg.getBoundingClientRect();
      zoom(Math.hypot(now.x - other.x, now.y - other.y) / Math.max(1, Math.hypot(before.x - other.x, before.y - other.y)), (now.x + other.x) / 2 - box.left, (now.y + other.y) / 2 - box.top);
      pointers.set(event.pointerId, now);
      return;
    }
    // A click that trembles is still a click.
    if (!held.moved && Math.hypot(now.x - held.x, now.y - held.y) < 5) return;
    if (!held.moved) { held.moved = true; dragging = true; svg.setPointerCapture(event.pointerId); }
    pointers.set(event.pointerId, now);
    const [dx, dy] = [now.x - before.x, now.y - before.y];
    if (held.node && ondrag) ondrag(held.node, dx / view.k, dy / view.k);
    else view = { ...view, x: view.x + dx, y: view.y + dy };
  }
  function up(event: PointerEvent) {
    pointers.delete(event.pointerId);
    if (!pointers.size) dragging = false;
  }
  function click(event: MouseEvent) {
    // The end of a drag is not a choice. The keyboard clicks without a pointer.
    if (held?.moved && event.detail) { event.preventDefault(); event.stopPropagation(); }
    held = undefined;
  }
  function key(event: KeyboardEvent) {
    if (event.ctrlKey || event.metaKey || event.altKey) return;
    const steps: Record<string, () => void> = {
      '+': () => zoom(1.25), '=': () => zoom(1.25), '-': () => zoom(0.8), '0': fit,
      ArrowLeft: () => { view = { ...view, x: view.x + 60 }; }, ArrowRight: () => { view = { ...view, x: view.x - 60 }; },
      ArrowUp: () => { view = { ...view, y: view.y + 60 }; }, ArrowDown: () => { view = { ...view, y: view.y - 60 }; },
    };
    const step = steps[event.key];
    if (step) { event.preventDefault(); step(); }
  }
</script>

<div class="stage" style:height="{height}px">
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions (its links are the controls; keys and pointer only move the view) -->
  <svg
    bind:this={svg} {width} {height} role="group" aria-label={label} class={{ dragging }}
    onpointerdown={down} onpointermove={move} onpointerup={up} onpointercancel={up} onclickcapture={click} onkeydown={key}
    ondragstart={(event) => event.preventDefault()} {@attach wheeled}
  >
    <g transform="translate({view.x} {view.y}) scale({view.k})">{@render children()}</g>
  </svg>
  <div class="corner">{@render corner?.()}</div>
  <div class="zoom">
    <button class="btn plain icon" aria-label="Zoom in" title="Zoom in" onclick={() => zoom(1.25)}><Icon name="plus" /></button>
    <button class="btn plain icon" aria-label="Zoom out" title="Zoom out" onclick={() => zoom(0.8)}><Icon name="minus" /></button>
    <button class="btn plain icon" aria-label="Fit" title="Fit" onclick={fit}><Icon name="fit" /></button>
  </div>
</div>

<style>
  .stage { position: relative; overflow: hidden; }
  svg { display: block; cursor: grab; touch-action: none; user-select: none; }
  svg.dragging { cursor: grabbing; }
  .corner { position: absolute; left: 16px; bottom: 12px; }
  .zoom { position: absolute; right: 12px; bottom: 8px; display: flex; gap: 2px; background: var(--bg); border-radius: var(--r); }
  @media (max-width: 760px) { svg { touch-action: pan-y; } .corner { left: 12px; } }
</style>
