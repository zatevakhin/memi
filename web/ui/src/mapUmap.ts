import { useEffect, useState } from 'react';
import { umapEpochs, UMAP_STEP } from './map';

/** Only Embedding Atlas's UMAP WASM module, loaded when UMAP first runs (see the alias in vite.config.ts). */
const engine = () => import('embedding-atlas-umap');

export type Umap =
  | { status: 'running'; epoch: number; total: number }
  | { status: 'done'; layout: Layout }
  | { status: 'failed'; message: string };

export type Layout = { x: Float32Array<ArrayBuffer>; y: Float32Array<ArrayBuffer> };

const finished = new WeakMap<Float32Array, Layout>();

/**
 * Runs UMAP on the PCA components while `enabled`, in steps so the page keeps responding. A finished
 * layout is reused for the same component matrix; leaving the view or the matrix stops the work.
 */
export function useUmap(components: Float32Array<ArrayBuffer>, count: number, dim: number, enabled: boolean): Umap | undefined {
  const [state, setState] = useState<{ key: Float32Array; value: Umap }>();
  useEffect(() => {
    if (!enabled || finished.has(components)) return undefined;
    let stopped = false;
    const total = umapEpochs(count);
    (async () => {
      let umap: Awaited<ReturnType<Awaited<ReturnType<typeof engine>>['createUMAP']>> | undefined;
      try {
        setState({ key: components, value: { status: 'running', epoch: 0, total } });
        umap = await (await engine()).createUMAP(count, dim, 2, components, {
          metric: 'euclidean', initializeMethod: 'pca', nNeighbors: Math.min(15, count - 1), optimizer: 'sgd', seed: 1,
        });
        for (let epoch = 0; epoch < total && !stopped; epoch += UMAP_STEP) {
          umap.setParameters({ learningRate: Math.max(0.02, 1 - epoch / total) });
          await umap.step(Math.min(UMAP_STEP, total - epoch));
          if (!stopped) setState({ key: components, value: { status: 'running', epoch: Math.min(epoch + UMAP_STEP, total), total } });
        }
        if (stopped) return;
        const embedding = umap.embedding;
        const x = new Float32Array(count), y = new Float32Array(count);
        for (let i = 0; i < count; i += 1) { x[i] = embedding[i * 2]; y[i] = embedding[i * 2 + 1]; }
        if (![...x, ...y].every(Number.isFinite)) throw new Error('UMAP produced non-finite positions');
        const layout = { x, y };
        finished.set(components, layout);
        setState({ key: components, value: { status: 'done', layout } });
      } catch (error) {
        if (!stopped) setState({ key: components, value: { status: 'failed', message: error instanceof Error ? error.message : String(error) } });
      } finally {
        umap?.destroy();
      }
    })();
    return () => { stopped = true; };
  }, [components, count, dim, enabled]);
  const done = finished.get(components);
  if (done) return { status: 'done', layout: done };
  return state?.key === components ? state.value : undefined;
}
