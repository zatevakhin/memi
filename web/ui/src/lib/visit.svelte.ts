import { continueVisit, parseVisit, type Visit } from './visit';

const KEY = 'memi.visit';

/** This visit, shared by the tabs of a browser and kept across reloads. */
class Here {
  #visit: Visit | undefined;
  /** The end of the visit before; null on the first one. */
  since = $state<string | null>(null);

  #touch = () => {
    if (document.hidden) return;
    let stored = this.#visit;
    try { stored = parseVisit(localStorage.getItem(KEY)) ?? stored; } catch { /* Then this tab remembers alone. */ }
    this.#visit = continueVisit(stored, new Date());
    this.since = this.#visit.since;
    try { localStorage.setItem(KEY, JSON.stringify(this.#visit)); } catch { /* As above. */ }
  };

  start() {
    this.#touch();
    const timer = setInterval(this.#touch, 30_000);
    document.addEventListener('visibilitychange', this.#touch);
    return () => { clearInterval(timer); document.removeEventListener('visibilitychange', this.#touch); };
  }
}
export const visit = new Here();
