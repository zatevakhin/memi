<script lang="ts">
  import type { Snippet } from 'svelte';
  import { to } from '../address';
  // A page of an empty store: what would be here. Home says how to begin.
  let { title, line, children }: { title: string; line: string; children?: Snippet } = $props();
</script>

<div class="nothing">
  <h1>{title}</h1>
  <p class="quiet">{line}</p>
  <a href={to.home}>How to write the first record</a>
  {@render children?.()}
</div>

<style>
  .nothing { max-width: 560px; margin: 8vh auto 0; display: flex; flex-direction: column; align-items: flex-start; gap: 8px; }
</style>
