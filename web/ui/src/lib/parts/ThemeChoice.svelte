<script lang="ts">
  import { DropdownMenu } from 'bits-ui';
  import { theme, themes, type Theme } from '../theme.svelte';
  import Icon from './Icon.svelte';
  const label = (value: Theme) => value[0].toUpperCase() + value.slice(1);
</script>

<DropdownMenu.Root>
  <DropdownMenu.Trigger class="btn plain icon" aria-label="Theme: {label(theme.value)}" title="Theme: {label(theme.value)}"><Icon name={theme.value} /></DropdownMenu.Trigger>
  <DropdownMenu.Portal>
    <DropdownMenu.Content class="popover menu" align="end" sideOffset={6}>
      <DropdownMenu.RadioGroup value={theme.value} onValueChange={(value) => theme.set(value as Theme)}>
        {#each themes as value (value)}
          <DropdownMenu.RadioItem {value} class="menu-item">
            <Icon name={value} />{label(value)}
            {#if theme.value === value}<span class="end"><Icon name="check" /></span>{/if}
          </DropdownMenu.RadioItem>
        {/each}
      </DropdownMenu.RadioGroup>
    </DropdownMenu.Content>
  </DropdownMenu.Portal>
</DropdownMenu.Root>
