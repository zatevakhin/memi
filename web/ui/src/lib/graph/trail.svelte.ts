/** The way from the store to what is shown. Going back to a step drops the ones after it. */
export type Step = { path: string; label: string };

class Trail {
  steps = $state.raw<Step[]>([]);

  visit(root: Step, step?: Step) {
    const known = this.steps[0]?.path === root.path ? this.steps : [root];
    if (!step) { this.steps = [root]; return; }
    const at = known.findIndex(({ path }) => path === step.path);
    this.steps = [root, ...known.slice(1, at < 0 ? undefined : at), step];
  }
}
export const trail = new Trail();
