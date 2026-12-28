import type { Locator, Page } from '@playwright/test';
import { expect, open, picture, test, type Memi } from './fixture';

const TYPES = { many: 130, nine: 9, shared: 24 };

/** One entity type with more than a page of members, one with one more than the panel opens with, and `tove`, which stands for `vorpal`. */
async function fill(memi: Memi) {
  await memi.install('*');
  // Twenty vorpal things have a tove, the first of them one in another scope too; four have none.
  await memi.batch(Array.from({ length: 20 }, (_, n) => ({ type: 'tove', fields: { gyre: `vorpal:v${n}`, wabe: n } })));
  await memi.write({ type: 'tove', fields: { gyre: 'vorpal:v0' }, scope: 'attic' });
  await memi.batch(Array.from({ length: 3 }, (_, n) => ({ text: `Heard of w${n}`, entities: [`vorpal:w${n}`] })));
  await memi.batch(Array.from({ length: TYPES.many }, (_, n) => ({ text: `Rath ${n}`, entities: [`rath_9:R${n}`, ...(n % 4 ? [] : ['vorpal:v1'])], kind: n % 3 ? 'note' : 'fact' })), 'attic');
  await memi.batch(Array.from({ length: 4 }, (_, n) => ({ type: 'blicket', fields: { chortle: 'vorpal:v2', manxome: `rath_9:R${n}`, tulgey: `blicket:b${n}` } })));
  await memi.batch(Array.from({ length: TYPES.nine }, (_, n) => ({ text: `Dax ${n}`, entities: [`blicket:b${n}`] })));
  await memi.write({ kind: 'wug', text: 'An untyped wug' });
  await memi.write({ type: 'wug', fields: { whiffle: 'A typed one' } });
  // Only a record that is not current mentions this one, twice as well connected as most.
  const old = await memi.write({ text: 'Long ago', entities: ['vorpal:past'] });
  for (const n of [1, 2, 3]) await memi.run('--scope', 'home', 'link', 'add', 'vorpal:past', `rath_9:R${n}`, '--relation', 'galumphs', '--role', 'uffish');
  await memi.run('maintenance', 'invalidate', old);
  // More topics and scopes than the page once knew, and one topic with more than a page of records.
  await memi.batch(Array.from({ length: 45 }, (_, n) => ({ text: `About ${n}`, topics: [`topic${n}`, 'common'] })), 'cellar');
  await memi.batch(Array.from({ length: 60 }, (_, n) => ({ text: `Again ${n}`, topics: ['common'] })), 'cellar');
}

const side = (page: Page) => page.getByRole('complementary', { name: 'Details' });
/** Presses `button` until it is gone, and says how many `rows` there are then. */
async function toTheEnd(button: Locator, rows: Locator) {
  while (await button.count()) {
    const before = await rows.count();
    await button.click();
    await expect.poll(() => rows.count()).toBeGreaterThan(before);
  }
  return rows.count();
}
/** The number and address of each row. */
const rowsOf = (links: Locator) => links.evaluateAll((all) => all.map((link) => ({ href: link.getAttribute('href')!, count: Number(link.querySelector('.count')?.textContent ?? link.textContent) })));

async function inSearch(page: Page, count: number, address: string) {
  await expect(page.getByRole('heading', { name: count === 1 ? '1 record' : `${count} records`, exact: true }), address).toBeVisible();
  expect(await toTheEnd(page.getByRole('button', { name: 'More', exact: true }), page.locator('main .rows .line')), address).toBe(count);
}

/** The page behind a number says the same number and has everything it counts. */
async function follow(page: Page, memi: Memi, href: string, count: number) {
  await open(page, memi, href.replace(/^#\//, ''));
  if (href.startsWith('#/search/')) return inSearch(page, count, href);
  if (href.startsWith('#/views/type/')) {
    await expect(page.locator('h1 .count'), href).toHaveText(String(count));
    expect(await toTheEnd(page.getByRole('button', { name: 'More', exact: true }), page.getByRole('table').getByRole('rowheader')), href).toBe(count);
    return;
  }
  const panel = side(page);
  await expect(panel.getByRole('heading', { level: 1 }), href).toBeVisible();
  await expect(panel.getByText('Nothing in these scopes'), href).toHaveCount(0);
  const both = panel.locator('.both');
  const things = panel.locator('section', { has: page.getByRole('heading', { name: /^Most connected/ }) }).locator('a[href*="/graph/entity/"]');
  const [records, entities] = await both.count() ? (await both.innerText()).match(/\d+/g)!.map(Number) : [undefined, undefined];
  if (records === undefined) await expect(panel.locator('h1 .count'), href).toHaveText(String(count));
  else expect(href.includes('/entity-type/') ? entities : records, href).toBe(count);
  if (records !== undefined || href.includes('/entity-type/')) {
    const all = await toTheEnd(panel.getByRole('button', { name: /^\d+ more$/ }).and(panel.locator('section:has(a[href*="/graph/entity/"]) button')), things);
    expect(all, href).toBe(entities ?? count);
    expect(new Set(await things.evaluateAll((links) => links.map((link) => link.getAttribute('href')))).size, href).toBe(all);
  }
  if (records !== undefined || !href.includes('/entity-type/')) {
    await panel.getByRole('link', { name: records === undefined ? `All ${count}` : /^\d+ records?$/ }).click();
    await inSearch(page, records ?? count, href);
  }
}

test('Every number on Home and in Packages leads to everything it counts', async ({ page, memi }) => {
  test.setTimeout(120_000);
  await fill(memi);
  await open(page, memi);
  for (const title of ['Records', 'Entities']) {
    const block = page.locator('section', { has: page.getByRole('heading', { name: new RegExp(`^${title} \\d`) }) });
    await expect(block).toBeVisible();
    const more = block.getByRole('button', { name: /more$/ });
    if (await more.count()) await more.click();
    const rows = await rowsOf(block.locator('li a'));
    expect(rows.length).toBeGreaterThan(2);
    expect(rows.reduce((sum, row) => sum + row.count, 0)).toBe(Number((await block.getByRole('heading').innerText()).match(/\d+/)![0]));
    for (const { href, count } of rows) await follow(page, memi, href, count);
    await open(page, memi);
  }
  await open(page, memi, 'reference/jabber');
  const uses = page.locator('.use a[aria-label], .use a[title^="Records with the type"]');
  await expect(uses.first()).toBeVisible();
  const numbers = await uses.evaluateAll((links) => links.map((link) => ({ href: link.getAttribute('href')!, count: parseInt(link.textContent!, 10) })));
  expect(numbers.map(({ href }) => href)).toEqual(expect.arrayContaining(['#/graph/entity-type/vorpal', '#/graph/entity-type/rath_9', '#/views/type/tove', '#/search/kind/wug']));
  for (const { href, count } of numbers) await follow(page, memi, href, count);
});

for (const [mode, least] of [['', 7], ['/topics', 46], ['/scopes', 3]] as const) {
  test(`Every number in the Graph${mode} leads to everything it counts`, async ({ page, memi }) => {
    test.setTimeout(180_000);
    await fill(memi);
    await open(page, memi, `graph${mode}`);
    await expect(picture(page).getByRole('link').first()).toBeVisible();
    const more = side(page).getByRole('button', { name: /^\d+ more$/ });
    if (await more.count()) await more.click();
    const rows = await rowsOf(side(page).locator('li a'));
    expect(rows.length).toBeGreaterThanOrEqual(least);
    for (const { href, count } of rows) await follow(page, memi, href, count);
  });
}

test('A type and its entity type say what each number counts', async ({ page, memi }) => {
  await fill(memi);
  // The address of the entity type opens the badge that holds it, from a link, a bookmark and Back.
  await open(page, memi, 'graph/entity-type/vorpal');
  const panel = side(page);
  await expect(panel.getByRole('heading', { level: 1 })).toHaveText(/tove$/);
  await expect(panel.locator('.both')).toHaveText(`21 records, ${TYPES.shared} entities of type vorpal`);
  await expect(picture(page).locator('a[aria-current=true]')).toHaveAccessibleName(/^tove, 21,/);
  await expect(panel.getByRole('heading', { name: 'Most connected 8 of 24' })).toBeVisible();
  const things = panel.locator('a[href*="/graph/entity/"]');
  const first = await rowsOf(things);
  expect(first).toHaveLength(8);
  await panel.getByRole('button', { name: '16 more' }).click();
  await expect(things).toHaveCount(TYPES.shared);
  const all = await rowsOf(things);
  // The order goes on without a jump, and what only the past mentions is last and says so.
  expect(all.slice(0, 8)).toEqual(first);
  const current = all.slice(0, -1).map(({ count }) => count);
  expect(current).toEqual([...current].sort((a, b) => b - a));
  expect(all.at(-1)).toEqual({ href: '#/graph/entity/vorpal:past', count: 3 });
  await expect(panel.getByText('Only in records that are not current')).toBeVisible();
  await things.last().click();
  await expect(panel.getByRole('heading', { level: 1 })).toHaveText('past');
  await expect(page.getByRole('navigation', { name: 'The way here' }).getByRole('listitem')).toHaveText(['All types', 'tove', 'past']);
  await page.goBack();
  await expect(panel.getByRole('heading', { level: 1 })).toHaveText(/tove$/);
  await panel.getByRole('link', { name: '21 records' }).click();
  await expect(page).toHaveURL(/#\/search\/type\/tove$/);

  // The heading of an entity's page leads there too, with every scope.
  await open(page, memi, 'graph');
  await page.getByRole('button', { name: /^Scopes/ }).click();
  await page.getByRole('dialog', { name: 'Scopes' }).getByRole('checkbox', { name: /^All scopes/ }).focus();
  await page.getByRole('dialog', { name: 'Scopes' }).getByRole('checkbox', { name: /^cellar/ }).click();
  await page.keyboard.press('Escape');
  await page.getByRole('link', { name: 'Home', exact: true }).click();
  await page.evaluate(() => { location.hash = '#/entity/vorpal:v3'; });
  await page.locator('main .facts').getByRole('link', { name: 'vorpal' }).click();
  await expect(panel.locator('.both')).toHaveText(/^21 records, 24 entities/);
});

test('Lists that show only the first ones say so', async ({ page, memi }) => {
  await fill(memi);
  await open(page, memi, 'search');
  await page.getByRole('button', { name: 'Topic: ' }).click();
  await expect(page.getByRole('option')).toHaveCount(40);
  await expect(page.getByText('6 more, found by name')).toBeVisible();
  await page.keyboard.press('Escape');
  await page.keyboard.press('ControlOrMeta+k');
  await expect(page.getByPlaceholder('Search records, entities, types and views')).toBeFocused();
  await page.keyboard.type('rath_9');
  await expect(page.getByText('first 6 of 130')).toBeVisible();
});

test('A record with more links than one request reads', async ({ page, memi }) => {
  await memi.batch(Array.from({ length: 130 }, (_, n) => ({ text: `Leaf ${n}` })));
  const { items } = await memi.run<{ items: { id: string }[] }>('query', '--scope', 'home', '--limit', '100');
  const { items: rest } = await memi.run<{ items: { id: string }[] }>('query', '--scope', 'home', '--limit', '30', '--order', 'oldest');
  const trunk = await memi.write({ text: 'Trunk' });
  const ids = [...new Set([...items, ...rest].map(({ id }) => id))];
  expect(ids).toHaveLength(130);
  for (const id of ids) await memi.run('link', 'add', trunk, id, '--relation', 'related');
  await open(page, memi, `search?record=${trunk}`);
  const panel = page.getByRole('dialog', { name: 'Record' });
  await panel.getByRole('button', { name: '124 more' }).click();
  await expect(panel.getByRole('link', { name: /^. Leaf|Leaf/ })).toHaveCount(130);
  await expect(panel.getByText('Unavailable')).toHaveCount(0);
});
