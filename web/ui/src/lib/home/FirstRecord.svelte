<script lang="ts">
  import Icon from '../parts/Icon.svelte';
  import ServerSection from '../status/ServerSection.svelte';
  import { status } from '../status/status.svelte';
  const mcp = $derived(status.value?.mcp);
  const command = 'memi write "The first thing worth remembering"';
  let copied = $state('');
  async function copy(text: string) {
    try { await navigator.clipboard.writeText(text); copied = text; setTimeout(() => { copied = ''; }, 1500); } catch { /* It can be selected. */ }
  }
</script>

{#snippet line(text: string, label: string)}
  <div class="code"><code class="wrap">{text}</code><button class="btn plain icon" aria-label={copied === text ? 'Copied' : label} title="Copy" onclick={() => copy(text)}><Icon name={copied === text ? 'check' : 'copy'} /></button></div>
{/snippet}

<section class="first">
  <h1>This store is empty</h1>
  {#if mcp?.enabled && mcp.url}
    <h2>Connect an agent</h2>
    <p>Add this address to it as an MCP server over HTTP{mcp.token ? ', with the token from the configuration' : ''}.</p>
    {@render line(mcp.url, 'Copy the address')}
  {/if}
  <h2>Write the first record yourself</h2>
  {@render line(command, 'Copy the command')}
  <div class="server"><ServerSection /></div>
</section>

<style>
  .first { max-width: 560px; margin: 8vh auto 0; display: flex; flex-direction: column; gap: 8px; }
  h2, .server { margin-top: 24px; }
  .code { display: flex; align-items: center; justify-content: space-between; gap: 8px; min-height: 42px; padding: 4px 6px 4px 14px; background: var(--panel); border: 1px solid var(--border); border-radius: var(--r); }
</style>
