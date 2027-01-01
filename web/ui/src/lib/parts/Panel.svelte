<script lang="ts">
  import { onMount } from 'svelte';
  import { to } from '../address';
  import { place } from '../place.svelte';
  import { searches } from '../search/searches.svelte';
  import ServerDetails from '../status/ServerDetails.svelte';
  import Icon from './Icon.svelte';
  import RecordDetails from './RecordDetails.svelte';

  // What is open beside the page: a record, or else the status of the server.
  let { id }: { id: string | null } = $props();
  let panel: HTMLElement;
  let state = $state<string>();
  /** A record beside a search keeps to the scopes of that search. All of them are no limit. */
  const search = $derived(id && /^\/(search|views\/type)(\/|$)/.test(place.path) ? searches.at(place.path) : undefined);
  const selection = $derived(search && (search.selection.exclude_scopes || search.selection.scopes.join() !== '*') ? search.selection : undefined);

  onMount(() => {
    const opener = document.activeElement as HTMLElement | null;
    panel.focus({ preventScroll: true });
    return () => {
      if (opener?.isConnected && opener !== document.body) opener.focus({ preventScroll: true });
      else document.querySelector<HTMLElement>('main')?.focus({ preventScroll: true });
    };
  });
  // Another record starts at its top.
  $effect(() => { void id; panel.scrollTop = 0; });

  function key(event: KeyboardEvent) {
    // A menu, a popover or the search above the panel takes its Escape first.
    if (event.key !== 'Escape' || event.defaultPrevented || document.querySelector('[role="dialog"][data-state="open"], [role="menu"][data-state="open"]')) return;
    void place.closePanel();
  }
</script>

<svelte:window onkeydown={key} />

<div class="panel" role="dialog" aria-label={id ? 'Record' : 'Server'} tabindex="-1" bind:this={panel}>
  <div class="bar">
    {#if id && state === 'forgotten'}<h2>Forgotten record</h2>{:else if id}<a class="btn plain" href={to.node('record', id)}><Icon name="graph" />Show in Graph</a>{:else}<h2>Server</h2>{/if}
    <button class="btn plain icon" aria-label="Close" title="Close" onclick={place.closePanel}><Icon name="close" /></button>
  </div>
  {#if id}{#key `${id} ${JSON.stringify(selection)}`}<RecordDetails {id} {selection} bind:state />{/key}{:else}<ServerDetails />{/if}
</div>

<style>
  .panel {
    position: fixed; z-index: 20; top: var(--top); right: 0; bottom: 0; width: min(460px, 100%); overflow-y: auto; overscroll-behavior: contain;
    background: var(--panel); border-left: 1px solid var(--border-strong); box-shadow: var(--float);
  }
  .panel:focus { outline: none; }
  .bar { position: sticky; top: 0; z-index: 1; display: flex; justify-content: space-between; padding: 7px 10px 7px 8px; background: var(--panel); border-bottom: 1px solid var(--border); }
  h2 { padding: 3px 12px; }
  @media (max-width: 760px) { .panel { border-left: 0; } }
</style>
