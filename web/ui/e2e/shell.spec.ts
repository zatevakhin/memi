import { chromium, type Locator } from '@playwright/test';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import config from '../playwright.config';
import { everyPage, expect, leftOut, markOf, noSideways, open, panel, privacyButton, search, showLeftOut, test } from './fixture';

for (const width of [1280, 390]) test(`Tab privacy checkboxes and notices at ${width}px`, async ({ page, memi }) => {
  await page.setViewportSize({ width, height: 844 });
  await page.emulateMedia({ colorScheme: 'dark' });
  for (const [scope, note] of [['table', 'Painted glass plover'], ['shelf', 'Painted glass tern'], ['drawer', 'Painted glass finch']]) {
    await memi.write({ scope, text: note });
  }
  for (const scope of ['shelf', 'drawer']) await memi.run('maintenance', 'describe-scope', scope, '--privacy', 'private');
  await open(page, memi, 'search');
  const button = privacyButton(page);
  await leftOut(page, '2 private scopes');
  await showLeftOut(page);
  await expect(page.getByRole('link', { name: /Painted glass tern private/ })).toBeVisible();
  await leftOut(page, '');
  await button.click();
  const first = page.getByRole('checkbox', { name: 'Show private' });
  const second = page.getByRole('checkbox', { name: 'Show confidential' });
  await expect(first).toBeChecked();
  await expect(second).not.toBeChecked();
  await second.check();
  await expect(first).toBeChecked();
  await second.uncheck();
  await expect(first).toBeChecked();
  await second.check();
  const scratch = process.env.MEMI_PRIVACY_SCREENSHOTS;
  if (scratch) await page.screenshot({ path: join(scratch, width === 1280 ? 'desktop-dark.png' : 'phone-dark.png') });
  await first.uncheck();
  await expect(second).not.toBeChecked();
  await page.keyboard.press('Escape');
  await leftOut(page, '2 private scopes');
  await noSideways(page);
});

// The extension calls Chromium's native Duplicate Tab API on the disposable browser profile.
test('Native Chromium duplication resets tab privacy without changing the original', async ({ memi }) => {
  const scratch = mkdtempSync(join(tmpdir(), 'memi-duplicate-'));
  const extension = join(scratch, 'extension');
  mkdirSync(extension);
  writeFileSync(join(extension, 'manifest.json'), JSON.stringify({
    manifest_version: 3, name: 'memi Duplicate Tab test', version: '1.0', permissions: ['tabs'], background: { service_worker: 'worker.js' },
  }));
  writeFileSync(join(extension, 'worker.js'), 'chrome.runtime.onInstalled.addListener(() => {});');
  try {
    const context = await chromium.launchPersistentContext(join(scratch, 'profile'), {
      ...config.use?.launchOptions, channel: 'chromium',
      args: [`--disable-extensions-except=${extension}`, `--load-extension=${extension}`],
    });
    try {
      await memi.write({ scope: 'samples', text: 'Painted glass heron' });
      await memi.run('maintenance', 'describe-scope', 'samples', '--privacy', 'private');
      const page = context.pages()[0];
      await open(page, memi, 'search');
      const button = page.getByRole('button', { name: 'Privacy', exact: true });
      await button.click();
      await page.getByRole('checkbox', { name: 'Show private' }).check();
      await expect(page.getByRole('link', { name: /Painted glass heron/ })).toBeVisible();
      await page.reload();
      await expect(button).toHaveClass(/active/);
      const worker = context.serviceWorkers()[0] ?? await context.waitForEvent('serviceworker');
      const duplicated = context.waitForEvent('page');
      await worker.evaluate(async (url) => {
        const tabs = (globalThis as unknown as { chrome: { tabs: {
          query(filter: object): Promise<{ id: number; url: string }[]>;
          duplicate(id: number): Promise<unknown>;
        } } }).chrome.tabs;
        const original = (await tabs.query({})).find((tab) => tab.url === url);
        if (!original) throw new Error('Chromium could not locate the test tab');
        await tabs.duplicate(original.id);
      }, page.url());
      const copy = await duplicated;
      await expect(copy.getByRole('button', { name: 'Privacy', exact: true })).not.toHaveClass(/active/);
      await leftOut(copy, '1 private scope');
      await expect(copy.getByText('Painted glass heron', { exact: true })).toHaveCount(0);
      await expect(button).toHaveClass(/active/);
    } finally { await context.close(); }
  } finally { rmSync(scratch, { recursive: true, force: true }); }
});

for (const storage of ['invalid saved level', 'storage denied'] as const) {
  test(`Privacy starts normal on reload with ${storage}`, async ({ page, memi }) => {
    await memi.write({ scope: 'samples', text: 'Painted glass heron' });
    await memi.write({ scope: 'ordinary', text: 'Painted glass plover' });
    await memi.run('maintenance', 'describe-scope', 'samples', '--privacy', 'private');
    await open(page, memi, 'search');
    const button = page.getByRole('button', { name: 'Privacy', exact: true });
    const hidden = page.getByRole('link', { name: /Painted glass heron/ });
    await button.click();
    await page.getByRole('checkbox', { name: 'Show private' }).check();
    await expect(hidden).toBeVisible();
    if (storage === 'invalid saved level') {
      await page.evaluate(() => sessionStorage.setItem('memi.privacy', 'unknown-level'));
    } else {
      await page.addInitScript(() => {
        Object.defineProperty(window, 'sessionStorage', { get() {
          throw new DOMException('Storage is disabled', 'SecurityError');
        } });
      });
    }
    await page.reload();
    await expect(page.getByRole('link', { name: /Painted glass plover/ })).toBeVisible();
    await leftOut(page, '1 private scope');
    await expect(hidden).toHaveCount(0);
    await expect(button).not.toHaveClass(/active/);
    await button.click();
    await expect(page.getByRole('checkbox', { name: 'Show private' })).not.toBeChecked();
    await expect(page.getByRole('checkbox', { name: 'Show confidential' })).not.toBeChecked();
  });
}

test('Saved choice wins before first paint', async ({ page, memi }) => {
  await page.emulateMedia({ colorScheme: 'light' });
  await open(page, memi);
  await page.getByRole('button', { name: 'Theme: Auto' }).click();
  await page.getByRole('menuitemradio', { name: 'Dark' }).click();
  await page.route('**/assets/**/*.js', async (route) => { await new Promise((done) => setTimeout(done, 1500)); await route.continue(); });
  await page.reload({ waitUntil: 'commit' });
  await expect.poll(() => page.evaluate(() => document.documentElement.dataset.theme)).toBe('dark');
  await expect(page.locator('header')).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Theme: Dark' })).toBeVisible();
});

test('Auto follows the browser scheme', async ({ page, memi }) => {
  await page.emulateMedia({ colorScheme: 'dark' });
  await open(page, memi);
  const background = () => page.evaluate(() => getComputedStyle(document.body).backgroundColor);
  await expect.poll(background).toBe('rgb(20, 20, 22)');
  await page.emulateMedia({ colorScheme: 'light' });
  await expect.poll(background).toBe('rgb(246, 246, 247)');
});

test('Open an entity from any page', async ({ page, memi }) => {
  await memi.write({ text: 'Mirela runs the oven', entities: ['person:mirela'] });
  await memi.run('entity', 'set', 'person:mirela', '--name', 'Mirela Novak');
  for (const path of everyPage) {
    await open(page, memi, path);
    const before = page.url();
    await search(page, 'irel');
    await expect(page.getByRole('option', { name: 'Mirela Novak person' })).toHaveAttribute('data-selected', '');
    await page.keyboard.press('Enter');
    await expect(page).toHaveURL(/#\/entity\/person:mirela$/);
    await page.goBack();
    await expect(page).toHaveURL(before);
  }
  const opener = page.getByRole('button', { name: 'Search', exact: true });
  await opener.focus();
  await page.keyboard.press('Enter');
  await expect(page.getByRole('dialog', { name: 'Search' })).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(opener).toBeFocused();
});

test('Palette labels higher-privacy records', async ({ page, memi }) => {
  await memi.write({ text: 'Bramble tart', scope: 'drawer' });
  await memi.run('maintenance', 'describe-scope', 'drawer', '--privacy', 'private');
  await open(page, memi);
  await page.getByRole('button', { name: 'Privacy', exact: true }).click();
  await page.getByRole('checkbox', { name: 'Show private' }).check();
  await page.keyboard.press('Escape');
  await search(page, 'bramble');
  await expect(page.getByRole('option', { name: /Bramble tart/ }).locator('.privacy-label')).toHaveText('private');
});

test('Enter opens a result of what is typed, not of the text before', async ({ page, memi }) => {
  await memi.batch([{ text: 'Orla Park called' }, { text: 'The kitchen is painted' }]);
  await open(page, memi);
  await search(page, 'orla');
  await expect(page.getByRole('option', { name: /Orla Park called/ })).toBeVisible();
  let answer = () => {};
  await page.route('**/ui/api/query', async (route) => { await new Promise<void>((done) => { answer = done; }); await route.continue(); });
  await page.keyboard.press('ControlOrMeta+a');
  const asked = page.waitForRequest('**/ui/api/query');
  await page.keyboard.type('kitchen');
  await page.keyboard.press('Enter');
  await asked;
  await expect(page.getByRole('option', { name: /Orla Park called/ })).toHaveClass(/old/);
  await page.getByRole('option', { name: /Orla Park called/ }).click();
  await expect(panel(page)).toHaveCount(0);
  await expect.poll(() => { answer(); return panel(page).count(); }).toBe(1);
  await expect(panel(page).getByRole('heading').first()).toHaveText('The kitchen is painted');
});

test('Private input stays in the page', async ({ page, memi }) => {
  await memi.write({ text: 'Nothing special' });
  await open(page, memi);
  await search(page, 'zanzibar');
  await page.getByRole('option', { name: /^All records for/ }).click();
  await expect(page.getByRole('searchbox', { name: 'Search records' })).toHaveValue('zanzibar');
  await expect(page.getByRole('heading', { name: 'No record matches' })).toBeVisible();
  expect(await page.evaluate(() => location.href + JSON.stringify(history.state) + JSON.stringify(localStorage) + JSON.stringify(sessionStorage))).not.toContain('zanzibar');
});

test('Marks agree between pages', async ({ page, memi }) => {
  await memi.install('home');
  for (const n of [1, 2, 3]) await memi.write({ type: 'blicket', fields: { chortle: `vorpal:v${n}`, jaws: `Callooh ${n}` } });
  await memi.write({ text: 'A plain note' });
  await memi.run('wait', '--pending');
  const seen: string[] = [];
  for (const [path, place] of [['', '.side li'], ['search', 'aside li'], ['graph', 'aside li'], ['map', 'aside li'], ['views', '.tables li'], ['activity', '.event']] as const) for (const again of [false, true]) {
    if (again) await page.reload(); else await open(page, memi, path);
    seen.push(await markOf(page, `main ${place}`, path === 'activity' ? 'Callooh 1' : 'blicket'));
  }
  await page.locator('main .event', { hasText: 'Callooh 1' }).click();
  await expect(panel(page).getByText('Callooh 1').first()).toBeVisible();
  seen.push(await markOf(page, '[role=dialog] dd a', 'blicket'));
  expect(new Set(seen).size, seen.join('\n')).toBe(1);
});

test('More types than colours', async ({ page, memi }) => {
  const names = Array.from({ length: 23 }, (_, n) => `${'abcdefgh'[n % 8]}type${n}`);
  const folder = mkdtempSync(join(tmpdir(), 'memi-e2e-'));
  const file = join(folder, 'many.toml');
  writeFileSync(file, `name = "many"\ndescription = "Many types"\n${names.map((name) => `[types.${name}]\nkind = "note"\ndescription = "One of many"\nbehavior = "record"\n[types.${name}.fields]\nsays = { type = "string", required = true }\n`).join('')}`);
  await memi.run('package', 'apply', '--in', file);
  rmSync(folder, { recursive: true });
  await memi.run('package', 'bind', 'many', 'home');
  await memi.batch(names.map((type) => ({ type, fields: { says: `I am ${type}` } })));
  await memi.run('wait', '--pending');
  await open(page, memi, 'map');
  const rows = page.getByRole('complementary', { name: 'Legend' }).getByRole('listitem');
  await expect(rows).toHaveCount(23);
  expect((await rows.locator('.trunc').allTextContents()).sort()).toEqual([...names].sort());
  const marks = await rows.locator('.mark').evaluateAll((all) => all.map((mark) => ({ letter: mark.textContent, colour: getComputedStyle(mark).backgroundColor })));
  expect(new Set(marks.map(({ letter, colour }) => `${letter} ${colour}`)).size).toBe(23);
  // None is a grey for the rest.
  for (const { colour } of marks) { const [r, g, b] = colour.match(/\d+/g)!.map(Number); expect(Math.max(r, g, b) - Math.min(r, g, b), colour).toBeGreaterThan(15); }
});

test('Flat scope names', async ({ page, memi }) => {
  for (const scope of ['garden', 'bakery', 'a:lone']) await memi.batch([{ text: `One in ${scope}` }, { text: `Two in ${scope}` }], scope);
  for (const path of everyPage) {
    await open(page, memi, path);
    await expect(page.locator('main h1').first()).toBeAttached();
    await expect(page.getByText(/ungrouped|other scopes|\d+ scopes/i)).toHaveCount(path === 'context' ? 1 : 0);
    const scopes = page.getByRole('button', { name: 'Scopes All' });
    if (!(await scopes.count())) continue;
    await scopes.click();
    const picker = page.getByRole('dialog', { name: 'Scopes' });
    await expect(picker.getByRole('checkbox')).toHaveCount(4);
    await expect(picker.getByRole('button', { name: /^Scopes in/ })).toHaveCount(0);
    await expect(picker.getByText('a:lone')).toBeVisible();
    await page.keyboard.press('Escape');
  }
});

for (const width of [1280, 390]) test(`Mixed privacy drill-downs at ${width}px`, async ({ page, memi }) => {
  await page.setViewportSize({ width, height: 844 });
  await memi.install('*');
  const levels = ['normal', 'private', 'confidential'];
  const ids = [];
  for (const [i, level] of levels.entries()) {
    const scope = `tile${i}`;
    ids.push(await memi.write({ scope, type: 'wug', fields: { whiffle: `Mosaic piece ${i}` }, text: `Mosaic piece ${i}`, entities: ['person:artist'], topics: ['mosaic'] }));
    if (i) await memi.run('maintenance', 'describe-scope', scope, '--privacy', level);
  }
  await memi.run('wait', '--pending', '--privacy', 'confidential');
  await open(page, memi, 'search', new Date(Date.now() - 86_400_000).toISOString());
  // Home has a row of its own below its search.
  const row = page.getByRole('button', { name: /not shown Show$/ });
  const button = page.getByRole('button', { name: 'Privacy', exact: true });
  for (const i of [0, 1, 2, 0]) {
    await button.click();
    await page.getByRole('checkbox', { name: i === 2 ? 'Show confidential' : 'Show private' }).setChecked(i !== 0);
    await page.keyboard.press('Escape');
    for (const path of ['search', 'entity/person:artist', 'context', 'graph/topic/mosaic', 'map', 'reference', '', 'views', 'views/type/wug', 'activity']) {
      await open(page, memi, path);
      await expect(page.locator('main h1').first(), path).toBeAttached();
      if (path === 'context') {
        await page.getByLabel('Task', { exact: true }).fill('Mosaic');
        await page.getByLabel('Task', { exact: true }).press('Enter');
        await expect(page.getByText(`${i + 1} ${i === 0 ? 'scope' : 'scopes'} searched`, { exact: true })).toBeVisible();
      }
      const omitted = i === 2 ? '' : `${i === 0 ? '1 private scope and ' : ''}1 confidential scope`;
      await leftOut(page, path === '' ? '' : omitted, path);
      if (path === '' && omitted) await expect(row).toHaveAccessibleName(`${omitted} not shown Show`);
      else await expect(row, path).toHaveCount(0);
      if (path === 'map') {
        const plot = page.getByRole('application', { name: `Map of ${i + 1} records` });
        await expect(plot).toBeVisible();
        const legend = page.getByRole('complementary', { name: 'Legend' });
        await legend.getByRole('button', { name: 'Scopes', exact: true }).click();
        await expect(legend.locator('li .count')).toHaveText(Array(i + 1).fill('1'));
        for (let j = 0; j < levels.length; j++) {
          const group = legend.getByRole('button', { name: new RegExp(`^tile${j} `) });
          if (j > i) { await expect(group).toHaveCount(0); continue; }
          if (j) await expect(group.locator('.privacy-label')).toHaveText(levels[j]);
          else await expect(group.locator('.privacy-label')).toHaveCount(0);
          await group.click();
          await expect(group).toHaveAttribute('aria-pressed', 'true');
          await plot.focus();
          await page.keyboard.press('Shift+ArrowRight');
          const tip = page.locator('main .at');
          await expect(tip.locator('strong')).toHaveText(`Mosaic piece ${j}`);
          if (j) await expect(tip.locator('.privacy-label')).toHaveText(levels[j]);
          else await expect(tip.locator('.privacy-label')).toHaveCount(0);
          await page.keyboard.press('Enter');
          await expect(panel(page).getByRole('heading', { name: `Mosaic piece ${j}` })).toBeVisible();
          if (j) await expect(panel(page).locator('.privacy-label').first()).toHaveText(levels[j]);
          await page.keyboard.press('Escape');
          await expect(panel(page)).not.toBeVisible();
          await group.click();
        }
      }
      if (path === 'views') await expect(page.locator('.tables a').filter({ hasText: 'wug' }).locator('.count')).toHaveText(String(i + 1));
      if (path === 'entity/person:artist') {
        const records = page.getByRole('region', { name: /^Records/ });
        await expect(records.getByRole('heading', { level: 2 })).toHaveText(`Records ${i + 1}`);
        await expect(records.getByRole('link', { name: /Mosaic piece/ })).toHaveCount(i + 1);
        for (let j = 0; j <= i; j++) {
          await records.getByRole('link', { name: new RegExp(`Mosaic piece ${j}`) }).click();
          await expect(panel(page).getByRole('heading', { name: `Mosaic piece ${j}` })).toBeVisible();
          if (j) await expect(panel(page).locator('.privacy-label').first()).toHaveText(levels[j]);
          await page.keyboard.press('Escape');
          await expect(panel(page)).not.toBeVisible();
        }
      }
      if (path === 'reference') {
        const pkg = page.getByRole('region', { name: 'jabber', exact: true });
        await pkg.getByRole('button', { name: /^jabber version/ }).click();
        const type = pkg.getByRole('listitem').filter({ has: page.getByRole('button', { name: 'wug', exact: true }) });
        await type.getByRole('link', { name: `${i + 1} ${i === 0 ? 'record' : 'records'}`, exact: true }).click();
        await expect(page.getByRole('heading', { name: `wug ${i + 1}`, exact: true })).toBeVisible();
        const rows = page.locator('main a:visible').filter({ hasText: 'Mosaic piece' });
        await expect(rows).toHaveCount(i + 1);
        for (let j = 0; j <= i; j++) {
          const row = rows.filter({ hasText: `Mosaic piece ${j}` });
          if (j) await expect(row.locator('.privacy-label')).toHaveText(levels[j]);
          else await expect(row.locator('.privacy-label')).toHaveCount(0);
          await row.click();
          await expect(panel(page).getByRole('heading', { name: `Mosaic piece ${j}` })).toBeVisible();
          if (j) await expect(panel(page).locator('.privacy-label').first()).toHaveText(levels[j]);
          await page.keyboard.press('Escape');
          await expect(panel(page)).not.toBeVisible();
        }
      }
      if (!['map', 'views', 'reference'].includes(path)) {
        const container = path.startsWith('graph') ? page.getByRole('complementary', { name: 'Details' }) : page.locator('main');
        const rows = container.locator('a').filter({ hasText: 'Mosaic piece' });
        for (let j = 0; j < levels.length; j++) {
          const row = rows.filter({ hasText: `Mosaic piece ${j}` }).first();
          if (j > i) await expect(row, path).toHaveCount(0);
          else {
            await expect(row, path).toBeVisible();
            if (j) await expect(row.locator('.privacy-label'), path).toHaveText(levels[j]);
          }
        }
        if (path === '' || path === 'views/type/wug' || path === 'graph/topic/mosaic') {
          await rows.filter({ hasText: `Mosaic piece ${i}` }).first().click();
          if (path === 'graph/topic/mosaic') {
            await expect(container.getByRole('heading', { name: `Mosaic piece ${i}` })).toBeVisible();
          } else {
            await expect(panel(page).getByRole('heading', { name: `Mosaic piece ${i}` })).toBeVisible();
            await page.keyboard.press('Escape');
          }
        }
      }
      await noSideways(page);
    }
    await open(page, memi, '?server');
    await expect(page.locator('dt').filter({ hasText: /^Embedded$/ }).locator('+ dd')).toHaveText(String(i + 1));
    await open(page, memi, `search?record=${ids[2]}`);
    await expect(panel(page).getByRole('heading', { name: 'Mosaic piece 2' })).toBeVisible();
    await expect(panel(page).locator('.privacy-label').first()).toHaveText('confidential');
    await page.keyboard.press('Escape');
  }

  // Deliberate inclusion affects Context alone and removes just that scope from the count.
  await open(page, memi, 'context');
  await page.getByLabel('Task', { exact: true }).fill('Mosaic');
  await page.getByLabel('Task', { exact: true }).press('Enter');
  await page.getByRole('button', { name: 'Scopes All' }).click();
  const picker = page.getByRole('dialog', { name: 'Scopes' });
  await picker.getByRole('checkbox', { name: /tile2 confidential/ }).check();
  await page.keyboard.press('Escape');
  await leftOut(page, '1 private scope');
  await expect(page.locator('main a').filter({ hasText: 'Mosaic piece 2' }).locator('.privacy-label')).toHaveText('confidential');
  await expect(button).not.toHaveClass(/active/);
  await open(page, memi, 'search');
  await leftOut(page, '1 private scope and 1 confidential scope');
});

for (const width of [1440, 390]) test(`What a page left out takes no room on it at ${width}px`, async ({ page, memi }) => {
  await page.setViewportSize({ width, height: 900 });
  await memi.install('*');
  for (const [scope, level] of [['home', 'normal'], ['shelf', 'private'], ['drawer', 'confidential']]) {
    await memi.write({ scope, type: 'wug', fields: { whiffle: `Mosaic in the ${scope}` }, entities: ['person:artist'] });
    await memi.run('maintenance', 'describe-scope', scope, '--privacy', level);
  }
  await memi.run('wait', '--pending', '--privacy', 'confidential');
  const button = privacyButton(page);
  const menu = page.getByRole('dialog', { name: 'Privacy' });
  const show = menu.getByRole('button', { name: '1 private scope and 1 confidential scope not searched. Show them', exact: true });
  const box = async (at: Locator) => { const { x, y, width, height } = (await at.boundingBox())!; return { x, y, width, height }; };
  // Where the strip was, and what stood below it.
  for (const [path, below] of [['graph', '.graph'], ['map', 'h1 ~ *'], ['activity', '.list'], ['context', 'form'], ['views', 'h1'], ['views/type/wug', 'nav'], ['views/jabber.slithy-toves', 'nav'], ['search', '.heading'], ['entity/person:artist', 'h1'], ['reference', 'h1']]) {
    await page.goto('about:blank');
    await open(page, memi, path);
    await leftOut(page, '1 private scope and 1 confidential scope', path);
    const first = page.locator(`main ${below}`).first();
    await expect(first, path).toBeVisible();
    const [top, header] = [(await box(first)).y, await box(button)];
    await noSideways(page);
    // By keyboard: open, go to the action, take it. The menu closes and the focus is back.
    await button.focus();
    await page.keyboard.press('Enter');
    await expect(menu).toBeInViewport({ ratio: 1 });
    await expect(page.getByRole('checkbox', { name: 'Show private' }), path).not.toBeChecked();
    for (let n = 0; n < 5 && !(await show.evaluate((one) => one === document.activeElement)); n++) await page.keyboard.press('Tab');
    await expect(show, path).toBeFocused();
    await page.keyboard.press('Enter');
    await expect(menu).toHaveCount(0);
    await expect(button, path).toBeFocused();
    await expect(button).toHaveClass(/active/);
    await leftOut(page, '', path);
    await expect(first, path).toBeVisible();
    expect((await box(first)).y, path).toBe(top);
    expect(await box(button), path).toEqual(header);
    await button.click();
    await expect(show).toHaveCount(0);
    for (const name of ['Show private', 'Show confidential']) await expect(page.getByRole('checkbox', { name }), path).toBeChecked();
  }
});

test('Every page fits a phone', async ({ page, memi }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await memi.write({ text: `A long title ${'without an end '.repeat(12)}`, entities: ['person:somebody-with-a-very-long-name-indeed'], topics: ['x'] });
  await open(page, memi);
  await expect(page.getByRole('heading', { name: 'Recent changes' })).toBeVisible();
  await noSideways(page);
  await page.locator('main a[href*="record="]').first().click();
  await expect(page.getByRole('dialog', { name: 'Record' }).getByRole('heading').first()).toBeVisible();
  await noSideways(page);
  await page.keyboard.press('Escape');
  await page.getByRole('button', { name: 'Home' }).click();
  await page.getByRole('menuitem', { name: 'Graph' }).click();
  await expect(page.getByRole('group', { name: /^The store's/ })).toBeVisible();
  await memi.run('wait', '--pending');
  for (const path of [...everyPage, 'entity/person:somebody-with-a-very-long-name-indeed', 'reference']) {
    await open(page, memi, path);
    await expect(page.locator('main h1').first(), path).toBeAttached();
    await page.waitForTimeout(300);
    await noSideways(page);
  }
});
