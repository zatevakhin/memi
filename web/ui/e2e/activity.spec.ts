import type { Page } from '@playwright/test';
import { expect, noSideways, open, panel, pick, test } from './fixture';

const lines = (page: Page) => page.locator('main .event');
const title = (page: Page) => page.locator('main .event .title');

test('Activity shows what happened before it opened', async ({ page, memi }) => {
  await memi.batch(Array.from({ length: 300 }, (_, n) => ({ text: `Record ${n}` })));
  await memi.run('wait', '--pending');
  await open(page, memi, 'activity');
  await expect(lines(page)).toHaveCount(200);
  await expect(title(page).first()).toHaveText('Record 299');
  await expect(page.getByText('Older changes are not listed.')).toBeVisible();
  await expect(page.getByText('embedded', { exact: true })).toHaveCount(0);
  for (const text of ['One more', 'Two more']) await memi.write({ text });
  await expect(lines(page)).toHaveCount(202);
  const all = await title(page).allTextContents();
  expect(all.slice(0, 3)).toEqual(['Two more', 'One more', 'Record 299']);
  expect(new Set(all).size).toBe(202);
  // The engine's own work comes when asked for, and in the same place.
  await page.getByRole('checkbox', { name: 'Background work' }).check();
  await expect(page.getByText('embedded', { exact: true }).first()).toBeVisible();
});

test('Activity recovers from a long break', async ({ page, memi }) => {
  await memi.write({ text: 'Before the break' });
  await open(page, memi, 'activity');
  await expect(title(page)).toHaveText(['Before the break']);
  await expect(page.getByText('Connected', { exact: true })).toBeVisible();
  await memi.server('stop');
  await expect(page.getByText('Disconnected, trying again')).toBeVisible();
  await expect(title(page)).toHaveText(['Before the break']);
  // A short break loses nothing.
  await memi.server('start');
  await memi.write({ text: 'After a short break' });
  await expect(title(page)).toHaveText(['After a short break', 'Before the break'], { timeout: 15_000 });
  await expect(page.getByText(/may be missing/)).toHaveCount(0);
  // After a long one more has happened than a stream opens with.
  await page.route('**/ui/api/activity*', (route) => route.abort());
  await memi.server('stop');
  await expect(page.getByText('Disconnected, trying again')).toBeVisible();
  await memi.server('start');
  await memi.batch(Array.from({ length: 250 }, (_, n) => ({ text: `Meanwhile ${n}` })));
  await page.unroute('**/ui/api/activity*');
  await expect(title(page).first()).toHaveText('Meanwhile 249', { timeout: 15_000 });
  await expect(lines(page)).toHaveCount(200);
  await expect(page.getByText(/^Some changes after .* may be missing$/)).toBeVisible();
  await expect(page.getByText('Connected', { exact: true })).toBeVisible();
});

test('Activity drops stale rows even while held and reports omissions once', async ({ page, memi }) => {
  await memi.write({ text: 'Previously eligible', scope: 'sample' });
  await open(page, memi, 'activity');
  await expect(title(page)).toHaveText(['Previously eligible']);
  await lines(page).first().hover();
  await memi.write({ text: 'Held update', scope: 'sample' });
  await expect(page.getByRole('button', { name: '1 new' })).toBeVisible();
  await memi.run('maintenance', 'describe-scope', 'sample', '--privacy', 'private');
  await expect(title(page)).toHaveCount(0);
  await expect(page.getByRole('button', { name: / new$/ })).toHaveCount(0);
  await expect(page.getByText(/^1 private scope not searched/)).toHaveCount(1);
  await memi.write({ text: 'Not delivered', scope: 'sample' });
  await memi.write({ text: 'Still visible' });
  await page.getByRole('button', { name: '1 new' }).click();
  await expect(title(page)).toHaveText(['Still visible']);
  await expect(page.getByText(/^1 private scope not searched/)).toHaveCount(1);
});

test('New lines wait while the reader is on a line or further down', async ({ page, memi }) => {
  await memi.batch(Array.from({ length: 60 }, (_, n) => ({ text: `Record ${n}` })));
  await open(page, memi, 'activity');
  const row = lines(page).filter({ hasText: 'Record 57' });
  await row.hover();
  const there = await row.boundingBox();
  await memi.batch([{ text: 'New one' }, { text: 'New two' }]);
  await expect(page.getByRole('button', { name: '2 new' })).toBeVisible();
  expect(await row.boundingBox()).toEqual(there);
  await page.mouse.move(2, 2);
  await expect(title(page).first()).toHaveText('New two');
  await page.mouse.wheel(0, 600);
  await expect.poll(() => page.evaluate(() => scrollY)).toBeGreaterThan(300);
  await memi.write({ text: 'New three' });
  await page.getByRole('button', { name: '1 new' }).click();
  await expect(title(page).first()).toHaveText('New three');
  await expect.poll(() => page.evaluate(() => scrollY)).toBe(0);
});

test('Selects look like the button for the scopes', async ({ page, memi }) => {
  await memi.install('home');
  await memi.write({ type: 'tove', fields: { gyre: 'vorpal:one' } });
  await open(page, memi, 'activity');
  const looks = (name: RegExp) => page.getByRole('main').locator('button').filter({ hasText: name }).evaluate((one) => {
    const { height, borderColor, borderRadius, backgroundColor, color, fontSize } = getComputedStyle(one);
    return { height, borderColor, borderRadius, backgroundColor, color, fontSize };
  });
  const scopes = await looks(/^\s*Scopes\s*All\s*$/);
  expect(await looks(/^\s*Types\s*All\s*$/)).toEqual(scopes);
  expect(await looks(/^\s*Changes\s*All\s*$/)).toEqual(scopes);
});

test('Activity is limited to a type, a scope and what happened', async ({ page, memi }) => {
  await memi.install('home');
  await memi.write({ type: 'tove', fields: { gyre: 'vorpal:one' } });
  const old = await memi.write({ text: 'The kiln is cold' });
  await memi.run('write', '--supersede', old, 'The kiln is hot');
  await memi.run('entity', 'set', 'vorpal:one', '--name', 'Snicker Snack');
  await memi.write({ text: 'Elsewhere', scope: 'away' });
  await open(page, memi, 'activity');
  await expect(lines(page).filter({ hasText: 'Package jabber' }).first()).toBeVisible();
  await expect(lines(page).filter({ hasText: 'replaced' })).toContainText('The kiln is hotinstead of The kiln is cold');

  await pick(page, 'Types', 'tove', 'tove');
  await expect(lines(page)).toHaveCount(1);
  await page.mouse.move(2, 2);
  await memi.write({ text: 'No tove' });
  await memi.write({ type: 'tove', fields: { gyre: 'vorpal:two' } });
  await expect(lines(page)).toHaveCount(2);
  await expect(lines(page).first()).toContainText('new');
  await page.getByRole('button', { name: 'Clear Types' }).click();

  await page.getByRole('combobox', { name: /^Changes/ }).click();
  await page.getByRole('option', { name: 'Entities' }).click();
  await expect(title(page)).toHaveText(['Snicker Snack']);
  await lines(page).first().click();
  await expect(page.getByRole('heading', { name: 'Snicker Snack', level: 1 })).toBeVisible();
  await page.goBack();
  // What it is limited to stays, and so does a record's place under the panel.
  await expect(title(page)).toHaveText(['Snicker Snack']);
  await page.getByRole('combobox', { name: /^Changes/ }).click();
  await page.getByRole('option', { name: 'Restored' }).click();
  await expect(page.getByText('No such change is recorded.')).toBeVisible();
  await page.getByRole('button', { name: 'Show all' }).click();
  await lines(page).filter({ hasText: 'Elsewhere' }).click();
  await expect(panel(page)).toContainText('Elsewhere');
  await page.keyboard.press('Escape');
  await expect(lines(page).filter({ hasText: 'Elsewhere' })).toBeFocused();
  for (const width of [1024, 390]) { await page.setViewportSize({ width, height: 800 }); await noSideways(page); }
});

test('Automatic clean-up is one line for each step', async ({ page, memi }) => {
  await memi.define(`
name = "wabe"
description = "Things that pass"
[types.mimsy]
kind = "note"
behavior = "record"
description = "Gone at once"
embed = false
expire.after = "1s"
forget.after = "1s"
limits.summary = { warn_above = 20 }
`);
  for (const scope of ['home', 'drawer', 'shelf']) await memi.run('package', 'bind', 'wabe', scope);
  const notes = (count: number, name: string) => Array.from({ length: count }, (_, n) => ({ type: 'mimsy', text: `${name} ${n}` }));
  await memi.batch(notes(100, 'Old note'));
  await memi.batch(notes(3, 'Old note'));
  await memi.batch(notes(2, 'Behind the door'), 'drawer');
  await memi.write({ type: 'mimsy', text: 'A single note that is much too long', scope: 'shelf' });
  await memi.run('maintenance', 'forget', await memi.write({ text: 'Put aside' }));
  await memi.run('maintenance', 'describe-scope', 'drawer', '--privacy', 'private');
  await page.waitForTimeout(2200);
  await memi.cleanUp();
  await open(page, memi, 'activity');
  const steps = lines(page).filter({ hasText: 'forgotten by type' });
  // At most a hundred records of one scope in each step, and nothing about the scope that is left out.
  await expect(steps).toHaveCount(3);
  for (const text of [/forgotten by type\s*100 records/, /forgotten by type\s*3 records/, /A single note that \u2026/]) await expect(steps.filter({ hasText: text })).toHaveCount(1);
  await expect(lines(page).filter({ hasText: 'Put aside' }).first()).not.toContainText('by type');
  await expect(page.getByText(/Behind the door|type_cleanup/)).toHaveCount(0);
  await expect(page.getByText(/^1 private scope not searched/)).toHaveCount(1);
  const many = steps.filter({ hasText: '100 records' });
  for (const width of [1440, 390]) { await page.setViewportSize({ width, height: 800 }); await expect(many).toBeVisible(); expect(await many.locator('.what').evaluate((what) => what.scrollWidth - what.clientWidth), 'the reason is not cut').toBeLessThanOrEqual(0); await noSideways(page); }
  await many.focus();
  await page.keyboard.press('Enter');
  await expect(page).toHaveURL(/#\/search\/state\/forgotten$/);
  // Home counts the step as well, instead of listing the part of it that is described.
  await open(page, memi);
  await expect(page.getByText('100 records', { exact: true })).toBeVisible();
  // A reader who asks for the private scope sees its step too.
  await open(page, memi, 'activity');
  await page.getByText(/^1 private scope not searched/).click();
  await expect(steps).toHaveCount(4);
  await expect(steps.filter({ hasText: '2 records' })).toHaveCount(1);
});

for (const [locale, form] of [['en-US', /^\d\d:\d\d\s[AP]M$/], ['en-GB', /^\d\d:\d\d$/]] as const) test.describe(locale, () => {
  test.use({ locale });
  test('Times have room in front of what happened', async ({ page, memi }) => {
    await memi.batch([{ text: 'One' }, { text: 'Two' }]);
    await open(page, memi, 'activity');
    await expect(lines(page)).toHaveCount(2);
    await expect(lines(page).first().locator('time')).toHaveText(form);
    for (const width of [1440, 390]) {
      await page.setViewportSize({ width, height: 800 });
      const rows = await lines(page).evaluateAll((all) => all.map((line) => {
        const text = document.createRange();
        text.selectNodeContents(line.querySelector('time')!);
        const [time, what, title] = [text, line.querySelector('.what')!, line.querySelector('.about')!].map((one) => one.getBoundingClientRect());
        return { gap: innerWidth > 760 ? what.left - time.right : time.left - title.right, left: what.left };
      }));
      for (const { gap } of rows) expect(gap).toBeGreaterThanOrEqual(8);
      expect(new Set(rows.map(({ left }) => left)).size).toBe(1);
      await noSideways(page);
    }
  });
});
