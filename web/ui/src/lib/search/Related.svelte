<script lang="ts">
  import { to } from '../address';
  import Icon from '../parts/Icon.svelte';
  import RecordLine from '../parts/RecordLine.svelte';
  import Trouble from '../parts/Trouble.svelte';
  import { namesIn } from '../entities';
  import { byId } from '../pages';
  import { place } from '../place.svelte';
  import { Read } from '../read.svelte';
  import { names } from '../store.svelte';
  import { keyName, named } from '../title';
  import type { Lead, Match, Memory } from '../types';
  // Records connected with the results. They did not match the query themselves, so they stand apart and have no rank.
  let { matches, open, onopen }: { matches: Match[]; open: boolean; onopen: (open: boolean) => void } = $props();
  const STEP = 20;
  let steps = $state(1);
  const all = $derived.by(() => {
    const ranked = new Set(matches.map((match) => match.id));
    const found = new Map<string, { lead: Lead; of: Match }>();
    for (const match of matches) for (const lead of match.leads ?? []) if (!ranked.has(lead.id) && !found.has(lead.id)) found.set(lead.id, { lead, of: match });
    return [...found.values()];
  });
  const leads = $derived(all.slice(0, steps * STEP));
  const read = new Read<{ records: Memory[]; called: [string, string | null][] }>(async () => {
    const records = open ? await byId(leads.map(({ lead }) => lead.id)) : [];
    return { records, called: await namesIn(records, names.types) };
  }).use(() => `${open} ${leads.map(({ lead }) => lead.id).join()}`);
  const called = $derived(new Map(read.value?.called));
  const known = $derived(new Map((read.value?.records ?? []).map((record) => [record.id, record])));
</script>

{#if leads.length}
  <section>
    <h2><button aria-expanded={open} onclick={() => onopen(!open)}><span class={['fold', { open }]}><Icon name="chevron" size={14} /></span>Connected with these results <span class="count">{all.length}</span></button></h2>
    {#if open}
      {#if !read.value?.records.length}<Trouble {read} />{/if}
      {#each leads as { lead, of } (lead.id)}
        {const record = $derived(known.get(lead.id))}
        {#if record}
          <RecordLine {record} {called} time={false}>
            {#snippet below()}
              <p class="small quiet">{#if lead.via === 'entity'}Also about <a href={to.entity(lead.entity)}>{keyName(lead.entity)}</a>, like{:else}{lead.direction === 'out' ? lead.relation : names.relations.get(lead.relation)?.inverse ?? lead.relation} {lead.direction === 'out' ? '\u2190' : '\u2192'}{/if} <a href={place.recordHref(of.id)} data-sveltekit-reset="false">{names.title(named(of)).title}</a></p>
            {/snippet}
          </RecordLine>
        {/if}
      {/each}
      {#if all.length > leads.length}<button class="btn link" onclick={() => { steps++; }}>{Math.min(STEP, all.length - leads.length)} more</button>{/if}
    {/if}
  </section>
{/if}

<style>
  section { margin-top: 28px; }
  h2 { font-size: 14px; margin: 0 -8px 4px; }
  h2 .count { font-weight: 400; }
  h2 button { display: flex; align-items: center; gap: 8px; min-height: 32px; padding: 0 10px 0 8px; border: 0; border-radius: var(--r); background: none; font-weight: 600; }
  h2 button:hover { background: var(--hover); }
  .fold { color: var(--muted); transition: transform 0.12s; }
  .fold.open { transform: rotate(90deg); }
  p { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
</style>
