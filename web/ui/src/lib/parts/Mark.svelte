<script lang="ts">
  import { names, type MarkOf } from '../store.svelte';
  // The badge of a type, kind or entity type, or `of` a scope or state. Its name always stands beside it.
  let { name, of, size = 18 }: { name: string; of?: MarkOf; size?: number } = $props();
  const mark = $derived(names.mark(name, of));
</script>

<span class="mark" aria-hidden="true" style:--c="var(--mark-{mark.slot})" style:--s="{size}px" style:--f={mark.letter.length > 1 ? 0.5 : 0.6}>{mark.letter}</span>

<style>
  .mark {
    display: inline-grid; place-items: center; flex: none; width: var(--s); height: var(--s); border-radius: var(--r-s);
    background: var(--c); color: var(--mark-ink); font-size: calc(var(--s) * var(--f)); font-weight: 600; line-height: 1; letter-spacing: -0.02em;
  }
</style>
