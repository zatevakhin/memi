<script lang="ts">
  import '../app.css';
  import { DropdownMenu } from 'bits-ui';
  import { onMount } from 'svelte';
  import { beforeNavigate, goto } from '$app/navigation';
  import { pages, readAddress, to, unpart } from '../lib/address';
  import { forget } from '../lib/entity/visited.svelte';
  import { chosen as graphScopes } from '../lib/graph/scopes.svelte';
  import { live } from '../lib/live.svelte';
  import { place } from '../lib/place.svelte';
  import { palette } from '../lib/palette.svelte';
  import { selectAll } from '../lib/scopes';
  import { searches } from '../lib/search/searches.svelte';
  import { status } from '../lib/status/status.svelte';
  import { catalog, overview, scopes } from '../lib/store.svelte';
  import { clock } from '../lib/time.svelte';
  import { visit } from '../lib/visit.svelte';
  import Icon, { type IconName } from '../lib/parts/Icon.svelte';
  import Palette from '../lib/parts/Palette.svelte';
  import Panel from '../lib/parts/Panel.svelte';
  import PrivacyChoice from '../lib/parts/PrivacyChoice.svelte';
  import PrivacyNotice from '../lib/parts/PrivacyNotice.svelte';
  import { privacy } from '../lib/privacy.svelte';
  import ThemeChoice from '../lib/parts/ThemeChoice.svelte';

  let { children } = $props();
  catalog.use();
  scopes.use();
  overview.use();
  status.usePrivacy();
  onMount(() => live.start());
  onMount(() => clock.start());
  onMount(() => status.start());
  onMount(() => visit.start());

  beforeNavigate(({ type, to: next }) => {
    const path = next && readAddress(next.url.hash).path;
    if (path && path !== place.path && type !== 'popstate') {
      searches.arrive(path);
      if (path.startsWith('/entity/')) forget(unpart(path.split('/')[2]));
      // The numbers that lead to a group from another page count every scope.
      if (path.startsWith('/graph/entity-type/') && !place.path.startsWith('/graph')) graphScopes.value = selectAll(true);
    }
  });

  const current = $derived(pages.find((item) => item.path !== '/' && (place.path === item.path || place.path.startsWith(`${item.path}/`))) ?? (place.path === '/' ? pages[0] : undefined));
  /** What the page is called where the navigation has no entry for it. */
  const called = $derived(current?.name ?? (place.path.startsWith('/entity/') ? 'Entity' : place.path.startsWith('/reference') ? 'Packages' : 'Pages'));
  const apple = /Mac|iPhone|iPad/.test(navigator.platform);

  function key(event: KeyboardEvent) {
    if (event.key.toLowerCase() !== 'k' || event.altKey || event.shiftKey || !(apple ? event.metaKey : event.ctrlKey)) return;
    event.preventDefault();
    palette.open = !palette.open;
  }
</script>

<svelte:window onkeydown={key} />
<svelte:head><title>{place.path === '/' || called === 'Pages' ? 'memi' : `${called} - memi`}</title></svelte:head>

<a class="skip" href="#main" onclick={(event) => { event.preventDefault(); document.querySelector<HTMLElement>('main')?.focus(); }}>Skip to the page</a>
{#snippet sign(icon: IconName, text: string, title: string)}
  <a class="down" href={place.serverHref} data-sveltekit-reset="false" {title}><Icon name={icon} /><span class="wide">{text}</span><span class="unseen narrow">{text}</span></a>
{/snippet}

<header>
  <a class="brand" href={to.home}><img src="/assets/memi.svg" alt="" width="22" height="22" />memi</a>
  <nav aria-label="Pages">
    {#each pages as item (item.path)}<a href="#{item.path}" aria-current={current === item ? 'page' : undefined}>{item.name}</a>{/each}
  </nav>
  <div class="phone">
    <DropdownMenu.Root>
      <DropdownMenu.Trigger class="btn plain">{called}<Icon name="down" size={14} /></DropdownMenu.Trigger>
      <DropdownMenu.Portal>
        <DropdownMenu.Content class="popover menu" align="start" sideOffset={6}>
          {#each pages as item (item.path)}<DropdownMenu.Item class="menu-item" onSelect={() => goto(`#${item.path}`)}>{item.name}{#if current === item}<span class="end"><Icon name="check" /></span>{/if}</DropdownMenu.Item>{/each}
        </DropdownMenu.Content>
      </DropdownMenu.Portal>
    </DropdownMenu.Root>
  </div>
  <div class="tools">
    <span role="status">{#if live.status === 'down'}{@render sign('offline', 'Disconnected', 'Disconnected, trying again')}{:else if status.sign}{@render sign('warning', status.sign, 'Show the status of the server')}{/if}</span>
    <button class="btn plain find" aria-label="Search" aria-keyshortcuts={apple ? 'Meta+K' : 'Control+K'} onclick={() => { palette.open = true; }}><Icon name="search" /><kbd>{apple ? '⌘K' : 'Ctrl K'}</kbd></button>
    <PrivacyChoice />
    <ThemeChoice />
  </div>
</header>

<main id="main" tabindex="-1">
  {#if place.path !== '/' && !['/activity', '/search', '/context', '/graph', '/views/'].some((path) => place.path.startsWith(path))}<PrivacyNotice warnings={overview.value?.warnings} />{/if}
  {#key place.path === '/activity' ? 0 : privacy.revision}{@render children()}{/key}
</main>
{#key privacy.revision}
  {#if place.record || place.server}<Panel id={place.record} />{/if}
  <Palette bind:open={palette.open} />
{/key}

<style>
  header {
    position: sticky; top: 0; z-index: 25; display: flex; align-items: center; gap: 20px; height: var(--top);
    /* `100vw - 100%` is the scrollbar while there is one: the tools stay where they are. */
    padding: 0 calc(24px + var(--bar) - (100vw - 100%)) 0 24px;
    background: var(--panel); border-bottom: 1px solid var(--border);
  }
  .brand { display: flex; align-items: center; gap: 8px; color: var(--text); font-weight: 600; font-size: 15px; }
  .brand:hover { text-decoration: none; }
  .brand img { display: block; border-radius: var(--r-s); }
  nav { display: flex; gap: 2px; height: 100%; }
  nav a { display: flex; align-items: center; height: 100%; padding: 2px 10px 0; color: var(--muted); border-bottom: 2px solid transparent; }
  nav a:hover { color: var(--text); text-decoration: none; }
  nav a:focus-visible { outline-offset: -3px; }
  nav a[aria-current] { color: var(--text); border-bottom-color: var(--text); }
  .tools { margin-left: auto; display: flex; align-items: center; gap: 6px; }
  .down { display: flex; align-items: center; gap: 6px; height: 30px; padding: 0 8px; border-radius: var(--r-s); color: var(--bad); font-size: 13px; }
  .down:hover { background: var(--hover); text-decoration: none; }
  kbd { font: 12px var(--font); color: var(--muted); }
  main { width: min(1160px, 100vw - var(--bar)); margin-left: max(0px, (100vw - 1160px) / 2); padding: 24px 24px 64px; }
  /* Tables take the room they can use. */
  main:has(:global(.table.wide)) { width: min(1680px, 100vw - var(--bar)); margin-left: max(0px, (100vw - 1680px) / 2); }
  main:focus { outline: none; }
  .phone, .narrow { display: none; }
  .skip { position: fixed; z-index: 60; top: -60px; left: 12px; padding: 8px 12px; background: var(--panel); border-radius: var(--r-s); box-shadow: var(--pop); }
  .skip:focus { top: 8px; }
  @media (max-width: 760px) {
    header { padding: 0 8px 0 12px; gap: 6px; }
    nav, .wide, kbd { display: none; }
    .phone, .narrow { display: block; }
    main { width: 100%; padding: 16px 12px 48px; }
  }
</style>
