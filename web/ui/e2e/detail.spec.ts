import { expect, open, panel, picture, test } from './fixture';

test("Follow a record's lineage", async ({ page, memi }) => {
  await memi.install('home');
  const old = await memi.write({ text: 'The oven needs an hour' });
  const other = await memi.write({ text: 'The mixer hums', kind: 'fact' });
  const made = await memi.run<{ memory: { id: string } }>('write', '--supersede', old, '--change-reason', 'correction', 'The oven needs two hours', '--entity', 'person:mirela');
  const id = made.memory.id;
  await memi.run('link', 'add', id, other, '--relation', 'burbles');
  const usage = async () => JSON.stringify((await memi.run<{ memories: { usage: unknown }[] }>('get', '--no-touch', id)).memories[0].usage);
  const before = await usage();

  await open(page, memi);
  const opener = page.getByRole('link', { name: /The oven needs two hours/ });
  await opener.focus();
  await page.keyboard.press('Enter');
  const detail = panel(page);
  await expect(detail.getByRole('heading', { name: 'The oven needs two hours' })).toBeVisible();
  // The text says no more than the title, so it stands there once.
  await expect(detail.getByText('The oven needs two hours')).toHaveCount(1);
  await expect(detail.getByText('correction')).toBeVisible();
  await expect(detail.getByRole('link', { name: 'mirela' })).toHaveAttribute('href', '#/entity/person:mirela');

  const section = (name: string) => detail.locator('section', { has: page.getByRole('heading', { name, exact: true }) });
  await section('burbles').getByRole('link').click();
  await expect(detail.getByRole('heading', { name: 'The mixer hums' })).toBeVisible();
  await page.goBack();
  await section('supersedes').getByRole('link').click();
  await expect(detail.getByRole('heading', { name: 'The oven needs an hour' })).toBeVisible();
  await expect(detail.getByText('superseded', { exact: true }).first()).toBeVisible();
  await page.goBack();
  await expect(detail.getByRole('heading', { name: 'The oven needs two hours' })).toBeVisible();

  await page.keyboard.press('Escape');
  await expect(detail).toHaveCount(0);
  await expect(opener).toBeFocused();
  await page.waitForTimeout(1500);
  expect(await usage()).toBe(before);
});

test('Near-duplicates and unavailable targets', async ({ page, memi }) => {
  const id = await memi.write({ text: 'The ferry leaves at nine' });
  const twin = await memi.write({ text: 'The ferry leaves at nine!' });
  const gone = await memi.write({ text: 'Soon gone' });
  await memi.run('link', 'add', id, gone, '--relation', 'related');
  await memi.run('wait', '--pending');
  await open(page, memi, `?record=${id}`);
  const section = (name: string) => panel(page).locator('section', { has: page.getByRole('heading', { name, exact: true }) });
  await expect(section('Near-duplicates').getByRole('link')).toHaveText(/The ferry leaves at nine!/);
  await section('Near-duplicates').getByRole('link').click();
  await expect(page).toHaveURL(new RegExp(`record=${twin}$`));
  await page.goBack();
  await memi.run('maintenance', 'forget', gone);
  await expect(section('related')).toContainText('Unavailable');
  await memi.run('maintenance', 'purge', gone, '--yes');
  await open(page, memi, `?record=${gone}`);
  await expect(panel(page).getByText('This record does not exist, or not any more.')).toBeVisible();
});

test('The same panel from every page', async ({ page, memi }) => {
  await memi.install('home');
  const id = await memi.write({ type: 'tove', fields: { gyre: 'vorpal:snicker', slithy: true, wabe: 3 }, text: 'Seen from every side', pinned: true });
  await memi.batch([{ text: 'Another one' }, { text: 'And one more' }]);
  await memi.run('wait', '--pending');
  const by = page.locator(`main a[href*="record=${id}"]`).first();
  const said: string[] = [];
  for (const path of ['', 'search', 'views/jabber.slithy-toves', 'views/type/tove', 'entity/vorpal:snicker', 'context', 'activity']) {
    await open(page, memi, path);
    if (path === 'context') { await page.getByRole('textbox', { name: 'Task' }).fill('every side'); await page.keyboard.press('Enter'); }
    await expect(by, path).toBeVisible();
    await by.focus();
    await page.keyboard.press('Enter');
    await expect(panel(page).getByText('Seen from every side').first(), path).toBeVisible();
    await expect(panel(page).locator('dt', { hasText: 'wabe' }), path).toBeVisible();
    said.push(await panel(page).innerText());
    await page.keyboard.press('Escape');
    await expect(panel(page)).toHaveCount(0);
    await expect(by, path).toBeFocused();
    if (path === 'context') await expect(page.getByRole('textbox', { name: 'Task' })).toHaveValue('every side');
  }
  // On the Graph and the Map a record is a badge and a point.
  await open(page, memi, `graph/record/${id}`);
  await expect(page.getByRole('complementary').getByRole('heading').first()).toBeVisible();
  await page.getByRole('complementary').locator(`a[href*="record=${id}"]`).first().click();
  await expect(panel(page).locator('dt', { hasText: 'wabe' })).toBeVisible();
  said.push(await panel(page).innerText());
  await page.keyboard.press('Escape');
  await open(page, memi, 'map');
  const map = page.getByRole('application', { name: /^Map of/ });
  await map.focus();
  await page.keyboard.press('Shift+ArrowRight');
  for (let n = 0; n < 3 && !(await page.getByText('tove, home', { exact: true }).isVisible()); n++) await page.keyboard.press('Shift+ArrowRight');
  await page.keyboard.press('Enter');
  await expect(panel(page).locator('dt', { hasText: 'wabe' })).toBeVisible();
  said.push(await panel(page).innerText());
  await page.keyboard.press('Escape');
  await expect(map).toBeFocused();
  expect(new Set(said).size, said.join('\n---\n')).toBe(1);
});

test('A link to a record opens it, and an unknown one says so', async ({ page, memi }) => {
  const id = await memi.write({ text: 'Straight to the point' });
  await open(page, memi, `graph?record=${id}`);
  await expect(panel(page).getByRole('heading', { name: 'Straight to the point' })).toBeVisible();
  await open(page, memi, '?record=01940000-0000-7000-8000-0000000fffff');
  await expect(panel(page).getByText('This record does not exist, or not any more.')).toBeVisible();
});
