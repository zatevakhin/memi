<script lang="ts" module>
  export type Option = { value: string; title: string; quiet?: string; mark?: string; count?: number };
  /** The first options and how many there are. */
  export type Options = { options: Option[]; total: number };
</script>

<script lang="ts">
  import { Command, Popover } from 'bits-ui';
  import { Late } from '../late.svelte';
  import Icon from './Icon.svelte';
  import Mark from './Mark.svelte';
  // Picks one of many by name. `find` answers for the text typed so far, best first; nothing typed gives the first ones.
  // `empty` is what nothing chosen means; without it something has to be chosen. `inside` shows the label in the button.
  type Props = { label: string; inside?: boolean; chosen?: string; mark?: string; empty?: string; find: (text: string) => Promise<Options>; onpick: (option: Option | undefined) => void; id?: string };
  let { label, inside = false, chosen, mark, empty, find, onpick, id }: Props = $props();
  let open = $state(false);
  let text = $state('');
  let found = $state.raw<Option[]>();
  let total = $state(0);
  let failed = $state('');
  let at = $state('');
  /** The text `found` answers. */
  let answered = $state<string>();
  const old = $derived(answered !== text.trim());
  const late = new Late(() => old, 400);
  /** Enter was pressed before the answer to this text. */
  let wanted: string | undefined;

  $effect(() => {
    if (!open) return;
    const asked = text.trim();
    let stale = false;
    wanted = undefined;
    const timer = setTimeout(async () => {
      try {
        const answer = await find(asked);
        if (stale) return;
        const { options } = answer;
        found = options;
        total = answer.total;
        at = options[0]?.value ?? '';
        failed = '';
        answered = asked;
        if (wanted === asked && options.length) pick(options[0]);
      } catch (error) { if (!stale) { found = []; failed = (error as Error).message; answered = asked; wanted = undefined; } }
    }, asked ? 120 : 0);
    return () => { stale = true; clearTimeout(timer); };
  });
  function enter(event: KeyboardEvent) {
    if (event.key !== 'Enter' || event.isComposing || !old || !text.trim()) return;
    event.preventDefault();
    wanted = text.trim();
  }
  function pick(option: Option) { open = false; onpick(option); }
</script>

<span class="pick">
  <Popover.Root bind:open onOpenChange={(now) => { if (now) { text = ''; found = undefined; answered = undefined; } }}>
    <Popover.Trigger class="btn choose pick-trigger" {id} aria-label="{label}: {chosen ?? empty ?? 'Choose'}">{#if inside}<span class="quiet">{label}</span>{/if}{#if chosen && mark}<Mark name={mark} size={16} />{/if}<span class={['trunc', { quiet: !chosen && !empty }]}>{chosen ?? empty ?? 'Choose'}</span><Icon name="down" size={14} /></Popover.Trigger>
    <Popover.Portal>
      <Popover.Content class="popover pick-list" align="start" sideOffset={4} collisionPadding={8} aria-label={label}>
        <Command.Root bind:value={at} shouldFilter={false} loop {label} onkeydown={enter}>
          <Command.Input class="field pick-input" bind:value={text} placeholder="Find" autocomplete="off" spellcheck="false" />
          <Command.List class="pick-options">
            {#each found ?? [] as option (option.value)}
              <Command.Item value={option.value} class={late.now ? 'pick-option old' : 'pick-option'} onSelect={() => { if (!old) pick(option); }}>
                {#if option.mark}<Mark name={option.mark} />{/if}<span class="trunc">{option.title}</span>
                {#if option.quiet}<span class="trunc quiet small">{option.quiet}</span>{/if}{#if option.count !== undefined}<span class="count">{option.count}</span>{/if}
              </Command.Item>
            {/each}
          </Command.List>
          {#if failed}<p class="pick-none">{failed}</p>{:else if found && !found.length}<p class="pick-none quiet">Nothing found</p>{:else if found && total > found.length}<p class="pick-none quiet small">{total - found.length} more, found by name</p>{/if}
        </Command.Root>
      </Popover.Content>
    </Popover.Portal>
  </Popover.Root>
  {#if chosen}<button class="btn plain icon" aria-label="Clear {label}" title="Clear" onclick={() => onpick(undefined)}><Icon name="close" size={14} /></button>{/if}
</span>

<style>
  .pick { display: flex; align-items: center; gap: 2px; min-width: 0; }
  :global(.pick-trigger) { flex: 1; }
  :global(.pick-list) { width: min(320px, calc(100vw - 16px)); padding: 8px 6px 6px; }
  :global(.pick-input) { width: calc(100% - 8px); margin: 0 4px 6px; }
  :global(.pick-options) { max-height: min(60vh, 394px); overflow-y: auto; }
  :global(.pick-option) { display: flex; align-items: center; gap: 8px; min-height: 32px; padding: 0 8px; border-radius: var(--r-s); font-size: 13px; cursor: pointer; }
  :global(.pick-option[data-selected]) { background: var(--hover); }
  :global(.pick-option.old) { opacity: 0.35; }
  :global(.pick-option .count) { margin-left: auto; }
  .pick-none { padding: 6px 8px; font-size: 13px; }
</style>
