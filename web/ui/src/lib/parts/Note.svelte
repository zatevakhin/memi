<script lang="ts">
  import type { Snippet } from 'svelte';
  import Icon, { type IconName } from './Icon.svelte';
  // A status in one line: an icon and what it says.
  let { tone, children }: { tone: 'ok' | 'warn' | 'bad'; children: Snippet } = $props();
  const icons: Record<typeof tone, IconName> = { ok: 'check', warn: 'warning', bad: 'error' };
</script>

<span class="note {tone}"><Icon name={icons[tone]} /><span>{@render children()}</span></span>

<style>
  .note { display: inline-flex; align-items: flex-start; gap: 6px; min-width: 0; }
  .note > :global(svg) { margin-top: 2px; }
  .ok > :global(svg) { color: var(--ok); }
  .warn > :global(svg) { color: var(--warn); }
  .bad > :global(svg) { color: var(--bad); }
</style>
