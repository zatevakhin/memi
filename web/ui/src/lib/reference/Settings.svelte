<script lang="ts">
  import type { Row } from './settings';
  // The settings of a type, laid out like its fields.
  let { rows }: { rows: Row[] } = $props();
</script>

<dl>
  {#each rows as { key, value, about } (key)}
    <dt><code class="wrap">{key}</code></dt>
    <dd class="wrap">{value}</dd>
    <dd class="quiet wrap">{about}</dd>
  {/each}
</dl>

<style>
  dl { display: grid; grid-template-columns: calc(var(--name) - 24px) minmax(0, 2fr) minmax(0, 3fr); gap: 5px 20px; align-items: baseline; }
  @media (max-width: 760px) { dl { grid-template-columns: minmax(0, 1fr); gap: 0; } dt { margin-top: 8px; } }
</style>
