import type { Page } from '@playwright/test';
import { expect, localStatus, noSideways, open, panel, search, test, type Memi } from './fixture';

const plot = (page: Page) => page.getByRole('application', { name: /^Map of/ });
const legend = (page: Page) => page.getByRole('complementary', { name: 'Legend' });
const groups = (page: Page) => legend(page).getByRole('list').getByRole('button');
const press = (page: Page, name: string) => page.getByRole('button', { name, exact: true }).click();
const viewOf = (page: Page) => plot(page).getAttribute('data-view');
/** Pixels of a colour that is only a mark's, so that text and shades do not count. */
const painted = (page: Page, slot: number) => plot(page).evaluate((canvas: HTMLCanvasElement, slot) => {
  const colour = getComputedStyle(document.documentElement).getPropertyValue(`--mark-${slot}`).trim();
  const [r, g, b] = [1, 3, 5].map((at) => parseInt(colour.slice(at, at + 2), 16));
  const { data } = canvas.getContext('2d')!.getImageData(0, 0, canvas.width, canvas.height);
  let count = 0;
  for (let i = 0; i < data.length; i += 4) if (data[i + 3] === 255 && Math.abs(data[i] - r) + Math.abs(data[i + 1] - g) + Math.abs(data[i + 2] - b) < 6) count++;
  return count;
}, slot);
async function fill(memi: Memi, scopes = ['garden', 'bakery', 'river']) {
  const words = ['kiln bricks fire', 'sourdough flour oven', 'rowing boat water', 'tax form office'];
  for (const [n, scope] of scopes.entries()) await memi.batch(Array.from({ length: 8 }, (_, at) => ({ text: `${words[n % 4]} number ${n}-${at}`, kind: at % 4 ? 'note' : 'fact' })), scope);
  await memi.run('wait', '--pending');
}

test('Intentional keyword-only deployment hides Map even with old vectors', async ({ page, memi }) => {
  await fill(memi, ['garden']);
  await memi.configure('');
  await open(page, memi, 'map');
  await expect(page.getByText(/Embeddings are switched off.*Configure an.*provider on the server to use Map/)).toBeVisible();
  await expect(plot(page)).toHaveCount(0);
  const nav = page.getByRole('navigation', { name: 'Pages' });
  await expect(nav.getByRole('link', { name: 'Map' })).toHaveCount(0);
  await search(page, 'Map');
  await expect(page.getByRole('option', { name: 'Map', exact: true })).toHaveCount(0);
  await page.keyboard.press('Escape');
  await nav.getByRole('link', { name: 'Search' }).click();
  const input = page.getByRole('searchbox', { name: 'Search records' });
  await input.fill('kiln');
  await input.press('Enter');
  await expect(page.getByText('Searched by words. Embeddings are switched off.')).toBeVisible();
  await nav.getByRole('link', { name: 'Graph' }).click();
  await expect(page).toHaveURL(/#\/graph$/);
});

test('Temporary unavailability leaves an explanation in Map', async ({ page, memi }) => {
  await fill(memi, ['garden']);
  let ready = false;
  await localStatus(page, () => ({ model_state: ready ? 'ready' : 'loading', pending: 0, reembedding: false }));
  await page.route('**/ui/api/map', async (route) => {
    if (ready) return route.continue();
    await route.fulfill({ json: { rows: [], component_dim: 0, xy_f32le: '', components_f32le: '', terms: [], row_terms_u32le: '', row_term_starts_u32le: '' } });
  });
  await page.clock.install();
  await open(page, memi, 'map');
  await expect(page.getByRole('navigation', { name: 'Pages' }).getByRole('link', { name: 'Map' })).toBeVisible();
  await expect(page.getByText('Loading embedding model. No current vectors to place yet.')).toBeVisible();
  await expect(plot(page)).toHaveCount(0);
  ready = true;
  await page.clock.fastForward(16_000);
  await expect(plot(page)).toBeVisible();
});

test('Map changes projection and colour grouping', async ({ page, memi }) => {
  await fill(memi);
  await open(page, memi, 'map');
  await expect(plot(page)).toBeVisible();
  await expect(groups(page)).toHaveText([/note\s*18/, /fact\s*6/]);
  const pca = await viewOf(page);
  await press(page, 'UMAP');
  await expect(page.getByRole('progressbar')).toHaveCount(0);
  await expect.poll(() => viewOf(page)).not.toBe(pca);
  await press(page, 'Scopes');
  await expect(groups(page)).toHaveText([/bakery\s*8/, /garden\s*8/, /river\s*8/]);
  // Without a mouse: to a record, and into it.
  await plot(page).focus();
  await page.keyboard.press('Shift+ArrowRight');
  await expect(page.getByText(/^(note|fact), (garden|bakery|river)$/)).toBeVisible();
  const title = await page.locator('.at strong').textContent();
  await page.keyboard.press('Enter');
  await expect(panel(page).getByRole('heading', { name: title! })).toBeVisible();
  await page.keyboard.press('Escape');
  // And with one.
  await plot(page).focus();
  await page.keyboard.press('Shift+ArrowRight');
  const ring = await page.locator('.at').evaluate((tip: HTMLElement) => ({ x: parseFloat(tip.style.left), y: parseFloat(tip.style.top) }));
  await plot(page).click({ position: ring });
  await expect(panel(page)).toBeVisible();
});

test('Map overlays the latest search results', async ({ page, memi }) => {
  await fill(memi);
  await open(page, memi, 'search');
  await page.getByRole('searchbox', { name: 'Search records' }).fill('sourdough');
  await page.keyboard.press('Enter');
  await expect(page.getByRole('heading', { name: /match/ })).toBeVisible();
  const asked = page.waitForRequest((request) => request.url().endsWith('/ui/api/map'));
  await page.getByRole('link', { name: 'Map', exact: true }).click();
  expect((await asked).postDataJSON()).toEqual({ query: 'sourdough' });
  const matches = legend(page).getByRole('button', { name: /^Matches of “sourdough”/ });
  await expect(matches).toBeEnabled();
  const count = await matches.textContent();
  await expect(legend(page).getByText('Its own place shows in PCA only.')).toHaveCount(0);
  await press(page, 'UMAP');
  await expect(legend(page).getByText('Its own place shows in PCA only.')).toBeVisible();
  await expect(matches).toHaveText(count!);
  await matches.click();
  await expect(matches).toHaveAttribute('aria-pressed', 'true');
});

test('Map handles unavailable data', async ({ page, memi }) => {
  await open(page, memi, 'map');
  await expect(page.getByRole('link', { name: 'How to write the first record' })).toBeVisible();
  await memi.embedder('down');
  await memi.write({ text: 'Nobody embeds this' });
  await expect(page.getByText(/waiting to be embedded|could not be embedded/)).toBeVisible();
  await memi.embedder('up');
  await memi.batch([{ text: 'one kiln' }, { text: 'two boats' }]);
  await memi.run('wait', '--pending');
  await open(page, memi, 'map');
  await expect(plot(page)).toBeVisible({ timeout: 15_000 });
  await press(page, 'UMAP');
  await expect(page.getByText('UMAP needs at least 4 records')).toBeVisible();
  await expect(plot(page)).toBeVisible();
  await press(page, 'PCA');
  await expect(page.getByText('UMAP needs at least 4 records')).toHaveCount(0);
});

test('Map live updates can be turned off', async ({ page, memi }) => {
  await fill(memi);
  await open(page, memi, 'map');
  await expect(plot(page)).toHaveAccessibleName('Map of 24 records');
  await press(page, 'Zoom in');
  const zoomed = await viewOf(page);
  await memi.batch([{ text: 'kiln bricks fire again' }, { text: 'sourdough flour again' }], 'garden');
  await expect(plot(page)).toHaveAccessibleName('Map of 26 records', { timeout: 15_000 });
  expect(await viewOf(page)).toBe(zoomed);
  await page.getByRole('checkbox', { name: 'Live' }).uncheck();
  await expect(page.getByText('Paused')).toBeVisible();
  await memi.batch([{ text: 'rowing boat at night' }], 'river');
  await expect(page.getByText('Paused, 1 change waits')).toBeVisible();
  await memi.run('wait', '--pending');
  await page.waitForTimeout(2500);
  await expect(plot(page)).toHaveAccessibleName('Map of 26 records');
  await page.getByRole('checkbox', { name: 'Live' }).check();
  await expect(plot(page)).toHaveAccessibleName('Map of 27 records', { timeout: 15_000 });
  expect(await viewOf(page)).toBe(zoomed);
});

test('Map hides what is not current until it is asked for', async ({ page, memi }) => {
  await fill(memi);
  const past = page.getByRole('checkbox', { name: /not current$/ });
  await open(page, memi, 'map');
  await expect(plot(page)).toHaveAccessibleName('Map of 24 records');
  await expect(past).toHaveCount(0);
  const wrong = await memi.write({ text: 'sourdough flour, wrong', kind: 'event' });
  const lost = await memi.write({ text: 'sourdough flour, lost' });
  await memi.run('wait', '--pending');
  await memi.run('maintenance', 'invalidate', wrong);
  await memi.run('maintenance', 'forget', lost);
  await open(page, memi, 'search/state/invalidated');
  await page.getByRole('searchbox', { name: 'Search records' }).fill('sourdough');
  await page.keyboard.press('Enter');
  await expect(page.getByRole('heading', { name: /match/ })).toBeVisible();
  await page.getByRole('link', { name: 'Map', exact: true }).click();

  await expect(page.getByRole('checkbox', { name: '1 not current' })).not.toBeChecked();
  await expect(plot(page)).toHaveAccessibleName('Map of 24 records');
  await expect(groups(page)).toHaveText([/note\s*18/, /fact\s*6/]);
  await expect(legend(page).getByRole('button', { name: /^Matches of/ })).toBeDisabled();
  await press(page, 'States');
  await expect(groups(page)).toHaveText([/live\s*24/]);
  await expect(legend(page).getByText('1 record is not current')).toBeVisible();
  const view = await viewOf(page);
  const names = await page.locator('.names text').allTextContents();
  await legend(page).getByText('1 match is not current').getByRole('button', { name: 'Show' }).click();
  await expect(past).toBeChecked();
  await expect(plot(page)).toHaveAccessibleName('Map of 25 records');
  await expect(groups(page)).toHaveText([/live\s*24/, /invalidated\s*1/]);
  expect(await viewOf(page)).toBe(view);
  expect(await page.locator('.names text').allTextContents()).toEqual(names);
  // The only match is the only point the keys find, and hidden it is not found.
  await legend(page).getByRole('button', { name: /^Matches of/ }).click();
  await plot(page).focus();
  await page.keyboard.press('Shift+ArrowRight');
  await expect(page.locator('.at')).toContainText('sourdough flour, wrong');
  await page.reload();
  await expect(past).toBeChecked();
  await past.uncheck();
  await expect(plot(page)).toHaveAccessibleName('Map of 24 records');
  await expect(groups(page)).toHaveText([/live\s*24/]);
});

test('Map groups stay distinct beyond the palette', async ({ page, memi }) => {
  const scopes = Array.from({ length: 13 }, (_, n) => `plot-${String.fromCharCode(97 + n)}`);
  await fill(memi, scopes);
  await page.addInitScript(() => localStorage.setItem('memi.map.labels', 'off'));
  await open(page, memi, 'map');
  await press(page, 'Scopes');
  await expect(groups(page)).toHaveCount(13);
  const counts = await groups(page).locator('.count').allTextContents();
  expect(counts.map(Number).reduce((a, b) => a + b)).toBe(104);
  const marks = await groups(page).locator('.mark').evaluateAll((all) => all.map((mark) => `${(mark as HTMLElement).style.getPropertyValue('--c')} ${mark.textContent}`));
  expect(new Set(marks).size).toBe(13);
  const slot = (mark: string) => Number(mark.match(/mark-(\d)/)![1]);
  const other = marks.map(slot).find((one) => one !== slot(marks[0]))!;
  const before = await painted(page, other);
  expect(before).toBeGreaterThan(0);
  await groups(page).first().click();
  await page.mouse.move(5, 300);
  await expect.poll(() => painted(page, other)).toBe(0);
  expect(await painted(page, slot(marks[0]))).toBeGreaterThan(0);
});

test('Map fits the plot area', async ({ page, memi }) => {
  await fill(memi);
  for (const width of [1440, 1024, 390]) {
    await page.setViewportSize({ width, height: 900 });
    await open(page, memi, 'map');
    const box = (await plot(page).boundingBox())!;
    if (width > 760) expect(Math.round(box.y + box.height)).toBe(900);
    else expect(box.height).toBeLessThan(600);
    await noSideways(page);
    const fitted = await viewOf(page);
    const all = page.getByRole('button', { name: 'Fit all' });
    await all.click();
    await expect(all).toHaveAttribute('aria-pressed', 'true');
    await all.click();
    expect(await viewOf(page)).toBe(fitted);
  }
});

test('Map settings survive reload', async ({ page, memi, context }) => {
  await fill(memi);
  await open(page, memi, 'map');
  await press(page, 'UMAP');
  await press(page, 'Scopes');
  for (const name of ['Labels', 'Live']) await page.getByRole('checkbox', { name }).uncheck();
  await page.reload();
  const again = await context.newPage();
  await open(again, memi, 'map');
  for (const one of [page, again]) {
    await expect(one.getByRole('button', { name: 'UMAP' })).toHaveAttribute('aria-pressed', 'true');
    await expect(one.getByRole('button', { name: 'Scopes' })).toHaveAttribute('aria-pressed', 'true');
    for (const name of ['Labels', 'Live']) await expect(one.getByRole('checkbox', { name })).not.toBeChecked();
    await expect(plot(one)).toBeVisible();
  }
});

test('Invalid map settings fall back', async ({ page, memi }) => {
  await fill(memi);
  await page.addInitScript(() => { for (const name of ['projection', 'color', 'labels', 'live']) localStorage.setItem(`memi.map.${name}`, 'sideways'); });
  await open(page, memi, 'map');
  await expect(plot(page)).toBeVisible();
  for (const name of ['PCA', 'Types']) await expect(page.getByRole('button', { name })).toHaveAttribute('aria-pressed', 'true');
  for (const name of ['Labels', 'Live']) await expect(page.getByRole('checkbox', { name })).toBeChecked();
});
