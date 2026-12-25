<script lang="ts">
  // The way to packages somebody can take, in a tab of its own: this one keeps what was typed into it.
  let { brief = false }: { brief?: boolean } = $props();
</script>

<a href="https://github.com/zatevakhin/memi/tree/main/docs/packages" target="_blank" rel="noreferrer">Get ready-made packages</a>
{#if !brief}<span class="quiet small">Small files on GitHub that add types, fields and views for common uses.</span>{/if}

<style>
  a { font-weight: 500; }
</style>
