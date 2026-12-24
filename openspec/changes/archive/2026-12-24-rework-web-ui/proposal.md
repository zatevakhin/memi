# Rework the web UI

## Why

The engine provides mechanisms and packages define meaning, so every store looks different. The current UI knows the six kinds of `core` by name: `web/ui/src/map.ts` fixes their colours, `Graph.tsx` draws every other kind in the colour of `note`, the Map puts those kinds into a grey "Other" and Recall offers only the six as a filter. A store with its own packages, the main case, looks like a store of leftovers.

The pages also answer few of a person's questions. Overview lists engine counters, Graph is empty until somebody brings an ID, Activity starts empty on every visit, and Views asks for IDs to be typed.

## What Changes

- The UI's code knows only what the engine has. Every other name, description, accepted value, column and relation comes from the catalog of the open store. A package with names nobody has seen works on every page without a UI change.
- **Home** replaces Overview, **Search** replaces Memories and Recall, and **Graph** opens with the store's own types and how they are connected. An **entity page** and a package **reference page** are new. Views, Map, Context and Activity are rebuilt on the same rules.
- One detail panel for a record and one search (Ctrl+K) on every page. Live updates on every page.
- Records that are not current stand apart: `graph` returns current neighbours first, the Graph has one node for each other state, the Map hides them until asked, and Home counts them.
- The server gains four things for the UI alone: `overview`, `entities` and `activity` reads, and each record's type on the Map. `entity.list` and `entity.show` become callable from the UI. `activity` replaces the UI's `events` stream.
- SvelteKit (static build, hash routing) with Bits UI replaces React.

## Non-goals

- Changing anything through the UI, or preparing for it.
- Dashboards, cards, views or colours that ship with the UI, and UI settings stored on the server.
- Changes to the store, its schema, writing, search, the CLI, the MCP tools or their schemas, except for the order in which `graph` returns neighbours.
- Redirects from old links, or running both UIs side by side.
- The visual design: this change specifies behaviour.

## Capabilities

### Modified Capabilities

- `memory-ui`: the pages, their live updates and the reads behind them.
- `memory-graph`: the order of the neighbours in `graph`.

## Impact

- `src/ui.rs`, `src/ui/`, `web/ui`, the frontend steps in `build.rs` and `flake.nix` where file names change, `docs/ui.md` and `README.md`.
- External interfaces: the UI's own HTTP reads under `/ui/api/`, used by the bundled page only. `graph` returns the same fields in another order, and other nodes where it is cut at 100. No other embedding endpoint, MCP, CLI or database interface changes.
- npm dependencies: Svelte, SvelteKit with its static adapter and Bits UI replace React. The binary still embeds a static build.
