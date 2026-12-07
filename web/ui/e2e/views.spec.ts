import type { Locator, Page } from '@playwright/test';
import { control, expect, recallForm, screenshots, test } from './fixture';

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
