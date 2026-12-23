<script lang="ts">
  import type { Read } from '../read.svelte';
  import Note from './Note.svelte';
  // What stands in for an answer that did not come. While it is only late, nothing: a page must not flicker.
  let { read }: { read: Read<unknown> } = $props();
  let late = $state(false);
  $effect(() => {
    const timer = setTimeout(() => { late = true; }, 400);
    return () => clearTimeout(timer);
  });
</script>

{#if read.error}
  <p class="trouble"><Note tone="bad">{read.error.message}</Note> <button class="btn link" onclick={read.again}>Try again</button></p>
{:else if late}
  <p class="trouble quiet" role="status">Loading</p>
{/if}

<style>.trouble { display: flex; gap: 12px; align-items: baseline; padding: 8px 0; }</style>
