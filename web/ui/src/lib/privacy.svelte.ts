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

class TabPrivacy {
  level = $state<Privacy>(initial());
  revision = $state(0);
  #listeners = new Set<() => void>();

  set(level: Privacy) {
    if (level === this.level) return;
    this.level = level;
    try { sessionStorage.setItem(KEY, level); } catch { /* The choice lasts until reload. */ }
    this.refresh();
    for (const listener of this.#listeners) listener();
  }

  onLevelChange(listener: () => void) {
    this.#listeners.add(listener);
    return () => { this.#listeners.delete(listener); };
  }

  refresh() { this.revision++; }
}

export const privacy = new TabPrivacy();
