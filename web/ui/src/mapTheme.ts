import { useEffect, useState } from 'react';

export type Resolved = 'light' | 'dark';

/** The theme the document resolved before first paint (`data-theme`), kept in step with the shell. */
export function useResolvedTheme(): Resolved {
  const read = () => document.documentElement.dataset.theme === 'dark' ? 'dark' : 'light';
  const [theme, setTheme] = useState<Resolved>(read);
  useEffect(() => {
    const observer = new MutationObserver(() => setTheme(read()));
    observer.observe(document.documentElement, { attributes: true, attributeFilter: ['data-theme'] });
    setTheme(read());
    return () => observer.disconnect();
  }, []);
  return theme;
}

/** The resolved colour of a theme token, e.g. `rgb(34, 34, 34)` for `text`; the token itself is `light-dark()`. */
export function token(name: string) {
  const probe = document.createElement('span');
  probe.style.color = `var(--${name})`;
  document.body.append(probe);
  const color = getComputedStyle(probe).color;
  probe.remove();
  return color;
}

export type Gpu = { status: 'checking' } | { status: 'ready' } | { status: 'unavailable'; reason: string };

/** Whether this browser offers what Embedding Atlas needs: a WebGPU adapter with `shader-f16`. */
export async function checkGpu(): Promise<Gpu> {
  const gpu = (navigator as Navigator & { gpu?: { requestAdapter(): Promise<{ features: Set<string> } | null> } }).gpu;
  if (!gpu) return { status: 'unavailable', reason: 'this browser has no WebGPU' };
  // The GPU process can need a moment on a cold start, so ask a few times before giving up.
  for (let attempt = 0; attempt < 4; attempt += 1) {
    const adapter = await gpu.requestAdapter().catch(() => null);
    if (adapter) return adapter.features.has('shader-f16') ? { status: 'ready' } : { status: 'unavailable', reason: 'the WebGPU adapter lacks shader-f16' };
    await new Promise((done) => setTimeout(done, 400));
  }
  return { status: 'unavailable', reason: 'no WebGPU adapter is available' };
}

let gpuCheck: Promise<Gpu> | undefined;
export function useGpu(): Gpu {
  const [gpu, setGpu] = useState<Gpu>({ status: 'checking' });
  useEffect(() => {
    let live = true;
    gpuCheck ??= checkGpu();
    void gpuCheck.then((result) => { if (live) setGpu(result); });
    return () => { live = false; };
  }, []);
  return gpu;
}
