import { UMAP } from 'umap-js';

export type Job = { components: Float32Array; dim: number; x: Float32Array; y: Float32Array };
export type News = { done: number } | { x: Float32Array; y: Float32Array } | { error: string };

/** The same numbers for the same records, so a layout can be found again. */
function seeded() {
  let state = 1;
  return () => {
    state = (state + 0x6d2b79f5) | 0;
    let t = Math.imul(state ^ (state >>> 15), 1 | state);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 2 ** 32;
  };
}
/**
 * Groups without a neighbour outside drift away for as long as the work goes on, and how far says nothing. They
 * come back towards the rest, whole, or they would leave it no room on screen.
 */
function gather(points: number[][]) {
  const [cx, cy] = [0, 1].map((axis) => points.map((point) => point[axis]).sort((a, b) => a - b)[points.length >> 1]);
  const far = points.map(([x, y]) => Math.hypot(x - cx, y - cy));
  const ring = [...far].sort((a, b) => a - b)[Math.floor(points.length * 0.6)];
  const cell = (Math.max(...far) || 1) / 40;
  const groups = new Map<string, number[]>();
  points.forEach(([x, y], i) => { const key = `${Math.round(x / cell)} ${Math.round(y / cell)}`; groups.set(key, [...(groups.get(key) ?? []), i]); });
  const seen = new Set<string>();
  for (const start of groups.keys()) {
    if (seen.has(start)) continue;
    seen.add(start);
    const cells = [start];
    for (const key of cells) {
      const [x, y] = key.split(' ').map(Number);
      for (let dx = -1; dx <= 1; dx++) for (let dy = -1; dy <= 1; dy++) { const next = `${x + dx} ${y + dy}`; if (groups.has(next) && !seen.has(next)) { seen.add(next); cells.push(next); } }
    }
    const group = cells.flatMap((key) => groups.get(key)!);
    const [gx, gy] = [0, 1].map((axis) => group.reduce((sum, i) => sum + points[i][axis], 0) / group.length - [cx, cy][axis]);
    const away = Math.hypot(gx, gy);
    if (away <= ring) continue;
    const by = (ring + (away - ring) * 0.3) / away - 1;
    for (const i of group) { points[i][0] += gx * by; points[i][1] += gy * by; }
  }
}
const say = (news: News) => postMessage(news);

onmessage = ({ data: { components, dim, x, y } }: MessageEvent<Job>) => {
  try {
    const count = x.length;
    const epochs = count > 10_000 ? 150 : 300;
    const umap = new UMAP({ nComponents: 2, nNeighbors: Math.min(15, count - 1), minDist: 0.1, nEpochs: epochs, random: seeded() });
    umap.initializeFit(Array.from({ length: count }, (_, i) => Array.from(components.subarray(i * dim, i * dim + dim))));
    // Started from PCA, regions that belong together stay on one side. `getEmbedding` gives the array it works on.
    const points = umap.getEmbedding();
    let most = 1e-9;
    for (let i = 0; i < count; i++) most = Math.max(most, Math.abs(x[i]), Math.abs(y[i]));
    points.forEach((point, i) => { point[0] = (x[i] / most) * 10; point[1] = (y[i] / most) * 10; });
    for (let epoch = 0; epoch < epochs; epoch++) {
      umap.step();
      if (epoch % 15 === 0) say({ done: epoch / epochs });
    }
    if (!points.flat().every(Number.isFinite)) throw new Error('UMAP found no layout');
    gather(points);
    say({ x: Float32Array.from(points, ([a]) => a), y: Float32Array.from(points, ([, b]) => b) });
  } catch (error) { say({ error: error instanceof Error ? error.message : String(error) }); }
};
