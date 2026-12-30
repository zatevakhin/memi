import { ask } from '../api';
import { byId } from '../pages';
import { Read } from '../read.svelte';
import { selectAll, scopeRequest, type Selection } from '../scopes';
import type { ContextResult, Match, Memory, RecallResult } from '../types';
import { briefingOf, DEFAULT, EVERYTHING, namedIn, type Briefing } from './briefing';

export const MORE = 50;
type Answer = Briefing & {
  asked: string; question: string; task: string; size: number;
  answer: ContextResult;
  records: Map<string, Memory>; matches: Map<string, Match>;
  /** Insights left out because what they rest on has changed. */
  excluded: string[];
};

/** What the Context page asks. It stays in this tab's memory while the reader is elsewhere. */
class Task {
  /** In the fields, and asked for. */
  text = $state('');
  characters = $state('');
  task = $state('');
  size = $state(DEFAULT);
  scopes = $state.raw<Selection>(selectAll(true));
  /** How many of the missing records are listed. */
  listed = $state(0);
  selection = $derived(scopeRequest(this.scopes));
  asked = $derived(JSON.stringify([this.task, this.selection, this.size]));
  question = $derived(JSON.stringify([this.asked, this.listed]));
  read = new Read(() => this.#ask(), { settle: 8000 });

  async #ask(): Promise<Answer> {
    const { task, selection, size, asked, question, listed } = this;
    const request = { ...selection, ...(task ? { query: task } : {}) };
    const [answer, all, ranked] = await Promise.all([
      ask<ContextResult>('context', { ...request, budget: size }), ask<ContextResult>('context', { ...request, budget: EVERYTHING }),
      task ? ask<RecallResult>('recall', { query: task, ...selection, limit: 100 }) : undefined,
    ]);
    const briefing = briefingOf(answer, all);
    const excluded = namedIn(answer.warnings, 'insight_excluded');
    const shown = [...briefing.lines, ...briefing.missing.slice(0, Math.max(listed, briefing.pinned.missing))];
    const records = await byId([...shown.map(({ item }) => item.id), ...excluded], selection);
    return {
      ...briefing, asked, question, task, size, answer, excluded,
      records: new Map(records.map((record) => [record.id, record])), matches: new Map(ranked?.results.map((match) => [match.id, match])),
    };
  }

  ask = () => {
    this.task = this.text.trim();
    this.size = this.characters === '' ? DEFAULT : Number(this.characters);
    this.listed = 0;
  };
  resize = (size: number) => { this.characters = String(size); this.ask(); };
}
export const context = new Task();
