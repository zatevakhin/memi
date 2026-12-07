# Design: keyword cluster labels on the Map, by zoom level

## Context

Today (main `9f7704d`):
- `POST /api/map` (`src/ui/map.rs`) reads every current-generation chunk vector in one transaction,
  keeps rows the scope policy allows, averages and L2-normalizes each memory's chunks, fits PCA on the
  blocking pool and returns `rows` (`id`, `scope`, `kind`, `state`, `summary`, the summary being
  `default_summary`, at most 200 characters), `component_dim`, `xy_f32le`, `components_f32le` and the
  optional query point. Topics and entities are not read.
- The browser (`web/ui/src/map.ts`, `Map.tsx`, `MapCanvas.tsx`, `mapUmap.ts`) decodes the matrices and
  draws its own flat Canvas 2D scatter (`drawScatter`). UMAP runs in the browser (`useUmap`) from the
  PCA components with Embedding Atlas's WASM `createUMAP`; until it is done `Plot` has no `layout`
  and mounts no canvas. `fitViewport` fits the 2nd to 98th percentile of each axis; the view is a
  `Viewport` `{x, y, scale}` kept in a ref inside `MapCanvas`, with `home` the fit scale.
- `readMapSettings` and `saveMapSetting` keep two settings in `localStorage`
  (`memi.map.projection`, `memi.map.color`).
- `src/text.rs` (adapted from the upstream knowledge layer,
  `crates/agent-core/src/knowledge/text_processing.rs`) has `detect_language`, `extract_keywords`
  (lowercase, split on non-alphanumerics keeping `_` and `-`, language stopwords, tokens of at least
  two bytes) and `stem_keywords` (Snowball). Today they build queries and normalize topics.
- Embedding Atlas's own view has density clusters and `queryClusterLabels` with label levels. It is not
  used (`add-memi-ui` DEV-3: it hard-codes its background and the renderer was replaced). It is a
  reference design for hierarchical, zoom-dependent labels, nothing more.

Carried-over components: `src/text.rs` is reused as it is (adapted already; no new copy). If the
performance budget needs it, `get_stopwords` gains a per-call cache keyed by language code (adapted:
same behaviour, no rebuild per row). Nothing else comes from the upstream code base.

## Goals and non-goals

Goals: a few broad labels zoomed out and finer labels zoomed in; labels that match the blobs on screen
in PCA and in UMAP; names from keyword statistics in the memories' own languages; no overlap; one
checkbox; bounded cost at 10 000 and 50 000 memories. Non-goals are in the proposal.

```mermaid
flowchart LR
  S[(store: summary, topics, entities)] --> T[server: label terms<br/>src/ui/map_terms.rs]
  T -->|terms, row_terms, row_term_starts| R[POST /api/map]
  R --> D[browser: decode]
  L[layout: PCA or UMAP x,y] --> C[cluster: nested grid density]
  C --> N[name: c-TF-IDF per level]
  D --> N
  N --> P[place: zoom, footprint, collisions, cap]
  P --> O[DOM overlay over the canvas]
```

## D1. Clustering basis

Options:
- **A. The visible 2D layout (chosen).** Group the displayed points by position. Labels match the blobs
  the user sees, and are recomputed when the layout changes: PCA at load, UMAP when it is done. Needs no
  server work and no new payload beyond the terms.
- **B. Embedding space on the server** (k-means or HDBSCAN on the 32 PCA components, or on the full
  vectors). Semantically cleaner, but UMAP and PCA pictures would not agree with the labels: a cluster
  could be torn across two blobs or two clusters merged into one blob, and the labels would not change
  when UMAP finishes. The server would also need a cache or a second fit per read.
- **C. Hierarchical clustering of the 2D points** (single-linkage MST, or HDBSCAN in the browser). Gives
  a true hierarchy, but costs O(n log n) or more with a large constant at 50 000 points, needs a
  neighbour structure, and is harder to keep order-independent.

Recommendation A. Method inside A: **nested grid density**, as in D2. It is O(n) per level, uses no
randomness, depends only on positions (so on neither row order nor pan or zoom), and its levels map to
zoom levels directly. Weakness: grid artefacts (a blob cut by a cell edge); connected components of
dense cells and a minimum size make that rare, and a cut only affects where a label sits, not which
words it has.

## D2. Clusters: algorithm and parameters

Input: the layout `x`, `y` (`Float32Array`, n points). A tree of clusters with up to 3 levels: level 0
(broad), 1 and 2 (finer).

1. **Frame.** The 2nd to 98th percentile extent of each axis (`percentileExtent`, as the fit). `span` is
   the larger of the two ranges, `(x0, y0)` the lower corners. With `n < 8` or `span <= 0`, there are
   no clusters. The frame does not depend on the canvas size or the view.
2. **Grids.** Grid `j` (0, 1, 2) has `N_j = 8, 16, 32` cells along `span`, cell side `span / N_j`. A
   point's cell is `(floor((x - x0) / side), floor((y - y0) / side))`; points outside the frame fall in
   cells outside it, which stay sparse. Cells are kept in a hash map, never as a full array.
3. **Dense cell.** A cell with at least `tau_j = max(3, ceil(n / (4 * N_j^2)))` points (a quarter of the
   count a uniform spread over the span square would give): for n = 10 000, 40, 10 and 3; for 50 000,
   196, 49 and 13.
4. **Component.** The 8-connected components of dense cells. A component's points are the points in its
   cells. It is a **cluster** when it holds at least `m_j` points, with
   `m_0 = max(8, ceil(0.02 n))`, `m_1 = max(5, ceil(0.005 n))`, `m_2 = max(4, ceil(0.001 n))` (n =
   10 000: 200, 50, 10; n = 50 000: 1 000, 250, 50).
5. **Tree.** Roots are the clusters of grid 0. A cluster at tree level `d` is split as follows: for
   `j = d + 1 .. 2`, count cells over the cluster's own points only with `tau_j` and find components
   with at least `m_j` points; at the first `j` that gives **at least two**, they are its children at
   level `d + 1` and the same step is applied to each of them from grid `j + 1`; if no `j` gives two,
   the cluster is a leaf. A single possible child is never a child: it would only rename the same
   blob. A cluster keeps all its points; points of no child stay with the parent alone.
6. **Order and identity.** Clusters of a level are ordered by size (larger first), then by the lower
   corner of their footprint, y then x (data units, since a level can hold clusters of two grids); ids
   are `<level>.<rank>` from that order. Nothing uses row
   order. A cluster stores its member rows, its **footprint** (the bounding box of its cells in data
   units) and its **anchor**, the median x and median y of its points.

The numbers are the initial values. They are tuned in task 2.2 against synthetic blobs and the
fixture (D12); a change after that is a deviation entry, not a silent edit.

Min cluster size is per level so that a 50 000-point store does not label a 60-point group at level
0, and a 300-point store still gets broad labels (`m_0 = 8`). Number of levels is 3 because the Map's
zoom range is 200 times the fit and three label sizes are all a screen can carry.

## D3. Where terms come from, and where scoring runs

Options for the source of words:
- **A. Server returns per-row normalized terms; the client scores (chosen).** Language handling (50+
  stopword lists, Snowball stemmers, language detection) stays in `src/text.rs`, not copied into
  JavaScript. The server sees only allowed rows. The client scores because clusters depend on UMAP,
  which exists only in the browser.
- **B. The client tokenizes the 200-character summaries itself.** Loses multilingual handling, topics
  and entities; duplicating stopword lists is worse than a payload.
- **C. The server clusters and scores.** Impossible for UMAP; for PCA it would be a second, divergent
  clustering.

Transport. Rows stay as they are (ID, scope, kind, state, summary: the existing requirement holds).
Three new response fields, in the style of the matrices:
- `terms`: JSON array of strings, the readable surface form of each word; the index is the word's id;
- `row_terms_u32le`: base64 row-major little-endian UInt32, the word ids of all rows one after the
  other, a word repeated to give it weight;
- `row_term_starts_u32le`: base64 little-endian UInt32, `rows.length + 1` offsets into the ids (empty
  when there are no rows).

The client checks that the offsets number `rows.length + 1` (none for no rows), start at 0, are
non-decreasing and end at the id count, and that ids are below `terms.length` (DEV-7); a mismatch is a decode error shown like the existing one, never a guess. Label terms
are the only new data in the response, so `rows` still carry only the five fields.

**What a row's terms are** (one function, `src/ui/map_terms.rs`, which calls `extract_keywords` and
`stem_keywords`):
- from the **summary** (the same `default_summary` string the row carries): `extract_keywords`, then
  stems with the stemmer of the language detected for that summary (English for under three words,
  as `detect_language` does). Tokens of fewer than 3 characters, only digits, or more than 32
  characters are dropped. A summary written without spaces gives one long token, which is dropped;
  those memories are named from topics and entities;
- from each **topic**: the same pipeline on the topic string (a topic of two words gives two terms);
- from each **entity** `type:key`: the key lowercased and not stemmed (entity keys are never stemmed,
  `memory-graph` D4), as one term, if 32 characters or fewer; a legacy string with no `:` is the
  whole string.
- A word in the summary has weight 1, plus 2 for a topic and 2 for an entity that give the same
  term (a curated word counts more than a word in free text). A row keeps at most 16 distinct terms,
  chosen in the order topics, entities, summary words.
- Terms are keyed by stem. The **surface form** is the most frequent written form among all rows that
  have the stem (ties: shorter, then lexicographic), so `deployments` and `deployment` show as the
  more common one, never `deploy`. Stems of different languages share one key space; a collision of
  two unrelated words with one stem across languages is accepted.
- A word kept occurs in at least two returned rows; one-row words cannot name a cluster (D5 asks for
  two) and would only fatten the payload. The dictionary is built from the returned rows after the
  policy filter, so a word seen only in disallowed scopes cannot appear, and a word's presence never
  depends on rows the session cannot read. Word ids are the rank of the stem in sorted order, so the
  output is deterministic.

Scope policy: no new access rule. Terms are derived from rows already returned, plus their topics and
entity keys, which `list` and `get` return to the same session. Nothing about disallowed scopes is read
into the response.

**Payload.** About 12 ids of 4 bytes per row after the 16-term cap and the two-row rule: 10 000 rows
add 0.5 MB (0.6 MB base64), 50 000 add 2.4 MB (3.2 MB base64) plus a dictionary of some hundred
kilobytes. The map response already holds 32 PCA components per row (6.4 MB raw at 50 000). The test
of task 1.2 prints the sizes. A `u16` encoding or a request flag that skips terms is a follow-up, not
built (D10).

**Server cost.** The work runs in the existing `spawn_blocking` fit task, after the store read has
copied each row's summary, topics and entities (the read closure only copies strings, so the reader
stays short and the writer is untouched). `extract_keywords` detects the language and builds a
stopword set on each call, which is a cost per row; the budget is in D10 and the fix if it is missed is
a per-call cache of stopword sets by language code.

## D4. Scoring

Scoring runs per level, on the clusters of that level only (points in no cluster are not counted).
c-TF-IDF as in BERTopic, with a row-coverage filter:

- for a cluster `c` and term `t`: `n(t,c)` is the weighted count of `t` in the rows of `c` (the ids
  repeat by weight); `w_c = sum_t n(t,c)`; `f_t = sum_c n(t,c)` over the level's clusters; `A` is the
  mean of `w_c`;
- `score(t,c) = n(t,c) / w_c * ln(1 + A / f_t)`;
- `t` can name `c` only if at least `max(2, ceil(0.1 * |c|))` rows of `c` contain it (coverage), so one
  long summary or one repeated word cannot name a cluster.

A word frequent everywhere has a large `f_t` and a small idf, so a common word of the corpus
(`guidance`) does not name a cluster while a word of one region does. Level 1 clusters are scored among
the level-1 clusters, so words shared by all children of a region lose weight at that level, and the
region's own words are left to its label.

## D5. Label rules

- **Length.** One to three words. Take the best word; add the second and third (in score order) while
  their score is at least half of the best score. The words are joined by a space, lowercase as the
  surface form is written.
- **No repeats.** Clusters are named largest first within a level; a word that named an earlier cluster
  of the level is not a candidate for a later one (ties: score descending, then surface form
  lexicographic). So no two labels of a level share a word, and siblings never carry the same name.
- **Nesting.** Levels are named top-down. A child's candidates exclude the words of its parent's name
  (when the parent is unnamed or named by scope there is nothing to exclude); the words of further
  ancestors are not excluded. Two stems that show the same surface word are one candidate, with the
  better score, so a name never repeats a word (DEV-7). When the parent label is
  replaced by its children's labels on zoom, the children are more specific by construction.
- **Fallback.** A cluster with no candidate left is named by the scope that holds at least 60 % of its
  points (the scope string as the legend shows it); with none, it has no name and no label (no
  `Cluster 3`, no `Misc`). Owner decision 11.
- **Language.** The label uses the words of the rows' own language; the UI chrome stays English.

**Seam for model-written names (not built).** Naming is one pure function
`nameClusters(tree, terms, rows): Map<clusterId, string>` in `web/ui/src/mapLabels.ts`. Clustering
produces the tree, placement consumes names by id, and nothing else reads terms. A later change can
replace the function body (or call a service and fall back to it) without touching clustering,
placement or drawing. Nothing is built for it: no interface, setting or request.

## D6. Rendering

Labels are **DOM text over the canvas**, not canvas text: they follow the theme tokens without
reading them in script, are real page text a test can read, and need no second drawing path. The
existing hover tooltip is DOM over the canvas too. `MapCanvas` renders
`<ul class="map-labels" aria-label="Cluster labels">` inside `.map-frame`, with absolutely positioned
`<li class="map-label" data-level="0|1|2" data-cluster="<id>">` that never take pointer events (a click
on a point under a label still opens that memory).

- **Style.** Text colour `--text`; a 3 px outline in `--surface` (`-webkit-text-stroke` with
  `paint-order: stroke fill`) so the text reads over any point colour; level 0 is 14px/20px weight 600,
  levels 1 and 2 are 12px/16px weight 400, `system-ui`. No box, fill, shadow, blur, rounded corner,
  icon or animation. Contrast of `--text` on `--surface` is far above 4.5:1 in both themes (the D6
  tokens give about 15:1 light and 13:1 dark), and the outline makes the local background `--surface`.
  Owner decision 10.
- **Anchor.** The cluster's anchor (median point), centred on the point.
- **Per frame.** The view lives in a ref and changes on every pan and wheel step. `draw()` already runs
  in one animation frame per change; it also calls `placeLabels` (pure, below) and sets the labels
  state only when the placed list differs from the last. At most a few hundred clusters are
  considered, so placement costs under 2 ms (D10).

### Placement (one pure function, `placeLabels`)

Inputs: the tree, the names, the viewport and plot size, a text measurer (canvas `measureText` with the
label font in the browser, a stub in tests). Steps:

1. `zoom = view.scale / home` (home is the fit scale kept in `MapCanvas`). Allowed level is 0 always, 1
   when `zoom >= 2`, 2 when `zoom >= 4`. The fit zoom is the only "zoomed out" state, so a user who
   zooms out beyond the fit still sees level 0.
2. **Qualify.** A cluster qualifies if it has a name, its level is allowed, and its footprint on screen
   (the footprint box through `toScreen`) is at least 48 px wide, at least 24 px high and at least
   60 % of the name's measured width.
3. **Choose level.** Walk the tree from the roots. A cluster with at least two qualifying children
   hands over to them (its own label is dropped, and the same test is applied to each child); any
   other cluster shows its own label if it qualifies. A cluster that does not qualify and has fewer
   than two qualifying children shows nothing.
4. **Collide.** Candidates sorted by point count (larger first), then level (coarser first), then id.
   Each is a box of the name's width + 8 px by 20 px (level 0) or 16 px (below), centred on the anchor
   in screen pixels. Reject a box that leaves the plot or intersects an already placed box (touching
   edges do not count). Stop at 12 labels.

The function is stateless: the same view gives the same labels, so there is no hysteresis and a label
can appear or disappear as the zoom crosses a threshold; labels are not animated (D6 anti-patterns).
The parent is not brought back if its children collide, since a visible gap is better than a label
that says less than the zoom promises.

Zoom factors 2 and 4 and the sizes 48, 24, 60 % and 12 are fixed numbers, not settings.

## D7. The Labels checkbox and the saved setting

`Labels` is a checkbox in the Map toolbar form, after Color by and before Fit all, shown with Fit all
when the map has points. On by default. `memi.map.labels` holds `on` or `off`; `readMapSettings`
returns `labels: boolean`, an unknown, missing or unreadable value reads as on, and `saveMapSetting`
accepts the third key. It is read before the first draw like the other two. With Labels off the tree
and names are not computed (the memo is skipped) and no overlay is mounted; turning it on computes
them for the current layout.

When Labels is on and the tree has no cluster or no name, the legend's hint column gains one muted
line: `No cluster is large enough to label.` When names exist but none shows at the current zoom, no
line is shown (zooming is the remedy, and the line would be wrong).

## D8. Interaction with the rest of the Map

- PCA to UMAP: the tree is a memo of the layout in use, so it is recomputed when UMAP finishes;
  while UMAP runs there is no canvas and so no labels.
- Terms are decoded once per response with `decodeMap`; clusters depend on the layout, names on the
  tree and terms.
- Playground results, the query point, the selection ring, hover tooltips, Fit all, the keys and the
  detail drawer are unchanged. A label never takes focus.
- Colour grouping, the legend and the fit are unchanged; labels carry no colour.

## D9. Theme and UI contract (D6 of `add-memi-ui`, binding)

Flat text, zero radius, no shadow, gradient, glass, badge, emoji, icon, animation or chatty copy. The
checkbox is the shell's existing control style with a visible 2 px focus ring. The plain text line of D7
has no exclamation mark and no sample data. The review gate is the Playwright screenshot captures of
the Map with labels, in both resolved themes at 1440 and 1024 px, at the fit zoom and zoomed in, with
the detail panel open once and once in UMAP (D6 asks for both projections); a reviewer rejects any anti-pattern before the task is ticked.

## D10. Performance

Budgets (release build for the server, Chromium on a developer machine for the browser). They are
design targets, measured and recorded; the spec asserts only the looser bounds the tests check, as
the other perf tests do (`tests/perf.rs`: 5 s per 10 000-memory read):

| Step | 10 000 points | 50 000 points |
|---|---|---|
| Server label terms (in `spawn_blocking`) | at most 1.0 s | at most 5 s |
| Payload added | about 0.6 MB | about 3.2 MB |
| Cluster + name, once per layout | at most 40 ms | at most 250 ms |
| Place labels for one view | at most 2 ms | at most 2 ms |

How they are met and checked:
- Server: `extract_keywords` per row (language detection, stopword set, tokenize) is the cost. The
  existing 10 000-memory test bounds a read at 5 s (`neighbours_and_check_on_10k_memories`), and
  `perf_smoke` reports percentiles at 50 000. A new ignored test in `tests/perf.rs` reads `POST
  /api/map` for 10 000 imported memories with summaries, topics and entities, asserts the 5 s bound,
  and prints the read time, the response size and the bytes the terms add at 10 000 (and at
  `MEMI_PERF_COUNT` when set, as `perf_smoke` does); the terms step alone is timed by the ignored unit
  test `terms_step_on_10k_rows` in `src/ui/map_terms.rs`, since a test outside the server cannot time
  a step inside its blocking task (DEV-4). If the terms step misses its budget, `get_stopwords` gets a cached set per
  language; nothing else (no rayon, no cache across requests, no flag).
- Browser: grids are hash maps over three passes, scoring touches each term id of each clustered row
  once per level (about 0.6 million ids per level at 50 000). The vitest test asserts six times the
  budget to absorb machine noise (240 ms and 1.5 s, the spec's bounds), prints the measured times and
  the time of one `placeLabels` call, and task 2.4 records them; the budgets themselves are targets,
  not asserted. The browser fixture is too small to measure them.
- Placement: a few hundred clusters, three comparisons each, a quadratic collision check capped by the
  12-label limit.
- Nothing blocks the first PCA paint beyond the clustering step; UMAP is untouched and still steps.

## D11. Tests

- **Rust** (`tests/ui_map.rs`, its `TestServer` with the fake embedder and a temporary `MEMI_HOME`;
  unit tests in `src/ui/map_terms.rs`): label terms scenarios of the spec. Existing map tests stay and
  must pass unchanged (they do not read the new fields).
- **Vitest** (`web/ui/src/mapLabels.test.ts`, `map.test.ts`): clustering, naming, placement, decoding,
  settings and the hint line, on synthetic points with a seeded generator and a stub text measurer.
- **Playwright** (`web/ui/e2e/map.spec.ts`) against `tests/ui_browser_fixture.rs` (temporary
  `MEMI_HOME`, fake embedder, ephemeral port): zoom levels, overlap at 1440 and 1024, theme tokens,
  checkbox, reload, UMAP, and the screenshot captures.
- **Fixture.** A new opt-in data set `MEMI_UI_FIXTURE_LABELS` (Playwright option `labelData`), on top
  of the map data: 3 broad topics, each with 2 sub-topics of about 30 memories, so that PCA and UMAP
  show 3 regions of 2 blobs. Each memory has a text of shared region words and sub-topic words, two
  topics and one entity of a core type (`host:node1`, `org:acme`, `project:demo`; `repo` is not a core
  type). Placeholder names only. **Trap:** with the fake embedder's hashed bag of words the older map
  data takes the first two PCA components and the label memories fall into one corner, so the fixture
  sets each label memory's vector itself (region centre, sub-blob offset and spread on the first two
  axes over a constant third axis), as the near-duplicate seed does; the texts still carry the region
  and sub-topic words that name the clusters (DEV-5). Task 3.4 first checks the fixture's projected
  layout through the map API before writing the Playwright assertions. The fixture is not
  counted by the other views (opt-in, like `MEMI_UI_FIXTURE_MAP`).

## D12. Docs

`docs/ui.md`, Map section: Labels checkbox and its saved key, what a label is (the most distinctive
words of a cluster of the picture shown, in the memories' language), zoom levels, the 12 label cap,
the footprint rule, the scope fallback, the limits (summary, topics and entity keys only; unsegmented
scripts; UMAP labels exist only once UMAP is done; labels are statistics, not meaning), and one
sentence that the labels follow the layout and so can differ between PCA and UMAP. The Map's existing
paragraph on distorted distances stays. No other docs name the map response.

## Risks and trade-offs

| Risk | Answer |
|---|---|
| Grid cuts a blob | Components of dense cells and per-level minimum sizes; a cut moves a label, not its words |
| Names are statistics, not meaning | Documented (D12); model-written names are a later option behind `nameClusters` |
| Flicker at a zoom threshold | Stateless rule, no animation; thresholds 2 and 4 are far from the fit zoom |
| Payload at 50 000 | About 3 MB more; measured in task 1.2; `u16` or a flag if needed, as a follow-up |
| Server time at 50 000 | Budget 5 s; stopword-set cache if missed |
| Short summaries misdetect language | `detect_language` already falls back to English under three words; wrong stopwords only add or drop a frequent word, which idf then handles |
| Unsegmented scripts | No label words from summaries; topics, entities or scope name them (limits in docs) |
| Terms leak across scopes | Dictionary built after the policy filter from returned rows; tested |
| Fixture layout does not nest | D11 trap and task 3.4 check |

## Follow-ups (not in this change)

- Model-written cluster names (option b) behind `nameClusters`.
- A request flag that skips terms when Labels is off, or a `u16` encoding, if the payload hurts.
- Word segmentation for unsegmented scripts.
- Labels from the full memory text.
- Hierarchical clustering that follows the density more closely than a grid (HDBSCAN-like).

## Decisions

The owner decided these (binding):
1. **Naming.** Keyword statistics (c-TF-IDF), no language model; model-written names may come later,
   with a clean seam and nothing built for it (D5).
2. **Zoom.** Labels differ by zoom level: broad when zoomed out, finer when zoomed in; no overlap; a
   label shows only when its cluster is large enough on screen (D6).
3. **Checkbox.** `Labels` in the Map toolbar, on by default, saved like the other Map settings (D7).

Decided in this design and confirmed in review (see "Settled in review"):
4. Clusters come from the visible 2D layout and are recomputed per projection (D1); the method is
   nested grid density with 3 levels and the parameters of D2.
5. Terms come from the server's map read, scored in the client (D3, D4).
6. Labels are DOM text over the canvas (D6).
7. Terms are always computed; there is no request flag (D3, D10).
8. Label cap 12; zoom factors 2 and 4; footprint 48 x 24 px and 60 % of the name width (D6).

The owner decided these after review (binding); the specs and tasks follow them:
9. **Source text for terms.** Decided (owner): (a) the summary, topics and entity keys, not the full
   memory text, so the map read never reads or tokenizes the full text of a memory (D3, D10).
   Reconsider if labels prove too thin on real data.
10. **Label legibility.** Decided (owner): (a) a flat 3 px `--surface` text stroke, no blur, offset
    or transparency; the owner accepts it under the D6 reject list of `add-memi-ui` (D6, DEV-2).
11. **Name for a cluster without a distinctive word.** Decided (owner): (a) the dominant scope when
    it holds at least 60 % of the cluster's points, else no name and no label (D5).

## Settled in review

- Decisions 4 to 8 are confirmed: they follow the owner's decisions 1 to 3, read only rows the
  scope policy returns, and add no setting, route or dependency.
- The spec's budget requirement asserts only what the tests check (240 ms and 1.5 s in vitest,
  5 s for a 10 000-memory read); the tighter numbers of D10 stay design targets, measured and
  recorded, as in the other perf tests.
- The rare-words scenario puts the number, short and long tokens in two rows each, so the test
  tells the token filters apart from the two-row rule.
- The screenshot gate includes UMAP, as D6 of `add-memi-ui` asks for both projections.
- Owner-confirmed after the implementation review: a label whose box would leave the plot is dropped,
  not shifted inward (D6 step 4).
- Owner-confirmed after the implementation review: stopwords come only from each row's detected
  language (`extract_keywords`), with no extra English list (D3).
