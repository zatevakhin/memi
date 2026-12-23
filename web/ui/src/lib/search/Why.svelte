<script lang="ts">
  import type { Match } from '../types';
  import { reasonsOf } from './why';
  // Why one result ranks where it does: words and a bar for its share; the numbers when asked for.
  let { match, without }: { match: Match; without: string[] } = $props();
  const reasons = $derived(reasonsOf(match, without));
  const most = $derived(Math.max(...reasons.map((reason) => reason.part ?? 0), 0.0001));
  const three = (value: number) => value.toFixed(3);
  let numbers = $state(false);
</script>

<div class={['why', { numbers }]}>
  <dl>
    {#each reasons as { name, says, part, numbers: behind } (name)}
      <dt>{name}</dt>
      <dd class={{ quiet: !part }}>{says}{#if numbers && behind}<span class="quiet small behind">{behind}</span>{/if}</dd>
      <dd class="share">
        {#if numbers}{#if part === null}<span class="quiet" title="It took no part">none</span>{:else}{three(part)}{/if}
        {:else if part}<span class="bar" style:width="{Math.max(2, (part / most) * 100)}%"></span>{/if}
      </dd>
    {/each}
    {#if numbers}<dt>Score</dt><dd></dd><dd class="share total">{three(match.score)}</dd>{/if}
  </dl>
  <button class="btn link small" aria-expanded={numbers} onclick={() => { numbers = !numbers; }}>{numbers ? 'Hide the numbers' : 'Numbers'}</button>
</div>

<style>
  .why { padding: 4px 0 2px; font-size: 13px; max-width: 620px; }
  dl { display: grid; grid-template-columns: 86px minmax(0, 1fr) 110px; gap: 5px 14px; align-items: baseline; margin-bottom: 6px; }
  dt { color: var(--muted); }
  .behind { display: block; }
  .bar { display: block; height: 4px; border-radius: 2px; background: var(--accent); transform: translateY(-3px); }
  .share { font-variant-numeric: tabular-nums; }
  .numbers .share { text-align: right; }
  .total { font-weight: 600; }
  @media (max-width: 760px) { dl { grid-template-columns: 76px minmax(0, 1fr) 56px; column-gap: 10px; } }
</style>
