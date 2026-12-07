# Proposal: memi, a memory server with a CLI and MCP

## Why

The upstream runtime's `knowledge_*` tools give agents a scoped memory that consolidates raw entries into insights.
But the store lives inside the upstream runtime, and only its agents can reach it. Its retrieval is
keyword-only: FTS5 BM25 plus entity, topic and importance boosts. A memory phrased differently from
the question is not found.

memi takes those tools as its starting point and turns them into a generic, global memory: one store
that any agent reaches through any MCP client or from scripts, able to recall by meaning. Agents
decide what to keep and in which scope; memi stores, indexes and retrieves, and attaches no meaning
to scopes. Two things make recall by meaning possible without leaving SQLite or running a model inside
memi:
- small local embedding models, such as EmbeddingGemma 2 GGUF served by llama.cpp;
- the sqlite-vec extension.

A memory store with background work (embedding, re-embedding, the change feed) needs a single owner.
When every CLI call opens the database itself, that work brings worker leases, cross-process locking,
polling for changes, and long CLI calls that block the caller.

One long-running server owns the store instead, and every interface is a thin client of it.

## What Changes

A new repository, `memi`: one Rust binary that is a memory server (`memi serve`), its CLI client, and
an MCP add-on of the same server. Everything lives in one SQLite database.

- **Server (`memi serve`).** The single owner of the store.
  - It runs in the foreground. One server serves each store, enforced by locks.
  - It owns embedding and the change feed. Pending embeddings resume after a restart.
  - Clients reach it on a private Unix socket (0700 directory, 0600 socket) with a documented
    JSON-RPC protocol over newline-delimited JSON.
  - `memi server status|start|stop|restart` manage it. `start` detaches and waits for readiness.
    PID files are only hints.
  - Clients never start a server unless asked with `--start-server`.
  - Logs go to stderr through `tracing`; a systemd user service runs it permanently.
- **Records.** The model is taken from the upstream runtime's knowledge tools:
  - scoped memories with public UUIDv7 IDs, a summary and raw text, entities, topics and importance;
  - consolidation of memories into insights that keep their source lineage.

  Added:
  - memory kinds and pinning;
  - typed links;
  - versioned updates with history;
  - supersede and invalidate, for facts that stop being true;
  - idempotency keys on remember and consolidate;
  - folding of exact duplicates unless `allow_duplicate` is set, reporting any requested values that
    were not applied;
  - usage tracking: accesses by `get`, explicit `used` marks and recall appearances, with listings
    of stale and recently used memories.

  Scopes are opaque strings chosen by the caller, with a configurable default scope.
- **Retrieval.** `recall` has keyword (FTS5), semantic (sqlite-vec) and hybrid modes:
  - hybrid fuses rankings with Reciprocal Rank Fusion, then re-scores by importance, activation and
    pinning;
  - activation is memory decay: it grows with use and fades with time since use, and only affects
    ranking;
  - every score can be explained;
  - one recall searches several scopes, by default the default scope and `global`.

  Alongside recall: context briefings, similarity search and near-duplicate detection.
- **Embeddings.** Vectors come only from an external OpenAI-compatible endpoint: llama.cpp, Ollama,
  TEI or a hosted API. The server provides:
  - per-model task templates, with an EmbeddingGemma 2 preset;
  - Matryoshka truncation and chunking;
  - a durable queue with retries;
  - one embedding configuration at a time: changing the model re-embeds every memory in place.

  Writes never wait for embeddings. While the endpoint is down or memories are being re-embedded,
  recall falls back to keyword search within a time budget.
- **Retention.** Forget (reversible), purge (confirmed) and expiry. memi removes nothing on its own.
- **Sync and transfer.**
  - Markdown directories, such as `.agents/memories`, are synced as managed memories.
  - JSONL export and import, with a documented format. Memories from other systems come in through
    one-off conversion scripts, not built-in importers.
- **Change feed.** Every mutation appends a durable, sequence-numbered event, and followers get it
  within a second.
- **CLI (`memi`)**, in the style of the agent client CLI. Each command is a client of the server:
  - one request per invocation, under a deadline;
  - JSON or NDJSON on stdout, and stable exit codes;
  - explicit bounded waits, and recovery data;
  - local paths and files handled by the client;
  - `exec` batches over one connection.
- **MCP (`memi serve --mcp`)**, built on rmcp and running inside the server. It is reachable three
  ways:
  - Streamable HTTP on a private Unix socket (`mcp.sock`), by default.
  - `memi mcp`, a stdio bridge for clients that launch a process.
  - Optionally, Streamable HTTP over TCP: host, port and an optional token from flags, environment
    variables or the configuration.

  It is a generic MCP server with no client-specific tools. Every CLI operation is a tool with
  structured output. Sessions use profiles: `default`, `admin`, or user-defined. MCP adds:
  - resources for scopes, context briefings, memories and server health;
  - prompts;
  - a served skill.

## Non-goals

- **Models inside memi.** memi runs no embedding or language model and makes no LLM calls. Agents
  decide what to remember and how to consolidate, as in the upstream runtime ("the LLM decides what to consolidate;
  the tools provide CRUD"). Consolidation by the server through MCP sampling is a follow-up.
- **A CLI that works without the server.** Commands never open the store themselves, and fall back to
  nothing.
- **Knowing where an agent works.** memi has no notion of projects or workspaces and never asks
  clients for roots. The agent chooses the scope of every memory.
- **Compatibility with the upstream runtime.** memi has its own tools and formats. It does not offer the upstream runtime's
  `knowledge_*` tool names or import the upstream runtime's database. The upstream runtime, like any MCP client, can use memi
  through its MCP support.
- **Multimodal memories**, although EmbeddingGemma 2 embeds images, audio and video.
- **Approximate nearest-neighbour indexes.** v1 uses sqlite-vec's exact `vec0` search. The ANN indexes
  exist only in sqlite-vec 0.1.10 pre-releases.
- **A knowledge graph** with entity resolution or traversal queries. memi has typed links, supersession
  and invalidation.
- **Hosting for several users.** memi has one owner per server. It has no accounts and no per-user
  authorization beyond an optional MCP token, scope allowlists and read-only mode.
- **TLS, and a control protocol over TCP.** The CLI talks to the server only over the Unix socket.
  Remote MCP use goes over plain HTTP, through SSH tunnels or a reverse proxy.
- **Enabling MCP on a running server without a restart.** `memi server restart --mcp` does it in under
  a second.
- **Deferred to follow-ups:** a background job system, durable request IDs, socket activation and
  launchd, a reranker and diversification, retention policies and archiving, multiple embedding
  spaces, MCP resource subscriptions, completion, elicitation, progress, tasks and client logging.
- **Windows** in v1, because of Unix sockets. Nothing in the design rules it out later.
- **A web UI.**

## Capabilities

### New Capabilities

- `memory-server`: the server process. Covers ownership of the store, the Unix control socket, the
  JSON-RPC control protocol, bounds, streams, deadlines and cancellation, concurrency, resumption of
  pending embeddings, status and lifecycle, logs, graceful shutdown and migrations.
- `memory-records`: the record model and its write lifecycle. Covers scopes, identity, remember, get,
  list, update and history, supersede, invalidate and restore, pinning, links, consolidation into
  insights, usage tracking, statistics, the access policy and read-only mode.
- `memory-retrieval`: how memories are found. Covers keyword, semantic and hybrid recall, multi-scope
  recall, ranking with activation (decay), explanation, degradation, context briefings, similarity
  and near-duplicate detection.
- `embedding-pipeline`: how text becomes vectors. Covers the external endpoint, model presets and
  templates, dimensions and truncation, chunking, the server's durable queue, retries, re-embedding
  when the configuration changes, and endpoint health.
- `memory-retention`: how memories leave the active set. Covers forget and restore, purge, expiry,
  and the integrity of insights whose sources leave.
- `memory-sync`: bulk movement of memories. Covers Markdown source sync, and JSONL export and import.
- `memory-events`: the durable change feed. Covers event emission, cursor reads, prompt bounded
  following and event retention.
- `memory-cli`: the `memi` client contract. Covers requests and deadlines, the socket, local paths
  and files, output formats, exit codes, errors and recovery, batched bulk operations, waits, batches,
  configuration and `doctor`.
- `memory-mcp`: the MCP add-on. Covers enabling it, the socket, bridge and TCP transports with the
  optional token, profiles, tool parity and toolsets, structured results, annotations, read-only
  sessions, inline transfers, resources including health, prompts, bounded waits, cancellation,
  purge confirmation, the skill and instructions.

### Modified Capabilities

None. This is the repository's first change.

## Impact

- **New repository** `memi`: Rust 2024, one package, binary `memi`, a Nix flake with devShell and a
  NixOS module, and Ubuntu-only GitHub Actions CI for formatting, Clippy and tests. Linux and macOS
  remain supported; Nix build and flake checks run locally.
- **Dependencies:**
  - rusqlite with bundled SQLite (FTS5), and sqlite-vec 0.1.9, statically linked;
  - rmcp 3.12, with `server`, `macros`, `transport-async-rw`, `transport-io`,
    `transport-streamable-http-server`, `transport-streamable-http-server-session` and `skills-fs`;
  - axum and hyper, for HTTP over Unix and TCP sockets;
  - tokio, reqwest (rustls), clap, serde, schemars, uuid (v7), toml and fs2;
  - tracing and tracing-subscriber (`env-filter`, `json`), for logs on stderr;
  - whatlang, stop-words and rust-stemmers, for the keyword processing taken from the upstream runtime.
- **Files it writes:**
  - the store, configuration, state, logs, PID hint and sockets: under the platform's data, config,
    state and runtime directories, or under `MEMI_HOME`;
  - export files the user names (written by the CLI).
- **Files it reads:**
  - its configuration;
  - Markdown directories given to `memi sources sync` (read by the server);
  - import files (read by the CLI).
- **External interfaces:**
  - Unix domain sockets;
  - the OpenAI embeddings HTTP API (`POST <base>/embeddings`, float encoding), as served by llama.cpp,
    Ollama, TEI and hosted providers;
  - MCP 2025-11-25: tools with opt-in output schemas, resources, prompts and cancellation;
  - the MCP Skills extension (`io.modelcontextprotocol/skills`), as implemented by rmcp 3.12.
