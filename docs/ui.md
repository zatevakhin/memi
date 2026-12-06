# Web UI

A read-only browser UI served by `memi serve`. It lists and shows memories, runs recall, follows the change feed and plots the embeddings. It changes nothing in the store.

## Start it

The UI is off by default. In the foreground:

```sh
memi serve --ui
```

Detached, then inspect, restart and stop:

```sh
memi server start --ui
memi server status
memi config show
memi server restart
memi server restart --ui --ui-host 127.0.0.1 --ui-port 0
memi server stop
```

- `memi server status` reports `ui.enabled` and `ui.url`, the address the listener actually bound. Open that URL.
- `memi config show` reports `server.ui`, `ui_host` and `ui_port` with their sources (`flag`, `env`, `file`, `default`). The port shown is the requested one; `0` asks for a free port.
- `memi server restart` with no options keeps the previous options, including `--ui`, the host and the requested port. Any option you pass replaces them all, so repeat `--ui`. To turn the UI off, `memi server stop`, remove `ui = true` from the file if set, and `memi server start` without `--ui`.
- If the address cannot be bound, startup fails with `invalid_config` and the server does not become ready.

## Settings

Highest first: flags, then environment, then `[server]` in `config.toml`.

| Flag | Environment | `[server]` | Default |
|---|---|---|---|
| `--ui` | | `ui` | off |
| `--ui-host` | `MEMI_UI_HOST` | `ui_host` | `127.0.0.1` |
| `--ui-port` | `MEMI_UI_PORT` | `ui_port` | `3041` |

```toml
[server]
ui = true
ui_host = "127.0.0.1"
ui_port = 3041
```

The UI listener is separate from the control socket and from MCP, and works with or without `--mcp`.

## Network exposure

The default `127.0.0.1` accepts local connections only. If you bind another address, for example `--ui-host 0.0.0.0`, anyone who can reach that address and port has read-only access to every memory the server's scope policy allows: text, metadata, history, usage counts and the change feed, plus the server status (paths, PID, options and effective settings, with secrets redacted). There is no authentication, token or Origin/Host check. They can also run recall, which sends query text to the configured embedding endpoint. A wildcard host is a listen address, not a browsing address: open `ui.url` with a host name or IP that reaches the machine.

## Reads only

The UI answers a fixed set of read operations and refuses everything else. Browsing, detail views and the Recall playground never record access, use or recall appearances, so looking at a memory does not strengthen it. `memi get` and the MCP `memory_get` tool record access unless you pass `--no-touch` or `no_touch`.

## Theme

The Theme control has Auto, Light and Dark. Auto follows the operating system. The choice is saved in the browser (`localStorage`, key `memi.theme`) and applied before the page paints. Nothing is stored on the server.

## Views

- **Overview**: store totals and per-scope counts by state and kind; embedding coverage, queue, endpoint health, last error and re-embedding progress; server and MCP status.
- **Memories**: a table for one scope with kind, state, pinned, stale, near-duplicate and text filters, and cursor paging. A row opens the detail panel: text, metadata, saved versions, links and lineage, usage counts and timestamps, embedding state and managed source.
- **Recall**: runs `recall` with the filters it supports and shows the server's ranks and score contributions. Absent signals, zero contributions and degraded semantic search are shown as different things.
- **Activity**: a live log of the change feed, newest first, the last 200 events since you opened the page. Affected memories link to their detail. It reconnects after a dropped connection and says when events were lost.
- **Map**: the embeddings in two dimensions (below).

## Map

PCA is computed by the server on each request, over every memory in the allowed scopes that has a usable embedding, whatever its state. A memory's point is the normalized mean of its chunk vectors. Memories without a usable vector (pending, disabled, failed) have no point. UMAP is computed in the browser from the leading PCA components; it can be slow on large stores and is unavailable for too few or degenerate points.

- **Color by** scope, kind or state. The legend lists each group with its count; colors repeat when there are more groups than colors.
- **Overlays**: the results of your latest Recall submission are marked and listed in the legend. In PCA, a semantic or hybrid query also shows a query marker. UMAP has no query marker.
- Click a point to open the same detail panel as the other views.

A 2-D layout distorts distances. In PCA the axes are only the first two components. In UMAP, neighbourhoods are meaningful but distances between clusters and cluster sizes are not. Use Recall for ranking, not the picture.

### Browser requirement

The Map renders with WebGPU and needs the `shader-f16` feature; there is no WebGL fallback. Without it the Map shows a plain unavailable message and every other view works. On Linux Chromium, launch with:

```
--enable-unsafe-webgpu --enable-features=Vulkan
```

plus one of:

- `--use-webgpu-power-preference=force-low-power`, to select an integrated GPU that exposes `shader-f16`;
- `--enable-dawn-features=vulkan_enable_f16_on_nvidia`, for NVIDIA.

## Build

The default build includes the UI and embeds it in the binary; nothing else is needed at run time. `cargo build` builds the UI from `web/ui` (it runs `npm ci` when `node_modules` is missing or `package-lock.json` changed, then `npm run build`), so the default build needs Node and npm. Editing `web/ui/src` or the other UI inputs is picked up by the next `cargo build`; no separate `npm run build` is needed. The build gzip-compresses the compressible assets (JavaScript, CSS, HTML, JSON, SVG, source maps, text, WebAssembly) before embedding them. The server sends them with `Content-Encoding: gzip` to clients that accept gzip and uncompressed to the others, and revalidates with `ETag`.

To embed a prebuilt UI instead, set `MEMI_UI_DIST` to a directory that contains `index.html` (for example the output of `npm --prefix web/ui run build`); the build then runs no npm. The Nix package does this with its separately built frontend.

`cargo build --no-default-features` omits the UI and needs no Node. The `--ui` flags still parse, but enabling the UI then fails with `invalid_config`.

## Develop and review

```sh
npm --prefix web/ui ci
npm --prefix web/ui run test
npm --prefix web/ui run test:e2e -- overview.spec.ts memories.spec.ts recall.spec.ts activity.spec.ts
```

`test` runs vitest. `test:e2e` runs Playwright in Chromium (`chromium` on `PATH`, or set `MEMI_UI_CHROMIUM`) against a throwaway server with a temporary home, a fake embedding endpoint and an ephemeral port; it never touches your own server. It builds the frontend and a test fixture in `target/e2e`. Playwright is not part of CI.

Headless Chromium has no WebGPU, so `map.spec.ts` runs headed on a virtual display with a Vulkan GPU. For example, on NixOS with an NVIDIA GPU:

```
nix shell nixpkgs#xvfb-run -c xvfb-run -a -s '-screen 0 1600x1200x24' env MEMI_UI_HEADED=1 MEMI_UI_VULKAN_ICD=/run/opengl-driver/share/vulkan/icd.d/nvidia_icd.json npm --prefix web/ui run test:e2e -- map.spec.ts
```

When `MEMI_UI_VULKAN_ICD` is set, `web/ui/playwright.config.ts` launches Chromium with the NVIDIA flags above and a few more. The specs save screenshots of each view in light and dark at 1440 and 1024 px wide to `web/ui/artifacts/`, which is gitignored.
