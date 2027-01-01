<script lang="ts">
  import { Popover } from 'bits-ui';
  import { place } from '../place.svelte';
  import { privacy } from '../privacy.svelte';

  let open = $state(false);
  const omitted = $derived(privacy.omitted);
  const says = $derived(omitted.length ? `${omitted.map((one) => one.says).join(' and ')} not searched` : undefined);
</script>

<Popover.Root bind:open>
  <!-- The title also tells a screen reader what the dot means. -->
  <Popover.Trigger class={['btn plain privacy-choice', { active: privacy.level !== 'normal', omits: says }]} title={says}>Privacy</Popover.Trigger>
  <Popover.Portal>
    <Popover.Content class={['popover privacy-options', { short: place.path === '/' }]} align="end" sideOffset={6} collisionPadding={8} aria-label="Privacy">
      <label><input type="checkbox" checked={privacy.level !== 'normal'} onchange={(event) => privacy.set(event.currentTarget.checked ? 'private' : 'normal')} /> Show private</label>
      <label><input type="checkbox" checked={privacy.level === 'confidential'} onchange={(event) => privacy.set(event.currentTarget.checked ? 'confidential' : 'private')} /> Show confidential</label>
      <p class="quiet small">Applies to this tab, not access to the store.</p>
      {#if says}<button class="btn link omitted" onclick={() => { open = false; privacy.show(omitted); }}><span><span class="quiet">{says}.</span> Show them</span></button>{/if}
    </Popover.Content>
  </Popover.Portal>
</Popover.Root>

<style>
  :global(.privacy-choice.active) { color: var(--accent); background: var(--hover); }
  /* Takes no room. A border, because high contrast drops backgrounds. */
  :global(.privacy-choice) { position: relative; }
  :global(.privacy-choice.omits)::after { content: ''; position: absolute; top: 5px; right: 4px; border: 3px solid var(--accent); border-radius: 50%; }
  :global(.privacy-options) { display: grid; gap: 4px; padding: 10px 12px; }
  label { display: flex; align-items: center; gap: 8px; min-height: 32px; }
  p { margin: 4px 0 0; }
  /* As wide as the rest, so that the menu keeps its width. */
  .omitted { width: 0; min-width: 100%; justify-content: flex-start; min-height: 32px; margin-top: 6px; padding-top: 8px; border-top: 1px solid var(--border); border-radius: 0; white-space: normal; text-align: left; }
  /* On Home the open menu ends above the row that says what is not shown. */
  @media (min-width: 761px) {
    :global(.privacy-options.short) { gap: 0; padding-block: 6px; }
    :global(.privacy-options.short) label { min-height: 24px; }
    :global(.privacy-options.short) p { margin-top: 2px; }
  }
</style>
