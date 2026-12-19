import { control, expect, screenshots, test } from './fixture';

const scope = 'work:platform';

test('memory_filters_compose_across_pages', async ({ page, fixtureUrl }) => {
  await page.goto(`${fixtureUrl}/#memories`);
  const toolbar = page.getByRole('form', { name: 'Memory filters' });
  const picker = toolbar.getByRole('button', { name: /^Scope / });
  const choose = async (text: string, name: RegExp) => {
    await picker.click();
    await page.getByRole('searchbox', { name: 'Search scopes' }).fill(text);
    await page.getByRole('dialog', { name: 'Choose scope' }).getByRole('button', { name }).click();
  };
  const filtersButton = toolbar.getByRole('button', { name: /^Filters/ });
  const filters = page.getByRole('group', { name: 'Filters' });
  const table = page.getByRole('table', { name: 'Memories' });
  const summaries = table.getByRole('rowheader');
  const prior = page.getByRole('button', { name: 'Previous' });
  const next = page.getByRole('button', { name: 'Next' });
  const lists: Record<string, unknown>[] = [];
  page.on('request', (req) => { if (req.url().endsWith('/ui/api/query')) lists.push(req.postDataJSON()); });
  await expect(picker).toHaveText(new RegExp(scope));
  await expect(summaries).toHaveCount(20);
  // Filters is closed and names no filter while only defaults apply.
  await expect(filters).toHaveCount(0);
  await expect(filtersButton).toHaveText(/^.Filters$/);
  await filtersButton.click();
  await expect(filtersButton).toHaveAttribute('aria-expanded', 'true');
  await filters.getByLabel('Kind').selectOption('fact');
  await filters.getByLabel('Pinned').selectOption('yes');
  await filters.getByLabel('Has near duplicates').check();
  await toolbar.getByLabel('Text contains').fill('REPLICA switchover');
  await toolbar.getByLabel('Text contains').press('Enter');
  await filters.getByLabel('Stale for').fill('1ms');
  await filters.getByLabel('Stale for').press('Enter');
  await expect(filtersButton).toHaveText(/Filters: kind fact, pinned, stale 1ms, near duplicates$/);
  const newest = ['Vienna', 'Stockholm', 'Seattle', 'Prague', 'Phoenix', 'Paris', 'Oslo', 'Montreal', 'Milan', 'Miami',
    'Madrid', 'London', 'Lisbon', 'Helsinki', 'Frankfurt', 'Dublin', 'Dallas', 'Chicago', 'Boston', 'Atlanta', 'Ashburn', 'Amsterdam']
    .map((site) => `Replica switchover verified in ${site}`);
  await expect(summaries).toHaveText(newest.slice(0, 20));
  expect(lists.at(-1)).toMatchObject({ scopes: [scope], kind: 'fact', pinned: true, has_near_duplicates: true, stale: '1ms', text_contains: 'REPLICA switchover' });
  await expect(table.getByRole('columnheader')).toHaveText(['Summary', 'Kind', 'Type', 'Validation', 'State', 'Pin', 'Created']);
  await next.click();
  await expect(summaries).toHaveText(newest.slice(20));
  await expect(next).toBeDisabled();
  await prior.click();
  await expect(summaries).toHaveText(newest.slice(0, 20));
  await next.click();
  await expect(summaries).toHaveText(newest.slice(20));
  // A group pattern: the same matches across `work:*`, paged from the start, with a Scope column.
  await choose('work', /^work: \(/);
  await expect(picker).toHaveText(/work:\*/);
  await expect(summaries).toHaveText(newest.slice(0, 20));
  expect(lists.at(-1)).toMatchObject({ scopes: ['work:*'], kind: 'fact', has_near_duplicates: true });
  expect(lists.at(-1)!.cursor).toBeUndefined();
  await expect(prior).toBeDisabled();
  await expect(table.getByRole('columnheader')).toHaveText(['Summary', 'Scope', 'Kind', 'Type', 'Validation', 'State', 'Pin', 'Created']);
  await expect(table.locator('tbody td.mono')).toHaveText(Array(20).fill(scope));
  await next.click();
  await expect(summaries).toHaveText(newest.slice(20));
  expect(lists.at(-1)).toMatchObject({ scopes: ['work:*'] });
  expect(lists.at(-1)!.cursor).toEqual(expect.any(String));
  await toolbar.getByLabel('Order').selectOption('oldest');
  await expect(summaries).toHaveText(newest.toReversed().slice(0, 20));
  await expect(prior).toBeDisabled();
  await filters.getByLabel('Stale for').fill('1h');
  await filters.getByLabel('Stale for').press('Enter');
  await expect(page.getByText('No matching memories')).toBeVisible();
  await choose('oncall', /^oncall\/emea/);
  await filters.getByLabel('Kind').selectOption('');
  await filters.getByLabel('Pinned').selectOption('');
  await filters.getByLabel('Has near duplicates').uncheck();
  await toolbar.getByLabel('Text contains').clear();
  await toolbar.getByLabel('Text contains').press('Enter');
  await filters.getByLabel('Stale for').clear();
  await filters.getByLabel('Stale for').press('Enter');
  await expect(summaries).toHaveText(['Notify the incident lead before rotating certificates']);
  await expect(filtersButton).toHaveText(/^.Filters$/);
  await choose('platform', new RegExp(`^${scope}`));
  await filters.getByLabel('State').selectOption('superseded');
  await expect(summaries).toHaveText(['Failover ownership sits with the storage team', 'The database on-call owns replica promotion']);
  await filters.getByLabel('State').selectOption('live');
  const request = page.waitForRequest((req) => req.url().endsWith('/ui/api/query') && req.postDataJSON().order === 'last_used');
  await toolbar.getByLabel('Order').selectOption('last_used');
  expect((await request).postDataJSON()).toMatchObject({ scopes: [scope], state: 'live', order: 'last_used' });
  await expect(summaries).toHaveCount(20);
  // Closing Filters keeps the criteria and names them.
  await filters.getByLabel('Kind').selectOption('note');
  await filtersButton.click();
  await expect(filters).toHaveCount(0);
  await expect(filtersButton).toHaveText(/Filters: kind note$/);
  // At 1024 px the toolbar controls stay on one row with equal heights, even with a long Filters summary.
  await filtersButton.click();
  await filters.getByLabel('Has near duplicates').check();
  await filters.getByLabel('Stale for').fill('30d');
  await filters.getByLabel('Stale for').press('Enter');
  for (const width of [1024, 1440]) {
    await page.setViewportSize({ width, height: 1000 });
    const boxes = await Promise.all([picker, toolbar.getByLabel('Text contains'), toolbar.getByLabel('Order'), filtersButton]
      .map(async (control) => (await control.boundingBox())!));
    for (const box of boxes) {
      expect(box.y).toBe(boxes[0].y);
      expect(box.height).toBe(30);
    }
  }
  await filtersButton.click();
  await expect(filtersButton).toHaveText(/Filters: kind note, stale 30d, near duplicates$/);
  await filtersButton.click();
  await screenshots(page, 'memories-filters-open');
});

test('memory_detail_shows_lineage_and_versions', async ({ page, fixtureUrl }) => {
  await page.goto(`${fixtureUrl}/#memories`);
  const read = async (operation: string, data: object) => {
    const response = await page.request.post(`${fixtureUrl}/ui/api/${operation}`, { data });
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
  const disclosure = (name: RegExp) => panel.locator('details.disclosure').filter({ has: page.locator('summary', { hasText: name }) });
  const text = panel.locator('.memory-text').first();
  const group = (name: string) => panel.getByRole('group', { name, exact: true });
  await expect(panel.getByRole('heading', { name: 'Memory detail' })).toBeFocused();
  expect(await panel.getByRole('heading', { name: 'Memory detail' }).evaluate((element) => getComputedStyle(element).outlineStyle)).toBe('solid');
  await expect(text).toContainText('Verify that replication lag is below 30 seconds.');
  await expect(field('managed source')).toHaveText('runbooks');
  await expect(panel.getByRole('region', { name: 'Source and metadata' })).toContainText('platform-sre');
  const usage = disclosure(/^Usage$/);
  await usage.locator('summary').click();
  await expect(field('Accesses', usage)).toHaveText(String(baseline.access_count));
  await expect(field('Uses', usage)).toHaveText(String(baseline.use_count));
  const embedding = disclosure(/^Embedding$/);
  await embedding.locator('summary').click();
  await expect(field('Chunks', embedding)).toHaveText('1');
  await expect(field('State', embedding)).toHaveText('embedded');
  const history = disclosure(/^History \(2 versions\)$/);
  await history.locator('summary').first().click();
  await history.locator('summary').filter({ hasText: /^v1 / }).click();
  await expect(history.getByText('Drain the write pool before promoting the read replica.', { exact: false })).toBeVisible();
  await expect(history.getByText('Verify that replication lag', { exact: false })).toHaveCount(0);
  await history.locator('summary').first().click();
  await page.evaluate(() => window.scrollTo(0, 0));
  await screenshots(page, 'memories-detail');

  await group('Derived into').getByRole('link').click();
  await expect(panel.getByRole('heading', { name: 'Replica promotion requires approval and a lag check' })).toBeVisible();
  const sources = group('Derived from').getByRole('link');
  await expect(sources).toHaveCount(2);
  const replacement = sources.and(page.locator(`:not([href$="/${id}"])`));
  const replacementId = (await replacement.getAttribute('href'))!.split('/').at(-1)!;
  const replacementUsage = (await get(replacementId)).usage;
  await replacement.click();
  await expect(text).toHaveText('The incident lead approves replica promotion');
  await group('Supersedes').getByRole('link').click();
  await expect(text).toHaveText('The database on-call owns replica promotion');
  await group('Supersedes').getByRole('link').click();
  await expect(text).toHaveText('Failover ownership sits with the storage team');
  // The default server flushes usage every two seconds.
  await new Promise((resolve) => setTimeout(resolve, 2200));
  expect((await get(id)).usage).toEqual(baseline);
  expect((await get(replacementId)).usage).toEqual(replacementUsage);
  await panel.getByRole('link', { name: 'Close' }).click();
  await expect(panel).toHaveCount(0);
  await expect(managed).toBeFocused();
  // Summaries are underlined only on hover or keyboard focus (`:focus-visible`), not on focus returned after a
  // pointer click; a click anywhere on the row opens the detail.
  await page.mouse.move(1, 1);
  await expect(managed).toHaveCSS('text-decoration-line', 'none');
  await page.keyboard.press('Tab');
  await page.keyboard.press('Shift+Tab');
  await expect(managed).toBeFocused();
  await expect(managed).toHaveCSS('text-decoration-line', 'underline');
  await expect(managed).toHaveCSS('outline-style', 'solid');
  const other = page.getByRole('table', { name: 'Memories' }).getByRole('row').filter({ hasText: 'The incident lead approves replica promotion' });
  await expect(other.getByRole('link')).toHaveCSS('text-decoration-line', 'none');
  await other.getByRole('cell').first().click();
  await expect(text).toHaveText('The incident lead approves replica promotion');
});

test('memories_filters_insights_needing_review', async ({ page, fixtureUrl }) => {
  const lists: Record<string, unknown>[] = [];
  page.on('request', (req) => { if (req.url().endsWith('/ui/api/query')) lists.push(req.postDataJSON()); });
  await page.goto(`${fixtureUrl}/#memories?scope=*&needs_review=1`);
  const toolbar = page.getByRole('form', { name: 'Memory filters' });
  await expect(toolbar.getByRole('button', { name: /^Filters/ })).toHaveText(/Filters: needs review$/);
  await expect(page.getByRole('status').filter({ hasText: 'No matching memories' })).toBeVisible();
  expect(lists.at(-1)).toMatchObject({ scopes: ['*'], needs_review: true, state: 'live' });
  // The criteria came from the link and left the URL; the checkbox turns the filter off again.
  await expect(page).toHaveURL(/#memories$/);
  await toolbar.getByRole('button', { name: /^Filters/ }).click();
  await page.getByRole('checkbox', { name: 'Insights needing review' }).uncheck();
  await expect(toolbar.getByRole('button', { name: /^Filters/ })).toHaveText(/Filters$/);
  await expect(page.getByRole('table', { name: 'Memories' }).getByRole('rowheader').first()).toBeVisible();
  expect(lists.at(-1)).not.toHaveProperty('needs_review');
});

test('memory_filters_compose_with_type_and_validation', async ({ page, fixtureUrl }) => {
  await control(fixtureUrl, 'structured');
  const lists: Record<string, unknown>[] = [];
  page.on('request', (req) => { if (req.url().endsWith('/ui/api/query')) lists.push(req.postDataJSON()); });
  await page.goto(`${fixtureUrl}/#memories?scope=promises:*&type=commitment`);
  const toolbar = page.getByRole('form', { name: 'Memory filters' });
  const table = page.getByRole('table', { name: 'Memories' });
  const summaries = table.getByRole('rowheader');
  const prior = page.getByRole('button', { name: 'Previous' });
  const next = page.getByRole('button', { name: 'Next' });
  const select = (label: string) => page.getByRole('group', { name: 'Filters' }).locator('label')
    .filter({ has: page.locator('span', { hasText: new RegExp(`^${label}$`) }) }).locator('select');
  await expect(toolbar.getByRole('button', { name: /^Filters/ })).toHaveText(/Filters: type commitment$/);
  await expect(summaries).toHaveCount(20);
  expect(lists.at(-1)).toMatchObject({ scopes: ['promises:*'], type: 'commitment', state: 'live' });
  // The plain note is not a commitment: it is left out here and is still there without the type.
  const firstPage = await summaries.allInnerTexts();
  await next.click();
  await expect(summaries).toHaveCount(9);
  const secondPage = await summaries.allInnerTexts();
  expect(new Set([...firstPage, ...secondPage]).size).toBe(firstPage.length + secondPage.length);
  expect(firstPage.length + secondPage.length).toBe(29);
  expect([...firstPage, ...secondPage]).not.toContain('Plain note about promises');
  await expect(next).toBeDisabled();
  // Changing a criterion starts over on the first page.
  await toolbar.getByRole('button', { name: /^Filters/ }).click();
  await select('Validation').selectOption('incomplete');
  await expect(summaries).toHaveText(['A promise nobody is owed']);
  await expect(prior).toHaveCount(0);
  expect(lists.at(-1)).toMatchObject({ type: 'commitment', validation: 'incomplete' });
  expect(lists.at(-1)!.cursor).toBeUndefined();
  await select('Validation').selectOption('untyped');
  await select('Type').selectOption('');
  await expect(summaries).toHaveText(['Plain note about promises']);
  await expect(toolbar.getByRole('button', { name: /^Filters/ })).toHaveText(/Filters: validation untyped$/);
  await expect(table.locator('tbody tr')).toContainText('Untyped');
  await select('Validation').selectOption('');
  await expect(summaries).toHaveCount(20);
});
