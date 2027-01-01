import { ask } from './api';
import { live } from './live.svelte';
import { assignMarks, looseMark } from './marks';
import { Read } from './read.svelte';
import { titleOf, type Called } from './title';
import { states } from './filters';
import type { CatalogResult, Change, EmbeddingStatus, Named, Overview, Stats } from './types';

/** Everything but records, entities and their links can change what the catalog says. */
const definition = (change: Change) => !/^(memory|insight|link|entity|embedding)\./.test(change.kind);

export const catalog = new Read(() => ask<CatalogResult>('catalog', { search: '' }), { when: definition });
export const overview = new Read(() => ask<Overview>('overview'));
/** Records of every state; `overview` counts live ones. */
export const stats = new Read(() => ask<Stats>('stats'));
export const embeddings = new Read(() => ask<EmbeddingStatus>('embeddings.status'), { settle: 8000 });
/** Every scope that has or had records. */
export const scopes = new Read(() => ask<CatalogResult>('catalog', { section: 'scopes', all: true }));
/** Nothing is there and nothing ever was. For pages that use `overview`. */
export const isEmpty = () => overview.value?.records === 0 && !overview.value.warnings?.length && live.status !== 'waiting' && !live.events.length;

/** The types whose records get no embedding. */
export const notEmbedded = () => [...names.types.values()].filter((type) => type.embed === false);

export type MarkOf = 'scope' | 'state';
/** The store's own names, from its catalog. */
class Names {
  types = $derived(new Map((catalog.value?.types ?? []).map((type) => [type.name, type])));
  kinds = $derived(new Map((catalog.value?.kinds ?? []).map((kind) => [kind.name, kind])));
  entities = $derived(new Map((catalog.value?.entities ?? []).map((entity) => [entity.name, entity])));
  relations = $derived(new Map((catalog.value?.relations ?? []).map((relation) => [relation.name, relation])));
  marks = $derived(assignMarks([...this.types.keys(), ...this.kinds.keys()], this.entities.keys()));

  scopeMarks = $derived(assignMarks((scopes.value?.scopes ?? []).map(({ scope }) => scope)));
  scopePrivacy = $derived(new Map((scopes.value?.scopes ?? []).map(({ scope, privacy }) => [scope, privacy])));
  stateMarks = assignMarks(states);

  mark = (name: string, of?: MarkOf) => (of === 'scope' ? this.scopeMarks : of === 'state' ? this.stateMarks : this.marks).get(name) ?? looseMark(name);
  title = (record: Named, called?: Called) => titleOf(record, record.type ? this.types.get(record.type) : undefined, called);
}
export const names = new Names();
