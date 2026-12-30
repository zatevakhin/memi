import type { Page } from '@playwright/test';
import { resolve } from 'node:path';
import { everyPage, expect, localStatus, noSideways, open, search, test } from './fixture';

const section = (page: Page) => page.getByRole('main').getByRole('region', { name: 'Server', exact: true });
const details = (page: Page) => page.getByRole('dialog', { name: 'Server' });
const sign = (page: Page) => page.getByRole('banner').getByRole('status');

test('All is well, and the panel opens by link, reload and Back', async ({ page, memi }) => {
  await memi.write({ text: 'A record' });
  await memi.run('wait', '--pending');
  const asked: number[] = [];
  page.on('request', (request) => { if (request.url().endsWith('/server.status')) asked.push(Date.now()); });
  await page.setViewportSize({ width: 1440, height: 900 });
  await open(page, memi);
  await expect(section(page)).toContainText(/Running for .*Embeddings up to date.*memi \d.* [KM]B/s);
  await expect(page.getByText('Nothing needs attention', { exact: true })).toBeVisible();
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
  await memi.configure(`[embedding]\nmodel = 'embeddinggemma-2'\nurl = '${await memi.refusedEndpoint()}'\n`);
  await memi.write({ text: 'Another record' });
  await page.setViewportSize({ width: 1440, height: 900 });
  await open(page, memi, 'activity');
  await sign(page).getByRole('link', { name: 'Embeddings down' }).click({ timeout: 20_000 });
  await expect(details(page)).toContainText('could not reach the embedding endpoint');
  // The endpoint changed, so the first record's old vector is not current coverage.
  await expect(details(page)).toContainText(/Waiting\s*2/);
  await open(page, memi);
  await expect(section(page)).toContainText(/Running for .*Embeddings: no answer.*2 waiting, no success since memi started/s);
  await expect(page.getByText('Nothing needs attention', { exact: true })).toHaveCount(0);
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

async function captureLocalStatus(page: Page, state: 'loading' | 'ready' | 'cpu-fallback') {
  const shots = process.env.MEMI_UI_SHOTS;
  if (!shots) return;
  await page.screenshot({ path: resolve(shots, `local-${state}-home-dark.png`), animations: 'disabled' });
  await section(page).getByRole('link').click();
  await details(page).getByRole('region', { name: 'Embeddings' }).scrollIntoViewIfNeeded();
  await page.screenshot({ path: resolve(shots, `local-${state}-details-dark.png`), animations: 'disabled' });
  await page.keyboard.press('Escape');
}

test('Vulkan to CPU fallback preserves local model and coverage', async ({ page, memi }) => {
  await memi.write({ text: 'Clay tiles dry slowly in the shade.' });
  await memi.run('wait', '--pending');
  let fallback = false;
  await localStatus(page, () => ({ model_state: 'ready', device: fallback ? 'cpu' : 'gpu', backend: fallback ? 'cpu' : 'vulkan', device_name: fallback ? undefined : 'Radeon 840M', fallback_reason: fallback ? 'Accelerator inference failed' : undefined }));
  await page.emulateMedia({ colorScheme: 'dark' });
  await page.clock.install();
  await open(page, memi);
  await expect(section(page)).toContainText(/Embeddings up to date.*llama\.cpp.*GPU \(Vulkan\).*Radeon 840M/);
  await captureLocalStatus(page, 'ready');
  await section(page).getByRole('link').click();
  const embed = details(page).getByRole('region', { name: 'Embeddings' });
  await expect(embed).toContainText(/Provider\s*Local.*Engine\s*llama\.cpp.*Model state\s*Ready.*Device preference\s*Automatic/s);
  await expect(embed).toContainText('GPU (Vulkan) · Radeon 840M');
  await page.keyboard.press('Escape');
  fallback = true;
  await page.clock.fastForward(16_000);
  await expect(page.getByText('Nothing needs attention', { exact: true })).toHaveCount(0);
  await expect(section(page)).toContainText(/Embeddings up to date \(CPU fallback\).*GPU not used: Accelerator inference failed/);
  await captureLocalStatus(page, 'cpu-fallback');
  await section(page).getByRole('link').click();
  await expect(embed.getByText('Embeddings up to date (CPU fallback)', { exact: true })).toBeVisible();
  await expect(embed).toContainText(/Device preference\s*Automatic/);
  await expect(embed).toContainText(/Running on\s*CPU/);
  await expect(embed).toContainText(/GPU not used\s*Accelerator inference failed/);
  await expect(embed.getByText('Accelerator inference failed', { exact: true })).toHaveCount(1);
  await expect(embed).toContainText(/Model\s*fixtures\/encoder.*Dimensions\s*768.*Embedded\s*1/s);
  await expect(embed.getByText('Endpoint', { exact: true })).toHaveCount(0);
});

test('Loading is not a broken endpoint', async ({ page, memi }) => {
  await memi.write({ text: 'Keep seeds in a paper envelope.' });
  await memi.run('wait', '--pending');
  let model_state = 'downloading' as 'downloading' | 'loading' | 'unloaded' | 'failed';
  await localStatus(page, () => ({ model_state, last_error: model_state === 'failed' ? { code: 'model_unavailable', message: 'Prepare the model cache before restarting.' } : null }));
  await page.emulateMedia({ colorScheme: 'dark' });
  await page.clock.install();
  await open(page, memi);
  for (const [next, text] of [['downloading', 'Downloading embedding model'], ['loading', 'Loading embedding model'], ['unloaded', 'Embedding model idle']] as const) {
    model_state = next;
    if (next !== 'downloading') await page.clock.fastForward(16_000);
    await expect(section(page)).toContainText(text);
    await expect(sign(page)).toBeEmpty();
    if (next === 'loading') {
      await expect(section(page)).toContainText('llama.cpp · 1 embedded');
      await expect(page.getByText('Nothing needs attention', { exact: true })).toBeVisible();
      await expect(section(page)).not.toContainText('being redone');
      await captureLocalStatus(page, 'loading');
    }
  }
  model_state = 'failed';
  await page.clock.fastForward(16_000);
  await expect(section(page)).toContainText('llama.cpp · 1 embedded: Prepare the model cache before restarting.');
  await expect(page.getByText('Nothing needs attention', { exact: true })).toHaveCount(0);
  await expect(sign(page).getByRole('link', { name: 'Embedding model failed', exact: true })).toBeVisible();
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
