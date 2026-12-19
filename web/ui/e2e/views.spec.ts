import type { Locator, Page } from '@playwright/test';
import { contextForm, control, expect, recallForm, screenshots, test } from './fixture';

test.use({ reworkData: true });

/** D4.1: one header row, no repeated view title, and the view's toolbar as its first row, right below the header. */
async function shell(page: Page, view: string) {
  await expect(page.locator('.shell nav [aria-current=page]')).toHaveText(view);
  await expect(page.locator('h1')).toHaveCount(0);
  await expect(page.getByRole('heading', { name: view, exact: true })).toHaveCount(0);
  const first = page.locator('main .toolbar');
  await expect(first).toHaveCount(1);
  const header = (await page.locator('.shell').boundingBox())!;
  const toolbar = (await first.boundingBox())!;
  expect(toolbar.y - (header.y + header.height)).toBeLessThanOrEqual(12);
}

/** Tabs to a table's first row link from the top of the page: it shows the 2px ring (`:focus-visible`), underlined. */
async function keyboardRing(page: Page, link: Locator) {
  await page.locator('.brand').click();
  for (let presses = 0; presses < 40 && !await link.evaluate((node) => node === document.activeElement); presses += 1) {
    await page.keyboard.press('Tab');
  }
  await expect(link).toBeFocused();
  await expect(link).toHaveCSS('outline-style', 'solid');
  await expect(link).toHaveCSS('outline-width', '2px');
  await expect(link).toHaveCSS('text-decoration-line', 'underline');
  await link.blur();
}

test('views_follow_the_shell_and_hierarchy_rules', async ({ page, fixtureUrl }) => {
  test.setTimeout(150_000);
  await page.setViewportSize({ width: 1440, height: 1000 });
  await page.goto(fixtureUrl);
  await expect(page.getByRole('table', { name: 'Scopes' })).toBeVisible();
  await shell(page, 'Overview');
  // Zero counts are muted; section labels are one level.
  const zero = page.getByRole('table', { name: 'Scopes' }).locator('td .muted').first();
  await expect(zero).toHaveText('0');
  await expect(page.locator('.section-label').first()).toHaveCSS('text-transform', 'uppercase');
  await expect(page.locator('thead th').first()).toHaveCSS('text-transform', 'none');
  await keyboardRing(page, page.getByRole('table', { name: 'Newest memories' }).getByRole('link').first());
  await screenshots(page, 'view-overview');

  await page.getByRole('link', { name: 'Memories', exact: true }).click();
  await page.getByRole('button', { name: /^Scope / }).click();
  await page.getByRole('searchbox', { name: 'Search scopes' }).fill('rig6');
  await page.getByRole('dialog', { name: 'Choose scope' }).getByRole('button', { name: /^fleet:rig6/ }).click();
  const table = page.getByRole('table', { name: 'Memories' });
  await expect(table.getByRole('rowheader').first()).toBeVisible();
  await shell(page, 'Memories');
  // Summaries are clamped to two lines.
  const clamp = table.locator('.clamp').first();
  expect(await clamp.evaluate((node) => getComputedStyle(node).webkitLineClamp)).toBe('2');
  for (const row of await table.locator('tbody th .clamp').all()) {
    expect(await row.evaluate((node) => node.getBoundingClientRect().height)).toBeLessThanOrEqual(41);
  }
  await keyboardRing(page, table.getByRole('rowheader').first().getByRole('link'));
  await screenshots(page, 'view-memories');

  await page.getByRole('link', { name: 'Recall' }).click();
  const recall = recallForm(page);
  await recall.scopes(['fleet:rig6', 'project:memi']);
  await recall.query.fill('rig6 gpu driver embedding');
  await recall.run.click();
  await expect(page.getByRole('table', { name: 'Recall results' }).locator('tbody tr').first()).toBeVisible();
  await shell(page, 'Recall');
  await keyboardRing(page, page.getByRole('table', { name: 'Recall results' }).getByRole('rowheader').first().getByRole('link'));
  await screenshots(page, 'view-recall');

  await page.getByRole('link', { name: 'Map' }).click();
  await expect(page.locator('.map-plot')).toHaveAttribute('data-ready', 'true', { timeout: 30_000 });
  await shell(page, 'Map');
  await screenshots(page, 'view-map');

  await page.getByRole('link', { name: 'Activity' }).click();
  await expect(page.getByRole('status', { name: 'Connection' })).toContainText('Live');
  await control(fixtureUrl, 'remember fleet:rig6 Driver 550 verified again after the kernel update');
  await control(fixtureUrl, 'remember project:memi Detail view shows lineage groups');
  await expect.poll(() => page.getByRole('table', { name: 'Changes' }).locator('tbody tr').count()).toBeGreaterThanOrEqual(4);
  await shell(page, 'Activity');
  await screenshots(page, 'view-activity');
});

for (const width of [1440, 1024]) {
  test(`context_keyboard_inspection_at_${width}`, async ({ page, fixtureUrl }) => {
    test.setTimeout(150_000);
    await control(fixtureUrl, 'briefing');
    await page.setViewportSize({ width, height: 1000 });
    await page.goto(`${fixtureUrl}/#context`);
    const context = contextForm(page);
    await context.scopes(['brief:demo']);
    await context.query.fill('canary');
    // Enter in the query runs the preview.
    const sent = page.waitForRequest((request) => request.url().endsWith('/ui/api/context'));
    await context.query.press('Enter');
    await sent;
    const items = page.getByRole('list').filter({ has: page.locator('li') }).locator('xpath=self::ol');
    await expect(items.locator('> li').first()).toBeVisible();
    const briefing = await page.getByLabel('Briefing Markdown').innerText();
    const link = items.locator('> li').nth(1).getByRole('link');
    const summary = await link.innerText();
    await link.focus();
    await page.keyboard.press('Enter');
    const panel = page.getByRole('complementary', { name: 'Memory detail' });
    await expect(panel).toContainText(summary);
    await expect(page).toHaveURL(/#context\/[0-9a-f-]{36}$/);
    await expect(panel.getByRole('heading', { name: 'Memory detail' })).toBeFocused();
    // Below 1200 px the detail is a drawer, from 1200 px a column; the request stays visible behind or beside it.
    const box = (await panel.boundingBox())!;
    if (width >= 1200) expect(box.x + box.width).toBeLessThanOrEqual(width + 0.5);
    else expect(box.x + box.width).toBeGreaterThanOrEqual(width - 1);
    await screenshots(page, `context-detail-${width}`);
    await page.keyboard.press('Escape');
    await expect(panel).toHaveCount(0);
    await expect(page).toHaveURL(/#context$/);
    await expect(link).toBeFocused();
    await expect(context.query).toHaveValue('canary');
    await expect(context.picker).toHaveText(/brief:demo/);
    await expect(page.getByLabel('Briefing Markdown')).toHaveText(briefing);
  });
}

// The Views page: discovery of packages and saved questions, typed parameters and the server's own pages.
test.describe('views page', () => {
  test.use({ reworkData: false });

  const form = (page: Page) => page.getByRole('form', { name: 'View parameters' });
  const rows = (page: Page) => page.getByRole('table', { name: 'View rows' }).getByRole('rowheader');
  const ids = (page: Page) => page.getByRole('table', { name: 'View rows' }).locator('tbody tr td:last-child').allInnerTexts();

  /** Chooses a scope or group in the question's picker by the start of its name. */
  async function chooseScope(page: Page, search: string, name: RegExp) {
    await form(page).getByRole('button', { name: /^Scope / }).click();
    await page.getByRole('searchbox', { name: 'Search scopes' }).fill(search);
    await page.getByRole('dialog', { name: 'Choose scope' }).getByRole('button', { name }).click();
  }

  async function runByPerson(page: Page, scope: { search: string; name: RegExp }, person: string) {
    await page.getByRole('button', { name: 'Open commitments.by-person' }).click();
    await expect(page.locator('#question-heading')).toBeFocused();
    await chooseScope(page, scope.search, scope.name);
    await form(page).getByLabel(/^person/).fill(person);
    await form(page).getByRole('button', { name: 'Run' }).click();
  }

  /** A filter select by its visible label (its accessible name also holds its options, so `Type` would match `untyped`). */
  const select = (filters: Locator, label: string) => filters.locator('label')
    .filter({ has: filters.page().locator('span', { hasText: new RegExp(`^${label}$`) }) }).locator('select');

  const demo = { search: 'promises:demo', name: /^promises:demo/ };

  test('a_store_with_only_core', async ({ page, fixtureUrl }) => {
    await page.goto(`${fixtureUrl}/#views`);
    await expect(page.locator('.shell nav [aria-current=page]')).toHaveText('Views');
    await expect(page.getByRole('status').filter({ hasText: 'No packages or saved views yet' })).toBeVisible();
    // Everything else still works on plain records.
    await page.getByRole('link', { name: 'Memories', exact: true }).click();
    await expect(page.getByRole('table', { name: 'Memories' }).getByRole('rowheader').first()).toBeVisible();
    await page.getByRole('link', { name: 'Recall' }).click();
    await expect(recallForm(page).form).toBeVisible();
    await page.getByRole('link', { name: 'Context' }).click();
    await expect(contextForm(page).form).toBeVisible();
    await page.getByRole('link', { name: 'Graph' }).click();
    await expect(page.getByText('Open a memory and choose Show graph')).toBeVisible();
    await page.getByRole('link', { name: 'Map' }).click();
    await expect(page.locator('.map-plot')).toHaveAttribute('data-ready', 'true', { timeout: 30_000 });
    await page.getByRole('link', { name: 'Activity' }).click();
    await expect(page.getByRole('status', { name: 'Connection' })).toContainText('Live');
    // Memories offers only the built-in kinds and no types.
    await page.goto(`${fixtureUrl}/#memories`);
    await page.getByRole('button', { name: /^Filters/ }).click();
    const filters = page.getByRole('group', { name: 'Filters' });
    await expect(select(filters, 'Kind').locator('option')).toHaveText(['Any', 'note', 'fact', 'preference', 'procedure', 'event', 'insight']);
    await expect(select(filters, 'Type').locator('option')).toHaveText(['Any']);
  });

  test('add_a_domain_after_deployment', async ({ page, fixtureUrl }) => {
    await page.setViewportSize({ width: 1440, height: 1000 });
    await page.goto(`${fixtureUrl}/#views`);
    await expect(page.getByRole('status').filter({ hasText: 'No packages or saved views yet' })).toBeVisible();
    const title = await page.title();
    const ids = JSON.parse(await control(fixtureUrl, 'domain'));
    await page.reload();
    const machines = page.locator('[data-package=machines]');
    await expect(machines).toBeVisible();
    // The HTML in descriptions is text: no element was made from it and no script ran.
    await expect(machines).toContainText('<img src=x onerror=');
    await expect(machines).toContainText('<script>document.title=');
    await expect(page.locator('img[src="x"]')).toHaveCount(0);
    await expect(machines.locator('b')).toHaveCount(0);
    expect(await page.title()).toBe(title);
    await expect(machines).toContainText('Bound to machines:*');
    // The new kind is named wherever kinds are listed, with no rebuild.
    await expect(machines.locator('.kind-list')).toContainText('hardware');
    await page.goto(`${fixtureUrl}/#overview`);
    await expect(page.locator('.totals-rows').getByText(/^hardware \d/)).toBeVisible();
    await page.goto(`${fixtureUrl}/#memories`);
    await page.getByRole('button', { name: /^Filters/ }).click();
    await expect(select(page.getByRole('group', { name: 'Filters' }), 'Kind').locator('option')).toContainText(['hardware']);
    // The type opens its records, and the unfiltered list keeps the plain notes.
    await page.goto(`${fixtureUrl}/#views`);
    await page.locator('[data-package=machines] [data-type=machine]').getByRole('link', { name: 'Show machine records in Memories' }).click();
    const table = page.getByRole('table', { name: 'Memories' });
    await expect(table.getByRole('rowheader')).toHaveCount(1);
    await expect(table.locator('tbody tr')).toContainText(['hardware']);
    await expect(table.locator('tbody tr td.mono').filter({ hasText: /^machine$/ })).toHaveCount(1);
    await expect(table.getByRole('link', { name: ids.note })).toBeVisible();
    await page.getByRole('button', { name: /^Filters/ }).click();
    await select(page.getByRole('group', { name: 'Filters' }), 'Type').selectOption('');
    await expect.poll(() => table.getByRole('rowheader').count()).toBeGreaterThan(5);
    await screenshots(page, 'views-domain');
  });

  test('compare_a_view_with_an_agent', async ({ page, fixtureUrl }) => {
    await page.setViewportSize({ width: 1440, height: 1000 });
    const seeded = JSON.parse(await control(fixtureUrl, 'structured')) as { open: string[]; waiting: string };
    // The UI forces no-touch reads: running the view and opening a row record no access.
    const usage = async () => (await (await page.request.post(`${fixtureUrl}/ui/api/get`, { data: { ids: [...seeded.open, seeded.waiting] } })).json())
      .memories.map((memory: { id: string; usage: unknown }) => [memory.id, memory.usage]);
    const before = await usage();
    const requests: Record<string, unknown>[] = [];
    page.on('request', (req) => { if (req.url().endsWith('/ui/api/query')) requests.push(req.postDataJSON()); });
    await page.goto(`${fixtureUrl}/#views`);
    await shell(page, 'Views');
    // An empty parameter is refused before any request.
    await page.getByRole('button', { name: 'Open commitments.by-person' }).click();
    await form(page).getByRole('button', { name: 'Run' }).click();
    await expect(form(page).getByRole('alert')).toHaveText('Required');
    await expect(form(page).getByLabel(/^person/)).toHaveAccessibleDescription(/Accepts an entity: person, agent or org/);
    expect(requests.filter((request) => request.view)).toHaveLength(0);
    await chooseScope(page, demo.search, demo.name);
    await form(page).getByLabel(/^person/).fill('person:alex');
    await form(page).getByRole('button', { name: 'Run' }).click();
    await expect(rows(page)).toHaveCount(20);
    expect(requests.at(-1)).toEqual({ scopes: ['promises:demo'], view: 'commitments.by-person', parameters: { person: 'person:alex' } });
    // Server order: the waiting promise is due first, then the open ones by date.
    await expect(rows(page).first()).toHaveText('Waiting on the vendor');
    await expect(rows(page).nth(1)).toHaveText('Promise number 01');
    await expect(page.getByRole('table', { name: 'View rows' }).getByRole('columnheader')).toHaveText(
      ['Summary', 'responsible', 'beneficiary', 'status', 'due', 'Validation', 'Version', 'ID']);
    await expect(page.getByRole('status').filter({ hasText: 'searched promises:demo' })).toContainText('revision');
    const first = await ids(page);
    await page.getByRole('button', { name: 'Next' }).click();
    await expect(rows(page)).toHaveCount(7);
    const second = await ids(page);
    expect(new Set([...first, ...second]).size).toBe(27);
    await expect(page.getByRole('button', { name: 'Next' })).toBeDisabled();
    // The displayed request, sent by an agent, returns the same pages in the same order.
    await page.getByText('Equivalent memory_query request').click();
    const shown = JSON.parse(await page.getByLabel('memory_query request').innerText());
    expect(shown).toEqual({ scopes: ['promises:demo'], view: 'commitments.by-person', parameters: { person: 'person:alex' } });
    const post = async (body: object) => (await page.request.post(`${fixtureUrl}/ui/api/query`, { data: body })).json();
    const agentFirst = await post(shown);
    expect(agentFirst.items.map((item: { id: string }) => item.id)).toEqual(first);
    const agentSecond = await post({ ...shown, cursor: agentFirst.next_cursor });
    expect(agentSecond.items.map((item: { id: string }) => item.id)).toEqual(second);
    // Parameters are neither in the address nor in storage, and a reload asks again.
    expect(page.url()).not.toContain('alex');
    expect(await page.evaluate(() => JSON.stringify([{ ...localStorage }, { ...sessionStorage }]))).not.toContain('alex');
    await page.reload();
    await expect(page.locator('#question-heading')).toHaveCount(0);
    await page.getByRole('button', { name: 'Open commitments.by-person' }).click();
    await expect(form(page).getByLabel(/^person/)).toHaveValue('');
    await screenshots(page, 'views-compare');
    // After the usage flush interval (two seconds on the default server) nothing was recorded.
    await new Promise((resolve) => setTimeout(resolve, 2200));
    expect(await usage()).toEqual(before);
  });

  test('the_question_changes_in_flight', async ({ page, fixtureUrl }) => {
    await control(fixtureUrl, 'structured');
    // Hold the Alex response until the Blair one has been shown.
    let release!: () => void;
    const gate = new Promise<void>((done) => { release = done; });
    await page.route('**/ui/api/query', async (route) => {
      if (route.request().postData()?.includes('person:alex')) await gate;
      await route.continue();
    });
    await page.goto(`${fixtureUrl}/#views`);
    await page.getByRole('button', { name: 'Open commitments.by-person' }).click();
    await chooseScope(page, 'promises', /^promises: \(/);
    await form(page).getByLabel(/^person/).fill('person:alex');
    await form(page).getByRole('button', { name: 'Run' }).click();
    await form(page).getByLabel(/^person/).fill('person:blair');
    await form(page).getByRole('button', { name: 'Run' }).click();
    await expect(rows(page)).toHaveText(['Promise to Blair']);
    release();
    await page.waitForTimeout(500);
    await expect(rows(page)).toHaveText(['Promise to Blair']);
    await expect(page.getByRole('status').filter({ hasText: 'page 1' })).toBeVisible();
    await expect(page.getByRole('button', { name: 'Next' })).toHaveCount(0);
    // Nothing is restored from storage.
    await page.unroute('**/ui/api/query');
    await page.reload();
    await page.getByRole('button', { name: 'Open commitments.by-person' }).click();
    await expect(form(page).getByLabel(/^person/)).toHaveValue('');
  });

  test('a_view_changes_between_pages', async ({ page, fixtureUrl }) => {
    await control(fixtureUrl, 'structured');
    await page.goto(`${fixtureUrl}/#views`);
    await runByPerson(page, demo, 'person:alex');
    await expect(rows(page)).toHaveCount(20);
    const revision = await page.getByRole('status').filter({ hasText: 'searched' }).innerText();
    await control(fixtureUrl, 'revise');
    await page.getByRole('button', { name: 'Next' }).click();
    // An expired page is not "no matches", and no list replaces it.
    const failure = page.getByRole('alert').filter({ hasText: 'This page has expired' });
    await expect(failure).toBeVisible();
    await expect(page.getByRole('table', { name: 'View rows' })).toHaveCount(0);
    await expect(page.getByText('No records match')).toHaveCount(0);
    await failure.getByRole('button', { name: 'Run a fresh query' }).click();
    await expect(rows(page)).toHaveCount(20);
    expect(await page.getByRole('status').filter({ hasText: 'searched' }).innerText()).not.toBe(revision);
    // A saved view that disappears is unavailable, not an empty or unfiltered list.
    await page.getByRole('button', { name: 'Open local.waiting' }).click();
    await form(page).getByRole('button', { name: 'Run' }).click();
    await expect(rows(page)).toHaveText(['Waiting on the vendor']);
    await control(fixtureUrl, 'drop-view');
    await form(page).getByRole('button', { name: 'Run' }).click();
    const gone = page.getByRole('alert').filter({ hasText: 'This view is unavailable' });
    await expect(gone).toBeVisible();
    await expect(page.getByRole('table', { name: 'View rows' })).toHaveCount(0);
    await gone.getByRole('button', { name: 'Reload the catalog' }).click();
    await expect(page.getByRole('button', { name: 'Open local.waiting' })).toHaveCount(0);
  });

  for (const width of [1440, 1024]) {
    test(`navigate_a_wide_table_by_keyboard_at_${width}`, async ({ page, fixtureUrl }) => {
      test.setTimeout(150_000);
      await control(fixtureUrl, 'structured');
      await page.setViewportSize({ width, height: 1000 });
      await page.goto(`${fixtureUrl}/#views`);
      await runByPerson(page, demo, 'person:alex');
      await expect(rows(page)).toHaveCount(20);
      await page.getByRole('button', { name: 'Next' }).click();
      await expect(rows(page)).toHaveCount(7);
      const second = await ids(page);
      for (const theme of ['Light', 'Dark']) {
        await page.getByRole('combobox', { name: 'Theme', exact: true }).selectOption({ label: theme });
        // Overflow scrolls inside the table, not the page.
        expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(width);
        const link = rows(page).nth(2).getByRole('link');
        await link.focus();
        await page.keyboard.press('Enter');
        const panel = page.getByRole('complementary', { name: 'Memory detail' });
        await expect(panel.getByRole('heading', { name: 'Memory detail' })).toBeFocused();
        await expect(page).toHaveURL(/#views\/[0-9a-f-]{36}$/);
        await expect(panel).toContainText('Typed record');
        expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(width);
        await page.keyboard.press('Escape');
        await expect(panel).toHaveCount(0);
        await expect(link).toBeFocused();
        await expect(page).toHaveURL(/#views$/);
        // Still the second page, with the parameter in place.
        expect(await ids(page)).toEqual(second);
        await expect(form(page).getByLabel(/^person/)).toHaveValue('person:alex');
        await link.focus();
        await page.keyboard.press('Enter');
        await expect(panel).toBeVisible();
        await page.goBack();
        await expect(panel).toHaveCount(0);
        expect(await ids(page)).toEqual(second);
      }
      await screenshots(page, `views-wide-${width}`);
    });
  }
});

// Design "Rollout and checks": a fixture with a restricted scope. `secret:vault` has a bound package, an
// incomplete promise, a note and a local view, and the server allows only `work:*` and `promises:*`.
test.describe('restricted scope', () => {
  test.use({ reworkData: false, restricted: true });
  const form = (page: Page) => page.getByRole('form', { name: 'View parameters' });
  const rows = (page: Page) => page.getByRole('table', { name: 'View rows' }).getByRole('rowheader');

  test('a_restricted_scope_stays_hidden', async ({ page, fixtureUrl }) => {
    await page.setViewportSize({ width: 1440, height: 1000 });
    const seeded = JSON.parse(await control(fixtureUrl, 'restricted')) as { incomplete: string };
    await page.goto(`${fixtureUrl}/#views`);
    await expect(page.getByRole('button', { name: 'Open local.waiting' })).toBeVisible();
    // Discovery names no hidden binding, view or scope.
    await expect(page.locator('[data-package=commitments]')).toContainText('Bound to promises:*');
    await expect(page.getByRole('button', { name: 'Open local.vault-plan' })).toHaveCount(0);
    await expect(page.locator('main')).not.toContainText(/secret|vault/i);
    // A view without display columns shows the declared fields of its type.
    await page.getByRole('button', { name: 'Open local.all-promises' }).click();
    await expect(form(page).getByText('promises:demo')).toBeVisible();
    await form(page).getByRole('button', { name: 'Run' }).click();
    await expect(rows(page)).toHaveCount(20);
    const headers = await page.getByRole('table', { name: 'View rows' }).getByRole('columnheader').allInnerTexts();
    expect(headers[0]).toBe('Summary');
    expect(headers.slice(1, 5).sort()).toEqual(['beneficiary', 'due', 'responsible', 'status']);
    // The picker offers no hidden scope.
    await page.getByRole('button', { name: 'Open commitments.by-person' }).click();
    await form(page).getByRole('button', { name: /^Scope / }).click();
    const dialog = page.getByRole('dialog', { name: 'Choose scope' });
    await dialog.getByRole('searchbox', { name: 'Search scopes' }).fill('secret');
    await expect(dialog).toContainText('No matching scopes');
    await page.keyboard.press('Escape');
    // No hidden count: only the visible incomplete promise is counted and listed.
    await page.goto(`${fixtureUrl}/#overview`);
    const attention = page.getByRole('region', { name: 'Needs attention' });
    const value = (label: string) => attention.locator('.fields > div').filter({ has: page.getByText(label, { exact: true }) }).locator('dd');
    await expect(value('Incomplete records')).toContainText(/^1\s*\(beneficiary missing\)/);
    await expect(page.locator('main')).not.toContainText(/secret|vault/i);
    await value('Incomplete records').getByRole('link', { name: 'Show in Memories' }).click();
    const table = page.getByRole('table', { name: 'Memories', exact: true });
    await expect(table.getByRole('rowheader')).toHaveText(['A promise nobody is owed']);
    await expect(table.getByRole('link')).toHaveAttribute('href', `#memories/${seeded.incomplete}`);
    // An explicit read of the hidden scope is refused, not answered with an empty or unfiltered list.
    await page.goto(`${fixtureUrl}/#memories?scope=secret:vault`);
    await expect(page.getByRole('alert').filter({ hasText: 'Could not load memories' })).toBeVisible();
    await expect(page.getByRole('table', { name: 'Memories', exact: true })).toHaveCount(0);
  });
});
