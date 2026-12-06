import { defineConfig } from 'vite';
import { fileURLToPath } from 'node:url';

// Embedding Atlas exports no UMAP subpath, so alias its UMAP module (the WASM engine, without the WebGPU renderer).
export default defineConfig({
  resolve: {
    alias: { 'embedding-atlas-umap': fileURLToPath(new URL('./node_modules/embedding-atlas/dist/umap.js', import.meta.url)) },
  },
});
