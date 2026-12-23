<script lang="ts">
  import { ago, clock, exact } from '../time.svelte';
  let { at }: { at: string } = $props();
</script>

<time datetime={at} title={exact(at)}>{ago(at, clock.now)}</time>

<style>time { white-space: nowrap; font-variant-numeric: tabular-nums; }</style>
