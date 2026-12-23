<script lang="ts">
  import { findEntities } from '../entities';
  import Pick from './Pick.svelte';
  // One entity, by its name. `accepts` are the entity types a field or parameter takes; none means any.
  type Chosen = { key: string; name?: string };
  let { label, empty, accepts = [], chosen, scopes, onpick, id }: { label: string; empty?: string; accepts?: string[]; chosen?: Chosen; scopes?: string[]; onpick: (entity: Chosen | undefined) => void; id?: string } = $props();
</script>

<Pick {label} {id} {empty} chosen={chosen && (chosen.name || chosen.key.slice(chosen.key.indexOf(':') + 1))} mark={chosen?.key.split(':')[0]}
  find={(text) => findEntities(accepts, text, scopes).then(({ entities, total }) => ({ total, options: entities.map((entity) => ({ value: entity.key, title: entity.name || entity.key.slice(entity.key.indexOf(':') + 1), mark: entity.type, quiet: accepts.length === 1 ? undefined : entity.type, count: entity.live })) }))}
  onpick={(option) => onpick(option && { key: option.value, name: option.title })} />
