import type { Locator, Page } from '@playwright/test';
import { control, expect, recallForm, screenshots, test } from './fixture';
import { KIND_COLORS, paletteColors, SLATE } from '../src/map';

// Hand-made records of the rework data set and the centres of the graph data set (tests/ui_browser_fixture.rs).
const hero = '01940000-0000-7000-8000-00000000a001';
const rig6 = (n: number) => `01940000-0000-7000-8000-00000000a${String(n).padStart(3, '0')}`;
const missing = '01940000-0000-7000-8000-0000000fffff';
/** `project:dotfiles`: 12 `depends_on` neighbours with 3 more each, 49 memories within two hops. */
const capped = '01940000-0000-7000-8000-0000000000d8';
/** `project:homelab`: 7 memories within two hops, one link to `fleet:node1`. */
const small = '01940000-0000-7000-8000-0000000000e9';

test.use({ reworkData: true, graphData: true });

const panel = (page: Page) => page.getByRole('complementary', { name: 'Memory detail' });
const plot = (page: Page) => page.locator('.graph-plot');
const nodes = (page: Page) => plot(page).locator('.graph-node');
const node = (page: Page, id: string) => plot(page).locator(`.graph-node[data-id="${id}"]`);
const centre = (page: Page) => plot(page).locator('a.graph-node[data-hop="0"]');
const counts = (page: Page) => page.locator('.graph-counts');
const legend = (page: Page) => page.locator('.graph-legend');
const more = (page: Page) => page.locator('details.graph-more');

async function ready(page: Page, id: string) {
  await expect(plot(page)).toHaveAttribute('data-state', 'ready');
  await expect(centre(page)).toHaveAttribute('data-id', id);
}

async function read(page: Page, url: string, operation: string, data: object) {
  const response = await page.request.post(`${url}/ui/api/${operation}`, { data });
  expect(response.ok()).toBe(true);
  return response.json();
}

/** The middle of each node's square, by ID. */
async function positions(page: Page) {
  return plot(page).locator('.graph-node').evaluateAll((items) => Object.fromEntries(items.map((item) => {
    const box = (item.querySelector('.graph-square') as SVGGraphicsElement).getBBox();
    return [item.getAttribute('data-id')!, [Math.round(box.x + box.width / 2), Math.round(box.y + box.height / 2)]];
  })));
}

/** The `get` requests of the page. */
function gets(page: Page) {
  const bodies: { ids: string[] }[] = [];
  page.on('request', (request) => { if (request.url().endsWith('/ui/api/get')) bodies.push(request.postDataJSON()); });
  return bodies;
}

test('graph_opens_centred_and_recentres', async ({ page, fixtureUrl }) => {
  await page.setViewportSize({ width: 1440, height: 1000 });
  await page.goto(`${fixtureUrl}/#memories`);
  await page.getByRole('navigation', { name: 'Views' }).getByRole('link', { name: 'Graph' }).click();
  await expect(page).toHaveURL(/#graph$/);
  await expect(page.locator('.shell nav [aria-current=page]')).toHaveText('Graph');
  await expect(page.locator('main')).toContainText('Open a memory and choose Show graph to centre the graph on it.');
  await expect(page.locator('main p')).toHaveCount(1);
  await expect(plot(page)).toHaveCount(0);
  await expect(legend(page)).toHaveCount(0);
  await screenshots(page, 'graph-empty');

  // Show graph in the Memories detail: centred on the record, its detail beside the graph.
  await page.goto(`${fixtureUrl}/#memories/${hero}`);
  await panel(page).getByRole('link', { name: 'Show graph' }).click();
  await expect(page).toHaveURL(new RegExp(`#graph/${hero}/${hero}$`));
  await ready(page, hero);
  await expect(panel(page).locator('.memory-text').first()).toContainText('Rig6 GPU driver pinned to 550');
  await expect(page.locator('.graph-centre')).toContainText('Rig6 GPU driver pinned to 550');
  // Inside the Graph the detail's items change the detail without recentring.
  await expect(panel(page).getByRole('group', { name: 'Supersedes', exact: true }).getByRole('link')).toHaveAttribute('href', `#graph/${hero}/${rig6(2)}`);
  await screenshots(page, 'graph-hero-detail');

  // Close: the detail closes and focus returns to the centre node.
  await panel(page).getByRole('link', { name: 'Close' }).click();
  await expect(page).toHaveURL(new RegExp(`#graph/${hero}$`));
  await expect(panel(page)).toHaveCount(0);
  await expect(centre(page)).toBeFocused();
  await screenshots(page, 'graph-hero');

  // A click on a neighbour recentres with the detail still closed, focus on the new centre.
  await node(page, rig6(9)).locator('.graph-square').click();
  await expect(page).toHaveURL(new RegExp(`#graph/${rig6(9)}$`));
  await ready(page, rig6(9));
  await expect(centre(page)).toBeFocused();
  await expect(panel(page)).toHaveCount(0);
  // Enter on another focused node recentres too.
  await node(page, rig6(3)).focus();
  await page.keyboard.press('Enter');
  await expect(page).toHaveURL(new RegExp(`#graph/${rig6(3)}$`));
  await ready(page, rig6(3));
  await expect(centre(page)).toBeFocused();
  // The centre node opens its detail.
  await centre(page).locator('.graph-square').click();
  await expect(page).toHaveURL(new RegExp(`#graph/${rig6(3)}/${rig6(3)}$`));
  await expect(panel(page).locator('.memory-text').first()).toContainText('Llama.cpp crashed on model load');
  await expect(panel(page).getByRole('heading', { name: 'Memory detail' })).toBeFocused();
  // Back first closes the detail, then restores the previous centre.
  await page.goBack();
  await expect(page).toHaveURL(new RegExp(`#graph/${rig6(3)}$`));
  await expect(panel(page)).toHaveCount(0);
  await expect(centre(page)).toBeFocused();
  await page.goBack();
  await expect(page).toHaveURL(new RegExp(`#graph/${rig6(9)}$`));
  await ready(page, rig6(9));
  await expect(centre(page)).toBeFocused();
});

test('graph_detail_follows_the_page_width', async ({ page, fixtureUrl }) => {
  await page.setViewportSize({ width: 1440, height: 1000 });
  await page.goto(`${fixtureUrl}/#memories/${hero}`);
  await panel(page).getByRole('link', { name: 'Show graph' }).click();
  await ready(page, hero);
  // 1440: a side column beside the whole graph; the legend is a row above the plot.
  let box = (await plot(page).boundingBox())!, side = (await panel(page).boundingBox())!, key = (await legend(page).boundingBox())!;
  expect(box.x + box.width).toBeLessThanOrEqual(side.x);
  expect(key.y + key.height).toBeLessThanOrEqual(box.y);
  expect(await panel(page).evaluate((element) => getComputedStyle(element).position)).toBe('sticky');

  await page.setViewportSize({ width: 1024, height: 900 });
  await page.goto(`${fixtureUrl}/#memories/${hero}`);
  await panel(page).getByRole('link', { name: 'Show graph' }).click();
  await ready(page, hero);
  // 1024: an overlay drawer over the right of the plot; the legend is a column right of the plot.
  box = (await plot(page).boundingBox())!; side = (await panel(page).boundingBox())!; key = (await legend(page).boundingBox())!;
  expect(await panel(page).evaluate((element) => getComputedStyle(element).position)).toBe('fixed');
  expect(side.x).toBeLessThan(box.x + box.width);
  expect(key.x).toBeGreaterThanOrEqual(box.x + box.width);
  await expect(panel(page).getByRole('heading', { name: 'Memory detail' })).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(page).toHaveURL(new RegExp(`#graph/${hero}$`));
  await expect(panel(page)).toHaveCount(0);
  await expect(centre(page)).toBeFocused();
  await node(page, rig6(4)).locator('.graph-square').click();
  await expect(page).toHaveURL(new RegExp(`#graph/${rig6(4)}$`));
  await ready(page, rig6(4));
  await expect(panel(page)).toHaveCount(0);
});

test('graph_shows_two_hops_and_caps_the_rest', async ({ page, fixtureUrl }) => {
  test.setTimeout(150_000);
  await page.setViewportSize({ width: 1440, height: 1000 });
  const requests = gets(page);
  await page.goto(`${fixtureUrl}/#graph/${capped}`);
  await ready(page, capped);
  // The centre and 39 more: all 12 of hop 1 first, then 27 of hop 2.
  await expect(nodes(page)).toHaveCount(40);
  await expect(plot(page).locator('.graph-node[data-hop="1"]')).toHaveCount(12);
  await expect(plot(page).locator('.graph-node[data-hop="2"]')).toHaveCount(27);
  await expect(counts(page)).toHaveText('40 of 49 nodes, 39 edges');
  const order = await nodes(page).evaluateAll((items) => items.map((item) => Number(item.getAttribute('data-hop'))));
  expect(order).toEqual([...order].sort());
  // Every other neighbour is under `N more` as a link that recentres.
  await expect(more(page).locator('summary')).toHaveText('9 more');
  await expect(more(page)).not.toHaveAttribute('open');
  await more(page).locator('summary').click();
  const entries = more(page).locator('li');
  await expect(entries).toHaveCount(9);
  for (const entry of await entries.all()) {
    await expect(entry.locator('.item-meta')).toContainText(/^hop 2 \S+ \w+ \w+$/);
    await expect(entry.getByRole('link')).toHaveAttribute('href', /^#graph\/[0-9a-f-]+$/);
  }
  const extra = (await entries.first().getByRole('link').getAttribute('href'))!.slice('#graph/'.length);
  expect(await plot(page).locator(`[data-id="${extra}"]`).count()).toBe(0);
  await screenshots(page, 'graph-capped-more', {
    prepare: async () => { if (!await more(page).evaluate((element) => (element as HTMLDetailsElement).open)) await more(page).locator('summary').click(); },
  });
  // A focused hop-2 node shows its label.
  const lastHop1 = plot(page).locator('.graph-node[data-hop="1"]').last();
  const firstHop2 = plot(page).locator('.graph-node[data-hop="2"]').first();
  const focusHop2 = async () => {
    await lastHop1.focus();
    await page.keyboard.press('Tab');
    await expect(firstHop2).toBeFocused();
    await expect(plot(page).locator('.graph-label-overlay')).toHaveCount(1);
  };
  await focusHop2();
  await expect(firstHop2.locator('.graph-ring')).toHaveCSS('visibility', 'visible');
  await expect(plot(page).locator('.graph-label-overlay')).toContainText((await firstHop2.getAttribute('aria-label'))!.split(', ').at(-3)!);
  await screenshots(page, 'graph-hop2-focus', { prepare: focusHop2 });

  // At most three `get` requests per centre, and the same positions after a reload.
  expect(requests.length, JSON.stringify(requests.map((body) => body.ids))).toBeLessThanOrEqual(3);
  const placed = await positions(page);
  requests.length = 0;
  await page.reload();
  await ready(page, capped);
  expect(await positions(page)).toEqual(placed);
  expect(requests.length, JSON.stringify(requests.map((body) => body.ids))).toBeLessThanOrEqual(3);

  // `N more` recentres.
  await more(page).locator('summary').click();
  await more(page).getByRole('link').first().click();
  await expect(page).toHaveURL(new RegExp(`#graph/${extra}$`));
  await ready(page, extra);

  // Fewer than 40 within two hops: every neighbour is drawn and there is no `N more`.
  requests.length = 0;
  await page.goto(`${fixtureUrl}/#graph/${small}`);
  await ready(page, small);
  await expect(nodes(page)).toHaveCount(7);
  await expect(counts(page)).toHaveText('7 nodes, 6 edges');
  await expect(more(page)).toHaveCount(0);
  expect(requests.length, JSON.stringify(requests.map((body) => body.ids))).toBeLessThanOrEqual(3);
  // The cross-scope link is drawn like any other.
  await expect(plot(page).locator('.graph-edge[data-relation="runs_on"]')).toHaveCount(1);
  const scopes = await nodes(page).evaluateAll((items) => items.map((item) => item.getAttribute('aria-label')!.split(', ').at(-3)));
  expect(new Set(scopes)).toEqual(new Set(['project:homelab', 'fleet:node1']));
  const smallPlaced = await positions(page);
  requests.length = 0;
  await page.reload();
  await ready(page, small);
  expect(await positions(page)).toEqual(smallPlaced);
  expect(requests.length, JSON.stringify(requests.map((body) => body.ids))).toBeLessThanOrEqual(3);
});

test('graph_reads_leave_usage_unchanged', async ({ page, fixtureUrl }) => {
  await page.setViewportSize({ width: 1440, height: 1000 });
  const known = [hero, ...[2, 3, 4, 5, 6, 7, 8, 9].map(rig6)];
  const usage = async () => (await read(page, fixtureUrl, 'get', { ids: known, include_forgotten: true })).memories
    .map((memory: { id: string; usage: object }) => [memory.id, memory.usage]);
  const before = await usage();
  const shown = new Set<string>();
  const collect = async () => { for (const id of await nodes(page).evaluateAll((items) => items.map((item) => item.getAttribute('data-id')!))) shown.add(id); };
  await page.goto(`${fixtureUrl}/#graph/${hero}`);
  await ready(page, hero);
  await collect();
  await node(page, rig6(3)).locator('.graph-square').click();
  await ready(page, rig6(3));
  await collect();
  await node(page, hero).locator('.graph-square').click();
  await ready(page, hero);
  await collect();
  expect([...shown].sort()).toEqual([...known].sort());
  // After the two-second usage flush nothing shown has changed.
  await new Promise((resolve) => setTimeout(resolve, 2200));
  expect(await usage()).toEqual(before);
});

test('graph_edges_follow_the_relation', async ({ page, fixtureUrl }) => {
  await page.setViewportSize({ width: 1440, height: 1000 });
  await page.goto(`${fixtureUrl}/#graph/${hero}/${hero}`);
  await ready(page, hero);
  const edge = (from: string, to: string) => plot(page).locator(`.graph-edge[data-from="${from}"][data-to="${to}"]`);
  const label = (from: string, to: string) => plot(page).locator(`.graph-edge-label[data-from="${from}"][data-to="${to}"]`);
  const centreOf = async (id: string) => {
    const box = (await node(page, id).locator('.graph-square').boundingBox())!;
    return { x: box.x + box.width / 2, y: box.y + box.height / 2 };
  };
  /** The path's last point is at the `to` square, so the arrowhead points from source to target. */
  const pointsTo = async (from: string, to: string) => {
    const end = await edge(from, to).evaluate((path: SVGPathElement) => {
      const point = path.getPointAtLength(path.getTotalLength());
      const matrix = path.getScreenCTM()!;
      return { x: point.x * matrix.a + matrix.e, y: point.y * matrix.d + matrix.f };
    });
    const [a, b] = [await centreOf(from), await centreOf(to)];
    return Math.hypot(end.x - b.x, end.y - b.y) < Math.hypot(end.x - a.x, end.y - a.y);
  };
  const expectLink = async (from: string, to: string, type: string, relation: string, dash: string | null) => {
    await expect(edge(from, to)).toHaveAttribute('data-type', type);
    await expect(edge(from, to)).toHaveAttribute('data-relation', relation);
    if (dash) await expect(edge(from, to)).toHaveAttribute('stroke-dasharray', dash);
    else await expect(edge(from, to)).not.toHaveAttribute('stroke-dasharray');
    await expect(edge(from, to)).toHaveAttribute('marker-end', 'url(#graph-arrow)');
    await expect(label(from, to)).toHaveText(relation);
    expect(await pointsTo(from, to), `${relation} ${from} -> ${to}`).toBe(true);
  };
  await expectLink(hero, rig6(2), 'supersedes', 'supersedes', null);
  for (const n of [3, 4, 5]) await expectLink(hero, rig6(n), 'derived_from', 'derived_from', '6 4');
  await expectLink(rig6(8), hero, 'derived_from', 'derived_from', '6 4');
  await expectLink(hero, rig6(6), 'other', 'split_from', '8 3 2 3');
  await expectLink(rig6(9), hero, 'other', 'depends_on', '8 3 2 3');
  // The near-duplicate: dotted, no arrowhead, labelled with the similarity the detail shows.
  const near = plot(page).locator('.graph-edge[data-type="near_duplicate"]');
  await expect(near).toHaveCount(1);
  await expect(near).toHaveAttribute('stroke-dasharray', '1.5 3');
  await expect(near).not.toHaveAttribute('marker-end');
  const similarity = (await panel(page).locator('.near-list .similarity').textContent())!;
  expect(similarity).toMatch(/^0\.9\d\d$/);
  await expect(plot(page).locator('.graph-edge-label.mono')).toHaveText(similarity);
  // Edges among the centre and hop 1 always show their label; an edge to a hop-2 node always shows its line
  // style and shows its label while that node is hovered or keyboard-focused.
  const edgesByHop = async () => {
    const hops: Record<string, number> = Object.fromEntries(await nodes(page).evaluateAll((items) =>
      items.map((item) => [item.getAttribute('data-id')!, Number(item.getAttribute('data-hop'))])));
    const pairs = new Map<string, [string, string, number]>();
    for (const [from, to] of await plot(page).locator('.graph-edge').evaluateAll((items) => items.map((item) => [item.getAttribute('data-from')!, item.getAttribute('data-to')!]))) {
      pairs.set(`${from} ${to}`, [from, to, (pairs.get(`${from} ${to}`)?.[2] ?? 0) + 1]);
    }
    const inner = [...pairs.values()].filter(([from, to]) => hops[from] < 2 && hops[to] < 2);
    const outer = [...pairs.values()].filter(([from, to]) => hops[from] === 2 || hops[to] === 2);
    expect(inner.length).toBeGreaterThan(0);
    for (const [from, to, n] of inner) await expect(label(from, to)).toHaveCount(n);
    for (const [from, to] of outer) {
      // `toBeVisible` would reject a vertical or horizontal line's zero-width box, so check the drawn path.
      await expect(edge(from, to).first()).toHaveAttribute('d', /^M[\d.-]+,[\d.-]+ [LQ]/);
      await expect(edge(from, to).first()).toHaveCSS('visibility', 'visible');
      await expect(edge(from, to).first()).not.toHaveCSS('stroke-width', '0px');
      await expect(label(from, to)).toHaveCount(0);
    }
    return { hops, outer };
  };
  await edgesByHop();
  // Edges are muted lines, never a category colour, and hidden from the accessibility tree.
  const muted = await page.evaluate(() => { const probe = document.createElement('span'); probe.style.color = 'var(--muted)'; document.body.append(probe); const color = getComputedStyle(probe).color; probe.remove(); return color; });
  for (const path of await plot(page).locator('.graph-edge').all()) await expect(path).toHaveCSS('stroke', muted);
  await expect(plot(page).locator('.graph-edge').first().locator('xpath=..')).toHaveAttribute('aria-hidden', 'true');
  // The legend names each style shown.
  await expect(legend(page).locator('.legend-section').first().locator('li')).toHaveText(['supersedes', 'derived_from', 'near-duplicate (similarity)', 'other relation (name)']);

  // Centred on the record the hero supersedes, the hero is hop 1 and its other neighbours hop 2.
  await page.goto(`${fixtureUrl}/#graph/${rig6(2)}`);
  await ready(page, rig6(2));
  const { hops, outer } = await edgesByHop();
  expect(outer.length).toBeGreaterThan(0);
  const links = plot(page).locator('a.graph-node');
  const ids = await links.evaluateAll((items) => items.map((item) => item.getAttribute('data-id')!));
  const farEnd = ([from, to]: [string, string, number]) => hops[from] === 2 ? from : to;
  const [outerFrom, outerTo, outerCount] = outer.find((pair) => ids.includes(farEnd(pair)))!;
  const far = farEnd([outerFrom, outerTo, outerCount]);
  const relations = await edge(outerFrom, outerTo).evaluateAll((items) => items.map((item) => item.getAttribute('data-relation') ?? ''));
  const shown = async () => {
    await expect(label(outerFrom, outerTo)).toHaveCount(outerCount);
    for (const [i, relation] of relations.entries()) if (relation) await expect(label(outerFrom, outerTo).nth(i)).toHaveText(relation);
  };
  // Hover shows the label, leaving hides it.
  await node(page, far).locator('.graph-square').hover();
  await shown();
  await page.mouse.move(1, 1);
  await expect(label(outerFrom, outerTo)).toHaveCount(0);
  // Keyboard focus shows it, moving focus on hides it.
  await links.nth(ids.indexOf(far) - 1).focus();
  await page.keyboard.press('Tab');
  await expect(node(page, far)).toBeFocused();
  await shown();
  await page.keyboard.press('Tab');
  await expect(label(outerFrom, outerTo)).toHaveCount(0);
  // A hovered hop-2 node that is clicked, left and returned to by Back is no longer hovered: no label shows.
  await node(page, far).locator('.graph-square').hover();
  await shown();
  await node(page, far).locator('.graph-square').click();
  await ready(page, far);
  await page.mouse.move(1, 1);
  await page.goBack();
  await ready(page, rig6(2));
  await expect(plot(page).locator('.graph-label-overlay')).toHaveCount(0);
  await expect(label(outerFrom, outerTo)).toHaveCount(0);
});

test('graph_shows_missing_targets_as_unavailable', async ({ page, fixtureUrl }) => {
  await page.setViewportSize({ width: 1440, height: 1000 });
  const [big] = (await read(page, fixtureUrl, 'query', { scopes: ['project:memi'], text_contains: 'Recall tuning lessons', limit: 5 })).items;
  await page.goto(`${fixtureUrl}/#graph/${big.id}`);
  await ready(page, big.id);
  const purged = node(page, missing);
  await expect(purged).toHaveClass(/unavailable/);
  await expect(purged).toHaveText(`${missing}unavailable`);
  expect(await purged.evaluate((element) => element.tagName.toLowerCase())).toBe('g');
  await expect(page.getByRole('link', { name: new RegExp(missing) })).toHaveCount(0);
  await expect(plot(page).locator(`.graph-edge[data-from="${big.id}"][data-to="${missing}"]`)).toHaveAttribute('data-relation', 'derived_from');
  // The other seven sources show their records.
  const sources = plot(page).locator('a.graph-node[data-hop="1"]');
  await expect(sources).toHaveCount(7);
  for (const source of await sources.all()) await expect(source).toHaveAttribute('aria-label', /^.+, project:memi, \w+, \w+$/s);
  await expect(legend(page)).toContainText('unavailable');
  await screenshots(page, 'graph-unavailable');

  await page.goto(`${fixtureUrl}/#graph/${missing}`);
  await expect(page.getByRole('alert')).toHaveText(`Could not load memory ${missing}: memory not found`);
  await expect(plot(page)).toHaveCount(0);
});

test('graph_kind_colours_match_the_map', async ({ page, fixtureUrl }) => {
  test.setTimeout(150_000);
  await page.setViewportSize({ width: 1440, height: 1000 });
  await page.goto(`${fixtureUrl}/#map`);
  await expect(page.locator('.map-plot')).toHaveAttribute('data-ready', 'true', { timeout: 30_000 });
  await page.getByLabel('Color by').selectOption('kind');
  const mapColours: Record<string, Record<string, string>> = {};
  for (const theme of ['light', 'dark'] as const) {
    await page.getByRole('combobox', { name: 'Theme', exact: true }).selectOption({ label: theme === 'dark' ? 'Dark' : 'Light' });
    await expect(page.locator('.map-plot')).toHaveAttribute('data-theme-resolved', theme);
    mapColours[theme] = Object.fromEntries(await page.locator('.map-legend ul.legend-groups').first().locator(':scope > li').evaluateAll((items) => items.map((item) =>
      [item.querySelector('.label')!.textContent!, getComputedStyle(item.querySelector('.swatch')!).backgroundColor])));
  }
  await page.goto(`${fixtureUrl}/#graph/${hero}`);
  await ready(page, hero);
  const kinds = new Set(await nodes(page).evaluateAll((items) => items.map((item) => item.getAttribute('data-kind'))));
  expect(kinds.size).toBeGreaterThanOrEqual(3);
  for (const theme of ['light', 'dark'] as const) {
    await page.getByRole('combobox', { name: 'Theme', exact: true }).selectOption({ label: theme === 'dark' ? 'Dark' : 'Light' });
    await expect(plot(page)).toHaveAttribute('data-theme-resolved', theme);
    const surface = await plot(page).evaluate((element) => getComputedStyle(element).backgroundColor);
    const accent = await page.evaluate(() => { const probe = document.createElement('span'); probe.style.color = 'var(--accent)'; document.body.append(probe); const color = getComputedStyle(probe).color; probe.remove(); return color; });
    const slate = paletteColors(theme)[SLATE];
    for (const item of await nodes(page).all()) {
      const [kind, state, label] = await Promise.all([item.getAttribute('data-kind'), item.getAttribute('data-state'), item.getAttribute('aria-label')]);
      const square = item.locator('.graph-square');
      // Scope, kind and state are text in the accessible name.
      expect(label).toMatch(new RegExp(`, \\S+, ${kind}, ${state}$`));
      const colour = await square.evaluate((element) => {
        const style = getComputedStyle(element);
        return element.classList.contains('hollow') ? style.stroke : style.fill;
      });
      expect(colour, `${theme}: ${kind} node`).toBe(mapColours[theme][kind!]);
      expect(colour).not.toBe(slate);
      expect(KIND_COLORS[kind as keyof typeof KIND_COLORS]).not.toBe(SLATE);
      if (state === 'superseded' || state === 'forgotten') {
        // Visibly secondary: a hollow square on the surface, its label muted.
        await expect(square).toHaveClass(/hollow/);
        await expect(square).toHaveCSS('fill', surface);
      }
    }
    await expect(node(page, rig6(2)).locator('.graph-square')).toHaveClass(/hollow/);
    await expect(centre(page).locator('.graph-outline')).toHaveCSS('stroke', accent);
  }
});

test('detail_opens_the_graph_from_every_view', async ({ page, fixtureUrl }) => {
  test.setTimeout(150_000);
  await page.setViewportSize({ width: 1440, height: 1000 });
  const open = async (link: Locator | string) => {
    if (typeof link === 'string') await page.goto(`${fixtureUrl}/${link}`);
    else await link.click();
    await expect(panel(page).locator('.memory-text').first()).toContainText('Rig6 GPU driver pinned to 550');
    const show = panel(page).getByRole('link', { name: 'Show graph', exact: true });
    await expect(show).toHaveAttribute('href', `#graph/${hero}/${hero}`);
    return show;
  };
  const follow = async (show: Locator) => {
    await show.click();
    await expect(page).toHaveURL(new RegExp(`#graph/${hero}/${hero}$`));
    await expect(page.locator('.shell nav [aria-current=page]')).toHaveText('Graph');
    await ready(page, hero);
    await expect(panel(page).locator('.memory-text').first()).toContainText('Rig6 GPU driver pinned to 550');
  };
  // Memories.
  await follow(await open(`#memories/${hero}`));
  // Recall: open a result.
  await page.goto(`${fixtureUrl}/#recall`);
  const recall = recallForm(page);
  await recall.scopes(['fleet:rig6']);
  await recall.query.fill('rig6 gpu driver');
  await recall.run.click();
  const show = await open(page.getByRole('table', { name: 'Recall results' }).locator(`a[href="#recall/${hero}"]`));
  await follow(show);
  // Map, Activity and Overview.
  await page.goto(`${fixtureUrl}/#map/${hero}`);
  await expect(page.locator('.map-plot')).toHaveAttribute('data-ready', 'true', { timeout: 30_000 });
  await follow(await open(`#map/${hero}`));
  await follow(await open(`#activity/${hero}`));
  await follow(await open(`#overview/${hero}`));
  // In the Graph, Show graph recentres on the record shown in the detail.
  await page.goto(`${fixtureUrl}/#graph/${rig6(3)}/${hero}`);
  await ready(page, rig6(3));
  await follow(panel(page).getByRole('link', { name: 'Show graph', exact: true }));
});

// Things (design D20): the probes of the graph data set in `fleet:node5`.
const thing = (page: Page, key: string) => plot(page).locator(`.graph-thing[data-id="${key}"]`);
async function probe(page: Page, url: string, text: string): Promise<string> {
  const [memory] = (await read(page, url, 'query', { scopes: ['fleet:node5'], text_contains: text, limit: 5 })).items;
  return memory.id;
}

test('memory_graph_shows_things', async ({ page, fixtureUrl }) => {
  await page.setViewportSize({ width: 1440, height: 1000 });
  const id = await probe(page, fixtureUrl, 'Things probe');
  const requests = gets(page);
  await page.goto(`${fixtureUrl}/#graph/${id}`);
  await ready(page, id);
  // Hop 1: the memory neighbours first, then the things.
  const order = await plot(page).locator('a[data-hop="1"], g[data-hop="1"]').evaluateAll((items) => items.map((item) => item.classList.contains('graph-thing')));
  expect(order[0]).toBe(false);
  expect(order).toEqual([...order].sort());
  expect(order.filter(Boolean)).toHaveLength(2);
  // Circles labelled with the name, or the key without one.
  await expect(thing(page, 'person:alex').locator('circle.graph-circle')).toHaveCount(1);
  await expect(thing(page, 'person:alex').locator('.graph-label')).toContainText('Alex');
  await expect(thing(page, 'host:node1').locator('circle.graph-circle')).toHaveCount(1);
  await expect(thing(page, 'host:node1').locator('.graph-label')).toHaveText('host:node1');
  await expect(thing(page, 'host:node1')).toHaveAttribute('href', '#graph/host:node1');
  const relations = (to: string) => plot(page).locator(`.graph-edge[data-from="${id}"][data-to="${to}"]`)
    .evaluateAll((items) => items.map((item) => item.getAttribute('data-relation')).sort());
  expect(await relations('person:alex')).toEqual(['about', 'mentions']);
  expect(await relations('host:node1')).toEqual(['mentions']);
  for (const label of ['about', 'mentions']) {
    await expect(plot(page).locator(`.graph-edge-label[data-from="${id}"][data-to="person:alex"]`, { hasText: label })).toHaveCount(1);
  }
  await expect(plot(page).locator(`.graph-edge[data-to="person:alex"][data-relation="about"]`)).toHaveAttribute('stroke-dasharray', '8 3 2 3');
  await expect(legend(page)).toContainText('other relation (name)');
  await expect(legend(page)).toContainText('thing');
  expect(requests.length, JSON.stringify(requests.map((body) => body.ids))).toBeLessThanOrEqual(3);
  await screenshots(page, 'graph-things');
});

test('thing_centred_graph_recentres', async ({ page, fixtureUrl }) => {
  await page.setViewportSize({ width: 1440, height: 1000 });
  const id = await probe(page, fixtureUrl, 'Things probe');
  const graphs: object[] = [];
  page.on('request', (request) => { if (request.url().endsWith('/ui/api/graph')) graphs.push(request.postDataJSON()); });
  await page.goto(`${fixtureUrl}/#graph/${id}`);
  await ready(page, id);
  await thing(page, 'host:node1').locator('circle.graph-circle').click();
  await expect(page).toHaveURL(/#graph\/host:node1$/);
  const thingCentre = plot(page).locator('a.graph-thing[data-hop="0"]');
  await expect(thingCentre).toHaveAttribute('data-id', 'host:node1');
  await expect(plot(page)).toHaveAttribute('data-state', 'ready');
  await expect(thingCentre).toBeFocused();
  // The memories that mention it, and its key and counts beside the graph.
  const memories = plot(page).locator('a.graph-node[data-hop="1"]');
  expect(await memories.count()).toBeGreaterThan(0);
  const info = legend(page).locator('.graph-thing-info');
  await expect(info).toContainText('host:node1');
  await expect(info).toContainText(/Memories\s*\d+/);
  await expect(info).toContainText(/Relations\s*\d+/);
  expect(graphs).toEqual([{ node: 'host:node1', depth: 2 }]);
  await screenshots(page, 'graph-thing');
  // A memory node recentres on that memory; Back restores the thing centre with one more read.
  const memory = (await memories.first().getAttribute('data-id'))!;
  await memories.first().locator('.graph-square').click();
  await expect(page).toHaveURL(new RegExp(`#graph/${memory}$`));
  await ready(page, memory);
  await page.goBack();
  await expect(page).toHaveURL(/#graph\/host:node1$/);
  await expect(thingCentre).toHaveAttribute('data-id', 'host:node1');
  await expect(plot(page)).toHaveAttribute('data-state', 'ready');
  expect(graphs).toHaveLength(2);
});

test('unknown_thing', async ({ page, fixtureUrl }) => {
  await page.setViewportSize({ width: 1440, height: 1000 });
  await page.goto(`${fixtureUrl}/#graph/person:nobody`);
  await expect(page.getByRole('alert')).toHaveText('Could not load thing person:nobody: entity `person:nobody` not found');
  await expect(plot(page)).toHaveCount(0);
});

const reading = (page: Page) => page.getByRole('region', { name: 'Memories mentioning this thing' });
const readingRows = (page: Page) => reading(page).getByRole('table', { name: 'Memories of this thing' }).locator('tbody tr');

test('entity_reading_view_reads_beyond_the_graph_sample', async ({ page, fixtureUrl }) => {
  test.setTimeout(240_000);
  const ids = JSON.parse(await control(fixtureUrl, 'entity', 150_000)) as { key: string; facts: string[]; events: string[]; related: string };
  const lists: Record<string, unknown>[] = [];
  page.on('request', (request) => { if (request.url().endsWith('/ui/api/query')) lists.push(request.postDataJSON()); });
  await page.setViewportSize({ width: 1440, height: 1000 });
  await page.goto(`${fixtureUrl}/#graph/${ids.key}`);
  await expect(plot(page)).toHaveAttribute('data-state', 'ready');
  // The graph is a sample: it draws at most 40 nodes of the 49 memories (and the thing).
  await expect(counts(page)).toContainText(/40 of \d+ nodes/);
  const total = ids.facts.length + ids.events.length + 1;
  expect(total).toBe(49);

  // The page is paged by the canonical entity and reaches the memories the graph left out.
  await expect(reading(page)).toBeVisible();
  await expect(readingRows(page)).toHaveCount(20);
  expect(lists).toContainEqual({ scopes: ['*'], entities: [ids.key], state: 'live', order: 'newest', limit: 20 });
  const everything = await read(page, fixtureUrl, 'query', { scopes: ['*'], entities: [ids.key], state: 'live', limit: 100 });
  expect(everything.items).toHaveLength(total);
  // Events are historical occurrences and are labelled; current records and ties are separate cells.
  await expect(readingRows(page).filter({ has: page.getByText('Event', { exact: true }) })).toHaveCount(3);
  const first = readingRows(page).first();
  await expect(first.getByRole('rowheader')).toHaveText('Atlas is tracked by the capacity plan');
  await expect(first.getByRole('cell').nth(0)).toHaveText('Current fact');
  await expect(first.getByRole('cell').nth(2)).toHaveText('mentions, about');
  await expect(readingRows(page).nth(1).getByRole('cell').nth(0)).toHaveText('Event');
  await expect(readingRows(page).nth(1).getByRole('cell').nth(2)).toHaveText('mentions');
  // Scopes are named, with their descriptions where they have one.
  const scopes = reading(page).getByLabel('Scopes on this page');
  await expect(scopes).toContainText('entity:ops');
  await expect(scopes).toContainText('Operations log');
  await expect(scopes).toContainText('Capacity notes kept by the platform team');
  await screenshots(page, 'graph-entity-reading', { height: 'fit' });

  // Pages reach the oldest mentions, then stop.
  const pager = reading(page).getByRole('navigation', { name: 'Entity pages' });
  await expect(pager.getByRole('button', { name: 'Previous' })).toBeDisabled();
  await pager.getByRole('button', { name: 'Next' }).click();
  await expect(pager).toContainText('Page 2');
  await expect(readingRows(page)).toHaveCount(20);
  await pager.getByRole('button', { name: 'Next' }).click();
  await expect(pager).toContainText('Page 3, last page');
  await expect(readingRows(page)).toHaveCount(total - 40);
  await expect(pager.getByRole('button', { name: 'Next' })).toBeDisabled();
  await expect(readingRows(page).getByRole('rowheader').filter({ hasText: 'Atlas rack note 01' })).toHaveCount(1);
  await pager.getByRole('button', { name: 'Previous' }).click();
  await expect(pager).toContainText('Page 2');
});

for (const width of [1440, 1024]) {
  test(`entity_page_keyboard_inspection_at_${width}`, async ({ page, fixtureUrl }) => {
    test.setTimeout(240_000);
    const ids = JSON.parse(await control(fixtureUrl, 'entity', 150_000)) as { key: string };
    await page.setViewportSize({ width, height: 1000 });
    await page.goto(`${fixtureUrl}/#graph/${ids.key}`);
    await expect(readingRows(page)).toHaveCount(20);
    await reading(page).getByRole('navigation', { name: 'Entity pages' }).getByRole('button', { name: 'Next' }).click();
    await expect(reading(page).getByRole('navigation', { name: 'Entity pages' })).toContainText('Page 2');
    const link = readingRows(page).nth(2).getByRole('rowheader').getByRole('link');
    const summary = await link.innerText();
    await link.focus();
    await page.keyboard.press('Enter');
    await expect(page).toHaveURL(new RegExp(`#graph/device%3Aatlas/[0-9a-f-]{36}$`));
    await expect(panel(page)).toContainText(summary);
    await expect(panel(page).getByRole('heading', { name: 'Memory detail' })).toBeFocused();
    await page.keyboard.press('Escape');
    await expect(panel(page)).toHaveCount(0);
    await expect(page).toHaveURL(new RegExp(`#graph/device%3Aatlas$`));
    await expect(link).toBeFocused();
    // The page is where it was.
    await expect(reading(page).getByRole('navigation', { name: 'Entity pages' })).toContainText('Page 2');
    await expect(readingRows(page).nth(2).getByRole('rowheader')).toHaveText(summary);
    await screenshots(page, `graph-entity-keyboard-${width}`);
  });
}

test('graph_names_the_records_that_support_a_projected_relation', async ({ page, fixtureUrl }) => {
  await page.setViewportSize({ width: 1440, height: 1000 });
  const seeded = JSON.parse(await control(fixtureUrl, 'domain')) as { second: string; note: string };
  await page.goto(`${fixtureUrl}/#graph/host:rig9`);
  const projected = page.locator('.projected-edges');
  await expect(projected).toContainText('Derived from typed records; not links anyone added.');
  await expect(projected.locator('[data-relation=located_at]')).toContainText('host:rig9 located_at place:de/berlin');
  // The supporting record is a link into the shared detail, named by its authored text.
  const support = projected.getByRole('link', { name: seeded.note });
  await expect(support).toHaveAttribute('href', `#graph/host%3Arig9/${seeded.second}`);
  await support.click();
  const detail = page.getByRole('complementary', { name: 'Memory detail' });
  await expect(detail.locator('[data-field=capacity] dd')).toHaveText('128');
  await expect(detail.getByRole('region', { name: /^Projected relations/ })).toContainText('this record');
  await page.keyboard.press('Escape');
  await expect(detail).toHaveCount(0);
  await expect(page).toHaveURL(/#graph\/host%3Arig9$/);
  await screenshots(page, 'graph-projected');
});
