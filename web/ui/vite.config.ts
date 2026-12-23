import adapter from '@sveltejs/adapter-static';
import { sveltekit } from '@sveltejs/kit/vite';
import { defineConfig } from 'vitest/config';

// The Cargo build script names the directory it embeds (build_support/ui.rs).
const out = process.env.MEMI_UI_OUT_DIR || 'dist';
// `npm run dev` shows the store of this running memi.
const memi = process.env.MEMI_UI_SERVER || 'http://127.0.0.1:3040';

export default defineConfig({
  plugins: [
    sveltekit({
      compilerOptions: { runes: true },
      // The server knows two places: `/` and `/assets/`.
      adapter: adapter({ pages: out, assets: out, fallback: 'index.html' }),
      appDir: 'assets',
      paths: { relative: false },
      // The address after `#` never reaches the server.
      router: { type: 'hash' },
    }),
  ],
  server: {
    // Like memi's own UI, the dev server has no login and no Host check: reach it by any name.
    allowedHosts: true,
    proxy: { '/ui/api': { target: memi, changeOrigin: true } },
  },
  test: { include: ['src/**/*.test.ts'] },
});
