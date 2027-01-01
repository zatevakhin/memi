<script lang="ts">
  import { Popover } from 'bits-ui';
  import { scopes as read } from '../store.svelte';
  import {
    groupScopes, groupState, isChecked, searchScopes, selectAll, selectionLabel, selectionPatterns, toggleGroup, toggleScope, totalLive,
    type ScopeEntry, type ScopeRow, type Selection,
  } from '../scopes';
  import Icon from './Icon.svelte';
  import PrivacyLabel from './PrivacyLabel.svelte';

  let { value = $bindable() }: { value: Selection } = $props();
  read.use();
  const rows = $derived<ScopeRow[]>(read.value?.scopes ?? []);
  const grouped = $derived(groupScopes(rows));

  let open = $state(false);
  let search = $state('');
  let unfolded = $state<string[]>([]);
  const found = $derived(searchScopes(grouped, search));
  const showFolded = $derived(Boolean(search.trim()) || unfolded.includes(''));

  /** Nothing chosen means everything: a page without a scope would have nothing to show. */
  const set = (next: Selection) => { value = selectionPatterns(next).length ? next : selectAll(true); };
  const fold = (prefix: string) => { unfolded = unfolded.includes(prefix) ? unfolded.filter((name) => name !== prefix) : [...unfolded, prefix]; };
  const keyOf = (entry: ScopeEntry<ScopeRow>) => (entry.kind === 'group' ? `${entry.prefix}*` : entry.row.scope);
</script>

{#snippet scopeRow(row: ScopeRow, inner: boolean)}
  <label class={["line", { inner }]}>
    <span class="fold"></span>
    <input type="checkbox" checked={isChecked(value, row.scope, row.live !== undefined)} onchange={(event) => set(toggleScope(value, row.scope, event.currentTarget.checked, rows))} />
    <span class="trunc" title={row.scope}>{row.scope}</span><PrivacyLabel level={row.privacy} />{#if row.live !== undefined}<span class="count">{row.live}</span>{/if}
  </label>
{/snippet}

<Popover.Root bind:open onOpenChange={(now) => { if (now) search = ''; }}>
  <Popover.Trigger class="btn choose scope-trigger"><span class="quiet">Scopes</span><span class="trunc">{value.all && !value.except?.length && !value.scopes.length ? 'All' : selectionLabel(value)}</span><Icon name="down" size={14} /></Popover.Trigger>
  <Popover.Portal>
    <Popover.Content class="popover scope-picker" align="end" sideOffset={6} collisionPadding={8} aria-label="Scopes">
      <input class="field" type="search" placeholder="Find a scope" aria-label="Find a scope" bind:value={search} />
      <div class="lines">
        {#if !search.trim()}
          <label class="line all">
            <span class="fold"></span>
            <input type="checkbox" checked={value.all && !value.except?.length} indeterminate={value.all && Boolean(value.except?.length)} onchange={(event) => set(selectAll(event.currentTarget.checked))} />
            <span>All scopes</span><span class="count">{totalLive(rows)}</span>
          </label>
        {/if}
        {#each found.entries as entry (keyOf(entry))}
          {#if entry.kind === 'scope'}{@render scopeRow(entry.row, false)}
          {:else}
            {const state = $derived(groupState(value, entry.prefix, rows))}
            {const shown = $derived(Boolean(search.trim()) || unfolded.includes(entry.prefix))}
            <div class="line">
              <button class={["fold", { open: shown }]} aria-expanded={shown} aria-label="Scopes in {entry.prefix}" onclick={() => fold(entry.prefix)}><Icon name="chevron" size={14} /></button>
              <label>
                <input type="checkbox" checked={state === 'all'} indeterminate={state === 'some'} onchange={(event) => set(toggleGroup(value, entry.prefix, event.currentTarget.checked, rows))} />
                <span class="trunc">{entry.prefix}</span><span class="quiet small">{entry.size} scopes</span><span class="count">{entry.live}</span>
              </label>
            </div>
            {#if shown}{#each entry.members as row (row.scope)}{@render scopeRow(row, true)}{/each}{/if}
          {/if}
        {/each}
        {#if found.folded.length}
          {#if !search.trim()}
            <button class="line more" aria-expanded={showFolded} onclick={() => fold('')}>
              <span class={["fold", { open: showFolded }]}><Icon name="chevron" size={14} /></span>{found.folded.length} without current records
            </button>
          {/if}
          {#if showFolded}{#each found.folded as row (row.scope)}{@render scopeRow(row, true)}{/each}{/if}
        {/if}
        {#if search.trim() && !found.entries.length && !found.folded.length}<p class="quiet none">No scope has this name</p>{/if}
      </div>
    </Popover.Content>
  </Popover.Portal>
</Popover.Root>

<style>
  :global(.scope-trigger) { max-width: 280px; }
  :global(.scope-picker) { width: min(320px, calc(100vw - 16px)); padding: 10px 6px 6px; display: flex; flex-direction: column; gap: 6px; }
  :global(.scope-picker) > .field { margin: 0 6px; }
  .lines { max-height: min(56vh, 420px); overflow-y: auto; }
  .line, .line label { display: flex; align-items: center; gap: 8px; min-width: 0; }
  .line { min-height: 32px; padding: 0 8px 0 4px; border-radius: var(--r-s); font-size: 13px; }
  .line label { flex: 1; min-height: 32px; }
  .line:hover { background: var(--hover); }
  .line .count { margin-left: auto; padding-left: 8px; }
  .fold { width: 20px; height: 24px; display: grid; place-items: center; flex: none; padding: 0; border: 0; background: none; color: var(--muted); }
  .fold.open :global(svg) { transform: rotate(90deg); }
  .inner { padding-left: 24px; }
  .more { width: 100%; border: 0; background: none; color: var(--muted); text-align: left; }
  .none { padding: 8px; }
</style>
