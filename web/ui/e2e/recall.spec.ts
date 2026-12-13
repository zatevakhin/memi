import type { Page, Request } from '@playwright/test';
import { control, expect, recallForm, screenshots, test } from './fixture';

const scope = 'work:platform';

type Match = {
  id: string; summary: string; score: number; scope: string; kind: string;
  explain: {
    keyword: { rank: number | null }; semantic: { rank: number | null }; fused: number; importance: number; pinned: number;
    activation: { contribution: number };
  };
};

const table = (page: Page) => page.getByRole('table', { name: 'Recall results' });
const rows = (page: Page) => table(page).locator('tbody tr');
const summaries = (page: Page) => table(page).getByRole('rowheader').getByRole('link');
const nav = (page: Page, name: string) => page.getByRole('navigation').getByRole('link', { name, exact: true });

/** Fills the query and mode, sets the limit inside Filters (closing it again) and clicks Run. */
async function run(page: Page, query: string, mode: string, limit = '10') {
  const recall = recallForm(page);
  await recall.query.fill(query);
  await recall.mode.selectOption(mode);
  await recall.limit(limit);
  const request = page.waitForRequest((req) => req.url().endsWith('/api/recall'));
  await recall.run.click();
  return request;
}

/** Presses Enter in the query box and returns the recall request it sent. */
async function enter(page: Page) {
  const request = page.waitForRequest((req) => req.url().endsWith('/api/recall'));
  await recallForm(page).query.press('Enter');
  return request;
}

/** The cell texts of one row: score, keyword, semantic, fused, importance, activation, pinned. */
async function cells(page: Page, index: number) {
  return rows(page).nth(index).getByRole('cell').allTextContents().then((texts) => texts.slice(1));
}

const expected = (match: Match, absent = 'absent') => [
  match.score.toFixed(3), match.explain.keyword.rank == null ? absent : String(match.explain.keyword.rank),
  match.explain.semantic.rank == null ? absent : String(match.explain.semantic.rank),
  match.explain.fused.toFixed(3), match.explain.importance.toFixed(3),
  match.explain.activation.contribution.toFixed(3), match.explain.pinned.toFixed(3),
];

/** The same request through the read API (no-touch, always explained). */
async function direct(page: Page, fixtureUrl: string, body: unknown) {
  const response = await page.request.post(`${fixtureUrl}/api/recall`, { data: body });
  expect(response.ok()).toBe(true);
  return (await response.json() as { results: Match[] }).results;
}

/** Drops focus left by typing, so a capture shows the resting state. */
const blur = (page: Page) => page.evaluate(() => (document.activeElement as HTMLElement | null)?.blur());

/** D6: the first result row starts within 140 px of the bottom edge of the header row. */
async function resultsStart(page: Page) {
  const header = (await page.locator('.shell').boundingBox())!;
  const first = (await rows(page).first().boundingBox())!;
  return first.y - (header.y + header.height);
}

test.describe('rework data', () => {
  test.use({ reworkData: true });

  test('recall_common_case_is_one_row', async ({ page, fixtureUrl }) => {
    test.setTimeout(150_000);
    await page.setViewportSize({ width: 1440, height: 1000 });
    await page.goto(`${fixtureUrl}/#recall`);
    const recall = recallForm(page);
    await expect(page.getByText('No recall run yet')).toBeVisible();
    await expect(recall.picker).toHaveText(/Default scopes/);
    await expect(recall.summary).toHaveText('Filters');
    await expect(recall.filters).not.toHaveAttribute('open');
    await screenshots(page, 'recall-empty');

    // Query, a scope group and Enter: the request sends the group pattern.
    await recall.query.fill('rig6 gpu driver');
    await recall.scopes(['fleet:']);
    await expect(recall.picker).toHaveText(/fleet:\*/);
    // Enter in the picker search filters scopes; it does not run recall.
    let sent = 0;
    page.on('request', (req) => { if (req.url().endsWith('/api/recall')) sent += 1; });
    await recall.picker.click();
    await recall.dialog.getByRole('searchbox', { name: 'Search scopes' }).fill('rig6');
    await recall.dialog.getByRole('searchbox', { name: 'Search scopes' }).press('Enter');
    await expect(recall.dialog).toBeVisible();
    // Enter on a checkbox does not run recall either, but Enter on a group toggle still expands it.
    await recall.dialog.getByRole('searchbox', { name: 'Search scopes' }).fill('');
    await recall.choice('fleet:').press('Enter');
    const expand = recall.dialog.getByRole('button', { name: 'Expand fleet:' });
    await expand.press('Enter');
    await expect(recall.dialog.getByRole('button', { name: 'Collapse fleet:' })).toHaveAttribute('aria-expanded', 'true');
    await page.keyboard.press('Escape');
    await expect(recall.picker).toBeFocused();
    expect(sent).toBe(0);
    const first = await enter(page);
    expect(first.postDataJSON()).toEqual({ query: 'rig6 gpu driver', mode: 'hybrid', scopes: ['fleet:*'], limit: 10 });
    await expect(rows(page).first()).toBeVisible();

    // Each result shows its scope and kind under the summary, from the same recall.
    const results = await direct(page, fixtureUrl, first.postDataJSON());
    await expect(rows(page)).toHaveCount(results.length);
    for (const [index, match] of results.entries()) {
      await expect(summaries(page).nth(index)).toHaveText(match.summary);
      await expect(rows(page).nth(index).locator('.result-meta')).toHaveText(`${match.scope} ${match.kind}`);
      expect(match.scope.startsWith('fleet:')).toBe(true);
    }

    // The common row is one line of 30 px controls at both widths, and results start within 140 px.
    for (const width of [1440, 1024]) {
      await page.setViewportSize({ width, height: 1000 });
      const boxes = await Promise.all([recall.query, recall.picker, recall.mode, recall.run].map(async (control) => (await control.boundingBox())!));
      for (const box of boxes) {
        expect(box.y, `${width}`).toBe(boxes[0].y);
        expect(box.height).toBe(30);
      }
      for (const [left, right] of boxes.slice(0, -1).map((box, index) => [box, boxes[index + 1]])) expect(left.x + left.width).toBeLessThan(right.x);
      expect(boxes[1].width).toBeGreaterThanOrEqual(200);
      expect(await resultsStart(page), `results start at ${width}`).toBeLessThanOrEqual(140);
      expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(width);
    }
    await page.setViewportSize({ width: 1440, height: 1000 });
    await blur(page);
    await screenshots(page, 'recall-results');

    // A kind filter: the closed Filters summary names it, and Enter sends it with the group pattern.
    await recall.openFilters();
    await recall.form.getByLabel('Kind').selectOption('fact');
    await recall.form.getByLabel('Limit').fill('20');
    await expect(recall.summary).toHaveText('Filters: kind fact, limit 20');
    await blur(page);
    await screenshots(page, 'recall-filters-open');
    await recall.closeFilters();
    await expect(recall.summary).toHaveText('Filters: kind fact, limit 20');
    await expect(recall.summary).toHaveAttribute('title', 'Filters: kind fact, limit 20');
    const second = await enter(page);
    expect(second.postDataJSON()).toEqual({ query: 'rig6 gpu driver', mode: 'hybrid', scopes: ['fleet:*'], kind: 'fact', limit: 20 });
    const facts = await direct(page, fixtureUrl, second.postDataJSON());
    expect(facts.length).toBeGreaterThan(0);
    await expect(summaries(page)).toHaveText(facts.map((match) => match.summary));
    for (const width of [1440, 1024]) {
      await page.setViewportSize({ width, height: 1000 });
      expect(await resultsStart(page), `results start at ${width} with a filter`).toBeLessThanOrEqual(140);
    }

    // The detail opens beside (1440) or over (1024) the results.
    await page.setViewportSize({ width: 1440, height: 1000 });
    const panel = page.getByRole('complementary', { name: 'Memory detail' });
    await summaries(page).first().click();
    await expect(page).toHaveURL(new RegExp(`#recall/${facts[0].id}$`));
    await expect(panel.locator('.memory-text').first()).toBeVisible();
    await screenshots(page, 'recall-detail');
    await page.keyboard.press('Escape');
    await expect(panel).toHaveCount(0);
  });

  test('group_selection_sends_a_pattern', async ({ page, fixtureUrl }) => {
    test.setTimeout(120_000);
    const listed: { scope: string }[] = (await (await page.request.post(`${fixtureUrl}/api/scopes`, { data: {} })).json()).scopes;
    const fleet = listed.map((row) => row.scope).filter((name) => name.startsWith('fleet:')).sort();
    expect(fleet.length).toBeGreaterThan(2);
    const dropped = fleet.includes('fleet:rig6') ? 'fleet:rig6' : fleet[0];
    const remaining = fleet.filter((name) => name !== dropped);
    // Give both scopes a match without relying on weaker hits making the top ten.
    await control(fixtureUrl, `remember ${dropped} Scopeprobe in the fleet`);
    await control(fixtureUrl, 'remember global Scopeprobe in global');

    await page.goto(`${fixtureUrl}/#recall`);
    const recall = recallForm(page);
    await recall.scopes(['fleet:', 'global']);
    await expect(recall.picker).toHaveText(/fleet:\*, global/);
    await recall.query.fill('scopeprobe');
    await recall.mode.selectOption('keyword');
    const first = await enter(page);
    expect(first.postDataJSON().scopes).toEqual(['fleet:*', 'global']);
    const before = await direct(page, fixtureUrl, first.postDataJSON());
    expect(before.map((match) => match.scope).sort()).toEqual([dropped, 'global']);
    await expect(summaries(page)).toHaveText(before.map((match) => match.summary));

    // Unchecking one member replaces the pattern by the remaining names.
    await recall.picker.click();
    await recall.dialog.getByRole('button', { name: 'Expand fleet:' }).click();
    for (const name of fleet) await expect(recall.choice(name)).toBeChecked();
    await recall.choice(dropped).uncheck();
    await expect(recall.choice('fleet:')).not.toBeChecked();
    expect(await recall.choice('fleet:').evaluate((input) => (input as HTMLInputElement).indeterminate)).toBe(true);
    await page.keyboard.press('Escape');
    const second = await enter(page);
    expect(second.postDataJSON().scopes).toEqual([...remaining, 'global']);
    const after = await direct(page, fixtureUrl, second.postDataJSON());
    expect(after.map((match) => match.scope)).toEqual(['global']);
    await expect(summaries(page)).toHaveText(after.map((match) => match.summary));
    for (const [index, match] of after.entries()) {
      await expect(rows(page).nth(index).locator('.result-meta')).toHaveText(`${match.scope} ${match.kind}`);
    }
  });
});

test('playground_displays_the_actual_explanation', async ({ page, fixtureUrl }) => {
  await page.goto(`${fixtureUrl}/#recall`);
  await expect(page.getByText('No recall run yet')).toBeVisible();
  const recall = recallForm(page);
  await recall.scopes([scope, 'oncall/emea']);
  await recall.openFilters();
  await recall.form.getByLabel('Kind').selectOption('fact');
  await recall.form.getByLabel('Pinned').selectOption('yes');
  await recall.form.getByLabel('Minimum importance').fill('0.1');
  const submitted: Request = await run(page, 'replica switchover', 'hybrid', '7');
  await expect(recall.summary).toHaveText('Filters: kind fact, pinned, importance 0.1+, limit 7');
  const body = submitted.postDataJSON();
  expect(body).toEqual({
    query: 'replica switchover', mode: 'hybrid', scopes: ['oncall/emea', scope], kind: 'fact', pinned: true, min_importance: 0.1, limit: 7,
  });
  await expect(rows(page)).toHaveCount(7);

  // The same request through the read API (no-touch, always explained) gives the same ordered results and numbers.
  const results = await direct(page, fixtureUrl, body);
  expect(results).toHaveLength(7);
  for (const [index, match] of results.entries()) {
    await expect(summaries(page).nth(index)).toHaveText(match.summary);
    await expect(rows(page).nth(index).locator('.result-meta')).toHaveText(`${match.scope} ${match.kind}`);
    expect(await cells(page, index)).toEqual(expected(match));
  }
  const first = results[0].explain;
  expect(first.keyword.rank).not.toBeNull();
  expect(first.semantic.rank).not.toBeNull();
  expect(first.pinned).toBeGreaterThan(0);
  await expect(rows(page).first().getByRole('cell').nth(3)).toHaveAttribute('title', /^score .*similarity .*chunk \d+$/);
  // Score carries the only meter of the row.
  await expect(rows(page).first().locator('.bar')).toHaveCount(1);
  await expect(rows(page).first().getByRole('cell').nth(1).locator('.bar')).toHaveCount(1);

  // A result opens the shared detail panel and stays in the list.
  const panel = page.getByRole('complementary', { name: 'Memory detail' });
  await summaries(page).first().click();
  await expect(page).toHaveURL(new RegExp(`#recall/${results[0].id}$`));
  await expect(panel.locator('.memory-text').first()).toHaveText(results[0].summary);
  await expect(rows(page)).toHaveCount(7);
  await expect(rows(page).first()).toHaveAttribute('data-selected', 'true');
  // Near duplicates are named by their summaries, with the ID as the link target and title.
  const duplicates = panel.locator('.near-list li');
  await expect(duplicates.first().getByRole('link', { name: /^Replica switchover verified in / })).toHaveAttribute('title', /^[0-9a-f-]{36}$/);
  await expect(duplicates.first()).toHaveText(/^\d\.\d{3} Replica switchover verified in /);
  await panel.getByRole('link', { name: 'Close' }).click();
  await expect(panel).toHaveCount(0);
  // Focus returned after a pointer click shows no ring or underline; keyboard focus does (`:focus-visible`).
  const opener = summaries(page).first();
  await page.mouse.move(1, 1);
  await expect(opener).toBeFocused();
  await expect(opener).toHaveCSS('outline-style', 'none');
  await expect(opener).toHaveCSS('text-decoration-line', 'none');
  await page.keyboard.press('Tab');
  await page.keyboard.press('Shift+Tab');
  await expect(opener).toBeFocused();
  await expect(opener).toHaveCSS('outline-style', 'solid');
  await expect(opener).toHaveCSS('text-decoration-line', 'underline');

  // Absent signals, zero contributions and unused signals are shown differently.
  await recall.openFilters();
  await recall.form.getByLabel('Kind').selectOption('');
  await recall.form.getByLabel('Pinned').selectOption('no');
  await recall.form.getByLabel('Minimum importance').clear();
  const zurich = await run(page, 'Zurich', 'hybrid', '5');
  const zurichResults = await direct(page, fixtureUrl, zurich.postDataJSON());
  expect(zurichResults.length).toBeGreaterThan(1);
  await expect(rows(page)).toHaveCount(zurichResults.length);
  const keyword = await rows(page).evaluateAll((all) => all.map((row) => row.querySelectorAll('td')[2].textContent));
  expect(keyword[0]).toBe('1');
  expect(keyword.slice(1)).toEqual(Array(zurichResults.length - 1).fill('absent'));
  expect((await cells(page, 1))[6]).toBe('0.000');
  await run(page, 'Zurich', 'keyword', '5');
  await expect(rows(page).first().getByRole('cell').nth(3)).toHaveText('off');
  await expect(rows(page).first().getByRole('cell').nth(3)).toHaveClass(/off/);
  await run(page, 'Zurich', 'semantic', '5');
  await expect(rows(page).first().getByRole('cell').nth(2)).toHaveText('off');
  await expect(rows(page).first().getByRole('cell').nth(3)).toHaveText('1');
  await run(page, 'no such words anywhere', 'keyword');
  await expect(page.getByText('No matching memories')).toBeVisible();
});

test('playground_shows_degraded_semantic_signals', async ({ page, fixtureUrl }) => {
  await page.goto(`${fixtureUrl}/#recall`);
  const recall = recallForm(page);
  await recall.scopes([scope]);
  await control(fixtureUrl, 'embedder down');
  await run(page, 'replica switchover failover', 'hybrid', '8');
  const degraded = page.getByRole('status', { name: 'Degraded signals' });
  await expect(degraded).toContainText('semantic: endpoint_unavailable');
  await expect(degraded).toContainText('Results use the remaining signals');
  await expect(rows(page).first()).toBeVisible();
  const response = await page.request.post(`${fixtureUrl}/api/recall`, {
    data: { query: 'replica switchover failover', mode: 'hybrid', scopes: [scope], limit: 8 },
  });
  const { results, degraded: reasons } = await response.json() as { results: Match[]; degraded: { signal: string; reason: string }[] };
  expect(reasons).toEqual([{ signal: 'semantic', reason: 'endpoint_unavailable' }]);
  await expect(rows(page)).toHaveCount(results.length);
  for (const [index, match] of results.entries()) {
    await expect(summaries(page).nth(index)).toHaveText(match.summary);
    const texts = await cells(page, index);
    expect(texts[2]).toBe('degraded');
    expect(texts[1]).toBe(match.explain.keyword.rank == null ? 'absent' : String(match.explain.keyword.rank));
    expect(texts[0]).toBe(match.score.toFixed(3));
  }
  await expect(rows(page).first().getByRole('cell').nth(3)).toHaveAttribute('title', 'semantic: endpoint_unavailable');
  await page.evaluate(() => window.scrollTo(0, 0));
  await screenshots(page, 'recall-degraded');

  // Semantic mode reports the error instead of a fabricated ranking.
  await run(page, 'replica switchover failover', 'semantic');
  const alert = page.getByRole('alert');
  await expect(alert).toContainText('embedding_unavailable');
  await expect(alert).toContainText('endpoint_unavailable');
  await expect(table(page)).toHaveCount(0);
  await expect(degraded).toHaveCount(0);
});

test('playground_discards_stale_results_on_a_slow_endpoint', async ({ page, fixtureUrl }) => {
  await page.goto(`${fixtureUrl}/#recall`);
  await recallForm(page).scopes([scope]);
  const degraded = page.getByRole('status', { name: 'Degraded signals' });
  // A new submission discards the previous results at once, and a slow endpoint is a timeout.
  await run(page, 'Zurich', 'keyword', '3');
  await expect(rows(page)).toHaveCount(1);
  await control(fixtureUrl, 'embedder slow');
  await run(page, 'switchover timeout probe', 'hybrid', '3');
  await expect(page.getByText('Running recall')).toBeVisible();
  await expect(table(page)).toHaveCount(0);
  await expect(degraded).toContainText('semantic: endpoint_timeout', { timeout: 15_000 });
  await expect(rows(page).first()).toBeVisible();
  expect((await cells(page, 0))[2]).toBe('degraded');

  // The latest results survive a visit to another view.
  await nav(page, 'Overview').click();
  await nav(page, 'Recall').click();
  await expect(degraded).toContainText('endpoint_timeout');
  await expect(rows(page).first()).toBeVisible();
});
