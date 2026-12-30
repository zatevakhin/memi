import { readFile } from 'node:fs/promises';
import { dirname, join } from 'node:path';
import type { Page } from '@playwright/test';
import { expect, kept, noSideways, open, panel, pick, test, visiblePrivacyLabel } from './fixture';

const rows = (page: Page) => page.locator('main .rows .line > a');
const ids = (page: Page) => rows(page).evaluateAll((links) => links.map((link) => new URLSearchParams(link.getAttribute('href')!.split('?')[1]).get('record')));
const effective = (page: Page) => page.getByRole('list', { name: 'Filters in effect' }).getByRole('listitem');
async function ask(page: Page, text: string) {
  await page.getByRole('searchbox', { name: 'Search records' }).fill(text);
  await page.keyboard.press('Enter');
}

test('Filters come from the catalog', async ({ page, memi }) => {
  await memi.install('home');
  for (let n = 0; n < 60; n++) await memi.write({ type: 'tove', fields: { gyre: `vorpal:v${n}`, mimsy: n % 3 ? 'borogove' : 'bandersnatch', wabe: n } });
  for (let n = 1; n < 6; n++) await memi.write({ type: 'blicket', fields: { chortle: `vorpal:v${n % 2}`, brillig: `2030-01-0${n}` } });
  await open(page, memi, 'search');
  await expect(page.getByRole('heading', { name: '65 records' })).toBeVisible();

  // An enum: its values are offered, and the rows are those of `query`, page after page.
  await page.getByRole('button', { name: 'tove 60' }).click();
  await expect(page).toHaveURL(/#\/search\/type\/tove$/);
  await page.getByRole('button', { name: 'mimsy' }).click();
  await expect(page.getByRole('checkbox', { name: /borogove|bandersnatch/ })).toHaveCount(2);
  await page.getByRole('checkbox', { name: 'borogove' }).check();
  await expect(page.getByRole('heading', { name: '40 records' })).toBeVisible();
  await expect(effective(page)).toHaveText([/Type tove/, /mimsy borogove/]);
  const where = JSON.stringify({ field: 'mimsy', op: 'in', value: ['borogove'] });
  const answer = await memi.run<{ items: { id: string }[] }>('query', '--scope', '*', '--type', 'tove', '--where', where, '--limit', '100');
  await expect(rows(page)).toHaveCount(40);
  expect(await ids(page)).toEqual(answer.items.map((item) => item.id));
  await page.getByRole('checkbox', { name: 'borogove' }).uncheck();
  await expect(rows(page)).toHaveCount(50);
  await page.getByRole('button', { name: 'More', exact: true }).click();
  await expect(rows(page)).toHaveCount(60);
  expect(new Set(await ids(page)).size).toBe(60);

  // An entity by its name and a day; another type takes the fields of this one away.
  await memi.run('entity', 'set', 'vorpal:v1', '--name', 'Snicker Snack');
  await page.getByRole('button', { name: 'All types' }).click();
  await page.getByRole('button', { name: 'blicket 5' }).click();
  await page.getByRole('button', { name: 'chortle' }).click();
  await pick(page, 'chortle', 'snack', /Snicker Snack/);
  await expect(page.getByRole('heading', { name: '3 records' })).toBeVisible();
  await page.getByRole('button', { name: 'brillig' }).click();
  await page.getByLabel('brillig from').fill('2030-01-02');
  await expect(page.getByRole('heading', { name: '2 records' })).toBeVisible();
  await expect(rows(page)).toHaveText([/Snicker Snack.*2030-01-05|2030-01-05/s, /2030-01-03/]);
  await page.getByRole('button', { name: 'Remove chortle Snicker Snack' }).click();
  await expect(page.getByRole('heading', { name: '4 records' })).toBeVisible();
});

test('Why a result ranks here', async ({ page, memi }) => {
  await memi.batch([{ text: 'The kiln needs an hour' }, { text: 'Bread is on the table' }]);
  await memi.run('wait', '--pending');
  await open(page, memi, 'search');
  const answered = page.waitForResponse((response) => response.url().endsWith('/ui/api/search'));
  await ask(page, 'kiln');
  const { results } = await (await answered).json();
  await expect(rows(page).first()).toContainText('The kiln needs an hour');
  const first = page.locator('.rows .line').first();
  await first.getByRole('button', { name: 'Why here' }).click();
  await expect(first).toContainText('Your words are in it, 1st best match');
  await first.getByRole('button', { name: 'Numbers' }).click();
  for (const part of ['keyword', 'semantic', 'importance']) await expect(first).toContainText(results[0].parts[part].toFixed(3));
  await expect(first.locator('.total')).toHaveText(results[0].score.toFixed(3));
  // A signal that has no say in it is not a part of zero.
  await expect(first).toContainText(/Your words name none of its topics or entities\s*none/);
  await expect(first).toContainText(/It is not pinned.*0\.000/s);
});

test('Rows of the last question are not results of the next', async ({ page, memi }) => {
  await memi.batch([{ text: 'The kiln needs an hour' }, { text: 'Bread is on the table' }]);
  await open(page, memi, 'search');
  await expect(rows(page)).toHaveCount(2);
  let answer = () => {};
  await page.route('**/ui/api/search', async (route) => { await new Promise<void>((done) => { answer = done; }); await route.continue(); });
  await ask(page, 'kiln');
  await expect(page.getByRole('heading', { name: 'Searching for “kiln”' })).toBeVisible();
  await expect(page.locator('main .rows')).toHaveAttribute('aria-busy', 'true');
  await expect(page.locator('main .rows mark')).toHaveCount(0);
  answer();
  await expect(page.getByRole('heading', { name: /match/ })).toBeVisible();
  await expect(page.locator('main .rows')).toHaveAttribute('aria-busy', 'false');
  await expect(page.locator('main .rows mark').first()).toHaveText('kiln');
  // The state is chosen like everything else.
  await page.getByRole('combobox', { name: 'State: Live' }).click();
  await page.getByRole('option', { name: 'Superseded' }).click();
  await expect(effective(page)).toHaveText([/superseded/i]);
});

test('A picker takes what is typed, not what was found before', async ({ page, memi }) => {
  await memi.batch([{ text: 'One', entities: ['person:orla'] }, { text: 'Two', entities: ['person:kitchen'] }]);
  await open(page, memi, 'search');
  await page.getByRole('button', { name: 'About: ' }).click();
  await expect(page.getByPlaceholder('Find', { exact: true })).toBeFocused();
  await page.keyboard.type('orla');
  await expect(page.getByRole('option')).toHaveText([/orla/]);
  await page.keyboard.press('ControlOrMeta+a');
  await page.keyboard.type('kitchen');
  await page.keyboard.press('Enter');
  await expect(effective(page)).toHaveText([/About kitchen/]);
  await expect(rows(page)).toHaveText([/Two/]);
});

test('A kind is part of the address', async ({ page, memi }) => {
  await memi.install('home');
  await memi.batch([{ type: 'wug', fields: { whiffle: 'One' } }, { text: 'Two', kind: 'wug' }]);
  await open(page, memi, 'search');
  // A type and a kind may share their name.
  await expect(page.getByRole('button', { name: 'wug 1', exact: true })).toBeVisible();
  await page.getByRole('button', { name: 'wug untyped 1' }).click();
  await expect(page).toHaveURL(/#\/search\/kind\/wug$/);
  await expect(rows(page)).toHaveText([/Two/]);
  await page.reload();
  await expect(effective(page)).toHaveText([/Kind wug/]);
  await expect(rows(page)).toHaveText([/Two/]);
  await page.goBack();
  await expect(page).toHaveURL(/#\/search$/);
  await expect(rows(page)).toHaveCount(2);
});

test('Search without semantic signals', async ({ page, memi }) => {
  await memi.write({ text: 'The kiln needs an hour' });
  await memi.embedder('down');
  const late = await memi.write({ text: 'The kiln is cold' });
  await open(page, memi, 'search');
  await ask(page, 'kiln');
  await expect(rows(page)).toHaveCount(2);
  await expect(page.getByText(/^Searched by words only, not by meaning/)).toBeVisible();
  await page.getByRole('button', { name: 'Why here' }).first().click();
  await expect(page.locator('.rows .line').first()).toContainText(/Meaning\s*Not compared/);
  expect(late).toBeTruthy();
});

test('What the checks found', async ({ page, memi }) => {
  await memi.install('home');
  await memi.write({ type: 'wug', fields: {}, text: 'A promise without a beneficiary' });
  const source = await memi.write({ text: 'A premise' });
  await memi.run('maintenance', 'consolidate', '--source', source, '--summary', 'A conclusion', '--insight', 'It follows from the premise');
  await memi.run('maintenance', 'invalidate', source, '--reason', 'wrong');
  for (const text of ['Said three times over', 'Said three times over!', 'Said: three times over']) await memi.write({ text });
  await memi.run('wait', '--pending');
  await open(page, memi);
  await page.getByRole('link', { name: '1 incomplete record' }).click();
  await expect(rows(page)).toHaveText([/A promise without a beneficiary/]);
  await expect(page.locator('.finding')).toHaveText(/Missing\s*whiffle/);
  await expect(page.getByText(/invalidated/)).toHaveCount(0);
  await open(page, memi);
  await page.getByRole('link', { name: '1 record with changed evidence' }).click();
  await expect(rows(page)).toHaveText([/A conclusion/]);
  await expect(page.locator('.finding')).toHaveText(/A premise\s*invalidated/);
  await open(page, memi, 'search/check/near-duplicates');
  // Each is alike with both others, yet the three stand together once.
  await expect(page.getByRole('heading', { name: '1 group' })).toBeVisible();
  await expect(page.getByRole('group', { name: 'Nearly the same' }).getByRole('link')).toHaveCount(3);
  await expect(page.getByText('100 % alike')).toHaveCount(2);
});

test('Search evidence details keep the original scope selection', async ({ page, memi }) => {
  const source = await memi.write({ text: 'A plum premise' });
  await memi.run('maintenance', 'consolidate', '--source', source, '--summary', 'A plum conclusion', '--insight', 'It follows from the premise');
  await memi.run('maintenance', 'invalidate', source, '--reason', 'wrong');
  await memi.write({ text: 'A spare peach', scope: 'spare' });
  await memi.write({ text: 'A hidden peach', scope: 'drawer' });
  await memi.run('maintenance', 'describe-scope', 'drawer', '--privacy', 'private');
  await open(page, memi, 'search/check/evidence');
  await expect(page.locator('.finding')).toHaveText(/A plum premise/);
  await page.getByRole('button', { name: /^Scopes/ }).click();
  const picker = page.getByRole('dialog', { name: 'Scopes' });
  const included = page.waitForResponse((response) => response.url().endsWith('/ui/api/get') && response.request().postDataJSON().ids?.includes(source));
  await picker.getByRole('checkbox', { name: /^drawer private/ }).check();
  await included;
  const detail = page.waitForRequest((request) => request.url().endsWith('/ui/api/get') && request.postDataJSON().ids?.includes(source));
  await picker.getByRole('checkbox', { name: /^spare/ }).uncheck();
  expect((await detail).postDataJSON()).toEqual({ ids: [source], scopes: ['*', 'drawer'], exclude_scopes: ['spare'], privacy: 'normal' });
  await expect(page.locator('.finding')).toHaveText(/A plum premise/);
});

test('Search near-duplicate details keep the original scope selection', async ({ page, memi }) => {
  const one = await memi.write({ text: 'Three apple tarts' });
  const two = await memi.write({ text: 'Three apple tarts!' });
  await memi.write({ text: 'A spare peach', scope: 'spare' });
  await memi.run('wait', '--pending');
  await open(page, memi, 'search/check/near-duplicates');
  const pair = page.getByRole('group', { name: 'Nearly the same' });
  await expect(pair.getByRole('link')).toHaveCount(2);
  await page.getByRole('button', { name: /^Scopes/ }).click();
  const detail = page.waitForRequest((request) => request.url().endsWith('/ui/api/get') && request.postDataJSON().ids?.includes(one));
  await page.getByRole('dialog', { name: 'Scopes' }).getByRole('checkbox', { name: /^spare/ }).uncheck();
  const body = (await detail).postDataJSON();
  expect(body).toEqual({ ids: expect.arrayContaining([one, two]), scopes: ['*'], exclude_scopes: ['spare'], privacy: 'normal' });
  await expect(pair.getByRole('link')).toHaveCount(2);
});

test('Failed search discovers an exact confidential choice without raising tab privacy', async ({ page, memi }) => {
  const { store } = await memi.run<{ store: { path: string } }>('server', 'status');
  const config = await readFile(join(dirname(store.path), 'config.toml'), 'utf8');
  await memi.configure(`${config}\nmax_attempts = 1\n`);
  await memi.embedder('down');
  const ordinary = await memi.write({ text: 'Failed tart' });
  const confidential = await memi.write({ text: 'Failed pie', scope: 'spare' });
  await memi.run('maintenance', 'describe-scope', 'spare', '--privacy', 'confidential');
  await expect.poll(async () => {
    const response = await page.request.post(`${memi.url}/ui/api/failed`, { data: { privacy: 'confidential' } });
    return (await response.json()).total;
  }).toBe(2);

  await open(page, memi, 'search/check/embedding');
  await expect(rows(page)).toHaveText([/Failed tart/]);
  await expect(page.getByRole('button', { name: /1 confidential scope not searched/ })).toHaveCount(1);
  await page.getByRole('button', { name: /^Scopes/ }).click();
  const picker = page.getByRole('dialog', { name: 'Scopes' });
  const exact = page.waitForResponse('**/ui/api/failed');
  await picker.getByRole('checkbox', { name: /^spare confidential/ }).check();
  const response = await exact;
  expect(response.request().postDataJSON()).toEqual({ scopes: ['*', 'spare'], privacy: 'normal' });
  expect(await response.json()).toEqual({ ids: expect.arrayContaining([ordinary, confidential]), total: 2 });
  await expect(rows(page)).toHaveCount(2);
  await expect(rows(page).filter({ hasText: 'Failed pie' }).locator('.privacy-label')).toHaveText('confidential');

  const narrowed = page.waitForResponse('**/ui/api/failed');
  await picker.getByRole('checkbox', { name: /^home/ }).uncheck();
  const selected = await narrowed;
  await page.keyboard.press('Escape');
  expect(selected.request().postDataJSON()).toEqual({ scopes: ['*', 'spare'], exclude_scopes: ['home'], privacy: 'normal' });
  expect(await selected.json()).toEqual({ ids: [confidential], total: 1 });
  await expect(rows(page)).toHaveText([/Failed pie/]);
  await expect(page.getByRole('button', { name: /not searched/ })).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Privacy', exact: true })).not.toHaveClass(/active/);
});

test('Search near-duplicate pairs label both higher-privacy records', async ({ page, memi }) => {
  await memi.write({ text: 'Three bramble tarts', scope: 'drawer' });
  await memi.write({ text: 'Three bramble tarts!', scope: 'drawer' });
  await memi.run('wait', '--pending');
  await memi.run('maintenance', 'describe-scope', 'drawer', '--privacy', 'confidential');
  await open(page, memi, 'search/check/near-duplicates');
  await expect(page.getByRole('button', { name: /not searched\. Show them/ })).toBeVisible();
  const pairs = page.getByRole('group', { name: 'Nearly the same' });
  await expect(pairs).toHaveCount(0);
  await page.getByRole('button', { name: /^Scopes/ }).click();
  await page.getByRole('dialog', { name: 'Scopes' }).getByRole('checkbox', { name: /^drawer confidential/ }).check();
  await page.keyboard.press('Escape');
  await expect(pairs.locator('.privacy-label')).toHaveText(['confidential', 'confidential']);
  await expect(page.getByRole('button', { name: 'Privacy', exact: true })).not.toHaveClass(/active/);
});

test('Long RecordLine titles leave privacy labels on screen', async ({ page, memi }) => {
  await memi.write({ text: `Bramble ${'meringue '.repeat(24)}`, scope: 'drawer' });
  await memi.run('maintenance', 'describe-scope', 'drawer', '--privacy', 'confidential');
  await open(page, memi, 'search');
  await page.getByRole('button', { name: /not searched\. Show them/ }).click();
  for (const width of [390, 1440]) {
    await page.setViewportSize({ width, height: 900 });
    await visiblePrivacyLabel(rows(page).filter({ hasText: /Bramble/ }), 'confidential');
    await noSideways(page);
  }
});

test('Picker filters and groups scopes', async ({ page, memi }) => {
  for (let n = 0; n < 9; n++) await memi.write({ text: `f${n}`, scope: `fleet:f${n}` });
  for (let n = 0; n < 7; n++) await memi.batch([{ text: `a${n}` }, { text: `b${n}` }], `project:p${n}`);
  const gone = await memi.write({ text: 'gone', scope: 'forgotten' });
  await memi.run('maintenance', 'describe-scope', 'forgotten', '--description', 'Nothing here any more');
  await memi.run('maintenance', 'forget', gone);
  for (const scope of ['old:one', 'done']) await memi.run('maintenance', 'invalidate', await memi.write({ text: scope, scope }), '--reason', 'over');
  await open(page, memi, 'search');
  await page.getByRole('button', { name: 'Scopes All' }).click();
  const picker = page.getByRole('dialog', { name: 'Scopes' });
  await expect(picker.getByRole('checkbox')).toHaveCount(3);
  await expect(picker.getByRole('checkbox', { name: /^fleet: 9 scopes 9$/ })).toBeVisible();
  await expect(picker.getByRole('checkbox', { name: /^project: 7 scopes 14$/ })).toBeVisible();
  await expect(picker.getByText('forgotten')).toHaveCount(0);
  await expect(picker.getByRole('button', { name: '2 without current records' })).toBeVisible();
  await picker.getByRole('searchbox').fill('t:F7');
  await expect(picker.getByRole('checkbox')).toHaveCount(2);
  await expect(picker.getByRole('checkbox', { name: 'fleet:f7' })).toBeVisible();
});

test('A search sends its scopes as a pattern', async ({ page, memi }) => {
  for (const scope of ['fleet:a', 'fleet:b', 'global', 'lone']) await memi.write({ text: `kiln in ${scope}`, scope });
  await open(page, memi, 'search');
  const asked: string[] = [];
  page.on('request', (request) => {
    if (!request.url().endsWith('/ui/api/search')) return;
    const { scopes, exclude_scopes } = request.postDataJSON();
    asked.push(JSON.stringify([scopes, exclude_scopes]));
  });
  await ask(page, 'kiln');
  await expect(rows(page)).toHaveCount(4);
  await page.getByRole('button', { name: 'Scopes All' }).click();
  const picker = page.getByRole('dialog', { name: 'Scopes' });
  await picker.getByRole('checkbox', { name: 'lone' }).uncheck();
  await expect(rows(page)).toHaveCount(3);
  expect(asked.at(-1)).toBe('[["*"],["lone"]]');
  await picker.getByRole('button', { name: 'Scopes in fleet:' }).click();
  await picker.getByRole('checkbox', { name: 'fleet:b' }).uncheck();
  await expect(rows(page)).toHaveCount(2);
  expect(asked.at(-1)).toBe('[["*"],["fleet:b","lone"]]');
});

test('Back and Forward follow what was opened, and private input stays in the page', async ({ page, memi }) => {
  await memi.install('home');
  await memi.write({ type: 'blicket', fields: { chortle: 'vorpal:snicker', brillig: '2030-01-02' }, text: 'Zanzibar by night' });
  await open(page, memi, 'search');
  await ask(page, 'zanzibar');
  await rows(page).first().click();
  await panel(page).getByRole('link', { name: 'snicker' }).first().click();
  await expect(page.getByRole('heading', { name: 'snicker', level: 1 })).toBeVisible();
  await page.getByRole('link', { name: /^Which callooh happened/ }).click();
  // The entity is filled in, and the day is asked for.
  await expect(page.getByRole('button', { name: 'thing: snicker' })).toBeVisible();
  await page.getByLabel('day').fill('2030-01-01');
  await expect(page.getByRole('heading', { name: '1 record' })).toBeVisible();
  await page.getByRole('button', { name: 'Pin to Home' }).click();
  for (const secret of ['anzibar', 'snicker', '2030']) expect((await kept(page)).toLowerCase()).not.toContain(secret);

  await page.goBack();
  await expect(page.getByRole('heading', { name: 'snicker', level: 1 })).toBeVisible();
  await page.goBack();
  await expect(panel(page).getByRole('heading').first()).toBeVisible();
  await expect(page.getByRole('searchbox', { name: 'Search records' })).toHaveValue('zanzibar');
  await expect(rows(page)).toHaveCount(1);
  await page.goBack();
  await expect(panel(page)).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Why here' })).toHaveCount(1);
  for (let n = 0; n < 3; n++) await page.goForward();
  await expect(page.getByRole('button', { name: 'thing: snicker' })).toBeVisible();
  await expect(page.getByRole('heading', { name: '1 record' })).toBeVisible();
});
