<script lang="ts">
  import Icon from '../parts/Icon.svelte';
  import { place } from '../place.svelte';
  import { bytes } from './says';
  import Says from './Says.svelte';
  import { status } from './status.svelte';
  // How the server is, on Home. `brief` is for a phone: the worst of it in two lines.
  let { brief = false }: { brief?: boolean } = $props();
  const server = $derived(status.server);
  // Old values have no "since" of their own.
  const embeddings = $derived(status.embeddings && (status.old === undefined ? status.embeddings : { ...status.embeddings, detail: undefined }));
  const about = $derived(status.value && `memi ${status.value.version}, ${bytes(status.value.store.size_bytes)}`);
  const line = $derived.by(() => {
    const worst = server.tone !== 'bad' && (embeddings?.tone === 'bad' || embeddings?.tone === 'warn') ? embeddings : server;
    const rest = worst === server ? [server.detail, embeddings?.text, embeddings?.detail] : [embeddings?.detail, server.text];
    return { ...worst, detail: [...rest, about].filter(Boolean).join(' · ') };
  });
</script>

{#if brief}
  <a class="brief" href={place.serverHref} data-sveltekit-reset="false" aria-label="Server: {[line.text, line.detail].filter(Boolean).join(', ')}"><Says {line} /><Icon name="chevron" size={14} /></a>
{:else}
  <section aria-labelledby="server">
    <a href={place.serverHref} data-sveltekit-reset="false">
      <span class="heading"><h2 id="server">Server</h2><span class="quiet small more">Details<Icon name="chevron" size={14} /></span></span>
      <Says line={server} />
      {#if embeddings}<Says line={embeddings} />{/if}
      {#if about}<span class="quiet small about">{about}</span>{/if}
    </a>
    <!-- The room of the line that says since when, so that a problem moves nothing below. -->
    {#if !server.detail && !embeddings?.detail}<span class="small spare" aria-hidden="true">&nbsp;</span>{/if}
  </section>
{/if}

<style>
  a { display: flex; flex-direction: column; gap: 4px; margin: -6px -10px 0; padding: 6px 10px; border-radius: var(--r); color: var(--text); }
  a:hover { background: var(--hover); text-decoration: none; }
  .heading { display: flex; align-items: center; justify-content: space-between; margin-bottom: 6px; }
  .more { display: flex; align-items: center; gap: 2px; }
  a:hover .more { color: var(--text); }
  .about { padding-left: 26px; }
  .spare { display: block; }
  .brief { flex-direction: row; align-items: center; justify-content: space-between; gap: 10px; margin: 10px 0 0; padding: 6px 4px; }
  .brief > :global(svg) { color: var(--muted); }
  a :global(.detail) { white-space: normal; overflow-wrap: anywhere; }
</style>
