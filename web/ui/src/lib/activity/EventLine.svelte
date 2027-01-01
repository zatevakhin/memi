<script lang="ts">
  import { to } from '../address';
  import Mark from '../parts/Mark.svelte';
  import PrivacyLabel from '../parts/PrivacyLabel.svelte';
  import { place } from '../place.svelte';
  import { catalog, names } from '../store.svelte';
  import { clockTime, exact } from '../time.svelte';
  import { titleOfSubject, type Event } from './happened';
  // One event; the whole line opens what it is about.
  let { event, scoped }: { event: Event; scoped: boolean } = $props();
  const title = $derived(titleOfSubject(event, names.title));
  const other = $derived(event.other && titleOfSubject(event.other, names.title)?.title);
  const mark = $derived(event.record ? event.record.type ?? event.record.kind : event.entity?.key.split(':')[0]);
  const rest = $derived([event.tie && other && `${event.tie} ${other}`, event.detail, !event.tie && title?.rest].filter(Boolean).join(' · '));
  const href = $derived.by(() => {
    if (event.record) return place.recordHref(event.record.id);
    if (event.entity) return to.entity(event.entity.key);
    if (event.state) return to.list('state', event.state);
    const { sort, name } = event.definition ?? {};
    if (sort === 'package' && catalog.value?.packages?.some((one) => one.name === name)) return to.reference(name!);
    if (sort === 'view' && catalog.value?.views?.some((one) => one.name === name && one.scope === event.scope)) return to.view({ name: name!, scope: event.scope });
  });
</script>

{#snippet body()}
  <time class="quiet small" datetime={event.time} title={exact(event.time)}>{clockTime(event.time)}</time>
  <span class="says">
    <span class="trunc what">{event.what}</span>
    <span class="mark">{#if mark}<Mark name={mark} />{/if}</span>
    <span class="trunc about"><span class="title">{title?.title ?? event.name}</span><PrivacyLabel scope={event.scope} />{#if rest}<span class="quiet small rest">{rest}</span>{/if}</span>
    {#if scoped}<span class="trunc quiet small scope" title={event.scope}>{event.scope ?? ''}</span>{/if}
  </span>
{/snippet}

{#if href}<a class={['event', { scoped, here: event.record && place.record === event.record.id }]} {href} data-sveltekit-reset={event.record ? 'false' : undefined}>{@render body()}</a>
{:else}<div class={['event', { scoped }]}>{@render body()}</div>{/if}

<style>
  /* The list gives the times of all lines one column, as wide as the longest: 18:05 or 06:05 PM. */
  .event { display: grid; grid-column: 1 / -1; grid-template-columns: subgrid; align-items: baseline; padding: 6px 12px; border-radius: var(--r); color: var(--text); }
  .says { display: grid; grid-template-columns: 124px 18px minmax(0, 1fr); column-gap: 12px; align-items: baseline; }
  .scoped .says { grid-template-columns: 124px 18px minmax(0, 1fr) auto; }
  a.event:hover, .here { background: var(--hover); text-decoration: none; }
  time { font-variant-numeric: tabular-nums; white-space: nowrap; }
  .what { font-size: 13px; }
  .mark { align-self: center; }
  .title { font-weight: 500; }
  .rest { margin-left: 10px; }
  .scope { max-width: 190px; }
  @media (max-width: 760px) {
    .says { display: contents; }
    .event { grid-template-columns: 18px auto minmax(0, 1fr) auto; column-gap: 10px; padding: 7px 12px; }
    .mark { grid-area: 1 / 1 / 3; }
    .about { grid-area: 1 / 2 / 2 / 4; }
    time { grid-area: 1 / 4; }
    .what { grid-area: 2 / 2; font-size: 12.5px; }
    .scope { grid-area: 2 / 3 / 3 / 5; max-width: none; }
  }
</style>
