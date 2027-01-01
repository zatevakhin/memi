import { selectAll, selectionPatterns, type Selection } from '../scopes';
import { happenings } from './happened';

/** What Activity is limited to. It stays in this tab's memory while the reader is elsewhere. */
class Filter {
  scopes = $state.raw<Selection>(selectAll(true));
  /** A record type, or a kind of records without one. */
  type = $state.raw<{ by: 'type' | 'untyped'; name: string }>();
  what = $state('');
  /** The engine's own work too. */
  technical = $state(false);
  /** For the address of the stream; empty when nothing is limited. */
  query = $derived.by(() => {
    const query = new URLSearchParams();
    if (!this.scopes.all || this.scopes.scopes.length) for (const pattern of selectionPatterns(this.scopes)) query.append('scope', pattern);
    for (const scope of this.scopes.except ?? []) query.append('exclude_scopes', scope);
    if (this.type) query.append(this.type.by, this.type.name);
    for (const kind of happenings.find((one) => one.value === this.what)?.kinds ?? []) query.append('kind', kind);
    if (this.technical) query.append('technical', 'true');
    return query.toString();
  });
  limited = $derived(!this.scopes.all || Boolean(this.scopes.except?.length || this.scopes.scopes.length || this.type || this.what));
  clear = () => { this.scopes = selectAll(true); this.type = undefined; this.what = ''; };
}
export const filter = new Filter();
