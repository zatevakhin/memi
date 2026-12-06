import { useEffect, useId, useMemo, useRef, useState, type KeyboardEvent, type ReactNode } from 'react';
import {
  ALL, groupOf, groupPattern, groupScopes, groupState, isChecked, searchScopes, selectAll, selectionLabel, singleLabel,
  toggleGroup, toggleScope, totalLive, type ScopeRow, type Selection,
} from './scopes';
import { Count } from './ui';

export const foldText = (count: number) => `${count} ${count === 1 ? 'scope' : 'scopes'} without live memories`;

type Single = { mode: 'single'; value: string; onChange: (value: string) => void };
type Multi = { mode: 'multi'; selection: Selection; onChange: (selection: Selection) => void };
export type ScopePickerProps = (Single | Multi) & {
  rows: ScopeRow[];
  /** The accessible name, e.g. `Scope`; shown before the button when `showLabel` is set. */
  label: string;
  showLabel?: boolean;
};

/**
 * The scope picker of design D4.2. A button shows the selection; it opens a popover with a search box, `All
 * scopes`, groups with summed live counts, ungrouped scopes and one folded row for scopes without live memories.
 * Single mode chooses one scope, one group pattern or all and closes; multi mode has checkboxes. Escape or a
 * click outside closes the popover and focus returns to the button.
 */
export function ScopePicker(props: ScopePickerProps) {
  const { rows, label, showLabel = false } = props;
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState('');
  const [expanded, setExpanded] = useState<string[]>([]);
  const [foldOpen, setFoldOpen] = useState(false);
  const wrapper = useRef<HTMLDivElement>(null);
  const button = useRef<HTMLButtonElement>(null);
  const search = useRef<HTMLInputElement>(null);
  const id = useId();
  const grouped = useMemo(() => groupScopes(rows), [rows]);
  const shown = useMemo(() => searchScopes(grouped, query), [grouped, query]);
  const searching = query.trim() !== '';
  const text = props.mode === 'single' ? singleLabel(props.value) : selectionLabel(props.selection);

  const close = (returnFocus: boolean) => {
    setOpen(false);
    setQuery('');
    if (returnFocus) button.current?.focus({ preventScroll: true });
  };
  const show = () => {
    // Single mode opens on the group of the chosen scope.
    const prefix = props.mode === 'single' && !props.value.endsWith('*') ? groupOf(props.value) : undefined;
    setExpanded(prefix ? [prefix] : []);
    setFoldOpen(props.mode === 'single' && grouped.folded.some((row) => row.scope === props.value));
    setOpen(true);
  };

  useEffect(() => {
    if (!open) return undefined;
    search.current?.focus({ preventScroll: true });
    const outside = (event: PointerEvent) => {
      if (!wrapper.current?.contains(event.target as Node)) close(true);
    };
    document.addEventListener('pointerdown', outside, true);
    return () => document.removeEventListener('pointerdown', outside, true);
  }, [open]);

  const keys = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      close(true);
      return;
    }
    if (event.key !== 'ArrowDown' && event.key !== 'ArrowUp') return;
    const items = [...event.currentTarget.querySelectorAll<HTMLElement>('input, button')];
    const at = items.indexOf(document.activeElement as HTMLElement);
    const next = items[Math.min(items.length - 1, Math.max(0, at + (event.key === 'ArrowDown' ? 1 : -1)))];
    if (next) {
      event.preventDefault();
      next.focus();
    }
  };

  /** One choice: a button in single mode, a checkbox in multi mode. */
  const choice = (name: ReactNode, count: ReactNode, value: string, kind: 'all' | 'group' | 'scope', title?: string) => {
    if (props.mode === 'single') {
      const current = props.value === value;
      return <button type="button" className="picker-choice" aria-current={current || undefined} data-selected={current || undefined}
        title={title} onClick={() => { props.onChange(value); close(true); }}>
        <span className="picker-name">{name}</span>{count}
      </button>;
    }
    const { selection, onChange } = props;
    const state = kind === 'all' ? (selection.all ? 'all' : 'none')
      : kind === 'group' ? groupState(selection, value.slice(0, -1), rows)
      : isChecked(selection, value) ? 'all' : 'none';
    const change = (on: boolean) => onChange(kind === 'all' ? selectAll(on)
      : kind === 'group' ? toggleGroup(selection, value.slice(0, -1), on, rows)
      : toggleScope(selection, value, on, rows));
    return <label className="picker-choice check" title={title}>
      <input type="checkbox" checked={state === 'all'} ref={(input) => { if (input) input.indeterminate = state === 'some'; }}
        onChange={(event) => change(event.target.checked)} />
      <span className="picker-name">{name}</span>{count}
    </label>;
  };

  const toggle = (open: boolean, name: string, flip: () => void, controls: string) =>
    <button type="button" className="picker-toggle" aria-expanded={open} aria-controls={controls}
      aria-label={`${open ? 'Collapse' : 'Expand'} ${name}`} onClick={flip}><span aria-hidden="true">{open ? '▾' : '▸'}</span></button>;

  const scopeRow = (row: ScopeRow, nested: boolean) => <li key={row.scope} className={nested ? 'picker-row nested' : 'picker-row'}>
    <span />{choice(<span className="mono">{row.scope}</span>, <Count value={row.live} />, row.scope, 'scope', row.scope)}
  </li>;

  return <div className="picker" ref={wrapper}
    onBlur={(event) => { if (open && event.relatedTarget && !event.currentTarget.contains(event.relatedTarget)) close(false); }}>
    <span id={`${id}-label`} className={showLabel ? 'inline-label' : 'visually-hidden'}>{label}</span>
    <span className="picker-anchor">
    <button type="button" ref={button} className="picker-button" aria-haspopup="dialog" aria-expanded={open}
      aria-controls={open ? `${id}-popover` : undefined} aria-labelledby={`${id}-label ${id}-value`} title={text}
      onClick={() => (open ? close(true) : show())}>
      <span id={`${id}-value`} className="picker-value">{text}</span><span aria-hidden="true" className="picker-caret">▾</span>
    </button>
    {open && <div id={`${id}-popover`} className="picker-popover" role="dialog" aria-label={`Choose ${label.toLowerCase()}`} onKeyDown={keys}>
      <input ref={search} type="search" className="picker-search" aria-label="Search scopes" placeholder="Search scopes"
        value={query} onChange={(event) => setQuery(event.target.value)} />
      <ul className="picker-list" aria-label="Scopes">
        {!searching && <li className="picker-row"><span />
          {choice('All scopes', <Count value={totalLive(rows)} />, ALL, 'all')}
        </li>}
        {shown.entries.map((entry) => {
          if (entry.kind === 'scope') return scopeRow(entry.row, false);
          const isOpen = searching || expanded.includes(entry.prefix);
          const members = `${id}-${entry.prefix}`;
          return <li key={entry.prefix} className="picker-group">
            <div className="picker-row">
              {searching ? <span /> : toggle(isOpen, entry.prefix,
                () => setExpanded((list) => list.includes(entry.prefix) ? list.filter((p) => p !== entry.prefix) : [...list, entry.prefix]), members)}
              {choice(<><span className="mono">{entry.prefix}</span> <span className="muted">({entry.size})</span></>,
                <Count value={entry.live} />, groupPattern(entry.prefix), 'group', `${groupPattern(entry.prefix)}: every ${entry.prefix} scope`)}
            </div>
            {isOpen && <ul id={members} aria-label={`${entry.prefix} scopes`}>{entry.members.map((row) => scopeRow(row, true))}</ul>}
          </li>;
        })}
        {shown.folded.length > 0 && <li className="picker-group">
          {searching ? <div className="picker-row"><span /><span className="picker-fold">{foldText(shown.folded.length)}</span></div>
            : <button type="button" className="picker-row picker-fold" aria-expanded={foldOpen} aria-controls={`${id}-folded`}
              onClick={() => setFoldOpen((value) => !value)}>
              <span aria-hidden="true" className="picker-marker">{foldOpen ? '▾' : '▸'}</span><span>{foldText(shown.folded.length)}</span>
            </button>}
          {(searching || foldOpen) && <ul id={`${id}-folded`} aria-label="Scopes without live memories">
            {shown.folded.map((row) => scopeRow(row, true))}
          </ul>}
        </li>}
        {searching && !shown.entries.length && !shown.folded.length && <li className="picker-empty muted">No matching scopes</li>}
      </ul>
    </div>}
    </span>
  </div>;
}
