import type { Locator } from '@playwright/test';
import { expect, open, test } from './fixture';

test('A burst of changes', async ({ page, memi }) => {
  test.setTimeout(120_000);
  await memi.write({ text: 'Before' });
  const reads = new Map<string, number[]>();
  const streams: string[] = [];
  page.on('request', (request) => {
    if (request.url().includes('/ui/api/activity')) streams.push(request.url());
    else if (request.url().includes('/ui/api/')) { const key = request.url() + request.postData(); reads.set(key, [...(reads.get(key) ?? []), Date.now()]); }
  });
  await open(page, memi);
  await expect(page.getByRole('heading', { name: /^Records/ })).toHaveText('Records 1');
  const end = Date.now() + 30_000;
  for (let n = 0; n < 300; n++) {
    await memi.write({ text: `Record ${n}` });
    await page.waitForTimeout(Math.max(0, (end - Date.now()) / (300 - n) - 15));
  }
  await expect(page.getByRole('heading', { name: /^Records/ })).toHaveText('Records 301', { timeout: 5000 });
  await expect(page.locator('section[aria-labelledby=changes] a').first()).toContainText('Record 299');
  for (const [key, at] of reads) for (let n = 1; n < at.length; n++) expect(at[n] - at[n - 1], key).toBeGreaterThan(1900);
  expect(streams).toHaveLength(1);
});

test('A list changes under the pointer', async ({ page, memi }) => {
  await memi.batch([{ text: 'First' }, { text: 'Second' }]);
  await open(page, memi);
  const lines = page.locator('section[aria-labelledby=changes] a');
  await lines.filter({ hasText: 'First' }).hover();
  const before = await lines.filter({ hasText: 'First' }).boundingBox();
  await memi.write({ text: 'Third' });
  await expect(page.getByRole('button', { name: '1 change waiting' })).toBeVisible();
  await expect(lines).toHaveCount(2);
  expect(await lines.filter({ hasText: 'First' }).boundingBox()).toEqual(before);
  await page.mouse.move(2, 2);
  await expect(lines).toHaveText([/Third/, /Second/, /First/]);
});

test('Counted and connected lists stay under the pointer', async ({ page, memi }) => {
  await memi.batch([{ text: 'One', kind: 'fact', entities: ['person:ada'] }, { text: 'Two', kind: 'fact', entities: ['person:ada'] }, { text: 'Three' }]);
  const three = Array.from({ length: 3 }, (_, n) => ({ text: `More ${n}`, entities: ['person:ada'] }));
  const stays = async (row: Locator, change: () => Promise<unknown>) => {
    await row.hover();
    const before = await row.boundingBox();
    await change();
    await expect(page.getByRole('button', { name: /waiting$/ }).first()).toBeVisible();
    expect(await row.boundingBox()).toEqual(before);
    await page.mouse.move(2, 2);
    await expect(page.getByRole('button', { name: /waiting$/ })).toHaveCount(0);
  };
  await open(page, memi);
  const home = page.locator('section', { has: page.getByRole('heading', { name: /^Records/ }) }).getByRole('listitem');
  await expect(home).toHaveText([/fact/, /note/]);
  await stays(home.filter({ hasText: 'note' }), () => memi.batch(three));
  await expect(home).toHaveText([/note/, /fact/]);

  await page.getByRole('link', { name: 'Graph', exact: true }).click();
  const side = page.getByRole('complementary').getByRole('listitem');
  await expect(side.first()).toHaveText(/note/);
  await stays(side.filter({ hasText: 'fact' }), () => memi.batch(Array.from({ length: 4 }, (_, n) => ({ text: `Fact ${n}`, kind: 'fact' }))));
  await expect(side.first()).toHaveText(/fact/);

  await open(page, memi, 'graph/entity/person:ada');
  const tied = page.getByRole('complementary').getByRole('link', { name: 'One' });
  await stays(tied, () => memi.write({ text: 'Another', kind: 'event', entities: ['person:ada'] }));
  await expect(page.getByRole('complementary').getByRole('link', { name: 'Another' })).toBeVisible();
});

test.describe('on a phone', () => {
  test.use({ hasTouch: true, isMobile: true, viewport: { width: 390, height: 844 } });
  test('Activity shows a fresh privacy snapshot without tapping the new count', async ({ page, memi }) => {
    await memi.write({ text: 'Table sketch' });
    await memi.write({ text: 'Drawer sketch', scope: 'drawer' });
    await memi.run('maintenance', 'describe-scope', 'drawer', '--privacy', 'private');
    await open(page, memi, 'activity');
    const titles = page.locator('main .event .title');
    await expect(titles).toHaveText(['Table sketch']);
    await page.getByRole('button', { name: /1 private scope not searched/ }).tap();
    await expect(titles.filter({ hasText: 'Drawer sketch' })).toBeVisible();
    await memi.write({ text: 'Held draft', scope: 'drawer' });
    const pending = page.getByRole('button', { name: '1 new', exact: true });
    await expect(pending).toBeVisible();
    await page.getByRole('button', { name: 'Privacy', exact: true }).tap();
    await page.getByRole('checkbox', { name: 'Show private' }).uncheck();
    await expect(titles).toHaveText(['Table sketch']);
    await expect(pending).toHaveCount(0);
  });

  test('New rows wait behind their count', async ({ page, memi }) => {
    await memi.batch([{ text: 'First', entities: ['person:ada'] }, { text: 'Second', entities: ['person:ada'] }]);
    for (const [path, row] of [['search', '.rows .line'], ['', '[aria-labelledby=changes] a'], ['entity/person:ada', '[aria-labelledby=records] .line'], ['activity', '.event']] as const) {
      await open(page, memi, path);
      const rows = page.locator(`main ${row}`);
      await expect(rows.first(), path).toBeVisible();
      const [count, before] = [await rows.count(), await rows.first().boundingBox()];
      await memi.write({ text: `Written on ${path}`, entities: ['person:ada'] });
      const waits = page.getByRole('button', { name: /^1 (change waiting|new)$/ }).first();
      await expect(waits, path).toBeVisible();
      expect(await rows.count(), path).toBe(count);
      expect(await rows.first().boundingBox(), path).toEqual(before);
      await waits.tap();
      await expect(rows.first(), path).toContainText(`Written on ${path}`);
    }
  });
});

test('The page says when it is disconnected and recovers', async ({ page, memi }) => {
  await memi.write({ text: 'Before the break' });
  await open(page, memi);
  await expect(page.getByRole('link', { name: /Before the break/ })).toBeVisible();
  await memi.server('stop');
  await expect(page.getByRole('status').getByText('Disconnected').first()).toBeVisible();
  await expect(page.getByRole('link', { name: /Before the break/ })).toBeVisible();
  await memi.server('start');
  await memi.write({ text: 'After the break' });
  await expect(page.getByRole('link', { name: /After the break/ })).toBeVisible({ timeout: 15_000 });
  await expect(page.getByRole('status').getByText('Disconnected')).toHaveCount(0);
});

test('A reconnect does not replay skipped Activity sequences after a level change', async ({ page, memi }) => {
  await memi.write({ text: 'Initial normal record' });
  await memi.write({ text: 'Already omitted', scope: 'sample' });
  await memi.run('maintenance', 'describe-scope', 'sample', '--privacy', 'private');
  await page.addInitScript(() => {
    const Real = EventSource;
    window.EventSource = class extends Real {
      constructor(url: string | URL) {
        super(url);
        this.addEventListener('checkpoint', (event) => { document.body.dataset.checkpoint = event.lastEventId; });
      }
    };
  });
  await open(page, memi, 'activity');
  const titles = page.locator('main .event .title');
  await expect(titles).toHaveText(['Initial normal record']);
  await memi.write({ text: 'Skipped while connected', scope: 'sample' });
  await memi.run('wait', '--pending');
  const { next_since } = await memi.run<{ next_since: number }>('events');
  await expect(page.locator('body')).toHaveAttribute('data-checkpoint', String(next_since));
  const requests = '**/ui/api/activity*';
  await page.route(requests, (route) => route.abort());
  await memi.server('stop');
  await expect(page.getByText('Disconnected, trying again')).toBeVisible();
  await memi.server('start');
  await memi.run('maintenance', 'describe-scope', 'sample', '--privacy', 'normal');
  await memi.write({ text: 'Eligible after reconnect', scope: 'sample' });
  await page.unroute(requests);
  await expect(titles).toHaveText(['Eligible after reconnect', 'Scope sample', 'Initial normal record'], { timeout: 15_000 });
  await expect(page.getByText(/^1 private scope not searched/)).toHaveCount(0);
});

test('A new tab privacy level clears pending Activity and opens a fresh snapshot', async ({ page, memi }) => {
  const streams: URL[] = [];
  page.on('request', (request) => { if (request.url().includes('/ui/api/activity?')) streams.push(new URL(request.url())); });
  await memi.write({ text: 'Sketch on the table' });
  await memi.write({ text: 'Sketch in the drawer', scope: 'drawer' });
  await memi.run('maintenance', 'describe-scope', 'drawer', '--privacy', 'private');
  await open(page, memi, 'activity');
  const titles = page.locator('main .event .title');
  await expect(titles).toHaveText(['Sketch on the table']);
  await page.getByRole('button', { name: /1 private scope not searched/ }).click();
  await expect(titles.filter({ hasText: 'Sketch in the drawer' })).toBeVisible();
  expect(streams.at(-1)?.searchParams.get('privacy')).toBe('private');
  expect(streams.at(-1)?.searchParams.has('resume')).toBe(false);
  await memi.write({ text: 'Pending drawer draft', scope: 'drawer' });
  await page.getByRole('button', { name: 'Privacy', exact: true }).click();
  await page.getByRole('checkbox', { name: 'Show private' }).uncheck();
  await page.keyboard.press('Escape');
  await expect(titles).toHaveText(['Sketch on the table']);
  await expect(titles.filter({ hasText: 'drawer' })).toHaveCount(0);
  expect(streams.at(-1)?.searchParams.get('privacy')).toBe('normal');
  expect(streams.at(-1)?.searchParams.has('resume')).toBe(false);
});

test('A hidden tab gives its connection back and reads afresh', async ({ page, memi }) => {
  await page.clock.install();
  await page.addInitScript(() => {
    const Real = EventSource;
    const open = new Set<EventSource>();
    window.EventSource = class extends Real {
      constructor(url: string | URL) { super(url); open.add(this); }
      override close() { super.close(); open.delete(this); }
    };
    Object.assign(window, { streams: () => open.size, hide: (hidden: boolean) => {
      Object.defineProperty(document, 'hidden', { value: hidden, configurable: true });
      document.dispatchEvent(new Event('visibilitychange'));
    } });
  });
  const streams = () => page.evaluate(() => (window as unknown as { streams: () => number }).streams());
  const hide = (hidden: boolean) => page.evaluate((value) => (window as unknown as { hide: (hidden: boolean) => void }).hide(value), hidden);
  await memi.write({ text: 'Seen before' });
  await open(page, memi);
  await expect(page.getByRole('link', { name: /Seen before/ })).toBeVisible();
  expect(await streams()).toBe(1);
  await hide(true);
  await page.clock.runFor(61_000);
  expect(await streams()).toBe(0);
  await memi.write({ text: 'Written meanwhile' });
  await hide(false);
  expect(await streams()).toBe(1);
  await expect(page.getByRole('link', { name: /Written meanwhile/ })).toBeVisible();
  await page.clock.runFor(3000);
  await expect(page.getByRole('heading', { name: /^Records/ })).toHaveText('Records 2');
});

test('Search, tables and entity pages stay under the pointer', async ({ page, memi }) => {
  await memi.install('home');
  for (const name of ['one', 'two', 'three']) await memi.write({ type: 'tove', fields: { gyre: `vorpal:${name}` }, entities: ['person:ada'] });
  let n = 0;
  for (const [path, row] of [['search', '.rows .line'], ['views/type/tove', 'tbody tr'], ['entity/person:ada', '[aria-labelledby=records] .line'], ['views', '.tables li']] as const) {
    await open(page, memi, path);
    const rows = page.locator(`main ${row}`);
    const under = rows.nth(1);
    await under.hover();
    const [before, text] = [await under.boundingBox(), await under.innerText()];
    const count = await rows.count();
    // On `views` the counts change places, elsewhere a record comes on top.
    if (path === 'views') for (let more = 0; more < 5; more++) await memi.write({ type: 'wug', fields: { whiffle: `w${more}` } });
    else await memi.write({ type: 'tove', fields: { gyre: `vorpal:new${n++}` }, entities: ['person:ada'] });
    await expect(page.getByRole('button', { name: /waiting$/ }).first(), path).toBeVisible();
    expect(await under.boundingBox(), path).toEqual(before);
    if (path !== 'views') expect(await under.innerText(), path).toBe(text);
    await page.mouse.move(2, 2);
    if (path === 'views') await expect(rows.first()).toContainText('tove'); else await expect(rows).toHaveCount(count + 1);
    await expect(page.getByRole('button', { name: /waiting$/ })).toHaveCount(0);
  }
});

test('A list above does not push the one under the pointer', async ({ page, memi }) => {
  await memi.install('home');
  await memi.write({ type: 'tove', fields: { gyre: 'vorpal:one' }, entities: ['person:ada'] });
  await memi.batch([{ text: 'A note', entities: ['person:ada'] }, { text: 'A fact', kind: 'fact', entities: ['person:ada'] }]);
  const under = async (row: Locator) => { await row.hover(); return row.boundingBox(); };
  await open(page, memi);
  const entity = page.locator('.side a', { hasText: 'person' });
  const before = await under(entity);
  // Something that needs attention stands above the entities, and so does a new type.
  await memi.write({ type: 'wug', fields: {}, text: 'Lacks something', entities: ['person:ada'] });
  await expect(page.locator('.side').getByRole('button', { name: /waiting$/ }).first()).toBeVisible();
  expect(await entity.boundingBox()).toEqual(before);
  await page.mouse.move(2, 2);
  await expect(page.getByRole('link', { name: '1 incomplete record' })).toBeVisible();

  await open(page, memi, 'entity/person:ada');
  const last = page.getByRole('region', { name: 'What happened' }).locator('a').last();
  const there = await under(last);
  await memi.batch(Array.from({ length: 9 }, (_, n) => ({ text: `Another ${n}`, entities: ['person:ada'] })));
  await expect(page.getByRole('button', { name: /waiting$/ }).first()).toBeVisible();
  expect(await last.boundingBox()).toEqual(there);
  // What somebody asks for comes at once, wherever the pointer is.
  await page.mouse.move(2, 2);
  const notes = page.getByRole('link', { name: /^(Another|A note)/ });
  const more = page.getByRole('button', { name: '5 more' });
  await more.click();
  await expect(page.getByRole('region', { name: /^Records/ }).getByRole('link', { name: /^(Another|A note)/ })).toHaveCount(10);
  expect(await notes.count()).toBeGreaterThan(9);
});
