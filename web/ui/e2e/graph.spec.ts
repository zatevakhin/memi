import type { Page } from '@playwright/test';
import { expect, open, picture, test, type Memi } from './fixture';

async function fill(memi: Memi) {
  await memi.install('*');
  for (let n = 0; n < 9; n++) await memi.write({ type: 'tove', fields: { gyre: `vorpal:v${n}`, slithy: n % 2 === 0, wabe: n } });
  for (let n = 0; n < 14; n++) await memi.write({ type: 'blicket', fields: { chortle: `vorpal:v${n % 3}`, manxome: `rath_9:R${n % 4}`, tulgey: `blicket:b${n}` } });
  await memi.write({ type: 'wug', fields: { whiffle: 'Alone' }, scope: 'attic', entities: ['vorpal:v0'] });
  await memi.write({ text: 'A plain note', entities: ['person:mirela', 'vorpal:v0'] });
}

/** Boxes of all badges and line names, as painted. */
const boxes = (page: Page) => picture(page).evaluate((svg) => [...svg.querySelectorAll('a .back, .labels rect')].map((node) => { const { left, right, top, bottom } = node.getBoundingClientRect(); return { left, right, top, bottom }; }));
async function noOverlap(page: Page) {
  const all = await boxes(page);
  expect(all.length).toBeGreaterThan(3);
  const hits = all.flatMap((a, n) => all.slice(n + 1).filter((b) => a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom));
  expect(hits).toEqual([]);
}

test('A record that lost its place to another stays expired when the clock is put right', async ({ page, memi }) => {
  await memi.define(`
name = "shop"
description = "Invented"
relations = [{ name = "posted_at", from = ["memory"], to = ["org"], description = "Where it hangs" }]
[types.shift]
kind = "note"
behavior = "current"
description = "Who has the shift"
identity = ["day"]
expire.after = "1h"
[types.shift.fields]
day = { type = "string", required = true }
who = { type = "string", required = true }
`);
  for (const scope of ['home', 'drawer']) await memi.run('package', 'bind', 'shop', scope);
  const shift = async (day: string, who: string, scope = 'home') => {
    const id = await memi.write({ type: 'shift', fields: { day, who }, summary: `${who} on ${day}`, entities: ['org:depot'], scope });
    await memi.run('--scope', scope, 'link', 'add', id, 'org:depot', '--relation', 'posted_at');
    return id;
  };
  const replaced = await shift('monday', 'Ada');
  const kept = await shift('tuesday', 'Cyd');
  const hidden = await shift('monday', 'Eve', 'drawer');
  await memi.run('maintenance', 'describe-scope', 'drawer', '--privacy', 'private');
  await memi.clock('+2h');
  await shift('monday', 'Ben');
  const hiddenSuccessor = await shift('monday', 'Fay', 'drawer');
  await memi.run('wait', '--pending');
  // By the fast clock, Cyd's time is over as well.
  await open(page, memi, 'search/type/shift');
  await expect(page.getByRole('heading', { name: '1 record', exact: true })).toBeVisible();

  await memi.clock(null);
  const answers: string[] = [];
  page.on('response', async (response) => { if (response.url().includes('/ui/api/') && !response.url().includes('activity')) answers.push(await response.text().catch(() => '')); });
  const fresh = async (path: string) => { await page.goto('about:blank'); await open(page, memi, path); };
  const line = (text: string) => page.locator('main .rows .line').filter({ hasText: text });
  await fresh('');
  await expect(page.getByRole('heading', { name: /^Records\s*2$/ })).toBeVisible();
  await expect(page.getByText('1 expired')).toBeVisible();
  await fresh('search/type/shift');
  await expect(page.getByRole('heading', { name: '2 records', exact: true })).toBeVisible();
  await expect(line('Ada')).toHaveCount(0);
  await fresh('search/state/expired');
  await expect(line('Ada')).toContainText('expired');
  await expect(line('Cyd')).toHaveCount(0);
  await fresh('map');
  await expect(page.getByRole('application', { name: 'Map of 2 records' })).toBeVisible();
  await expect(page.getByRole('checkbox', { name: '1 not current' })).toBeVisible();
  await fresh('entity/org:depot');
  await expect(page.getByRole('region', { name: /^Records/ }).getByRole('heading', { level: 2 })).toHaveText('Records 2');
  await expect(page.getByRole('region', { name: /^Relations/ }).getByRole('listitem')).toHaveCount(3);
  await fresh('graph/entity/org:depot');
  const ties = page.getByRole('group', { name: 'What this is connected with' });
  await expect(ties.getByRole('button')).toHaveText(['1 expired']);
  await expect(ties.getByRole('link', { name: /^Cyd on tuesday/ })).toBeVisible();
  await expect(ties.getByRole('link', { name: /^Ada/ })).toHaveCount(0);
  await ties.getByRole('button', { name: '1 expired' }).click();
  await expect(page.getByRole('complementary').getByRole('listitem').filter({ hasText: 'Ada on monday' })).toBeVisible();
  for (const [id, state] of [[replaced, 'expired'], [kept, 'live']]) {
    await fresh(`graph/record/${id}`);
    await expect(page.getByRole('complementary').getByText('expired', { exact: true })).toHaveCount(state === 'expired' ? 1 : 0);
  }
  // Nothing of the private scope came to this page at all.
  expect(answers.length).toBeGreaterThan(10);
  for (const secret of ['Eve', 'Fay', hidden, hiddenSuccessor]) expect(answers.filter((answer) => answer.includes(secret))).toEqual([]);
});

test('A store with packages', async ({ page, memi }) => {
  await fill(memi);
  for (const [width, height] of [[1440, 900], [1024, 768], [390, 844]]) {
    await page.setViewportSize({ width, height });
    await open(page, memi, 'graph');
    // The type that is one entity shares its badge with the entity type.
    await expect(picture(page).getByRole('link', { name: /^tove, 9,/ })).toBeVisible();
    await expect(picture(page).getByRole('link', { name: /^vorpal/ })).toHaveCount(0);
    await noOverlap(page);
  }
  const more = page.locator('.corner').getByRole('button', { name: /^\d+ more$/ });
  await more.click();
  const folded = page.locator('#folded a').first();
  await expect(folded).toBeFocused();
  const name = await folded.locator('.trunc').innerText();
  await folded.click();
  await expect(page.getByRole('heading', { name })).toBeVisible();
  await expect(picture(page).locator('a[aria-current=true]')).toHaveCount(1);

  await page.setViewportSize({ width: 1440, height: 900 });
  await open(page, memi, 'graph');
  await expect(picture(page).locator('.labels text').filter({ hasText: 'manxome' })).toBeVisible();
  const before = await boxes(page);
  await page.reload();
  await expect(picture(page).getByRole('link').first()).toBeVisible();
  expect(await boxes(page)).toEqual(before);
  // A change updates the count, and nothing moves.
  await memi.write({ type: 'tove', fields: { gyre: 'vorpal:v9' } });
  await expect(picture(page).getByRole('link', { name: /^tove, 10,/ })).toBeVisible();
  expect(await boxes(page)).toEqual(before);
});

for (const way of ['pointer', 'keyboard'] as const) {
  test(`From the store to a record, with the ${way}`, async ({ page, memi }) => {
    await fill(memi);
    await open(page, memi, 'graph');
    const choose = async (link: ReturnType<Page['locator']>) => {
      if (way === 'pointer') return link.click();
      await link.focus();
      await page.keyboard.press('Enter');
    };
    const heading = page.getByRole('complementary').getByRole('heading', { level: 1 });
    await choose(picture(page).getByRole('link', { name: /^tove,/ }));
    await expect(heading).toHaveText(/tove/);
    await expect(page.getByText('What is known about one vorpal thing')).toBeVisible();
    // Its lines carry their names.
    await expect(picture(page).locator('.labels text.on').first()).toBeVisible();

    await choose(page.getByRole('complementary').getByRole('link', { name: /^v0/ }));
    await expect(heading).toHaveText(/v0/);
    const ties = page.getByRole('group', { name: 'What this is connected with' });
    await expect(ties.locator('.tie').filter({ hasText: 'galumphs' })).toBeVisible();
    await choose(ties.getByRole('link', { name: /^R0, rath_9, to: galumphs/ }));
    await expect(heading).toHaveText(/R0/);
    await expect(page.getByRole('navigation', { name: 'The way here' }).getByRole('listitem')).toHaveText(['All types', 'tove', 'v0', 'R0']);

    await page.goBack();
    await expect(heading).toHaveText(/v0/);
    await page.goBack();
    await expect(heading).toHaveText(/tove/);
    await page.goBack();
    await expect(page).toHaveURL(/#\/graph$/);
    await expect(page.getByRole('navigation', { name: 'The way here' }).getByRole('listitem')).toHaveText(['All types']);
  });
}

test('More neighbours than fit', async ({ page, memi }) => {
  await memi.batch(Array.from({ length: 60 }, (_, n) => ({ text: `Visit number ${n}`, entities: ['person:mirela'], kind: n % 3 ? 'note' : 'event' })));
  await open(page, memi, 'graph/entity/person:mirela');
  const ties = page.getByRole('group', { name: 'What this is connected with' });
  await expect(ties.locator('.tie')).toHaveText([/event.*20/, /note.*40/]);
  await ties.getByRole('button', { name: /more$/ }).first().click();
  await expect(page.getByRole('complementary').getByRole('link', { name: /Visit number/ })).toHaveCount(20 + 5);
});

test('What is not current stands apart from the neighbours', async ({ page, memi }) => {
  await memi.install('*');
  const about = { entities: ['person:mirela'] };
  const first = await memi.write({ text: 'Plan one', ...about });
  const { memory: second } = await memi.run<{ memory: { id: string } }>('write', '--scope', 'home', '--entity', 'person:mirela', '--supersede', first, 'Plan two');
  await memi.run('write', '--scope', 'home', '--entity', 'person:mirela', '--supersede', second.id, 'Plan three');
  const wrong = await memi.write({ text: 'Said by somebody else', ...about });
  await memi.run('maintenance', 'invalidate', wrong, '--reason', 'It was her sister');
  const lost = await memi.write({ text: 'Not to be seen', ...about });
  await memi.run('maintenance', 'forget', lost);
  await memi.write({ type: 'wug', fields: { whiffle: 'Only then' }, ttl: '1s', entities: ['person:mirela', 'vorpal:v1'] });
  await page.waitForTimeout(1100);

  await page.setViewportSize({ width: 390, height: 844 });
  await open(page, memi, 'graph/entity/person:mirela');
  const ties = page.getByRole('group', { name: 'What this is connected with' });
  const side = page.getByRole('complementary');
  await expect(ties.locator('.tie')).toHaveText([/note.*1/]);
  await expect(ties.getByRole('button')).toHaveText(['1 expired', '2 superseded', '1 invalidated']);
  await expect(side.getByRole('link', { name: 'Its page, 1 record' })).toBeVisible();
  await expect(page.getByText('Not to be seen')).toHaveCount(0);
  const sections = side.getByRole('button', { name: /^(expired|superseded|invalidated)/ });
  await expect(sections).toHaveCount(3);
  for (const section of await sections.all()) await expect(section).toHaveAttribute('aria-expanded', 'false');
  // By keyboard, after the last neighbour.
  await ties.getByRole('link', { name: /^Plan three/ }).focus();
  await page.keyboard.press('Tab');
  await expect(ties.getByRole('button', { name: '1 expired' })).toBeFocused();
  await page.keyboard.press('Tab');
  await page.keyboard.press('Enter');
  const replaced = side.locator('section', { has: page.getByRole('button', { name: /^superseded/ }) }).getByRole('listitem');
  await expect(replaced).toHaveText([/Plan two.*note.*replaced by Plan three$/s, /Plan one.*note.*replaced by Plan three$/s]);
  await expect(replaced.first()).toBeInViewport();
  await expect(ties.locator('.tie')).toHaveCount(1);
  await sections.nth(2).click();
  await expect(side.getByText('It was her sister')).toBeVisible();
  await sections.first().click();
  await expect(side.getByRole('listitem').filter({ hasText: 'Only then' })).toContainText(/ran out/);

  // An entity with nothing current, and a record that is not current itself.
  await open(page, memi, 'graph/entity/vorpal:v1');
  await expect(ties.getByRole('button')).toHaveText(['1 expired']);
  await expect(ties.locator('.tie')).toHaveCount(0);
  await open(page, memi, `graph/record/${second.id}`);
  await expect(side.getByText('superseded', { exact: true })).toBeVisible();
  await expect(ties.getByRole('link', { name: /^Plan three/ })).toBeVisible();
  await expect(ties.getByRole('button')).toHaveText(['1 superseded']);
});

test('Exact scope retains Graph overflow and replacement detail at normal', async ({ page, memi }) => {
  const entities = ['person:artist'];
  const first = await memi.write({ scope: 'drawer', text: 'First sketch', entities });
  await memi.run('write', '--scope', 'drawer', '--entity', 'person:artist', '--supersede', first, 'Final sketch');
  await memi.batch(Array.from({ length: 100 }, (_, n) => ({ text: `Tile ${n}`, entities })));
  await memi.run('maintenance', 'describe-scope', 'drawer', '--privacy', 'confidential');
  await open(page, memi, 'graph/entity/person:artist');
  const side = page.getByRole('complementary', { name: 'Details' });
  await expect(side.getByRole('link', { name: /100 records/ })).toBeVisible();
  await page.getByRole('button', { name: /^Scopes/ }).click();
  await page.getByRole('dialog', { name: 'Scopes' }).getByRole('checkbox', { name: /drawer confidential/ }).check();
  await page.keyboard.press('Escape');
  await side.getByRole('button', { name: /^superseded/ }).click();
  await expect(side.getByRole('link', { name: /First sketch/ }).locator('.privacy-label')).toHaveText('confidential');
  await expect(side.locator('.now')).toHaveText(/replaced by Final sketch\s*confidential/);
  await expect(page.getByRole('button', { name: 'Privacy', exact: true })).not.toHaveClass(/active/);
});

test('Graph forgets private breadcrumbs even when privacy changes on another page', async ({ page, memi }) => {
  const hidden = await memi.write({ scope: 'drawer', text: 'Unseen sketch' });
  const visible = await memi.write({ text: 'Open sketch' });
  await memi.run('link', 'add', hidden, visible, '--relation', 'related');
  await memi.run('maintenance', 'describe-scope', 'drawer', '--privacy', 'private');
  await open(page, memi, `graph/record/${hidden}`);
  const privacy = page.getByRole('button', { name: 'Privacy', exact: true });
  const trail = page.getByRole('navigation', { name: 'The way here' }).getByRole('listitem');
  await privacy.click();
  await page.getByRole('checkbox', { name: 'Show private' }).check();
  await page.keyboard.press('Escape');
  await expect(trail.last()).toHaveText('Unseen sketch');
  await page.getByRole('group', { name: 'What this is connected with' }).getByRole('link', { name: /^Open sketch/ }).click();
  await expect(trail).toHaveText([/^All /, 'Unseen sketch', 'Open sketch']);
  await page.getByRole('link', { name: 'Home', exact: true }).click();
  await privacy.click();
  await page.getByRole('checkbox', { name: 'Show private' }).uncheck();
  await page.keyboard.press('Escape');
  await page.goBack();
  await expect(trail).toHaveText([/^All /, 'Open sketch']);
});

test('More records in a state than the graph holds', async ({ page, memi }) => {
  await memi.batch(Array.from({ length: 100 }, (_, n) => ({ text: `Kept ${n}`, entities: ['person:mirela'] })));
  await memi.batch(Array.from({ length: 80 }, (_, n) => ({ text: `Brief ${n}`, entities: ['person:mirela'], ttl: '1s' })), 'attic');
  await memi.batch(Array.from({ length: 80 }, (_, n) => ({ text: `Short ${n}`, entities: ['person:mirela'], ttl: '1s' })));
  await page.waitForTimeout(1100);
  await open(page, memi, 'graph/entity/person:mirela');
  const node = page.getByRole('group', { name: 'What this is connected with' }).getByRole('button', { name: /expired$/ });
  await expect(node).toHaveText('160 expired');
  await node.click();
  const lines = page.getByRole('complementary').getByRole('link', { name: /^(Brief|Short)/ });
  await expect(lines).toHaveCount(100);
  await page.getByRole('complementary').getByRole('button', { name: '60 more' }).click();
  await expect(lines).toHaveCount(160);
  // The loaded ones say how they are connected too.
  await expect(page.getByRole('complementary').getByRole('listitem').filter({ hasText: /note.*ran out/s })).toHaveCount(160);
  // Only the chosen scopes count.
  await page.getByRole('button', { name: /^Scopes/ }).click();
  await page.getByRole('dialog', { name: 'Scopes' }).getByRole('checkbox', { name: /^home/ }).click();
  await page.keyboard.press('Escape');
  await expect(node).toHaveText(/^80 expired$/);
});

test('Notes without entities', async ({ page, memi }) => {
  await memi.write({ text: 'one', scope: 'attic' });
  await memi.write({ text: 'two', scope: 'cellar' });
  await open(page, memi, 'graph');
  await expect(picture(page).getByRole('link')).toHaveText([/attic/, /cellar/]);
  await memi.batch([{ text: 'three', topics: ['bread', 'rye'] }, { text: 'four', topics: ['bread', 'rye'] }]);
  await expect(picture(page).getByRole('link', { name: /^bread, 2, 1 connection$/ })).toBeVisible();
  await picture(page).getByRole('link', { name: /^bread/ }).click();
  await expect(page.getByRole('complementary').getByRole('link', { name: 'four' })).toBeVisible();
});

test('Drag, zoom and fit', async ({ page, memi }) => {
  await fill(memi);
  await open(page, memi, 'graph');
  const badge = picture(page).getByRole('link', { name: /^tove,/ });
  const before = (await badge.boundingBox())!;
  await page.mouse.move(before.x + 40, before.y + 15);
  await page.mouse.down();
  await page.mouse.move(before.x + 100, before.y + 45, { steps: 4 });
  await page.mouse.up();
  await expect(page).toHaveURL(/#\/graph$/);
  const after = (await badge.boundingBox())!;
  expect(Math.round(after.x - before.x)).toBe(60);
  await page.getByRole('button', { name: 'Zoom in' }).click();
  expect((await badge.boundingBox())!.width).toBeGreaterThan(before.width * 1.2);
  await page.getByRole('button', { name: 'Fit' }).click();
  expect(Math.round((await badge.boundingBox())!.x)).toBe(Math.round(after.x));
});

test('Group selection sends a pattern', async ({ page, memi }) => {
  for (const scope of ['fleet:a', 'fleet:b', 'global', 'lone:one']) await memi.write({ text: `In ${scope}`, scope });
  await open(page, memi, 'graph/scopes');
  const asked: string[] = [];
  page.on('request', (request) => { if (request.url().endsWith('/overview')) asked.push(JSON.stringify([request.postDataJSON().scopes, request.postDataJSON().exclude_scopes])); });
  await page.getByRole('button', { name: /^Scopes/ }).click();
  const picker = page.getByRole('dialog', { name: 'Scopes' });
  // A prefix that one scope has is no group.
  await expect(picker.getByRole('checkbox')).toHaveCount(4);
  await picker.getByRole('checkbox', { name: /^All scopes/ }).focus();
  await picker.getByRole('checkbox', { name: 'lone:one' }).click();
  await expect.poll(() => asked.at(-1)).toBe('[["*"],["lone:one"]]');
  await picker.getByRole('button', { name: 'Scopes in fleet:' }).click();
  await picker.getByRole('checkbox', { name: 'fleet:b' }).click();
  await expect.poll(() => asked.at(-1)).toBe('[["*"],["fleet:b","lone:one"]]');
  await picker.getByRole('searchbox').fill('EET:B');
  await expect(picker.getByRole('checkbox')).toHaveCount(2);
  await page.keyboard.press('Escape');
  await expect(picture(page).getByRole('link')).toHaveText([/fleet:a/, /global/]);
});
