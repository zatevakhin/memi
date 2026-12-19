import type { Page } from '@playwright/test';
import { control, expect, recallForm, screenshots, test } from './fixture';

// Hand-made records of the rework data set (seed_rework in tests/ui_browser_fixture.rs).
const hero = '01940000-0000-7000-8000-00000000a001';
const rig6 = (n: number) => `01940000-0000-7000-8000-00000000a${String(n).padStart(3, '0')}`;
const missing = '01940000-0000-7000-8000-0000000fffff';

test.use({ reworkData: true });

const panel = (page: Page) => page.getByRole('complementary', { name: 'Memory detail' });
const text = (page: Page) => panel(page).locator('.memory-text').first();
const group = (page: Page, name: string) => panel(page).getByRole('group', { name, exact: true });

async function read(page: Page, url: string, operation: string, data: object) {
  const response = await page.request.post(`${url}/ui/api/${operation}`, { data });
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
  page.on('request', (request) => { if (request.url().endsWith('/ui/api/get')) gets.push(request.postDataJSON()); });
  await page.setViewportSize({ width: 1440, height: 1000 });
  await page.goto(`${fixtureUrl}/#memories/${hero}`);
  const record = (await read(page, fixtureUrl, 'get', { ids: [hero], include_forgotten: true })).memories[0];
  expect(record.pinned).toBe(true);
  expect(record.metadata.original_path).toBe('notes/fleet/rig6/rig6-53.md');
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
  await expect(group(page, 'Supersedes').getByRole('link')).toHaveText('Rig6 uses the 560 driver from unstable for CUDA 12.4 support.');
  const related = [...record.links.outgoing.map((link: { to: string }) => link.to), ...record.links.incoming.map((link: { from: string }) => link.from),
    ...record.near_duplicates.map((item: { id: string }) => item.id)].sort();
  expect(gets.filter((body) => JSON.stringify(body) === JSON.stringify({ ids: related, include_forgotten: true }))).toHaveLength(1);
  expect(gets).toHaveLength(2);
  await screenshots(page, 'detail-memories-essentials');
});

test('detail_navigates_lineage_and_near_duplicates', async ({ page, fixtureUrl }) => {
  await page.setViewportSize({ width: 1440, height: 1000 });
  await page.goto(`${fixtureUrl}/#memories/${hero}`);
  const usage = (await read(page, fixtureUrl, 'get', { ids: [hero, rig6(2)], include_forgotten: true })).memories
    .map((memory: { usage: object }) => memory.usage);
  await expect(text(page)).toContainText('Rig6 GPU driver pinned to 550');
  const labels = panel(page).locator('section[aria-labelledby="detail-links"] .relation h4');
  await expect(labels).toHaveText(['Supersedes (1)', 'Derived from (3)', 'Derived into (1)', 'depends_on (incoming) (1)', 'split_from (1)']);
  // One line per item: the linked summary, then scope, kind and state.
  await expect(group(page, 'Supersedes').locator('li .item-meta')).toHaveText('fleet:rig6 fact superseded');
  await expect(group(page, 'Derived from').locator('li')).toHaveCount(3);
  await expect(group(page, 'split_from').locator('li')).toHaveText('Rig6 host notes, part 1fleet:rig6 note live');
  await expect(group(page, 'depends_on (incoming)').locator('li .item-meta')).toHaveText('project:memi note live');
  const near = panel(page).getByRole('region', { name: /^Near-duplicates/ });
  await expect(near.locator('li')).toHaveText(/^0\.9\d\d Rig6 GPU driver pinned to 550 .*fleet:rig6 note live$/);

  const follow = async (link: ReturnType<Page['locator']>, id: string, expected: string) => {
    await link.click();
    await expect(page).toHaveURL(new RegExp(`#memories/${id}$`));
    await expect(text(page)).toContainText(expected);
    await page.goBack();
    await expect(page).toHaveURL(new RegExp(`#memories/${hero}$`));
    await expect(text(page)).toContainText('Rig6 GPU driver pinned to 550');
  };
  await follow(group(page, 'Supersedes').getByRole('link'), rig6(2), 'Rig6 uses the 560 driver');
  await follow(group(page, 'Derived from').getByRole('link').first(), rig6(3), 'Llama.cpp crashed on model load');
  await follow(group(page, 'Derived into').getByRole('link'), rig6(8), 'GPU hosts keep a known-good driver');
  await follow(group(page, 'split_from').getByRole('link'), rig6(6), 'Rig6 host notes, part 1: GPU');
  await follow(group(page, 'depends_on (incoming)').getByRole('link'), rig6(9), 'The memi embedding endpoint');
  await follow(near.getByRole('link'), rig6(7), 'and retest with the quantized gguf models');

  // Long groups show five items and `Show N more`; a purged source is its bare ID.
  const [big] = (await read(page, fixtureUrl, 'query', { scopes: ['project:memi'], text_contains: 'Recall tuning lessons', limit: 5 })).items;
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
  const after = (await read(page, fixtureUrl, 'get', { ids: [hero, rig6(2)], include_forgotten: true })).memories
    .map((memory: { usage: object }) => memory.usage);
  expect(after).toEqual(usage);
});

test('detail_stays_visible_at_both_widths', async ({ page, fixtureUrl }) => {
  test.setTimeout(150_000);
  for (const width of [1440, 1024]) {
    await page.setViewportSize({ width, height: 900 });
    // Recall: open the last result of a long list.
    await page.goto(`${fixtureUrl}/#recall`);
    const recall = recallForm(page);
    await recall.scopes(['fleet:rig6', 'project:memi']);
    await recall.query.fill('rig6 driver memory embedding');
    await recall.limit('40');
    await recall.run.click();
    const rows = page.getByRole('table', { name: 'Recall results' }).locator('tbody tr');
    await expect.poll(() => rows.count()).toBeGreaterThan(20);
    const last = rows.last().getByRole('link');
    await last.scrollIntoViewIfNeeded();
    expect(await page.evaluate(() => window.scrollY)).toBeGreaterThan(0);
    await last.click();
    await expect(panel(page).locator('.memory-text').first()).toBeVisible();
    await inView(page);
    // The side column can rewrap the ranked results and shift the scroll anchor.
    await expect(last).toBeInViewport({ ratio: 1 });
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
    const recall = recallForm(page);
    await recall.scopes(['fleet:rig6']);
    await recall.query.fill('rig6 gpu driver');
    await recall.run.click();
    await page.getByRole('table', { name: 'Recall results' }).locator(`a[href="#recall/${hero}"]`).click();
    await expect(text(page)).toContainText('Rig6 GPU driver pinned to 550');
    await screenshots(page, 'detail-recall');
    await page.goto(`${fixtureUrl}/#map/${hero}`);
    await expect(page.locator('.map-plot')).toHaveAttribute('data-ready', 'true', { timeout: 30_000 });
    await expect(text(page)).toContainText('Rig6 GPU driver pinned to 550');
    await screenshots(page, 'detail-map');
  });
});

test.describe('things', () => {
  test.use({ graphData: true });

  test('detail_opens_a_things_graph', async ({ page, fixtureUrl }) => {
    await page.setViewportSize({ width: 1440, height: 1000 });
    const [memory] = (await read(page, fixtureUrl, 'query', { scopes: ['fleet:node5'], text_contains: 'Release probe', limit: 5 })).items;
    await page.goto(`${fixtureUrl}/#memories/${memory.id}`);
    await expect(text(page)).toContainText('Release probe');
    const things = panel(page).locator('section[aria-labelledby="detail-things"]');
    await expect(group(page, 'mentions').getByRole('link')).toHaveText('pr:demo#1');
    const worked = group(page, 'worked_on (incoming)');
    await expect(worked.getByRole('link')).toHaveText('session:01abcdef-0000-4000-8000-000000000001');
    await expect(worked.locator('.item-meta')).toHaveText('operator 2026-11-01\u2013');
    await expect(things.getByRole('heading', { name: 'Things' })).toBeVisible();
    await screenshots(page, 'detail-things');
    await group(page, 'mentions').getByRole('link', { name: 'pr:demo#1' }).click();
    await expect(page).toHaveURL(/#graph\/pr:demo%231$/);
    await expect(page.locator('.graph-plot a.graph-thing[data-hop="0"]')).toHaveAttribute('data-id', 'pr:demo#1');
    await expect(page.locator('.graph-plot a.graph-node[data-id="' + memory.id + '"]')).toHaveCount(1);
  });
});

test('detail_follows_the_evidence_and_returns', async ({ page, fixtureUrl }) => {
  test.setTimeout(150_000);
  const ids = JSON.parse(await control(fixtureUrl, 'evidence')) as Record<string, string>;
  const requested: string[] = [];
  page.on('request', (request) => requested.push(request.url()));
  await page.setViewportSize({ width: 1440, height: 1000 });
  await page.goto(`${fixtureUrl}/#memories/${ids.insight}`);
  const evidence = panel(page).getByRole('region', { name: 'Evidence' });
  const row = (label: string) => evidence.locator('.fields > div').filter({ has: page.getByText(label, { exact: true }) }).locator('dd');

  // The insight: its support and the source that no longer backs it, with the reason.
  await expect(row('Support')).toHaveText('needs review');
  await expect(row('Recorded by')).toHaveText('Not recorded');
  const sources = panel(page).getByRole('region', { name: /^Insight sources/ });
  const old = sources.locator('li', { hasText: 'The ingest queue retains messages for 7 days' });
  await expect(old).toHaveAttribute('data-state', 'superseded');
  await expect(old).toContainText('no longer a live record');
  await expect(sources.locator('li', { hasText: 'Ingest queue alerts page' })).not.toHaveAttribute('data-reason', /.+/);
  await screenshots(page, 'detail-evidence-insight');

  // Follow the premise to the record that replaced it: its states and the reported reason name the chain.
  await old.getByRole('link').click();
  await expect(page).toHaveURL(new RegExp(`#memories/${ids.old}$`));
  await expect(text(page)).toHaveText('The ingest queue retains messages for 7 days');
  await expect(panel(page).locator('.detail-essentials .status')).toHaveText('superseded');
  await expect(row('Recorded by')).toHaveText('agent:planner');
  await expect(row('Origin')).toHaveText('observed');
  await expect(row('Observed')).toHaveText('2026-11-02T10:00:00Z');
  await expect(row('Recorded')).not.toHaveText('Not recorded');
  // References are plain, copyable text: not links, and never requested.
  const references = evidence.getByRole('group', { name: 'References' });
  await expect(references.locator('code')).toHaveText(['https://example.invalid/runbook#retention', 'ticket://OPS-4412']);
  await expect(references.getByRole('link')).toHaveCount(0);
  await expect(references).toContainText('Runbook retention section');
  await expect(references.getByRole('button', { name: 'Copy reference ticket://OPS-4412' })).toBeVisible();
  const replaced = group(page, 'Superseded by').getByRole('listitem');
  await expect(replaced).toContainText('The ingest queue retains messages for 14 days');
  await expect(replaced).toContainText('reported correction');
  await replaced.getByRole('link').click();
  await expect(page).toHaveURL(new RegExp(`#memories/${ids.new}$`));
  await expect(row('Change reason')).toHaveText('reported correction');
  await expect(row('Recorded by')).toHaveText('agent:reviewer');
  await expect(row('Origin')).toHaveText('user');
  await expect(row('Observed')).toHaveText('Not recorded');
  await expect(evidence).toContainText('No references');
  await screenshots(page, 'detail-evidence-correction');

  // Back retraces the chain to the original selection.
  await page.goBack();
  await expect(page).toHaveURL(new RegExp(`#memories/${ids.old}$`));
  await page.goBack();
  await expect(page).toHaveURL(new RegExp(`#memories/${ids.insight}$`));
  await expect(panel(page).getByRole('region', { name: /^Insight sources/ })).toBeVisible();
  await expect(row('Support')).toHaveText('needs review');
  expect(requested.filter((url) => url.includes('example.invalid') || url.includes('OPS-4412'))).toEqual([]);

  // A record with no attribution says so instead of guessing.
  await page.goto(`${fixtureUrl}/#memories/${ids.bare}`);
  await expect(row('Observed')).toHaveText('Not recorded');
  await expect(row('Origin')).toHaveText('Not recorded');
  await expect(evidence).toContainText('No references');
});

test('detail_marks_missing_evidence_unavailable', async ({ page, fixtureUrl }) => {
  await page.setViewportSize({ width: 1440, height: 1000 });
  const listed = await read(page, fixtureUrl, 'query', { scopes: ['project:memi'], text_contains: 'Recall tuning lessons', limit: 10 });
  const insight = listed.items.find((memory: { derived_from?: { id: string }[] }) => memory.derived_from?.some((source) => source.id === missing));
  expect(insight).toBeDefined();
  await page.goto(`${fixtureUrl}/#memories/${insight.id}`);
  const gone = panel(page).getByRole('region', { name: /^Insight sources/ }).locator(`li[data-state=purged]`);
  await expect(gone).toHaveCount(1);
  await expect(gone).toContainText('purged, unavailable');
  await expect(gone).toContainText('no longer a live record');
  await expect(gone.getByRole('link')).toHaveText(missing);
});

test('inspect_a_machine_and_its_history', async ({ page, fixtureUrl }) => {
  await page.setViewportSize({ width: 1440, height: 1000 });
  const seeded = JSON.parse(await control(fixtureUrl, 'domain')) as { second: string; note: string };
  const usage = async () => (await (await page.request.post(`${fixtureUrl}/ui/api/get`, { data: { ids: [seeded.second] } })).json()).memories[0].usage;
  const before = await usage();
  await page.goto(`${fixtureUrl}/#memories/${seeded.second}`);
  const detail = panel(page);
  await expect(detail.getByRole('heading', { name: 'Memory detail' })).toBeFocused();
  // Current values, the definition revision and the authored note once.
  await expect(detail.locator('[data-field=capacity] dd')).toHaveText('128');
  await expect(detail.locator('[data-field=host] dd')).toHaveText('host:rig9');
  await expect(detail.getByText('Definition revision')).toBeVisible();
  await expect(detail.locator('.detail-essentials')).toContainText('type machine');
  await expect(detail.getByText(seeded.note, { exact: true }).filter({ visible: true })).toHaveCount(1);
  const rendering = detail.locator('details.disclosure').filter({ has: page.locator('summary', { hasText: 'Derived rendering' }) });
  await rendering.locator('summary').click();
  await expect(rendering.locator('pre')).toContainText('capacity: 128');
  await expect(rendering.locator('pre')).not.toContainText(seeded.note);
  // The earlier capacity is in the history, not in the current fields.
  const history = detail.locator('details.disclosure').filter({ has: page.locator('summary', { hasText: /^History/ }) });
  await expect(history.locator('summary').first()).toHaveText('History (2 versions)');
  await history.locator('summary').first().click();
  await history.locator('summary').filter({ hasText: /^v1 / }).click();
  await expect(history.getByLabel('Fields in v1')).toContainText('64');
  await expect(history.getByLabel('Fields in v1')).not.toContainText('128');
  await expect(history.getByText('field capacity in v2')).toBeVisible();
  await expect(history.locator('.fields').filter({ hasText: 'field capacity in v2' })).toContainText('64 \u2192 128');
  // The projected relation names its supporting record apart from manual links.
  const projected = detail.getByRole('region', { name: /^Projected relations/ });
  await expect(projected).toContainText('host:rig9 located_at place:de/berlin');
  await expect(projected).toContainText('this record');
  await expect(projected.getByRole('link', { name: 'host:rig9' })).toHaveAttribute('href', '#graph/host:rig9');
  await expect(detail.getByRole('region', { name: 'Links' })).toContainText('No links');
  await screenshots(page, 'detail-machine');
  // Reading the history and its supporters recorded no access (the default server flushes usage every two seconds).
  await new Promise((resolve) => setTimeout(resolve, 2200));
  expect(await usage()).toEqual(before);
});
