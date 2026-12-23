import { untrack } from 'svelte';

/** A finger gives no sign before it taps, so without a mouse every list always holds still. */
const touch = typeof matchMedia === 'function' && matchMedia('(hover: none)').matches;

/** Whether the pointer or the keyboard focus is on the element that has the guard, or could be at any time. */
export class Still {
  #over = $state(false);
  #focused = $state(false);
  held = $derived(touch || this.#over || this.#focused);

  /** `{@attach still.guard}` on the element that holds the lists. */
  guard = (element: HTMLElement) => {
    const enter = (event: PointerEvent) => { if (event.pointerType === 'mouse') this.#over = true; };
    const leave = () => { this.#over = false; };
    const focus = (event: FocusEvent) => { this.#focused = (event.target as Element).matches(':focus-visible'); };
    // Afterwards, because removing the focused row says so too, in the middle of an update.
    const blur = (event: FocusEvent) => { if (!element.contains(event.relatedTarget as Node | null)) queueMicrotask(() => { this.#focused = false; }); };
    element.addEventListener('pointerenter', enter);
    element.addEventListener('pointerleave', leave);
    element.addEventListener('focusin', focus);
    element.addEventListener('focusout', blur);
    return () => {
      element.removeEventListener('pointerenter', enter);
      element.removeEventListener('pointerleave', leave);
      element.removeEventListener('focusin', focus);
      element.removeEventListener('focusout', blur);
    };
  };
}

/**
 * How many changes lead from the rows shown to the next ones: rows that came, went or moved. In a list that
 * is cut off, the row a new one pushes out at the end is no change of its own, nor is the one that moves up
 * into the place of a row that went.
 */
export function changesBetween(shown: string[], next: string[]) {
  const [before, after] = [new Set(shown), new Set(next)];
  const came = next.filter((key) => !before.has(key)).length;
  const gone = shown.filter((key) => !after.has(key)).length;
  const atEnd = (keys: string[], others: Set<string>) => { let n = 0; while (n < keys.length && !others.has(keys[keys.length - 1 - n])) n++; return n; };
  if (came || gone) return Math.max(came, gone, came + gone - Math.min(atEnd(shown, after), came) - Math.min(atEnd(next, before), gone));
  return next.some((key, at) => key !== shown[at]) ? 1 : 0;
}

/**
 * A list that does not move under the reader. While the pointer or the keyboard focus is on it, rows keep
 * their places and only their contents follow; what else changed is counted and shown afterwards. Lists that
 * stand above each other share one `Still`, or the upper would push the lower away. `latest` gives nothing
 * until there is an answer; the first one is shown at once.
 */
export class Hold<T> {
  #rows = $state.raw<T[]>();

  constructor(private latest: () => T[] | undefined, private key: (row: T) => string, private still = new Still()) {
    this.#rows = untrack(latest);
    $effect.pre(() => {
      const next = this.latest();
      if (!this.still.held || !untrack(() => this.#rows)) this.#rows = next;
    });
  }

  rows = $derived.by(() => {
    const latest = this.latest() ?? [];
    if (!this.still.held || !this.#rows) return latest;
    const now = new Map(latest.map((row) => [this.key(row), row]));
    return this.#rows.map((row) => now.get(this.key(row)) ?? row);
  });

  waiting = $derived.by(() => {
    const latest = this.latest();
    return this.still.held && this.#rows && latest ? changesBetween(this.#rows.map(this.key), latest.map(this.key)) : 0;
  });

  apply = () => { this.#rows = this.latest(); };

  guard = (element: HTMLElement) => this.still.guard(element);
}
