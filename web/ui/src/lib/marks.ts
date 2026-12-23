/**
 * A colour and a letter for every type, kind and entity type of a store, from their names alone. No name is
 * known here, `core` included.
 */

/** Colours of the palette, `--mark-0` to `--mark-9` in app.css. */
export const SLOTS = 10;

export type Mark = { slot: number; letter: string };

/** FNV-1a over UTF-16 units: the same slot for a name in every browser. */
export function slotOf(name: string) {
  let hash = 0x811c9dc5;
  for (let i = 0; i < name.length; i++) hash = Math.imul(hash ^ name.charCodeAt(i), 0x01000193);
  return (hash >>> 0) % SLOTS;
}

const byName = (a: string, b: string) => (a < b ? -1 : a > b ? 1 : 0);
const characters = (name: string) => Array.from(name).filter((c) => /[\p{L}\p{N}]/u.test(c));
const first = (name: string) => (characters(name)[0] ?? '?').toUpperCase();

/** A mark for a name the catalog does not list (yet). */
export const looseMark = (name: string): Mark => ({ slot: slotOf(name), letter: first(name) });

/**
 * Kinds and types come first, because they mark the records, then entity types; each in name order. A name
 * takes the slot of its hash, or the next free one. When every slot is taken a new round starts, so colours
 * are shared evenly. The letter is the first of the name; names of one colour with the same first letter get
 * a second one, the first that tells them apart.
 */
export function assignMarks(records: Iterable<string>, entities: Iterable<string> = []): Map<string, Mark> {
  const sorted = [...new Set([...[...records].sort(byName), ...[...entities].sort(byName)])];
  const marks = new Map<string, Mark>();
  let taken = new Set<number>();
  for (const name of sorted) {
    if (taken.size === SLOTS) taken = new Set();
    let slot = slotOf(name);
    while (taken.has(slot)) slot = (slot + 1) % SLOTS;
    taken.add(slot);
    marks.set(name, { slot, letter: '' });
  }
  for (let slot = 0; slot < SLOTS; slot++) {
    const sharing = sorted.filter((name) => marks.get(name)!.slot === slot);
    const used = new Set<string>();
    for (const name of sharing) {
      const letter = first(name);
      const alone = sharing.every((other) => other === name || first(other) !== letter);
      const seconds = characters(name).slice(1).map((c) => letter + c.toLowerCase());
      const digits = Array.from({ length: 100 }, (_, n) => letter + (n + 2));
      const choice = alone ? letter : [...seconds, ...digits].find((text) => !used.has(text))!;
      used.add(choice);
      marks.get(name)!.letter = choice;
    }
  }
  return marks;
}
