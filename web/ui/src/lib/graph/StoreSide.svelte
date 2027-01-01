<script lang="ts">
  import { untrack } from 'svelte';
  import { to } from '../address';
  import { Hold } from '../hold.svelte';
  import Mark from '../parts/Mark.svelte';
  import PrivacyLabel from '../parts/PrivacyLabel.svelte';
  import Waiting from '../parts/Waiting.svelte';
  import { names } from '../store.svelte';
  import type { Overview } from '../types';
  import type { Picture } from './picture.svelte';
  import type { Group, Mode, Shape } from './shape';
  type Props = { overview: Overview; /** What the overview was asked for. */ asked: string; shape: Shape; picture: Picture; mode: Mode; unfolded: boolean };
  let { overview, asked, shape, picture, mode, unfolded = $bindable() }: Props = $props();
  const modes = $derived(([['types', names.types.size ? 'Types' : 'Kinds', overview.record_types.total, to.graph], ['topics', 'Topics', overview.topics.total, to.graphOf('topics')], ['scopes', 'Scopes', overview.scopes.total, to.graphOf('scopes')]] as const).filter(([, , total]) => total));
  /** A store can have hundreds of topics. */
  const STEP = 100;
  let steps = $state(1);
  const list = new Hold(() => shape.groups, (group) => group.id);
  // Other groups come at once.
  const question = $derived(`${mode} ${asked}`);
  $effect.pre(() => { void question; untrack(() => { list.apply(); steps = 1; }); });
  const shown = $derived(list.rows.filter((group) => picture.badges.has(group.id)));
  const folded = $derived(list.rows.filter((group) => !picture.badges.has(group.id)));
</script>

{#snippet row(group: Group)}
  <li><a href={to.group(group.sort, group.name)} data-sveltekit-reset="false"><Mark name={group.name} of={group.sort === 'scope' ? 'scope' : undefined} /><span class="trunc">{group.name}</span>{#if group.sort === 'scope'}<PrivacyLabel scope={group.name} />{/if}{#if group.sort === 'entity-type'}<span class="quiet small">entities</span>{/if}{#if group.sort === 'kind' && names.types.has(group.name)}<span class="quiet small">untyped</span>{/if}<span class="count">{group.count}</span></a></li>
{/snippet}

<nav aria-label="Shown by">{#each modes as [value, name, , href] (value)}<a {href} aria-current={mode === value ? 'page' : undefined}>{name}</a>{/each}</nav>
<div {@attach list.guard}>
<ul>{#each shown as group (group.id)}{@render row(group)}{/each}</ul>
{#if folded.length}
  <button class="btn link" aria-expanded={unfolded} onclick={() => { unfolded = !unfolded; }}>{unfolded ? 'Fewer' : `${folded.length} more`}</button>
  {#if unfolded}<ul id="folded">{#each folded.slice(0, steps * STEP) as group (group.id)}{@render row(group)}{/each}</ul>{/if}
  {#if unfolded && folded.length > steps * STEP}<button class="btn link" onclick={() => { steps++; }}>{Math.min(STEP, folded.length - steps * STEP)} more</button>{/if}
  {#if unfolded && shape.total > shape.groups.length}<p class="quiet small">and {shape.total - shape.groups.length} smaller ones</p>{/if}
{/if}
</div>
<Waiting {list} />

<style>
  nav { display: flex; gap: 18px; margin-bottom: 12px; }
  nav a { padding: 4px 0; color: var(--muted); border-bottom: 2px solid transparent; }
  nav a:hover { color: var(--text); text-decoration: none; }
  nav a[aria-current] { color: var(--text); font-weight: 600; border-color: var(--text); }
  ul { margin: 0 -10px; }
  li a { display: flex; align-items: center; gap: 10px; min-height: 32px; padding: 0 10px; border-radius: var(--r); color: var(--text); }
  li a:hover { background: var(--hover); text-decoration: none; }
  .count { margin-left: auto; }
  p { margin-top: 6px; }
</style>
