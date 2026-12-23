/** True once a new answer has been waited for longer than a reader would take for at once. */
export class Late {
  #late = $state(false);
  constructor(private looking: () => boolean, after = 120) {
    $effect(() => {
      if (!this.looking()) { this.#late = false; return; }
      const timer = setTimeout(() => { this.#late = true; }, after);
      return () => clearTimeout(timer);
    });
  }
  get now() { return this.#late && this.looking(); }
}
