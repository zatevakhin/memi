import { valueText } from '../title';
import type { Memory, TypeDef } from '../types';

/** What an incomplete record lacks, and what it was given but does not accept. */
export function lacks(record: Memory, type?: TypeDef): { missing: string[]; rejected: { field: string; value: string }[] } {
  const issues = record.validation.issues ?? [];
  const missing = issues.filter((issue) => issue.code === 'missing_required' || issue.rejected === undefined).map((issue) => issue.field);
  const rejected = issues.filter((issue) => !missing.includes(issue.field)).map((issue) => ({ field: issue.field, value: valueText(issue.rejected, type?.fields[issue.field]) }));
  return { missing, rejected };
}

const reasons: Record<string, string> = {
  unavailable: 'no longer available', unknown_baseline: 'may have changed: its earlier version is not known', evidence_edited: 'edited since',
  affected_insight: 'its own evidence has changed', cycle: 'rests on this record itself',
};
/**
 * What happened to a source of a record, in words; empty when nothing did. A source that only ran out by its
 * type still counts: it has another state, but no reason.
 */
export function sourceSays(source: { state: string; reason?: string }): string {
  if (!source.reason) return '';
  if (source.reason === 'unavailable' && source.state !== 'unavailable') return source.state;
  return reasons[source.reason] ?? source.reason.replace(/_/g, ' ');
}
