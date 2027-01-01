import { expect, test as base, type Locator, type Page } from '@playwright/test';
import { spawn } from 'node:child_process';
import { writeFile } from 'node:fs/promises';
import { dirname, join, resolve } from 'node:path';
import { createInterface } from 'node:readline';

type Write = { text?: string; [name: string]: unknown };

/** A memi of its own for each test: a temporary home, a fake embedding endpoint and a free port. */
export class Memi {
  url = '';
  #child = spawn(process.env.MEMI_UI_FIXTURE_BIN!, { env: { ...process.env, MEMI_UI_FIXTURE: '1' }, stdio: ['pipe', 'pipe', 'inherit'] });
  #lines = createInterface({ input: this.#child.stdout })[Symbol.asyncIterator]();
  #last: Promise<unknown> = Promise.resolve();

  async #line() {
    const { value, done } = await this.#lines.next();
    if (done) throw new Error('The fixture ended');
    return value;
  }
  async start() { this.url = await this.#line(); }
  async stop() {
    const gone = new Promise((done) => this.#child.once('close', done));
    this.#child.stdin.end();
    await gone;
  }
  #ask<T>(request: object): Promise<T> {
    const answer = this.#last.then(async () => {
      this.#child.stdin.write(`${JSON.stringify(request)}\n`);
      return JSON.parse(await this.#line()) as T;
    });
    this.#last = answer.catch(() => {});
    return answer;
  }

  run = <T = Record<string, unknown>>(...args: string[]) => this.#ask<T>({ run: args });
  embedder = (state: 'up' | 'down' | 'hold') => this.#ask({ embedder: state });
  server = (state: 'stop' | 'start') => this.#ask({ server: state });
  /** Starts the server again for these scopes only; without any, for all. */
  allow = (...scopes: string[]) => this.#ask({ allow: scopes });
  /** Gives a link a scope of its own, as an import can. */
  linkScope = (from: string, to: string, scope: string) => this.#ask({ linkScope: { from, to, scope } });
  /** Starts the server again with a clock that is wrong by so much, such as `+2h`, or with the right one. */
  clock = (wrong: string | null) => this.#ask({ clock: wrong });
  #file = async (name: string) => join(dirname((await this.run<{ store: { path: string } }>('server', 'status')).store.path), name);
  /** Applies a package, also when that changes what happens to records that are there. */
  define = async (toml: string) => {
    const file = await this.#file('types.toml');
    await writeFile(file, toml);
    await this.run('package', 'apply', '--in', file, '--yes');
  };
  /** memi forgets what is due when it starts, and once a minute. */
  cleanUp = async () => { await this.server('stop'); await this.server('start'); };
  /** Starts the server again with another configuration file. */
  configure = async (config: string) => {
    const file = await this.#file('config.toml');
    await this.server('stop');
    await writeFile(file, config);
    await this.server('start');
  };
  /** Writes one record and returns its ID. */
  write = async (request: Write) => (await this.#ask<{ memory: { id: string } }>({ write: { scope: 'home', ...request } })).memory.id;
  batch = (writes: Write[], scope = 'home') => this.#ask({ write: { scope, writes } });
  /** Saves a view in the scope `home`. */
  view = (name: string, description: string, query: object, parameters: object = {}) => this.#ask({ view: { name: name.replace(/^local\./, ''), description, query, parameters } });
  program = (source: string) => this.#ask({ program: source });
  package = (definition: object, programs: string[]) => this.#ask({ package: { definition, programs } });
  lua = (enabled: boolean) => this.#ask<boolean>({ lua: enabled });
  importDefinitions = (records: object[]) => this.#ask({ importDefinitions: records });
  /** The package of invented names. */
  install = async (scope: string) => {
    await this.run('package', 'apply', '--in', resolve(import.meta.dirname, '../../../tests/fixtures/unfamiliar.toml'));
    await this.run('package', 'bind', 'jabber', scope);
  };
}

export const test = base.extend<{ memi: Memi }>({
  memi: async ({ page }, use) => {
    const wrong: string[] = [];
    page.on('pageerror', (error) => wrong.push(String(error)));
    const memi = new Memi();
    await memi.start();
    // No request may leave for another host.
    page.on('request', (request) => { if (!/^(data|blob):/.test(request.url()) && !request.url().startsWith(memi.url)) wrong.push(request.url()); });
    await use(memi);
    await memi.stop();
    expect(wrong).toEqual([]);
  },
});
export { expect };

/** Opens a page as somebody who was last here at `seen`. */
export async function open(page: Page, memi: Memi, path = '', seen?: string) {
  if (seen) await page.addInitScript((at) => { if (!localStorage.getItem('memi.visit')) localStorage.setItem('memi.visit', JSON.stringify({ since: null, seen: at })); }, seen);
  await page.goto(`${memi.url}/#/${path}`);
}

/** Types into the search of any page. */
export async function search(page: Page, text: string) {
  await expect(page.locator('main h1')).toBeAttached();
  await page.keyboard.press('ControlOrMeta+k');
  await expect(page.getByPlaceholder('Search records, entities, types and views')).toBeFocused();
  await page.keyboard.type(text);
}

/** Picks from a list by part of a name. */
export async function pick(page: Page, label: string, text: string, name: RegExp | string) {
  await page.getByRole('button', { name: `${label}: ` }).click();
  const find = page.getByPlaceholder('Find', { exact: true });
  await find.fill(text);
  // Until the answer to this text is there, the list is that of the text before and takes no click.
  await expect(async () => {
    await page.getByRole('option', { name }).click({ timeout: 1000 });
    await expect(find).toBeHidden({ timeout: 1000 });
  }).toPass({ timeout: 15_000 });
}

/** What this tab keeps outside of its memory. */
export const kept = (page: Page) => page.evaluate(() => location.href + JSON.stringify(history.state) + JSON.stringify(localStorage) + JSON.stringify(sessionStorage));

export const panel = (page: Page) => page.getByRole('dialog', { name: 'Record' });
export const picture = (page: Page) => page.getByRole('group', { name: /^The store's/ });
/** The addresses in the navigation. */
export const everyPage = ['', 'search', 'views', 'graph', 'map', 'context', 'activity'];
/** Letter and colour of the mark in the first `row` with this text. */
export async function markOf(page: Page, row: string, text: string) {
  const mark = page.locator(row, { hasText: text }).locator('.mark:not(:has(.mark))').first();
  await expect(mark).toHaveText(/./);
  return mark.evaluate((mark) => `${mark.textContent} ${getComputedStyle(mark).backgroundColor}`);
}
export const noSideways = async (page: Page) => expect(await page.evaluate(() => document.documentElement.scrollWidth - innerWidth)).toBeLessThanOrEqual(0);

export const privacyButton = (page: Page) => page.getByRole('button', { name: 'Privacy', exact: true });
/** Privacy in the top bar says what the page left out, such as `1 private scope`; empty for nothing. The page itself does not. */
export async function leftOut(page: Page, scopes: string, message?: string) {
  await expect(privacyButton(page), message).toHaveAccessibleDescription(scopes && `${scopes} not searched`);
  await expect(page.locator('main').getByText(/not searched/), message).toHaveCount(0);
}
export async function showLeftOut(page: Page) {
  await privacyButton(page).click();
  await page.getByRole('dialog', { name: 'Privacy' }).getByRole('button', { name: /not searched\. Show them$/ }).click();
}

/** A clipped badge can have a bounding box and pass Playwright's visibility check. */
export async function visiblePrivacyLabel(row: Locator, level: string) {
  const badge = row.locator('.privacy-label');
  await expect(badge).toHaveText(level);
  await badge.scrollIntoViewIfNeeded();
  await expect.poll(() => badge.evaluate((element) => {
    const { left, right, y, height } = element.getBoundingClientRect();
    return [left + 1, right - 1].every((x) => element.contains(document.elementFromPoint(x, y + height / 2)));
  })).toBe(true);
}
