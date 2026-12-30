<script lang="ts">
  import { untrack } from 'svelte';
  import { to } from '../address';
  import { Hold, type Still } from '../hold.svelte';
  import Icon from '../parts/Icon.svelte';
  import Note from '../parts/Note.svelte';
  import Waiting from '../parts/Waiting.svelte';
  import { status } from '../status/status.svelte';
  import type { Attention } from './attention.svelte';
  let { attention, still }: { attention: Attention; still: Still } = $props();
  const list = new Hold(() => (attention.ready ? attention.found : undefined), (one) => one.check, untrack(() => still));
  const serverProblem = $derived([status.server, status.embeddings].some((line) => line?.tone === 'warn' || line?.tone === 'bad'));
</script>

<section aria-labelledby={list.rows.length ? 'attention' : undefined}>
  <div class="heading">
    {#if list.rows.length}<h2 id="attention">Needs attention</h2>
    {:else if !attention.failed && !list.waiting && !serverProblem}<p class="quiet"><Note tone="ok">Nothing needs attention</Note></p>{/if}
    <Waiting {list} />
  </div>
  {#if list.rows.length}
    <ul>
      {#each list.rows as { check, tone, count, text, detail } (check)}
        <li>
          <a href={to.list('check', check)}>
            <span class={tone}><Icon name={tone === 'bad' ? 'error' : tone === 'warn' ? 'warning' : 'copy'} /></span>
            <span><strong>{count}</strong> {text}{#if detail}<span class="quiet small detail wrap">{detail}</span>{/if}</span>
          </a>
        </li>
      {/each}
    </ul>
  {/if}
  {#if attention.failed}<p><Note tone="bad">Not all checks could be read: {attention.failed.error?.message}</Note></p>{/if}
</section>

<style>
  .heading { display: flex; align-items: center; justify-content: space-between; gap: 8px; min-height: 24px; }
  ul { margin: 4px -10px 0; }
  a { display: flex; align-items: flex-start; gap: 10px; padding: 6px 10px; border-radius: var(--r); color: var(--text); }
  a:hover { background: var(--hover); text-decoration: none; }
  a > span:first-child { margin-top: 2px; }
  strong { font-weight: 600; }
  .warn { color: var(--warn); }
  .bad { color: var(--bad); }
  .quiet { color: var(--muted); }
  .detail { display: block; }
</style>
