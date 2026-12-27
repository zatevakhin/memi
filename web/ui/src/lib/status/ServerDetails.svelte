<script lang="ts">
  import { to } from '../address';
  import Copy from '../parts/Copy.svelte';
  import Note from '../parts/Note.svelte';
  import { clock, exact, lasting } from '../time.svelte';
  import { activeCpuFallback, bytes, everywhere, execution, modelState, moment, partName, settingsOf, type Setting } from './says';
  import Says from './Says.svelte';
  import { status } from './status.svelte';
  // Everything the server says about itself, in the panel.
  const now = $derived(Math.max(clock.now, status.at));
  const it = $derived(status.value);
  const embedding = $derived(it?.embedding);
  const settings = $derived(it ? settingsOf(it.config) : []);
  const changed = $derived(settings.filter((one) => one.changed));
  const usual = $derived(settings.filter((one) => !one.changed));
  const token = (has?: boolean) => (has ? 'On, with a token' : 'On, without a token');
  const work: Record<string, string> = { running: 'Embedding now', backoff: 'Waiting before the next attempt', idle: 'Nothing to do' };
</script>

{#snippet list(items: Setting[])}
  <dl>{#each items as one (one.key)}<dt title={one.key}>{one.name}</dt><dd class="wrap">{one.value} <span class="quiet small source">{one.source}</span></dd>{/each}</dl>
{/snippet}

<div class="body">
  {#if status.old !== undefined || !it}
    <p><Note tone="bad"><strong>{status.server.text}</strong>{#if status.old && it}<br /><span class="quiet">These values are from {moment(status.old, now)}</span>{/if}</Note></p>
  {/if}
  {#if it && embedding}
    <section aria-labelledby="server-self">
      <h3 id="server-self" class="unseen">Server</h3>
      <dl>
        {#if status.old === undefined}<dt>State</dt><dd>{#if it.state === 'running'}<Note tone="ok">Running</Note>{:else}<Note tone="warn">{it.state === 'degraded' ? 'Running, with a problem' : it.state}</Note>{/if}</dd>{/if}
        <dt>Started</dt><dd>{exact(it.started_at)}{#if status.old === undefined}<span class="quiet">, {lasting(now - Date.parse(it.started_at))} ago</span>{/if}</dd>
        <dt>Version</dt><dd>{it.version}</dd>
        <dt>Build</dt><dd><Copy text={it.build} label="the build" /></dd>
        <dt>Protocol</dt><dd>{it.protocol}</dd>
        <dt>Process ID</dt><dd><Copy text={String(it.pid)} label="the process ID" /></dd>
        <dt>Control socket</dt><dd><Copy text={it.socket} label="the control socket" /></dd>
        {#if it.options.length}<dt>Start options</dt><dd><code class="wrap">{#each it.options as option, at (at)}<span class="option">{option}</span>{' '}{/each}</code></dd>{/if}
        <dt>Health</dt>
        <dd class="lines">{#each Object.entries(it.subsystems) as [key, health] (key)}{#if key === 'embedding' && embedding.provider === 'disabled'}<span class="quiet">Embeddings switched off</span>{:else if health === 'ok'}<Note tone="ok">{partName(key)}</Note>{:else}<Note tone="bad"><span class="wrap">{partName(key)}: {typeof health === 'string' ? health : health.error?.message ?? health.state}</span></Note>{/if}{/each}</dd>
      </dl>
    </section>
    <section aria-labelledby="server-store">
      <h3 id="server-store">Store</h3>
      <dl>
        <dt>Path</dt><dd><Copy text={it.store.path} label="the path of the store" /></dd>
        <dt>Schema</dt><dd>{it.store.schema}</dd>
        <dt>Size</dt><dd title="{it.store.size_bytes} bytes">{bytes(it.store.size_bytes)}</dd>
      </dl>
    </section>
    <section aria-labelledby="server-access">
      <h3 id="server-access">Access</h3>
      <dl>
        <dt>HTTP address</dt><dd>{#if it.http.address}<Copy text={it.http.address} label="the HTTP address" />{#if everywhere(it.http.address)}<span class="quiet small">All interfaces of this computer. From another one, use its name or address instead of {it.http.address.replace(/:\d+$/, '')}.</span>{/if}{:else}Off{/if}</dd>
        <dt>MCP</dt><dd>{#if it.mcp.enabled}{token(it.mcp.token)}{#if it.mcp.url}<Copy text={it.mcp.url} label="the MCP address" />{/if}{:else}Off{/if}</dd>
        {#if it.mcp.enabled}
          <dt>MCP sessions</dt><dd>{it.mcp.sessions}</dd>
          {#if it.mcp.socket}<dt>MCP socket</dt><dd><Copy text={it.mcp.socket} label="the MCP socket" /></dd>{/if}
          {#if it.mcp.profiles?.length}<dt>MCP profiles</dt><dd class="wrap">{it.mcp.profiles.join(', ')}</dd>{/if}
        {/if}
        <dt>CLI API</dt><dd>{#if it.api.enabled}{token(it.api.token)}{#if it.api.url}<Copy text={it.api.url} label="the CLI API address" />{/if}{:else}Off{/if}</dd>
        <dt>UI</dt><dd>{#if it.ui.enabled}{token(false)}{#if it.ui.url}<Copy text={it.ui.url} label="the UI address" />{/if}{:else}Off{/if}</dd>
      </dl>
    </section>
    <section aria-labelledby="server-embeddings">
      <h3 id="server-embeddings">Embeddings</h3>
      {#if status.embeddings}<Says line={activeCpuFallback(embedding) ? { ...status.embeddings, detail: undefined } : status.embeddings} />{/if}
      {#if embedding.provider === 'disabled'}
        <p class="quiet">Search goes by words only. An <code>[embedding]</code> section in the configuration file switches them on.</p>
      {:else}
        <dl>
          <dt>Provider</dt><dd>{embedding.provider === 'fastembed' ? 'FastEmbed (local)' : 'HTTP'}</dd>
          {#if embedding.endpoint}<dt>Endpoint</dt><dd><Copy text={embedding.endpoint} label="the embedding endpoint" /></dd>{/if}
          {#if embedding.provider === 'fastembed'}
            <dt>Engine</dt><dd>{embedding.engine === 'candle' ? 'Candle' : embedding.engine ?? 'Unknown'}</dd>
            <dt>Model state</dt><dd>{embedding.model_state ? modelState[embedding.model_state] : 'Unknown'}</dd>
            <dt>Device preference</dt><dd>{embedding.requested_device === 'auto' ? 'Automatic' : embedding.requested_device?.toUpperCase() ?? 'Unknown'}</dd>
            <dt>Running on</dt><dd>{execution(embedding) ?? 'Not loaded'}</dd>
            {#if embedding.fallback_reason}<dt>GPU fallback</dt><dd><Note tone="warn"><span class="wrap">{embedding.fallback_reason}</span></Note></dd>{/if}
          {/if}
          <dt>Model</dt><dd class="wrap">{embedding.model ?? 'Unknown'}</dd>
          <dt>Dimensions</dt><dd>{embedding.dims ?? 'Not known yet'}</dd>
          <dt>Embedded</dt><dd>{embedding.embedded}</dd>
          <dt>Waiting</dt><dd>{embedding.pending}</dd>
          <dt>Failed</dt><dd>{#if embedding.failed}<a href={to.list('check', 'embedding')}>{embedding.failed}</a>{:else}0{/if}</dd>
          <dt>Work</dt><dd>{#if embedding.circuit === 'open'}<Note tone="warn">Stopped trying for now, goes on by itself</Note>{:else}{work[embedding.worker] ?? embedding.worker}{/if}</dd>
          <dt>Last success</dt><dd>{embedding.last_success ? exact(embedding.last_success) : 'None since memi started'}</dd>
          <dt>Last error</dt><dd class="wrap">{#if embedding.last_error}{embedding.last_error.message} <span class="quiet small">{embedding.last_error.code}</span>{:else}None since memi started{/if}</dd>
          {#if embedding.provider === 'http'}<dt>Failures in a row</dt><dd>{embedding.consecutive_failures}</dd>{/if}
        </dl>
      {/if}
    </section>
    <section aria-labelledby="server-settings">
      <h3 id="server-settings">Settings</h3>
      {#if changed.length}{@render list(changed)}{:else}<p class="quiet">All have their defaults.</p>{/if}
      {#if usual.length}<details><summary>{usual.length} with their defaults</summary>{@render list(usual)}</details>{/if}
    </section>
  {/if}
</div>

<style>
  .body { padding: 18px 20px 40px; display: flex; flex-direction: column; gap: 26px; font-size: 13.5px; }
  h3 { margin-bottom: 8px; font-size: 14px; }
  dl { display: grid; grid-template-columns: 118px minmax(0, 1fr); gap: 7px 14px; font-variant-numeric: tabular-nums; }
  dt { color: var(--muted); }
  dd { min-width: 0; }
  .option { display: inline-block; max-width: 100%; }
  .lines { display: flex; flex-direction: column; gap: 3px; }
  .source { margin-left: 6px; white-space: nowrap; }
  section > :global(.says) { margin-bottom: 10px; }
  details { margin-top: 12px; }
  summary { cursor: pointer; font-size: 13px; font-weight: 600; }
  details dl { margin-top: 10px; }
</style>
