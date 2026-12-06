import type { Page } from '@playwright/test';
import { expect, screenshots, test } from './fixture';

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

test.describe('re-embedding in progress', () => {
  test.use({ reindex: true });

  test('overview_reflects_the_running_server', async ({ page, fixtureUrl }) => {
    const response = (op: string) => page.waitForResponse(`${fixtureUrl}/api/${op}`).then((r) => r.json());
    const statuses = Promise.all(['stats', 'embeddings.status', 'server.status'].map(response));
    await page.goto(fixtureUrl);
    const [stats, embeddings, server] = await statuses;
    const states = page.getByRole('table', { name: 'Counts by state' });
    const kinds = page.getByRole('table', { name: 'Counts by kind' });
    const other = page.getByRole('table', { name: 'Other counts' });
    const stateOrder = ['live', 'superseded', 'invalidated', 'inactive', 'forgotten', 'expired'];
    const kindOrder = ['note', 'fact', 'preference', 'procedure', 'event', 'insight'];
    await expect(states.getByRole('columnheader')).toHaveText(['Scope', 'Total', ...stateOrder]);
    await expect(kinds.getByRole('columnheader')).toHaveText(['Scope', ...kindOrder]);
    await expect(other.getByRole('columnheader')).toHaveText(['Scope', 'Unconsolidated', 'Pinned', 'Never used']);
    expect(stats.insights).toBe(stats.kinds.insight);
    for (const [label, counts] of [['All scopes', stats], ...Object.entries(stats.scopes)] as [string, typeof stats][]) {
      const cells = (table: typeof states) => table.getByRole('row')
        .filter({ has: page.getByRole('rowheader', { name: label, exact: true }) }).getByRole('cell');
      await expect(cells(states)).toHaveText([counts.total, ...stateOrder.map((key) => counts.states[key])].map(String));
      await expect(cells(kinds)).toHaveText(kindOrder.map((key) => String(counts.kinds[key])));
      await expect(cells(other)).toHaveText([counts.unconsolidated, counts.pinned, counts.never_used].map(String));
    }
    expect(stats.pinned).toBeGreaterThan(0);
    expect(stats.never_used).toBeGreaterThan(0);
    expect(stats.states.superseded).toBe(2);
    expect(embeddings.pending).toBeGreaterThan(0);
    expect(embeddings.reembedding).toBe(true);
    const value = (section: string, label: string) => page.getByRole('region', { name: section })
      .locator('.fields > div').filter({ has: page.getByText(label, { exact: true }) }).locator('dd');
    const count = embeddings.embedded + embeddings.pending + embeddings.failed;
    await expect(value('Embeddings', 'Coverage')).toHaveText(`${embeddings.embedded} / ${count}`);
    await expect(value('Embeddings', 'Pending')).toHaveText(String(embeddings.pending));
    await expect(value('Embeddings', 'Failed')).toHaveText(String(embeddings.failed));
    await expect(value('Embeddings', 'Re-embedding')).toHaveText('In progress');
    await expect(value('Embeddings', 'Endpoint health')).toHaveText('ok');
    await expect(value('Server', 'PID')).toHaveText(String(server.pid));
    await expect(value('Server', 'Status')).toHaveText(server.state);
    expect(server.mcp.enabled).toBe(true);
    await expect(value('Server', 'MCP enabled')).toHaveText('Yes');
    await expect(value('Server', 'MCP TCP')).toHaveText(server.mcp.tcp);
    await expect(value('Server', 'UI URL')).toHaveText(fixtureUrl);
    await expect(value('Server', 'Store size').locator('span')).toHaveAttribute('title', `${server.store.size_bytes} bytes`);
    await expect(value('Server', 'Store size')).toHaveText(/^\d+(\.\d)? (B|KiB|MiB|GiB)$/);
    await screenshots(page, 'overview');
  });
});
