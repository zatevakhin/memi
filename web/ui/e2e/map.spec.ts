import type { Locator, Page, Request } from '@playwright/test';
import { expect, recallForm, screenshots, test } from './fixture';
import {
  decodeMap, decodeU32, fitViewport, groupRows, KIND_COLORS, OTHER, palette, paletteColors, SLATE, type Grouped, type Grouping, type MapResponse, type MapRow,
} from '../src/map';

test.use({ mapData: true });

const plot = (page: Page) => page.locator('.map-plot');
const legend = (page: Page) => page.getByLabel('Legend');
const labelsBox = (page: Page) => page.getByRole('checkbox', { name: 'Labels' });
/** Tests that sample plot pixels run with Labels off: label text would cover the points they read. */
const labelsOff = (page: Page) => page.addInitScript(() => localStorage.setItem('memi.map.labels', 'off'));
const status = (page: Page) => page.getByRole('status', { name: 'Map status' });

type Rgb = [number, number, number];
const rgb = (color: string): Rgb => {
  const hex = color.match(/^#([0-9a-f]{6})$/i);
  if (hex) return [1, 3, 5].map((at) => parseInt(hex[1].slice(at - 1, at + 1), 16)) as Rgb;
  return color.match(/\d+(\.\d+)?/g)!.slice(0, 3).map(Number) as Rgb;
};

type Found = { count: number; x: number; y: number; best: { x: number; y: number } };

/**
 * Reads the rendered canvas: for each colour, how many pixels are that colour, their centroid, and the
 * pixel closest to the pure colour (the middle of a point). The plot is flat, so colours are not blended.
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
          if (distance(pixel, color) > 12) return;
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

/** The plot pixel colours at the given positions (CSS pixels from the top left of the plot). */
async function sample(page: Page, points: { x: number; y: number }[]): Promise<Rgb[]> {
  const png = (await plot(page).screenshot()).toString('base64');
  return page.evaluate(async ({ png, points }) => {
    const bitmap = await createImageBitmap(await (await fetch(`data:image/png;base64,${png}`)).blob());
    const canvas = new OffscreenCanvas(bitmap.width, bitmap.height);
    const context = canvas.getContext('2d')!;
    context.drawImage(bitmap, 0, 0);
    return points.map(({ x, y }) => [...context.getImageData(Math.round(x), Math.round(y), 1, 1).data.slice(0, 3)] as [number, number, number]);
  }, { png, points });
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
  const response = await page.request.post(`${fixtureUrl}/ui/api/map`, { data: query ? { query } : {} });
  expect(response.ok()).toBe(true);
  return decodeMap(await response.json() as MapResponse);
}

/** How many pixels of the map canvas are painted; the canvas is transparent where nothing is drawn. */
const painted = (page: Page) => plot(page).locator('canvas').evaluate((canvas: HTMLCanvasElement) => {
  const { data } = canvas.getContext('2d')!.getImageData(0, 0, canvas.width, canvas.height);
  let count = 0;
  for (let i = 3; i < data.length; i += 4) if (data[i] > 0) count += 1;
  return count;
});

async function ready(page: Page) {
  await expect(plot(page)).toHaveAttribute('data-ready', 'true', { timeout: 30_000 });
  await expect.poll(() => painted(page).catch(() => 0), { timeout: 30_000 }).toBeGreaterThan(0);
}

/** The rows of the first legend list, as `label count`; the Other row reads `Other (N groups) count`. */
const legendItems = async (page: Page) => legend(page).locator('ul.legend-groups').first().locator(':scope > li').evaluateAll(
  (items) => items.map((item) => [...item.querySelectorAll('span:not(.swatch):not(.marker)')].map((span) => span.textContent).join(' ')));
const count = (value: number) => new Intl.NumberFormat('en-US').format(value);
const legendText = (grouped: Grouped) => [
  ...grouped.groups.map((group) => `${group.label} ${count(group.count)}`),
  ...(grouped.other.length ? [`Other (${grouped.other.length} groups) ${count(grouped.otherCount)}`] : []),
];

function watch(page: Page) {
  const maps: Request[] = [];
  page.on('request', (request) => { if (request.url().endsWith('/ui/api/map')) maps.push(request); });
  return { maps };
}

/**
 * The colours of a grouping as drawn in the page's current theme: `colors` has each named group's palette colour,
 * then `Other` in `--muted` when there is one; `drawn[category]` is the colour of a row's category.
 */
async function groupColors(page: Page, rows: MapRow[], by: Grouping) {
  const theme = await page.locator('html').getAttribute('data-theme') === 'dark' ? 'dark' : 'light';
  const grouped = groupRows(rows, by), muted = await tokenColor(page, 'muted');
  const drawn = [...paletteColors(theme), muted];
  return {
    grouped, groups: grouped.groups, muted, drawn,
    colors: [...grouped.groups.map((group) => drawn[group.color]), ...(grouped.other.length ? [muted] : [])],
  };
}
const near = (pixel: Rgb, color: string, within = 3) => Math.hypot(...rgb(color).map((v, k) => v - pixel[k]) as Rgb) < within;

test('map_changes_projection_and_color_grouping', async ({ page, fixtureUrl }) => {
  await labelsOff(page);
  const { maps } = watch(page);
  const assets: { url: string; status: number; type: string }[] = [];
  page.on('response', (response) => {
    if (new URL(response.url()).pathname.startsWith('/assets/')) assets.push({ url: response.url(), status: response.status(), type: response.headers()['content-type'] ?? '' });
  });
  const api = await mapRows(page, fixtureUrl);
  expect(api.rows.length).toBeGreaterThan(60);
  await page.goto(`${fixtureUrl}/#map`);
  await expect(status(page)).toHaveText(`${api.rows.length} points, PCA of 32 components`);
  await ready(page);
  await expect(plot(page)).toHaveAttribute('data-projection', 'pca');
  await expect(plot(page)).toHaveAttribute('data-grouping', 'group');

  // The default grouping is the scope group: the legend lists the groups of the response, largest first, with
  // their counts, in the palette colours.
  let { grouped, groups, colors: swatches, drawn } = await groupColors(page, api.rows, 'group');
  await expect(legend(page).getByRole('heading', { name: 'Scope group' })).toBeVisible();
  expect(await legendItems(page)).toEqual(legendText(grouped));
  expect(groups.map((group) => group.label)).toContain('work:');
  // A label ending in a colon is a picker group: the legend names the pattern it stands for.
  const prefix = [...grouped.groups, ...grouped.other].find((group) => group.label.endsWith(':'))!.label;
  await expect(legend(page).locator('.group-hint')).toHaveText(`${prefix} holds the ${prefix}* scopes.`);
  const pca = await colors(page, swatches);
  pca.forEach((found, index) => expect(found.count, `${groups[index]?.label ?? 'Other'} is drawn`).toBeGreaterThan(10));

  // PCA positions: the view starts fitted to the bulk of the decoded coordinates, so the rows inside it have a known
  // pixel in the plot, the points span most of the plot along one axis, and each group's strongest pixel sits on one
  // of its own rows.
  const frame = (await page.locator('.map-frame').boundingBox())!, outer = (await plot(page).boundingBox())!;
  const [width, height] = [Math.floor(frame.width), Math.floor(frame.height)];
  const view = fitViewport(api.x, api.y, width, height);
  const perUnit = view.scale * Math.max(width, height) / 2;
  const expected = api.rows.map((_, i) => ({
    x: frame.x - outer.x + width / 2 + (api.x[i] - view.x) * perUnit, y: frame.y - outer.y + height / 2 - (api.y[i] - view.y) * perUnit,
  }));
  const inside = expected.flatMap((p, i) => p.x > 2 && p.x < outer.width - 2 && p.y > 2 && p.y < outer.height - 2 ? [i] : []);
  expect(inside.length / expected.length, 'the bulk of the points is in view').toBeGreaterThan(0.9);
  const extent = (values: number[]) => Math.max(...values) - Math.min(...values);
  expect(Math.max(extent(inside.map((i) => expected[i].x)) / width, extent(inside.map((i) => expected[i].y)) / height), 'the view fits the data').toBeGreaterThan(0.8);
  groups.forEach((group, index) => {
    const nearest = Math.min(...inside.flatMap((i) => grouped.category[i] === group.color
      ? [Math.hypot(expected[i].x - pca[index].best.x, expected[i].y - pca[index].best.y)] : []));
    expect(nearest, `${group.label} is drawn at its PCA coordinates`).toBeLessThan(8);
  });
  // Every row in view is drawn where the decoded data puts it: the pixel there has a group colour, and the row's own
  // colour when no other point is within 6 px of it.
  let pixels = await sample(page, inside.map((i) => expected[i]));
  const alone = inside.flatMap((i, k) => inside.every((j) => j === i || Math.hypot(expected[i].x - expected[j].x, expected[i].y - expected[j].y) > 6) ? [k] : []);
  expect(alone.length, 'enough isolated points to check').toBeGreaterThan(10);
  for (const k of alone) expect(pixels[k], `row ${inside[k]} is drawn in its colour`).toEqual(rgb(drawn[grouped.category[inside[k]]]));
  pixels.forEach((pixel, k) => expect(drawn.some((color) => near(pixel, color)), `row ${inside[k]} is on a point`).toBe(true));

  // Hovering a point shows its summary in a plain tooltip; moving away hides it.
  const hovered = inside[alone[Math.floor(alone.length / 2)]];
  await page.mouse.move(outer.x + expected[hovered].x + 1, outer.y + expected[hovered].y + 1);
  await expect(page.getByRole('tooltip')).toHaveText(api.rows[hovered].summary);
  await page.mouse.move(outer.x + 2, outer.y + 2);
  await expect(page.getByRole('tooltip')).toHaveCount(0);

  // Color by kind regroups the same points.
  await page.getByLabel('Color by').selectOption('kind');
  await expect(plot(page)).toHaveAttribute('data-grouping', 'kind');
  const kind = await groupColors(page, api.rows, 'kind');
  await expect(legend(page).getByRole('heading', { name: 'Kind' })).toBeVisible();
  expect(await legendItems(page)).toEqual(legendText(kind.grouped));
  await expect(legend(page).locator('.group-hint')).toHaveCount(0);
  await expect.poll(async () => (await colors(page, kind.colors)).every((found) => found.count > 5)).toBe(true);
  const requestsBefore = maps.length;

  // UMAP is computed in the browser from the components of the same response: no new request, new positions.
  await page.getByLabel('Projection').selectOption('umap');
  await expect(plot(page)).toHaveAttribute('data-projection', 'umap');
  await expect(status(page)).toHaveText(`${api.rows.length} points, UMAP of the PCA components`, { timeout: 60_000 });
  expect(maps.length).toBe(requestsBefore);
  await expect(plot(page)).toHaveAttribute('data-ready', 'true');
  await page.getByLabel('Color by').selectOption('group');
  await expect.poll(async () => (await colors(page, swatches)).every((found) => found.count > 5)).toBe(true);
  const umap = await colors(page, swatches);
  const span = (values: number[]) => Math.max(...values) - Math.min(...values);
  const normal = (found: typeof pca, axis: 'x' | 'y') => found.map((f) => (f[axis] - Math.min(...found.map((g) => g[axis]))) / span(found.map((g) => g[axis])));
  const moved = Math.max(...(['x', 'y'] as const).flatMap((axis) => normal(pca, axis).map((v, i) => Math.abs(v - normal(umap, axis)[i]))));
  expect(moved, 'the group centroids change with the projection').toBeGreaterThan(0.05);

  // Back in PCA the positions return.
  await page.getByLabel('Projection').selectOption('pca');
  await expect(status(page)).toHaveText(`${api.rows.length} points, PCA of 32 components`);
  await expect.poll(async () => {
    const again = await colors(page, swatches);
    return Math.max(...again.map((found, i) => Math.abs(found.x - pca[i].x) + Math.abs(found.y - pca[i].y)));
  }, { timeout: 10_000 }).toBeLessThan(6);

  // Color by scope; clicking a point opens that memory's detail.
  await page.getByLabel('Color by').selectOption('scope');
  ({ grouped, groups, colors: swatches, drawn } = await groupColors(page, api.rows, 'scope'));
  await expect(legend(page).getByRole('heading', { name: 'Scope', exact: true })).toBeVisible();
  expect(await legendItems(page)).toEqual(legendText(grouped));
  const target = groups.findIndex((group) => group.label === 'work:security');
  expect(target).toBeGreaterThanOrEqual(0);
  let found: Found | undefined;
  await expect.poll(async () => { found = (await colors(page, swatches))[target]; return found.count; }).toBeGreaterThan(5);
  await plot(page).click({ position: found!.best });
  await expect(page).toHaveURL(/#map\/.+/);
  const id = decodeURIComponent(new URL(page.url()).hash.slice('#map/'.length));
  const row = api.rows.find((candidate) => candidate.id === id)!;
  expect(row.scope).toBe('work:security');
  const detail = page.getByRole('complementary', { name: 'Memory detail' });
  await expect(detail.locator('.memory-text').first()).toContainText(row.summary);
  await expect(detail.getByText(row.scope, { exact: true })).toBeVisible();
  // The detail heading takes focus, but a pointer click paints no keyboard focus ring on it.
  const detailHeading = detail.getByRole('heading', { name: 'Memory detail' });
  await expect(detailHeading).toBeFocused();
  expect(await detailHeading.evaluate((element) => getComputedStyle(element).outlineStyle)).toBe('none');
  await expect(plot(page)).toHaveAttribute('data-projection', 'pca');
  await detail.getByRole('link', { name: 'Close' }).click();
  await expect(page).toHaveURL(/#map$/);

  // Drag pans, the wheel zooms about the pointer, and the user's view survives a regroup. The drag is not a click.
  await page.setViewportSize({ width: 1440, height: 1000 });
  await page.getByLabel('Theme').selectOption({ label: 'Light' });
  await expect(plot(page)).toHaveAttribute('data-theme-resolved', 'light');
  await expect(plot(page)).toHaveAttribute('data-projection', 'pca');
  ({ grouped, drawn } = await groupColors(page, api.rows, 'scope'));
  let last = '';
  await expect.poll(async () => { const now = JSON.stringify(await plot(page).locator('canvas').boundingBox()); const same = now === last; last = now; return same; }).toBe(true);
  const box = (await plot(page).locator('canvas').boundingBox())!, top = (await plot(page).boundingBox())!;
  const offset = { x: box.x - top.x, y: box.y - top.y };
  const start = { x: box.x + box.width / 2, y: box.y + box.height / 2 };
  const fitted2 = fitViewport(api.x, api.y, Math.floor(box.width), Math.floor(box.height));
  const unit = fitted2.scale * Math.max(Math.floor(box.width), Math.floor(box.height)) / 2;
  const at = (i: number) => ({ x: offset.x + box.width / 2 + (api.x[i] - fitted2.x) * unit, y: offset.y + box.height / 2 - (api.y[i] - fitted2.y) * unit });
  const own = (i: number) => rgb(drawn[grouped.category[i]]);
  const isolated = api.rows.flatMap((_, i) => api.rows.every((__, j) => j === i || Math.hypot(at(i).x - at(j).x, at(i).y - at(j).y) > 40) ? [i] : []);
  expect(isolated.length).toBeGreaterThan(1);
  // The probe row ends up near the plot centre after the drag, so it stays inside the plot after the zoom as well.
  const middle = { x: offset.x + box.width / 2, y: offset.y + box.height / 2 };
  const probe = isolated.reduce((best, i) => Math.hypot(at(i).x + 80 - middle.x, at(i).y + 40 - middle.y) < Math.hypot(at(best).x + 80 - middle.x, at(best).y + 40 - middle.y) ? i : best);
  expect(Math.hypot(at(probe).x + 80 - middle.x, at(probe).y + 40 - middle.y)).toBeLessThan(Math.min(box.width, box.height) / 4);
  await page.mouse.move(start.x, start.y);
  await page.mouse.down();
  await page.mouse.move(start.x + 80, start.y + 40, { steps: 6 });
  await page.mouse.up();
  await expect(page).toHaveURL(/#map$/);
  const moved1 = { x: at(probe).x + 80, y: at(probe).y + 40 };
  await expect.poll(async () => (await sample(page, [moved1]))[0]).toEqual(own(probe));
  const factor = Math.exp(300 * 0.0015), centre = { x: box.width / 2 + offset.x, y: box.height / 2 + offset.y };
  await page.mouse.move(start.x, start.y);
  await page.mouse.wheel(0, -300);
  const zoomed = { x: centre.x + (moved1.x - centre.x) * factor, y: centre.y + (moved1.y - centre.y) * factor };
  await expect.poll(async () => (await sample(page, [zoomed]))[0]).toEqual(own(probe));
  await page.getByLabel('Color by').selectOption('kind');
  await expect(plot(page)).toHaveAttribute('data-grouping', 'kind');
  await expect.poll(async () => {
    const [pixel] = await sample(page, [zoomed]);
    return drawn.some((color) => near(pixel, color));
  }, { message: 'the view is kept after regrouping' }).toBe(true);

  // The canvas takes keyboard focus with a visible ring, and the arrow keys pan. Tab goes from the controls
  // (Projection, Color by, Labels, Fit all) to the canvas.
  await page.getByLabel('Color by').focus();
  await page.keyboard.press('Tab');
  await expect(labelsBox(page)).toBeFocused();
  await page.keyboard.press('Tab');
  await expect(page.getByRole('button', { name: 'Fit all' })).toBeFocused();
  await page.keyboard.press('Tab');
  const canvas = plot(page).locator('canvas');
  await expect(canvas).toBeFocused();
  expect(await canvas.evaluate((element) => getComputedStyle(element).outlineStyle)).toBe('solid');
  await page.keyboard.press('ArrowRight');
  await page.getByLabel('Color by').selectOption('scope');
  await expect.poll(async () => (await sample(page, [{ x: zoomed.x - 64, y: zoomed.y }]))[0]).toEqual(own(probe));

  // The embedded server delivered the lazily loaded canvas and UMAP chunks with script types. The UMAP WebAssembly
  // module ships inside the UMAP chunk as a data URL, so it needs no separate asset or MIME type. There is no
  // Atlas renderer chunk and no Atlas worker.
  expect(assets.length).toBeGreaterThan(2);
  for (const asset of assets) {
    expect(asset.status, asset.url).toBe(200);
    expect(asset.type, asset.url).toMatch(asset.url.endsWith('.css') ? /^text\/css/ : /javascript/);
  }
  expect(assets.some((asset) => /\/assets\/umap-[^/]+\.js$/.test(asset.url))).toBe(true);
  expect(assets.some((asset) => /worker|\/react-/.test(asset.url))).toBe(false);
});

async function run(page: Page, query: string, mode: string) {
  const recall = recallForm(page);
  await recall.query.fill(query);
  await recall.mode.selectOption(mode);
  await recall.limit('6');
  const response = page.waitForResponse((r) => r.url().endsWith('/ui/api/recall'));
  await recall.run.click();
  const { results } = await (await response).json() as { results: { id: string }[] };
  await expect(page.getByRole('table', { name: 'Recall results' }).locator('tbody tr')).toHaveCount(results.length);
  return results.map((result) => result.id);
}

test('map_overlays_the_latest_playground_results', async ({ page, fixtureUrl }) => {
  const { maps } = watch(page);
  await page.goto(`${fixtureUrl}/#recall`);
  const ids = await run(page, 'certificate rotation', 'hybrid');
  const api = await mapRows(page, fixtureUrl, 'certificate rotation');
  expect(api.query, 'the server places the query').toBeDefined();
  const shown = ids.filter((id) => api.rows.some((row) => row.id === id));
  expect(shown.length).toBeGreaterThan(2);

  const first = page.waitForRequest((request) => request.url().endsWith('/ui/api/map'));
  await page.getByRole('navigation', { name: 'Views' }).getByRole('link', { name: 'Map' }).click();
  expect((await first).postDataJSON()).toEqual({ query: 'certificate rotation' });
  await ready(page);
  await expect(status(page)).toHaveText(`${api.rows.length} points, PCA of 32 components`);
  await expect(legend(page).getByRole('heading', { name: 'Playground' })).toBeVisible();
  const overlay = legend(page).getByText('Latest recall results').locator('..');
  await expect(overlay).toContainText(String(shown.length));
  await expect(legend(page).getByText('Query: certificate rotation')).toBeVisible();

  const resultColor = await tokenColor(page, 'text'), queryColor = await tokenColor(page, 'bad');
  const swatches = (await groupColors(page, api.rows, 'group')).colors;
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
  await expect.poll(async () => (await colors(page, (await groupColors(page, api.rows, 'group')).colors)).every((found) => found.count > 5)).toBe(true);
  expect(await plot(page).evaluate((element) => getComputedStyle(element).backgroundColor)).toBe(await tokenColor(page, 'surface'));
  await page.getByLabel('Theme').selectOption({ label: 'Light' });
  await expect(plot(page)).toHaveAttribute('data-theme-resolved', 'light');
  await expect.poll(async () => (await colors(page, (await groupColors(page, api.rows, 'group')).colors)).every((found) => found.count > 5)).toBe(true);

  // Opened in the saved UMAP, the map asks for no query projection until PCA is shown.
  await page.getByLabel('Projection').selectOption('umap');
  await page.getByRole('navigation', { name: 'Views' }).getByRole('link', { name: 'Recall' }).click();
  const umapRequest = page.waitForRequest((request) => request.url().endsWith('/ui/api/map'));
  await page.getByRole('navigation', { name: 'Views' }).getByRole('link', { name: 'Map' }).click();
  expect((await umapRequest).postDataJSON()).toEqual({});
  await expect(status(page)).toHaveText(`${api.rows.length} points, UMAP of the PCA components`, { timeout: 60_000 });
  const pcaRequest = page.waitForRequest((request) => request.url().endsWith('/ui/api/map'));
  await page.getByLabel('Projection').selectOption('pca');
  expect((await pcaRequest).postDataJSON()).toEqual({ query: 'certificate rotation' });
  await ready(page);
  await expect(legend(page).getByText('Query: certificate rotation')).toBeVisible();

  // A keyword run has no query vector: the map asks for none and says why there is no marker.
  await page.getByRole('navigation', { name: 'Views' }).getByRole('link', { name: 'Recall' }).click();
  const keywordIds = await run(page, 'guidance', 'keyword');
  expect(keywordIds.length).toBeGreaterThan(0);
  const second = page.waitForRequest((request) => request.url().endsWith('/ui/api/map'));
  await page.getByRole('navigation', { name: 'Views' }).getByRole('link', { name: 'Map' }).click();
  expect((await second).postDataJSON()).toEqual({});
  await ready(page);
  await expect(page.getByText('No query point: the latest recall used keyword mode.')).toBeVisible();
  await expect(legend(page).getByText(/^Query:/)).toHaveCount(0);
  await expect(legend(page).getByText('Latest recall results').locator('..')).toContainText(
    String(keywordIds.filter((id) => api.rows.some((row) => row.id === id)).length));
});


const encode = (values: number[]) => Buffer.from(new Uint8Array(new Float32Array(values).buffer)).toString('base64');
const u32 = (values: number[]) => Buffer.from(new Uint8Array(new Uint32Array(values).buffer)).toString('base64');
const noTerms = (count: number) => ({ terms: [], row_terms_u32le: '', row_term_starts_u32le: count === 0 ? '' : u32(Array(count + 1).fill(0)) });
const stub = (count: number, extra: (i: number) => number[] = () => []): MapResponse => ({
  rows: Array.from({ length: count }, (_, i) => ({ id: `stub${i}`, scope: 'work:platform', kind: 'note', state: 'live', summary: `Stub ${i}` })),
  component_dim: 2,
  xy_f32le: encode(Array.from({ length: count }, (_, i) => [i, (i * 7) % 5]).flat()),
  components_f32le: encode(Array.from({ length: count }, (_, i) => extra(i).length ? extra(i) : [i, (i * 7) % 5]).flat()),
  ...noTerms(count),
});

test.describe('unavailable', () => {
  test.use({ mapData: false });

  test('map_handles_unavailable_data', async ({ page, fixtureUrl }) => {
        // No usable embeddings: the empty text depends on the embedding status and never draws a point.
    await page.route('**/ui/api/map', (route) => route.fulfill({ json: { rows: [], component_dim: 0, xy_f32le: '', components_f32le: '', ...noTerms(0) } }));
    await page.goto(`${fixtureUrl}/#map`);
    await expect(page.getByText('No memories have a usable embedding.')).toBeVisible();
    await expect(plot(page)).toHaveCount(0);
    await expect(legend(page)).toHaveCount(0);
    await page.route('**/ui/api/embeddings.status', (route) => route.fulfill({ json: {
      model: null, dims: null, endpoint: null, worker: 'disabled', embedded: 0, pending: 0, failed: 0, reembedding: false,
      last_success: null, last_error: null, consecutive_failures: 0, circuit: 'closed',
    } }));
    await page.reload();
    await expect(page.getByText('No embeddings are configured, so there is nothing to plot.')).toBeVisible();
    await page.unroute('**/ui/api/embeddings.status');
    await page.route('**/ui/api/embeddings.status', (route) => route.fulfill({ json: {
      model: 'fake', dims: 768, endpoint: 'http://fake/v1', worker: 'running', embedded: 2, pending: 5, failed: 1, reembedding: true,
      last_success: null, last_error: null, consecutive_failures: 0, circuit: 'closed',
    } }));
    await page.reload();
    await expect(page.getByText('Re-embedding is in progress (2 embedded, 5 pending, 1 failed).', { exact: false })).toBeVisible();

    // A failed request is reported, not hidden.
    await page.unroute('**/ui/api/map');
    await page.route('**/ui/api/map', (route) => route.fulfill({ status: 503, json: { error: { code: 'unavailable', message: 'store is busy', retryable: true } } }));
    await page.reload();
    await expect(page.getByRole('alert')).toHaveText('Could not load map: store is busy');

    // Too few points for UMAP: it says so and PCA stays usable.
    await page.unroute('**/ui/api/map');
    await page.route('**/ui/api/map', (route) => route.fulfill({ json: stub(3) }));
    await page.reload();
    await expect(status(page)).toHaveText('3 points, PCA of 2 components');
    await ready(page);
    await page.getByLabel('Projection').selectOption('umap');
    await expect(page.getByRole('alert')).toHaveText('UMAP needs at least 4 points.');
    await expect(status(page)).toHaveAttribute('data-state', 'unavailable');
    await expect(plot(page)).not.toHaveAttribute('data-ready', 'true');
    await page.getByLabel('Projection').selectOption('pca');
    await ready(page);
    await expect(status(page)).toHaveText('3 points, PCA of 2 components');

    // Embeddings that coincide: UMAP has nothing to separate.
    await page.unroute('**/ui/api/map');
    await page.route('**/ui/api/map', (route) => route.fulfill({ json: stub(5, () => [0.5, 0.5]) }));
    await page.reload();
    await page.getByLabel('Projection').selectOption('umap');
    await expect(page.getByRole('alert')).toHaveText('UMAP cannot separate points that have identical embeddings.');
    await page.getByLabel('Projection').selectOption('pca');
    await ready(page);
  });
});

/** Where each row is drawn with the initial fit (or Fit all), in CSS pixels from the top left of `.map-plot`, and which rows are in view. */
async function positions(page: Page, api: Awaited<ReturnType<typeof mapRows>>, all = false) {
  const frame = (await page.locator('.map-frame').boundingBox())!, outer = (await plot(page).boundingBox())!;
  const [width, height] = [Math.floor(frame.width), Math.floor(frame.height)];
  const view = fitViewport(api.x, api.y, width, height, { all });
  const perUnit = view.scale * Math.max(width, height) / 2;
  const at = api.rows.map((_, i) => ({
    x: frame.x - outer.x + width / 2 + (api.x[i] - view.x) * perUnit, y: frame.y - outer.y + height / 2 - (api.y[i] - view.y) * perUnit,
  }));
  const left = frame.x - outer.x, top = frame.y - outer.y;
  const isInside = (p: { x: number; y: number }) => p.x >= left && p.x <= left + width && p.y >= top && p.y <= top + height;
  return { at, width, height, isInside, inside: at.flatMap((p, i) => isInside(p) ? [i] : []) };
}

/** Waits until the canvas stops changing size (the plot height follows the viewport). */
async function settled(page: Page) {
  let last = '';
  await expect.poll(async () => {
    const now = JSON.stringify(await plot(page).locator('canvas').boundingBox());
    const same = now === last && now !== 'null';
    last = now;
    return same;
  }).toBe(true);
}

/** The bounding box of the painted canvas pixels, as a share of the canvas side on each axis. */
const paintedBox = (page: Page) => plot(page).locator('canvas').evaluate((canvas: HTMLCanvasElement) => {
  const { data, width, height } = canvas.getContext('2d')!.getImageData(0, 0, canvas.width, canvas.height);
  let [left, right, top, bottom] = [width, -1, height, -1];
  for (let y = 0; y < height; y += 1) {
    for (let x = 0; x < width; x += 1) {
      if (data[(y * width + x) * 4 + 3] === 0) continue;
      left = Math.min(left, x); right = Math.max(right, x); top = Math.min(top, y); bottom = Math.max(bottom, y);
    }
  }
  return { x: (right - left + 1) / width, y: (bottom - top + 1) / height };
});
const canvasImage = (page: Page) => plot(page).locator('canvas').evaluate((canvas: HTMLCanvasElement) => canvas.toDataURL());

const luminance = (color: string) => {
  const linear = rgb(color).map((n) => n / 255).map((n) => n <= 0.04045 ? n / 12.92 : ((n + 0.055) / 1.055) ** 2.4);
  return linear[0] * 0.2126 + linear[1] * 0.7152 + linear[2] * 0.0722;
};
const contrast = (a: string, b: string) => {
  const [x, y] = [luminance(a), luminance(b)];
  return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05);
};

/** Records, from the first render of each document, every projection, grouping and ready state of the plot. */
function recordDraws() {
  const seen: string[] = [];
  (window as unknown as { mapDraws: string[] }).mapDraws = seen;
  new MutationObserver(() => {
    const element = document.querySelector<HTMLElement>('.map-plot');
    if (!element) return;
    const state = `${element.dataset.projection}/${element.dataset.grouping}/${element.dataset.ready ?? 'waiting'}`;
    if (seen.at(-1) !== state) seen.push(state);
  }).observe(document, { subtree: true, childList: true, attributes: true, attributeFilter: ['data-projection', 'data-grouping', 'data-ready'] });
}
const draws = (page: Page) => page.evaluate(() => (window as unknown as { mapDraws: string[] }).mapDraws);
const saved = (page: Page) => page.evaluate(() => [localStorage.getItem('memi.map.projection'), localStorage.getItem('memi.map.color'), localStorage.getItem('memi.map.labels')]);

test('map_settings_survive_reload', async ({ page, context, fixtureUrl }) => {
  test.setTimeout(180_000);
  await context.addInitScript(recordDraws);
  const api = await mapRows(page, fixtureUrl);
  await page.goto(`${fixtureUrl}/#map`);
  await ready(page);
  // Nothing saved: PCA coloured by scope group, and nothing is written until the user changes a setting.
  await expect(plot(page)).toHaveAttribute('data-projection', 'pca');
  await expect(plot(page)).toHaveAttribute('data-grouping', 'group');
  expect(await saved(page)).toEqual([null, null, null]);
  await expect(labelsBox(page)).toBeChecked();

  await page.getByLabel('Projection').selectOption('umap');
  await page.getByLabel('Color by').selectOption('kind');
  await labelsBox(page).uncheck();
  await expect(status(page)).toHaveText(`${api.rows.length} points, UMAP of the PCA components`, { timeout: 60_000 });
  expect(await saved(page)).toEqual(['umap', 'kind', 'off']);

  // A reload and a new tab both start in UMAP coloured by kind: the plot never exists in PCA or another grouping.
  const second = await context.newPage();
  for (const [tab, open] of [[page, () => page.reload()], [second, () => second.goto(`${fixtureUrl}/#map`)]] as const) {
    await open();
    await expect(status(tab)).toHaveText(`${api.rows.length} points, UMAP of the PCA components`, { timeout: 60_000 });
    await ready(tab);
    await expect(tab.getByLabel('Projection')).toHaveValue('umap');
    await expect(tab.getByLabel('Color by')).toHaveValue('kind');
    await expect(labelsBox(tab)).not.toBeChecked();
    await expect(tab.locator('.map-labels, .map-label')).toHaveCount(0);
    await expect(legend(tab).getByRole('heading', { name: 'Kind' })).toBeVisible();
    const seen = await draws(tab);
    expect(seen.length).toBeGreaterThan(0);
    for (const state of seen) expect(state, `drawn states: ${seen.join(', ')}`).toMatch(/^umap\/kind\//);
  }
  await second.close();
});

test('invalid_map_settings_fall_back', async ({ page, context, fixtureUrl }) => {
  test.setTimeout(180_000);
  const errors: string[] = [];
  page.on('pageerror', (error) => errors.push(error.message));
  await page.addInitScript(() => {
    if (sessionStorage.getItem('seeded')) return;
    sessionStorage.setItem('seeded', '1');
    localStorage.setItem('memi.map.projection', 'tsne');
    localStorage.setItem('memi.map.color', 'colour');
    localStorage.setItem('memi.map.labels', 'maybe');
  });
  const api = await mapRows(page, fixtureUrl);
  await page.goto(`${fixtureUrl}/#map`);
  await ready(page);
  await expect(status(page)).toHaveText(`${api.rows.length} points, PCA of 32 components`);
  await expect(plot(page)).toHaveAttribute('data-projection', 'pca');
  await expect(plot(page)).toHaveAttribute('data-grouping', 'group');
  await expect(page.getByLabel('Projection')).toHaveValue('pca');
  await expect(page.getByLabel('Color by')).toHaveValue('group');
  await expect(labelsBox(page)).toBeChecked();
  await expect(legend(page).getByRole('heading', { name: 'Scope group' })).toBeVisible();
  expect(await legendItems(page)).toEqual(legendText(groupRows(api.rows, 'group')));
  // It keeps working: a change applies and replaces the unknown value.
  await page.getByLabel('Projection').selectOption('umap');
  await expect(status(page)).toHaveText(`${api.rows.length} points, UMAP of the PCA components`, { timeout: 60_000 });
  expect(await saved(page)).toEqual(['umap', 'colour', 'maybe']);

  // Storage that throws on every read and write: the defaults, and the controls still work.
  const blocked = await context.newPage();
  blocked.on('pageerror', (error) => errors.push(error.message));
  await blocked.addInitScript(() => {
    Storage.prototype.getItem = () => { throw new DOMException('blocked', 'SecurityError'); };
    Storage.prototype.setItem = () => { throw new DOMException('blocked', 'SecurityError'); };
  });
  await blocked.goto(`${fixtureUrl}/#map`);
  await ready(blocked);
  await expect(plot(blocked)).toHaveAttribute('data-projection', 'pca');
  await expect(plot(blocked)).toHaveAttribute('data-grouping', 'group');
  await blocked.getByLabel('Color by').selectOption('kind');
  await expect(plot(blocked)).toHaveAttribute('data-grouping', 'kind');
  await expect(legend(blocked).getByRole('heading', { name: 'Kind' })).toBeVisible();
  await blocked.close();
  expect(errors).toEqual([]);
});

test.describe('rework data', () => {
  // The rework scopes plus the Map topics; `mapData` also spreads the 22 base-seed near-duplicates into a cluster
  // instead of one stacked point of identical vectors far from every other memory.
  test.use({ mapData: true, reworkData: true });

  test('map_colours_stay_distinct_beyond_eight_groups', async ({ page, fixtureUrl }) => {
    test.setTimeout(240_000);
    await labelsOff(page);
    const api = await mapRows(page, fixtureUrl);
    await page.setViewportSize({ width: 1440, height: 1000 });
    await page.goto(`${fixtureUrl}/#map`);
    await ready(page);
    await page.getByLabel('Color by').selectOption('scope');
    await expect(plot(page)).toHaveAttribute('data-grouping', 'scope');
    await expect(legend(page).getByRole('heading', { name: 'Scope', exact: true })).toBeVisible();
    await settled(page);

    for (const theme of ['Light', 'Dark']) {
      await page.getByLabel('Theme').selectOption({ label: theme });
      await expect(plot(page)).toHaveAttribute('data-theme-resolved', theme.toLowerCase());
      const { grouped, colors: swatches, muted, drawn } = await groupColors(page, api.rows, 'scope');
      // The seven largest scopes have seven distinct non-grey colours; the rest share Other.
      expect(grouped.groups).toHaveLength(7);
      expect(grouped.other.length).toBeGreaterThan(5);
      const named = swatches.slice(0, 7);
      expect(new Set(named).size).toBe(7);
      expect(named).not.toContain(paletteColors(theme === 'Dark' ? 'dark' : 'light')[SLATE]);
      // Named colours have a hue; Other is the one grey.
      const chroma = (color: string) => Math.max(...rgb(color)) - Math.min(...rgb(color));
      for (const color of named) expect(chroma(color), `${color} is not grey`).toBeGreaterThan(48);
      expect(chroma(muted)).toBeLessThan(24);
      await expect.poll(async () => (await colors(page, swatches)).every((found) => found.count > 5)).toBe(true);
      // Other is the theme's --muted, at least 3:1 against the plot surface, in the legend and on the plot.
      const surface = await tokenColor(page, 'surface');
      expect(await plot(page).evaluate((element) => getComputedStyle(element).backgroundColor)).toBe(surface);
      expect(contrast(muted, surface), `${theme}: Other against the plot`).toBeGreaterThanOrEqual(3);
      expect(await legend(page).locator('.legend-other .swatch').evaluate((element) => getComputedStyle(element).backgroundColor)).toBe(muted);
      // Isolated rows of Other's scopes are drawn in that grey, and the named scopes' rows in their own colour.
      const { at, inside } = await positions(page, api);
      const alone = inside.filter((i) => inside.every((j) => j === i || Math.hypot(at[i].x - at[j].x, at[i].y - at[j].y) > 6));
      const pixels = await sample(page, alone.map((i) => at[i]));
      const otherRows = alone.filter((i) => grouped.category[i] === OTHER);
      expect(otherRows.length, 'isolated Other rows to check').toBeGreaterThan(3);
      alone.forEach((i, k) => expect(pixels[k], `row ${i}`).toEqual(rgb(drawn[grouped.category[i]])));
    }

    // The legend: one row per coloured scope, then Other with its count; the counts sum to the point count, and
    // nothing is clipped while Other is closed.
    const grouped = groupRows(api.rows, 'scope');
    expect(await legendItems(page)).toEqual(legendText(grouped));
    const numbers = (await legendItems(page)).map((item) => Number(item.split(' ').at(-1)!.replace(/,/g, '')));
    expect(numbers.reduce((sum, value) => sum + value, 0)).toBe(api.rows.length);
    await expect(status(page)).toHaveText(`${api.rows.length} points, PCA of 32 components`);
    expect(await legend(page).evaluate((element) => element.scrollHeight <= element.clientHeight)).toBe(true);
    const toggle = legend(page).getByRole('button', { name: `Other (${grouped.other.length} groups)` });
    const otherList = legend(page).getByRole('list', { name: 'Other groups' });
    await expect(toggle).toHaveAttribute('aria-expanded', 'false');
    await expect(otherList).toBeHidden();
    await screenshots(page, 'map-pca-scope');

    // Other expands in place from the keyboard: Enter opens, Escape closes and keeps focus on the button, Space opens.
    await toggle.focus();
    await page.keyboard.press('Enter');
    await expect(toggle).toHaveAttribute('aria-expanded', 'true');
    await expect(otherList).toBeVisible();
    expect(await otherList.locator('li').evaluateAll((items) => items.map((item) => item.textContent))).toEqual(
      grouped.other.map((group) => `${group.label}${count(group.count)}`));
    await page.keyboard.press('Escape');
    await expect(toggle).toHaveAttribute('aria-expanded', 'false');
    await expect(toggle).toBeFocused();
    await page.keyboard.press('Space');
    await expect(toggle).toHaveAttribute('aria-expanded', 'true');
    // Every scope is listed with its count: the coloured ones and Other's.
    const listed = [...await legendItems(page), ...await otherList.locator('li').evaluateAll((items) => items.map((item) =>
      [...item.querySelectorAll('span')].map((span) => span.textContent).join(' ')))];
    expect(listed).toHaveLength(grouped.groups.length + 1 + grouped.other.length);
    await screenshots(page, 'map-other-open');
    await expect(toggle).toHaveAttribute('aria-expanded', 'true');
  });

  test('map_kind_colours_are_fixed', async ({ page, fixtureUrl }) => {
    test.setTimeout(240_000);
    await labelsOff(page);
    const raw = await (await page.request.post(`${fixtureUrl}/ui/api/map`, { data: {} })).json() as MapResponse;
    const api = decodeMap(raw);
    const present = [...new Set(api.rows.map((row) => row.kind))].sort();
    expect(present.length, `kinds in the fixture: ${present.join(', ')}`).toBeGreaterThanOrEqual(4);
    // The same points with every kind renamed to the next present kind: the counts, and so the ranks, move to other kinds.
    const next = (kind: string) => present[(present.indexOf(kind) + 1) % present.length];
    const rotated = { ...raw, rows: raw.rows.map((row) => ({ ...row, kind: next(row.kind) })) } satisfies MapResponse;
    const ranks = (rows: MapRow[]) => groupRows(rows, 'kind').groups.map((group) => group.label);
    expect(ranks(rotated.rows), 'the rotation changes the legend order').not.toEqual(ranks(api.rows));

    await page.setViewportSize({ width: 1440, height: 1000 });
    await page.goto(`${fixtureUrl}/#map`);
    await ready(page);
    await page.getByLabel('Color by').selectOption('kind');
    await expect(plot(page)).toHaveAttribute('data-grouping', 'kind');

    for (const pass of ['stored', 'rotated'] as const) {
      if (pass === 'rotated') {
        await page.route('**/ui/api/map', (route) => route.fulfill({ json: rotated }));
        await page.reload();
        await ready(page);
        await expect(plot(page)).toHaveAttribute('data-grouping', 'kind');
      }
      const rows = pass === 'stored' ? api.rows : rotated.rows, shown = { ...api, rows };
      await expect(legend(page).getByRole('heading', { name: 'Kind' })).toBeVisible();
      await settled(page);
      for (const theme of ['light', 'dark'] as const) {
        await page.getByLabel('Theme').selectOption({ label: theme === 'dark' ? 'Dark' : 'Light' });
        await expect(plot(page)).toHaveAttribute('data-theme-resolved', theme);
        const colours = paletteColors(theme), fixed = (kind: string) => colours[KIND_COLORS[kind as keyof typeof KIND_COLORS]];
        const { grouped, muted } = await groupColors(page, rows, 'kind');
        // Every kind is listed with its count, largest first, and none is folded into Other.
        expect(grouped.other).toEqual([]);
        expect(await legendItems(page)).toEqual(legendText(grouped));
        await expect(legend(page).locator('.legend-other')).toHaveCount(0);
        // Each legend swatch is its kind's fixed colour: never the slate grey or the muted Other.
        const swatches = await legend(page).locator('ul.legend-groups').first().locator(':scope > li').evaluateAll((items) => items.map((item) =>
          [item.querySelector('.label')!.textContent!, getComputedStyle(item.querySelector('.swatch')!).backgroundColor] as const));
        expect(swatches.map(([kind]) => kind)).toEqual(grouped.groups.map((group) => group.label));
        for (const [kind, colour] of swatches) {
          expect(rgb(colour), `${pass} ${theme}: ${kind} swatch`).toEqual(rgb(fixed(kind)));
          expect(rgb(colour)).not.toEqual(rgb(colours[SLATE]));
          expect(rgb(colour)).not.toEqual(rgb(muted));
          expect(Math.max(...rgb(colour)) - Math.min(...rgb(colour)), `${kind} is not grey`).toBeGreaterThan(48);
        }
        // On the plot every kind is drawn in its fixed colour, and isolated points in their own kind's colour.
        await expect.poll(async () => (await colors(page, grouped.groups.map((group) => fixed(group.label)))).every((found) => found.count > 0)).toBe(true);
        const { at, inside } = await positions(page, shown);
        const alone = inside.filter((i) => inside.every((j) => j === i || Math.hypot(at[i].x - at[j].x, at[i].y - at[j].y) > 6));
        expect(new Set(alone.map((i) => rows[i].kind)).size, 'isolated points of several kinds').toBeGreaterThanOrEqual(3);
        const pixels = await sample(page, alone.map((i) => at[i]));
        alone.forEach((i, k) => expect(pixels[k], `${pass} ${theme}: row ${i} (${rows[i].kind})`).toEqual(rgb(fixed(rows[i].kind))));
      }
    }

    // Captures of the stored data coloured by kind in PCA, with the detail closed and open.
    await page.unroute('**/ui/api/map');
    await page.reload();
    await ready(page);
    await expect(plot(page)).toHaveAttribute('data-grouping', 'kind');
    await expect(plot(page)).toHaveAttribute('data-projection', 'pca');
    await screenshots(page, 'map-pca-kind');
    await page.setViewportSize({ width: 1440, height: 1000 });
    await page.getByLabel('Theme').selectOption({ label: 'Light' });
    await ready(page);
    await settled(page);
    const { at, inside } = await positions(page, api);
    const outer = (await plot(page).boundingBox())!;
    const pick = inside.find((i) => api.rows[i].kind === 'insight' && inside.every((j) => j === i || Math.hypot(at[i].x - at[j].x, at[i].y - at[j].y) > 8))
      ?? inside.find((i) => inside.every((j) => j === i || Math.hypot(at[i].x - at[j].x, at[i].y - at[j].y) > 8))!;
    expect(pick).toBeDefined();
    await page.mouse.click(outer.x + at[pick].x, outer.y + at[pick].y);
    await expect(page).toHaveURL(new RegExp(`#map/${encodeURIComponent(api.rows[pick].id)}$`));
    await expect(page.getByRole('complementary', { name: 'Memory detail' }).getByText(api.rows[pick].kind, { exact: true }).first()).toBeVisible();
    await settled(page);
    await screenshots(page, 'map-pca-kind-detail');
  });

  test('map_fits_the_plot_area', async ({ page, fixtureUrl }) => {
    test.setTimeout(300_000);
    const response = await page.request.post(`${fixtureUrl}/ui/api/map`, { data: {} });
    const raw = await response.json() as MapResponse;
    const real = decodeMap(raw);
    // The fixture's outlier probes are far from every topic in the embedding, but not on the first two PCA axes,
    // where a few points cannot carry much variance. The second pass adds three rows far outside the PCA extent.
    expect(real.rows.filter((row) => row.summary.startsWith('Outlier probe'))).toHaveLength(3);
    const far = (() => {
      const [minX, maxX] = [Math.min(...real.x), Math.max(...real.x)], [minY, maxY] = [Math.min(...real.y), Math.max(...real.y)];
      const [spanX, spanY] = [maxX - minX, maxY - minY];
      const extra = [[maxX + 4 * spanX, minY], [minX - 3 * spanX, maxY + 3 * spanY], [minX, minY - 5 * spanY]];
      const f32 = (values: ArrayLike<number>) => Buffer.from(new Uint8Array(Float32Array.from(values).buffer)).toString('base64');
      const rows = [...raw.rows, ...extra.map((_, k) => ({ id: `far${k}`, scope: 'global', kind: 'note', state: 'live', summary: `Far outlier ${k}` }))];
      const xy = [...Array.from(real.x, (x, i) => [x, real.y[i]]).flat(), ...extra.flat()];
      const components = [...real.components, ...extra.flatMap(([x, y]) => [x, y, ...Array(real.dim - 2).fill(0)])];
      const starts = [...decodeU32(raw.row_term_starts_u32le)];
      const row_term_starts_u32le = u32([...starts, ...extra.map(() => starts[starts.length - 1])]);
      return { ...raw, rows, xy_f32le: f32(xy), components_f32le: f32(components), row_term_starts_u32le } satisfies MapResponse;
    })();
    const fitAll = page.getByRole('button', { name: 'Fit all' });
    for (const pass of ['rework', 'far outliers'] as const) {
      if (pass === 'far outliers') await page.route('**/ui/api/map', (route) => route.fulfill({ json: far }));
      const api = pass === 'rework' ? real : decodeMap(far);
      const added = pass === 'rework' ? [] : [0, 1, 2].map((k) => real.rows.length + k);
      await page.setViewportSize({ width: 1440, height: 1000 });
      if (pass === 'rework') await page.goto(`${fixtureUrl}/#map`); else await page.reload();
      await expect(status(page)).toHaveText(`${api.rows.length} points, PCA of 32 components`, { timeout: 30_000 });
      await ready(page);
      for (const width of [1440, 1024]) {
        await page.setViewportSize({ width, height: 1000 });
        await settled(page);
        // The canvas fills the space below the toolbar down to the page gutter, and the main column beside the
        // 220px legend.
        const toolbar = (await page.locator('.toolbar').first().boundingBox())!;
        const box = (await plot(page).boundingBox())!, side = (await legend(page).boundingBox())!;
        expect(box.y - (toolbar.y + toolbar.height), 'the plot starts below the toolbar').toBeLessThanOrEqual(16);
        expect(Math.abs(box.y + box.height - (1000 - 24)), 'the plot reaches the bottom gutter').toBeLessThanOrEqual(1);
        expect(Math.abs(box.x - 16)).toBeLessThanOrEqual(1);
        expect(Math.abs(side.x - (box.x + box.width + 16))).toBeLessThanOrEqual(1);
        expect(Math.abs(side.width - 220)).toBeLessThanOrEqual(1);
        expect(Math.abs(side.x + side.width - (width - 16))).toBeLessThanOrEqual(1);

        // The bulk of the points (2nd to 98th percentile per axis) spans most of the canvas along one axis, in the
        // fit and in the drawn pixels; added far outliers are outside it.
        const bulk = await positions(page, api);
        expect(bulk.inside.length / api.rows.length).toBeGreaterThan(0.95);
        const extent = (values: number[]) => Math.max(...values) - Math.min(...values);
        expect(Math.max(extent(bulk.inside.map((i) => bulk.at[i].x)) / bulk.width, extent(bulk.inside.map((i) => bulk.at[i].y)) / bulk.height),
          `${pass}: the bulk spans the plot`).toBeGreaterThan(0.85);
        const painted = await paintedBox(page);
        expect(Math.max(painted.x, painted.y), `${pass}: drawn span ${JSON.stringify(painted)}`).toBeGreaterThan(0.85);
        for (const i of added) expect(bulk.isInside(bulk.at[i]), `row ${api.rows[i].id} is outside the first fit`).toBe(false);
        const first = await canvasImage(page);

        // Fit all: every point is inside the canvas and drawn.
        await expect(fitAll).toHaveAttribute('aria-pressed', 'false');
        await fitAll.click();
        await expect(fitAll).toHaveAttribute('aria-pressed', 'true');
        await expect(plot(page)).toHaveAttribute('data-fit', 'all');
        const all = await positions(page, api, true);
        expect(all.inside).toHaveLength(api.rows.length);
        await expect.poll(() => canvasImage(page)).not.toBe(first);
        const surface = await tokenColor(page, 'surface');
        for (const pixel of await sample(page, added.map((i) => all.at[i]))) expect(near(pixel, surface, 20), 'a far outlier is drawn').toBe(false);

        // Releasing it restores the first fit exactly.
        await fitAll.press('Space');
        await expect(fitAll).toHaveAttribute('aria-pressed', 'false');
        await expect(plot(page)).toHaveAttribute('data-fit', 'percentile');
        await expect.poll(() => canvasImage(page)).toBe(first);
      }
    }
    await page.unroute('**/ui/api/map');
    await page.setViewportSize({ width: 1440, height: 1000 });
    await page.reload();
    await ready(page);
    const api = real;

    // Captures: PCA by scope group (the default), UMAP, and PCA with the detail open.
    await screenshots(page, 'map-pca-group');
    await page.getByLabel('Projection').selectOption('umap');
    await expect(status(page)).toHaveText(`${api.rows.length} points, UMAP of the PCA components`, { timeout: 60_000 });
    await ready(page);
    await screenshots(page, 'map-umap');
    await page.getByLabel('Projection').selectOption('pca');
    await page.setViewportSize({ width: 1440, height: 1000 });
    await page.getByLabel('Theme').selectOption({ label: 'Light' });
    await ready(page);
    await settled(page);
    const { at, inside } = await positions(page, api);
    const outer = (await plot(page).boundingBox())!;
    const pick = inside.find((i) => api.rows[i].scope.startsWith('fleet:') && inside.every((j) => j === i || Math.hypot(at[i].x - at[j].x, at[i].y - at[j].y) > 8))!;
    expect(pick).toBeDefined();
    await page.mouse.click(outer.x + at[pick].x, outer.y + at[pick].y);
    await expect(page).toHaveURL(new RegExp(`#map/${encodeURIComponent(api.rows[pick].id)}$`));
    // With the detail beside it at 1440 the legend is a row above the plot, and the plot still reaches the gutter.
    await settled(page);
    const box = (await plot(page).boundingBox())!, row = (await legend(page).boundingBox())!;
    expect(row.y + row.height).toBeLessThanOrEqual(box.y);
    expect(Math.abs(box.y + box.height - (1000 - 24))).toBeLessThanOrEqual(1);
    expect(box.height).toBeGreaterThanOrEqual(480);
    await screenshots(page, 'map-detail');
  });
});

/** Cluster labels (add-memi-map-labels): the label data set is 3 regions of 2 blobs over the map data. */
test.describe('labels', () => {
  test.use({ mapData: true, labelData: true });

  const labels = (page: Page) => plot(page).locator('li.map-label');
  type Box = { id: string; level: number; text: string; x: number; y: number; width: number; height: number };
  const boxes = (page: Page) => labels(page).evaluateAll((items) => items.map((item) => {
    const at = item.getBoundingClientRect();
    return { id: (item as HTMLElement).dataset.cluster!, level: Number((item as HTMLElement).dataset.level), text: item.textContent!, x: at.x, y: at.y, width: at.width, height: at.height };
  })) as Promise<Box[]>;
  /** Waits until the labels stop moving, e.g. after a resize has been laid out and drawn. */
  async function stable(page: Page) {
    let before = '';
    await expect.poll(async () => { const now = JSON.stringify(await boxes(page)); const same = now === before; before = now; await page.waitForTimeout(250); return same; }, { timeout: 15_000 }).toBe(true);
  }
  const levels = async (page: Page) => [...new Set((await boxes(page)).map((box) => box.level))].sort();
  const words = async (page: Page) => (await boxes(page)).flatMap((box) => box.text.split(' '));

  /** The painted canvas pixels within `radius` CSS pixels of a viewport position. */
  const paintedNear = (page: Page, x: number, y: number, radius: number) => plot(page).locator('canvas').evaluate((canvas: HTMLCanvasElement, at) => {
    const rect = canvas.getBoundingClientRect(), ratio = canvas.width / rect.width;
    const left = Math.max(0, Math.round((at.x - rect.x - at.radius) * ratio)), top = Math.max(0, Math.round((at.y - rect.y - at.radius) * ratio));
    const size = Math.round(2 * at.radius * ratio);
    const { data } = canvas.getContext('2d')!.getImageData(left, top, Math.min(size, canvas.width - left), Math.min(size, canvas.height - top));
    let found = 0;
    for (let i = 3; i < data.length; i += 4) if (data[i] > 0) found += 1;
    return found;
  }, { x, y, radius });

  /** Every label box lies inside the plot, no two intersect, and each sits over drawn points. */
  async function expectPlaced(page: Page) {
    const area = (await plot(page).boundingBox())!, all = await boxes(page);
    for (const box of all) {
      expect(box.x, box.text).toBeGreaterThanOrEqual(area.x - 1);
      expect(box.y, box.text).toBeGreaterThanOrEqual(area.y - 1);
      expect(box.x + box.width, box.text).toBeLessThanOrEqual(area.x + area.width + 1);
      expect(box.y + box.height, box.text).toBeLessThanOrEqual(area.y + area.height + 1);
      expect(await paintedNear(page, box.x + box.width / 2, box.y + box.height / 2, 40), `${box.text} over its blob`).toBeGreaterThan(5);
    }
    for (const a of all) for (const b of all) {
      if (a === b) continue;
      const apart = a.x + a.width <= b.x || b.x + b.width <= a.x || a.y + a.height <= b.y || b.y + b.height <= a.y;
      expect(apart, `${a.text} and ${b.text} do not overlap`).toBe(true);
    }
  }

  const canvas = (page: Page) => plot(page).locator('canvas');
  /** Wheel zoom about a viewport position, in steps of 2.18 times. */
  async function zoomAt(page: Page, x: number, y: number, steps: number) {
    await page.mouse.move(x, y);
    for (let i = 0; i < Math.abs(steps); i += 1) { await page.mouse.wheel(0, steps > 0 ? -520 : 520); await page.waitForTimeout(150); }
  }
  const centre = (box: Box) => ({ x: box.x + box.width / 2, y: box.y + box.height / 2 });
  /** Drags the map so that a label's position is the middle of the plot. */
  async function centreOn(page: Page, box: Box) {
    const area = (await plot(page).boundingBox())!, from = centre(box);
    await page.mouse.move(from.x, from.y);
    await page.mouse.down();
    await page.mouse.move(area.x + area.width / 2, area.y + area.height / 2, { steps: 8 });
    await page.mouse.up();
    // The page handles the drag and the wheel events a frame later.
    await page.waitForTimeout(300);
  }
  /** Zooms in on a region: it is moved to the middle of the plot first, so its sub-labels stay inside. */
  async function zoomInOn(page: Page, box: Box) {
    await centreOn(page, box);
    const area = (await plot(page).boundingBox())!;
    await zoomAt(page, area.x + area.width / 2, area.y + area.height / 2, 2);
    return { x: area.x + area.width / 2, y: area.y + area.height / 2 };
  }
  /** A viewport position inside a label's box where a point is drawn: the pointer there picks that point. */
  const pointUnder = (page: Page, box: Box) => plot(page).locator('canvas').evaluate((canvas: HTMLCanvasElement, at) => {
    const rect = canvas.getBoundingClientRect(), ratio = canvas.width / rect.width;
    const left = Math.round((at.x - rect.x) * ratio), top = Math.round((at.y - rect.y) * ratio), width = Math.round(at.width * ratio), height = Math.round(at.height * ratio);
    const { data } = canvas.getContext('2d')!.getImageData(left, top, width, height);
    for (let i = 0; i < width * height; i += 1) if (data[i * 4 + 3] > 0) return { x: at.x + (i % width) / ratio, y: at.y + Math.floor(i / width) / ratio };
    return undefined;
  }, box);

  async function open(page: Page, fixtureUrl: string, width = 1440) {
    await page.setViewportSize({ width, height: 1000 });
    await page.goto(`${fixtureUrl}/#map`);
    await ready(page);
    await expect.poll(async () => (await boxes(page)).length, { timeout: 15_000 }).toBeGreaterThan(0);
  }

  test('map_labels_zoomed_out_show_broad_labels', async ({ page, fixtureUrl }) => {
    for (const width of [1440, 1024]) {
      await open(page, fixtureUrl, width);
      await page.setViewportSize({ width, height: 1000 });
      await expect.poll(() => levels(page)).toEqual([0]);
      await stable(page);
      const all = await boxes(page);
      expect(all.length).toBeGreaterThanOrEqual(2);
      expect(all.length).toBeLessThanOrEqual(12);
      // A label whose box would leave the plot is not drawn, so the narrow plot may lose a region at its edge.
      if (width === 1440) expect(await words(page)).toEqual(expect.arrayContaining(['harbor', 'orchard', 'foundry']));
      await expectPlaced(page);
    }
  });

  test('map_labels_zoomed_in_show_finer_labels', async ({ page, fixtureUrl }) => {
    await open(page, fixtureUrl);
    const broad = (await boxes(page)).find((box) => box.text.includes('harbor'))!;
    expect(broad.level).toBe(0);
    const at = await zoomInOn(page, broad);
    // The region's label is replaced by the labels of its two sub-clusters.
    await expect.poll(async () => (await boxes(page)).some((box) => box.level === 1)).toBe(true);
    const fine = await boxes(page);
    expect(fine.some((box) => box.text.includes('harbor') && box.level === 0)).toBe(false);
    const sub = fine.filter((box) => box.level === 1).map((box) => box.text).join(' ');
    expect(sub).toMatch(/tide|crane/);
    expect(sub).toMatch(/berth|pilot/);
    await expectPlaced(page);
    // Zooming back out restores the broad label.
    await zoomAt(page, at.x, at.y, -2);
    await expect.poll(async () => (await boxes(page)).some((box) => box.level === 0 && box.text.includes('harbor'))).toBe(true);
    await expect.poll(() => levels(page)).toEqual([0]);
    await expectPlaced(page);
  });

  /** The flat, token-coloured style of every label, in the page's current theme. */
  async function expectFlatLabels(page: Page) {
    const text = await tokenColor(page, 'text'), surface = await tokenColor(page, 'surface');
    const styles = await labels(page).evaluateAll((items) => items.map((item) => {
      const style = getComputedStyle(item);
      return {
        color: style.color, background: style.backgroundColor, border: style.borderTopWidth + style.borderRightWidth + style.borderBottomWidth + style.borderLeftWidth,
        shadow: style.boxShadow, textShadow: style.textShadow, radius: style.borderRadius, filter: style.filter, stroke: style.webkitTextStroke,
        events: style.pointerEvents, weight: style.fontWeight, size: style.fontSize, level: (item as HTMLElement).dataset.level, animation: style.animationName,
        transition: style.transitionProperty,
      };
    }));
    expect(styles.length).toBeGreaterThan(0);
    const luminance = ([r, g, b]: Rgb) => [r, g, b].map((n) => n / 255).map((n) => n <= 0.04045 ? n / 12.92 : ((n + 0.055) / 1.055) ** 2.4).reduce((sum, n, k) => sum + n * [0.2126, 0.7152, 0.0722][k], 0);
    const [a, b] = [luminance(rgb(text)), luminance(rgb(surface))];
    expect((Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05)).toBeGreaterThanOrEqual(4.5);
    for (const style of styles) {
      expect(style.color).toBe(text);
      expect(style.stroke).toBe(`3px ${surface}`);
      expect(style.background).toBe('rgba(0, 0, 0, 0)');
      expect(style.border).toBe('0px0px0px0px');
      expect([style.shadow, style.textShadow, style.filter]).toEqual(['none', 'none', 'none']);
      expect(style.radius).toBe('0px');
      expect(style.events).toBe('none');
      expect(style.animation).toBe('none');
      expect(style.transition).toBe('all');
      expect([style.weight, style.size]).toEqual(style.level === '0' ? ['600', '14px'] : ['400', '12px']);
    }
  }

  test('map_labels_use_theme_tokens', async ({ page, fixtureUrl }) => {
    await open(page, fixtureUrl);
    for (const choice of ['Light', 'Dark']) {
      await page.getByRole('combobox', { name: 'Theme', exact: true }).selectOption({ label: choice });
      await expect(page.locator('html')).toHaveAttribute('data-theme', choice.toLowerCase());
      await expectFlatLabels(page);
    }
    // Zoomed in, the finer labels have the same style.
    const region = (await boxes(page)).find((box) => box.text.includes('foundry'))!;
    await zoomInOn(page, region);
    await expect.poll(async () => (await boxes(page)).some((box) => box.level === 1)).toBe(true);
    await expectFlatLabels(page);
    // A label has no pointer events: clicking the point under it opens that memory.
    const target = (await boxes(page)).find((box) => box.level === 1)!;
    const at = (await pointUnder(page, target))!;
    expect(at).toBeDefined();
    await page.mouse.click(at.x, at.y);
    await expect(page).toHaveURL(/#map\/[^/]+$/);
    await expect(page.locator('.memory-layout.with-detail')).toBeVisible();
  });

  test('map_labels_follow_the_projection', async ({ page, fixtureUrl }) => {
    test.setTimeout(180_000);
    await open(page, fixtureUrl);
    const pca = (await boxes(page)).map((box) => `${box.id}:${Math.round(box.x)},${Math.round(box.y)}`).join(' ');
    await page.getByLabel('Projection').selectOption('umap');
    // No canvas, so no label, while UMAP runs.
    await expect(plot(page)).not.toHaveAttribute('data-ready', 'true');
    await expect(labels(page)).toHaveCount(0);
    await expect(plot(page)).toHaveAttribute('data-ready', 'true', { timeout: 120_000 });
    await expect.poll(async () => (await boxes(page)).length, { timeout: 15_000 }).toBeGreaterThan(0);
    await expect.poll(() => levels(page)).toEqual([0]);
    const umap = (await boxes(page)).map((box) => `${box.id}:${Math.round(box.x)},${Math.round(box.y)}`).join(' ');
    expect(umap).not.toBe(pca);
    await expectPlaced(page);
  });

  test('labels_checkbox_hides_and_shows_labels', async ({ page, fixtureUrl }) => {
    await page.goto(`${fixtureUrl}/#map`);
    await ready(page);
    await expect(labelsBox(page)).toBeChecked();
    await expect.poll(async () => (await boxes(page)).length).toBeGreaterThan(0);
    // The checkbox comes after Color by and before Fit all.
    const left = async (locator: Locator) => (await locator.boundingBox())!.x;
    expect(await left(page.getByLabel('Color by'))).toBeLessThan(await left(labelsBox(page)));
    expect(await left(labelsBox(page))).toBeLessThan(await left(page.getByRole('button', { name: 'Fit all' })));
    await labelsBox(page).uncheck();
    await expect(labels(page)).toHaveCount(0);
    await expect(page.locator('.map-labels')).toHaveCount(0);
    expect(await saved(page)).toEqual([null, null, 'off']);
    await labelsBox(page).check();
    await expect.poll(async () => (await boxes(page)).length).toBeGreaterThan(0);
    expect(await saved(page)).toEqual([null, null, 'on']);
  });

  test('map_labels_screenshots', async ({ page, fixtureUrl }) => {
    test.setTimeout(300_000);
    const api = await mapRows(page, fixtureUrl);
    const harbor = api.rows.find((row) => row.summary.startsWith('harbor') || row.summary.includes('tide'))!;
    await open(page, fixtureUrl);
    const reset = async () => {
      await canvas(page).focus();
      await page.keyboard.press('0');
      await expect.poll(() => levels(page)).toEqual([0]);
      await stable(page);
    };
    const check = async () => { await expect.poll(async () => (await boxes(page)).length).toBeGreaterThan(0); await expectFlatLabels(page); await expectPlaced(page); };
    await screenshots(page, 'map-labels-fit', { prepare: async () => { await reset(); await check(); } });
    await screenshots(page, 'map-labels-zoomed', {
      prepare: async () => {
        await reset();
        const broad = (await boxes(page)).find((box) => box.text.includes('foundry'))!;
        await zoomInOn(page, broad);
        await expect.poll(async () => (await boxes(page)).some((box) => box.level === 1)).toBe(true);
        await check();
      },
    });
    await page.goto(`${fixtureUrl}/#map/${encodeURIComponent(harbor.id)}`);
    await ready(page);
    await screenshots(page, 'map-labels-detail', { prepare: async () => { await expect(page.getByRole('heading', { name: 'Memory detail' }).or(page.locator('.memory-detail'))).toBeVisible(); await check(); } });
    await page.goto(`${fixtureUrl}/#map`);
    await page.getByLabel('Projection').selectOption('umap');
    await expect(plot(page)).toHaveAttribute('data-ready', 'true', { timeout: 120_000 });
    await screenshots(page, 'map-labels-umap', { prepare: async () => { await check(); } });
  });
});
