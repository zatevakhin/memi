<script lang="ts">
  import { privacy, type Privacy } from '../privacy.svelte';
  import type { Warning } from '../types';

  let { warnings }: { warnings?: Warning[] } = $props();
  const counts = $derived(warnings?.find((one) => one.code === 'privacy')?.counts);
  const omitted = $derived((['private', 'confidential'] as const).filter((level) => counts?.[level]));
  const group = (level: Privacy) => `${counts?.[level]} ${level} ${counts?.[level] === 1 ? 'scope' : 'scopes'}`;
</script>

{#if omitted.length}
  <div class="notice"><button class="btn" onclick={() => privacy.set(omitted[omitted.length - 1])}>{omitted.map(group).join(' and ')} not searched. Show them</button></div>
{/if}

<style>
  .notice { margin-bottom: 14px; }
  button { white-space: normal; text-align: left; height: auto; min-height: 34px; padding-block: 4px; color: var(--accent); }
</style>
