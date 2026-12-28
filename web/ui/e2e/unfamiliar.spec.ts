import { everyPage, expect, markOf, noSideways, open, panel, pick, picture, search, test } from './fixture';

test('A package installed into a running store works everywhere', async ({ page, memi }) => {
  await memi.write({ text: 'A plain note' });
  await open(page, memi);
  await expect(page.getByRole('link', { name: /^note 1$/ })).toBeVisible();
  await memi.install('home');
  await memi.write({ type: 'tove', fields: { gyre: 'vorpal:snicker', slithy: true, wabe: 3 } });
  await memi.write({ type: 'blicket', fields: { chortle: 'vorpal:snicker', manxome: 'rath_9:Out', jaws: '<b>bold</b>' } });
  await memi.write({ type: 'wug', fields: { whiffle: 'All mimsy' } });

  // Home: its types and entity types, titles from its definitions, markup as text.
  for (const name of ['tove', 'blicket', 'wug', 'vorpal', 'rath_9']) await expect(page.locator(`main a[href$="/${name}"]`).first()).toBeVisible();
  const changes = page.locator('section[aria-labelledby=changes]');
  await expect(changes.getByRole('link', { name: /All mimsy.*wug, home/s })).toBeVisible();
  await expect(changes.getByRole('link', { name: /snicker.*tove, home.*slithy yes/s })).toBeVisible();
  const mark = (scope: string, name: string) => page.locator(scope, { hasText: name }).first().evaluate((node) => { const mark = node.querySelector<HTMLElement>('.mark')!; return [mark.textContent, getComputedStyle(mark).backgroundColor]; });
  const onHome = await mark('main a[href*="/type/"]', 'blicket');

  // Ctrl+K and the panel.
  await search(page, 'bold');
  await page.getByRole('option', { name: /blicket, home$/ }).click();
  await expect(panel(page).getByText('<b>bold</b>').first()).toBeVisible();
  await expect(panel(page).getByRole('link', { name: 'Out' })).toBeVisible();
  await expect(panel(page).locator('dt', { hasText: 'manxome' })).toBeVisible();
  await page.keyboard.press('Escape');

  // The Graph, without a reload.
  await page.getByRole('link', { name: 'Graph', exact: true }).click();
  await picture(page).getByRole('link', { name: /^blicket/ }).first().click();
  await expect(page.getByText('A callooh between a vorpal thing and a rath')).toBeVisible();
  await expect(page.getByRole('complementary').getByRole('link', { name: /manxome.*rath_9/ })).toBeVisible();
  await page.getByRole('link', { name: 'All types' }).click();
  expect(await mark('aside a', 'blicket')).toEqual(onHome);
  await page.reload();
  expect(await mark('aside a', 'blicket')).toEqual(onHome);

  // Search, a table, the definitions and an entity, with the same marks.
  await page.getByRole('link', { name: 'Search', exact: true }).click();
  expect(await mark('aside li', 'blicket')).toEqual(onHome);
  await page.getByRole('link', { name: 'Views', exact: true }).click();
  await expect(page.getByRole('link', { name: 'Every slithy tove' })).toBeVisible();
  expect(await mark('.tables li', 'blicket')).toEqual(onHome);
  await page.getByRole('link', { name: 'blicket 1' }).click();
  await expect(page.getByRole('table', { name: 'blicket' }).getByRole('columnheader')).toHaveText(['jaws', 'chortle', 'manxome', 'Changed']);
  expect(await mark('h1', 'blicket')).toEqual(onHome);
  await page.getByRole('link', { name: 'Definition' }).click();
  await expect(page.locator('[id="jabber/type/blicket"]')).toContainText('<img src=x onerror=alert(1)>');
  expect(await mark('[id="jabber/type/blicket"]', 'blicket')).toEqual(onHome);
  await open(page, memi, 'entity/vorpal:snicker');
  await expect(page.getByRole('region', { name: 'What is known' })).toContainText(/slithy\s*yes/);
  await expect(page.getByRole('region', { name: /^Relations/ })).toContainText(/galumphs.*Out/s);
});

test('A package installed while Map, Context and Activity are open', async ({ page, memi, context }) => {
  await memi.batch([{ text: 'A plain note' }, { text: 'Another plain note' }, { text: 'A third', kind: 'fact' }]);
  await memi.run('wait', '--pending');
  const [map, briefing, activity] = [page, await context.newPage(), await context.newPage()];
  await open(map, memi, 'map');
  await open(briefing, memi, 'context');
  await open(activity, memi, 'activity');
  const legend = map.getByRole('complementary', { name: 'Legend' }).getByRole('listitem');
  await expect(legend).toHaveText([/note\s*2/, /fact\s*1/]);
  await expect(activity.locator('.event')).toHaveCount(3);

  await memi.install('home');
  await memi.write({ type: 'blicket', fields: { chortle: 'vorpal:snicker', manxome: 'rath_9:Out', jaws: '<b>bold</b>' }, pinned: true });
  await memi.write({ type: 'wug', fields: { whiffle: 'All mimsy' } });
  await memi.run('link', 'add', 'vorpal:snicker', 'rath_9:Out', '--relation', 'galumphs', '--role', 'uffish', '--scope', 'home');
  await memi.run('wait', '--pending');

  await expect(legend.filter({ hasText: 'blicket' })).toBeVisible({ timeout: 15_000 });
  await expect(legend.filter({ hasText: 'wug' })).toBeVisible();
  const mark = await markOf(map, 'aside li', 'blicket');
  await expect(briefing.locator('.lines li')).toHaveText([/<b>bold<\/b>.*Pinned · blicket/s]);
  expect(await markOf(briefing, '.lines li', 'bold')).toBe(mark);
  await expect(activity.locator('.event', { hasText: 'Package jabber' }).first()).toBeVisible();
  await expect(activity.locator('.event', { hasText: '<b>bold</b>' })).toBeVisible();
  await expect(activity.locator('.event', { hasText: 'linked' })).toContainText(/snicker.*galumphs Out/s);
  expect(await markOf(activity, '.event', 'bold')).toBe(mark);
  // A type and a kind may share a name.
  await pick(activity, 'Types', 'wug', /^(?!.*untyped).*wug/);
  await expect(activity.locator('.event .title')).toHaveText(['All mimsy']);
  await activity.locator('.event').click();
  await expect(panel(activity).getByRole('heading', { name: 'All mimsy' })).toBeVisible();
});

test('An empty store', async ({ page, memi }) => {
  await open(page, memi);
  await expect(page.getByRole('heading', { name: 'This store is empty' })).toBeVisible();
  for (const path of everyPage.slice(1)) {
    await open(page, memi, path);
    await expect(page.getByRole('heading', { level: 1 }), path).toHaveText(new RegExp(path, 'i'));
    if (path === 'views') {
      await expect(page.locator('.tables li')).toHaveText([/reference.*0$/]);
      await expect(page.getByText('This store has no saved views.')).toBeVisible();
    } else {
      await expect(page.locator('main p'), path).toHaveCount(1);
      await expect(page.getByRole('link', { name: 'How to write the first record' }), path).toBeVisible();
    }
  }
  // The page is there as soon as something is.
  await memi.write({ text: 'The first' });
  await expect(page.locator('.event .title')).toHaveText(['The first']);
});

test('A store of plain notes', async ({ page, memi }) => {
  test.setTimeout(60_000);
  await memi.batch([{ text: 'Seal the shed roof\nbefore it rains', topics: ['garden'] }, { text: 'Rye needs a day', topics: ['bread'] }, { text: 'Oven at 240', kind: 'fact', topics: ['bread'] }]);
  for (const size of [{ width: 1440, height: 900 }, { width: 390, height: 844 }]) {
    await page.setViewportSize(size);
    await open(page, memi);
    await expect(page.getByRole('link', { name: /Seal the shed roof/ })).toBeVisible();
    await expect(page.getByRole('heading', { name: /^Entities/ })).toHaveCount(0);
    await open(page, memi, 'search');
    await expect(page.locator('main .rows .line')).toHaveCount(3);
    // The catalog knows a type, but filtering by kind still finds plain notes.
    await open(page, memi, 'search/kind/note');
    await expect(page.locator('main .rows .line')).toHaveCount(2);
    await noSideways(page);
    await open(page, memi, 'views');
    await expect(page.getByText('This store has no saved views.')).toBeVisible();
    await noSideways(page);
    await expect(page.locator('.tables li')).toHaveText([/reference.*0$/]);
    // No page asks for a package or leaves a heading, legend or filter empty.
    for (const path of everyPage) {
      await open(page, memi, path);
      await expect(page.locator('main h1').first(), path).toBeAttached();
      await page.waitForTimeout(500);
      // Views lists the packages, and nothing else names them.
      await expect(page.getByText(/package|untyped/i), path).toHaveText(path === 'views' ? ['Packages', 'Get ready-made packages'] : []);
      expect(await page.locator('main :is(h1, h2, h3, legend, label)').evaluateAll((all) => all.filter((one) => !one.textContent?.trim() && !one.querySelector('input')).length), path).toBe(0);
      expect(await page.locator('main :is(ul, ol)').evaluateAll((all) => all.filter((one) => !one.children.length).length), path).toBe(0);
      await noSideways(page);
    }
    await expect(page.locator('main .event')).toHaveCount(3);
    await expect(page.getByRole('button', { name: 'Types: All' })).toBeVisible();
  }
});
