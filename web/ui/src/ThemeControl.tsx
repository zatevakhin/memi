import { useState } from 'react';

type ThemeChoice = 'auto' | 'light' | 'dark';
declare global {
  interface Window {
    memiTheme: { readonly choice: ThemeChoice; set(value: ThemeChoice): void };
  }
}

export function ThemeControl() {
  const [choice, setChoice] = useState(window.memiTheme.choice);
  return <label className="theme">Theme
    <select value={choice} onChange={(event) => {
      window.memiTheme.set(event.currentTarget.value as ThemeChoice);
      setChoice(window.memiTheme.choice);
    }}>
      <option value="auto">Auto</option>
      <option value="light">Light</option>
      <option value="dark">Dark</option>
    </select>
  </label>;
}
