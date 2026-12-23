<script lang="ts">
  // Changes a list holds back while the reader is on it (hold.svelte.ts).
  let { list }: { list: { waiting: number; apply: () => void } } = $props();
</script>

<span aria-live="polite">
  {#if list.waiting}<button class="btn link" onclick={list.apply}>{list.waiting} {list.waiting === 1 ? 'change' : 'changes'} waiting</button>{/if}
</span>
