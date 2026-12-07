# Proposal: keyword cluster labels on the Map, by zoom level

## Why

The Map shows thousands of memories as coloured squares. The colours name scopes, kinds or states, but
nothing says what a blob of points is about. A user finds a topic only by hovering single points or by
running a recall and looking for the highlighted results. The owner wants the Map to name its regions
the way a text atlas does: a few broad labels when zoomed out, finer labels when zoomed in.

The labels must not need a language model. memi runs none in-process (`openspec/config.yaml`), and a
label that costs a model call per cluster per projection would be slow and non-deterministic. Keyword
statistics are enough for a first version: the words that are frequent in a cluster and rare elsewhere
(c-TF-IDF, as BERTopic names topics) say what the cluster is about, in the language the memories are
written in.

## What Changes

- **Label terms in the map read.** `POST /api/map` also returns, next to the existing matrices, a word
  list and per-row word indexes built from each row's summary, topics and entity keys with the
  existing multilingual stopword filter and stemmer (`src/text.rs`). Words are shown unstemmed, occur
  in at least two returned rows, and come only from rows the scope policy allows.
- **Clusters from the visible layout.** The browser groups the points of the displayed layout (PCA, or
  UMAP once it is done) into up to three nested levels with a deterministic grid-density method. The
  clusters are recomputed whenever the layout changes, so labels always match the blobs on screen.
- **Names by keyword statistics.** Each cluster gets one to three words by c-TF-IDF, with no word used
  by two clusters of a level, children not repeating their parent's words, and a fallback to the
  dominant scope or no label. Naming is its own function, so a later model-written name can replace it
  without touching clustering or drawing.
- **Labels by zoom.** At the fit zoom the Map shows a few broad labels; at 2 times and 4 times the fit
  zoom, finer labels replace the broad ones where the sub-clusters are large enough on screen. A label
  shows only when its cluster's footprint is large enough, labels never overlap, and at most 12 show.
  Labels are flat text in `--text` with a `--surface` outline, laid over the canvas.
- **A `Labels` checkbox** after Color by in the Map toolbar, on by default, saved in `localStorage`
  (`memi.map.labels`) and restored before the first draw like the projection and colour grouping.
- **Docs and tests.** `docs/ui.md` describes labels. Rust tests cover the map read, vitest covers
  clustering, naming and placement, and Playwright covers zoom, overlap, theme, the checkbox and
  reload, with the screenshot gate in both themes at 1440 and 1024 px.

## Non-goals

- Names written by a language model (option b of the owner's decision). Only the seam is kept: naming
  is one function from clusters and terms to names.
- Using Embedding Atlas's own view, its density clusters, `queryClusterLabels` or label levels
  (`add-memi-ui` DEV-3). They are a reference design only.
- Clustering in the embedding space or on the server, so labels would no longer match the blobs on
  screen.
- Labels from the full memory text, from usage, or from relations. Summary, topics and entity keys only
  (design, owner decision 9).
- Label editing, pinning, colouring labels by group, clickable labels, a label legend, label
  animation, hover cards, a cap or level setting, or labels on the Graph.
- Word segmentation for scripts written without spaces (Chinese, Japanese, Thai): such summaries give
  no usable words, and clusters of them are named from topics, entities or their scope.
- Caching terms or clusters across map reads, or a request flag that skips the terms.
- Any change to PCA, UMAP, fit, colours, the legend groups, the detail view or the other views.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `memory-ui`: ADDED requirements for the label terms of the map read, clustering of the visible
  layout, naming, zoom-dependent placement, label styling, the Labels checkbox and the performance
  budget. MODIFIED "Map remembers its settings" so that it also saves the labels switch.

## Impact

- **HTTP API (UI listener):** `POST /api/map` gains three response fields, `terms`,
  `row_terms_u32le` and `row_term_starts_u32le`. The request is unchanged. Existing fields and rows
  are unchanged. No new route; the read allowlist is unchanged.
- **Browser storage:** one new `localStorage` key, `memi.map.labels` (`on` or `off`). The archived
  UI rework (`add-memi-ui` design D4.4 and its "Not in the rework" list) held the Map settings to two;
  the owner's decision 3 adds this one (DEV-1).
- **Store and embedding endpoint:** no schema change, no migration, and no request to the embedding
  endpoint. The map read selects `topics_json` and `entities_json` in addition to the columns it reads
  today.
- **Dependencies:** none new. The server reuses `whatlang`, `stop-words` and `rust-stemmers` through
  `src/text.rs`; the browser adds no package. The UMAP WASM of Embedding Atlas is unchanged.
- **Payload:** the 10 000- and 50 000-memory map responses grow by about 0.6 and 3 MB (design D3).
- **Files:** `src/ui/map.rs`, new `src/ui/map_terms.rs`, `src/text.rs` (only if the perf budget needs a
  cached stopword set), `web/ui/src/map.ts`, `Map.tsx`, `MapCanvas.tsx`, new `mapLabels.ts` and
  `MapLabels.tsx`, `web/ui/index.css`, the browser fixture (`tests/ui_browser_fixture.rs`,
  `web/ui/e2e/fixture.ts`), `docs/ui.md`.
- No component is carried over from another code base. `src/text.rs` is already adapted from the
  upstream knowledge layer; this change reuses it (design D3).
