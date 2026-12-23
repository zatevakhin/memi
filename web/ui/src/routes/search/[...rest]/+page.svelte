<script lang="ts">
  import SearchPage from '../../../lib/search/SearchPage.svelte';
  import { searches } from '../../../lib/search/searches.svelte';
  import { place } from '../../../lib/place.svelte';
  const search = $derived(searches.at(place.path));
</script>

{#key search}<SearchPage {search} />{/key}
