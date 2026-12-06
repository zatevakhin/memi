import { useSyncExternalStore } from 'react';
import { createRoot } from 'react-dom/client';
import { Overview } from './Overview';
import { Memories } from './Memories';
import { ThemeControl } from './ThemeControl';

const subscribe = (notify: () => void) => {
  window.addEventListener('hashchange', notify);
  return () => window.removeEventListener('hashchange', notify);
};

function App() {
  const hash = useSyncExternalStore(subscribe, () => window.location.hash);
  const detail = hash.match(/^#memories\/([^/]+)$/);
  const inMemories = hash === '#memories' || Boolean(detail);
  let id = detail?.[1];
  if (id) {
    try { id = decodeURIComponent(id); } catch { /* Let the catalog reject an invalid ID. */ }
  }
  return <>
    <header className="shell">
      <span className="brand">memi</span>
      <nav aria-label="Views">
        <a href="#overview" aria-current={!inMemories ? 'page' : undefined}>Overview</a>
        <a href="#memories" aria-current={inMemories ? 'page' : undefined}>Memories</a>
      </nav>
      <ThemeControl />
    </header>
    <main>{inMemories ? <Memories id={id} /> : <Overview />}</main>
  </>;
}

createRoot(document.getElementById('root')!).render(<App />);
