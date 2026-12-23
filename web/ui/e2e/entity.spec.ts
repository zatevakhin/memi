import { expect, open, panel, test } from './fixture';

test('Read about one entity', async ({ page, memi }) => {
  await memi.install('home');
  await memi.write({ type: 'tove', fields: { gyre: 'vorpal:snicker', wabe: 3 } });
  await memi.view('local.toves', 'Toves of a vorpal thing', { type: 'tove', where: [{ field: 'gyre', op: 'eq', value: { param: 'which' } }] }, { which: { type: 'entity', accepts: ['vorpal'] } });
  await memi.run('entity', 'set', 'vorpal:snicker', '--name', 'Snicker Snack', '--description', 'A blade');
  for (let n = 0; n < 7; n++) await memi.write({ text: `Snack number ${n}`, entities: ['vorpal:snicker'] });
  await memi.write({ type: 'wug', fields: {}, text: 'Lacks its whiffle', entities: ['vorpal:snicker'] });
  await memi.write({ type: 'blicket', fields: { chortle: 'vorpal:snicker', manxome: 'rath_9:Out', jaws: 'Out they went' } });
  await memi.write({ text: 'A place', entities: ['rath_9:Grabe'] });
  await memi.run('--scope', 'home', 'link', 'add', 'vorpal:snicker', 'rath_9:Grabe', '--relation', 'galumphs', '--role', 'uffish');
  await memi.run('--scope', 'home', 'link', 'add', 'rath_9:Grabe', 'vorpal:snicker', '--relation', 'related');

  await open(page, memi, 'entity/vorpal:snicker');
  await expect(page.getByRole('heading', { level: 1 })).toHaveText(/Snicker Snack$/);
  await expect(page.getByText('A blade')).toBeVisible();
  await expect(page.getByRole('region', { name: 'What is known' })).toContainText(/wabe\s*3/);
  const records = page.getByRole('region', { name: /^Records/ });
  await expect(records.getByRole('heading', { level: 2 })).toHaveText('Records 10');
  await expect(records.getByRole('link', { name: /^Snack number/ })).toHaveCount(5);
  await records.getByRole('button', { name: '2 more' }).click();
  await expect(records.getByRole('link', { name: /^Snack number/ })).toHaveCount(7);

  const relations = page.getByRole('region', { name: /^Relations/ });
  await expect(relations.getByRole('listitem').filter({ hasText: 'Grabe' }).filter({ hasText: 'uffish' })).toBeVisible();
  // A derived relation names the record it comes from.
  await relations.getByRole('listitem').filter({ hasText: 'Out' }).getByRole('link', { name: 'Out they went' }).click();
  await expect(panel(page).getByRole('heading', { name: 'Out they went' })).toBeVisible();
  await page.keyboard.press('Escape');

  await expect(page.getByRole('region', { name: 'What happened' })).toContainText(/Out they went.*Snack number 6/s);
  await expect(page.getByRole('complementary')).toContainText(/Incomplete.*Lacks its whiffle.*Missing\s*whiffle/s);
  for (const [name, parameter] of [[/^Which callooh/, 'thing'], [/^Toves of/, 'which']] as const) {
    await page.getByRole('complementary').getByRole('link', { name }).click();
    await expect(page.getByRole('button', { name: `${parameter}: Snicker Snack` })).toBeVisible();
    await page.goBack();
  }
  // A kind of its records opens in Search, about this entity.
  await records.getByRole('link', { name: 'note 7' }).click();
  await expect(page.getByRole('heading', { name: '7 records' })).toBeVisible();
  await expect(page.getByRole('list', { name: 'Filters in effect' })).toContainText('About Snicker Snack');
});

test('A relation from many records names three and opens the rest', async ({ page, memi }) => {
  await memi.install('home');
  for (let n = 1; n < 5; n++) await memi.write({ type: 'blicket', fields: { chortle: 'vorpal:snicker', manxome: 'rath_9:Out', jaws: `Callooh ${n}` } });
  await open(page, memi, 'entity/vorpal:snicker');
  const from = page.getByRole('region', { name: /^Relations/ }).getByRole('listitem').locator('.from');
  await expect(from).toHaveText(/^from Callooh \d, Callooh \d, Callooh \d and 1 more$/);
  await from.getByRole('button', { name: '1 more' }).click();
  await expect(from).toHaveText(/^from (Callooh \d(, )?){4}$/);
});

test('Back finds an entity page as it was left, and leaving it asks nothing about another', async ({ page, memi }) => {
  await page.setViewportSize({ width: 1000, height: 500 });
  await memi.batch(Array.from({ length: 30 }, (_, n) => ({ text: `Note ${n}`, entities: ['person:ada', 'person:bo'] })));
  const failed: string[] = [];
  page.on('response', (response) => { if (response.status() >= 400) failed.push(`${response.url()} ${response.request().postData()}`); });
  await open(page, memi, 'entity/person:ada');
  const notes = page.getByRole('region', { name: /^Records/ }).getByRole('link', { name: /^Note/ });
  await expect(notes).toHaveCount(12);
  await page.getByRole('button', { name: '18 more' }).click();
  await expect(notes).toHaveCount(30);
  await notes.nth(25).scrollIntoViewIfNeeded();
  const there = await page.evaluate(() => scrollY);
  expect(there).toBeGreaterThan(300);
  // From the header, which stays in sight.
  await page.getByRole('link', { name: 'Graph', exact: true }).click();
  await expect(page.getByRole('group', { name: /^The store's/ })).toBeVisible();
  await page.goBack();
  await expect(notes).toHaveCount(30);
  await expect.poll(() => page.evaluate(() => scrollY)).toBe(there);
  expect(failed).toEqual([]);
  // A link opens it afresh.
  await page.getByRole('link', { name: 'Home', exact: true }).click();
  await page.getByRole('link', { name: /^Note/ }).first().click();
  await panel(page).getByRole('link', { name: 'ada' }).first().click();
  await expect(notes).toHaveCount(12);
});

test('Unknown entity', async ({ page, memi }) => {
  await memi.write({ text: 'Something else', entities: ['person:ada'] });
  for (const key of ['person:nobody', 'zzz:nothing', 'no-key']) {
    await open(page, memi, `entity/${key}`);
    await expect(page.getByRole('heading', { name: 'Not found' })).toBeVisible();
    await expect(page.getByText(`The store has nothing about ${key}.`)).toBeVisible();
  }
});
