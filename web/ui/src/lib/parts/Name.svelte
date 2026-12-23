<script lang="ts">
  // A name of the store, which may break after `_`, `.` and `-` and not in the middle of a word.
  let { name }: { name: string } = $props();
</script>

{#each name.split(/(?<=[_.-])/) as piece, at (at)}{piece}<wbr />{/each}
