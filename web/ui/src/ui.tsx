import type { ReactNode } from 'react';

/** A value cell: absent values say `None` and zeros are muted, so the non-zero numbers stand out. */
export function Value({ value }: { value: ReactNode }) {
  if (value === null || value === undefined) return <span className="muted">None</span>;
  if (value === 0) return <span className="muted">0</span>;
  return <>{value}</>;
}

export function Fields({ rows }: { rows: [string, ReactNode][] }) {
  return <dl className="fields">{rows.map(([label, value]) => (
    <div key={label}><dt>{label}</dt><dd><Value value={value} /></dd></div>
  ))}</dl>;
}

/** A view's first row: its controls on the left and a one-line summary on the right. */
export function Toolbar({ children, summary, labelled = false }: { children?: ReactNode; summary?: ReactNode; labelled?: boolean }) {
  return <div className={`toolbar${labelled ? ' labelled' : ''}`}>
    {children}
    {summary !== undefined && <div className="toolbar-summary">{summary}</div>}
  </div>;
}

/** Puts focus back on the active view tab, for when the element that opened a detail is gone. */
export function focusView() {
  document.querySelector<HTMLElement>('.shell nav [aria-current=page]')?.focus({ preventScroll: true });
}

export function LoadState({ subject, error }: { subject: string; error?: string }) {
  return error === undefined
    ? <p className="notice" role="status">Loading {subject}</p>
    : <p className="notice" role="alert">Could not load {subject}: {error}</p>;
}

export function Status({ tone, children }: { tone: 'ok' | 'warn' | 'bad' | 'neutral'; children: ReactNode }) {
  return <span className="status" data-tone={tone}>{children}</span>;
}

export function healthTone(value: string) {
  if (['ok', 'running', 'live', 'embedded', 'closed'].includes(value)) return 'ok';
  if (['pending', 'degraded', 'open', 'half_open', 'backoff'].includes(value)) return 'warn';
  if (['failed', 'unavailable', 'invalidated'].includes(value)) return 'bad';
  return 'neutral';
}

export const yesNo = (value: boolean) => value ? 'Yes' : 'No';

/** `12,345`: grouped digits for counts. */
export const formatCount = (value: number) => new Intl.NumberFormat('en-US').format(value);

/** A count in tabular figures: zero muted, grouped digits with the raw value in the title. */
export function Count({ value }: { value: number }) {
  const text = formatCount(value);
  return <span className={value === 0 ? 'count muted' : 'count'} title={text === String(value) ? undefined : String(value)}>{text}</span>;
}

/** Binary size with one decimal above 1 KiB, e.g. `9.3 MiB`. */
export function bytes(value: number) {
  const units = ['B', 'KiB', 'MiB', 'GiB', 'TiB'];
  let size = value, unit = 0;
  while (size >= 1024 && unit < units.length - 1) { size /= 1024; unit += 1; }
  return unit ? `${size.toFixed(1)} ${units[unit]}` : `${value} B`;
}
