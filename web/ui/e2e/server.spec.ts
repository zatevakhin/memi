import type { Page } from '@playwright/test';
import { everyPage, expect, noSideways, open, search, test } from './fixture';

const section = (page: Page) => page.getByRole('main').getByRole('region', { name: 'Server', exact: true });
const details = (page: Page) => page.getByRole('dialog', { name: 'Server' });
const sign = (page: Page) => page.getByRole('banner').getByRole('status');
const DEAD = "[embedding]\npreset = 'embeddinggemma-2'\nurl = 'http://127.0.0.1:9/v1'\n";

test('All is well, and the panel opens by link, reload and Back', async ({ page, memi }) => {
  await memi.write({ text: 'A record' });
  await memi.run('wait', '--pending');
  const asked: number[] = [];
  page.on('request', (request) => { if (request.url().endsWith('/server.status')) asked.push(Date.now()); });
  await page.setViewportSize({ width: 1440, height: 900 });
  await open(page, memi);
  await expect(section(page)).toContainText(/Running for .*Embeddings up to date.*memi \d.* [KM]B/s);
  await expect(section(page)).toBeInViewport({ ratio: 1 });
  await expect(sign(page)).toBeEmpty();
  expect(asked).toHaveLength(1);

  // That it opens something is said, not only shown under the pointer.
  await expect(section(page).getByText('Details', { exact: true })).toBeVisible();
  await section(page).getByRole('link').click();
  await expect(page).toHaveURL(/#\/\?server$/);
  for (const name of ['Server', 'Store', 'Access', 'Embeddings', 'Settings']) await expect(details(page).getByRole('heading', { name, level: 3 })).toBeVisible();
  await expect(details(page)).toContainText(/MCP\s*On, without a token/);
  await expect(details(page)).toContainText(`${memi.url}/mcp`);
  // What is not the default stands first, the rest is folded.
  await expect(details(page).getByText('Embedding endpoint', { exact: true })).toBeVisible();
  await expect(details(page).getByText('Longest text')).toBeHidden();
  await details(page).getByText(/with their defaults$/).click();
  await expect(details(page).getByText('Longest text')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(details(page)).toHaveCount(0);
  await expect(section(page).getByRole('link')).toBeFocused();
  await page.goBack();
  await expect(details(page)).toBeVisible();
  await page.reload();
  await expect(details(page)).toBeVisible();

  for (const path of everyPage) {
    await open(page, memi, path);
    await expect(details(page)).toHaveCount(0);
    await search(page, 'server');
    await page.getByRole('option', { name: /^Server/ }).click();
    await expect(details(page)).toBeVisible();
  }
  await page.setViewportSize({ width: 390, height: 844 });
  await open(page, memi);
  const line = page.getByRole('link', { name: /^Server: Running for .*, Embeddings up to date/ });
  await expect(line).toBeInViewport({ ratio: 1 });
  await line.click();
  await expect(details(page)).toBeVisible();
  await noSideways(page);
});

test('The embedding endpoint is down', async ({ page, memi }) => {
  await memi.write({ text: 'A record' });
  await memi.run('wait', '--pending');
  await memi.configure(DEAD);
  await memi.write({ text: 'Another record' });
  await page.setViewportSize({ width: 1440, height: 900 });
  await open(page, memi, 'activity');
  await sign(page).getByRole('link', { name: 'Embeddings down' }).click({ timeout: 20_000 });
  await expect(details(page)).toContainText('could not reach the embedding endpoint');
  await expect(details(page)).toContainText(/Waiting\s*1/);
  await open(page, memi);
  await expect(section(page)).toContainText(/Running for .*Embeddings: no answer.*1 waiting, no success since memi started/s);
});

test('Embeddings are switched off', async ({ page, memi }) => {
  await memi.configure('');
  await memi.write({ text: 'A record' });
  await open(page, memi);
  await expect(section(page)).toContainText('Embeddings switched off');
  await expect(sign(page)).toBeEmpty();
  await section(page).getByRole('link').click();
  await expect(details(page)).toContainText('Search goes by words only.');
});

test('The server stops and starts again', async ({ page, memi }) => {
  await memi.write({ text: 'A record' });
  await memi.run('wait', '--pending');
  await open(page, memi);
  await expect(section(page)).toContainText('Embeddings up to date');
  const below = page.getByRole('heading', { name: /^Records/ });
  const place = await below.boundingBox();
  await memi.server('stop');
  await expect(section(page)).toContainText(/memi does not answer.*Values from .*Embeddings up to date/s);
  expect(await below.boundingBox()).toEqual(place);
  await sign(page).getByRole('link', { name: 'Disconnected' }).click();
  await expect(details(page)).toContainText(/memi does not answer.*These values are from/s);
  await memi.server('start');
  await expect(details(page)).toContainText('less than a minute ago', { timeout: 15_000 });
  await expect(details(page).getByText('memi does not answer')).toHaveCount(0);
  await expect(section(page)).toContainText('Running for less than a minute');
  await expect(sign(page)).toBeEmpty();
});

test('The status is read every 15 seconds, and never in a hidden tab', async ({ page, memi }) => {
  await page.clock.install();
  await memi.write({ text: 'A record' });
  let asked = 0;
  page.on('request', (request) => { if (request.url().endsWith('/server.status')) asked++; });
  const hide = (hidden: boolean) => page.evaluate((value) => {
    Object.defineProperty(document, 'hidden', { value, configurable: true });
    document.dispatchEvent(new Event('visibilitychange'));
  }, hidden);
  await open(page, memi, '?server');
  await expect(details(page)).toBeVisible();
  await expect(section(page)).toBeVisible();
  expect(asked).toBe(1);
  await page.clock.runFor(31_000);
  await expect.poll(() => asked).toBe(3);
  await hide(true);
  await page.clock.runFor(50_000);
  expect(asked).toBe(3);
  await hide(false);
  await expect.poll(() => asked).toBe(4);
  // The running time counts on by itself.
  await page.clock.runFor(5 * 60_000);
  await expect(section(page)).toContainText(/Running for [5-9] min/);
});

test('Records left out by their type are neither waiting nor failed', async ({ page, memi }) => {
  const type = (embed: boolean) => `
name = "wabe"
description = "One type"
[types.borogove]
kind = "note"
behavior = "record"
description = "A borogove"
embed = ${embed}
`;
  const notes = (...texts: string[]) => texts.map((text) => ({ type: 'borogove', text }));
  await memi.define(type(false));
  for (const scope of ['home', 'drawer']) await memi.run('package', 'bind', 'wabe', scope);
  await memi.batch(notes('One', 'Two', 'Three'));
  await memi.batch(notes('Four'), 'drawer');
  await memi.run('maintenance', 'forget', await memi.write({ type: 'borogove', text: 'Five' }));
  await memi.run('maintenance', 'describe-scope', 'drawer', '--privacy', 'private');
  await open(page, memi);
  await expect(section(page)).toContainText(/Nothing to embed.*3 left out by their type/s);
  await section(page).getByRole('link').click();
  await expect(details(page)).toContainText(/Embedded\s*0\s*Waiting\s*0\s*Failed\s*0\s*Left out\s*3\s*Not embedded, as the type says: borogove/);
  await details(page).getByRole('link', { name: 'borogove' }).click();
  await expect(page.locator('[id="wabe/type/borogove"]')).toContainText('Never embedded');
  // Each level counts its own records.
  await open(page, memi);
  await page.getByRole('button', { name: /1 private scope not shown/ }).click();
  await expect(section(page)).toContainText('4 left out by their type');
  await page.getByRole('button', { name: 'Privacy', exact: true }).click();
  await page.getByRole('checkbox', { name: 'Show private' }).uncheck();
  await expect(section(page)).toContainText('3 left out by their type');
  // Without the setting there is nothing to explain.
  await memi.define(type(true));
  await memi.run('wait', '--pending');
  await page.goto('about:blank');
  await open(page, memi, '?server');
  await expect(details(page)).toContainText('Embeddings up to date');
  await expect(details(page)).not.toContainText('Left out');
});
