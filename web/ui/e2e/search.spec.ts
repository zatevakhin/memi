import type { Page } from '@playwright/test';
import { expect, kept, localStatus, open, panel, pick, test } from './fixture';

const rows = (page: Page) => page.locator('main .rows .line > a');
const ids = (page: Page) => rows(page).evaluateAll((links) => links.map((link) => new URLSearchParams(link.getAttribute('href')!.split('?')[1]).get('record')));
const effective = (page: Page) => page.getByRole('list', { name: 'Filters in effect' }).getByRole('listitem');
async function ask(page: Page, text: string) {
  await page.getByRole('searchbox', { name: 'Search records' }).fill(text);
  await page.keyboard.press('Enter');
}

test('Partial semantic coverage is not a words-only search', async ({ page, memi }) => {
  await memi.write({ text: 'Keep the paper lanterns dry.' });
  await memi.run('wait', '--pending');
  await page.route('**/ui/api/{search,context}', async (route) => {
    const response = await route.fetch();
    const json = await response.json();
    json.degraded = [{ signal: 'semantic', reason: 'reembedding' }];
    await route.fulfill({ response, json });
  });
  await open(page, memi, 'search');
  await ask(page, 'lanterns');
  await expect(page.getByText('Search by meaning may be incomplete')).toBeVisible();
  await expect(page.getByText(/Searched by words only/)).toHaveCount(0);
  await open(page, memi, 'context');
  const task = page.getByRole('textbox', { name: 'Task' });
  await task.fill('lanterns');
  await task.press('Enter');
  await expect(page.getByText('Search by meaning may be incomplete')).toBeVisible();
  await expect(page.getByText(/Searched by words only/)).toHaveCount(0);
});

test('Temporary unavailability in Search is not off', async ({ page, memi }) => {
  await memi.configure('');
  await memi.write({ text: 'Keep the paper lanterns dry.' });
  await localStatus(page, () => ({ model_state: 'loading', pending: 1 }));
  await page.route('**/ui/api/search', async (route) => {
    const response = await route.fetch();
    const json = await response.json();
    json.degraded = [{ signal: 'semantic', reason: 'model_loading', message: 'the local embedding model is loading' }];
    await route.fulfill({ response, json });
  });
  await open(page, memi, 'search');
  await ask(page, 'lanterns');
  await expect(rows(page)).toHaveCount(1);
  await expect(page.getByText(/Searched by words only, not by meaning.*local embedding model is loading/)).toBeVisible();
  await expect(page.getByRole('navigation', { name: 'Pages' }).getByRole('link', { name: 'Map' })).toBeVisible();
});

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
  page.on('request', (request) => { if (request.url().endsWith('/ui/api/search')) asked.push(JSON.stringify(request.postDataJSON().scopes)); });
  await ask(page, 'kiln');
  await expect(rows(page)).toHaveCount(4);
  await page.getByRole('button', { name: 'Scopes All' }).click();
  const picker = page.getByRole('dialog', { name: 'Scopes' });
  await picker.getByRole('checkbox', { name: 'lone' }).uncheck();
  await expect(rows(page)).toHaveCount(3);
  expect(asked.at(-1)).toBe('["fleet:*","global"]');
  await picker.getByRole('button', { name: 'Scopes in fleet:' }).click();
  await picker.getByRole('checkbox', { name: 'fleet:b' }).uncheck();
  await expect(rows(page)).toHaveCount(2);
  expect(asked.at(-1)).toBe('["fleet:a","global"]');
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
