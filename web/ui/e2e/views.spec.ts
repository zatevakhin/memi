import { resolve } from 'node:path';
import { expect, noSideways, open, panel, pick, test, type Memi } from './fixture';

test('Run a view without knowing a key', async ({ page, memi }) => {
  await memi.install('home');
  await memi.write({ type: 'tove', fields: { gyre: 'vorpal:x1' } });
  await memi.run('entity', 'set', 'vorpal:x1', '--name', 'Snicker Snack');
  for (const [day, rath] of [['01', 'Out'], ['04', 'Grabe'], ['08', 'Out']]) await memi.write({ type: 'blicket', fields: { chortle: 'vorpal:x1', manxome: `rath_9:${rath}`, brillig: `2030-01-${day}`, frumious: 0 } });
  await open(page, memi, 'views');
  await page.getByRole('link', { name: /^Which callooh happened to this vorpal thing since a day\?/ }).click();
  await expect(page.getByRole('heading', { level: 1 })).toHaveText('Which callooh happened to this vorpal thing since a day?');
  await pick(page, 'thing', 'snack', /Snicker Snack/);
  const asked = page.waitForRequest((request) => request.url().endsWith('/ui/api/query') && request.postDataJSON().parameters?.day === '2030-01-03');
  await page.getByLabel('day').fill('2030-01-03');
  expect((await asked).postDataJSON()).toMatchObject({ view: 'jabber.uffish', parameters: { thing: 'vorpal:x1', day: '2030-01-03' } });
  await expect(page.getByRole('heading', { name: '2 records' })).toBeVisible();
  const table = page.getByRole('table');
  await expect(table.getByRole('columnheader')).toHaveText([/blicket/, /brillig/, /manxome/, /frumious/]);
  await expect(table.getByRole('row').nth(1)).toContainText(/2030-01-08.*Out.*0/s);
  await expect(table.getByRole('link', { name: 'Grabe' })).toHaveAttribute('href', '#/entity/rath_9:Grabe');
  await table.getByRole('rowheader').first().getByRole('link').click();
  await expect(panel(page).getByText('2030-01-08')).toBeVisible();
});

test('A type without a view', async ({ page, memi }) => {
  await memi.install('home');
  await memi.write({ type: 'tove', fields: { gyre: 'vorpal:one', slithy: false, wabe: 0 } });
  await memi.write({ type: 'tove', fields: { gyre: 'vorpal:two', wabe: 7 } });
  await memi.write({ type: 'tove', fields: { gyre: 'person:nobody', slithy: true } });
  await memi.write({ type: 'tove', fields: { wabe: 3 } });
  await open(page, memi, 'views');
  await page.getByRole('link', { name: 'tove 4' }).click();
  const table = page.getByRole('table', { name: 'tove' });
  await expect(table.getByRole('columnheader')).toHaveText(['tove', 'gyre', 'mimsy', 'wabe', 'slithy', 'Changed']);
  await expect(table.getByRole('row', { name: /one/ })).toContainText(/0.*no/s);
  await expect(table.getByRole('row', { name: /two/ })).toContainText(/7.*not set/s);
  await expect(table.getByText('not accepted')).toHaveCount(1);
  await expect(table.getByText('Missing', { exact: true })).toHaveCount(1);
  // The headings sort, and records without a value stay last.
  await table.getByRole('button', { name: 'wabe' }).click();
  await expect(table.getByRole('columnheader', { name: 'wabe' })).toHaveAttribute('aria-sort', 'ascending');
  await expect(table.getByRole('row').nth(1)).toContainText('one');
  await table.getByRole('button', { name: 'wabe' }).click();
  await expect(table.getByRole('row').nth(1)).toContainText('two');
  // A filter is that of Search, and the same list goes on there.
  await page.getByRole('button', { name: 'Filter', exact: true }).click();
  await page.getByRole('dialog', { name: 'Filter' }).getByRole('button', { name: 'slithy' }).click();
  await page.getByRole('checkbox', { name: 'no', exact: true }).check();
  await expect(table.getByRole('row')).toHaveCount(2);
  await page.keyboard.press('Escape');
  await page.getByRole('button', { name: 'Search in these' }).click();
  await expect(page.getByRole('heading', { name: '1 record' })).toBeVisible();
  await expect(page.getByRole('list', { name: 'Filters in effect' }).getByRole('listitem')).toHaveText([/Type tove/, /slithy no/]);
  // On a phone each record is a line.
  await page.setViewportSize({ width: 390, height: 844 });
  await open(page, memi, 'views/type/tove');
  await expect(page.getByLabel('Sorted by')).toBeVisible();
  await expect(page.locator('main .line')).toHaveCount(4);
  await noSideways(page);
});

test('A type counts its own records, not those of a kind with its name', async ({ page, memi }) => {
  await memi.install('home');
  for (const n of [1, 2, 3]) await memi.write({ type: 'wug', fields: { whiffle: `Whiffle ${n}` } });
  await memi.write({ kind: 'wug', text: 'An untyped wug' });
  await open(page, memi, 'views');
  await expect(page.locator('.tables').getByRole('link', { name: /^wug/ })).toHaveText(/^\s*W?\s*wug\s*3$/);
});

const ready = 'https://github.com/zatevakhin/memi/tree/main/docs/packages';
for (const [store, rows, below, fill] of [
  ['with packages', ['jabber', 'core'], 'Tables', async (memi) => { await memi.install('home'); await memi.write({ type: 'tove', fields: { gyre: 'vorpal:one' } }); }],
  ['of plain memories', ['core'], 'Records', (memi) => memi.write({ text: 'A plain note' })],
  ['with a view and no records', ['core'], undefined, async (memi) => { await memi.run('maintenance', 'forget', await memi.write({ text: 'Gone' })); await memi.view('local.notes', 'Every note', { kind: 'note' }); }],
  ['with a package and nothing else', ['software', 'core'], undefined, (memi) => memi.run('package', 'apply', '--in', resolve(import.meta.dirname, '../../../docs/packages/software.toml'))],
] as [string, string[], string | undefined, (memi: Memi) => Promise<unknown>][]) {
  test(`Views lists the packages of a store ${store}`, async ({ page, memi }) => {
    await fill(memi);
    for (const size of [{ width: 1440, height: 900 }, { width: 390, height: 844 }]) {
      await page.setViewportSize(size);
      await open(page, memi, 'views');
      const section = page.locator('section', { has: page.getByRole('heading', { name: 'Packages', exact: true }) });
      await expect(section.locator('li .name')).toHaveText(rows);
      await expect(section.getByRole('link', { name: 'Get ready-made packages' })).toHaveAttribute('href', ready);
      await expect(section).toContainText('Small files on GitHub that add types, fields and views for common uses.');
      // What the page says from top to bottom, also on a phone.
      const headings = await page.locator('main :is(h1, h2)').allTextContents();
      expect(headings).toEqual(['Views', 'Packages', ...(below ? [below] : [])]);
      const top = async (name: string) => (await page.getByRole('heading', { name, exact: true }).boundingBox())!.y;
      if (below) expect(await top(below)).toBeGreaterThan(await top('Packages'));
      // Without views, their heading is only there for screen readers.
      if (size.width === 390 && await page.locator('.views').count()) expect(await top('Packages')).toBeGreaterThan(await top('Views'));
      await noSideways(page);

      // A row opens its package on the page Packages, which has the same link.
      await section.getByRole('link', { name: new RegExp(`^${rows[0]}`) }).click();
      await expect(page).toHaveURL(new RegExp(`#/reference/${rows[0]}$`));
      await expect(page).toHaveTitle('Packages - memi');
      await expect(page.getByRole('region', { name: rows[0] }).getByRole('button', { expanded: true }).first()).toBeVisible();
      await open(page, memi, 'reference');
      await expect(page.getByRole('region')).toHaveCount(rows.length);
      const link = page.getByRole('link', { name: 'Get ready-made packages' });
      await expect(link).toHaveAttribute('href', ready);
      await expect(link).toBeInViewport({ ratio: 1 });
      await noSideways(page);
    }
    // The page only links: its buttons open and close what is there.
    await expect(page.locator('main button:not([aria-expanded])')).toHaveCount(0);
  });
}

test('Views leads to the packages from an empty store', async ({ page, memi }) => {
  await open(page, memi, 'views');
  await expect(page.locator('main a')).toHaveText(['How to write the first record', 'Packages', 'Get ready-made packages']);
  await expect(page.getByRole('link', { name: 'Get ready-made packages' })).toHaveAttribute('href', ready);
  await page.getByRole('link', { name: 'Packages', exact: true }).click();
  await expect(page).toHaveURL(/#\/reference$/);
  await expect(page.getByRole('region', { name: 'core' })).toBeVisible();
});

test('Packages make room for what somebody looks for on Views', async ({ page, memi }) => {
  await memi.install('home');
  await memi.write({ text: 'A plain note' });
  for (let n = 0; n < 8; n++) await memi.view(`local.list${n}`, `List ${n}`, { kind: 'note' });
  await open(page, memi, 'views');
  const packages = page.getByRole('heading', { name: 'Packages', exact: true });
  await expect(packages).toBeVisible();
  const find = page.getByRole('searchbox', { name: 'Find a view or a table' });
  await find.fill('tove');
  await expect(packages).toHaveCount(0);
  await expect(page.locator('.tables li')).toHaveCount(1);
  await find.fill('');
  await expect(packages).toBeVisible();
});

test('Read a definition', async ({ page, memi }) => {
  await memi.install('home');
  await memi.write({ type: 'tove', fields: { gyre: 'vorpal:one' } });
  await open(page, memi, 'views/type/tove');
  await page.getByRole('link', { name: 'Definition' }).click();
  const definition = page.locator('[id="jabber/type/tove"]');
  const jabber = page.getByRole('region', { name: 'jabber' });
  const entry = (name: string) => jabber.getByRole('button', { name, exact: true });
  await expect(definition).toBeInViewport();
  await expect(entry('tove')).toHaveAttribute('aria-expanded', 'true');
  // Another one opens beside it, with the keyboard, and closes with the mouse.
  await expect(jabber.getByText('Read backwards')).toHaveCount(0);
  await entry('galumphs').press('Enter');
  await expect(jabber.getByText('galumphed_by')).toBeVisible();
  await expect(definition).toContainText('mimsy');
  await entry('tove').click();
  await expect(definition).not.toContainText('mimsy');
  await expect(jabber.getByText('galumphed_by')).toBeVisible();
  await expect(jabber.getByRole('heading', { level: 3 })).toHaveText([/^a record .* a record or vorpal$/, /^vorpal .* rath_9$/]);

  await page.getByRole('searchbox', { name: 'Find a definition' }).fill('bandersnatch');
  await expect(jabber.getByRole('listitem')).toHaveCount(1);
  // The word is in the details only, so they are open.
  for (const text of ['What is known about one vorpal thing', 'mimsy', 'borogove', 'bandersnatch', 'The vorpal thing itself']) await expect(definition).toContainText(text);
  await expect(page.getByRole('region', { name: 'core' })).toHaveCount(0);
  await page.getByRole('searchbox', { name: 'Find a definition' }).fill('');
  // Markup in a package is text.
  await expect(page.getByText('<b>not markup</b>')).toBeVisible();
  await expect(page.getByText('for home')).toBeVisible();
  // The numbers lead to what they count.
  await expect(jabber.locator('[id="jabber/type/blicket"]').getByText('0', { exact: true })).toBeVisible();
  await expect(definition.getByRole('link', { name: '1 record' })).toHaveAttribute('href', '#/views/type/tove');
  await expect(jabber.locator('[id="jabber/kind/wug"]').getByRole('link', { name: '1 typed' })).toHaveAttribute('href', '#/views/type/tove');
  await jabber.getByRole('link', { name: '1 entity' }).click();
  await expect(page.getByRole('heading', { name: /tove/, level: 1 })).toBeVisible();
  await expect(page.getByRole('complementary')).toContainText('1 record, 1 entity of type vorpal');
  await page.setViewportSize({ width: 390, height: 844 });
  await open(page, memi, 'reference/jabber/type/blicket');
  await expect(page.locator('[id="jabber/type/blicket"]').getByRole('button', { name: 'blicket', expanded: true })).toBeInViewport();
  await noSideways(page);
});
