# Deviations

## DEV-1: A third saved Map setting
- Ref: `openspec/changes/archive/2026-12-06-add-memi-ui/design.md` D4.4 and "Not in the rework" (no `localStorage` setting beyond the theme and the two Map choices); specs/memory-ui "Map remembers its settings"
- Planned: the Map saves only the projection and the colour grouping.
- Implemented: the Map also saves the `Labels` switch under `memi.map.labels` (`on`/`off`, missing or invalid reads as on); the main requirement is MODIFIED and its two scenarios are edited.
- Why: owner decision 3 ("persisted like the other Map settings").
- Contradicts a requirement or design decision: no (it changes an archived change's non-goal, by the owner's decision; the current main requirement is modified, not contradicted)
- Status: accepted
- Ruling: accepted. Owner decision 3 explicitly asks for the switch to be saved like the other Map settings. The limit to two settings was a non-goal of the archived rework, not a requirement of the main specs; this change MODIFIES "Map remembers its settings", and design D7, task 3.3 and task 4.1 (docs) already describe the third key. No further change.

## DEV-2: Labels are outlined text
- Ref: `openspec/changes/archive/2026-12-06-add-memi-ui/design.md` D6 ("Reject on sight": drop shadows, glass or blur); specs/memory-ui "Map labels are flat text in the theme"; design D6 and owner decision 10
- Planned: D6 allows flat surfaces and plain text, and rejects shadows, glass and blur.
- Implemented: label text has a flat 3 px `--surface` outline (no blur, offset or transparency) so it reads over points of any category colour.
- Why: bare text can vanish over dense coloured points, and a solid plate hides points and reads as a badge.
- Contradicts a requirement or design decision: no (a flat outline is not a shadow or blur; the owner, who owns the D6 list, accepted it)
- Status: accepted
- Ruling: owner decision (a). The owner chose the flat 3 px `--surface` stroke with no blur and accepts it under the D6 reject list (design, owner decision 10). The requirement "Map labels are flat text in the theme", design D6 and task 3.2 already state it; no further change.

## DEV-3: Requirements are ADDED, not a modified rows requirement
- Ref: specs/memory-ui "The map API returns label terms for each row"; main requirement "The map API returns one projection row per eligible memory"
- Planned: the proposal could extend the existing map API requirement with the terms.
- Implemented: the new fields are a separate ADDED requirement and the existing requirement is untouched; its text ("Rows SHALL carry only ID, scope, kind, state and a short summary") stays true because the terms are separate matrices.
- Why: the existing requirement is near the 500-character practice limit, and its scenarios stay valid unchanged.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. The main requirement still holds word for word: rows keep only their five fields (task 1.1 now says the topics and entities stay out of the serialized `Row`), and the terms are separate aligned matrices in the same style. The ADDED requirement is the literal way to specify new response fields, as the archived changes did; tasks.md and design D3 already match.
