import type { Warning } from './types';

export type Privacy = 'normal' | 'private' | 'confidential';
export const levels: readonly Privacy[] = ['normal', 'private', 'confidential'];
const KEY = 'memi.privacy';

function initial(): Privacy {
  try {
    const navigation = performance.getEntriesByType('navigation')[0] as PerformanceNavigationTiming | undefined;
    if (navigation?.type === 'reload') {
      const stored = sessionStorage.getItem(KEY) as Privacy;
      if (levels.includes(stored)) return stored;
    }
    sessionStorage.removeItem(KEY);
  } catch { /* Storage can be disabled. */ }
  return 'normal';
}

/** The scopes an answer left out because of the level, for each level that has some. */
export function omittedIn(warnings?: Warning[]) {
  const counts = warnings?.find((one) => one.code === 'privacy')?.counts;
  return (['private', 'confidential'] as const).filter((level) => counts?.[level])
    .map((level) => ({ level, says: `${counts?.[level]} ${level} ${counts?.[level] === 1 ? 'scope' : 'scopes'}` }));
}
export type Omitted = ReturnType<typeof omittedIn>;

class TabPrivacy {
  level = $state<Privacy>(initial());
  revision = $state(0);
  /** What the page that is open left out. */
  omitted = $state.raw<Omitted>([]);
  #listeners = new Set<() => void>();

  set(level: Privacy) {
    if (level === this.level) return;
    this.level = level;
    try { sessionStorage.setItem(KEY, level); } catch { /* The choice lasts until reload. */ }
    this.refresh();
    for (const listener of this.#listeners) listener();
  }

  /** Raises the level as far as it takes to show all of these. */
  show(omitted: Omitted) {
    const last = omitted.at(-1);
    if (last) this.set(last.level);
  }

  onLevelChange(listener: () => void) {
    this.#listeners.add(listener);
    return () => { this.#listeners.delete(listener); };
  }

  refresh() { this.revision++; }
}

export const privacy = new TabPrivacy();
