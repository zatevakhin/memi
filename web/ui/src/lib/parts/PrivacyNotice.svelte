<script lang="ts">
  import { privacy, type Privacy } from '../privacy.svelte';
  import type { Warning } from '../types';
  import Icon from './Icon.svelte';

  /** `row` is for Home: one quiet line as wide as the search it stands below. */
  let { warnings, row = false }: { warnings?: Warning[]; row?: boolean } = $props();
  const counts = $derived(warnings?.find((one) => one.code === 'privacy')?.counts);
  const omitted = $derived((['private', 'confidential'] as const).filter((level) => counts?.[level]));
  const group = (level: Privacy) => `${counts?.[level]} ${level} ${counts?.[level] === 1 ? 'scope' : 'scopes'}`;
  const show = () => privacy.set(omitted[omitted.length - 1]);
</script>

{#if omitted.length && row}
  <button class="row across" onclick={show}><Icon name="hidden" /><span>{#each omitted as level, n (level)}{n ? ' and ' : ''}<strong>{group(level)}</strong>{/each} not shown</span><span class="show">Show</span></button>
{:else if omitted.length}
  <div class="notice"><button class="btn" onclick={show}>{omitted.map(group).join(' and ')} not searched. Show them</button></div>
{/if}

<style>
  .notice { margin-bottom: 14px; }
  .btn { white-space: normal; text-align: left; height: auto; min-height: 34px; padding-block: 4px; color: var(--accent); }
  .across {
    width: 100%; min-height: 34px; margin-top: 14px; padding: 6px 12px; text-align: left; font-size: 13px;
    color: var(--muted); background: var(--panel); border: 1px solid var(--border-strong); border-radius: var(--r); text-wrap: balance;
  }
  .across:hover { background: var(--hover); }
  strong { font-weight: 600; color: var(--text); white-space: nowrap; }
  .show { margin-left: auto; color: var(--accent); font-weight: 500; }
</style>
