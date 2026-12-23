<script lang="ts">
  import Icon from './Icon.svelte';
  // A path, an address or an ID with a button that copies it.
  let { text, label }: { text: string; label: string } = $props();
  let copied = $state(false);
  async function copy() {
    try { await navigator.clipboard.writeText(text); copied = true; setTimeout(() => { copied = false; }, 1500); } catch { /* It can be selected. */ }
  }
</script>

<span class="copy"><code class="wrap">{#each text.split(/(?<=\/)/) as piece, at (at)}{piece}<wbr />{/each}</code><button class="btn plain icon" onclick={copy} aria-label={copied ? 'Copied' : `Copy ${label}`} title="Copy"><Icon name={copied ? 'check' : 'copy'} size={14} /></button></span>

<style>
  .copy { display: flex; align-items: flex-start; gap: 4px; min-width: 0; }
  code { padding-top: 1px; }
  .btn { width: 24px; height: 24px; margin: -2px 0; flex: none; }
</style>
