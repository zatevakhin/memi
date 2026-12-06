import { expect, test as base, type Page } from '@playwright/test';
import { spawn } from 'node:child_process';
import { mkdir, mkdtemp, rm, writeFile } from 'node:fs/promises';
import { resolve } from 'node:path';
import { createInterface } from 'node:readline';

export const artifacts = resolve(import.meta.dirname, '../artifacts');

export const test = base.extend<{ fixtureUrl: string; reindex: boolean }>({
  reindex: [false, { option: true }],
  fixtureUrl: async ({ reindex }, use) => {
    await mkdir(artifacts, { recursive: true });
    const dir = await mkdtemp(resolve(artifacts, 'fixture-'));
    const lease = resolve(dir, 'lease');
    await writeFile(lease, '');
    const child = spawn('timeout', ['120s', process.env.MEMI_UI_FIXTURE_BIN!], {
      env: { ...process.env, MEMI_UI_FIXTURE_LEASE: lease, ...(reindex ? { MEMI_UI_FIXTURE_REINDEX: '1' } : {}) },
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
      await use(url);
    } finally {
      lines.close();
      await rm(dir, { recursive: true, force: true });
      await exit;
    }
  },
});

export async function screenshots(page: Page, view: string) {
  for (const width of [1440, 1024]) {
    await page.setViewportSize({ width, height: 1000 });
    for (const choice of ['Light', 'Dark']) {
      await page.getByLabel('Theme').selectOption({ label: choice });
      await expect(page.locator('html')).toHaveAttribute('data-theme', choice.toLowerCase());
      expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(width);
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
      await page.screenshot({ fullPage: true, path: resolve(artifacts, `${view}-${choice.toLowerCase()}-${width}.png`) });
    }
  }
}

export { expect };
