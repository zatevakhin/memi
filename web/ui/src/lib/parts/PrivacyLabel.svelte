<script lang="ts">
  import { names } from '../store.svelte';
  import type { Privacy } from '../privacy.svelte';
  let { scope, level }: { scope?: string | null; level?: Privacy } = $props();
  const label = $derived(level ?? (scope == null ? undefined : names.scopePrivacy.get(scope)));
</script>

{#if label && label !== 'normal'}<span class="privacy-label">{label}</span>{/if}

<style>
  .privacy-label { display: inline-block; vertical-align: baseline; padding: 0 5px; border: 1px solid var(--border-strong); border-radius: var(--r-s); color: var(--text); font-size: 11px; font-weight: 500; line-height: 1.5; white-space: nowrap; }
</style>
