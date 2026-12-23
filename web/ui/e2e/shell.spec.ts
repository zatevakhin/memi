import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { expect, everyPage, markOf, noSideways, open, panel, search, test } from './fixture';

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
