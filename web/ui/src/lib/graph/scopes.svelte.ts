import { selectAll, type Selection } from '../scopes';

/** The scopes the Graph reads, kept while the reader visits other pages. */
export const chosen = $state<{ value: Selection }>({ value: selectAll(true) });
