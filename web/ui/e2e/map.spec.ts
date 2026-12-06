import type { Locator, Page, Request } from '@playwright/test';
import { expect, screenshots, test } from './fixture';
import { decodeMap, fitViewport, groupRows, paletteColors, type Grouping, type MapResponse } from '../src/map';

// The real Embedding Atlas renderer needs WebGPU with shader-f16; see playwright.config.ts for the headed launch.
const needsGpu = 'The Map needs WebGPU: run this spec headed on a virtual display (see web/ui/playwright.config.ts)';

test.use({ mapData: true });

const plot = (page: Page) => page.locator('.map-plot');
const legend = (page: Page) => page.getByLabel('Legend');
const status = (page: Page) => page.getByRole('status', { name: 'Map status' });

type Rgb = [number, number, number];
const rgb = (color: string): Rgb => {
  const hex = color.match(/^#([0-9a-f]{6})$/i);
  if (hex) return [1, 3, 5].map((at) => parseInt(hex[1].slice(at - 1, at + 1), 16)) as Rgb;
  return color.match(/\d+(\.\d+)?/g)!.slice(0, 3).map(Number) as Rgb;
};

type Found = { count: number; x: number; y: number; best: { x: number; y: number } };

/**
 * Reads the rendered canvas: for each colour, how many pixels are that colour (alone or blended with the
 * canvas background), their centroid, and the pixel closest to the pure colour (the middle of a point).
 */
async function colors(page: Page, targets: string[]): Promise<Found[]> {
  const png = (await plot(page).screenshot()).toString('base64');
  return page.evaluate(async ({ png, targets }) => {
    const bitmap = await createImageBitmap(await (await fetch(`data:image/png;base64,${png}`)).blob());
    const canvas = new OffscreenCanvas(bitmap.width, bitmap.height);
    const context = canvas.getContext('2d')!;
    context.drawImage(bitmap, 0, 0);
    const { data, width, height } = context.getImageData(0, 0, bitmap.width, bitmap.height);
    const at = (x: number, y: number) => [data[(y * width + x) * 4], data[(y * width + x) * 4 + 1], data[(y * width + x) * 4 + 2]];
    const background = at(4, 4);
    const distance = (a: number[], b: number[]) => Math.hypot(a[0] - b[0], a[1] - b[1], a[2] - b[2]);
    const found = targets.map(() => ({ count: 0, x: 0, y: 0, best: { x: 0, y: 0 }, bestDistance: Infinity }));
    for (let y = 2; y < height - 2; y += 1) {
      for (let x = 2; x < width - 2; x += 1) {
        const pixel = at(x, y);
        if (distance(pixel, background) < 40) continue;
        targets.forEach((target, index) => {
          const color = target.split(',').map(Number);
          let nearest = Infinity;
          for (const alpha of [0.4, 0.6, 0.8, 1]) {
            nearest = Math.min(nearest, distance(pixel, color.map((value, i) => alpha * value + (1 - alpha) * background[i])));
          }
          if (nearest > 24) return;
          const entry = found[index];
          entry.count += 1; entry.x += x; entry.y += y;
          const exact = distance(pixel, color);
          if (exact < entry.bestDistance) { entry.bestDistance = exact; entry.best = { x, y }; }
        });
      }
    }
    return found.map(({ count, x, y, best }) => ({ count, x: count ? x / count : 0, y: count ? y / count : 0, best }));
  }, { png, targets: targets.map((target) => rgb(target).join(',')) });
}


const tokenColor = (page: Page, name: string) => page.evaluate((token) => {
  const probe = document.createElement('span');
  probe.style.color = `var(--${token})`;
  document.body.append(probe);
  const value = getComputedStyle(probe).color;
  probe.remove();
  return value;
}, name);

async function mapRows(page: Page, fixtureUrl: string, query?: string) {
  const response = await page.request.post(`${fixtureUrl}/api/map`, { data: query ? { query } : {} });
  expect(response.ok()).toBe(true);
  return decodeMap(await response.json() as MapResponse);
}

async function ready(page: Page, gpuErrors: string[]) {
  await expect.poll(async () => await plot(page).getAttribute('data-ready') === 'true' ? 'ready'
    : await page.getByText('The map renderer is unavailable').count() ? `unavailable: ${needsGpu}` : 'waiting', { timeout: 30_000 }).toBe('ready');
  await expect.poll(async () => {
    const [first] = await colors(page, ['0,0,0']).catch(() => [{ count: -1 }]);
    const any = await plot(page).screenshot().then((png) => png.length);
    return gpuErrors.length ? -1 : any > 3000 ? 1 : first.count >= 0 ? 0 : -1;
  }, { message: needsGpu, timeout: 30_000 }).toBeGreaterThan(0);
}

const legendItems = async (page: Page) => legend(page).locator('ul').first().locator('li').evaluateAll(
  (items) => items.map((item) => [...item.querySelectorAll('span:not(.swatch)')].map((span) => span.textContent).join(' ')));

function watch(page: Page) {
  const gpuErrors: string[] = [];
  page.on('console', (message) => {
    if (message.type() === 'error' && /WebGPU/.test(message.text())) gpuErrors.push(message.text());
  });
  const maps: Request[] = [];
  page.on('request', (request) => { if (request.url().endsWith('/api/map')) maps.push(request); });
  return { gpuErrors, maps };
}

const groupColors = (rows: Awaited<ReturnType<typeof mapRows>>['rows'], by: Grouping, theme: 'light' | 'dark' = 'light') => {
  const { groups } = groupRows(rows, by);
  return { groups, colors: groups.map((group) => paletteColors(theme)[group.color]) };
};

test('map_changes_projection_and_color_grouping', async ({ page, fixtureUrl }) => {
  const { gpuErrors, maps } = watch(page);
  const assets: { url: string; status: number; type: string }[] = [];
  page.on('response', (response) => {
    if (new URL(response.url()).pathname.startsWith('/assets/')) assets.push({ url: response.url(), status: response.status(), type: response.headers()['content-type'] ?? '' });
  });
  const api = await mapRows(page, fixtureUrl);
  expect(api.rows.length).toBeGreaterThan(60);
  await page.goto(`${fixtureUrl}/#map`);
  await expect(status(page)).toHaveText(`${api.rows.length} points, PCA of 32 components`);
  await ready(page, gpuErrors);
  await expect(plot(page)).toHaveAttribute('data-projection', 'pca');

  // The legend lists exactly the scopes of the response, with their counts, in the palette colours.
  let { groups, colors: swatches } = groupColors(api.rows, 'scope');
  await expect(legend(page).getByRole('heading', { name: 'Scope' })).toBeVisible();
  expect(await legendItems(page)).toEqual(groups.map((group) => `${group.label} ${group.count}`));
  let pca = await colors(page, swatches);
  pca.forEach((found, index) => expect(found.count, `${groups[index].label} is drawn`).toBeGreaterThan(10));

  // PCA positions: the view starts fitted to the decoded coordinates, so every row has a known pixel inside the plot,
  // the points span most of the plot along one axis, and each scope's strongest pixel sits on one of its own rows.
  const frame = (await page.locator('.map-frame').boundingBox())!, outer = (await plot(page).boundingBox())!;
  const [width, height] = [Math.floor(frame.width), Math.floor(frame.height)];
  const view = fitViewport(api.x, api.y, width, height);
  const perUnit = view.scale * Math.max(width, height) / 2;
  const expected = api.rows.map((_, i) => ({
    x: frame.x - outer.x + width / 2 + (api.x[i] - view.x) * perUnit, y: frame.y - outer.y + height / 2 - (api.y[i] - view.y) * perUnit,
  }));
  for (const point of expected) {
    expect(point.x).toBeGreaterThan(0); expect(point.x).toBeLessThan(outer.width);
    expect(point.y).toBeGreaterThan(0); expect(point.y).toBeLessThan(outer.height);
  }
  const extent = (values: number[]) => Math.max(...values) - Math.min(...values);
  expect(Math.max(extent(expected.map((p) => p.x)) / width, extent(expected.map((p) => p.y)) / height), 'the view fits the data').toBeGreaterThan(0.8);
  groups.forEach((group, index) => {
    const nearest = Math.min(...expected.flatMap((p, i) => api.rows[i].scope === group.label
      ? [Math.hypot(p.x - pca[index].best.x, p.y - pca[index].best.y)] : []));
    expect(nearest, `${group.label} is drawn at its PCA coordinates`).toBeLessThan(8);
  });

  // Color by kind regroups the same points.
  await page.getByLabel('Color by').selectOption('kind');
  await expect(plot(page)).toHaveAttribute('data-grouping', 'kind');
  ({ groups, colors: swatches } = groupColors(api.rows, 'kind'));
  await expect(legend(page).getByRole('heading', { name: 'Kind' })).toBeVisible();
  expect(await legendItems(page)).toEqual(groups.map((group) => `${group.label} ${group.count}`));
  await expect.poll(async () => (await colors(page, swatches)).every((found) => found.count > 5)).toBe(true);
  const requestsBefore = maps.length;

  // UMAP is computed in the browser from the components of the same response: no new request, new positions.
  await page.getByLabel('Projection').selectOption('umap');
  await expect(plot(page)).toHaveAttribute('data-projection', 'umap');
  await expect(status(page)).toHaveText(`${api.rows.length} points, UMAP of the PCA components`, { timeout: 60_000 });
  expect(maps.length).toBe(requestsBefore);
  await expect(plot(page)).toHaveAttribute('data-ready', 'true');
  await page.getByLabel('Color by').selectOption('scope');
  ({ groups, colors: swatches } = groupColors(api.rows, 'scope'));
  await expect.poll(async () => (await colors(page, swatches)).every((found) => found.count > 5)).toBe(true);
  const umap = await colors(page, swatches);
  const span = (values: number[]) => Math.max(...values) - Math.min(...values);
  const normal = (found: typeof pca, axis: 'x' | 'y') => found.map((f) => (f[axis] - Math.min(...found.map((g) => g[axis]))) / span(found.map((g) => g[axis])));
  const moved = Math.max(...(['x', 'y'] as const).flatMap((axis) => normal(pca, axis).map((v, i) => Math.abs(v - normal(umap, axis)[i]))));
  expect(moved, 'the scope centroids change with the projection').toBeGreaterThan(0.05);

  // Back in PCA the positions return.
  await page.getByLabel('Projection').selectOption('pca');
  await expect(status(page)).toHaveText(`${api.rows.length} points, PCA of 32 components`);
  await expect.poll(async () => {
    const again = await colors(page, swatches);
    return Math.max(...again.map((found, i) => Math.abs(found.x - pca[i].x) + Math.abs(found.y - pca[i].y)));
  }, { timeout: 10_000 }).toBeLessThan(6);

  // Clicking a point opens that memory's detail.
  const target = groups.findIndex((group) => group.label === 'work:security');
  const found = (await colors(page, swatches))[target];
  await plot(page).click({ position: found.best });
  await expect(page).toHaveURL(/#map\/.+/);
  const id = decodeURIComponent(new URL(page.url()).hash.slice('#map/'.length));
  const row = api.rows.find((candidate) => candidate.id === id)!;
  expect(row.scope).toBe('work:security');
  const detail = page.getByRole('complementary', { name: 'Memory detail' });
  await expect(detail.getByRole('heading', { name: row.summary })).toBeVisible();
  await expect(detail.getByText(row.scope, { exact: true })).toBeVisible();
  // The detail heading takes focus, but a pointer click paints no keyboard focus ring on it.
  const detailHeading = detail.getByRole('heading', { name: 'Memory detail' });
  await expect(detailHeading).toBeFocused();
  expect(await detailHeading.evaluate((element) => getComputedStyle(element).outlineStyle)).toBe('none');
  await expect(plot(page)).toHaveAttribute('data-projection', 'pca');
  await screenshots(page, 'map-pca-detail');
  await detail.getByRole('link', { name: 'Close' }).click();
  await expect(page).toHaveURL(/#map$/);
  expect(gpuErrors).toEqual([]);

  // The embedded server delivered the lazily loaded renderer chunk and the Atlas workers with script types. The UMAP
  // WebAssembly module ships inside that chunk as a data URL, so it needs no separate asset or MIME type.
  expect(assets.length).toBeGreaterThan(2);
  for (const asset of assets) {
    expect(asset.status, asset.url).toBe(200);
    expect(asset.type, asset.url).toMatch(asset.url.endsWith('.css') ? /^text\/css/ : /javascript/);
  }
  expect(assets.some((asset) => /\/assets\/react-[^/]+\.js$/.test(asset.url))).toBe(true);
});

async function run(page: Page, query: string, mode: string) {
  const form = page.getByRole('form', { name: 'Recall playground' });
  await form.getByLabel('Query').fill(query);
  await form.getByLabel('Mode').selectOption(mode);
  await form.getByLabel('Limit').fill('6');
  const response = page.waitForResponse((r) => r.url().endsWith('/api/recall'));
  await form.getByRole('button', { name: 'Run recall' }).click();
  const { results } = await (await response).json() as { results: { id: string }[] };
  await expect(page.getByRole('table', { name: 'Recall results' }).locator('tbody tr')).toHaveCount(results.length);
  return results.map((result) => result.id);
}

test('map_overlays_the_latest_playground_results', async ({ page, fixtureUrl }) => {
  const { gpuErrors, maps } = watch(page);
  await page.goto(`${fixtureUrl}/#recall`);
  const ids = await run(page, 'certificate rotation', 'hybrid');
  const api = await mapRows(page, fixtureUrl, 'certificate rotation');
  expect(api.query, 'the server places the query').toBeDefined();
  const shown = ids.filter((id) => api.rows.some((row) => row.id === id));
  expect(shown.length).toBeGreaterThan(2);

  const first = page.waitForRequest((request) => request.url().endsWith('/api/map'));
  await page.getByRole('navigation', { name: 'Views' }).getByRole('link', { name: 'Map' }).click();
  expect((await first).postDataJSON()).toEqual({ query: 'certificate rotation' });
  await ready(page, gpuErrors);
  await expect(status(page)).toHaveText(`${api.rows.length} points, PCA of 32 components`);
  await expect(legend(page).getByRole('heading', { name: 'Playground' })).toBeVisible();
  const overlay = legend(page).getByText('Latest recall results').locator('..');
  await expect(overlay).toContainText(String(shown.length));
  await expect(legend(page).getByText('Query: certificate rotation')).toBeVisible();

  const resultColor = await tokenColor(page, 'text'), queryColor = await tokenColor(page, 'bad');
  const swatches = groupColors(api.rows, 'scope').colors;
  const [results, query] = await colors(page, [resultColor, queryColor]);
  expect(results.count, 'result points are drawn').toBeGreaterThan(20);
  expect(query.count, 'the query marker is drawn').toBeGreaterThan(20);
  expect((await colors(page, swatches)).every((found) => found.count > 5)).toBe(true);
  await screenshots(page, 'map-pca-overlay');

  // UMAP keeps the same highlighted results but cannot place the query.
  const requests = maps.length;
  await page.getByLabel('Projection').selectOption('umap');
  await expect(status(page)).toHaveText(`${api.rows.length} points, UMAP of the PCA components`, { timeout: 60_000 });
  expect(maps.length).toBe(requests);
  await expect(overlay).toContainText(String(shown.length));
  await expect(legend(page).getByText('Query: certificate rotation')).toHaveCount(0);
  await expect(page.getByText('No query point in UMAP')).toBeVisible();
  // The screenshots above leave the page in the dark theme, so read the overlay colours again.
  const umapResult = await tokenColor(page, 'text'), umapQuery = await tokenColor(page, 'bad');
  await expect.poll(async () => (await colors(page, [umapResult]))[0].count).toBeGreaterThan(20);
  expect((await colors(page, [umapQuery]))[0].count, 'no query marker in UMAP').toBeLessThan(query.count / 4);
  await screenshots(page, 'map-umap-overlay');

  // The map follows the resolved theme: its colours and canvas change with the Dark choice.
  await page.getByLabel('Projection').selectOption('pca');
  await page.getByLabel('Theme').selectOption({ label: 'Dark' });
  await expect(plot(page)).toHaveAttribute('data-theme-resolved', 'dark');
  await expect.poll(async () => (await colors(page, groupColors(api.rows, 'scope', 'dark').colors)).every((found) => found.count > 5)).toBe(true);
  expect(await plot(page).evaluate((element) => getComputedStyle(element).backgroundColor)).toBe(await tokenColor(page, 'surface'));
  await page.getByLabel('Theme').selectOption({ label: 'Light' });
  await expect(plot(page)).toHaveAttribute('data-theme-resolved', 'light');
  await expect.poll(async () => (await colors(page, groupColors(api.rows, 'scope', 'light').colors)).every((found) => found.count > 5)).toBe(true);

  // A keyword run has no query vector: the map asks for none and says why there is no marker.
  await page.getByRole('navigation', { name: 'Views' }).getByRole('link', { name: 'Recall' }).click();
  const keywordIds = await run(page, 'guidance', 'keyword');
  expect(keywordIds.length).toBeGreaterThan(0);
  const second = page.waitForRequest((request) => request.url().endsWith('/api/map'));
  await page.getByRole('navigation', { name: 'Views' }).getByRole('link', { name: 'Map' }).click();
  expect((await second).postDataJSON()).toEqual({});
  await ready(page, gpuErrors);
  await expect(page.getByText('No query point: the latest recall used keyword mode.')).toBeVisible();
  await expect(legend(page).getByText(/^Query:/)).toHaveCount(0);
  await expect(legend(page).getByText('Latest recall results').locator('..')).toContainText(
    String(keywordIds.filter((id) => api.rows.some((row) => row.id === id)).length));
  expect(gpuErrors).toEqual([]);
});


const encode = (values: number[]) => Buffer.from(new Uint8Array(new Float32Array(values).buffer)).toString('base64');
const stub = (count: number, extra: (i: number) => number[] = () => []): MapResponse => ({
  rows: Array.from({ length: count }, (_, i) => ({ id: `stub${i}`, scope: 'work:platform', kind: 'note', state: 'live', summary: `Stub ${i}` })),
  component_dim: 2,
  xy_f32le: encode(Array.from({ length: count }, (_, i) => [i, (i * 7) % 5]).flat()),
  components_f32le: encode(Array.from({ length: count }, (_, i) => extra(i).length ? extra(i) : [i, (i * 7) % 5]).flat()),
});

test.describe('unavailable', () => {
  test.use({ mapData: false });

  test('map_handles_unavailable_data', async ({ page, fixtureUrl }) => {
    const { gpuErrors } = watch(page);
    // No usable embeddings: the empty text depends on the embedding status and never draws a point.
    await page.route('**/api/map', (route) => route.fulfill({ json: { rows: [], component_dim: 0, xy_f32le: '', components_f32le: '' } }));
    await page.goto(`${fixtureUrl}/#map`);
    await expect(page.getByText('No memories have a usable embedding.')).toBeVisible();
    await expect(plot(page)).toHaveCount(0);
    await expect(legend(page)).toHaveCount(0);
    await page.route('**/api/embeddings.status', (route) => route.fulfill({ json: {
      model: null, dims: null, endpoint: null, worker: 'disabled', embedded: 0, pending: 0, failed: 0, reembedding: false,
      last_success: null, last_error: null, consecutive_failures: 0, circuit: 'closed',
    } }));
    await page.reload();
    await expect(page.getByText('No embeddings are configured, so there is nothing to plot.')).toBeVisible();
    await page.unroute('**/api/embeddings.status');
    await page.route('**/api/embeddings.status', (route) => route.fulfill({ json: {
      model: 'fake', dims: 768, endpoint: 'http://fake/v1', worker: 'running', embedded: 2, pending: 5, failed: 1, reembedding: true,
      last_success: null, last_error: null, consecutive_failures: 0, circuit: 'closed',
    } }));
    await page.reload();
    await expect(page.getByText('Re-embedding is in progress (2 embedded, 5 pending, 1 failed).', { exact: false })).toBeVisible();

    // A failed request is reported, not hidden.
    await page.unroute('**/api/map');
    await page.route('**/api/map', (route) => route.fulfill({ status: 503, json: { error: { code: 'unavailable', message: 'store is busy', retryable: true } } }));
    await page.reload();
    await expect(page.getByRole('alert')).toHaveText('Could not load map: store is busy');

    // Too few points for UMAP: it says so and PCA stays usable.
    await page.unroute('**/api/map');
    await page.route('**/api/map', (route) => route.fulfill({ json: stub(3) }));
    await page.reload();
    await expect(status(page)).toHaveText('3 points, PCA of 2 components');
    await ready(page, gpuErrors);
    await page.getByLabel('Projection').selectOption('umap');
    await expect(page.getByRole('alert')).toHaveText('UMAP needs at least 4 points.');
    await expect(status(page)).toHaveAttribute('data-state', 'unavailable');
    await expect(plot(page)).not.toHaveAttribute('data-ready', 'true');
    await page.getByLabel('Projection').selectOption('pca');
    await ready(page, gpuErrors);
    await expect(status(page)).toHaveText('3 points, PCA of 2 components');

    // Embeddings that coincide: UMAP has nothing to separate.
    await page.unroute('**/api/map');
    await page.route('**/api/map', (route) => route.fulfill({ json: stub(5, () => [0.5, 0.5]) }));
    await page.reload();
    await page.getByLabel('Projection').selectOption('umap');
    await expect(page.getByRole('alert')).toHaveText('UMAP cannot separate points that have identical embeddings.');
    await page.getByLabel('Projection').selectOption('pca');
    await ready(page, gpuErrors);

    // A browser without WebGPU gets a plain statement, not a blank plot or a silent switch of views.
    await page.unroute('**/api/map');
    await page.addInitScript(() => Object.defineProperty(Navigator.prototype, 'gpu', { get: () => undefined }));
    await page.reload();
    await expect(page.getByRole('alert')).toHaveText('The map renderer is unavailable: it needs WebGPU with shader-f16 and this browser has no WebGPU; see docs/ui.md.');
    await expect(plot(page)).not.toHaveAttribute('data-ready', 'true');
    await page.getByLabel('Projection').selectOption('umap');
    await expect(page.getByRole('alert')).toHaveText('The map renderer is unavailable: it needs WebGPU with shader-f16 and this browser has no WebGPU; see docs/ui.md.');
    await expect(page.getByLabel('Projection')).toHaveValue('umap');
  });
});
