export const themes = ['auto', 'light', 'dark'] as const;
export type Theme = (typeof themes)[number];
const KEY = 'memi.theme';

function saved(): Theme {
  try {
    const value = localStorage.getItem(KEY);
    return value === 'light' || value === 'dark' ? value : 'auto';
  } catch { return 'auto'; }
}

class Choice {
  value = $state<Theme>(saved());

  /** src/app.html applies the saved choice before the first paint. */
  set = (theme: Theme) => {
    this.value = theme;
    if (theme === 'auto') delete document.documentElement.dataset.theme;
    else document.documentElement.dataset.theme = theme;
    try { localStorage.setItem(KEY, theme); } catch { /* The choice then lasts until the reload. */ }
  };
}
export const theme = new Choice();
