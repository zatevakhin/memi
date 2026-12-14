import { expect, test as base, type Page } from '@playwright/test';
import { spawn } from 'node:child_process';
import { mkdir, mkdtemp, readFile, rename, rm, writeFile } from 'node:fs/promises';
import { resolve } from 'node:path';
import { createInterface } from 'node:readline';

export const artifacts = resolve(import.meta.dirname, '../artifacts');

const directories = new Map<string, string>();
let commands = 0;

/**
 * Runs a command in the fixture process (see `command` in tests/ui_browser_fixture.rs) and returns its output:
 * `embedder down|slow|up`, `remember <scope> <text>`, `churn <even count>`.
 */
export async function control(fixtureUrl: string, line: string, timeoutMs = 60_000) {
  const commandDir = resolve(directories.get(fixtureUrl)!, 'commands');
  await mkdir(commandDir, { recursive: true });
  const name = resolve(commandDir, String((commands += 1)).padStart(6, '0'));
  await writeFile(`${name}.tmp`, line);
  await rename(`${name}.tmp`, `${name}.cmd`);
  const end = Date.now() + timeoutMs;
  for (;;) {
    try {
      const output = await readFile(`${name}.done`, 'utf8');
      await rm(`${name}.done`);
      return output;
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code !== 'ENOENT') throw error;
    }
    if (Date.now() > end) throw new Error(`Fixture command timed out: ${line}`);
    await new Promise((done) => setTimeout(done, 50));
  }
}

export const test = base.extend<{
  fixtureUrl: string; reindex: boolean; mapData: boolean; labelData: boolean; reworkData: boolean; graphData: boolean; restricted: boolean;
}>({
  reindex: [false, { option: true }],
  // Adds the extra memories that give the Map clusters, scopes, kinds and states to tell apart.
  mapData: [false, { option: true }],
  // Adds the label data set on top of the map data (needs `mapData`): 3 broad topics of 2 sub-topics, 30 memories each,
  // laid out as 3 regions of 2 blobs in PCA.
  labelData: [false, { option: true }],
  // Adds the rework data set: about 20 scopes in prefix groups, lineage of each relation kind, metadata, near-duplicates.
  reworkData: [false, { option: true }],
  // Adds links on top of the rework data set (needs `reworkData`): a centre with more than 40 memories within two hops,
  // one with fewer, and a cross-scope link.
  graphData: [false, { option: true }],
  // Seeds the `structured` data plus a hidden scope `secret:vault`, then serves with `--allow-scope work:*
  // --allow-scope promises:*` (`control(url, 'restricted')` returns the visible IDs).
  restricted: [false, { option: true }],
  fixtureUrl: async ({ reindex, mapData, labelData, reworkData, graphData, restricted }, use) => {
    await mkdir(artifacts, { recursive: true });
    const dir = await mkdtemp(resolve(artifacts, 'fixture-'));
    const lease = resolve(dir, 'lease');
    await writeFile(lease, '');
    const child = spawn('timeout', ['120s', process.env.MEMI_UI_FIXTURE_BIN!], {
      env: { ...process.env, MEMI_UI_FIXTURE_LEASE: lease, ...(reindex ? { MEMI_UI_FIXTURE_REINDEX: '1' } : {}), ...(mapData ? { MEMI_UI_FIXTURE_MAP: '1' } : {}), ...(labelData ? { MEMI_UI_FIXTURE_LABELS: '1' } : {}), ...(reworkData ? { MEMI_UI_FIXTURE_REWORK: '1' } : {}), ...(graphData ? { MEMI_UI_FIXTURE_GRAPH: '1' } : {}), ...(restricted ? { MEMI_UI_FIXTURE_RESTRICTED: '1' } : {}) },
      stdio: ['ignore', 'pipe', 'pipe'],
    });
    let stderr = '';
    child.stderr.setEncoding('utf8').on('data', (data) => { stderr += data; });
    const exit = new Promise((done) => child.once('close', done));
    const lines = createInterface({ input: child.stdout });
    try {
      const url = await new Promise<string>((done, fail) => {
        const timer = setTimeout(() => fail(new Error(`Browser fixture did not start: ${stderr}`)), 35_000);
        lines.once('line', (line) => {
          clearTimeout(timer);
          if (/^http:\/\/127\.0\.0\.1:[1-9]\d*$/.test(line)) done(line);
          else fail(new Error(`Unexpected browser fixture output: ${line}`));
        });
        child.once('error', (error) => { clearTimeout(timer); fail(error); });
        void exit.then((code) => { clearTimeout(timer); fail(new Error(`Browser fixture exited ${code}: ${stderr}`)); });
      });
      directories.set(url, dir);
      await use(url);
    } finally {
      for (const [key, value] of directories) if (value === dir) directories.delete(key);
      lines.close();
      await rm(dir, { recursive: true, force: true });
      await exit;
    }
  },
});

/**
 * Light and dark captures at 1440 and 1024 px wide. `height` sets the viewport height (at most 2000 px), or
 * `fit` makes it as tall as the page at each width (at least 1000, at most 2000 px); `prepare` runs after each
 * theme change, e.g. to reopen a popover that the theme control closed.
 */
export async function screenshots(page: Page, view: string, { height = 1000, prepare }: {
  height?: number | 'fit'; prepare?: () => Promise<void>;
} = {}) {
  for (const width of [1440, 1024]) {
    await page.setViewportSize({ width, height: height === 'fit' ? 1000 : Math.min(height, 2000) });
    if (height === 'fit') {
      const full = await page.evaluate(() => document.documentElement.scrollHeight);
      await page.setViewportSize({ width, height: Math.max(1000, Math.min(2000, full)) });
    }
    for (const choice of ['Light', 'Dark']) {
      await page.getByRole('combobox', { name: 'Theme', exact: true }).selectOption({ label: choice });
      await expect(page.locator('html')).toHaveAttribute('data-theme', choice.toLowerCase());
      // No horizontal overflow past the viewport.
      await expect.poll(() => page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(width);
      const contrast = await page.evaluate(() => {
        const sample = document.createElement('span');
        document.body.append(sample);
        const luminance = (token: string) => {
          sample.style.color = `var(--${token})`;
          const rgb = getComputedStyle(sample).color.match(/\d+/g)!.map((n) => Number(n) / 255);
          const linear = rgb.map((n) => n <= 0.04045 ? n / 12.92 : ((n + 0.055) / 1.055) ** 2.4);
          return linear[0] * 0.2126 + linear[1] * 0.7152 + linear[2] * 0.0722;
        };
        const pairs = ['background', 'surface'].flatMap((base) =>
          ['text', 'muted', 'accent', 'border', 'bad', 'warn', 'ok'].map((color) => {
            const first = luminance(base), second = luminance(color);
            return { base, color, ratio: (Math.max(first, second) + 0.05) / (Math.min(first, second) + 0.05) };
          }),
        );
        sample.remove();
        return pairs;
      });
      for (const { base, color, ratio } of contrast) {
        expect(ratio, `${choice}: ${color} against ${base}`).toBeGreaterThanOrEqual(
          ['text', 'muted', 'accent', 'bad'].includes(color) ? 4.5 : 3,
        );
      }
      // Viewport captures: at most 2000 px per side. The pointer rests on the brand so no row shows its hover state.
      await page.mouse.move(1, 1);
      if (prepare) await prepare();
      await page.screenshot({ path: resolve(artifacts, `${view}-${choice.toLowerCase()}-${width}.png`) });
    }
  }
}

const escapeRegExp = (text: string) => text.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');

/**
 * The Recall form of D4.6: query, the multi-mode scope picker, mode and Run on one row, the other filters in a
 * closed `Filters` `<details>` below it.
 */
export function recallForm(page: Page) {
  const form = page.getByRole('form', { name: 'Recall playground' });
  const picker = form.getByRole('button', { name: /^Scopes / });
  const dialog = page.getByRole('dialog', { name: 'Choose scopes' });
  const filters = form.locator('details.recall-filters');
  const summary = filters.locator('> summary');
  const isOpen = () => filters.evaluate((node) => (node as HTMLDetailsElement).open);
  return {
    form, picker, dialog, filters, summary,
    query: form.getByLabel('Query'),
    mode: form.getByLabel('Mode'),
    run: form.getByRole('button', { name: 'Run', exact: true }),
    /** A scope (`fleet:rig6`) or group (`fleet:`) checkbox of the open picker, by its exact name. */
    choice: (name: string) => dialog.getByRole('checkbox', { name: new RegExp(`^${escapeRegExp(name)}(?: \\(\\d+\\))? \\S+$`) }),
    /** Checks (or unchecks) scopes or groups by name through the picker's search, then closes it with Escape. */
    async scopes(names: string[], on = true) {
      await picker.click();
      for (const name of names) {
        await dialog.getByRole('searchbox', { name: 'Search scopes' }).fill(name);
        await this.choice(name).setChecked(on);
      }
      await page.keyboard.press('Escape');
      await expect(dialog).toHaveCount(0);
    },
    async openFilters() { if (!await isOpen()) await summary.click(); await expect(filters).toHaveAttribute('open', ''); },
    async closeFilters() { if (await isOpen()) await summary.click(); await expect(filters).not.toHaveAttribute('open'); },
    /** Sets the limit inside Filters and closes Filters again. */
    async limit(value: string) {
      await this.openFilters();
      await form.getByLabel('Limit').fill(value);
      await this.closeFilters();
    },
  };
}

export { expect };

/** The Context preview form: query, the multi-mode scope picker, budget and Preview on one row. */
export function contextForm(page: Page) {
  const form = page.getByRole('form', { name: 'Context preview' });
  const picker = form.getByRole('button', { name: /^Scopes / });
  const dialog = page.getByRole('dialog', { name: 'Choose scopes' });
  return {
    form, picker, dialog,
    query: form.getByLabel('Query'),
    budget: form.getByLabel('Budget'),
    preview: form.getByRole('button', { name: 'Preview', exact: true }),
    /** Checks scopes or groups by name through the picker's search, then closes it with Escape. */
    async scopes(names: string[]) {
      await picker.click();
      for (const name of names) {
        await dialog.getByRole('searchbox', { name: 'Search scopes' }).fill(name);
        await dialog.getByRole('checkbox', { name: new RegExp(`^${escapeRegExp(name)}(?: \\(\\d+\\))? \\S+$`) }).setChecked(true);
      }
      await page.keyboard.press('Escape');
      await expect(dialog).toHaveCount(0);
    },
  };
}
