import { privacy } from '../privacy.svelte';

/** The way from the store to what is shown. Going back to a step drops the ones after it. */
export type Step = { path: string; label: string };

class Trail {
  #steps = $state.raw<Step[]>([]);
  #revision = $state(-1);
  get steps() { return this.#revision === privacy.revision ? this.#steps : []; }

  visit(root: Step, step?: Step) {
    const previous = this.steps;
    const known = previous[0]?.path === root.path ? previous : [root];
    this.#revision = privacy.revision;
    if (!step) { this.#steps = [root]; return; }
    const at = known.findIndex(({ path }) => path === step.path);
    this.#steps = [root, ...known.slice(1, at < 0 ? undefined : at), step];
  }
}
export const trail = new Trail();
