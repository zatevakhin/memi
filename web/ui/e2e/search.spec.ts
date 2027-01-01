import { readFile } from 'node:fs/promises';
import { dirname, join } from 'node:path';
import type { Page } from '@playwright/test';
import { expect, kept, noSideways, open, panel, pick, test, visiblePrivacyLabel, type Memi } from './fixture';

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

const only = async (page: Page, state: string) => {
  await page.getByRole('combobox', { name: /^State: / }).click();
  await page.getByRole('option', { name: state }).click();
};
/** The live stream of the page has noticed that the server is gone, so that it reads everything again afterwards. */
const lost = (page: Page, privacy: string) => page.waitForEvent('requestfailed', (request) => request.url().includes(`/ui/api/activity?privacy=${privacy}`) && request.failure()?.errorText === 'net::ERR_CONNECTION_REFUSED');
const fact = (page: Page, name: string) => panel(page).locator('dt', { hasText: new RegExp(`^${name}$`) }).locator('xpath=following-sibling::dd[1]');

/** Types that end within the test. `tulgey` drops its embedding, `manxome` never has one. */
const passing = `
name = "wood"
description = "Things that pass"
[types.tulgey]
kind = "note"
behavior = "record"
description = "Goes once something lasting points to it"
fields.what = { type = "string", required = true }
expire.after = "1s"
forget = { after = "1s", only_if_linked = true, drop_embedding = true }
[types.uffish]
kind = "note"
behavior = "record"
description = "Stays a while"
fields.what = { type = "string", required = true }
expire.after = "1s"
forget.after = "30d"
[types.manxome]
kind = "note"
behavior = "record"
description = "Found by words only"
embed = false
limits.summary = { warn_above = 30 }
`;
async function wood(memi: Memi, ...scopes: string[]) {
  await memi.define(passing);
  for (const scope of ['home', ...scopes]) await memi.run('package', 'bind', 'wood', scope);
}
const link = (memi: Memi, from: string, to: string) => memi.run('link', 'add', from, to, '--relation', 'elaborates');

test('An expired record says what it waits for and who set its end', async ({ page, memi }) => {
  await wood(memi, 'drawer');
  const kiln = await memi.write({ type: 'tulgey', fields: { what: 'The kiln is booked' } });
  await memi.write({ type: 'uffish', fields: { what: 'The oven is booked' }, ttl: '1s', pinned: true });
  await memi.write({ type: 'uffish', fields: { what: 'The mixer is booked' } });
  await memi.write({ text: 'The loft is booked', ttl: '1s' });
  await memi.write({ type: 'uffish', fields: { what: 'The crane is booked' }, authority: 'external', authority_locator: 'issue://invented/1', references: [{ locator: 'issue://invented/1' }] });
  await memi.write({ type: 'tulgey', fields: { what: 'The cellar is booked' }, scope: 'drawer' });
  // Something lasting points to it, but from a scope its readers may not see: it does not count and is not told.
  await link(memi, await memi.write({ text: 'The secret plan', scope: 'drawer' }), kiln);
  await memi.run('maintenance', 'describe-scope', 'drawer', '--privacy', 'private');
  await page.waitForTimeout(2200);
  await memi.cleanUp();
  await open(page, memi, 'search');
  await only(page, 'Expired');
  const row = (text: string) => rows(page).filter({ hasText: text });
  await expect(rows(page)).toHaveCount(5);
  await expect(row('crane')).toContainText(/expired\s*managed outside memi/);
  await expect(row('kiln')).toContainText(/expired\s*waiting for a lasting link/);
  await expect(row('oven')).toContainText(/expired\s*kept by its pin/);
  await expect(row('mixer')).toContainText(/expired\s*waiting to be forgotten/);
  await expect(row('loft')).not.toContainText(/waiting|kept/);
  // On a phone the reason does not push out what the record is.
  await page.setViewportSize({ width: 390, height: 844 });
  for (const sub of await rows(page).locator('.sub').all()) expect(await sub.evaluate((sub) => [sub.scrollWidth - sub.clientWidth, sub.scrollHeight - sub.clientHeight].every((over) => over <= 0))).toBe(true);
  await noSideways(page);
  await page.setViewportSize({ width: 1440, height: 900 });
  // The reader's level decides, and the notice counts scopes, not records.
  await expect(page.getByText('cellar')).toHaveCount(0);
  await expect(page.getByRole('button', { name: /^1 private scope not searched/ })).toHaveCount(1);

  await row('kiln').focus();
  await page.keyboard.press('Enter');
  await expect(fact(page, 'Expires')).toHaveText(/\d.*, set by its type$/);
  await expect(fact(page, 'Forgetting')).toHaveText(/^Waiting for a lasting link/);
  await expect(panel(page)).not.toContainText(/secret|elaborates|private|drawer/i);
  await expect(panel(page).getByRole('heading', { name: 'Restore it with' })).toHaveCount(0);
  await page.keyboard.press('Escape');
  await expect(row('kiln')).toBeFocused();
  await row('mixer').click();
  await expect(fact(page, 'Forgetting')).toHaveText('Waiting: its type forgets 30 days after expiry at the earliest');
  await page.keyboard.press('Escape');
  await row('crane').click();
  await expect(fact(page, 'Forgetting')).toHaveText('Kept: it is managed outside memi');
  await page.keyboard.press('Escape');
  await row('loft').click();
  await expect(fact(page, 'Expires')).toHaveText(/, set manually$/);
  await expect(fact(page, 'Forgetting')).toHaveCount(0);

  // Who asks for the private scope sees its records and links, and is told of no omission.
  await page.keyboard.press('Escape');
  await page.getByRole('button', { name: /^1 private scope not searched/ }).click();
  await expect(rows(page)).toHaveCount(6);
  await expect(row('cellar')).toContainText('expired');
  await expect(page.getByText(/not searched/)).toHaveCount(0);
  await row('kiln').click();
  await expect(panel(page).getByRole('link', { name: /The secret plan/ })).toBeVisible();
  await page.getByRole('button', { name: 'Privacy', exact: true }).click();
  const level = page.getByRole('checkbox', { name: 'Show private' });
  await level.focus();
  // While the server does not answer, nothing of the earlier answer stands in for it.
  await memi.server('stop');
  const gone = lost(page, 'normal');
  await page.keyboard.press('Space');
  await gone;
  await expect(level).not.toBeChecked();
  await expect(page.getByText(/The secret plan|The cellar is booked/)).toHaveCount(0);
  await expect(page.getByText(/waiting for a lasting link/i)).toHaveCount(0);
  await memi.server('start');
  await page.keyboard.press('Escape');
  await expect(fact(page, 'Forgetting')).toHaveText('Waiting for a lasting link: a live record without an end has to point to it', { timeout: 15_000 });
  await expect(page.getByText(/The secret plan|The cellar is booked/)).toHaveCount(0);
  await expect(row('kiln')).toContainText('waiting for a lasting link');
  await page.keyboard.press('Escape');

  // A lasting record that its readers may see is what it waited for.
  await link(memi, await memi.write({ text: 'The kiln has a calendar' }), kiln);
  await memi.cleanUp();
  await page.goto('about:blank');
  await open(page, memi, 'search/state/forgotten');
  await expect(rows(page)).toHaveText([/The kiln is booked\s*forgotten by its type/]);
});

test('A forgotten record opens with the way to restore it', async ({ page, memi }) => {
  await wood(memi);
  const by = await memi.write({ type: 'tulgey', fields: { what: 'The shed key hangs inside' } });
  await link(memi, await memi.write({ text: 'The well is dry' }), by);
  const own = await memi.write({ text: 'The gate sticks when it rains' });
  await memi.write({ text: 'The safe is open', scope: 'drawer' }).then((id) => memi.run('maintenance', 'forget', id));
  await memi.run('maintenance', 'describe-scope', 'drawer', '--privacy', 'confidential');
  await memi.run('wait', '--pending');
  await memi.run('maintenance', 'forget', own, '--reason', 'wrong gate');
  await page.waitForTimeout(2200);
  await memi.cleanUp();
  const asked: Record<string, unknown>[] = [];
  page.on('request', (request) => { if (request.url().includes('/ui/api/') && request.method() === 'POST' && request.postData()?.includes('include_forgotten')) asked.push({ path: new URL(request.url()).pathname, ...request.postDataJSON() }); });

  await open(page, memi, 'search');
  await expect(rows(page)).toHaveText([/The well is dry/]);
  await only(page, 'Forgotten');
  await expect(rows(page)).toHaveCount(2);
  await expect(rows(page).filter({ hasText: 'shed' })).toContainText('forgotten by its type');
  await expect(rows(page).filter({ hasText: 'gate' })).toContainText('forgotten manually');
  await ask(page, 'gate');
  await expect(rows(page)).toHaveText([/The gate sticks/]);
  // No list asked for forgotten records in this way.
  expect(asked).toEqual([]);

  await rows(page).first().click();
  await expect(panel(page).getByRole('heading', { name: 'The gate sticks when it rains' })).toBeVisible();
  expect(asked).toEqual([{ path: '/ui/api/get', ids: [own], include_forgotten: true, privacy: 'normal' }]);
  await expect(panel(page)).toContainText('forgotten manually: wrong gate');
  await expect(fact(page, 'Forgotten')).toHaveText(/\d.*, manually$/);
  await expect(fact(page, 'Embedding')).toHaveText('Still stored');
  await expect(panel(page).getByText(`memi maintenance restore ${own}`, { exact: true })).toBeVisible();
  await expect(panel(page).getByRole('link', { name: 'Show in Graph' })).toHaveCount(0);

  await open(page, memi, `search/state/forgotten?record=${by}`);
  await expect(panel(page)).not.toContainText('type_cleanup');
  await expect(fact(page, 'Forgotten')).toHaveText(/, by its type$/);
  await expect(fact(page, 'Embedding')).toHaveText(/^Not stored: its type drops it/);
  await page.setViewportSize({ width: 390, height: 844 });
  const command = panel(page).getByText(`memi maintenance restore ${by}`, { exact: true });
  await expect(command).toBeVisible();
  await expect(panel(page).getByRole('button', { name: 'Copy the command' })).toBeVisible();
  await noSideways(page);

  // The command does what the panel says, and the open panel follows: words find the record before its meaning does.
  await page.setViewportSize({ width: 1440, height: 900 });
  await memi.embedder('hold');
  await memi.run(...(await command.innerText()).split(' ').slice(1));
  await expect(fact(page, 'Embedding')).toHaveText(/^Waiting to be made/);
  await expect(fact(page, 'Expires')).toHaveText('Never, set manually');
  await expect(panel(page).getByRole('link', { name: 'Show in Graph' })).toBeVisible();
  await expect(panel(page).getByRole('heading', { name: 'Restore it with' })).toHaveCount(0);
  await memi.embedder('up');
  // Nothing announces the embedding, and the panel still learns of it.
  await expect(fact(page, 'Embedding')).toHaveCount(0, { timeout: 15_000 });
});

test('A restored record is found by words until its embedding is there', async ({ page, memi }) => {
  await wood(memi);
  const back = await memi.write({ type: 'tulgey', fields: { what: 'The lantern was restored' } });
  await memi.run('wait', '--pending');
  await memi.run('maintenance', 'forget', back);
  await memi.embedder('hold');
  await memi.run('maintenance', 'restore', back);
  await open(page, memi, 'search');
  await ask(page, 'lantern');
  await expect(rows(page)).toHaveText([/The lantern was restored/]);
  await memi.embedder('up');
  await memi.run('wait', '--pending');
  await ask(page, 'lantern restored');
  await page.getByRole('button', { name: 'Why here' }).click();
  await expect(page.getByText(/% alike/).first()).toBeVisible();
});

test('A type without embeddings is explained once, and its short summaries stay short', async ({ page, memi }) => {
  await wood(memi);
  await memi.write({ type: 'manxome', text: 'The lantern is lit' });
  await memi.write({ type: 'manxome', text: 'The lantern in the porch is out and needs a new wick' });
  await memi.write({ text: 'The lantern was cleaned' });
  await memi.run('wait', '--pending');
  const said = page.getByText('Searched by words only: records of this type are not embedded');
  await open(page, memi, 'search');
  await ask(page, 'lantern');
  await expect(rows(page)).toHaveCount(3);
  await expect(said).toHaveCount(0);
  await expect(rows(page).filter({ hasText: 'porch' }).locator('.title')).toHaveText('The lantern in the porch is o\u2026');

  await open(page, memi, 'search/type/manxome');
  await ask(page, 'lantern');
  await expect(rows(page)).toHaveCount(2);
  await expect(said).toHaveCount(1);
  await memi.embedder('down');
  await ask(page, 'lantern lit');
  await expect(page.getByRole('heading', { name: '2 matches' })).toBeVisible();
  await expect(page.getByText(/^Searched by words only/)).toHaveCount(1);
  await page.getByRole('button', { name: 'Why here' }).first().click();
  await expect(page.getByText('Not compared: its type is not embedded').first()).toBeVisible();
  await rows(page).first().click();
  await expect(fact(page, 'Embedding')).toHaveText(/^None: its type is not embedded/);
  await expect(panel(page)).not.toContainText('Failed');
});

test('Evidence that ended by its type is no finding, evidence that ended otherwise is', async ({ page, memi }) => {
  await wood(memi);
  const conclude = (source: string, summary: string) => memi.run<{ memory: { id: string } }>('maintenance', 'consolidate', '--source', source, '--summary', summary, '--insight', 'It follows', '--scope', 'home').then(({ memory }) => memory.id);
  const passed = await memi.write({ type: 'tulgey', fields: { what: 'The ferry left at nine' } });
  const ended = await memi.write({ text: 'The bus left at ten', ttl: '1s' });
  // The conclusion is the lasting record that lets its source go.
  const sound = await conclude(passed, 'The ferry leaves at nine');
  await conclude(ended, 'The bus leaves at ten');
  await page.waitForTimeout(2200);
  await memi.cleanUp();
  await open(page, memi, 'search/check/evidence');
  await expect(rows(page)).toHaveText([/The bus leaves at ten/]);
  await open(page, memi, `search?record=${sound}`);
  await expect(panel(page).getByRole('heading', { name: 'The ferry leaves at nine' })).toBeVisible();
  await expect(panel(page)).not.toContainText(/Its evidence has changed|Unavailable/);
  // The list names it without its text, which only its own panel shows.
  await expect(panel(page)).not.toContainText('left at nine');
  await panel(page).getByRole('link', { name: /^Forgotten record/ }).click();
  await expect(panel(page).getByRole('heading', { name: 'The ferry left at nine' })).toBeVisible();
  await expect(panel(page)).toContainText(`memi maintenance restore ${passed}`);
});

test('A link that is too private is explained only to who may see all of it', async ({ page, memi }) => {
  await wood(memi, 'origin', 'links');
  const kiln = await memi.write({ type: 'tulgey', fields: { what: 'The kiln is booked' } });
  await memi.write({ type: 'tulgey', fields: { what: 'The oven is booked' } });
  const plan = await memi.write({ text: 'The secret plan', scope: 'origin' });
  await memi.write({ text: 'Another matter', scope: 'links' });
  await link(memi, plan, kiln);
  await memi.linkScope(plan, kiln, 'links');
  await memi.run('maintenance', 'describe-scope', 'origin', '--privacy', 'private');
  await memi.run('maintenance', 'describe-scope', 'links', '--privacy', 'confidential');
  await page.waitForTimeout(2200);
  await memi.cleanUp();

  const said = 'Waiting for a lasting link: an existing link is more private than this record.';
  const generic = 'Waiting for a lasting link: a live record without an end has to point to it';
  const row = (text: string) => rows(page).filter({ hasText: text });
  const told: string[] = [];
  page.on('response', async (response) => { if (response.url().includes('/ui/api/') && !response.url().includes('/activity') && (await response.text().catch(() => '')).includes('forget_wait_detail')) told.push(response.request().postDataJSON().privacy); });
  const level = async (name: 'private' | 'confidential', on: boolean) => {
    await page.getByRole('button', { name: 'Privacy', exact: true }).click();
    await page.getByRole('checkbox', { name: `Show ${name}` }).setChecked(on);
    await page.keyboard.press('Escape');
  };
  /** The row, and the panel of the same record, which stays open. */
  const both = async (explained: boolean) => {
    await expect(row('kiln')).toContainText(explained ? said : /waiting for a lasting link/);
    await expect(fact(page, 'Forgetting')).toHaveText(explained ? said : generic);
    await expect(page.getByText(said)).toHaveCount(explained ? 2 : 0);
  };
  const start = async () => { await page.goto('about:blank'); await open(page, memi, `search/state/expired?record=${kiln}`); await both(false); };

  // At the ordinary level nothing hints at it, and the notice counts scopes only.
  await start();
  await expect(rows(page)).toHaveCount(2);
  await expect(page.getByText(/secret|origin|links/)).toHaveCount(0);
  await expect(page.getByRole('button', { name: '1 private scope and 1 confidential scope not searched. Show them' })).toHaveCount(1);
  // The origin alone is not enough: the link is in a scope that is more private still.
  await level('private', true);
  await expect(page.getByRole('button', { name: /^1 confidential scope not searched/ })).toHaveCount(1);
  await both(false);
  expect(told).toEqual([]);
  await level('confidential', true);
  await both(true);
  expect(new Set(told)).toEqual(new Set(['confidential']));
  // The other record waits as well, and no link is there to explain it.
  await expect(row('oven')).toContainText(/waiting for a lasting link/);
  await page.setViewportSize({ width: 390, height: 844 });
  await expect(fact(page, 'Forgetting')).toBeVisible();
  await noSideways(page);
  await page.setViewportSize({ width: 1440, height: 900 });
  // Lowered with the panel open: it goes at once, also while no answer comes, and does not return.
  await page.getByRole('button', { name: 'Privacy', exact: true }).click();
  const shown = page.getByRole('checkbox', { name: 'Show confidential' });
  await shown.focus();
  await memi.server('stop');
  const gone = lost(page, 'private');
  await page.keyboard.press('Space');
  await gone;
  await expect(shown).not.toBeChecked();
  await expect(page.getByText(said)).toHaveCount(0);
  await memi.server('start');
  await page.keyboard.press('Escape');
  await expect(fact(page, 'Forgetting')).toHaveText(generic, { timeout: 15_000 });
  await both(false);

  // With either scope left out of the list, its row tells nothing.
  await level('confidential', true);
  await both(true);
  await page.keyboard.press('Escape');
  for (const scope of ['origin', 'links']) {
    await page.getByRole('button', { name: /^Scopes/ }).click();
    const box = page.getByRole('dialog', { name: 'Scopes' }).getByRole('checkbox', { name: new RegExp(`^${scope}`) });
    await box.uncheck();
    await expect(row('kiln')).toContainText(/waiting for a lasting link/);
    await expect(page.getByText(said)).toHaveCount(0);
    await box.check();
    await expect(row('kiln')).toContainText(said);
    await page.keyboard.press('Escape');
  }
  // A server that does not allow either of them tells nothing at any level.
  for (const scope of ['origin', 'links']) {
    await memi.allow('home', scope);
    await start();
    told.length = 0;
    await level(scope === 'origin' ? 'private' : 'confidential', true);
    await expect(page.getByText(/not searched/)).toHaveCount(0);
    await both(false);
    expect(told).toEqual([]);
  }
});

test('A search still answers what is chosen after the privacy level changed', async ({ page, memi }) => {
  await memi.write({ text: 'At home' });
  await memi.write({ text: 'In the workshop', scope: 'workshop' });
  await memi.write({ text: 'In the drawer', scope: 'drawer' });
  await memi.run('maintenance', 'describe-scope', 'drawer', '--privacy', 'private');
  await open(page, memi, 'search');
  await page.getByRole('button', { name: /^1 private scope not searched/ }).click();
  await expect(rows(page)).toHaveCount(3);
  await page.getByRole('button', { name: /^Scopes/ }).click();
  const box = (name: RegExp) => page.getByRole('dialog', { name: 'Scopes' }).getByRole('checkbox', { name });
  await box(/^drawer/).uncheck();
  await expect(rows(page)).toHaveCount(2);
  await box(/^workshop/).uncheck();
  await expect(rows(page)).toHaveText([/At home/]);
});

const SAID = 'Waiting for a lasting link: an existing link is more private than this record.';
const GENERIC = 'Waiting for a lasting link: a live record without an end has to point to it';
/** What the server told of one record, in the reads that can say why it waits. */
function answers(page: Page, id: string) {
  const all: { operation: string; asked: { scopes?: string[]; exclude_scopes?: string[] }; told: boolean }[] = [];
  page.on('response', async (response) => {
    const operation = response.url().split('/ui/api/')[1];
    if (!['get', 'graph', 'records'].includes(operation)) return;
    const { memories, items } = await response.json().catch(() => ({}));
    const record = (memories ?? items ?? []).find((one: { id: string }) => one.id === id);
    if (record) all.push({ operation, asked: response.request().postDataJSON(), told: 'forget_wait_detail' in record });
  });
  return all;
}
/** A link of its own scope, from a private origin, to a record of the open scope. */
async function tooPrivate(memi: Memi, target: string) {
  const plan = await memi.write({ text: 'The secret plan', scope: 'origin' });
  await memi.write({ text: 'Another matter', scope: 'links' });
  await link(memi, plan, target);
  await memi.linkScope(plan, target, 'links');
  await memi.run('maintenance', 'describe-scope', 'origin', '--privacy', 'private');
  await memi.run('maintenance', 'describe-scope', 'links', '--privacy', 'confidential');
}
async function choose(page: Page, scope: string, on: boolean) {
  await page.getByRole('button', { name: /^Scopes/ }).click();
  await page.getByRole('dialog', { name: 'Scopes' }).getByRole('checkbox', { name: new RegExp(`^${scope}`) }).setChecked(on);
  await page.keyboard.press('Escape');
}
async function showConfidential(page: Page, on: boolean) {
  await page.getByRole('button', { name: 'Privacy', exact: true }).click();
  await page.getByRole('checkbox', { name: 'Show confidential' }).setChecked(on);
  await page.keyboard.press('Escape');
}

test('The open record keeps to the scopes chosen in Search', async ({ page, memi }) => {
  test.setTimeout(120_000);
  await wood(memi, 'origin', 'links', 'workshop');
  const kiln = await memi.write({ type: 'tulgey', fields: { what: 'The kiln is booked' } });
  const bench = await memi.write({ type: 'tulgey', fields: { what: 'The bench is booked' }, scope: 'workshop' });
  await memi.write({ text: 'The broom is new', scope: 'workshop' });
  await tooPrivate(memi, kiln);
  await page.waitForTimeout(2200);
  await memi.cleanUp();
  // Wide enough for the scopes beside the open panel.
  await page.setViewportSize({ width: 2200, height: 900 });
  const all = answers(page, kiln);
  const row = rows(page).filter({ hasText: 'kiln' });
  const both = async (told: boolean) => {
    await expect(row).toContainText(told ? SAID : /waiting for a lasting link/);
    await expect(fact(page, 'Forgetting')).toHaveText(told ? SAID : GENERIC);
    await expect(page.getByText(SAID)).toHaveCount(told ? 2 : 0);
    await expect(panel(page).getByRole('link', { name: /The secret plan/ })).toHaveCount(told ? 1 : 0);
  };
  /** Nothing since the last look told it, and the panel did ask. */
  const silent = (scope: string) => {
    expect(all.filter(({ told }) => told)).toEqual([]);
    const asked = all.filter(({ operation }) => operation === 'get');
    expect(asked.length).toBeGreaterThan(0);
    for (const one of asked) expect(one.asked).toMatchObject({ scopes: ['*'], exclude_scopes: [scope] });
  };
  await open(page, memi, 'search/state/expired');
  await showConfidential(page, true);
  await row.click();
  await both(true);

  for (const scope of ['origin', 'links']) {
    all.length = 0;
    await choose(page, scope, false);
    await both(false);
    // Closed and opened again, by the row and by Back and Forward.
    await page.keyboard.press('Escape');
    await expect(panel(page)).toHaveCount(0);
    await row.click();
    await both(false);
    await page.goBack();
    await expect(panel(page)).toHaveCount(0);
    await page.goBack();
    await both(false);
    await page.goForward();
    await expect(panel(page)).toHaveCount(0);
    await page.goForward();
    await both(false);
    // Read again because something changed.
    const before = all.filter(({ operation }) => operation === 'get').length;
    await memi.run('maintenance', 'describe-scope', 'workshop', '--description', `Without ${scope}`);
    await expect.poll(() => all.filter(({ operation }) => operation === 'get').length, { timeout: 15_000 }).toBeGreaterThan(before);
    await both(false);
    silent(scope);
    await choose(page, scope, true);
    await both(true);
  }

  // While no answer comes, nothing of the earlier one stands in for it.
  await memi.server('stop');
  await choose(page, 'origin', false);
  await expect(page.getByText(SAID)).toHaveCount(0);
  await expect(page.getByText('The secret plan')).toHaveCount(0);
  all.length = 0;
  await memi.server('start');
  await expect(fact(page, 'Forgetting')).toHaveText(GENERIC, { timeout: 15_000 });
  await both(false);
  silent('origin');
  // A lower level and back: the choice of scopes still holds, until both are in again.
  await showConfidential(page, false);
  await both(false);
  await showConfidential(page, true);
  await both(false);
  silent('origin');
  await choose(page, 'origin', true);
  await both(true);

  // Loaded again, the page covers all scopes, as its picker says.
  await page.reload();
  await both(true);
  // An address that names the scope keeps to it, also when it is loaded again or returned to.
  await page.evaluate((id) => { location.hash = `#/search/scope/home?record=${id}`; }, kiln);
  await expect(fact(page, 'Forgetting')).toHaveText(GENERIC);
  all.length = 0;
  await page.reload();
  await expect(fact(page, 'Forgetting')).toHaveText(GENERIC);
  await only(page, 'Expired');
  await both(false);
  await choose(page, 'workshop', true);
  await expect(panel(page)).toHaveCount(0);
  await page.goBack();
  await both(false);
  expect(all.length).toBeGreaterThan(1);
  expect(all.filter(({ told }) => told)).toEqual([]);

  // A known ID still opens beside a search of another scope; one in a scope that was left out does not.
  await page.evaluate((id) => { location.hash = `#/search/scope/home?record=${id}`; }, bench);
  await expect(panel(page).getByRole('heading', { name: 'The bench is booked' })).toBeVisible();
  await page.evaluate((id) => { location.hash = `#/search/state/expired?record=${id}`; }, bench);
  await expect(panel(page).getByRole('heading', { name: 'The bench is booked' })).toBeVisible();
  await choose(page, 'workshop', false);
  await expect(panel(page)).toContainText('This record is in a scope that the search leaves out.');
  await expect(panel(page)).not.toContainText('bench');
});

test('A record without its embedding is explained by the scopes that are named', async ({ page, memi }) => {
  const { store } = await memi.run<{ store: { path: string } }>('server', 'status');
  const config = await readFile(join(dirname(store.path), 'config.toml'), 'utf8');
  await memi.configure(`${config}\nmax_attempts = 1\n`);
  await memi.define(passing.replace('expire.after = "1s"\nforget = { after = "1s", only', 'expire.after = "4s"\nforget = { after = "1s", only'));
  await memi.run('package', 'bind', 'wood', 'home');
  await memi.embedder('down');
  const kiln = await memi.write({ type: 'tulgey', fields: { what: 'The kiln is booked' } });
  await tooPrivate(memi, kiln);
  await expect.poll(async () => (await (await page.request.post(`${memi.url}/ui/api/failed`, { data: { privacy: 'normal' } })).json()).ids).toEqual([kiln]);
  await page.waitForTimeout(5200);
  await memi.cleanUp();
  await page.setViewportSize({ width: 2200, height: 900 });
  const all = answers(page, kiln);
  const row = rows(page).filter({ hasText: 'kiln' });
  const both = async (told: boolean) => {
    await expect(row).toContainText(told ? SAID : /waiting for a lasting link/);
    await expect(fact(page, 'Forgetting')).toHaveText(told ? SAID : GENERIC);
    await expect(page.getByText(SAID)).toHaveCount(told ? 2 : 0);
  };
  await open(page, memi, 'search/check/embedding');
  await row.click();
  await both(false);
  // To name both scopes is not to raise the level.
  for (const scope of ['origin', 'links']) await choose(page, scope, true);
  await expect(rows(page)).toHaveCount(3);
  await both(false);
  expect(all.filter(({ told }) => told)).toEqual([]);
  await showConfidential(page, true);
  await both(true);
  for (const scope of ['origin', 'links']) {
    await choose(page, scope, false);
    await expect(rows(page)).toHaveCount(2);
    all.length = 0;
    await both(false);
    await page.keyboard.press('Escape');
    await row.click();
    await both(false);
    expect(all.length).toBeGreaterThan(0);
    expect(all.filter(({ told }) => told)).toEqual([]);
    await choose(page, scope, true);
    await both(true);
  }
});
