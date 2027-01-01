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

test('View parameter choices narrow with the view selection', async ({ page, memi }) => {
  await memi.install('*');
  for (const [scope, key] of [['tile:a', 'Amber'], ['tile:b', 'Copper'], ['tile:c', 'Violet']]) {
    await memi.write({ scope, type: 'tove', fields: { gyre: `vorpal:${key}` } });
    await memi.write({ scope, type: 'blicket', fields: { chortle: `vorpal:${key}`, brillig: '2030-01-02' }, text: `${key} ticket` });
  }
  await memi.run('maintenance', 'describe-scope', 'tile:c', '--privacy', 'confidential');
  await open(page, memi, 'views/jabber.uffish');
  await page.getByLabel('day').fill('2030-01-01');
  const choices = page.getByRole('region', { name: 'Choose thing' });
  await expect(choices.getByRole('button', { name: /amber/i })).toBeVisible();
  const scopes = page.locator('.scope-trigger');
  await scopes.click();
  const picker = page.getByRole('dialog', { name: 'Scopes' });
  await picker.getByRole('button', { name: 'Scopes in tile:' }).click();
  await picker.getByRole('checkbox', { name: /tile:a/ }).uncheck();
  await page.keyboard.press('Escape');
  await expect(choices.getByRole('button', { name: /copper/i })).toBeVisible();
  await expect(choices.getByRole('button', { name: /amber|violet/i })).toHaveCount(0);
  await page.getByRole('button', { name: 'thing: Choose' }).click();
  await expect(page.getByRole('option')).toHaveText([/copper/i]);
  await page.keyboard.press('Escape');
  await scopes.click();
  await picker.getByRole('checkbox', { name: /tile:c confidential/ }).check();
  await page.keyboard.press('Escape');
  await pick(page, 'thing', 'Violet', /violet/i);
  await expect(page.getByRole('heading', { name: '1 record', exact: true })).toBeVisible();
  await expect(page.locator('main a[href*="record="]:visible .privacy-label')).toHaveText('confidential');
  await expect(page.getByRole('button', { name: /not searched/ })).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Privacy', exact: true })).not.toHaveClass(/active/);
});

test('A view unavailable in the selection shows an empty state and one omission notice', async ({ page, memi }) => {
  await memi.install('tile:*');
  await memi.write({ scope: 'tile:open', type: 'tove', fields: { gyre: 'vorpal:amber', slithy: true } });
  await memi.write({ scope: 'tile:vault', type: 'tove', fields: { gyre: 'vorpal:violet', slithy: true } });
  await memi.write({ scope: 'spare', text: 'An unrelated tile' });
  await memi.run('maintenance', 'describe-scope', 'tile:vault', '--privacy', 'confidential');

  await open(page, memi, 'views/jabber.slithy-toves');
  await expect(page.getByRole('heading', { name: '1 record', exact: true })).toBeVisible();
  await page.locator('.scope-trigger').click();
  const picker = page.getByRole('dialog', { name: 'Scopes' });
  await picker.getByRole('button', { name: 'Scopes in tile:' }).click();
  const unavailable = page.waitForResponse((response) => {
    const request = response.request();
    if (response.url() !== `${memi.url}/ui/api/query` || request.method() !== 'POST') return false;
    const { view, exclude_scopes, privacy } = request.postDataJSON();
    return view === 'jabber.slithy-toves' && privacy === 'normal' && exclude_scopes?.includes('tile:open');
  });
  await picker.getByRole('checkbox', { name: /^tile:open/ }).uncheck();
  await page.keyboard.press('Escape');

  const response = await unavailable;
  expect(response.status()).toBe(404);
  const { error } = await response.json();
  expect(error).toMatchObject({ code: 'not_found', details: { view: 'jabber.slithy-toves' } });
  await expect(page.getByRole('heading', { name: 'No records', exact: true })).toBeVisible();
  const notice = page.getByRole('button', { name: /not searched\. Show them/ });
  await expect(notice).toHaveText(/1 confidential scope not searched/);
  await expect(page.getByRole('button', { name: 'Try again' })).toHaveCount(0);
  await expect(page.getByText(error.message, { exact: true })).toHaveCount(0);
  await notice.click();
  await expect(page.getByRole('heading', { name: '1 record', exact: true })).toBeVisible();
  await expect(notice).toHaveCount(0);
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
  ['of plain memories', ['core'], 'Tables', (memi) => memi.write({ text: 'A plain note' })],
  ['with a view and no records', ['core'], 'Tables', async (memi) => { await memi.run('maintenance', 'forget', await memi.write({ text: 'Gone' })); await memi.view('local.notes', 'Every note', { kind: 'note' }); }],
  ['with a package and nothing else', ['software', 'core'], 'Tables', (memi) => memi.run('package', 'apply', '--in', resolve(import.meta.dirname, '../../../docs/packages/software.toml'))],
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
  await expect(page.locator('.tables li')).toHaveText([/reference.*0$/]);
  await expect(page.getByRole('link', { name: 'Get ready-made packages' })).toHaveAttribute('href', ready);
  await page.getByRole('link', { name: /^core/ }).click();
  await expect(page).toHaveURL(/#\/reference\/core$/);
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

test('Inspect and explicitly run a saved program as passive data', async ({ page, memi }) => {
  const enabled = await memi.lua(true);
  const id = await memi.write({ text: 'A regular note' });
  const markup = '<b id="program-markup">literal</b>';
  const answer = `return {type='view',name='answer',description='Computed answer',parameters={label={type='string',default='initial'}},run=function(args) return {label=args.label, data={false, 0, memi.get('${id}').expires_at}, markup='${markup}'} end}`;
  const change = `return {type='operation',name='change',description='Local change',run=function() return memi.write({text='never run in the browser'}) end}`;
  const packageAnswer = `return {type='view',name='answer',description='Package answer',run=function() return nil end}`;
  const packageUpdate = `return {type='operation',name='update',description='Package update',run=function() return 0 end}`;
  const definition = {
    name: 'programs', description: 'A package with programs',
    views: { records: { description: 'Regular notes', query: { kind: 'note' } } },
  };
  if (enabled) {
    await memi.program(answer);
    await memi.program(change);
    await memi.package(definition, [packageAnswer, packageUpdate]);
  } else {
    const timestamp = '2026-01-01T00:00:00Z';
    const local = { type: 'saved_view', scope: 'home', revision: 1, created_at: timestamp, updated_at: timestamp };
    await memi.importDefinitions([
      { ...local, name: 'answer', definition: { description: 'Computed answer', parameters: { label: { type: 'string', default: 'initial' } }, lua: answer } },
      { ...local, name: 'change', definition: { category: 'operation', description: 'Local change', lua: change } },
      { type: 'package', version: 1, definition: {
        ...definition,
        views: { ...definition.views, answer: { description: 'Package answer', lua: packageAnswer } },
        operations: { update: { description: 'Package update', lua: packageUpdate } },
      } },
    ]);
  }
  await memi.run('package', 'bind', 'programs', 'home');

  const query = '**/ui/api/query';
  const seen: object[] = [];
  await page.route(query, async (route) => {
    const request = route.request().postDataJSON();
    if (request.view === 'local.answer') seen.push(request);
    await route.continue();
  });
  await open(page, memi, 'views');
  const link = page.getByRole('link', { name: /Computed answer/ });
  await link.click();
  const run = page.getByRole('button', { name: 'Run', exact: true });
  const unavailable = page.getByText('Lua execution is unavailable.');
  const result = page.getByRole('region', { name: 'Computed result' });
  await page.getByText('Source', { exact: true }).click();
  await expect(page.locator('pre').filter({ hasText: 'memi.get' })).toContainText(markup);
  expect(seen).toEqual([]);
  if (enabled) {
    await run.click();
    await expect(result.locator('pre')).toBeVisible();
    expect(JSON.parse((await result.locator('pre').textContent())!)).toEqual({ data: [false, 0, null], label: 'initial', markup });
    expect(seen).toEqual([{ view: 'local.answer', scopes: ['home'], privacy: 'normal', parameters: { label: 'initial' }, max_answer_bytes: 1048576 }]);
  } else {
    await expect(unavailable).toBeVisible();
    await expect(run).toHaveCount(0);
    await expect(result).toHaveCount(0);
    expect(seen).toEqual([]);
  }
  await expect(page.locator('#program-markup')).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'More', exact: true })).toHaveCount(0);
  await expect(page.getByRole('table')).toHaveCount(0);
  const shots = process.env.MEMI_UI_SHOTS;
  const shot = async (name: string) => {
    if (!shots) return;
    for (const [size, width, height] of [['desktop', 1440, 900], ['phone', 390, 844]] as const) {
      await page.setViewportSize({ width, height });
      for (const theme of ['light', 'dark'] as const) {
        await page.emulateMedia({ colorScheme: theme });
        await noSideways(page);
        await page.screenshot({ path: resolve(shots, `lua-${name}-${size}-${theme}.png`), fullPage: true });
      }
    }
  };
  await shot('view');
  const requests = seen.length;
  await page.getByRole('button', { name: 'Pin to Home' }).click();
  await open(page, memi);
  if (enabled) await expect(page.getByText('Open the view to run it.')).toBeVisible();
  else await expect(unavailable).toBeVisible();
  await shot('home');
  expect(seen).toHaveLength(requests);
  await open(page, memi, 'reference/programs/operation/programs.update');
  const entry = page.locator('[id="programs/operation/programs.update"]');
  await entry.getByRole('button', { name: 'Source' }).click();
  await expect(entry.locator('pre')).toContainText('return 0');
  await expect(run).toHaveCount(0);
  if (!enabled) await expect(entry).toContainText('Unavailable');
  await shot('packages');
  await open(page, memi, 'reference');
  const local = page.getByRole('region', { name: 'Local operations' });
  await local.getByRole('button', { name: /local.change/ }).click();
  await local.getByRole('button', { name: 'Source' }).click();
  await expect(local.locator('pre')).toContainText('never run in the browser');
  await expect(run).toHaveCount(0);
  await shot('local-reference');
  await open(page, memi, 'views');
  await expect(link).toBeVisible();
  await shot('views');
  await page.getByRole('link', { name: /Regular notes/ }).click();
  await expect(page.getByText('A regular note')).toBeVisible();
  if (enabled) await memi.lua(false);
  await open(page, memi, 'views/local.answer/home');
  await expect(unavailable).toBeVisible();
  await expect(run).toHaveCount(0);
  await shot('unavailable');
});

test('A late computed reply cannot replace a newer question', async ({ page, memi }) => {
  test.skip(!await memi.lua(true), 'Requires the Lua runtime');
  await memi.write({ text: 'Seed home scope' });
  await memi.program(`return {type='view',name='echo',description='Echo a label',parameters={label={type='string',default='first'}},run=function(args) return args.label end}`);
  let arrived!: () => void;
  let release!: () => void;
  let finished!: () => void;
  const old = new Promise<void>((resolve) => { arrived = resolve; });
  const gate = new Promise<void>((resolve) => { release = resolve; });
  const done = new Promise<void>((resolve) => { finished = resolve; });
  await page.route('**/ui/api/query', async (route) => {
    if (route.request().postDataJSON().parameters?.label !== 'first') return route.continue();
    const response = await route.fetch();
    arrived();
    await gate;
    await route.fulfill({ response });
    finished();
  });
  await open(page, memi, 'views');
  await page.getByRole('link', { name: /Echo a label/ }).click();
  const run = page.getByRole('button', { name: 'Run', exact: true });
  const result = page.getByRole('region', { name: 'Computed result' });
  try {
    await run.click();
    await old;
    await page.getByLabel('label', { exact: true }).fill('second');
    await run.click();
    await expect(result).toContainText('"second"');
  } finally { release(); }
  await done;
  await expect(result).toContainText('"second"');
});

test('The settings of a type', async ({ page, memi }) => {
  await memi.define(`
name = "brillig"
description = "Things in the wabe"

[types.gyre]
kind = "note"
behavior = "record"
description = "What is known about one gyre"
embed = false
[types.gyre.fields]
hue = { type = "string" }
mood = { type = "enum", values = ["calm", "frumious", "gone"] }
slithy = { type = "boolean" }
[types.gyre.expire]
after = "7d"
when = { mood = ["frumious", "gone"], slithy = true }
[types.gyre.forget]
after = "30d"
only_if_linked = true
drop_embedding = true
[types.gyre.limits]
summary = { warn_above = 100, refuse_above = 200 }
fields.hue = { refuse_above = 80 }

[types.outgrabe]
kind = "note"
behavior = "record"
description = "Embedded until it is forgotten"
[types.outgrabe.forget]
drop_embedding = true

[types.rath]
kind = "note"
behavior = "record"
description = "Has no settings"
[types.rath.fields]
hue = { type = "string" }
`);
  await memi.run('package', 'bind', 'brillig', 'home');
  await memi.write({ type: 'rath', fields: { hue: 'One' } });
  const asked = new Set<string>();
  page.on('request', (request) => { if (request.url().includes('/ui/api/')) asked.add(new URL(request.url()).pathname.slice(8)); });
  const type = (name: string) => page.locator(`[id="brillig/type/${name}"]`);
  const settings = (name: string) => type(name).locator('dl', { has: page.locator('code', { hasText: /^(expire|forget|limits|embed)/ }) });
  for (const width of [1440, 390]) {
    await page.setViewportSize({ width, height: 900 });
    await page.goto('about:blank');
    await open(page, memi, 'reference/brillig/type/gyre');
    // What the type is, its fields and its settings stand apart.
    await expect(type('gyre')).toContainText('What is known about one gyre');
    await expect(type('gyre').getByRole('heading', { level: 4 })).toHaveText(['Fields', 'Settings']);
    await expect(settings('gyre').locator('dt')).toHaveText(['expire.after', 'expire.when', 'forget.after', 'forget.only_if_linked', 'forget.drop_embedding', 'limits.summary', 'limits.fields.hue', 'embed']);
    await expect(settings('gyre')).toContainText(/expire\.after\s*7 days/);
    await expect(settings('gyre')).toContainText('mood is frumious or gone, and slithy is yes');
    await expect(settings('gyre')).toContainText('warns above 100 characters, refuses above 200 characters');
    await expect(settings('gyre')).toContainText('Never embedded');
    // By keyboard to a type that is embedded, and to one without settings.
    await type('outgrabe').getByRole('button', { name: 'outgrabe' }).focus();
    await page.keyboard.press('Enter');
    await expect(settings('outgrabe').locator('dt')).toHaveText(['forget.drop_embedding']);
    await expect(settings('outgrabe')).toContainText('Records are embedded. When one is forgotten, its embedding is dropped');
    await expect(settings('outgrabe')).not.toContainText('Never embedded');
    await type('rath').getByRole('button', { name: 'rath' }).click();
    await expect(type('rath').getByRole('heading', { level: 4 })).toHaveText(['Fields']);
    await expect(page.getByRole('main').getByRole('button', { name: /apply|preview|save|edit|restore/i })).toHaveCount(0);
    await noSideways(page);
  }
  expect([...asked].filter((name) => !['activity', 'catalog', 'embeddings.status', 'overview', 'server.status', 'stats'].includes(name))).toEqual([]);
  await page.getByRole('searchbox', { name: 'Find a definition' }).fill('only_if_linked');
  await expect(page.locator('li[id^="brillig/"]')).toHaveCount(1);
});
