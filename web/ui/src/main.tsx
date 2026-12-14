import { useSyncExternalStore } from 'react';
import { createRoot } from 'react-dom/client';
import { Activity } from './Activity';
import { ContextView } from './Context';
import { Graph } from './Graph';
import { Overview } from './Overview';
import { MapView } from './Map';
import { Memories } from './Memories';
import { Recall } from './Recall';
import { Views } from './Views';
import { ThemeControl } from './ThemeControl';

const subscribe = (notify: () => void) => {
  window.addEventListener('hashchange', notify);
  return () => window.removeEventListener('hashchange', notify);
};

const views = [
  { name: 'overview', label: 'Overview' },
  { name: 'memories', label: 'Memories' },
  { name: 'views', label: 'Views' },
  { name: 'recall', label: 'Recall' },
  { name: 'context', label: 'Context' },
  { name: 'map', label: 'Map' },
  { name: 'graph', label: 'Graph' },
  { name: 'activity', label: 'Activity' },
] as const;

/**
 * `#memories`, `#memories/<id>`, and likewise for every view that opens a memory detail. Memories also takes
 * criteria from a link, `#memories?scope=*&near_duplicates=1`, which it applies once and drops from the URL.
 * Only `graph` takes a second ID: `#graph/<centre>/<id>` is the graph centred on `<centre>` with the detail of `<id>`.
 */
function route(hash: string) {
  const match = hash.match(/^#(overview|memories|views|recall|context|map|graph|activity)(?:\/([^/?]+))?(?:\/([^/?]+))?(?:\?(.*))?$/);
  if (!match || (match[3] && match[1] !== 'graph')) return { view: 'overview', id: undefined, second: undefined, query: undefined };
  const decode = (value: string | undefined) => {
    if (!value) return value;
    try { return decodeURIComponent(value); } catch { return value; /* Let the catalog reject an invalid ID. */ }
  };
  return { view: match[1], id: decode(match[2]), second: decode(match[3]), query: match[4] };
}

function App() {
  const { view, id, second, query } = route(useSyncExternalStore(subscribe, () => window.location.hash));
  return <>
    <header className="shell">
      <span className="brand">memi</span>
      <nav aria-label="Views">
        {views.map((item) => <a key={item.name} href={`#${item.name}`} aria-current={view === item.name ? 'page' : undefined}>{item.label}</a>)}
      </nav>
      <ThemeControl />
    </header>
    <main>
      {view === 'memories' ? <Memories id={id} query={query} /> : view === 'views' ? <Views id={id} /> : view === 'recall' ? <Recall id={id} />
        : view === 'context' ? <ContextView id={id} />
        : view === 'map' ? <MapView id={id} />
        : view === 'graph' ? <Graph centre={id} id={second} />
        : view === 'activity' ? <Activity id={id} /> : <Overview id={id} />}
    </main>
  </>;
}

// Headings take programmatic focus when a view or detail opens. Their focus ring is for keyboard users, so
// track the last input kind and let CSS hide that ring after a pointer interaction.
const inputKind = (kind: string) => () => { document.documentElement.dataset.input = kind; };
window.addEventListener('pointerdown', inputKind('pointer'), true);
window.addEventListener('keydown', inputKind('keyboard'), true);

createRoot(document.getElementById('root')!).render(<App />);
