import type { Locator, Page } from '@playwright/test';
import { expect, noSideways, open, panel, test, visiblePrivacyLabel, type Memi } from './fixture';

const line = 'main section[aria-labelledby=changes] a';
const past = () => new Date(Date.now() - 86_400_000).toISOString();

const search = (page: Page) => page.locator('main').getByRole('button', { name: /^Search records/ });
/** What says on any part of the page, in any words, that scopes are left out. */
const leftOut = (page: Page) => page.getByRole('button', { name: /\d (private|confidential) scopes? not / });
const edges = async (item: Locator) => { const box = (await item.boundingBox())!; return { ...box, right: box.x + box.width, bottom: box.y + box.height }; };
/** Writes a note into each scope and sets its level. */
const levels = async (memi: Memi, scopes: Record<string, string>) => {
  for (const [scope, level] of Object.entries(scopes)) {
    await memi.write({ scope, text: `Painted glass in the ${scope}` });
    await memi.run('maintenance', 'describe-scope', scope, '--privacy', level);
  }
};

test('Home on an empty store', async ({ page, memi }) => {
  await open(page, memi);
  await expect(page.getByRole('heading', { name: 'This store is empty' })).toBeVisible();
  await expect(page.getByText(`${memi.url}/mcp`)).toBeVisible();
  await expect(page.getByText(/^memi write/)).toBeVisible();
  await expect(page.locator('main .count')).toHaveCount(0);
  await memi.write({ text: 'The first thing' });
  await expect(page.locator(line)).toHaveText(/The first thing/);
});

test('Changes since the last visit', async ({ page, memi }) => {
  const seen = past();
  const id = await memi.write({ text: 'Oven at 230' });
  await memi.run('write', '--id', id, '--summary', 'Oven at 240');
  await memi.run('write', '--id', id, '--summary', 'Oven at 250');
  const old = await memi.write({ text: 'Rye on Mondays', kind: 'fact' });
  await memi.run('write', '--supersede', old, 'Rye on Tuesdays');
  await open(page, memi, '', seen);
  await expect(page.getByRole('heading', { name: 'Since your last visit' })).toBeVisible();
  await expect(page.locator(line)).toHaveCount(2);
  await expect(page.locator(line).nth(0)).toContainText(/Rye on Tuesdays.*replaced.*fact, home/s);
  await expect(page.locator(line).nth(1)).toContainText(/Oven at 250.*new.*note, home/s);
  // The visit goes on while pages change and after a reload.
  await page.getByRole('link', { name: 'Graph', exact: true }).click();
  await page.getByRole('link', { name: 'Home', exact: true }).click();
  await expect(page.locator(line)).toHaveCount(2);
  await page.reload();
  await expect(page.locator(line)).toHaveCount(2);
});

test('Long ChangeLine titles leave privacy labels on screen', async ({ page, memi }) => {
  await memi.write({ text: `Bramble ${'meringue '.repeat(24)}`, scope: 'drawer' });
  await memi.run('maintenance', 'describe-scope', 'drawer', '--privacy', 'confidential');
  await open(page, memi, '', past());
  await leftOut(page).click();
  for (const width of [390, 1440]) {
    await page.setViewportSize({ width, height: 900 });
    await visiblePrivacyLabel(page.locator(line).filter({ hasText: /Bramble/ }), 'confidential');
    await noSideways(page);
  }
});

test('Home says in one row below its search what it left out', async ({ page, memi }) => {
  await page.setViewportSize({ width: 1180, height: 700 });
  await levels(memi, { table: 'normal', shelf: 'private', drawer: 'confidential' });
  await open(page, memi);
  const row = leftOut(page);
  /** As wide as the search, right below it and above both columns. */
  const inPlace = async () => {
    await expect(row).toHaveCount(1);
    const [above, at] = [await edges(search(page)), await edges(row)];
    expect(at).toMatchObject({ x: above.x, width: above.width, y: above.bottom + 14, height: 34 });
    for (const name of ['Recent changes', 'Server']) expect((await edges(page.getByRole('heading', { name, exact: true }))).y, name).toBeGreaterThan(at.bottom);
    return at;
  };
  const at = await inPlace();
  await expect(row).toHaveAccessibleName('1 private scope and 1 confidential scope not shown Show');
  await expect(row.locator('strong')).toHaveText(['1 private scope', '1 confidential scope']);
  await expect(row.locator('svg')).toHaveAttribute('aria-hidden', 'true');
  expect((await edges(row.getByText('Show', { exact: true }))).right).toBe(at.right - 13);

  // The open menu leaves the row in sight, and the row follows its boxes.
  await page.getByRole('button', { name: 'Privacy', exact: true }).click();
  const menu = page.getByRole('dialog', { name: 'Privacy' });
  await expect(menu).toBeInViewport({ ratio: 1 });
  expect((await edges(menu)).bottom).toBeLessThan(at.y);
  const [first, second] = ['Show private', 'Show confidential'].map((name) => page.getByRole('checkbox', { name }));
  await first.check();
  await expect(row).toHaveAccessibleName('1 confidential scope not shown Show');
  await inPlace();
  await second.check();
  await expect(page.locator(line).filter({ hasText: 'in the drawer' })).toBeVisible();
  await expect(row).toHaveCount(0);
  await first.uncheck();
  await expect(row).toHaveAccessibleName('1 private scope and 1 confidential scope not shown Show');
  await inPlace();
});

test('The row on Home is the next stop after the search and works with the keyboard', async ({ page, memi }) => {
  await levels(memi, { table: 'normal', shelf: 'private', drawer: 'confidential' });
  await open(page, memi);
  for (const key of ['Enter', 'Space']) {
    await search(page).focus();
    await page.keyboard.press('Tab');
    await expect(leftOut(page), key).toBeFocused();
    await page.keyboard.press(key);
    await expect(leftOut(page), key).toHaveCount(0);
    await visiblePrivacyLabel(page.locator(line).filter({ hasText: 'in the drawer' }), 'confidential');
    await page.getByRole('button', { name: 'Privacy', exact: true }).click();
    for (const name of ['Show confidential', 'Show private']) await expect(page.getByRole('checkbox', { name }), key).toBeChecked();
    await page.getByRole('checkbox', { name: 'Show private' }).uncheck();
    await page.keyboard.press('Escape');
    await expect(leftOut(page), key).toHaveCount(1);
  }
});

test('Home counts what it left out, and has no row for nothing', async ({ page, memi }) => {
  await levels(memi, { table: 'normal' });
  await open(page, memi);
  await expect(page.locator(line)).toHaveText(/in the table/);
  await expect(leftOut(page)).toHaveCount(0);
  await levels(memi, { shelf: 'private', attic: 'private' });
  await expect(leftOut(page)).toHaveAccessibleName('2 private scopes not shown Show');
  await levels(memi, { drawer: 'confidential' });
  await expect(leftOut(page)).toHaveAccessibleName('2 private scopes and 1 confidential scope not shown Show');
  for (const scope of ['shelf', 'attic', 'drawer']) await memi.run('maintenance', 'describe-scope', scope, '--privacy', 'normal');
  await expect(page.getByRole('heading', { name: /^Records/ })).toHaveText('Records 4');
  await expect(leftOut(page)).toHaveCount(0);
});

test('The row on Home wraps beside Show on a phone', async ({ page, memi }) => {
  await levels(memi, { table: 'normal', shelf: 'private', attic: 'private', drawer: 'confidential' });
  await open(page, memi);
  const row = leftOut(page);
  for (const width of [390, 320]) {
    await page.setViewportSize({ width, height: 844 });
    await expect(row).toHaveCount(1);
    const [above, at] = [await edges(search(page)), await edges(row)];
    expect(at, `${width}`).toMatchObject({ x: above.x, width: above.width, y: above.bottom + 14 });
    for (const next of [page.getByRole('link', { name: /^Server: / }), page.getByRole('heading', { name: 'Recent changes' })]) expect((await edges(next)).y, `${width}`).toBeGreaterThanOrEqual(at.bottom);
    // Nothing is cut off, no count stands apart from its scopes, and the words end before Show.
    expect(await row.evaluate((button) => button.scrollWidth - button.clientWidth), `${width}`).toBe(0);
    for (const group of await row.locator('strong').all()) expect(await group.evaluate((words) => words.getClientRects().length), `${width}`).toBe(1);
    const show = row.getByText('Show', { exact: true });
    await expect(show).toBeInViewport({ ratio: 1 });
    const [words, last] = [await edges(row.locator('span', { hasText: /not shown$/ })), await edges(show)];
    expect(words.right, `${width}`).toBeLessThanOrEqual(last.x);
    expect(last.right, `${width}`).toBe(at.right - 13);
    // The top bar alone is wider than 320 px; nothing below it may be.
    expect(await page.locator('main').evaluate((main) => main.scrollWidth - main.clientWidth), `${width}`).toBe(0);
  }
  await row.click();
  await visiblePrivacyLabel(page.locator(line).filter({ hasText: 'in the drawer' }), 'confidential');
  await expect(row).toHaveCount(0);
});

test('More changes than the answer holds', async ({ page, memi }) => {
  for (let n = 0; n < 12; n++) await memi.batch(Array.from({ length: 20 }, (_, at) => ({ text: `Loaf ${n}-${at}` })), n % 2 ? 'bakery' : 'garden');
  await open(page, memi, '', past());
  await expect(page.getByText(/There are more changes\. This list is complete from/)).toBeVisible();
  const group = page.getByRole('button', { name: /^bakery 100 new/ });
  await expect(group).toHaveAttribute('aria-expanded', 'false');
  await group.click();
  await expect(page.locator(line)).toHaveCount(20);
  await expect(page.getByRole('button', { name: '80 more' })).toBeVisible();
});

test('Incomplete does not mean false', async ({ page, memi }) => {
  await memi.install('home');
  await memi.write({ text: 'Good news' });
  await open(page, memi);
  await expect(page.getByText('Nothing needs attention')).toBeVisible();
  await expect(page.getByRole('heading', { name: 'Needs attention' })).toHaveCount(0);
  await memi.write({ type: 'wug', fields: {}, text: 'Something is missing here' });
  const source = await memi.write({ text: 'A premise' });
  await memi.run('maintenance', 'consolidate', '--source', source, '--summary', 'A conclusion', '--insight', 'It follows from the premise');
  await memi.run('maintenance', 'invalidate', source, '--reason', 'wrong');
  await expect(page.getByRole('link', { name: '1 incomplete record' })).toHaveAttribute('href', '#/search/check/incomplete');
  await expect(page.getByRole('link', { name: '1 record with changed evidence' })).toHaveAttribute('href', '#/search/check/evidence');
  await page.getByRole('link', { name: /Something is missing here/ }).click();
  await expect(panel(page).getByText('Missing', { exact: true })).toBeVisible();
  await expect(panel(page).getByText('live', { exact: true })).toBeVisible();
});

test('Records that are not current are counted by state', async ({ page, memi }) => {
  const old = await memi.write({ text: 'Rye on Mondays' });
  await open(page, memi);
  const line = page.locator('p.past');
  await expect(page.getByRole('heading', { name: 'Records 1' })).toBeVisible();
  await expect(line).toHaveCount(0);
  await memi.run('write', '--supersede', old, 'Rye on Tuesdays');
  const [wrong, gone] = [await memi.write({ text: 'Rye on Sundays' }), await memi.write({ text: 'Rye never' })];
  await memi.run('maintenance', 'invalidate', wrong);
  await memi.run('maintenance', 'forget', gone);
  await expect(line).toHaveText('1 superseded,1 invalidated,1 forgotten');
  await expect(page.getByRole('heading', { name: 'Records 1' })).toBeVisible();
  // One that comes does not push the others while the pointer is on them.
  await line.getByRole('link', { name: '1 forgotten' }).hover();
  await memi.run('maintenance', 'invalidate', await memi.write({ text: 'Rye at night' }));
  await expect(line).toHaveText('1 superseded,2 invalidated,1 forgotten');
  await memi.write({ text: 'Rye for an hour', ttl: '1s' });
  await page.waitForTimeout(1200);
  await memi.write({ text: 'Rye again' });
  await expect(page.getByRole('button', { name: /waiting$/ }).first()).toBeVisible();
  await expect(line).toHaveText('1 superseded,2 invalidated,1 forgotten');
  await page.mouse.move(5, 5);
  await expect(line).toHaveText('1 expired,1 superseded,2 invalidated,1 forgotten');
  await line.getByRole('link', { name: '2 invalidated' }).click();
  await expect(page).toHaveURL(/#\/search\/state\/invalidated$/);
  const rows = page.getByRole('link', { name: /Rye/ });
  await expect(rows).toHaveCount(2);
  await page.reload();
  await expect(rows).toHaveCount(2);
  await expect(page.getByRole('combobox', { name: 'State: Invalidated' })).toBeVisible();
  await page.goBack();
  await expect(line).toBeVisible();
  // On a phone every entry can be hit with a finger.
  await page.setViewportSize({ width: 390, height: 844 });
  for (const link of await line.getByRole('link').all()) expect((await link.boundingBox())!.height).toBeGreaterThanOrEqual(40);
  await noSideways(page);
});

test('A restored pin follows the scope level, not the original exact choice', async ({ page, memi }) => {
  await memi.write({ text: 'Ochre mosaic' });
  await memi.view('local.tiles', 'Tile collection', { kind: 'note' });
  await open(page, memi, 'views/local.tiles/home');
  await page.getByRole('button', { name: 'Pin to Home' }).click();
  await open(page, memi);
  const pin = page.locator('section', { has: page.getByRole('heading', { name: 'Tile collection' }) });
  await expect(pin).toContainText('Ochre mosaic');
  await memi.run('maintenance', 'describe-scope', 'home', '--privacy', 'private');
  const notice = page.getByRole('button', { name: /1 private scope not shown/ });
  await expect(notice).toBeVisible();
  await expect(page.getByText('Ochre mosaic')).toHaveCount(0);
  await page.reload();
  await expect(notice).toBeVisible();
  await expect(page.getByText('Ochre mosaic')).toHaveCount(0);
  await notice.click();
  await expect(pin.getByRole('link', { name: /Ochre mosaic/ })).toContainText('private');
});

test('Pinned views stay in this browser', async ({ page, memi }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await memi.batch(Array.from({ length: 14 }, (_, n) => ({ text: `Crumb ${n}` })));
  await memi.write({ text: 'Sourdough' });
  for (const name of ['loaves', 'rolls']) await memi.view(`local.${name}`, `All ${name}`, { kind: 'note' });
  for (const name of ['loaves', 'rolls']) {
    await open(page, memi, `views/local.${name}/home`);
    await page.getByRole('button', { name: 'Pin to Home' }).click();
  }
  await open(page, memi);
  await expect(page.getByRole('heading', { name: 'All rolls' })).toBeVisible();
  // The first of them is in sight without scrolling.
  await expect(page.locator('section', { has: page.getByRole('heading', { name: 'All loaves' }) }).getByRole('link', { name: /Sourdough/ })).toBeInViewport();
  await page.reload();
  for (const name of ['loaves', 'rolls']) await expect(page.locator('section', { has: page.getByRole('heading', { name: `All ${name}` }) }).getByRole('link', { name: /Sourdough/ })).toBeVisible();
  await memi.run('saved', 'remove', '--scope', 'home', 'local.rolls', '--expected-version', '1');
  await expect(page.getByText('This view is no longer available.')).toBeVisible();
  await page.getByRole('button', { name: 'Unpin local.rolls' }).click();
  await expect(page.getByText('This view is no longer available.')).toHaveCount(0);
  await expect(page.getByRole('heading', { name: 'All loaves' })).toBeVisible();
});
