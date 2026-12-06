import type { Page } from '@playwright/test';
import { expect, screenshots, test } from './fixture';

// Hand-made records of the rework data set (seed_rework in tests/ui_browser_fixture.rs).
const hero = '01940000-0000-7000-8000-00000000a001';
const thor = (n: number) => `01940000-0000-7000-8000-00000000a${String(n).padStart(3, '0')}`;
const missing = '01940000-0000-7000-8000-0000000fffff';

test.use({ reworkData: true });

const panel = (page: Page) => page.getByRole('complementary', { name: 'Memory detail' });
const text = (page: Page) => panel(page).locator('.memory-text').first();
const group = (page: Page, name: string) => panel(page).getByRole('group', { name, exact: true });

async function read(page: Page, url: string, operation: string, data: object) {
  const response = await page.request.post(`${url}/api/${operation}`, { data });
  expect(response.ok()).toBe(true);
  return response.json();
}

/** The detail and the page: the detail is fully inside the viewport and the page does not scroll sideways. */
async function inView(page: Page) {
  const box = (await panel(page).boundingBox())!;
  const viewport = page.viewportSize()!;
  expect(box.y).toBeGreaterThanOrEqual(0);
  expect(box.x).toBeGreaterThanOrEqual(0);
  expect(box.y + box.height).toBeLessThanOrEqual(viewport.height + 0.5);
  expect(box.x + box.width).toBeLessThanOrEqual(viewport.width + 0.5);
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(viewport.width);
}

test('detail_puts_the_record_essentials_first', async ({ page, fixtureUrl }) => {
  const gets: object[] = [];
  page.on('request', (request) => { if (request.url().endsWith('/api/get')) gets.push(request.postDataJSON()); });
  await page.setViewportSize({ width: 1440, height: 1000 });
  await page.goto(`${fixtureUrl}/#memories/${hero}`);
  const record = (await read(page, fixtureUrl, 'get', { ids: [hero], include_forgotten: true })).memories[0];
  expect(record.pinned).toBe(true);
  expect(record.metadata.original_path).toBe('notes/fleet/thor/thor-53.md');
  await expect(text(page)).toHaveText(record.text);
  const essentials = panel(page).locator('.detail-essentials');
  await expect(essentials).toHaveText(`${record.scope}${record.kind}livePinnedimportance ${record.importance.toFixed(2)}`);
  await expect(panel(page).locator('.detail-dates')).toHaveText(`v${record.version}created ${record.created_at.slice(0, 10)}updated ${record.updated_at.slice(0, 10)}`);
  await expect(essentials.locator('.status')).toHaveAttribute('data-tone', 'ok');
  // Essentials precede the text, and the defaulted summary is not shown a second time.
  const above = await essentials.evaluate((node, after) => !!(node.compareDocumentPosition(after!) & Node.DOCUMENT_POSITION_FOLLOWING),
    await text(page).elementHandle());
  expect(above).toBe(true);
  await expect(panel(page).locator(':scope > .memory-text')).toHaveCount(1);
  await expect(panel(page).locator('.detail-summary')).toHaveCount(0);
  // Every metadata key as stored, in the order received; nested values as indented JSON.
  const source = panel(page).getByRole('region', { name: 'Source and metadata' });
  await expect(source.locator('dt')).toHaveText(['source', ...Object.keys(record.metadata)]);
  await expect(source.locator('dd').first()).toHaveText(record.source);
  for (const [key, value] of Object.entries(record.metadata)) {
    const cell = source.locator('.fields > div').filter({ has: page.getByText(key, { exact: true }) }).locator('dd');
    if (typeof value === 'string' || typeof value === 'number') await expect(cell).toHaveText(String(value));
    else await expect(cell.locator('pre')).toHaveText(JSON.stringify(value, null, 2));
  }
  // History, Usage and Embedding are closed.
  await expect(panel(page).locator('details.disclosure > summary')).toHaveText(['History (3 versions)', 'Usage', 'Embedding']);
  for (const details of await panel(page).locator('details.disclosure').all()) await expect(details).not.toHaveAttribute('open');
  // One read for the record and one no-touch batch for every linked and near-duplicate record.
  await expect(group(page, 'Supersedes').getByRole('link')).toHaveText('Thor uses the 560 driver from unstable for CUDA 12.4 support.');
  const related = [...record.links.outgoing.map((link: { to: string }) => link.to), ...record.links.incoming.map((link: { from: string }) => link.from),
    ...record.near_duplicates.map((item: { id: string }) => item.id)].sort();
  expect(gets.filter((body) => JSON.stringify(body) === JSON.stringify({ ids: related, include_forgotten: true }))).toHaveLength(1);
  expect(gets).toHaveLength(2);
  await screenshots(page, 'detail-memories-essentials');
});

test('detail_navigates_lineage_and_near_duplicates', async ({ page, fixtureUrl }) => {
  await page.setViewportSize({ width: 1440, height: 1000 });
  await page.goto(`${fixtureUrl}/#memories/${hero}`);
  const usage = (await read(page, fixtureUrl, 'get', { ids: [hero, thor(2)], include_forgotten: true })).memories
    .map((memory: { usage: object }) => memory.usage);
  await expect(text(page)).toContainText('Thor GPU driver pinned to 550');
  const labels = panel(page).locator('.relation h4');
  await expect(labels).toHaveText(['Supersedes (1)', 'Derived from (3)', 'Derived into (1)', 'depends_on (incoming) (1)', 'split_from (1)']);
  // One line per item: the linked summary, then scope, kind and state.
  await expect(group(page, 'Supersedes').locator('li .item-meta')).toHaveText('fleet:thor fact superseded');
  await expect(group(page, 'Derived from').locator('li')).toHaveCount(3);
  await expect(group(page, 'split_from').locator('li')).toHaveText('Thor host notes, part 1fleet:thor note live');
  await expect(group(page, 'depends_on (incoming)').locator('li .item-meta')).toHaveText('project:memi note live');
  const near = panel(page).getByRole('region', { name: /^Near-duplicates/ });
  await expect(near.locator('li')).toHaveText(/^0\.9\d\d Thor GPU driver pinned to 550 .*fleet:thor note live$/);

  const follow = async (link: ReturnType<Page['locator']>, id: string, expected: string) => {
    await link.click();
    await expect(page).toHaveURL(new RegExp(`#memories/${id}$`));
    await expect(text(page)).toContainText(expected);
    await page.goBack();
    await expect(page).toHaveURL(new RegExp(`#memories/${hero}$`));
    await expect(text(page)).toContainText('Thor GPU driver pinned to 550');
  };
  await follow(group(page, 'Supersedes').getByRole('link'), thor(2), 'Thor uses the 560 driver');
  await follow(group(page, 'Derived from').getByRole('link').first(), thor(3), 'Llama.cpp crashed on model load');
  await follow(group(page, 'Derived into').getByRole('link'), thor(8), 'GPU hosts keep a known-good driver');
  await follow(group(page, 'split_from').getByRole('link'), thor(6), 'Thor host notes, part 1: GPU');
  await follow(group(page, 'depends_on (incoming)').getByRole('link'), thor(9), 'The memi embedding endpoint');
  await follow(near.getByRole('link'), thor(7), 'and retest with the quantized gguf models');

  // Long groups show five items and `Show N more`; a purged source is its bare ID.
  const [big] = (await read(page, fixtureUrl, 'list', { scope: 'project:memi', text_contains: 'Recall tuning lessons', limit: 5 })).memories;
  await page.goto(`${fixtureUrl}/#memories/${big.id}`);
  await expect(panel(page).getByRole('heading', { name: 'Recall tuning lessons from the first month' })).toBeVisible();
  const sources = group(page, 'Derived from');
  await expect(panel(page).locator('.relation h4')).toHaveText(['Derived from (8)']);
  await expect(sources.locator('li')).toHaveCount(5);
  await sources.getByRole('button', { name: 'Show 3 more' }).click();
  await expect(sources.locator('li')).toHaveCount(8);
  await expect(sources.getByRole('link', { name: missing, exact: true })).toHaveClass('mono');
  await expect(sources.getByRole('link', { name: missing, exact: true })).toHaveAttribute('href', `#memories/${missing}`);

  // Following links read without touching usage, even after the two-second usage flush.
  await new Promise((resolve) => setTimeout(resolve, 2200));
  const after = (await read(page, fixtureUrl, 'get', { ids: [hero, thor(2)], include_forgotten: true })).memories
    .map((memory: { usage: object }) => memory.usage);
  expect(after).toEqual(usage);
});

test('detail_stays_visible_at_both_widths', async ({ page, fixtureUrl }) => {
  test.setTimeout(150_000);
  for (const width of [1440, 1024]) {
    await page.setViewportSize({ width, height: 900 });
    // Recall: open the last result of a long list.
    await page.goto(`${fixtureUrl}/#recall`);
    const form = page.getByRole('form', { name: 'Recall playground' });
    for (const scope of ['fleet:thor', 'project:memi']) await form.getByRole('checkbox', { name: scope, exact: true }).check();
    await form.getByLabel('Query').fill('thor driver memory embedding');
    await form.getByLabel('Limit').fill('40');
    await form.getByRole('button', { name: 'Run recall' }).click();
    const rows = page.getByRole('table', { name: 'Recall results' }).locator('tbody tr');
    await expect.poll(() => rows.count()).toBeGreaterThan(20);
    const last = rows.last().getByRole('link');
    await last.scrollIntoViewIfNeeded();
    const scrolled = await page.evaluate(() => window.scrollY);
    expect(scrolled).toBeGreaterThan(0);
    await last.click();
    await expect(panel(page).locator('.memory-text').first()).toBeVisible();
    await inView(page);
    expect(await page.evaluate(() => window.scrollY)).toBe(scrolled);
    // Focus moves to the detail heading on open.
    await expect(panel(page).getByRole('heading', { name: 'Memory detail' })).toBeFocused();
    if (width < 1200) {
      // The drawer covers part of the content: Tab and Shift+Tab stay inside it.
      await expect(panel(page).locator('details.disclosure > summary')).toHaveCount(3);
      for (let step = 0; step < 40; step += 1) {
        await page.keyboard.press('Tab');
        expect(await panel(page).evaluate((node) => node.contains(document.activeElement))).toBe(true);
      }
      await panel(page).getByRole('link', { name: 'Close' }).focus();
      await page.keyboard.press('Shift+Tab');
      expect(await panel(page).evaluate((node) => node.contains(document.activeElement))).toBe(true);
    }
    // Back closes it and returns focus to the opener, like Escape.
    await page.goBack();
    await expect(panel(page)).toHaveCount(0);
    await expect(last).toBeFocused();
    await last.click();
    await expect(panel(page).locator('.memory-text').first()).toBeVisible();
    await page.keyboard.press('Escape');
    await expect(panel(page)).toHaveCount(0);
    await expect(last).toBeFocused();

    // Map: open a point.
    await page.goto(`${fixtureUrl}/#map`);
    const plot = page.locator('.map-plot');
    await expect(plot).toHaveAttribute('data-ready', 'true', { timeout: 30_000 });
    const canvas = plot.locator('canvas');
    await expect.poll(async () => {
      const points = await canvas.evaluate((element: HTMLCanvasElement) => {
        const context = element.getContext('2d')!;
        const { data } = context.getImageData(0, 0, element.width, element.height);
        const scale = element.width / element.clientWidth, found: { x: number; y: number }[] = [];
        for (let y = 8; y < element.height - 8; y += 6) for (let x = 8; x < element.width - 8; x += 6) {
          if (data[(y * element.width + x) * 4 + 3] === 255) found.push({ x: x / scale, y: y / scale });
        }
        return found;
      });
      for (const point of points.slice(0, 40)) {
        await canvas.click({ position: point });
        if (page.url().includes('#map/')) return true;
      }
      return false;
    }).toBe(true);
    await expect(panel(page).locator('.memory-text').first()).toBeVisible();
    await inView(page);
    await page.keyboard.press('Escape');
    await expect(panel(page)).toHaveCount(0);
    await expect(canvas).toBeFocused();
  }
});

test.describe('detail screenshots', () => {
  test('detail_screenshots_from_memories_recall_and_map', async ({ page, fixtureUrl }) => {
    test.setTimeout(150_000);
    await page.goto(`${fixtureUrl}/#memories/${hero}`);
    await expect(text(page)).toBeVisible();
    await panel(page).locator('details.disclosure > summary').first().click();
    await panel(page).locator('.versions summary').first().click();
    await screenshots(page, 'detail-memories-history');
    await page.goto(`${fixtureUrl}/#recall`);
    const form = page.getByRole('form', { name: 'Recall playground' });
    await form.getByRole('checkbox', { name: 'fleet:thor', exact: true }).check();
    await form.getByLabel('Query').fill('thor gpu driver');
    await form.getByRole('button', { name: 'Run recall' }).click();
    await page.getByRole('table', { name: 'Recall results' }).locator(`a[href="#recall/${hero}"]`).click();
    await expect(text(page)).toContainText('Thor GPU driver pinned to 550');
    await screenshots(page, 'detail-recall');
    await page.goto(`${fixtureUrl}/#map/${hero}`);
    await expect(page.locator('.map-plot')).toHaveAttribute('data-ready', 'true', { timeout: 30_000 });
    await expect(text(page)).toContainText('Thor GPU driver pinned to 550');
    await screenshots(page, 'detail-map');
  });
});
