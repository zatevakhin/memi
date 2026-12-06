import type { Page } from '@playwright/test';
import { control, expect, screenshots, test } from './fixture';

const scope = 'work:platform';

type Match = {
  id: string; summary: string; score: number;
  explain: {
    keyword: { rank: number | null }; semantic: { rank: number | null }; fused: number; importance: number; pinned: number;
    activation: { contribution: number };
  };
};

const form = (page: Page) => page.getByRole('form', { name: 'Recall playground' });
const table = (page: Page) => page.getByRole('table', { name: 'Recall results' });
const rows = (page: Page) => table(page).locator('tbody tr');

async function run(page: Page, query: string, mode: string, limit = '10') {
  await form(page).getByLabel('Query').fill(query);
  await form(page).getByLabel('Mode').selectOption(mode);
  await form(page).getByLabel('Limit').fill(limit);
  const request = page.waitForRequest((req) => req.url().endsWith('/api/recall'));
  await form(page).getByRole('button', { name: 'Run recall' }).click();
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

test('playground_displays_the_actual_explanation', async ({ page, fixtureUrl }) => {
  await page.goto(`${fixtureUrl}/#recall`);
  await expect(page.getByText('No recall run yet')).toBeVisible();
  await expect(form(page).getByRole('checkbox', { name: scope })).toBeVisible();
  await form(page).getByRole('checkbox', { name: scope }).check();
  await form(page).getByRole('checkbox', { name: 'oncall/emea' }).check();
  await form(page).getByLabel('Kind').selectOption('fact');
  await form(page).getByLabel('Pinned').selectOption('yes');
  await form(page).getByLabel('Min importance').fill('0.1');
  const submitted = await run(page, 'replica switchover', 'hybrid', '7');
  const body = submitted.postDataJSON();
  expect(body).toMatchObject({
    query: 'replica switchover', mode: 'hybrid', scopes: [scope, 'oncall/emea'], kind: 'fact', pinned: true, min_importance: 0.1, limit: 7,
  });
  await expect(rows(page)).toHaveCount(7);

  // The same request through the read API (no-touch, always explained) gives the same ordered results and numbers.
  const response = await page.request.post(`${fixtureUrl}/api/recall`, { data: body });
  expect(response.ok()).toBe(true);
  const { results } = await response.json() as { results: Match[] };
  expect(results).toHaveLength(7);
  for (const [index, match] of results.entries()) {
    await expect(rows(page).nth(index).getByRole('rowheader')).toHaveText(match.summary);
    expect(await cells(page, index)).toEqual(expected(match));
  }
  const first = results[0].explain;
  expect(first.keyword.rank).not.toBeNull();
  expect(first.semantic.rank).not.toBeNull();
  expect(first.pinned).toBeGreaterThan(0);
  await expect(rows(page).first().getByRole('cell').nth(3)).toHaveAttribute('title', /^score .*similarity .*chunk \d+$/);

  // A result opens the shared detail panel and stays in the list.
  const panel = page.getByRole('complementary', { name: 'Memory detail' });
  await rows(page).first().getByRole('link').click();
  await expect(page).toHaveURL(new RegExp(`#recall/${results[0].id}$`));
  await expect(panel.getByRole('heading', { name: results[0].summary })).toBeVisible();
  await expect(rows(page)).toHaveCount(7);
  await expect(rows(page).first()).toHaveAttribute('data-selected', 'true');
  // Near duplicates are named by their summaries, with the ID as the link target and title.
  const duplicates = panel.locator('.near-list li');
  await expect(duplicates.first().getByRole('link', { name: /^Replica switchover verified in / })).toHaveAttribute('title', /^[0-9a-f-]{36}$/);
  await expect(duplicates.first()).toHaveText(/^\d\.\d{3} Replica switchover verified in /);
  await page.evaluate(() => window.scrollTo(0, 0));
  await screenshots(page, 'recall-results');
  await panel.getByRole('link', { name: 'Close' }).click();
  await expect(panel).toHaveCount(0);

  // Absent signals, zero contributions and unused signals are shown differently.
  await form(page).getByLabel('Kind').selectOption('');
  await form(page).getByLabel('Pinned').selectOption('no');
  await form(page).getByLabel('Min importance').clear();
  await run(page, 'Zurich', 'hybrid', '5');
  await expect(rows(page)).toHaveCount(5);
  const keyword = await rows(page).evaluateAll((all) => all.map((row) => row.querySelectorAll('td')[2].textContent));
  expect(keyword[0]).toBe('1');
  expect(keyword.slice(1)).toEqual(Array(4).fill('absent'));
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
  await expect(form(page).getByRole('checkbox', { name: scope })).toBeVisible();
  await form(page).getByRole('checkbox', { name: scope }).check();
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
    await expect(rows(page).nth(index).getByRole('rowheader')).toHaveText(match.summary);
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
  await expect(form(page).getByRole('checkbox', { name: scope })).toBeVisible();
  await form(page).getByRole('checkbox', { name: scope }).check();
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
  await page.getByRole('link', { name: 'Overview' }).click();
  await page.getByRole('link', { name: 'Recall' }).click();
  await expect(degraded).toContainText('endpoint_timeout');
  await expect(rows(page).first()).toBeVisible();
});
