import { expect, it } from 'vitest';
import { settingsOf } from './settings';

const rows = (def: Parameters<typeof settingsOf>[0]) => settingsOf(def).map(({ key, value }) => [key, value]);

it('all four settings by their keys', () => {
  expect(rows({
    expire: { after: '7d', when: { level: ['low', 'high'], done: true } },
    forget: { after: '30d', drop_embedding: true, only_if_linked: true },
    limits: { summary: { warn_above: 120, refuse_above: 200 }, fields: { summary: { refuse_above: 1 } } },
    embed: false,
  })).toEqual([
    ['expire.after', '7 days'], ['expire.when', 'level is low or high, and done is yes'], ['forget.after', '30 days'], ['forget.only_if_linked', 'yes'], ['forget.drop_embedding', 'yes'],
    ['limits.summary', 'warns above 120 characters, refuses above 200 characters'], ['limits.fields.summary', 'refuses above 1 character'], ['embed', 'no'],
  ]);
});

it('what is left out or at its default is not listed', () => {
  expect(rows({})).toEqual([]);
  expect(rows({ embed: true, forget: { drop_embedding: false, only_if_linked: false } })).toEqual([]);
  expect(rows({ forget: { drop_embedding: true } })).toEqual([['forget.drop_embedding', 'yes']]);
});

it('never embedding is another thing than dropping on forgetting', () => {
  const about = (def: Parameters<typeof settingsOf>[0], key: string) => settingsOf(def).find((row) => row.key === key)?.about;
  const forget = { drop_embedding: true };
  expect(about({ forget }, 'forget.drop_embedding')).toMatch(/^Records are embedded\./);
  expect(about({ forget, embed: false }, 'forget.drop_embedding')).toMatch(/^Nothing to drop/);
  expect(about({ forget, embed: false }, 'embed')).toMatch(/^Never embedded/);
});
