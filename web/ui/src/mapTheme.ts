import { useEffect, useState } from 'react';

export type Resolved = 'light' | 'dark';

/** The theme the document resolved before first paint (`data-theme`), kept in step with the shell. */
export function useResolvedTheme(): Resolved {
  const read = () => document.documentElement.dataset.theme === 'dark' ? 'dark' : 'light';
  const [theme, setTheme] = useState<Resolved>(read);
  useEffect(() => {
    const observer = new MutationObserver(() => setTheme(read()));
    observer.observe(document.documentElement, { attributes: true, attributeFilter: ['data-theme'] });
    setTheme(read());
    return () => observer.disconnect();
  }, []);
  return theme;
}

/** The resolved colour of a theme token, e.g. `rgb(34, 34, 34)` for `text`; the token itself is `light-dark()`. */
export function token(name: string) {
  const probe = document.createElement('span');
  probe.style.color = `var(--${name})`;
  document.body.append(probe);
  const color = getComputedStyle(probe).color;
  probe.remove();
  return color;
}
