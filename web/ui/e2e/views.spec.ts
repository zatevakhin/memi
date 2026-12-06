import type { Page } from '@playwright/test';
import { control, expect, screenshots, test } from './fixture';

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
  await screenshots(page, 'view-overview');

  await page.getByRole('link', { name: 'Memories', exact: true }).click();
  await page.getByRole('button', { name: /^Scope / }).click();
  await page.getByRole('searchbox', { name: 'Search scopes' }).fill('thor');
  await page.getByRole('dialog', { name: 'Choose scope' }).getByRole('button', { name: /^fleet:thor/ }).click();
  const table = page.getByRole('table', { name: 'Memories' });
  await expect(table.getByRole('rowheader').first()).toBeVisible();
  await shell(page, 'Memories');
  // Summaries are clamped to two lines.
  const clamp = table.locator('.clamp').first();
  expect(await clamp.evaluate((node) => getComputedStyle(node).webkitLineClamp)).toBe('2');
  for (const row of await table.locator('tbody th .clamp').all()) {
    expect(await row.evaluate((node) => node.getBoundingClientRect().height)).toBeLessThanOrEqual(41);
  }
  await screenshots(page, 'view-memories');

  await page.getByRole('link', { name: 'Recall' }).click();
  const form = page.getByRole('form', { name: 'Recall playground' });
  await form.getByRole('checkbox', { name: 'fleet:thor', exact: true }).check();
  await form.getByRole('checkbox', { name: 'project:memi', exact: true }).check();
  await form.getByLabel('Query').fill('thor gpu driver embedding');
  await form.getByRole('button', { name: 'Run recall' }).click();
  await expect(page.getByRole('table', { name: 'Recall results' }).locator('tbody tr').first()).toBeVisible();
  await shell(page, 'Recall');
  await screenshots(page, 'view-recall');

  await page.getByRole('link', { name: 'Map' }).click();
  await expect(page.locator('.map-plot')).toHaveAttribute('data-ready', 'true', { timeout: 30_000 });
  await shell(page, 'Map');
  await screenshots(page, 'view-map');

  await page.getByRole('link', { name: 'Activity' }).click();
  await expect(page.getByRole('status', { name: 'Connection' })).toContainText('Live');
  await control(fixtureUrl, 'remember fleet:thor Driver 550 verified again after the kernel update');
  await control(fixtureUrl, 'remember project:memi Detail view shows lineage groups');
  await expect.poll(() => page.getByRole('table', { name: 'Changes' }).locator('tbody tr').count()).toBeGreaterThanOrEqual(4);
  await shell(page, 'Activity');
  await screenshots(page, 'view-activity');
});
