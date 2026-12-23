const KEY = 'memi.pins';

/** Names of the views pinned to Home, in this browser. Parameters are never saved. */
class Pins {
  names = $state.raw<string[]>(this.#saved());

  #saved(): string[] {
    try {
      const value: unknown = JSON.parse(localStorage.getItem(KEY) ?? '[]');
      return Array.isArray(value) ? value.filter((name) => typeof name === 'string') : [];
    } catch { return []; }
  }

  toggle = (name: string) => {
    this.names = this.names.includes(name) ? this.names.filter((other) => other !== name) : [...this.names, name];
    try { localStorage.setItem(KEY, JSON.stringify(this.names)); } catch { /* They then last until the reload. */ }
  };
}
export const pins = new Pins();
