import { expect, screenshots, test } from './fixture';

const scope = 'work:platform';

test('memory_filters_compose_across_pages', async ({ page, fixtureUrl }) => {
  await page.goto(`${fixtureUrl}/#memories`);
  const filter = page.getByRole('form', { name: 'Memory filters' });
  const apply = filter.getByRole('button', { name: 'Apply filters' });
  const table = page.getByRole('table', { name: 'Memories' });
  const summaries = table.getByRole('rowheader');
  const prior = page.getByRole('button', { name: 'Previous' });
  const next = page.getByRole('button', { name: 'Next' });
  await expect(filter.getByLabel('Scope')).toHaveValue(scope);
  await expect(summaries).toHaveCount(20);
  await filter.getByLabel('Kind').selectOption('fact');
  await filter.getByLabel('Pinned').selectOption('yes');
  await filter.getByLabel('Has near duplicates').check();
  await filter.getByLabel('Text contains').fill('REPLICA switchover');
  await filter.getByLabel('Stale for').fill('1ms');
  await apply.click();
  const newest = ['Vienna', 'Stockholm', 'Seattle', 'Prague', 'Phoenix', 'Paris', 'Oslo', 'Montreal', 'Milan', 'Miami',
    'Madrid', 'London', 'Lisbon', 'Helsinki', 'Frankfurt', 'Dublin', 'Dallas', 'Chicago', 'Boston', 'Atlanta', 'Ashburn', 'Amsterdam']
    .map((site) => `Replica switchover verified in ${site}`);
  await expect(summaries).toHaveText(newest.slice(0, 20));
  await next.click();
  await expect(summaries).toHaveText(newest.slice(20));
  await expect(next).toBeDisabled();
  await prior.click();
  await expect(summaries).toHaveText(newest.slice(0, 20));
  await next.click();
  await expect(summaries).toHaveText(newest.slice(20));
  await filter.getByLabel('Order').selectOption('oldest');
  await apply.click();
  await expect(summaries).toHaveText(newest.toReversed().slice(0, 20));
  await expect(prior).toBeDisabled();
  await filter.getByLabel('Stale for').fill('1h');
  await apply.click();
  await expect(page.getByText('No matching memories')).toBeVisible();
  await filter.getByLabel('Scope').selectOption('oncall/emea');
  await filter.getByLabel('Kind').selectOption('');
  await filter.getByLabel('Pinned').selectOption('');
  await filter.getByLabel('Has near duplicates').uncheck();
  await filter.getByLabel('Text contains').clear();
  await filter.getByLabel('Stale for').clear();
  await apply.click();
  await expect(summaries).toHaveText(['Notify the incident lead before rotating certificates']);
  await filter.getByLabel('Scope').selectOption(scope);
  await filter.getByLabel('State').selectOption('superseded');
  await apply.click();
  await expect(summaries).toHaveText(['Failover ownership sits with the storage team', 'The database on-call owns replica promotion']);
  await filter.getByLabel('State').selectOption('live');
  await filter.getByLabel('Order').selectOption('last_used');
  const request = page.waitForRequest((req) => req.url().endsWith('/api/list') && req.postDataJSON().order === 'last_used');
  await apply.click();
  expect((await request).postDataJSON()).toMatchObject({ scope, state: 'live', order: 'last_used' });
  await expect(summaries).toHaveCount(20);
});

test('memory_detail_shows_lineage_and_versions', async ({ page, fixtureUrl }) => {
  await page.goto(`${fixtureUrl}/#memories`);
  const read = async (operation: string, data: object) => {
    const response = await page.request.post(`${fixtureUrl}/api/${operation}`, { data });
    expect(response.ok()).toBe(true);
    return response.json();
  };
  const managed = page.getByRole('table', { name: 'Memories' }).getByRole('link', { name: 'Database failover', exact: false });
  const id = (await managed.getAttribute('href'))!.split('/').at(-1)!;
  const get = async (id: string) => (await read('get', { ids: [id], include_forgotten: true })).memories[0];
  const baseline = (await get(id)).usage;
  expect(baseline.access_count).toBeGreaterThan(0);
  expect(baseline.use_count).toBeGreaterThan(0);
  // Opened from the keyboard, the focused detail heading shows the focus ring (a pointer click does not; see Map).
  await managed.focus();
  await page.keyboard.press('Enter');
  const panel = page.getByRole('complementary', { name: 'Memory detail' });
  const field = (label: string, within = panel) => within.locator('.fields > div').filter({ has: page.getByText(label, { exact: true }) }).locator('dd');
  await expect(panel.getByRole('heading', { name: 'Memory detail' })).toBeFocused();
  expect(await panel.getByRole('heading', { name: 'Memory detail' }).evaluate((element) => getComputedStyle(element).outlineStyle)).toBe('solid');
  await expect(panel.getByText('Verify that replication lag is below 30 seconds.', { exact: false })).toBeVisible();
  await expect(field('Managed source')).toHaveText('runbooks');
  await expect(field('Accesses')).toHaveText(String(baseline.access_count));
  await expect(field('Uses')).toHaveText(String(baseline.use_count));
  await expect(field('Chunks')).toHaveText('1');
  await expect(field('State', panel.getByRole('region', { name: 'Embedding' }))).toHaveText('embedded');
  await expect(field('Metadata', panel.getByRole('region', { name: 'Metadata', exact: true }))).toContainText('platform-sre');
  const history = panel.getByRole('region', { name: 'Version history' });
  await history.locator('summary').filter({ hasText: 'Version 1' }).click();
  await expect(history.getByText('Drain the write pool before promoting the read replica.', { exact: false })).toBeVisible();
  await expect(history.getByText('Verify that replication lag', { exact: false })).toHaveCount(0);
  await history.locator('summary').filter({ hasText: 'Version 1' }).click();
  await page.evaluate(() => window.scrollTo(0, 0));
  await screenshots(page, 'memories-detail');

  const lineage = panel.getByRole('region', { name: 'Links and lineage' });
  await lineage.getByRole('listitem').filter({ hasText: 'Source for' }).getByRole('link').click();
  await expect(panel.getByRole('heading', { name: 'Replica promotion requires approval and a lag check' })).toBeVisible();
  const sources = lineage.getByRole('listitem').filter({ hasText: 'Derived from' }).getByRole('link');
  await expect(sources).toHaveCount(2);
  const replacement = sources.and(page.locator(`:not([href$="/${id}"])`));
  const replacementId = (await replacement.getAttribute('href'))!.split('/').at(-1)!;
  const replacementUsage = (await get(replacementId)).usage;
  await replacement.click();
  await expect(panel.getByRole('heading', { name: 'The incident lead approves replica promotion' })).toBeVisible();
  await lineage.getByRole('listitem').filter({ hasText: /^Supersedes / }).getByRole('link').click();
  await expect(panel.getByRole('heading', { name: 'The database on-call owns replica promotion' })).toBeVisible();
  await lineage.getByRole('listitem').filter({ hasText: /^Supersedes / }).getByRole('link').click();
  await expect(panel.getByRole('heading', { name: 'Failover ownership sits with the storage team' })).toBeVisible();
  // The default server flushes usage every two seconds.
  await new Promise((resolve) => setTimeout(resolve, 2200));
  expect((await get(id)).usage).toEqual(baseline);
  expect((await get(replacementId)).usage).toEqual(replacementUsage);
  await panel.getByRole('link', { name: 'Close' }).click();
  await expect(panel).toHaveCount(0);
  await expect(managed).toBeFocused();
  // Summaries are underlined only on hover or focus; a click anywhere on the row opens the detail.
  await expect(managed).toHaveCSS('text-decoration-line', 'underline');
  const other = page.getByRole('table', { name: 'Memories' }).getByRole('row').filter({ hasText: 'The incident lead approves replica promotion' });
  await expect(other.getByRole('link')).toHaveCSS('text-decoration-line', 'none');
  await other.getByRole('cell').first().click();
  await expect(panel.getByRole('heading', { name: 'The incident lead approves replica promotion' })).toBeVisible();
});
