import type { Page } from '@playwright/test';
import { createServer, request, type IncomingMessage, type Server } from 'node:http';
import type { AddressInfo } from 'node:net';
import { control, expect, screenshots, test } from './fixture';

const scope = 'work:platform';

/**
 * A pass-through to the fixture server that can cut its event streams, standing in for a dropped network.
 * While blocked, new event-stream connections are reset, so EventSource keeps retrying.
 */
async function relay(target: string) {
  const upstream = new URL(target);
  const streams = new Set<IncomingMessage['socket']>();
  let blocked = false;
  const server: Server = createServer((req, res) => {
    const events = req.url === '/api/events';
    if (events && blocked) { req.socket.destroy(); return; }
    const out = request({ host: upstream.hostname, port: upstream.port, path: req.url, method: req.method, headers: req.headers }, (answer) => {
      res.writeHead(answer.statusCode!, answer.headers);
      res.flushHeaders();
      answer.pipe(res);
    });
    out.on('error', () => res.destroy());
    if (events) {
      streams.add(req.socket);
      res.once('close', () => { streams.delete(req.socket); out.destroy(); });
    }
    req.pipe(out);
  });
  await new Promise<void>((done) => server.listen(0, '127.0.0.1', done));
  return {
    url: `http://127.0.0.1:${(server.address() as AddressInfo).port}`,
    cut: () => { blocked = true; streams.forEach((socket) => socket.destroy()); },
    restore: () => { blocked = false; },
    close: () => { server.closeAllConnections(); server.close(); },
  };
}

const table = (page: Page) => page.getByRole('table', { name: 'Changes' });
const rows = (page: Page) => table(page).locator('tbody tr');
const sequences = async (page: Page) => (await rows(page).locator('td:first-child').allTextContents()).map(Number);
const connection = (page: Page) => page.getByRole('status', { name: 'Connection' });

test('activity_shows_the_latest_live_changes', async ({ page, fixtureUrl }) => {
  test.setTimeout(100_000);
  const live = await relay(fixtureUrl);
  try {
    await page.goto(`${live.url}/#activity`);
    await expect(connection(page)).toContainText('Live');
    // The stream starts at the head: seeded history is not replayed.
    await expect(page.getByText('No changes yet')).toBeVisible();

    const first = await control(fixtureUrl, `remember ${scope} Rollback window opens at 02:00 UTC`);
    await control(fixtureUrl, 'remember oncall/emea Pager rotation changes on Monday');
    await control(fixtureUrl, 'churn 4');
    await expect(rows(page).first()).toBeVisible();
    await expect.poll(() => rows(page).count()).toBe(8);
    const kinds = await rows(page).locator('td:nth-child(3)').allTextContents();
    expect(new Set(kinds)).toEqual(new Set(['memory.created', 'embedding.completed', 'memory.updated']));
    const firstRow = rows(page).filter({ has: page.getByRole('link', { name: first }) }).first();
    await expect(firstRow.locator('td:nth-child(4)')).toHaveText(scope);
    expect((await sequences(page)).every((seq, index, all) => index === 0 || seq < all[index - 1])).toBe(true);

    // A row's memory ID opens that memory's detail, beside the log.
    const panel = page.getByRole('complementary', { name: 'Memory detail' });
    await page.getByRole('link', { name: first }).first().click();
    await expect(page).toHaveURL(new RegExp(`#activity/${first}$`));
    await expect(panel.getByRole('heading', { name: 'Rollback window opens at 02:00 UTC' })).toBeVisible();
    await expect(connection(page)).toContainText('Live');
    await page.evaluate(() => window.scrollTo(0, 0));
    await screenshots(page, 'activity');
    await panel.getByRole('link', { name: 'Close' }).click();
    await expect(panel).toHaveCount(0);
    // A row about one memory opens it from anywhere on the row.
    await firstRow.locator('td:nth-child(2)').click();
    await expect(page).toHaveURL(new RegExp(`#activity/${first}$`));
    await panel.getByRole('link', { name: 'Close' }).click();
    await expect(panel).toHaveCount(0);

    // More than 200 changes keep the latest 200, newest first.
    await control(fixtureUrl, 'churn 200');
    await expect.poll(async () => (await sequences(page))[0] - (await sequences(page)).at(-1)!, { timeout: 30_000 }).toBe(199);
    let seen = await sequences(page);
    expect(seen).toHaveLength(200);
    expect(new Set(seen).size).toBe(200);
    const head = seen[0];

    // Drop the connection, change while it is down, then let it reconnect.
    live.cut();
    await expect(connection(page)).toContainText('Disconnected, reconnecting');
    const during = await control(fixtureUrl, `remember ${scope} Written while the stream was down`);
    live.restore();
    await expect(connection(page)).toContainText('Live', { timeout: 20_000 });
    const last = await control(fixtureUrl, `remember ${scope} Written after the stream returned`);
    await expect(page.getByRole('link', { name: last }).first()).toBeVisible();
    await expect(page.getByRole('link', { name: during }).first()).toBeVisible();
    seen = await sequences(page);
    expect(seen).toHaveLength(200);
    expect(new Set(seen).size).toBe(200);
    expect(seen.every((seq, index) => index === 0 || seq === seen[index - 1] - 1)).toBe(true);
    expect(seen[0]).toBeGreaterThan(head + 3);
    await expect(rows(page).first().getByRole('link', { name: last })).toBeVisible();

    await page.getByRole('link', { name: last }).first().click();
    await expect(panel.getByRole('heading', { name: 'Written after the stream returned' })).toBeVisible();
    // Leaving Activity closes the stream; coming back starts again at the head.
    await page.getByRole('link', { name: 'Overview' }).click();
    await page.getByRole('link', { name: 'Activity' }).click();
    await expect(connection(page)).toContainText('Live');
    await expect(page.getByText('No changes yet')).toBeVisible();
  } finally {
    live.close();
  }
});
