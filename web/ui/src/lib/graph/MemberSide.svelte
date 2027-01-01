<script lang="ts">
  import { to } from '../address';
  import Mark from '../parts/Mark.svelte';
  import PrivacyLabel from '../parts/PrivacyLabel.svelte';
  import type { ScopeRequest } from '../scopes';
  import { place } from '../place.svelte';
  import RecordSaid from '../parts/RecordSaid.svelte';
  import { names } from '../store.svelte';
  import { keyName } from '../title';
  import type { MemberPicture, Neighbour } from './member';
  import PastSide from './PastSide.svelte';
  let { member, selection, open = $bindable() }: { member: MemberPicture; selection: ScopeRequest; open: string[] } = $props();
  const FIRST = 5;
  const middle = $derived(member.middle);
  const title = $derived(middle.record ? names.title(middle.record) : { title: middle.label ?? '', rest: '' });
  const own = $derived(middle.sort === 'record' ? member.known[0] : undefined);
  const toggle = (id: string) => { open = open.includes(id) ? open.filter((other) => other !== id) : [...open, id]; };
  const nameOf = (one: Neighbour) => (one.record ? names.title(one.record).title : one.label ?? 'Unavailable');
</script>

<div class="said">
  <p class="row quiet small">{#if middle.mark}<Mark name={middle.mark} />{/if}<span class="wrap">{[middle.mark, middle.scope].filter(Boolean).join(', ')}</span></p>
  {#if own}<RecordSaid record={own} called={member.called} heading="h1" brief />
  {:else}
    <h1 class="wrap">{title.title}</h1>
    {#if middle.sort === 'entity'}
      {#if middle.key && middle.key !== title.title}<p><code class="quiet wrap">{middle.key}</code></p>{/if}
      {#if middle.aliases.length}<p class="quiet small wrap">Also {middle.aliases.map(keyName).join(', ')}</p>{/if}
      {#if middle.description}<p class="wrap">{middle.description}</p>{/if}
    {:else if title.rest}<p class="wrap quiet">{title.rest}</p>{/if}
  {/if}
  {#if middle.sort === 'entity'}{#each member.known as record (record.id)}<div class="known"><RecordSaid {record} called={member.called} brief /></div>{/each}{/if}
  {#if middle.sort === 'record'}<a href={place.recordHref(middle.id)} data-sveltekit-reset="false">History and details</a>
  {:else if middle.key}<a href={to.entity(middle.key)}>{middle.uses === 1 ? 'Its page, 1 record' : `Its page, ${middle.uses ?? 0} records`}</a>{/if}
</div>
{#each member.bunches as bunch, n (bunch.id)}
  {const all = $derived(open.includes(bunch.id))}
  <section id="ties-{n}" tabindex="-1" data-ties={bunch.id}>
    <h2><span aria-label={bunch.direction === 'out' ? 'to' : bunch.direction === 'in' ? 'from' : undefined}>{bunch.direction === 'out' ? '\u2192' : bunch.direction === 'in' ? '\u2190' : ''}</span> {bunch.name} <span class="count">{bunch.items.length}</span></h2>
    <ul>
      {#each all ? bunch.items : bunch.items.slice(0, FIRST) as item (item.id)}
        <li>
          {#if item.mark}<a href={to.node(item.sort, item.id)} data-sveltekit-reset="false"><Mark name={item.mark} /><span class="trunc" title={nameOf(item)}>{nameOf(item)}</span><PrivacyLabel scope={item.scope} /></a>
          {:else}<span class="gone quiet">Unavailable <code>{item.id.slice(-8)}</code></span>{/if}
        </li>
      {/each}
    </ul>
    {#if bunch.items.length > FIRST}<button class="btn link" aria-expanded={all} onclick={() => toggle(bunch.id)}>{all ? 'Fewer' : `${bunch.items.length - FIRST} more`}</button>{/if}
  </section>
{:else}{#if !member.past.length}<p class="quiet">No connections</p>{/if}{/each}
{#if member.beyond && middle.key}<p><a href={to.list('entity', middle.key)}>{member.beyond} more records mention it</a></p>{/if}
{#if member.past.length}<div class="past">{#each member.past as past (past.id)}<PastSide {member} {past} {selection} open={open.includes(past.id)} ontoggle={() => toggle(past.id)} />{/each}</div>{/if}

<style>
  .said { display: flex; flex-direction: column; gap: 12px; align-items: stretch; }
  .said p { margin: 0; }
  .said > a { font-size: 13px; }
  .known { display: flex; flex-direction: column; gap: 12px; }
  .known :global(.title) { font-size: 14px; }
  h1 { font-size: 17px; line-height: 1.35; }
  h2 { font-size: 13.5px; }
  h2 .count { font-weight: 400; }
  p { margin-top: 8px; }
  section { margin-top: 20px; }
  section:focus { outline: none; }
  ul { margin: 0 -10px; }
  li a, .gone { display: flex; align-items: center; gap: 10px; min-height: 32px; padding: 0 10px; border-radius: var(--r); color: var(--text); font-size: 13.5px; }
  .gone { color: var(--muted); }
  li a:hover { background: var(--hover); text-decoration: none; }
  .past { margin-top: 24px; }
</style>
