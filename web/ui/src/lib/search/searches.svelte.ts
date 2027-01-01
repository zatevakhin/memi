import { part, unpart, type ListBy } from '../address';
import { ask } from '../api';
import { requestOf, noFilters, type Check, type Filters } from '../filters';
import { namesIn } from '../entities';
import { firstOf, selectedDetails } from '../pages';
import { Read } from '../read.svelte';
import { selectAll, scopeRequest, type Selection } from '../scopes';
import { privacy } from '../privacy.svelte';
import { names } from '../store.svelte';
import type { Match, Memory, RecallResult, Tally } from '../types';

export const PAGE = 50;
/** Records that say nearly the same: one, and each other with how alike it is. */
export type Alike = { id: string; one: Memory; others: { record: Memory; similarity: number }[] };
export type Found = {
  /** The question this answers, without how many rows and in which order, and only its scopes. */
  question: string; asked: string; limits: string;
  records: Memory[]; more: boolean;
  /** Only with a query that ranks. */
  ranked?: { query: string; matches: Match[]; degraded: NonNullable<RecallResult['degraded']>; warnings: RecallResult['warnings'] };
  alike?: Alike[];
  /** Other records the rows speak of. */
  others: Memory[];
  /** Names of the entities in the fields. */
  called: [string, string | null][];
};
export type Counts = { question: string; groups: Tally['groups']; total?: number; fields?: Record<string, number>; warnings?: Tally['warnings'] };

const contains = (record: Memory, text: string) => `${record.summary}\n${record.text ?? ''}\n${record.rendered_text ?? ''}`.toLowerCase().includes(text.toLowerCase());

/** One search with what was typed, chosen and found. It lives in this tab's memory only. */
export class Search {
  /** In the field, and asked for. */
  text = $state('');
  query = $state('');
  scopes = $state.raw<Selection>(selectAll(true));
  filters = $state.raw<Filters>(noFilters);
  shown = $state(PAGE);
  /** A field of the type; without one, what changed last comes first. */
  sort = $state.raw<{ field: string; direction: 'asc' | 'desc' }>();
  /** What the reader has opened: explanations, fields, the related records. */
  open = $state.raw<string[]>([]);
  found = new Read(async () => { const { limits } = this; return { ...await this.#find(), limits }; }, { settle: 8000 });
  counts = new Read(() => this.#count());
  constructor(private table = false) {}

  // Not derived: a search outlives the page that first asks for it, which is made anew for another privacy level,
  // and what belongs to a page that is gone keeps its last value.
  get type() { return this.filters.type ? names.types.get(this.filters.type) : undefined; }
  get selection() { return scopeRequest(this.scopes); }
  get patterns() { return this.selection.scopes; }
  get limits() { return JSON.stringify(this.selection); }
  /** The query ranks, except in a list of a check or of forgotten records, which it only narrows. */
  get ranks() { return Boolean(this.query) && !this.filters.check && this.filters.state !== 'forgotten'; }
  get question() { return JSON.stringify([this.query, this.selection, this.filters, this.shown, this.sort, Boolean(this.type)]); }
  get asked() { return JSON.stringify([this.query, this.selection, this.filters]); }
  /** What the counts depend on. */
  get counted() { return JSON.stringify([this.selection, this.filters, Boolean(this.type)]); }

  /** A row of the last answer. Until other scopes have their own, it does not say what only the earlier ones told. */
  row = (record: Memory): Memory => (record.forget_wait_detail && this.found.value?.limits !== this.limits ? { ...record, forget_wait_detail: undefined } : record);

  copy() {
    const copy = new Search(this.table);
    Object.assign(copy, { text: this.text, query: this.query, scopes: this.scopes, filters: this.filters, shown: this.shown, sort: this.sort, open: this.open });
    copy.found.value = this.found.value;
    copy.counts.value = this.counts.value;
    return copy;
  }

  async #find(): Promise<Omit<Found, 'limits'>> {
    const { query, question, asked, filters, shown, selection } = this;
    const { check, state } = filters;
    const named = (records: Memory[]) => namesIn(records, names.types);
    const request = { ...requestOf(filters, this.type), ...selection };
    if (this.ranks) {
      const turn = ++searches.turn;
      const limit = Math.min(100, shown);
      const answer = await ask<RecallResult>('search', { ...request, query, limit, related: true, include_text: true, untyped: Boolean(filters.kind), ...(state ? { state } : {}) });
      // A slow answer to an earlier question is not what the Map should mark.
      if (turn === searches.turn && question === this.question) searches.latest = { query, ids: answer.results.map((record) => record.id), semantic: !answer.degraded?.some((one) => one.signal === 'semantic') };
      return {
        question, asked, records: answer.results, more: answer.results.length === limit && limit < 100, others: [], called: await named(answer.results),
        ranked: { query, matches: answer.results, degraded: answer.degraded ?? [], warnings: answer.warnings },
      };
    }
    if (check === 'embedding') {
      const ids = new Set<string>();
      let total = 0;
      for (let before = -1; ids.size > before && ids.size < Math.max(100, shown);) {
        before = ids.size;
        const page = await ask<{ ids: string[]; total: number }>('failed', { ...selection, ...(before ? { offset: before } : {}) });
        for (const id of page.ids) ids.add(id);
        total = page.total;
        if (ids.size >= total) break;
      }
      const records = (await selectedDetails(ids, selection)).filter((record) => !query || contains(record, query));
      return { question, asked, records, more: total > ids.size, others: [], called: await named(records) };
    }
    const { items: records, more } = await firstOf('records', {
      ...request, ...(state ? { state } : {}), ...(query ? { text_contains: query } : {}),
      ...(check === 'incomplete' ? { validation: 'incomplete' } : check === 'evidence' ? { needs_review: true } : check === 'near-duplicates' ? { has_near_duplicates: true } : {}),
      ...(filters.kind ? { validation: 'untyped' } : {}),
      ...(this.sort ? { order_by: this.sort } : {}),
    }, check ? shown + PAGE : shown);
    if (check === 'evidence') return { question, asked, records, more, called: await named(records), others: await selectedDetails(records.flatMap((record) => (record.derived_from ?? []).filter((source) => source.reason).map((source) => source.id)), selection) };
    if (check !== 'near-duplicates') return { question, asked, records, more, others: [], called: await named(records) };
    // Read details for the other half of each pair and its similarity.
    const full = await selectedDetails(records.map((record) => record.id), selection);
    const known = new Map(full.map((record) => [record.id, record]));
    const otherIds = full.flatMap((record) => (record.near_duplicates ?? []).map((other) => other.id).filter((id) => !known.has(id)));
    for (const record of await selectedDetails(otherIds, selection)) known.set(record.id, record);
    const alike: Alike[] = [];
    const together = new Set<string>();
    for (const one of full) {
      const others = (one.near_duplicates ?? []).flatMap(({ id, similarity }) => (known.has(id) && !together.has(`${one.id} ${id}`) ? [{ record: known.get(id)!, similarity }] : []));
      if (!others.length) continue;
      alike.push({ id: one.id, one, others });
      // Whatever is alike within this group has been shown with it.
      const ids = [one.id, ...others.map(({ record }) => record.id)];
      for (const a of ids) for (const b of ids) together.add(`${a} ${b}`);
    }
    return { question, asked, records, more, alike, others: [], called: await named([...known.values()]) };
  }

  async #count(): Promise<Counts> {
    const { filters, type, selection, counted: question } = this;
    const { topics, entities, where, type: name, kind } = requestOf(filters, type);
    const around = ask<Tally>('tally', { ...selection, topics, entities });
    // The server refuses conditions on a type it does not know.
    const [all, own, used] = await Promise.all([
      around, name || kind ? ask<Tally>('tally', { ...selection, topics, entities, type: name, where: type ? where : undefined, kind, untyped: Boolean(kind) }) : around,
      name ? ask<Tally>('tally', { ...selection, type: name }) : undefined,
    ]);
    return { question, groups: all.groups, total: filters.check || (filters.state && filters.state !== 'live') ? undefined : own.records, fields: used?.fields, warnings: own.warnings };
  }
}

/** What the address limits the search to. */
export function baseOf(path: string): { by: ListBy; name: string } | undefined {
  // `/views/type/x` is the same list as a table.
  const [, , by, name] = path.split('/');
  return ['type', 'kind', 'entity', 'topic', 'scope', 'state', 'check'].includes(by) && name ? { by: by as ListBy, name: unpart(name) } : undefined;
}

const onlyScope = (scope: string): Selection => ({ all: false, groups: [], scopes: [scope] });

/** The searches of this tab by their address, so that Back finds each as it was left. */
class Searches {
  /** The last search with an answer, for the Map. */
  #latest = $state.raw<{ query: string; ids: string[]; semantic: boolean }>();
  #revision = $state(-1);
  get latest() { return this.#revision === privacy.revision ? this.#latest : undefined; }
  set latest(value: { query: string; ids: string[]; semantic: boolean } | undefined) {
    this.#revision = privacy.revision;
    this.#latest = value;
  }
  /** Counts the questions that rank, over all searches. */
  turn = 0;
  #all = new Map<string, Search>();
  #given: string | undefined;

  at(path: string): Search {
    const known = this.#all.get(path);
    if (known) return known;
    const search = new Search(path.startsWith('/views/'));
    const base = baseOf(path);
    if (base?.by === 'scope') search.scopes = onlyScope(base.name);
    else if (base?.by === 'entity') search.filters = { ...noFilters, entity: { key: base.name } };
    else if (base) search.filters = { ...noFilters, [base.by]: base.name as Check };
    this.#all.set(path, search);
    return search;
  }

  /** A link to a list opens it afresh, unless the page that leads there has filled it in. */
  arrive(path: string) {
    if (baseOf(path) && this.#given !== path) this.#all.delete(path);
    this.#given = undefined;
  }

  /** Fills in the search at an address before going there. */
  give(path: string, fill: Partial<Pick<Search, 'query' | 'filters' | 'scopes'>>) {
    this.#all.delete(path);
    const search = this.at(path);
    Object.assign(search, fill, { text: fill.query ?? '' });
    this.#given = path;
  }

  /**
   * Changes a search. When its address no longer says what it is limited to, the search moves to the one that
   * does, and the old address keeps what it had. Returns the new address, if any.
   */
  change(path: string, next: Partial<Pick<Search, 'filters' | 'scopes'>>): string | undefined {
    const search = this.at(path);
    const filters = next.filters ?? search.filters;
    const scopes = next.scopes ?? search.scopes;
    const base = baseOf(path);
    const holds = !base || (base.by === 'scope' ? !scopes.all && !scopes.groups.length && scopes.scopes.join() === base.name
      : base.by === 'entity' ? filters.entity?.key === base.name : filters[base.by] === base.name);
    const own = filters.type ? `/search/type/${part(filters.type)}` : filters.kind ? `/search/kind/${part(filters.kind)}` : filters.state ? `/search/state/${part(filters.state)}` : undefined;
    const target = holds && (base || !own) ? path : own ?? '/search';
    if (target !== path) {
      this.#all.set(path, search.copy());
      this.#all.set(target, search);
      this.#given = target;
    }
    Object.assign(search, { filters, scopes, shown: PAGE });
    return target === path ? undefined : target;
  }
}
export const searches = new Searches();
