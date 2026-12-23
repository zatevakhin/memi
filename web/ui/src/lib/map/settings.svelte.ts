export const projections = ['pca', 'umap'] as const;
export const groupings = ['type', 'scope', 'state'] as const;
export type Mode = (typeof projections)[number];
export type Grouping = (typeof groupings)[number];

const saved = <T extends string>(name: string, known: readonly T[]): T => {
  try {
    const value = localStorage.getItem(`memi.map.${name}`) as T;
    return known.includes(value) ? value : known[0];
  } catch { return known[0]; }
};
const save = (name: string, value: string) => { try { localStorage.setItem(`memi.map.${name}`, value); } catch { /* It then lasts until the reload. */ } };
const switches = ['on', 'off'] as const;
const offFirst = ['off', 'on'] as const;

/** How this browser shows the Map. A value that is missing or unknown is the first of its list. */
class Settings {
  #projection = $state<Mode>(saved('projection', projections));
  #color = $state<Grouping>(saved('color', groupings));
  #labels = $state(saved('labels', switches) === 'on');
  #live = $state(saved('live', switches) === 'on');
  #past = $state(saved('past', offFirst) === 'on');

  get projection() { return this.#projection; }
  set projection(value) { this.#projection = value; save('projection', value); }
  get color() { return this.#color; }
  set color(value) { this.#color = value; save('color', value); }
  get labels() { return this.#labels; }
  set labels(value) { this.#labels = value; save('labels', value ? 'on' : 'off'); }
  get live() { return this.#live; }
  set live(value) { this.#live = value; save('live', value ? 'on' : 'off'); }
  /** Whether records that are not current are shown. */
  get past() { return this.#past; }
  set past(value) { this.#past = value; save('past', value ? 'on' : 'off'); }
}
export const settings = new Settings();
