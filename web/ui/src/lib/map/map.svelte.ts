import { untrack } from 'svelte';
import { ask } from '../api';
import { live } from '../live.svelte';
import { Read } from '../read.svelte';
import { searches } from '../search/searches.svelte';
import { status } from '../status/status.svelte';
import type { Change } from '../types';
import { carry, into, layOut, type Layout } from './layout';
import { decodeMap, umapUnavailable, type MapResponse, type Point, type Projection, type View } from './projection';
import { settings, type Mode } from './settings.svelte';
import type { Job, News } from './umap.worker';

/** Only these can change where a record stands or how it is marked. */
const about = (change: Change) => /^(memory|insight)\./.test(change.kind) || change.kind === 'import.completed';
/** After these a record has no place any more. */
const leaves = (change: Change) => change.kind === 'memory.forgotten' || change.kind === 'memory.purged';
/** A record without a new embedding after this long will not get one soon. */
const PATIENCE = 60_000;

/**
 * The Map of this tab. It outlives the page, so that coming back finds the same picture. A layout is made once
 * and then only added to; it is made anew when the reader asks for it.
 */
class MapState {
  #latest = $state.raw<Projection>();
  layouts = $state.raw<Partial<Record<Mode, Layout>>>({});
  /** Where the reader has moved to; without it the first view. */
  views = $state.raw<Partial<Record<Mode, View>>>({});
  /** Whether the first view holds every record, the far ones too. */
  whole = $state(false);
  query = $state.raw<Point>();
  queryMissing = $state<string>();
  /** The part of UMAP that is done, while it works. */
  working = $state<number>();
  failed = $state<string>();
  /** Records that changed while the picture is held, and whether there may be more. */
  waiting = $state.raw<ReadonlySet<string>>(new Set());
  unsure = $state(false);
  #touched = new Map<string, number>();
  #shown = false;
  #listening = false;
  #again: ReturnType<typeof setTimeout> | undefined;
  #worker: Worker | undefined;

  /** The search whose point PCA can show: one that compared meanings. */
  #asked = $derived(searches.latest?.semantic ? searches.latest.query : '');
  read = new Read(() => ask<MapResponse>('map', this.#asked ? { query: this.#asked } : {}), {
    when: about, settle: 6000, pace: { delay: 1500, gap: 4000 }, paused: () => !settings.live,
  });

  layout = $derived(this.layouts[settings.projection] ?? this.layouts.pca);
  /** Which layout that is: until UMAP is ready, the last one stays. */
  mode = $derived<Mode>(this.layouts[settings.projection] ? settings.projection : 'pca');
  noUmap = $derived(this.#latest && umapUnavailable(this.#latest));
  total = $derived(this.layout?.rows.length ?? 0);

  use() {
    // A verified restart can make retained vectors available without an indexing event.
    this.read.use(() => `${status.value?.embedding.model_state ?? ''}:${this.#asked}`);
    $effect(() => { this.#shown = true; return () => { this.#shown = false; }; });
    // For as long as the tab lives: a held picture has to know what changed while another page was open.
    if (!this.#listening) live.listen((change) => {
      if (change && !about(change)) return;
      // A live picture reads everything anew when the reader comes back.
      if (settings.live && !this.#shown) return;
      for (const id of change?.ids ?? []) if (leaves(change!)) this.#touched.delete(id); else this.#touched.set(id, Date.now());
      if (settings.live) return;
      if (!change) this.unsure = true;
      else this.waiting = new Set([...this.waiting, ...change.ids]);
    });
    this.#listening = true;
    $effect.pre(() => { const answer = this.read.value; if (answer) untrack(() => this.#take(decodeMap(answer))); });
    $effect(() => {
      if (settings.projection === 'umap' && this.#latest && !this.layouts.umap && !this.noUmap && !this.failed && this.working === undefined) untrack(() => this.#umap());
    });
    $effect(() => () => clearTimeout(this.#again));
  }

  #take(next: Projection) {
    const before = this.#latest;
    const pca = this.layouts.pca;
    if (before && pca && !settings.live) {
      this.#point(pca, next);
      return;
    }
    const now = Date.now();
    for (const [id, at] of this.#touched) if (now - at > PATIENCE) this.#touched.delete(id);
    const there = new Set(next.rows.map((row) => row.id));
    const summaries = new Map(before?.rows.map((row) => [row.id, row.summary]));
    const touched = new Set(this.#touched.keys());
    for (const row of next.rows) if (summaries.has(row.id) && summaries.get(row.id) !== row.summary) touched.add(row.id);
    const missing = [...this.#touched.keys()].filter((id) => !there.has(id));
    this.#latest = next;
    const move = (layout: Layout) => carry(layout, before!, next, touched, new Set(missing));
    this.layouts = before && pca ? { pca: move(pca), ...(this.layouts.umap ? { umap: move(this.layouts.umap) } : {}) } : { pca: layOut(next) };
    for (const id of there) this.#touched.delete(id);
    this.waiting = new Set();
    this.unsure = false;
    this.#point(this.layouts.pca!, next);
    // An embedding follows its record after a while, and the stream does not say when.
    clearTimeout(this.#again);
    if (missing.length) this.#again = setTimeout(this.read.soon, 3000);
  }

  #point(pca: Layout, next: Projection) {
    this.query = next.query && into(pca, next, next.query);
    this.queryMissing = next.queryUnavailable;
  }

  #umap() {
    const from = this.#latest;
    if (!from) return;
    this.#worker?.terminate();
    this.failed = undefined;
    this.working = 0;
    const worker = new Worker(new URL('./umap.worker.ts', import.meta.url), { type: 'module' });
    this.#worker = worker;
    const end = (failed?: string) => { worker.terminate(); if (this.#worker === worker) { this.#worker = undefined; this.working = undefined; this.failed = failed; } };
    worker.onmessage = ({ data }: MessageEvent<News>) => {
      if (this.#worker !== worker) return;
      if ('done' in data) { this.working = data.done; return; }
      if ('error' in data) { end(data.error); return; }
      const made = layOut(from, data);
      // Records that came while it worked join it like any later one.
      const now = this.#latest!;
      this.layouts = { ...this.layouts, umap: now === from ? made : carry(made, from, now, new Set(), new Set()) };
      this.views = { ...this.views, umap: undefined };
      end();
    };
    worker.onerror = () => end('UMAP could not start');
    worker.postMessage({ components: from.components, dim: from.dim, x: from.x, y: from.y } satisfies Job);
  }

  /** Takes in what waits, once the picture is live again. */
  resume = () => {
    if (this.read.value) this.#take(decodeMap(this.read.value));
    void this.read.again();
  };

  /** A new layout of everything that is there now. */
  anew = () => {
    if (!this.#latest) return;
    this.layouts = { ...this.layouts, pca: layOut(this.#latest) };
    this.views = { ...this.views, pca: undefined };
    this.#point(this.layouts.pca!, this.#latest);
    if (settings.projection === 'umap') this.#umap();
    else this.layouts = { pca: this.layouts.pca };
  };
  retry = () => this.#umap();
  move = (view: View | undefined) => { this.views = { ...this.views, [this.mode]: view }; };
}
export const map = new MapState();
