import { readFileSync } from 'node:fs';
import { findPackageJSON } from 'node:module';
import { dirname, join } from 'node:path';
import { pathToFileURL } from 'node:url';
import adapter from '@sveltejs/adapter-static';
import { sveltekit } from '@sveltejs/kit/vite';
import { defineConfig } from 'vitest/config';

// The Cargo build script names the directory it embeds (build_support/ui.rs).
const out = process.env.MEMI_UI_OUT_DIR || 'dist';
// `npm run dev` shows the store of this running memi.
const memi = process.env.MEMI_UI_SERVER || 'http://127.0.0.1:3040';

const licenseFile = 'assets/licenses.md';

// Vite's license report skips workers. Follow UMAP's installed dependency tree,
// including the dependencies already bundled into ml-matrix's npm entry point.
function workerLicenses() {
  const licenses = new Map<string, string>();
  function collect(name: string, parent: URL) {
    const manifest = findPackageJSON(name, parent);
    if (!manifest) throw new Error(`Cannot find the manifest for ${name}`);
    const { version, dependencies } = JSON.parse(readFileSync(manifest, 'utf8'));
    const heading = `${name} - ${version}`;
    if (licenses.has(heading)) return;
    const dir = dirname(manifest);
    let text = readFileSync(join(dir, 'LICENSE'), 'utf8').trim();
    if (name === 'umap-js') {
      // Its npm LICENSE is Apache-2.0; the source also carries the original BSD notice.
      const source = readFileSync(join(dir, 'src/umap.ts'), 'utf8');
      const notices = [...source.matchAll(/\/\*\*[\s*]*@license\b([\s\S]*?)\*\//g)];
      if (notices.length === 0) throw new Error('Cannot find the umap-js source notices');
      for (const [, notice] of notices) text += `\n\n${notice.replace(/^[ \t]*\*[ \t]?/gm, '').trim()}`;
    }
    licenses.set(heading, text);
    for (const dependency of Object.keys(dependencies ?? {})) collect(dependency, pathToFileURL(manifest));
  }
  collect('umap-js', new URL('./src/lib/map/umap.worker.ts', import.meta.url));
  return [...licenses].map(([heading, text]) => `\n## ${heading}\n\n${text}\n`).join('');
}

export default defineConfig({
  build: { license: { fileName: licenseFile } },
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
    {
      name: 'memi:worker-licenses',
      apply: 'build',
      applyToEnvironment: (environment) => environment.config.consumer === 'client',
      generateBundle: {
        order: 'post',
        handler(_options, bundle) {
          const report = bundle[licenseFile];
          if (report?.type !== 'asset' || typeof report.source !== 'string') {
            this.error('Vite did not generate the frontend license report');
          }
          report.source += workerLicenses();
        },
      },
    },
  ],
  server: {
    // Like memi's own UI, the dev server has no login and no Host check: reach it by any name.
    allowedHosts: true,
    proxy: { '/ui/api': { target: memi, changeOrigin: true } },
  },
  test: { include: ['src/**/*.test.ts'] },
});
