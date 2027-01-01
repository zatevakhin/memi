<script lang="ts">
  import { to, unpart } from '../../../lib/address';
  import PrivacyNotice from '../../../lib/parts/PrivacyNotice.svelte';
  import Trouble from '../../../lib/parts/Trouble.svelte';
  import { place } from '../../../lib/place.svelte';
  import { searches } from '../../../lib/search/searches.svelte';
  import { catalog, names, overview } from '../../../lib/store.svelte';
  import TypePage from '../../../lib/table/TypePage.svelte';
  import ViewPage from '../../../lib/table/ViewPage.svelte';
  import ViewsPage from '../../../lib/table/ViewsPage.svelte';

  const [first, second] = $derived(place.path.split('/').slice(2).map(unpart));
  const type = $derived(first === 'type' && second ? names.types.get(second) : undefined);
  const view = $derived(catalog.value?.views?.find((view) => view.name === first && (!second || view.scope === second)));
</script>

{#if !first}<ViewsPage />
{:else if !catalog.value}<Trouble read={catalog} />
{:else if type}{#key place.path}<TypePage {type} search={searches.at(place.path)} />{/key}
{:else if view}{#key place.path}<ViewPage {view} />{/key}
{:else}
  <PrivacyNotice warnings={overview.value?.warnings} />
  <h1>{first === 'type' ? second : first}</h1>
  <p class="quiet">{first === 'type' ? 'The store has no type of this name.' : 'This view is no longer available.'} <a href={to.views}>Views</a></p>
{/if}

<style>p { margin-top: 8px; }</style>
