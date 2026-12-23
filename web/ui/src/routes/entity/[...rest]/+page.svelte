<script lang="ts">
  import { unpart } from '../../../lib/address';
  import EntityPage from '../../../lib/entity/EntityPage.svelte';
  import Trouble from '../../../lib/parts/Trouble.svelte';
  import { place } from '../../../lib/place.svelte';
  import { catalog } from '../../../lib/store.svelte';
  // The address changes before the page does: on the way to another page the entity stays what it was.
  let last = '';
  const at = $derived(place.path.startsWith('/entity') ? (last = unpart(place.path.split('/')[2] ?? '')) : last);
</script>

{#if catalog.value}{#key at}<EntityPage {at} />{/key}{:else}<Trouble read={catalog} />{/if}
