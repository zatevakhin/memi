<script lang="ts">
  import { Attention } from '../lib/home/attention.svelte';
  import Changes from '../lib/home/Changes.svelte';
  import Contents from '../lib/home/Contents.svelte';
  import FirstRecord from '../lib/home/FirstRecord.svelte';
  import NeedsAttention from '../lib/home/NeedsAttention.svelte';
  import PinnedView from '../lib/home/PinnedView.svelte';
  import { Still } from '../lib/hold.svelte';
  import { live } from '../lib/live.svelte';
  import { palette } from '../lib/palette.svelte';
  import Icon from '../lib/parts/Icon.svelte';
  import PrivacyNotice from '../lib/parts/PrivacyNotice.svelte';
  import Trouble from '../lib/parts/Trouble.svelte';
  import { pins } from '../lib/pins.svelte';
  import ServerSection from '../lib/status/ServerSection.svelte';
  import { status } from '../lib/status/status.svelte';
  import { catalog, isEmpty, overview, stats } from '../lib/store.svelte';

  overview.use();
  stats.use();
  const attention = new Attention();
  // The page appears whole: parts that came one after the other would push each other around.
  const ready = $derived(overview.value && catalog.value && (stats.value || stats.error) && attention.ready && status.ready && live.status !== 'waiting');
  // One for each column: what stands above must not push what the reader is on.
  const [main, side] = [new Still(), new Still()];
  const apple = /Mac|iPhone|iPad/.test(navigator.platform);
</script>

{#if !ready || !overview.value}<Trouble read={overview.error ? overview : catalog} />
{:else if isEmpty()}<FirstRecord />
{:else}
  <h1 class="unseen">Home</h1>
  <button class="search" onclick={() => { palette.open = true; }}><Icon name="search" size={18} /><span class="trunc">Search records, entities, types and views</span><kbd>{apple ? '⌘K' : 'Ctrl K'}</kbd></button>
  <PrivacyNotice warnings={overview.value.warnings} row />
  <div class="narrow"><ServerSection brief /></div>
  <div class="columns">
    <div class="main" {@attach main.guard}>
      <Changes still={main} short={pins.names.length > 0} />
      {#each pins.names as pin (pin)}<PinnedView {pin} still={main} />{/each}
    </div>
    <div class="side" {@attach side.guard}><div class="wide"><ServerSection /></div><NeedsAttention {attention} still={side} /><Contents overview={overview.value} states={stats.value?.states ?? {}} still={side} /></div>
  </div>
{/if}

<style>
  .search {
    display: flex; align-items: center; gap: 12px; width: 100%; height: 46px; padding: 0 16px; text-align: left; font-size: 15px;
    color: var(--muted); background: var(--panel); border: 1px solid var(--field-border); border-radius: var(--r);
  }
  .search:hover { box-shadow: var(--pop); }
  kbd { margin-left: auto; font: 12.5px var(--font); white-space: nowrap; }
  .columns { display: grid; grid-template-columns: minmax(0, 1fr) 300px; gap: 36px 64px; margin-top: 32px; align-items: start; }
  .main, .side { display: flex; flex-direction: column; gap: 36px; min-width: 0; }
  .side { gap: 28px; }
  /* Less the room it keeps for a problem. */
  .wide { margin-bottom: -12px; }
  .narrow { display: none; }
  @media (max-width: 1100px) { .columns { grid-template-columns: minmax(0, 1fr) 250px; column-gap: 40px; } }
  @media (max-width: 760px) { .columns { grid-template-columns: minmax(0, 1fr); margin-top: 24px; } kbd, .wide { display: none; } .narrow { display: block; } }
</style>
