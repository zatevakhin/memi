import { describe, expect, it, vi } from 'vitest';
import html from '../index.html?raw';

const bootstrap = html.match(/<script>([\s\S]*?)<\/script>/)?.[1];

function start(saved: string | null, dark: boolean) {
  const change = vi.fn();
  const system = { matches: dark, addEventListener: change };
  const root = { dataset: { theme: '' }, style: { colorScheme: '' } };
  const storage = { getItem: vi.fn(() => saved), setItem: vi.fn() };
  const window = {} as Window;
  new Function('matchMedia', 'document', 'localStorage', 'window', bootstrap!)(
    () => system, { documentElement: root }, storage, window,
  );
  return {
    root, storage, theme: window.memiTheme,
    setSystem: (matches: boolean) => { system.matches = matches; change.mock.calls[0][1](); },
  };
}

describe('theme bootstrap', () => {
  it.each([null, 'auto', 'invalid', 'DARK'])('uses Auto for %s', (saved) => {
    const { theme, root, setSystem } = start(saved, true);
    expect(theme.choice).toBe('auto');
    expect(root.style.colorScheme).toBe('dark');
    setSystem(false);
    expect(root.dataset.theme).toBe('light');
    expect(root.style.colorScheme).toBe('light');
  });

  it.each(['light', 'dark'])('gives saved %s precedence', (saved) => {
    const { theme, root, storage, setSystem } = start(saved, saved === 'light');
    expect(root.dataset.theme).toBe(saved);
    setSystem(saved === 'dark');
    setSystem(saved === 'light');
    expect(root.dataset.theme).toBe(saved);
    theme.set('auto');
    expect(storage.setItem).toHaveBeenCalledWith('memi.theme', 'auto');
    expect(root.dataset.theme).not.toBe(saved);
  });
});
