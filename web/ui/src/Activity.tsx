import { useEffect, useRef } from 'react';
import { connectionText, gapText, useActivity, WINDOW, type ChangeEvent } from './activity';
import { MemoryDetail } from './MemoryDetail';
import { focusView, Status, Toolbar } from './ui';

const viewHref = '#activity';
const memoryHref = (id: string) => `${viewHref}/${encodeURIComponent(id)}`;

/** `2026-01-05T12:03:44.123Z` as `2026-01-05 12:03:44`; the raw timestamp stays in the title. */
export const clock = (time: string) => time.replace('T', ' ').replace(/(\.\d+)?Z$/, '');

function Row({ event, selected, open }: { event: ChangeEvent; selected?: string; open: (link: HTMLAnchorElement) => void }) {
  // A row about one memory opens it from anywhere on the row; a row about several needs its link.
  const single = event.ids.length === 1;
  return <tr data-selected={event.ids.includes(selected ?? '') || undefined} data-single={single || undefined}
    onClick={(click) => {
      const link = click.currentTarget.querySelector('a');
      if (!single || !link || (click.target as Element).closest('a') || window.getSelection()?.toString()) return;
      open(link);
      window.location.hash = link.hash;
    }}>
    <td className="number">{event.seq}</td>
    <td><time dateTime={event.time} title={event.time}>{clock(event.time)}</time></td>
    <td className="mono">{event.kind}</td>
    <td className="mono">{event.scope ?? 'none'}</td>
    <td className="ids">{event.ids.length ? event.ids.map((id) => <a key={id} className="mono" href={memoryHref(id)}
      aria-current={id === selected ? 'true' : undefined}
      onClick={(click) => { if (!click.metaKey && !click.ctrlKey && !click.altKey && !click.shiftKey) open(click.currentTarget); }}>{id}</a>) : 'none'}</td>
  </tr>;
}

export function Activity({ id }: { id?: string }) {
  const state = useActivity();
  const opened = useRef<HTMLAnchorElement | null>(null);
  const lastId = useRef(id);
  useEffect(() => {
    if (lastId.current && !id) {
      if (opened.current?.isConnected) opened.current.focus({ preventScroll: true });
      else focusView();
      opened.current = null;
    }
    lastId.current = id;
  }, [id]);
  const tone = state.connection === 'live' ? 'ok' : state.connection === 'connecting' ? 'neutral' : 'warn';
  const label = connectionText(state);
  return <>
    <Toolbar summary={<span className="muted">
      <span className="mono">{state.events.length}</span> {state.events.length === 1 ? 'event' : 'events'} since this view opened, newest first, latest {WINDOW} kept
    </span>}>
      <p className="connection" role="status" aria-label="Connection"><Status tone={tone}>{label}</Status></p>
    </Toolbar>
    {state.gap && <p className="notice" role="status" aria-label="Retention gap">{gapText(state.gap)}</p>}
    <div className={`memory-layout${id ? ' with-detail' : ''}`}>
      <section aria-label="Change events">
        {state.events.length ? <div className="table-scroll" tabIndex={0} role="region" aria-label="Change event list">
          <table className="activity-table" aria-label="Changes">
            <thead><tr>
              <th scope="col" className="number">Seq</th><th scope="col">Time (UTC)</th><th scope="col">Kind</th><th scope="col">Scope</th><th scope="col">Memories</th>
            </tr></thead>
            <tbody>{state.events.map((event) => <Row key={event.seq} event={event} selected={id} open={(link) => { opened.current = link; }} />)}</tbody>
          </table>
        </div> : <p className="notice" role="status">{state.connection === 'live' ? 'No changes yet' : 'Waiting for changes'}</p>}
      </section>
      {id && <MemoryDetail id={id} href={memoryHref} closeHref={viewHref} />}
    </div>
  </>;
}
