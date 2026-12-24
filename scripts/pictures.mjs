#!/usr/bin/env node
// Makes the pictures in docs/images again, from the demo data in docs/demo:
//
//   nix develop -c node scripts/pictures.mjs [NAME...]
//
// It needs what the browser tests need (`npm --prefix web/ui ci` and Chromium) and an embedding
// service, named by the MEMI_EMBEDDING_* variables, for the Map and the search by meaning.
// The server is a debug build with the test clock, in a temporary home and on a free port.
import { execFileSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { crc32, deflateSync, inflateSync } from 'node:zlib';

const root = resolve(import.meta.dirname, '..');
const { chromium } = createRequire(join(root, 'web/ui/package.json'))('@playwright/test');
const NOW = '2026-12-18T10:00:00Z';

if (!process.env.MEMI_EMBEDDING_URL) throw new Error('Set MEMI_EMBEDDING_URL and the other MEMI_EMBEDDING_* variables');
execFileSync('cargo', ['build', '--features', 'test-hooks'], { cwd: root, stdio: 'inherit' });

const home = mkdtempSync(join(tmpdir(), 'memi-pictures-'));
const kept = Object.entries(process.env).filter(([name]) => !name.startsWith('MEMI_') || name.startsWith('MEMI_EMBEDDING_'));
const env = { ...Object.fromEntries(kept), MEMI_HOME: home };
const memi = (args, more = {}) => JSON.parse(execFileSync(join(root, 'target/debug/memi'), args, { env: { ...env, ...more.env }, input: more.input, encoding: 'utf8' }).trim().split('\n').at(-1));
/** Runs `work` on a server whose clock stands at `now`. */
const at = (now, work) => {
  memi(['server', 'start'], { env: { MEMI_TEST_NOW: now, MEMI_HTTP: 'false' } });
  work();
  memi(['wait', '--pending', '--timeout', '120s']);
  memi(['server', 'stop']);
};

const pictures = {};
/** A picture of `path`, `width` by `height` CSS pixels, after `steps`. The height ends between two rows. */
const picture = (name, path, [width, height], steps = async () => {}) => { pictures[name] = { path, width, height, steps }; };

picture('home', '', [1000, 797], async (page) => {
  await page.getByRole('button', { name: /^personal/ }).click();
});
picture('search', 'search', [1000, 654], async (page) => {
  await page.locator('form input[type=search]').fill('why was the payment page slow');
  await page.keyboard.press('Enter');
  await page.getByRole('button', { name: 'Why here' }).first().click();
});
picture('graph', 'graph/entity/project:teashop', [1000, 700]);
picture('map', 'map', [1000, 700]);
picture('activity', 'activity', [1000, 560]);
picture('context', 'context', [1000, 653], async (page) => {
  // What the builder asks for in the shop: its scope and the global one.
  await page.locator('.scope-trigger').click();
  for (const scope of ['homelab', 'personal', 'project:potluck']) {
    await page.getByLabel('Find a scope').fill(scope);
    await page.getByRole('checkbox', { name: scope }).last().click();
  }
  await page.keyboard.press('Escape');
  await page.getByLabel('Task').fill('add gift wrapping to the basket');
  await page.keyboard.press('Enter');
});

/** The same picture (8-bit RGB) with unfiltered rows: a page of text is about a quarter smaller that way. */
function smaller(png) {
  const chunks = [];
  for (let at = 8; at < png.length; at += png.readUInt32BE(at) + 12) {
    chunks.push([png.toString('latin1', at + 4, at + 8), png.subarray(at + 8, at + 8 + png.readUInt32BE(at))]);
  }
  const header = chunks[0][1];
  if (header.readUInt16BE(8) !== 0x0802 || header[12] !== 0) throw new Error('The picture is not plain 8-bit RGB');
  const rows = inflateSync(Buffer.concat(chunks.filter(([type]) => type === 'IDAT').map(([, data]) => data)));
  const length = header.readUInt32BE(0) * 3 + 1;
  for (let row = 0; row < rows.length; row += length) {
    for (let at = row + 1; at < row + length; at++) {
      const left = at > row + 3 ? rows[at - 3] : 0;
      const up = row ? rows[at - length] : 0;
      const corner = row && at > row + 3 ? rows[at - length - 3] : 0;
      const [a, b, c] = [up - corner, left - corner, left + up - 2 * corner].map(Math.abs);
      rows[at] += [0, left, up, (left + up) >> 1, a <= b && a <= c ? left : b <= c ? up : corner][rows[row]];
    }
    rows[row] = 0;
  }
  const chunk = (type, data) => {
    const body = Buffer.concat([Buffer.from(type, 'latin1'), data]);
    const [size, sum] = [Buffer.alloc(4), Buffer.alloc(4)];
    size.writeUInt32BE(data.length);
    sum.writeUInt32BE(crc32(body));
    return Buffer.concat([size, body, sum]);
  };
  return Buffer.concat([png.subarray(0, 8), chunk('IHDR', header), chunk('IDAT', deflateSync(rows, { level: 9 })), chunk('IEND', Buffer.alloc(0))]);
}

let browser;
try {
  at('2026-12-16T08:00:00Z', () => memi(['import', '--in', join(root, 'docs/demo/memories.jsonl')]));
  // Each part of changes.txt starts with its time: `# 17 December 09:05. ...`
  for (const part of readFileSync(join(root, 'docs/demo/changes.txt'), 'utf8').split(/^(?=# \d+ December)/m).slice(1)) {
    const [, day, time] = part.match(/^# (\d+) December (\d\d:\d\d)/);
    at(`2026-12-${day}T${time}:00Z`, () => {
      if (memi(['exec'], { input: part }).failed) throw new Error(`docs/demo/changes.txt fails at ${day} December ${time}`);
    });
  }
  const { url } = memi(['server', 'start', '--ui', '--http-port', '0'], { env: { MEMI_TEST_NOW: NOW } }).status.ui;

  const executablePath = process.env.MEMI_UI_CHROMIUM || execFileSync('sh', ['-c', 'command -v chromium'], { encoding: 'utf8' }).trim();
  browser = await chromium.launch({ executablePath, env: { PATH: process.env.PATH, HOME: home } });
  for (const name of process.argv.length > 2 ? process.argv.slice(2) : Object.keys(pictures)) {
    const { path, width, height, steps } = pictures[name];
    const context = await browser.newContext({
      viewport: { width, height }, deviceScaleFactor: 2, colorScheme: process.env.THEME || 'light', reducedMotion: 'reduce', timezoneId: 'UTC', locale: 'en-GB',
    });
    await context.clock.setFixedTime(new Date(NOW));
    await context.addInitScript(() => {
      localStorage.setItem('memi.visit', JSON.stringify({ since: null, seen: '2026-12-17T08:00:00Z' }));
      localStorage.setItem('memi.pins', JSON.stringify(['commitments.open-promises']));
    });
    const page = await context.newPage();
    await page.goto(`${url}/#/${path}`);
    await page.waitForLoadState('load');
    await page.waitForTimeout(1000);
    await steps(page);
    await page.mouse.move(0, height - 1);
    await page.getByText('Loading', { exact: true }).waitFor({ state: 'hidden' });
    await page.waitForTimeout(1500);
    writeFileSync(join(process.env.OUT || join(root, 'docs/images'), `${name}.png`), smaller(await page.screenshot()));
    console.log(name);
    await context.close();
  }
} finally {
  await browser?.close();
  try { memi(['server', 'stop']); } catch { /* It did not run. */ }
  rmSync(home, { recursive: true, force: true });
}
