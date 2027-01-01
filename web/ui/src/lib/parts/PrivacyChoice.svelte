<script lang="ts">
  import { Popover } from 'bits-ui';
  import { place } from '../place.svelte';
  import { privacy } from '../privacy.svelte';
</script>

<Popover.Root>
  <Popover.Trigger class={['btn plain privacy-choice', { active: privacy.level !== 'normal' }]}>Privacy</Popover.Trigger>
  <Popover.Portal>
    <Popover.Content class={['popover privacy-options', { short: place.path === '/' }]} align="end" sideOffset={6} collisionPadding={8} aria-label="Privacy">
      <label><input type="checkbox" checked={privacy.level !== 'normal'} onchange={(event) => privacy.set(event.currentTarget.checked ? 'private' : 'normal')} /> Show private</label>
      <label><input type="checkbox" checked={privacy.level === 'confidential'} onchange={(event) => privacy.set(event.currentTarget.checked ? 'confidential' : 'private')} /> Show confidential</label>
      <p class="quiet small">Applies to this tab, not access to the store.</p>
    </Popover.Content>
  </Popover.Portal>
</Popover.Root>

<style>
  :global(.privacy-choice.active) { color: var(--accent); background: var(--hover); }
  :global(.privacy-options) { display: grid; gap: 4px; padding: 10px 12px; }
  label { display: flex; align-items: center; gap: 8px; min-height: 32px; }
  p { margin: 4px 0 0; }
  /* On Home the open menu ends above the row that says what is not shown. */
  @media (min-width: 761px) {
    :global(.privacy-options.short) { gap: 0; padding-block: 6px; }
    :global(.privacy-options.short) label { min-height: 24px; }
    :global(.privacy-options.short) p { margin-top: 2px; }
  }
</style>
