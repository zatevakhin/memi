<script lang="ts">
  import { Select } from 'bits-ui';
  import Icon from './Icon.svelte';
  // One of a few known values. `Pick` is for many, which are found by typing.
  type Props = { id?: string; label: string; /** Shows the label in the button. */ inside?: boolean; value?: string; empty?: string; options: { value: string; title: string }[]; onchange: (value: string) => void };
  let { id, label, inside = false, value, empty = 'Choose', options, onchange }: Props = $props();
  const title = $derived(options.find((option) => option.value === value)?.title);
</script>

<Select.Root type="single" value={value ?? ''} onValueChange={(next) => { if (next && next !== value) onchange(next); }} items={options.map((option) => ({ value: option.value, label: option.title }))}>
  <Select.Trigger class="btn choose pick-trigger" {id} aria-label="{label}: {title ?? empty}">{#if inside}<span class="quiet">{label}</span>{/if}<span class={['trunc', { quiet: !title }]}>{title ?? empty}</span><Icon name="down" size={14} /></Select.Trigger>
  <Select.Portal>
    <Select.Content class="popover select-list" align="start" sideOffset={4} collisionPadding={8} aria-label={label}>
      <Select.Viewport>
        {#each options as option (option.value)}
          <Select.Item value={option.value} label={option.title} class="menu-item"><span class="trunc">{option.title}</span>{#if option.value === value}<span class="end"><Icon name="check" size={14} /></span>{/if}</Select.Item>
        {/each}
      </Select.Viewport>
    </Select.Content>
  </Select.Portal>
</Select.Root>

<style>
  :global(.select-list) { min-width: var(--bits-select-anchor-width); max-width: calc(100vw - 16px); max-height: min(60vh, 394px); overflow-y: auto; padding: 4px; }
</style>
