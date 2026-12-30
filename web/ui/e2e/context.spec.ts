import type { Page } from '@playwright/test';
import { expect, noSideways, open, panel, test, visiblePrivacyLabel } from './fixture';

const text = (page: Page) => page.locator('.lines code');
const task = (page: Page) => page.getByRole('textbox', { name: 'Task' });
const size = (page: Page) => page.getByRole('spinbutton', { name: 'Characters' });
async function ask(page: Page, words: string, characters?: string) {
  await task(page).fill(words);
  if (characters !== undefined) await size(page).fill(characters);
  await task(page).press('Enter');
}

test('Understand a partial response', async ({ page, memi }) => {
  const source = await memi.write({ text: 'A premise about clay' });
  await memi.run('maintenance', 'consolidate', '--source', source, '--summary', 'The kiln is always hot', '--insight', 'The kiln follows from the clay');
  await memi.run('maintenance', 'invalidate', source, '--reason', 'wrong');
  await memi.write({ text: 'The kiln needs an hour' });
  await memi.write({ text: `The kiln ${'and its long story '.repeat(14)}` });
  await memi.run('wait', '--pending');
  await memi.embedder('down');
  await open(page, memi, 'context');
  await ask(page, 'kiln', '150');

  await expect(page.getByRole('heading', { name: 'For “kiln”' })).toBeVisible();
  await expect(text(page)).toHaveText([/^- \[.*The kiln needs an hour/]);
  await expect(page.getByText(/^Searched by words only, not by meaning/)).toBeVisible();
  await expect(page.getByText(/^Left out, its evidence has changed/)).toContainText('The kiln is always hot');
  await expect(page.getByRole('heading', { name: '1 weaker match does not fit' })).toBeVisible();
  const said = await text(page).textContent();
  for (const words of ['meaning', 'evidence', 'fit']) expect(said).not.toContain(words);

  // The cited records open, and the briefing and the fields stay as they are.
  await page.getByRole('link', { name: 'The kiln is always hot' }).click();
  await expect(panel(page)).toContainText('The kiln follows from the clay');
  await page.keyboard.press('Escape');
  await expect(panel(page)).toHaveCount(0);
  await page.getByRole('button', { name: 'Show', exact: true }).last().click();
  await page.getByRole('link', { name: /and its long story/ }).click();
  await expect(panel(page)).toContainText('and its long story');
  await page.keyboard.press('Escape');
  await expect(text(page)).toHaveText([said!]);
  await expect(task(page)).toHaveValue('kiln');
  await expect(size(page)).toHaveValue('150');

  // The size it names holds everything.
  await page.getByRole('button', { name: /^Use / }).click();
  await expect(text(page)).toHaveCount(2);
  await expect(page.getByRole('heading', { name: /not fit/ })).toHaveCount(0);
});

test('Empty and failed responses do not look alike', async ({ page, memi }) => {
  await memi.write({ text: 'The kiln needs an hour' });
  await memi.run('wait', '--pending');
  await memi.embedder('down');
  await open(page, memi, 'context');
  await ask(page, 'zeppelin');
  await expect(page.getByText('No record matches this task.')).toBeVisible();
  await ask(page, 'kiln', '10');
  await expect(page.getByText('Nothing fits in 10 characters')).toBeVisible();
  await expect(page.getByRole('heading', { name: '1 weaker match does not fit' })).toBeVisible();
  await expect(page.getByText('No record matches this task.')).toHaveCount(0);

  // An answer that comes after the next question was asked, and one that is an error.
  let release = () => {};
  await page.route('**/ui/api/context', async (route) => {
    const { query } = route.request().postDataJSON();
    if (query === 'hour') await new Promise<void>((done) => { const before = release; release = () => { before(); done(); }; });
    if (query === 'needs') await route.fulfill({ status: 503, json: { error: { code: 'store_unavailable', message: 'The store is away' } } });
    else await route.continue().catch(() => {});
  });
  await ask(page, 'hour', '4000');
  await expect(page.getByRole('heading', { name: 'Asking' })).toBeVisible();
  await ask(page, 'needs');
  await expect(page.getByText('The store is away')).toBeVisible();
  release();
  await page.waitForTimeout(500);
  await expect(page.getByText('The store is away')).toBeVisible();
  await expect(text(page)).toHaveCount(0);
  await expect(page.getByText(/No record matches|Nothing fits/)).toHaveCount(0);
});

for (const fits of [true, false]) test(`Long Context titles leave privacy labels on screen (${fits ? 'included' : 'over budget'})`, async ({ page, memi }) => {
  await memi.write({ text: `Bramble ${'meringue '.repeat(24)}`, scope: 'drawer', pinned: true });
  await memi.run('maintenance', 'describe-scope', 'drawer', '--privacy', 'private');
  await open(page, memi, 'context');
  await page.getByRole('button', { name: /not searched\. Show them/ }).click();
  if (!fits) { await size(page).fill('12'); await size(page).press('Enter'); }
  const section = page.locator(`section[aria-labelledby=${fits ? 'reads' : 'pinned-missing'}]`);
  for (const width of [390, 1440]) {
    await page.setViewportSize({ width, height: 900 });
    await visiblePrivacyLabel(section.getByRole('link', { name: /Bramble/ }), 'private');
    await noSideways(page);
  }
});

test('The start of a session says which pinned records are missing', async ({ page, memi }) => {
  for (let n = 0; n < 4; n++) await memi.write({ text: `Rule ${n}: ${'be kind to the baker '.repeat(4)}`, pinned: true });
  await open(page, memi, 'context');
  await expect(page.getByRole('heading', { name: 'At the start of a session' })).toBeVisible();
  await expect(text(page)).toHaveCount(4);
  await size(page).fill('330');
  await size(page).press('Enter');
  await expect(page.getByRole('heading', { name: '2 of 4 pinned records do not fit' })).toBeVisible();
  await expect(page.locator('section', { has: page.locator('#pinned-missing') }).getByRole('link')).toHaveCount(2);
  for (const width of [1440, 390]) {
    await page.setViewportSize({ width, height: 900 });
    await noSideways(page);
  }
  await page.getByRole('button', { name: /^Use / }).click();
  await expect(text(page)).toHaveCount(4);
  await expect(page.getByRole('heading', { name: /not fit/ })).toHaveCount(0);
});
