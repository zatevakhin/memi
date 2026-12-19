import type { Page } from '@playwright/test';
import { expect, screenshots, test } from './fixture';

test.use({ reworkData: true });

type ScopeRow = { scope: string; live: number };

const picker = (page: Page) => ({
  button: page.getByRole('button', { name: /^Scope / }),
  dialog: page.getByRole('dialog', { name: 'Choose scope' }),
  search: page.getByRole('searchbox', { name: 'Search scopes' }),
});

/** The visible rows of the open picker as `name count` text, in order. */
const rowsOf = (page: Page) => picker(page).dialog.locator('.picker-row').evaluateAll((rows) => rows.map((row) => {
  const texts: string[] = [];
  const walker = document.createTreeWalker(row, NodeFilter.SHOW_TEXT);
  while (walker.nextNode()) texts.push(walker.currentNode.textContent!);
  return texts.join(' ').replace(/[▸▾]/g, '').replace(/\s+/g, ' ').replace(/ \)/g, ')').replace(/\( /g, '(').trim();
}));

test('picker_filters_and_groups_scopes', async ({ page, fixtureUrl }) => {
  test.setTimeout(150_000);
  await page.setViewportSize({ width: 1440, height: 1000 });
  const scopes: ScopeRow[] = (await (await page.request.post(`${fixtureUrl}/ui/api/catalog`, { data: { section: 'scopes', all: true } })).json()).scopes;
  const names = scopes.map((row) => row.scope);
  // B: forgotten-only and empty scopes are not listed at all; zero-live scopes with other records are.
  for (const hidden of ['project:fleet', 'project:gallery', 'scratch', 'project:archive']) expect(names).not.toContain(hidden);
  expect(scopes.filter((row) => row.live === 0).map((row) => row.scope).sort()).toEqual(['inbox', 'project:legacy']);
  const sum = (prefix: string) => scopes.filter((row) => row.scope.startsWith(prefix) && row.live > 0).reduce((n, row) => n + row.live, 0);
  const members = (prefix: string) => scopes.filter((row) => row.scope.startsWith(prefix) && row.live > 0).length;
  const live = (name: string) => scopes.find((row) => row.scope === name)!.live;
  const fmt = (n: number) => n.toLocaleString('en-US');

  // The picker reads its folded row with the `catalog` scopes section and `all`.
  const scopesRead = page.waitForRequest((req) => req.url().endsWith('/ui/api/catalog'));
  await page.goto(`${fixtureUrl}/#memories`);
  expect((await scopesRead).postDataJSON()).toEqual({ section: 'scopes', all: true });
  const { button, dialog, search } = picker(page);
  await expect(button).toHaveText(/work:platform/);
  await expect(page.getByRole('table', { name: 'Memories' }).getByRole('rowheader').first()).toBeVisible();
  await screenshots(page, 'memories-picker-closed');

  await page.setViewportSize({ width: 1440, height: 1000 });
  await button.click();
  await expect(dialog).toBeVisible();
  await expect(search).toBeFocused();
  // Before typing: all, the groups with summed live counts, collapsed except the group of the chosen scope
  // (`work:platform`), the ungrouped scopes and one folded row.
  const ungrouped = names.filter((name) => !name.includes(':') && live(name) > 0).sort();
  const groups = [...new Set(names.filter((name) => name.includes(':') && live(name) > 0).map((name) => name.split(':')[0] + ':'))].sort();
  expect(groups).toEqual(expect.arrayContaining(['fleet:', 'project:']));
  expect(await rowsOf(page)).toEqual([
    `All scopes ${fmt(scopes.reduce((n, row) => n + row.live, 0))}`,
    ...groups.flatMap((prefix) => [`${prefix} (${members(prefix)}) ${fmt(sum(prefix))}`,
      ...(prefix === 'work:' ? names.filter((name) => name.startsWith(prefix) && live(name) > 0).sort().map((name) => `${name} ${fmt(live(name))}`) : [])]),
    ...ungrouped.map((name) => `${name} ${fmt(live(name))}`),
    '2 scopes without live memories',
  ]);
  // The bare `fleet` is not a member of the `fleet:` group.
  expect(ungrouped).toContain('fleet');
  await dialog.getByRole('button', { name: 'Expand fleet:' }).click();
  await expect(dialog.getByRole('list', { name: 'fleet: scopes' }).getByRole('button'))
    .toHaveText(names.filter((name) => name.startsWith('fleet:')).sort().map((name) => new RegExp(`^${name}`)));
  await dialog.getByRole('button', { name: 'Collapse fleet:' }).click();
  const fold = dialog.getByRole('button', { name: '2 scopes without live memories' });
  await expect(fold).toHaveAttribute('aria-expanded', 'false');
  await fold.click();
  await expect(dialog.getByRole('list', { name: 'Scopes without live memories' }).getByRole('button')).toHaveText([/^inbox\s*0$/, /^project:legacy\s*0$/]);
  await fold.click();
  await screenshots(page, 'memories-picker-open', {
    prepare: async () => {
      if (!(await dialog.isVisible())) await button.click();
      if (await fold.getAttribute('aria-expanded') === 'false') await fold.click();
    },
  });
  await page.setViewportSize({ width: 1440, height: 1000 });

  // After typing part of one `fleet:` scope name: only that scope and its group remain. The group row still
  // stands for `fleet:*`, so it keeps the whole group's size and live sum.
  await search.fill('IG6');
  expect(await rowsOf(page)).toEqual([`fleet: (${members('fleet:')}) ${fmt(sum('fleet:'))}`, `fleet:rig6 ${fmt(live('fleet:rig6'))}`]);
  await search.fill('legacy');
  expect(await rowsOf(page)).toEqual(['1 scope without live memories', 'project:legacy 0']);
  await search.fill('rig6');
  await screenshots(page, 'memories-picker-search', {
    prepare: async () => {
      if (!(await dialog.isVisible())) await button.click();
      await search.fill('rig6');
    },
  });

  // Keyboard: Escape closes and focus returns to the button; arrows move through the rows.
  await page.setViewportSize({ width: 1440, height: 1000 });
  await expect(dialog).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(dialog).toHaveCount(0);
  await expect(button).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(search).toBeFocused();
  await page.keyboard.press('ArrowDown');
  await expect(dialog.getByRole('button', { name: /^All scopes/ })).toBeFocused();
  // Outside click closes as well.
  await page.locator('.toolbar-summary').click();
  await expect(dialog).toHaveCount(0);

  // Choosing the group sends its pattern and adds the Scope column; single mode closes on choice.
  await button.click();
  await search.fill('fle');
  const request = page.waitForRequest((req) => req.url().endsWith('/ui/api/query') && req.postDataJSON().scopes?.[0] === 'fleet:*');
  await dialog.getByRole('button', { name: /^fleet: \(/ }).click();
  expect((await request).postDataJSON()).toMatchObject({ scopes: ['fleet:*'], state: 'live' });
  await expect(dialog).toHaveCount(0);
  await expect(button).toBeFocused();
  await expect(button).toHaveText(/fleet:\*/);
  const table = page.getByRole('table', { name: 'Memories' });
  await expect(table.getByRole('columnheader')).toHaveText(['Summary', 'Scope', 'Kind', 'Type', 'Validation', 'State', 'Pin', 'Created']);
  const shown = await table.locator('tbody td.mono').allTextContents();
  expect(shown.length).toBe(20);
  for (const scope of shown) expect(scope.startsWith('fleet:')).toBe(true);
  // All scopes sends `*`.
  await button.click();
  const all = page.waitForRequest((req) => req.url().endsWith('/ui/api/query') && req.postDataJSON().scopes?.[0] === '*');
  await dialog.getByRole('button', { name: /^All scopes/ }).click();
  await all;
  await expect(button).toHaveText(/All scopes/);
  await button.click();
  await dialog.getByRole('button', { name: /^fleet: \(/ }).click();
  await expect(button).toHaveText(/fleet:\*/);
  await expect(table.getByRole('rowheader').first()).toBeVisible();
  await screenshots(page, 'memories-pattern');
});
