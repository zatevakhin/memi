<script lang="ts">
  import Icon, { type IconName } from '../parts/Icon.svelte';
  import type { Line } from './says';
  // One line about the server: quiet while all is well, and what is wrong below a problem.
  let { line }: { line: Line } = $props();
  const icons: Record<Line['tone'], IconName> = { ok: 'check', busy: 'auto', off: 'minus', warn: 'warning', bad: 'error' };
</script>

<span class="says {line.tone}"><Icon name={icons[line.tone]} /><span class="text">{line.text}{#if line.detail}<span class="quiet small trunc detail" title={line.detail}>{line.detail}</span>{/if}</span></span>

<style>
  .says { display: flex; align-items: flex-start; gap: 10px; color: var(--muted); min-width: 0; font-variant-numeric: tabular-nums; }
  .says > :global(svg) { margin-top: 2px; }
  .text { min-width: 0; }
  .detail { display: block; font-weight: 400; }
  .ok > :global(svg) { color: var(--ok); }
  .warn, .bad { color: var(--text); font-weight: 600; }
  .warn > :global(svg) { color: var(--warn); }
  .bad > :global(svg) { color: var(--bad); }
</style>
