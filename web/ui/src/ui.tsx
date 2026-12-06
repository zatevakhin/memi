import type { ReactNode } from 'react';

export function Fields({ rows }: { rows: [string, ReactNode][] }) {
  return <dl className="fields">{rows.map(([label, value]) => (
    <div key={label}><dt>{label}</dt><dd>{value ?? 'None'}</dd></div>
  ))}</dl>;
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

/** Binary size with one decimal above 1 KiB, e.g. `9.3 MiB`. */
export function bytes(value: number) {
  const units = ['B', 'KiB', 'MiB', 'GiB', 'TiB'];
  let size = value, unit = 0;
  while (size >= 1024 && unit < units.length - 1) { size /= 1024; unit += 1; }
  return unit ? `${size.toFixed(1)} ${units[unit]}` : `${value} B`;
}
