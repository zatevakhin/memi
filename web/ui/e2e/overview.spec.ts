import type { Page } from '@playwright/test';
import { control, expect, screenshots, test } from './fixture';

async function beforeApp(page: Page, url: string, scheme: 'light' | 'dark') {
  const release = Promise.withResolvers<void>();
  const held = Promise.withResolvers<void>();
  await page.route('**/assets/*.js', async (route) => {
    held.resolve();
    await release.promise;
    await route.continue();
  });
  try {
    await page.goto(url, { waitUntil: 'commit' });
    await held.promise;
    await expect(page.locator('html')).toHaveAttribute('data-theme', scheme);
    await expect(page.locator('html')).toHaveCSS('color-scheme', scheme);
    await expect(page.locator('html')).toHaveCSS('background-color', scheme === 'dark' ? 'rgb(22, 22, 20)' : 'rgb(243, 241, 233)');
    await expect(page.getByRole('heading', { name: 'Overview' })).toHaveCount(0);
  } finally {
    release.resolve();
    await page.unrouteAll({ behavior: 'wait' });
  }
}

test('auto_follows_the_browser_scheme', async ({ page, fixtureUrl }) => {
  await page.emulateMedia({ colorScheme: 'dark' });
  await beforeApp(page, fixtureUrl, 'dark');
  await expect(page.getByLabel('Theme')).toHaveValue('auto');
  await page.emulateMedia({ colorScheme: 'light' });
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'light');
  await expect(page.locator('html')).toHaveCSS('color-scheme', 'light');
});

test('saved_choice_wins_before_first_paint', async ({ page, fixtureUrl }) => {
  await page.emulateMedia({ colorScheme: 'light' });
  await page.goto(fixtureUrl);
  await page.getByLabel('Theme').selectOption('dark');
  await beforeApp(page, fixtureUrl, 'dark');
  await expect(page.getByLabel('Theme')).toHaveValue('dark');
  await page.emulateMedia({ colorScheme: 'dark' });
  await page.getByLabel('Theme').selectOption('light');
  await beforeApp(page, fixtureUrl, 'light');
  await expect(page.getByLabel('Theme')).toHaveValue('light');
});

type Counts = {
  total: number; states: Record<string, number>; kinds: Record<string, number>; unconsolidated: number;
  insights: number; pinned: number; never_used: number; latest_memory_at: string | null;
};
type Stats = Counts & { scopes: Record<string, Counts> };

const stateOrder = ['live', 'superseded', 'invalidated', 'inactive', 'forgotten', 'expired'];
const kindOrder = ['note', 'fact', 'preference', 'procedure', 'event', 'insight'];

async function api(page: Page, url: string, operation: string, data: object = {}) {
  const response = await page.request.post(`${url}/ui/api/${operation}`, { data });
  expect(response.ok()).toBe(true);
  return response.json();
}

/** The cells of a scope-table row: Live, Unconsolidated, Pinned, Insights, Never used, Latest memory. */
const cellsOf = (counts: Counts) => [counts.states.live ?? 0, counts.unconsolidated, counts.pinned, counts.insights, counts.never_used]
  .map((n) => n.toLocaleString('en-US')).concat(counts.latest_memory_at ? counts.latest_memory_at.slice(0, 10) : 'None');

const scopeRow = (page: Page, name: RegExp | string) => page.getByRole('table', { name: 'Scopes' }).getByRole('row')
  .filter({ has: page.getByRole('rowheader', { name, exact: typeof name === 'string' }) });

/** Captures the whole Overview: the viewport is as tall as the page, at most 2000 px. */
async function overviewScreenshots(page: Page, view: string, prepare?: () => Promise<void>) {
  await screenshots(page, view, { height: 'fit', prepare });
  expect(await page.evaluate(() => document.documentElement.scrollHeight)).toBeLessThanOrEqual(2000);
}

test.describe('re-embedding in progress', () => {
  test.use({ reindex: true });

  test('overview_reflects_the_running_server', async ({ page, fixtureUrl }) => {
    test.setTimeout(150_000);
    const response = (op: string) => page.waitForResponse(`${fixtureUrl}/ui/api/${op}`).then((r) => r.json());
    const statuses = Promise.all(['stats', 'embeddings.status', 'server.status'].map(response));
    await page.goto(fixtureUrl);
    const [stats, embeddings, server] = await statuses as [Stats, Record<string, never>, Record<string, never>];
    expect(stats.pinned).toBeGreaterThan(0);
    expect(stats.never_used).toBeGreaterThan(0);
    expect(stats.states.superseded).toBe(2);
    expect(embeddings.pending).toBeGreaterThan(0);
    expect(embeddings.reembedding).toBe(true);
    // Totals line.
    const live = Object.values(stats.scopes).filter((counts) => counts.states.live > 0).length;
    await expect(page.getByLabel('Totals')).toContainText(`${stats.states.live} live`);
    await expect(page.getByLabel('Totals')).toContainText(`${live} scopes`);
    await expect(page.getByLabel('Totals')).toContainText(`${stats.pinned} pinned`);
    const count = embeddings.embedded + embeddings.pending + embeddings.failed;
    await expect(page.getByLabel('Totals')).toContainText(`embedded ${embeddings.embedded}/${count}`);
    // Scope rows, groups expanded, and the store-wide state and kind rows.
    const table = page.getByRole('table', { name: 'Scopes' });
    await expect(table.getByRole('columnheader')).toHaveText(['Scope', 'Live', 'Unconsolidated', 'Pinned', 'Insights', 'Never used', 'Latest memory']);
    for (const button of await table.locator('button[aria-expanded=false]').all()) await button.click();
    for (const [scope, counts] of Object.entries(stats.scopes)) {
      if (counts.states.live === 0) continue;
      await expect(scopeRow(page, scope).getByRole('cell')).toHaveText(cellsOf(counts));
    }
    const totals = page.getByRole('region', { name: 'Scopes' }).locator('.totals-rows');
    await expect(totals.locator('div').filter({ hasText: /^States/ }).locator('dd > span'))
      .toHaveText(stateOrder.map((key) => `${key} ${stats.states[key]}`));
    await expect(totals.locator('div').filter({ hasText: /^Kinds/ }).locator('dd > span'))
      .toHaveText(kindOrder.map((key) => `${key} ${stats.kinds[key]}`));
    // Embeddings and server: the compact rows, the rest closed under `More server details`.
    const block = page.getByRole('region', { name: 'Embeddings and server' });
    const value = (label: string) => block.locator('.inline-fields > div, .fields > div')
      .filter({ has: page.getByText(label, { exact: true }) }).locator('dd');
    await expect(value('Server')).toHaveText(server.state);
    await expect(value('Coverage')).toHaveText(`${embeddings.embedded}/${count}`);
    await expect(value('Pending')).toHaveText(String(embeddings.pending));
    await expect(value('Failed')).toHaveText(String(embeddings.failed));
    await expect(value('Re-embedding')).toHaveText('in progress');
    await expect(value('Endpoint')).toHaveText('ok');
    await expect(value('Circuit')).toHaveText(embeddings.circuit);
    await expect(value('UI')).toHaveText(fixtureUrl);
    expect(server.mcp.enabled).toBe(true);
    await expect(value('MCP')).toHaveText(typeof server.subsystems.mcp === 'string' ? server.subsystems.mcp : 'ok');
    const more = block.locator('details');
    await expect(more.locator('summary')).toHaveText('More server details');
    await expect(value('PID')).toBeHidden();
    await more.locator('summary').click();
    await expect(value('PID')).toHaveText(String(server.pid));
    await expect(value('MCP URL')).toHaveText(server.mcp.url);
    await expect(value('Store size').locator('span')).toHaveAttribute('title', `${server.store.size_bytes} bytes`);
    await expect(value('Store size')).toHaveText(/^\d+(\.\d)? (B|KiB|MiB|GiB)$/);
    await more.locator('summary').click();
  });
});

test.describe('rework data', () => {
  test.use({ reworkData: true });

  test('overview_shows_what_needs_attention', async ({ page, fixtureUrl }) => {
    const lists: Record<string, unknown>[] = [];
    page.on('request', (req) => { if (req.url().endsWith('/ui/api/query')) lists.push(req.postDataJSON()); });
    const seeded = JSON.parse(await control(fixtureUrl, 'review')) as { unsupported: string; changed: string };
    await page.goto(fixtureUrl);
    const stats: Stats = await api(page, fixtureUrl, 'stats');
    const embeddings = await api(page, fixtureUrl, 'embeddings.status');
    const near = await api(page, fixtureUrl, 'query', { scopes: ['*'], has_near_duplicates: true, limit: 100 });
    const newest = await api(page, fixtureUrl, 'query', { scopes: ['*'], order: 'newest', limit: 8 });
    // Near-duplicate pairs in more than one scope, unconsolidated memories and one failed embedding.
    expect(new Set(near.items.map((m: { scope: string }) => m.scope)).size).toBeGreaterThan(1);
    expect(near.items.length).toBeLessThan(50);
    expect(stats.unconsolidated).toBeGreaterThan(0);
    expect(embeddings.failed).toBe(1);
    const attention = page.getByRole('region', { name: 'Needs attention' });
    await expect(attention.locator('dt')).toHaveText(['Insights to review', 'Incomplete records', 'With near-duplicates', 'Failed embeddings']);
    const value = (label: string) => attention.locator('.fields > div').filter({ has: page.getByText(label, { exact: true }) }).locator('dd');
    // An independent preference is not a problem: unconsolidated counts live in the scope table only.
    await expect(attention.getByText('Unconsolidated')).toHaveCount(0);
    const review = await api(page, fixtureUrl, 'query', { scopes: ['*'], needs_review: true, limit: 100 });
    const reviewIds = review.items.map((m: { id: string }) => m.id);
    expect(reviewIds).toEqual(expect.arrayContaining([seeded.unsupported, seeded.changed]));
    expect(reviewIds.length).toBeLessThan(50);
    const supports = review.items.map((m: { support: string }) => m.support);
    const unsupported = supports.filter((s: string) => s === 'unsupported').length;
    const changedSources = supports.filter((s: string) => s === 'needs_review').length;
    expect(unsupported).toBeGreaterThan(0);
    expect(changedSources).toBeGreaterThan(0);
    await expect(value('Insights to review')).toHaveText(`${reviewIds.length} (${unsupported} unsupported, ${changedSources} with changed sources)Show in Memories`);
    expect(lists).toContainEqual({ scopes: ['*'], needs_review: true, limit: 50 });
    await expect(value('With near-duplicates')).toHaveText(`${near.items.length}Show in Memories`);
    await expect(value('Failed embeddings')).toContainText('1');
    await expect(value('Failed embeddings')).toContainText(embeddings.last_error.message);
    // One bounded list read for the near-duplicate count.
    expect(lists).toContainEqual({ scopes: ['*'], has_near_duplicates: true, limit: 50 });

    // The review row opens Memories with that filter over all scopes.
    await value('Insights to review').getByRole('link', { name: 'Show in Memories' }).click();
    await expect(page).toHaveURL(/#memories$/);
    const filters = page.getByRole('form', { name: 'Memory filters' });
    await expect(filters.getByRole('button', { name: /^Scope / })).toHaveText(/All scopes/);
    await expect(filters.getByRole('button', { name: /^Filters/ })).toHaveText(/Filters: needs review$/);
    await expect(page.getByRole('table', { name: 'Memories' }).getByRole('rowheader')).toHaveCount(reviewIds.length);
    expect(lists.at(-1)).toMatchObject({ scopes: ['*'], needs_review: true, state: 'live' });
    await page.goBack();
    await expect(page).toHaveURL(new RegExp(`${fixtureUrl}/?$`));

    // The near-duplicate row opens Memories with that filter over all scopes.
    await value('With near-duplicates').getByRole('link', { name: 'Show in Memories' }).click();
    await expect(page).toHaveURL(/#memories$/);
    const toolbar = page.getByRole('form', { name: 'Memory filters' });
    await expect(toolbar.getByRole('button', { name: /^Scope / })).toHaveText(/All scopes/);
    await expect(toolbar.getByRole('button', { name: /^Filters/ })).toHaveText(/Filters: near duplicates$/);
    const memories = page.getByRole('table', { name: 'Memories' });
    await expect(memories.getByRole('rowheader')).toHaveCount(Math.min(20, near.items.length));
    await expect(memories.getByRole('columnheader', { name: 'Scope' })).toBeVisible();
    expect(lists.at(-1)).toMatchObject({ scopes: ['*'], has_near_duplicates: true, state: 'live' });

    // A newest memory row opens its detail in Overview.
    await page.goBack();
    await expect(page).toHaveURL(new RegExp(`${fixtureUrl}/?$`));
    const rows = page.getByRole('table', { name: 'Newest memories' }).locator('tbody tr');
    await expect(rows).toHaveCount(8);
    await expect(rows.getByRole('rowheader')).toHaveText(newest.items.map((m: { summary: string }) => m.summary));
    await rows.first().getByRole('cell').first().click();
    await expect(page).toHaveURL(new RegExp(`#overview/${newest.items[0].id}$`));
    const panel = page.getByRole('complementary', { name: 'Memory detail' });
    await expect(panel).toContainText(newest.items[0].scope);
    await expect(panel.getByText(newest.items[0].id)).toBeVisible();
    await expect(page.getByRole('region', { name: 'Newest memories' }).getByRole('link', { name: 'Live changes' })).toHaveAttribute('href', '#activity');
    await panel.getByRole('link', { name: 'Close' }).click();
    await expect(panel).toHaveCount(0);
    await expect(rows.first().getByRole('link')).toBeFocused();
  });

  test('a_correction_is_distinguishable_from_a_new_fact', async ({ page, fixtureUrl }) => {
    test.setTimeout(150_000);
    const ids = JSON.parse(await control(fixtureUrl, 'replacements')) as Record<string, string>;
    await page.setViewportSize({ width: 1440, height: 1000 });
    await page.goto(fixtureUrl);
    const newest = page.getByRole('table', { name: 'Newest memories' });
    // The standalone fact is among the newest records, so the section has to tell it from a replacement.
    await expect(newest.getByRole('link', { name: 'Release notes are published on Fridays' })).toBeVisible();
    const table = page.getByRole('table', { name: 'Recent replacements' });
    const rows = table.locator('tbody tr');
    await expect(rows.filter({ hasText: 'Reported correction' })).toHaveCount(1);
    await expect(rows.filter({ hasText: 'Reported change' })).toHaveCount(1);
    await expect(table.getByRole('link', { name: 'Release notes are published on Fridays' })).toHaveCount(0);
    const corrected = rows.filter({ hasText: 'The staging gateway listens on port 8443' });
    await expect(corrected).toHaveAttribute('data-reason', 'correction');
    await expect(corrected.getByRole('cell').first()).toHaveText('Reported correction');
    await expect(corrected.getByRole('link', { name: 'The staging gateway listens on port 8080' })).toHaveAttribute('href', `#overview/${ids.corrected_from}`);
    const changed = rows.filter({ hasText: 'Nightly builds run at four in the morning' });
    await expect(changed).toHaveAttribute('data-reason', 'changed');
    await expect(changed.getByRole('cell').first()).toHaveText('Reported change');
    await expect(changed.getByRole('link', { name: 'Nightly builds run at two in the morning' })).toHaveAttribute('href', `#overview/${ids.changed_from}`);
    // The sample is named and the reason is not presented as verification.
    const section = page.getByRole('region', { name: 'Recent replacements' });
    await expect(section).toContainText('Searched the newest 50 live memories');
    await expect(section).toContainText('not a finding that the new statement is true');
    // Rows open detail; the earlier record opens too, and Close returns focus to what opened it.
    await changed.getByRole('link', { name: 'Nightly builds run at four in the morning' }).click();
    await expect(page).toHaveURL(new RegExp(`#overview/${ids.changed}$`));
    const panel = page.getByRole('complementary', { name: 'Memory detail' });
    await expect(panel).toContainText('Nightly builds run at four in the morning');
    await panel.getByRole('link', { name: 'Close' }).click();
    await expect(changed.getByRole('link', { name: 'Nightly builds run at four in the morning' })).toBeFocused();
    await screenshots(page, 'overview-replacements', { height: 'fit' });
  });

  test('overview_groups_scopes_by_prefix', async ({ page, fixtureUrl }) => {
    test.setTimeout(150_000);
    await page.goto(fixtureUrl);
    const stats: Stats = await api(page, fixtureUrl, 'stats');
    const names = Object.keys(stats.scopes);
    const live = (name: string) => stats.scopes[name].states.live;
    for (const hidden of ['project:fleet', 'project:gallery', 'scratch', 'project:archive']) expect(names).not.toContain(hidden);
    const table = page.getByRole('table', { name: 'Scopes' });
    await expect(table).toBeVisible();
    const fleet = names.filter((name) => name.startsWith('fleet:') && live(name) > 0);
    const sum = fleet.reduce((n, name) => n + live(name), 0);
    const group = scopeRow(page, /^fleet: \(/);
    await expect(group.getByRole('cell').first()).toHaveText(sum.toLocaleString('en-US'));
    await expect(group.getByRole('rowheader')).toHaveText(`▸fleet: (${fleet.length})`);
    // The bare `fleet` is its own row, not a member of `fleet:`.
    await expect(scopeRow(page, 'fleet').getByRole('cell').first()).toHaveText(String(live('fleet')));
    // Groups start collapsed; the zero-live scopes stay folded.
    for (const name of [...fleet, 'project:legacy', 'inbox']) await expect(scopeRow(page, name)).toHaveCount(0);
    await expect(table.getByRole('rowheader', { name: '2 scopes without live memories' })).toBeVisible();
    await overviewScreenshots(page, 'overview-collapsed');

    await page.setViewportSize({ width: 1440, height: 1000 });
    await table.getByRole('button', { name: /^fleet: \(/ }).click();
    await expect(table.getByRole('button', { name: /^fleet: \(/ })).toHaveAttribute('aria-expanded', 'true');
    for (const name of fleet) await expect(scopeRow(page, name).getByRole('cell').first()).toHaveText(String(live(name)));
    await expect(table.locator('tbody tr.member')).toHaveCount(fleet.length);
    await table.getByRole('button', { name: '2 scopes without live memories' }).click();
    for (const name of ['inbox', 'project:legacy']) {
      await expect(scopeRow(page, name).getByRole('cell').first()).toHaveText('0');
      await expect(scopeRow(page, name).getByRole('cell').first().locator('.muted')).toHaveCount(1);
    }
    await table.getByRole('button', { name: '2 scopes without live memories' }).click();
    await expect(scopeRow(page, 'inbox')).toHaveCount(0);
    await overviewScreenshots(page, 'overview-expanded');
  });
});

test('incomplete_does_not_mean_false', async ({ page, fixtureUrl }) => {
  await page.setViewportSize({ width: 1440, height: 1000 });
  await control(fixtureUrl, 'structured');
  const seeded = JSON.parse(await control(fixtureUrl, 'review')) as { unsupported: string; changed: string };
  await page.goto(fixtureUrl);
  const attention = page.getByRole('region', { name: 'Needs attention' });
  const value = (label: string) => attention.locator('.fields > div').filter({ has: page.getByText(label, { exact: true }) }).locator('dd');
  // Missing information and stale evidence are separate rows with their own counts.
  await expect(value('Incomplete records')).toContainText(/^1\s*\(beneficiary missing\)/);
  await expect(value('Insights to review')).toContainText('2 (1 unsupported, 1 with changed sources)');
  const incompleteRequest = page.waitForRequest((req) => req.url().endsWith('/ui/api/query') && req.postDataJSON().validation === 'incomplete');
  await page.reload();
  expect((await incompleteRequest).postDataJSON()).toEqual({ scopes: ['*'], validation: 'incomplete', limit: 50 });

  await value('Incomplete records').getByRole('link', { name: 'Show in Memories' }).click();
  const filters = page.getByRole('form', { name: 'Memory filters' });
  await expect(filters.getByRole('button', { name: /^Filters/ })).toHaveText(/Filters: validation incomplete$/);
  const table = page.getByRole('table', { name: 'Memories', exact: true });
  await expect(table.getByRole('rowheader')).toHaveText(['A promise nobody is owed']);
  const row = table.locator('tbody tr');
  await expect(row).toContainText('Incomplete: beneficiary missing');
  // Incomplete is not invalid: the record is live, and the detail says what is open without a way to change it.
  await expect(row).toContainText('live');
  await row.getByRole('link').click();
  const panel = page.getByRole('complementary', { name: 'Memory detail' });
  await expect(panel.getByRole('group', { name: 'Validation issues' })).toContainText('beneficiary is missing');
  await expect(panel.getByRole('group', { name: 'Validation issues' })).toContainText('Incomplete is not false');
  await expect(panel.getByRole('button', { name: /save|complete|fix|edit/i })).toHaveCount(0);
  await screenshots(page, 'overview-incomplete');

  // The evidence review lists the affected claims and not the promise.
  await page.goto(fixtureUrl);
  await value('Insights to review').getByRole('link', { name: 'Show in Memories' }).click();
  await expect(table.getByRole('rowheader').first()).toBeVisible();
  expect(await table.getByRole('rowheader').allInnerTexts()).toEqual(expect.arrayContaining(['Unsupported insight', 'Changed insight']));
  await expect(table.getByRole('rowheader').filter({ hasText: 'A promise nobody is owed' })).toHaveCount(0);
  for (const id of [seeded.unsupported, seeded.changed]) {
    const record = (await (await page.request.post(`${fixtureUrl}/ui/api/get`, { data: { ids: [id] } })).json()).memories[0];
    expect(record.state).toBe('live');
  }
});
