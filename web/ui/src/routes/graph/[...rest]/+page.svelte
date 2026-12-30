<script lang="ts">
  import { tick, untrack } from 'svelte';
  import { to, unpart } from '../../../lib/address';
  import { askMore } from '../../../lib/api';
  import GroupSide from '../../../lib/graph/GroupSide.svelte';
  import MemberFan from '../../../lib/graph/MemberFan.svelte';
  import MemberSide from '../../../lib/graph/MemberSide.svelte';
  import { readMember, type MemberPicture } from '../../../lib/graph/member';
  import { pictureFor } from '../../../lib/graph/picture.svelte';
  import { groupAt, shapeOf, startMode, type Mode } from '../../../lib/graph/shape';
  import StorePicture from '../../../lib/graph/StorePicture.svelte';
  import StoreSide from '../../../lib/graph/StoreSide.svelte';
  import { trail, type Step } from '../../../lib/graph/trail.svelte';
  import { Hold } from '../../../lib/hold.svelte';
  import Nothing from '../../../lib/parts/Nothing.svelte';
  import PrivacyNotice from '../../../lib/parts/PrivacyNotice.svelte';
  import ScopePicker from '../../../lib/parts/ScopePicker.svelte';
  import Trouble from '../../../lib/parts/Trouble.svelte';
  import Waiting from '../../../lib/parts/Waiting.svelte';
  import { chosen as scopeChoice } from '../../../lib/graph/scopes.svelte';
  import { place } from '../../../lib/place.svelte';
  import { Read } from '../../../lib/read.svelte';
  import { scopeRequest } from '../../../lib/scopes';
  import { catalog, names } from '../../../lib/store.svelte';
  import type { Overview } from '../../../lib/types';

  const parts = $derived(place.path.split('/').slice(2));
  const [sort, name] = $derived([parts[0] ?? '', unpart(parts[1] ?? '')]);
  const isMember = $derived(sort === 'record' || sort === 'entity');
  const selection = $derived(scopeRequest(scopeChoice.value));

  /** The overview has the strongest pairs of topics, and all of the one that is open. */
  const topic = $derived(sort === 'topic' && name ? name : undefined);
  const question = $derived(JSON.stringify(selection) + (topic === undefined ? '' : `\n${topic}`));
  const overview = new Read(async () => { const asked = question; return { asked, ...(await askMore<Overview>('overview', selection, topic === undefined ? {} : { topic })) }; }).use(() => question);

  // From a member the way back leads to the picture it was reached from.
  let last = $state<Mode>();
  const mode = $derived.by((): Mode | undefined => {
    if (sort === 'topics' || sort === 'topic') return 'topics';
    if (sort === 'scopes' || sort === 'scope') return 'scopes';
    if (isMember && last) return last;
    return sort && !isMember ? 'types' : overview.value && startMode(overview.value);
  });
  $effect(() => { if (!isMember && mode) last = mode; });
  const shape = $derived(overview.value && mode ? shapeOf(overview.value, mode) : undefined);

  let width = $state(0);
  let tall = $state(0);
  const narrow = $derived(width < 620);
  /** Kept free of badges for the controls below the picture. */
  const FOOT = 44;
  const height = $derived(narrow ? Math.max(320, Math.round(tall * 0.52)) : Math.max(420, tall - 48 - 48));
  /** Badges and labels say what the catalog knows of a name, and are measured once. */
  const known = $derived(Boolean(catalog.value || catalog.error));
  const picture = $derived(known && shape && width && mode ? pictureFor(`${mode} ${JSON.stringify(selection)}`, width, height - FOOT) : undefined);
  const group = $derived(shape && !isMember && name ? groupAt(shape, sort, name) : undefined);
  const chosen = $derived(group?.id ?? (!isMember && name ? `${sort}/${name}` : undefined));
  $effect.pre(() => {
    const [now, all, one] = [picture, shape, chosen];
    if (now && all) untrack(() => now.sync(all, one));
  });

  const member = new Read<{ of: string; asked: string; picture: MemberPicture } | undefined>(async () => {
    if (!isMember) return undefined;
    const of = place.path;
    return { of, asked: `${of} ${JSON.stringify(selection)}`, picture: await readMember(name, selection, names.types) };
  }).use();
  $effect(() => { void place.path; void selection; if (isMember && catalog.value) void member.again(); });
  /** The previous picture stays until the next one is there. */
  const latest = $derived(isMember ? member.value : undefined);
  /** Picture and list show the same neighbours, so both wait while the reader is on either. */
  const ties = new Hold(() => latest && [
    ...latest.picture.bunches.flatMap((bunch) => bunch.items.map((item) => `${latest.of}\n${bunch.id}\n${item.id}`)),
    ...latest.picture.past.map((past) => `${past.id}\n${past.count}`),
  ], (key) => key);
  let seen = $state.raw<typeof latest>();
  $effect.pre(() => {
    const now = latest;
    if (now?.asked !== untrack(() => seen?.asked)) untrack(ties.apply);
    if (!ties.waiting) seen = now;
  });

  /** A store without types is shown by its kinds. */
  const called = $derived(mode === 'types' && !names.types.size ? 'kinds' : mode);
  const root = $derived(known && mode && { path: mode === 'types' || (overview.value && mode === startMode(overview.value)) ? '/graph' : `/graph/${mode}`, label: `All ${called}` });
  $effect(() => {
    // Which badge an address leads to is known once the groups are.
    if (!root || (name && !isMember && !shape)) return;
    const visit = (step?: Step) => untrack(() => trail.visit(root, step));
    if (!isMember) visit(name ? { path: group ? to.group(group.sort, group.name).slice(1) : place.path, label: group?.name ?? name } : undefined);
    else if (seen?.of === place.path) visit({ path: place.path, label: seen.picture.middle.record ? names.title(seen.picture.middle.record).title : seen.picture.middle.label ?? name });
  });

  let unfolded = $state(false);
  let open = $state<string[]>([]);
  async function showFolded() {
    unfolded = true;
    await tick();
    document.querySelector<HTMLElement>('#folded a')?.focus();
  }
  async function showTies(bunch: string) {
    if (!open.includes(bunch)) open = [...open, bunch];
    await tick();
    const section = [...document.querySelectorAll<HTMLElement>('[data-ties]')].find((one) => one.dataset.ties === bunch);
    section?.scrollIntoView({ block: 'start' });
    section?.focus({ preventScroll: true });
  }
  const fewer = $derived(shape && picture ? shape.groups.length - picture.badges.size : 0);
</script>

<svelte:window bind:innerHeight={tall} />
<PrivacyNotice warnings={overview.value?.asked === question ? overview.value?.warnings : undefined} />

{#if overview.value?.records === 0 && scopeChoice.value.all && !scopeChoice.value.except?.length && !overview.value.warnings?.some(({ code }) => code === 'privacy') && !overview.value.entity_types.total && !isMember}<Nothing title="Graph" line="What the store holds and how it is connected." />
{:else}
  <div class="graph" {@attach isMember && ties.guard}>
    <div class="picture">
      <div class="top">
        <nav aria-label="The way here">
          <ol>{#each trail.steps as step, n (step.path)}<li>{#if n < trail.steps.length - 1}<a href="#{step.path}" data-sveltekit-reset="false" class="trunc">{step.label}</a>{:else}<span class="trunc" aria-current="page">{step.label}</span>{/if}</li>{/each}</ol>
        </nav>
        <span class="waiting"><Waiting list={ties} /></span>
        <ScopePicker bind:value={scopeChoice.value} />
      </div>
      <div class="canvas" bind:clientWidth={width} style:min-height="{narrow && seen ? 0 : height}px">
        {#if isMember}
          {#if seen}<MemberFan member={seen.picture} id={seen.of} {width} {height} onmore={showTies} />
          {:else}<div class="note">{#if member.error?.code === 'not_found'}<p>Not found</p>{:else}<Trouble read={member} />{/if}</div>{/if}
        {:else if shape && picture}
          <StorePicture {shape} {picture} {width} {height} {chosen} label="The store's {called} and how they are connected">
            {#snippet corner()}{#if fewer && !chosen}<button class="btn link" onclick={showFolded}>{fewer} more</button>{/if}{/snippet}
          </StorePicture>
        {:else}<div class="note"><Trouble read={overview} /></div>{/if}
      </div>
    </div>
    <aside aria-label="Details">
      {#if isMember}{#if seen}<MemberSide member={seen.picture} {selection} bind:open />{/if}
      {:else if chosen}
        {#if group}{#key chosen}<GroupSide {group} shape={shape!} {selection} asked={overview.value?.asked ?? ''} />{/key}
        {:else if shape}<h1>{name}</h1><p class="quiet">Nothing in these scopes</p>{/if}
      {:else if overview.value && shape && picture && mode}<h1 class="unseen">Graph</h1><StoreSide overview={overview.value} asked={overview.value.asked} {shape} {picture} {mode} bind:unfolded />{/if}
    </aside>
  </div>
{/if}

<style>
  :global(main#main:has(> .graph)) { width: auto; margin: 0; padding: 0; }
  .graph { display: grid; grid-template-columns: minmax(0, 1fr) 330px; height: calc(100vh - var(--top)); }
  .picture { min-width: 0; overflow: hidden; display: flex; flex-direction: column; }
  .top { display: flex; align-items: center; justify-content: space-between; gap: 16px; height: 48px; padding: 0 12px 0 24px; flex: none; }
  nav { min-width: 0; }
  .waiting { margin-left: auto; white-space: nowrap; }
  ol { display: flex; margin: 0; padding: 0; list-style: none; min-width: 0; }
  li { display: flex; min-width: 0; flex: 0 1 auto; }
  li > * { max-width: 220px; }
  li + li::before { content: '\203a'; margin: 0 8px; color: var(--muted); }
  .canvas { flex: 1; min-width: 0; }
  .note { padding: 24px; }
  aside { overflow-y: auto; padding: 20px 24px 40px; background: var(--panel); border-left: 1px solid var(--border); }
  @media (max-width: 1100px) { .graph { grid-template-columns: minmax(0, 1fr) 290px; } aside { padding-inline: 20px; } }
  @media (max-width: 760px) {
    .graph { display: flex; flex-direction: column; height: auto; min-height: calc(100vh - var(--top)); }
    .picture { flex: none; }
    .top { padding: 0 8px 0 12px; }
    /* The last step and the one before it, whole if they fit. */
    li:not(:nth-last-child(-n + 2)), li:nth-last-child(2)::before { display: none; }
    li:nth-last-child(2) { flex: none; }
    li > * { max-width: 110px; }
    li:last-child > * { max-width: none; }
    aside { padding: 18px 12px 40px; border-left: 0; border-top: 1px solid var(--border); flex: 1 0 auto; }
  }
</style>
