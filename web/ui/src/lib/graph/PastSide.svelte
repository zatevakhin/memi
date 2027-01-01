<script lang="ts">
  import { to } from '../address';
  import Icon from '../parts/Icon.svelte';
  import Mark from '../parts/Mark.svelte';
  import PrivacyLabel from '../parts/PrivacyLabel.svelte';
  import type { ScopeRequest } from '../scopes';
  import Trouble from '../parts/Trouble.svelte';
  import When from '../parts/When.svelte';
  import { Read } from '../read.svelte';
  import { names } from '../store.svelte';
  import { readPast, type MemberPicture, type Neighbour, type Past } from './member';
  // The neighbours in one state that is not current. They are asked for when somebody opens the list.
  let { member, past, selection, open, ontoggle }: { member: MemberPicture; past: Past; selection: ScopeRequest; open: boolean; ontoggle: () => void } = $props();
  const STEP = 100;
  let asked = $state(0);
  /** A list the picture has nothing of starts with its first ones. */
  const more = $derived(asked + (past.items.length ? 0 : STEP));
  // Read again with the picture, which waits while the reader is on it.
  const read = new Read(async () => (open ? { more, ...(await readPast(member, past, selection, names.types, more)) } : undefined), { paused: () => true })
    .use(() => JSON.stringify([open, more, past.count, selection, past.items.map((item) => item.id)]));
  /** The picture has the first ones at once. */
  const items = $derived.by(() => { const own = new Set(past.items.map((item) => item.id)); return [...past.items, ...(read.value?.items ?? []).filter((item) => !own.has(item.id))]; });
  const replaced = $derived(new Map(read.value?.replaced));
  const left = $derived(read.value?.left === false ? 0 : Math.max(0, past.count - items.length));
  const waiting = $derived(open && read.value?.more !== more);
  const titleOf = (one: Pick<Neighbour, 'record' | 'label'>) => (one.record ? names.title(one.record).title : one.label ?? 'Unavailable');
</script>

<section tabindex="-1" data-ties={past.id}>
  <h2><button aria-expanded={open} onclick={ontoggle}><span class={['chevron', { open }]}><Icon name="chevron" size={14} /></span>{past.state} <span class="count">{past.count}</span></button></h2>
  {#if open}
    <ul>
      {#each items as item (item.id)}
        {const now = $derived(replaced.get(item.id))}
        <li>
          <a href={to.node('record', item.id)} data-sveltekit-reset="false">{#if item.mark}<Mark name={item.mark} />{/if}<span class="trunc" title={titleOf(item)}>{titleOf(item)}</span><PrivacyLabel scope={item.scope} /></a>
          <p class="quiet small wrap">
            <span>{#if item.how.direction !== 'both'}<span aria-label={item.how.direction === 'out' ? 'to' : 'from'}>{item.how.direction === 'out' ? '\u2192' : '\u2190'}</span>{/if} {item.how.name}</span>
            {#if item.until}<span>ran out <When at={item.until} /></span>{/if}
            {#if item.reason}<span>{item.reason}</span>{/if}
          </p>
          {#if now}<p class="quiet small now">replaced by <a class="trunc" title={titleOf(now)} href={to.node('record', now.id)} data-sveltekit-reset="false">{titleOf(now)}</a><PrivacyLabel scope={now.scope} />{#if now.state !== 'live'}<span>{now.state}</span>{/if}</p>{/if}
        </li>
      {/each}
    </ul>
    {#if read.error || (waiting && left)}<Trouble {read} />
    {:else if left}<button class="btn link" onclick={() => { asked += STEP; }}>{Math.min(STEP, left)} more</button>{/if}
  {/if}
</section>

<style>
  section { margin-top: 12px; }
  section:focus { outline: none; }
  h2 { font-size: 13.5px; }
  h2 button { display: flex; align-items: center; gap: 6px; width: calc(100% + 20px); min-height: 32px; margin: 0 -10px; padding: 0 10px; border: 0; border-radius: var(--r); background: none; color: var(--muted); font: inherit; text-align: left; }
  h2 button:hover { background: var(--hover); }
  h2 .count { font-weight: 400; }
  .chevron.open { rotate: 90deg; }
  li { padding: 4px 0 8px; }
  li > a { display: flex; align-items: center; gap: 10px; min-height: 28px; color: var(--text); font-size: 13.5px; }
  li p { margin: 0 0 0 28px; }
  .now { display: flex; gap: 5px; white-space: nowrap; }
  li p:not(.now) > span + span::before { content: '\00b7'; margin: 0 5px 0 1px; }
</style>
