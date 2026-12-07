# Design: memi

## Context

The motivation is in proposal.md (Why). All facts below were checked on 2026-12-04.

**The upstream agent runtime** (`main`, MIT, the same license memi will use):
- Five agent tools, `knowledge_ingest`, `knowledge_query`, `knowledge_consolidate`,
  `knowledge_list_unconsolidated` and `knowledge_stats`, work over a `KnowledgeStore` trait with one
  SQLite implementation.
- memi takes the record model, retrieval code and reconciliation logic from them (D5). That is the
  only relationship: memi is a generic MCP server with its own tools and formats, and the upstream runtime is one
  MCP client among others.

**The agent client CLI** gives the client output contract: JSON with `ok`, exit codes 0 to 4, `recovery` data,
explicit bounded waits and `exec` batches.

**The upstream MCP server** gives the bearer check for MCP over HTTP: the token digest compared in constant time.

**Libraries:**
- rmcp 3.12.0, in the local registry:
  - `transport-async-rw` serves MCP over any `AsyncRead`/`AsyncWrite`.
  - `StreamableHttpService::new` takes a service factory that does not see the HTTP request, so
    per-session options come from the URL path, with one service per profile.
  - Sessions need `transport-streamable-http-server-session`.
  - The Skills extension (SEP-2640) is implemented.
- sqlite-vec:
  - 0.1.9 is the latest stable release: exact `vec0` search with partition keys, auxiliary columns,
    distance constraints and working deletes;
  - the ANN indexes exist only in 0.1.10 pre-releases;
  - it registers through `sqlite3_auto_extension`.
- rusqlite 0.43 with `bundled` ships SQLite 3.54.1 with FTS5, the same version the upstream runtime uses.

**EmbeddingGemma 2:**
- 768-d output, with Matryoshka truncation to 512, 256 or 128, after which vectors must be
  re-normalized;
- 8K context and 100+ languages;
- task prefixes required: `task: search result | query: …` for queries, `title: … | text: …` for
  documents;
- fp16 breaks the model; use bf16 or f32;
- the GGUF is `ggml-org/embeddinggemma-2-GGUF`: Q8_0 is 310 MB, BF16 is 558 MB.

**llama.cpp `llama-server`:** `--embeddings` serves `POST /v1/embeddings`; each input must fit in
`--ubatch-size`, or the server answers "input is too large to process".

## Goals / Non-Goals

**Goals:**
- One process owns the store and all background work, so CLI calls never block on it and every
  interface sees the same state at once.
- One operation catalog drives the control protocol, the CLI and MCP, so parity holds by
  construction.
- Everything lives in one SQLite file: records, full-text index, vectors, the embedding queue and
  events.
- No network call on the write path, and only bounded ones on the read path.
- memi never guesses context and never decides on its own what to keep. Scopes are opaque strings
  chosen by the agent. Nothing is removed automatically. Usage only changes ranking.
- Small v1: features that wait for real use stay out (see proposal Non-goals).

**Non-Goals (design level, beyond the proposal's):**
- No in-process fallback: when the server is down, clients fail fast.
- No tokenizer in memi. Chunk sizes are in characters, and oversized inputs are handled when the
  endpoint rejects them (D10).
- No schema downgrades, and no protocol version negotiation. Each side checks for one current
  protocol number.

## D1. Process model

```mermaid
flowchart LR
    subgraph clients["clients (short-lived)"]
        cli["memi CLI<br/>one request per run"]
        bridge["memi mcp<br/>stdio bridge"]
        raw["scripts<br/>(socat, any language)"]
    end
    subgraph server["memi serve (one per store)"]
        ctl["control listener<br/>JSON-RPC, NDJSON"]
        mcpd["MCP engine (rmcp)<br/>sessions and profiles"]
        ops["operation catalog"]
        worker["embedding worker"]
        usage["usage accumulator"]
        feed["change feed<br/>(durable and broadcast)"]
        store["store: one writer thread<br/>plus a reader pool"]
    end
    http["HTTP MCP clients"]
    db[("memi.db")]
    ep["embedding endpoint<br/>llama-server --embeddings"]
    cli -- "memi.sock" --> ctl
    raw -- "memi.sock" --> ctl
    bridge -- "memi.sock: mcp.attach" --> mcpd
    http -- "mcp.sock, or TCP<br/>(optional token)" --> mcpd
    ctl --> ops
    mcpd --> ops
    ops --> store
    ops --> usage --> store
    worker --> ep
    worker --> store
    store --> db
    store --> feed
    feed --> ctl
```

**The server owns:**
- the store, with exactly one writer;
- the embedding queue and worker;
- the usage accumulator;
- event pruning;
- the MCP engine.

**Clients own** argument parsing, local paths and files, output rendering, and waiting.

Why one server:
- **One owner removes coordination machinery:** no worker leases, no cross-process health tables,
  no polling for changes, no write contention between CLI processes. The writer is a single thread,
  the worker a task, and notifications a broadcast channel.
- **Long work never blocks a client.** Embedding and re-embedding run in the server; clients wait
  only when asked, with a bound.

## D2. Endpoints

**Paths:**

| Item | `MEMI_HOME` set | Linux | macOS |
|---|---|---|---|
| store | `$MEMI_HOME/memi.db` | `$XDG_DATA_HOME/memi/memi.db` | `~/Library/Application Support/memi/memi.db` |
| config | `$MEMI_HOME/config.toml` | `$XDG_CONFIG_HOME/memi/config.toml` | `~/Library/Application Support/memi/config.toml` |
| state (log, PID hint) | `$MEMI_HOME/state/` | `$XDG_STATE_HOME/memi/` | `~/Library/Application Support/memi/state/` |
| runtime (sockets, socket lock) | `$MEMI_HOME/run/` | `$XDG_RUNTIME_DIR/memi/`, else `<state>/run/` | `<state>/run/` |

**Ownership:**
- `serve` takes `fs2` exclusive locks on `<store>.lock` and `<runtime>/memi.lock`, before it opens the
  store or touches a socket. A held lock gives `daemon_running`, naming the lock and the PID hint.
- Locks die with the process, even after SIGKILL, so removing a stale socket after taking the lock is
  safe.
- `<runtime>/memi.pid` is only a hint, for humans and `status`. Nothing signals a process based on it.

**Unix sockets** (`memi.sock` for control; `mcp.sock` with `--mcp`):
- The runtime directory is created with mode 0700, and sockets are set to 0600 right after `bind`.
  File permissions are the only access control on the sockets.
- Path length is checked before binding: under 108 bytes on Linux, 104 on macOS. Errors are
  `invalid_config` and name the path.

**MCP over TCP** (opt-in):
- Enabled when a port is set: `--mcp-port`, `MEMI_MCP_PORT` or `[server] mcp_port`. The host comes
  from `--mcp-host`, `MEMI_MCP_HOST` or `mcp_host`, default `127.0.0.1`.
- Optional token from `--mcp-token`, `MEMI_MCP_TOKEN` or `mcp_token`. When set, every request must
  carry `Authorization: Bearer <token>`. The server compares SHA-256 digests in constant time, as in the upstream MCP server.
  Without a token there is no authentication, as for the upstream runtime's ACP (decision 0017): put a proxy in
  front if needed.
- Requests with an `Origin` header naming a non-loopback origin are refused (HTTP 403), as the MCP
  Streamable HTTP specification requires against DNS rebinding.
- No TLS; remote use goes through a reverse proxy or an SSH tunnel.

The control protocol has no TCP listener: the CLI always talks to the Unix socket.

## D3. Control protocol

JSON-RPC 2.0, one UTF-8 JSON object per line, over the control socket.

```text
$ socat - UNIX-CONNECT:$XDG_RUNTIME_DIR/memi/memi.sock
> {"jsonrpc":"2.0","id":1,"method":"hello","params":{"protocol":1,"client":{"name":"socat","version":"0"}}}
< {"jsonrpc":"2.0","id":1,"result":{"server":{"name":"memi","version":"0.1.0","build":"1a2b3c4"},"protocol":1,"features":{"mcp":true}}}
> {"jsonrpc":"2.0","id":2,"method":"remember","params":{"text":"Deploys run on Fridays","scope":"myapp","_meta":{"timeout_ms":30000}}}
< {"jsonrpc":"2.0","id":2,"result":{"created":true,"memory":{"id":"0199…","scope":"myapp","…":"…"}}}
> {"jsonrpc":"2.0","id":3,"method":"events.follow","params":{"since":120,"until_count":1,"timeout_ms":60000}}
< {"jsonrpc":"2.0","method":"stream","params":{"id":3,"item":{"seq":121,"kind":"memory.created","…":"…"}}}
< {"jsonrpc":"2.0","id":3,"result":{"type":"done","reason":"count","next_since":121}}
```

**Methods:**
- Operation names: `remember`, `recall`, `used`, … Groups use dots: `link.add`, `sources.sync`,
  `embeddings.reindex`.
- Control methods: `hello`, `server.status`, `server.stop`, `mcp.attach`, and `cancel` (a notification
  with `{"id": …}`).

**Results:**
- The CLI's JSON output is `{"ok": true, …result}`. Errors map to JSON-RPC errors: `code` -32000,
  `message`, and `data` holding `code`, `retryable`, `details` and `recovery`.
- Unknown methods and malformed JSON use the standard JSON-RPC codes.

**`_meta`:** `timeout_ms` (relative) and `no_touch` (record no usage, D9).

**Streams:** `stream` notifications carry `{id, item}`, followed by exactly one final response.
Requests on one connection run concurrently, up to 32, matched by `id`.

**Limits:**
- 8 MiB per line, enforced while reading, so an oversized line is never buffered whole.
- 256 connections.
- A 30 s write timeout per connection. A slow reader is dropped and never back-pressures the
  broadcast.
- Each connection's notifications go through a bounded queue. Overflowing it ends the stream with
  reason `lagged`, giving the last `next_since`, and the client resumes from that cursor.

**Lost replies.** There is no request log. A client that loses the connection after sending a write
reports `recovery.outcome: unknown`. Safe retries come from idempotency keys on `remember` and
`consolidate` and from exact-duplicate folding; `supersede`, `link`, `forget`, `invalidate`, `purge`
and `import` are already safe to repeat (refused, no-op or skipped). A repeated `update` only
increments `version` again, or fails with `conflict` when `expected_version` is given.

**`mcp.attach`:**
- Params: `{profile, client}`. After the success response line, the connection carries raw MCP:
  newline-delimited JSON-RPC both ways.
- The server serves an rmcp session on the stream halves, through `transport-async-rw`. The bridge
  copies bytes between its stdio and the socket.
- A closed socket makes the bridge exit 2. Closed stdin makes it shut down its write side and exit 0
  once the server closes.

The protocol is documented in `docs/protocol.md`. A test drives every documented example through a
raw socket, so the documentation cannot drift.

## D4. Lifecycle

**`memi serve [--mcp] [--mcp-host H] [--mcp-port P] [--mcp-token T] [--socket PATH] [--db PATH]
[--read-only] [--allow-scope PATTERN]... [--log-format text|json]`** starts up in this order:
1. Resolve configuration: flags, then env, then file, then defaults. An invalid configuration exits 1.
2. Take the locks, or exit 2 with `daemon_running`.
3. Open the store and migrate it. `schema_too_new` exits 2.
4. Compare the embedding configuration with the stored one; on a difference, delete the vectors and
   mark every live memory `pending` (D10).
5. Bind the sockets and, if configured, the MCP TCP port.
6. Write the PID hint.
7. Start the worker, the usage accumulator, the maintenance task and the MCP engine.
8. Log `ready`. Readiness means `server.status` answers through the socket.

**Shutdown**, on SIGINT, SIGTERM or `server.stop`, within 10 s:
1. Stop accepting connections.
2. Answer in-flight requests, or end them with `server_stopping`; end streams and waits the same way.
3. Close MCP sessions.
4. Let the worker abandon its in-flight batch; the rows stay `pending`, because claims are in memory.
5. Flush the usage accumulator.
6. Checkpoint the WAL (`PRAGMA wal_checkpoint(TRUNCATE)`) and close the store.
7. Remove the sockets and the PID hint, and release the locks.

**`memi server start [serve options] [--timeout 10s]`:**
- If `server.status` answers, the result is `already_running`.
- Otherwise it renames `server.log` to `server.log.1` and spawns `current_exe() serve <options>`:
  in a new session (`setsid` in `pre_exec`), with stdin from `/dev/null`, stdout and stderr appended
  to `<state>/server.log`, and the caller's `MEMI_*` environment.
- `--mcp-token` is never put on the child's command line, where other local users could read it:
  the child gets the token in `MEMI_MCP_TOKEN`, plus `MEMI_MCP_TOKEN_FROM_FLAG=1` so that it still
  reports the token's source as `flag` (which `restart` relies on). Without `--mcp-token`, the
  marker is removed and the caller's `MEMI_MCP_TOKEN`, if any, is inherited as an env token.
- It polls the socket until `server.status` answers, the child exits, or the timeout passes. If the
  child exits first, the command reports its exit status and the last 20 log lines; an
  `invalid_config` error from the child keeps that code.
- The server never forks itself.

**`memi server stop [--timeout 30s]`:** sends `server.stop`, then waits until the socket lock can be
taken briefly (proof of exit). With no server answering, the result is `already_stopped`. Stale
socket and PID files are reported, never acted on.

**`memi server restart [serve options]`:** reads the running server's options from `server.status`,
stops it, and starts it with the given options, or else the old ones. The bearer token is the
exception: `server.status` never contains it, so restart reuses the previous options except a
flag-only bearer token, which must be supplied again with `--mcp-token`. If the running server's
token came from a flag (status `config.mcp_token.source` is `flag`) and no `--mcp-token` is given,
restart refuses with `invalid_argument` before sending `server.stop`, and the running server is
left untouched. A token from `MEMI_MCP_TOKEN` or `mcp_token` is read again from that source. The
same refusal applies when the new options keep TCP MCP but would resolve no token at all.

**`--start-server` (or `MEMI_START_SERVER=1`):** on `daemon_unavailable`, a client runs
`server start` with the configured server options, then retries its request once.
`memi mcp --start-server` also adds `--mcp`. Nothing else ever starts a server.

**Status** (`server.status`):

```json
{"state":"running","pid":4242,"version":"0.1.0","build":"1a2b3c4","protocol":1,
 "started_at":"…","store":{"path":"…/memi.db","schema":1,"size_bytes":1234567},
 "socket":"/run/user/1000/memi/memi.sock",
 "mcp":{"enabled":true,"socket":"/run/user/1000/memi/mcp.sock","tcp":"127.0.0.1:3040",
        "token":true,"sessions":2,"profiles":["default","admin"]},
 "embedding":{"state":"ok","model":"embeddinggemma-2","dims":768,"worker":"idle",
              "pending":0,"failed":0},
 "subsystems":{"store":"ok","embedding":"ok","mcp":"ok"},
 "options":["--mcp","--mcp-port","3040"]}
```

`token` only says whether a token is set; the value never appears. The same data backs the
`memi://health` resource.

**Logging:**
- `tracing` with `tracing-subscriber` (`env-filter`, `fmt`, `json`), the same stack as the upstream MCP server.
- Every process logs to stderr only. The filter comes from `MEMI_LOG`, else `RUST_LOG`; the default is
  `info` for `serve` and `warn` for commands; `-v` and `-vv` raise it. `--log-format text|json` picks
  the format.
- At `info` the server logs start and stop, listeners, migrations, re-embedding, endpoint up and down
  transitions, and MCP sessions opening and closing.
- Requests are `debug` spans with method, duration and error code, never parameters or content.
- Storage is left to whatever runs the server: journald under systemd, or `server.log` (plus
  `server.log.1`) for `server start`. No rotation in the process.

## D5. What memi takes from the upstream runtime

| Upstream piece | Source | In memi | |
|---|---|---|---|
| Domain types: `IngestRequest`, `KnowledgeEntry`, `Consolidation`, `KnowledgeStats`, `KnowledgeFilter`, `QueryOpts` | `crates/agent-core/src/knowledge/mod.rs:26-256` | Entries and consolidations become one `memories` table with a `kind`. A consolidation becomes a memory of kind `insight`, with `derived_from` links to its sources. | adapted |
| Identity contract: the row `id` never leaves; `public_id` is UUIDv7 | `mod.rs:53-58`, `sqlite.rs:178` | Unchanged. | copied |
| Scope policies: `PermissiveScopePolicy`, `RestrictedScopePolicy` (own session plus prefixes) | `mod.rs:433-515` | A server-wide allowlist of exact scopes and `prefix*` patterns that also filters listings; MCP profiles can narrow it. No sessions, so "own session" is dropped. | adapted |
| `run_blocking`: `Arc<Mutex<Connection>>` plus `spawn_blocking` | `crates/agent-sqlite/src/knowledge/sqlite.rs:29-41` | One writer thread fed by a channel, plus 4 reader connections through `spawn_blocking`. | adapted |
| Schema: entries, consolidations, entity and topic junctions, ingestion log, FTS5 with triggers | `crates/agent-sqlite/src/session/schema.rs:485-625` | One `memory_terms` table; one contentless-delete FTS5 table kept by the store layer (D8); idempotency keys instead of the ingestion log; `links` instead of consolidation source JSON. | adapted |
| Multilingual keyword processing: `whatlang`, `stop-words`, Snowball, `extract_keywords`, `stem_keywords`, `normalize_term` | `crates/agent-core/src/knowledge/text_processing.rs` | Copied verbatim with its tests. | copied |
| Injection-safe FTS query: quoted, `OR`-joined terms | `sqlite.rs:942-955` | Unchanged. | copied |
| BM25 weights: summary 10, text 1, source 0.5; insight 5 | `sqlite.rs:1055-1093`, `1138-1145` | One table: summary 10, text 1, topics 4, entities 4, source 0.5. | adapted |
| Hybrid score: `-bm25 + 2·entity + 2·topic + 5·importance` | `sqlite.rs:1004-1083` | Replaced by RRF with bounded priors (D9). | dropped |
| Tie-breaks: `created_at DESC, id DESC` | `sqlite.rs:1068` | Unchanged, by public ID. | copied |
| An empty keyword set returns the most recent entries | `sqlite.rs:973-992` | Narrowed to a blank query (DEV-8); a non-blank query whose keywords are all stop words finds nothing. | adapted |
| Tool defaults and ranges | `crates/agent-services/src/tools/builtins/knowledge_*.rs` | Unchanged for the matching memi operations. | copied |
| Consolidate marks only sources not yet consolidated | `sqlite.rs:386-454` | Kept; sources are now checked atomically (the upstream runtime ignores unknown IDs). | adapted |
| Stats | `sqlite.rs:488-547` | Extended with states, kinds, pins, embedding coverage and never-used counts. | adapted |
| Retention: `max_age_days`, `max_entries`, `archive_raw_text` | `sqlite.rs:549-640` | Not in v1: no automatic removal. Forget, purge and expiry instead. | dropped |
| `is_source_ingested` and `mark_source_ingested` | `sqlite.rs:642-682` | Replaced by idempotency keys. | adapted |
| Protocol sources: key and fingerprint upsert, deactivation, never adopting user entries | `sqlite.rs:684-903`, `crates/agent-runtime/src/<agent-files>/memory.rs` | Managed sources with keys `<source>:<layer>:<id>`, trim-and-lowercase IDs, SHA-256 file fingerprints, named importance levels (`memory.rs:83-100`) and the 120-character summary fallback (`memory.rs:144-158`). | adapted |
| `KnowledgeIngested` and `KnowledgeConsolidated` events driving threshold schedules | `crates/agent-protocol-types/src/events.rs:1225-1236` | A durable change feed with prompt following (D14). | adapted |
| Consolidation logic lives in prompts | `crates/agent/examples/prompts/research_journal.txt` and siblings | MCP prompts and the `memi` skill. | adapted |
| Tool names, argument names and output text of the `knowledge_*` tools | `knowledge_*.rs` | Not copied; memi has its own `memory_*` tools and structured results. | dropped |
| `connections` hidden from the ingest tool | `knowledge_ingest.rs:164` | Exposed. | adapted |
| `is_read_only() == true` on ingest and consolidate | `knowledge_ingest.rs:29-32` | Not copied; annotations describe the store accurately. | dropped |
| Repository knowledge (`repo_knowledge_*`) | `crates/agent-knowledge` | Out of scope. | dropped |

About 700 lines are copied, not depended on, because the upstream runtime's `agent-core` brings the agent
runtime's dependency tree. Copied files keep a header naming their upstream origin and commit.

## D6. Operation catalog and crate layout

**Crate.** One package, `memi`: a library and the binary.

**Modules:** `model`; `store` (schema, migrations, writer thread, readers, events); `text` (copied
from the upstream runtime); `retrieval`; `usage`; `embed`; `ops` (the catalog); `render`; `server` (sockets, locks,
lifecycle, maintenance); `protocol`; `client`; `cli`; `mcp`; `config`.

**Catalog.** Each operation has a request type and a result type, both `serde` and
`schemars::JsonSchema`, and metadata: method name, CLI path, toolset, and flags (read-only,
destructive, idempotent, streaming). The server dispatches protocol methods through the catalog. The
CLI maps clap arguments onto request types. MCP builds its tool list from the same schemas, filtered by
the session's profile.

**Parity tests** check that every operation has a protocol method, a CLI subcommand and an MCP tool,
that their schemas match, and that the CLI-only list is exact.

## D7. Storage: SQLite, FTS5 and sqlite-vec

**Choosing the vector extension:**

| Option | Verdict |
|---|---|
| **sqlite-vec 0.1.9** (asg017, MIT/Apache-2.0) | **Chosen.** Pure C, built by its crate and linked statically, registered with `sqlite3_auto_extension`. `vec0` has cosine distance, a scope partition key, auxiliary columns, KNN with `k`, distance constraints and real deletes. Widely used and maintained. Search is exact. |
| sqlite-vec 0.1.10 ANN (rescore, IVF, DiskANN) | Later. Still pre-release; adopting it is a re-embed. |
| SQLite AI `sqlite-vector` | Rejected: Elastic License 2.0, not open source. |
| libSQL or Turso vectors | Rejected: a fork or a rewrite instead of SQLite. |
| vectorlite (HNSW) | Rejected: C++ loadable extension, less active, hard to link statically. |
| sqlite-vss | Rejected: deprecated. |
| BLOBs with a cosine UDF | Rejected: sqlite-vec already does this with SIMD. |

**Size and speed.** A 768-d f32 vector is 3 KiB. Partitioning by scope bounds each KNN to the scopes
searched. Above about 50k memories in one scope, the documented choice is EmbeddingGemma 2 at 256-d:
1 KiB per vector, MTEB multilingual 60.41 against 61.36. The perf smoke test measures it.

**Connections inside the server:**
- One writer thread owns the only read-write connection. Writes arrive as closures over a channel and
  each runs in `BEGIN IMMEDIATE … COMMIT`. After each commit the writer publishes the transaction's
  events on a `tokio::sync::broadcast` channel.
- Four reader connections, opened `query_only`, serve reads through `spawn_blocking`; with WAL,
  readers never wait for the writer.
- The worker, the usage flush and imports write in batches of at most 1,000 rows or about 50 ms, so a
  user request waits behind at most one batch.

**Pragmas:** `journal_mode=WAL`, `synchronous=NORMAL`, `foreign_keys=ON`, `temp_store=MEMORY`,
`busy_timeout=5000` (only relevant when external tools lock the file), and `secure_delete=ON`, which
backs the purge guarantee.

**Migrations.** The schema version is `PRAGMA user_version`; migrations are embedded, forward only,
and each runs in one transaction at server start.

## D8. Schema

```sql
CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
  -- store id, creator version, and the embedding configuration:
  -- embedding.model, embedding.dims, embedding.query_template, embedding.document_template,
  -- embedding.fingerprint (SHA-256 of the four); bookkeeping: embedding.enabled,
  -- embedding.generation (current vector set) and embedding.reembedding (a reset is in progress)
CREATE TABLE scopes (id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE,
                     created_at TEXT NOT NULL, updated_at TEXT NOT NULL);

CREATE TABLE memories (
  id INTEGER PRIMARY KEY,                       -- internal only
  public_id TEXT NOT NULL UNIQUE,               -- UUIDv7
  scope_id INTEGER NOT NULL REFERENCES scopes(id),
  kind TEXT NOT NULL CHECK (kind IN ('note','fact','preference','procedure','event','insight')),
  summary TEXT NOT NULL,
  summary_defaulted INTEGER NOT NULL DEFAULT 0, -- drives `title: none` (D10)
  text TEXT NOT NULL,
  text_hash TEXT NOT NULL,                      -- exact-duplicate check (trimmed text)
  source TEXT NOT NULL,
  entities_json TEXT NOT NULL DEFAULT '[]',
  topics_json TEXT NOT NULL DEFAULT '[]',
  connections_json TEXT NOT NULL DEFAULT '[]',
  metadata_json TEXT NOT NULL DEFAULT '{}',
  importance REAL NOT NULL DEFAULT 0.5 CHECK (importance BETWEEN 0 AND 1),
  pinned INTEGER NOT NULL DEFAULT 0,
  status TEXT NOT NULL DEFAULT 'live'
    CHECK (status IN ('live','superseded','invalidated','inactive','forgotten')),
  status_reason TEXT,
  status_before_forget TEXT,
  version INTEGER NOT NULL DEFAULT 1,
  idempotency_key TEXT,                         -- remember and consolidate
  managed_source TEXT, managed_layer TEXT, managed_key TEXT, managed_fingerprint TEXT,
  created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
  consolidated_at TEXT, expires_at TEXT, invalidated_at TEXT, forgotten_at TEXT,
  -- usage (D9); not versioned, no events
  access_count INTEGER NOT NULL DEFAULT 0, last_accessed_at TEXT,
  use_count INTEGER NOT NULL DEFAULT 0, last_used_at TEXT,
  recall_count INTEGER NOT NULL DEFAULT 0, last_recalled_at TEXT
);
CREATE UNIQUE INDEX memories_idem ON memories(scope_id, idempotency_key) WHERE idempotency_key IS NOT NULL;
CREATE UNIQUE INDEX memories_managed ON memories(scope_id, managed_key) WHERE managed_key IS NOT NULL;
CREATE INDEX memories_scope_status ON memories(scope_id, status, created_at);
CREATE INDEX memories_dup ON memories(scope_id, text_hash) WHERE status = 'live';
CREATE INDEX memories_unconsolidated ON memories(scope_id, created_at)
  WHERE consolidated_at IS NULL AND status = 'live';

CREATE TABLE memory_terms (
  memory_id INTEGER NOT NULL REFERENCES memories(id) ON DELETE CASCADE,
  field TEXT NOT NULL CHECK (field IN ('topic','entity')),
  value TEXT NOT NULL, normalized TEXT NOT NULL);
CREATE INDEX memory_terms_lookup ON memory_terms(field, normalized);

CREATE TABLE memory_versions (memory_id INTEGER NOT NULL REFERENCES memories(id) ON DELETE CASCADE,
  version INTEGER NOT NULL, snapshot_json TEXT NOT NULL, replaced_at TEXT NOT NULL,
  PRIMARY KEY (memory_id, version));

-- Public IDs, so an insight's derived_from survives a purge of its source.
CREATE TABLE links (from_id TEXT NOT NULL, to_id TEXT NOT NULL, relation TEXT NOT NULL,
  created_at TEXT NOT NULL, PRIMARY KEY (from_id, to_id, relation));
CREATE INDEX links_to ON links(to_id, relation);

CREATE TABLE near_duplicates (a_id TEXT NOT NULL, b_id TEXT NOT NULL,
  similarity REAL NOT NULL, detected_at TEXT NOT NULL, PRIMARY KEY (a_id, b_id));

CREATE VIRTUAL TABLE memories_fts USING fts5(summary, text, topics, entities, source,
  content='', contentless_delete=1, tokenize='porter unicode61 remove_diacritics 2');

-- Created for the configured dimension; dropped and recreated when the configuration changes.
-- CREATE VIRTUAL TABLE memory_vectors USING vec0(
--   scope_id INTEGER PARTITION KEY, embedding FLOAT[<dims>] distance_metric=cosine,
--   +memory_id INTEGER, +chunk INTEGER);

CREATE TABLE memory_embeddings (               -- per-memory state; the durable queue
  memory_id INTEGER PRIMARY KEY REFERENCES memories(id) ON DELETE CASCADE,
  state TEXT NOT NULL CHECK (state IN ('pending','embedded','failed')),
  input_fingerprint TEXT, chunk_chars INTEGER, chunks INTEGER, truncated INTEGER NOT NULL DEFAULT 0,
  attempts INTEGER NOT NULL DEFAULT 0, next_attempt_at TEXT,
  error_code TEXT, error_message TEXT, updated_at TEXT NOT NULL);
CREATE INDEX memory_embeddings_due ON memory_embeddings(state, next_attempt_at);

CREATE TABLE events (seq INTEGER PRIMARY KEY AUTOINCREMENT, time TEXT NOT NULL, kind TEXT NOT NULL,
  scope_id INTEGER, ids_json TEXT NOT NULL, data_json TEXT NOT NULL);
CREATE TABLE sources (name TEXT NOT NULL, layer TEXT NOT NULL, scope_id INTEGER NOT NULL,
  root TEXT, last_synced_at TEXT, PRIMARY KEY (name, layer, scope_id));
```

Notes:
- The `expired` state is derived from `expires_at`; no background job is needed.
- FTS5 is contentless with `contentless_delete=1` (SQLite ≥ 3.43), written in the same transaction as
  the change. Snippets are computed in Rust.
- One `vec0` table, one row per chunk. Writing a memory's vectors first deletes its rows, in the same
  transaction that marks it `embedded`, so a resumed batch never duplicates vectors.
- Forgotten memories keep their vectors until purge, so `restore` needs no re-embedding.
- `events.seq` is `AUTOINCREMENT`, so sequence numbers are never reused, even after pruning.

## D9. Retrieval and usage

**Recall:**

```text
recall(query, scopes, filters, mode, limit, no_touch):
  scopes   <- given: each policy-checked (permission_denied if any is disallowed)
              none:  default scope + global, keeping only the allowed ones
                     (permission_denied if none is allowed)
  N        <- max(4 * limit, 40)
  keywords <- text::extract_keywords(query)             # the upstream runtime: detect, stop words, stem
  if keywords is empty and query is blank: return recent(scopes, filters, limit)
  K <- FTS5 MATCH quoted-OR(keywords), weights (10,1,4,4,0.5), joined to live+filtered memories, top N
  S <- memory_terms where normalized IN stem(keywords)  # matched-term count
  V <- []
  if mode != keyword:
    q <- in-memory query cache, or endpoint(query_template(query)) within the semantic budget;
         skipped while the circuit is open or nothing is configured -> degraded
    for each scope: KNN memory_vectors(partition = scope, k = N * overfetch); best chunk per memory
                    filters apply to the KNN's rows afterwards; too few matches double k up to
                    vec0's 4,096, then an exact scan of the filtered rows
    while re-embedding: degraded {signal: semantic, reason: reembedding}
  rrf(m)   = 1/(60 + rank_K) + 1/(60 + rank_V) + 0.5/(60 + rank_S)       # a missing rank adds 0
  rel(m)   = rrf(m) / max(rrf)
  act(m)   = activation(m, now)                                         # below
  score    = 0.70*rel + 0.15*importance + 0.10*act + 0.05*pinned
  order by score desc, created_at desc, public_id desc
  take limit; build snippets and explain
  unless no_touch: usage.record_recall(results)
```

Why:
- RRF needs no calibration across BM25 and cosine scales.
- Priors only re-rank what relevance found. This fixes the upstream runtime case where `5·importance`
  outranked relevance.
- Structured matches keep the upstream runtime's union branch (`sqlite.rs:1048-1066`), at half weight.
- Default scopes under a restricted policy: scopes the caller names must all be allowed, but the implicit
  default set only narrows to its allowed members, so a policy without `global` still lets
  `memi recall "x"` search the default scope. `context` resolves its default (the default scope alone)
  the same way. The CLI sends a `MEMI_SCOPE` default as the request's `default_scope`, not as `scopes`,
  so it stays implicit.

**Activation (memory decay).** It follows ACT-R's base-level learning, where each use of a memory
adds strength that fades as a power law of time, `B = ln Σ t_j^-d` with `d = 0.5`. memi stores
counters, not every use, so it uses Petrov's (2006) hybrid approximation: the most recent use exactly,
the others spread evenly over the memory's lifetime.

```text
uses n     = 1 (creation) + (version - 1) + access_count + use_count
             [+ recall_count when recall_counts_as_use]
t1         = days since the last use   (max of created, updated, last_accessed, last_used
                                        [, last_recalled]), floored at 1 hour
L          = days since creation, floored at t1
B          = ln( t1^-0.5 + (n - 1) * (L^0.5 - t1^0.5) / (0.5 * (L - t1)) )   if n > 1 and L > t1
B          = ln( n * t1^-0.5 )                                               otherwise
act        = 1 / (1 + exp(-(B - B0)))   with B0 = -0.5 * ln(90) ≈ -2.25
```

- One use 90 days ago gives `act = 0.5`; one use yesterday about 0.9; one use 300 days ago about 0.35.
  More uses raise it; time since the last use lowers it.
- `act` is in (0, 1), so its 0.10 weight means the same thing on every store. No configuration knob
  besides the weights.
- Activation never hides, forgets or changes a memory. Briefings order insights by
  `0.6·importance + 0.4·act`.

**Usage recording:**
- `get` and `memi://memories/{id}` reads increment `access_count`; `used` increments `use_count`;
  recall increments `recall_count`. Each also sets its `last_*_at`.
- Not recorded: `list`, `stats`, `export`, briefings, `explain` runs, and any request with
  `no_touch`. Recorded in read-only sessions too.
- The server accumulates usage in memory and flushes it through the writer every 2 s and at shutdown,
  as one batch update. A crash loses at most the last 2 s of counts. Usage changes no `version` or
  `updated_at` and emits no events, because they are metadata, not content, and would flood the feed.
- `recall_counts_as_use` (default false) lets recall appearances count as uses, to try out the
  feedback loop. It is off by default because appearing in results is a weak and self-reinforcing
  signal.

**Stale listings.** `list --stale 90d` returns memories whose last use (as above) is older than 90 days;
`list --order last_used` orders by it. They give the agent or the user candidates to consolidate or
forget; memi never acts on them.

**Context briefings** list, in order: pinned memories; insights by `0.6·importance + 0.4·act`; memories
from the last 30 days with importance ≥ 0.7; with a query, its recall results. The briefing removes
repeats and fills the character budget greedily, one line per memory, `- [<kind>] <summary> (<id>)`.
It serves `memi context`, the `session_start` prompt and the context resource, and records no usage.

**Near-duplicates.** After each embedded batch, the worker runs a KNN with `k = 5` per memory in its
scope's partition. It records pairs with similarity ≥ 0.92, with an event, and never merges them.

## D10. Embedding pipeline

**Presets:**

| Preset | Native dims | MRL | Query template | Document template | Chunk |
|---|---|---|---|---|---|
| `embeddinggemma-2` | 768 | 512, 256, 128 | `task: search result \| query: {text}` | `title: {title} \| text: {text}` | 1500 |
| `embeddinggemma` | 768 | 512, 256, 128 | same | same | 1500 |
| `nomic-embed-text` | 768 | 512, 256, 128, 64 | `search_query: {text}` | `search_document: {text}` | 1500 |
| `qwen3-embedding` | probed | probed sizes only | `Instruct: Given a question, retrieve memories that answer it\nQuery: {text}` | `{text}` | 2000 |
| `plain` | probed | none | `{text}` | `{text}` | 1500 |

**Inputs and requests:**
- `{title}` is the summary, or `none` when the summary was defaulted from the text.
- The worker probes the native dimension with one request the first time a configuration is used.
- Requests are `POST <url>/embeddings` with `{model, input: [...], encoding_format: "float"}`, in
  batches of at most 16, one at a time.
- Timeouts: 2 s to connect, 30 s per request. Vectors are truncated, then L2-normalized.

**Chunking:** paragraphs, then sentences, then whitespace; 1500 characters with 150 overlapping, at
most 16 chunks. When the endpoint says an input is too large, that memory's chunk size is halved, down
to 200, and stored in `chunk_chars`.

**Retries:** backoff from 2 s, doubling, capped at 10 minutes, ±20% jitter, honouring `Retry-After`;
at most 8 attempts. Permanent failures: other 4xx answers, a dimension mismatch, a malformed response.

**The worker is a task in the server:** it claims due rows in memory, oldest first, calls the
endpoint, and in one writer transaction writes the `vec0` rows, `memory_embeddings` and the events.
Between batches it runs near-duplicate detection: the KNN runs on a reader snapshot before the batch
commits (memories of the same batch are compared in memory), and the writer transaction only re-checks
and records the pairs, so a crash loses none and KNN never holds the writer (DEV-13). Writes wake it through a `Notify`; a 5 s poll is the
backstop. States: `running`, `idle`, `backoff`, `disabled`.

**One configuration, re-embedding in place.**
- The configuration fingerprint covers model, dimension, templates and normalization, not the
  endpoint URL.
- At start, a different fingerprint (or none stored) makes the server drop and recreate
  `memory_vectors` for the configured dimension, clear `near_duplicates`, mark every live memory
  `pending`, store the new configuration and log it at `info`. Recall uses keyword search for memories
  not yet re-embedded and reports `reembedding`.
- `memi embeddings reindex` does the same on request, for example after replacing the model file behind
  the same name. It returns as soon as the memories are queued.
- Without an `[embedding]` section, memories are `disabled` and recall is keyword-only. Explicit
  waits treat `disabled` as terminal and report it immediately (DEV-17). The vectors table is kept
  until a configuration is set again.

**Health:** an in-memory breaker; three consecutive failures open it for 30 s. Recall checks it before
calling the endpoint; the worker uses backoff instead.

**Query cache:** an in-memory LRU keyed by the SHA-256 of the templated query, 1,000 entries, cleared
when the configuration changes.

**Local test endpoint:**

```sh
llama-server -hf ggml-org/embeddinggemma-2-GGUF:Q8_0 --embeddings --port 8091 \
  -c 8192 -b 8192 -ub 8192           # whole 8K inputs fit in one ubatch; Q8_0 or BF16, never F16
memi config init --preset embeddinggemma-2 --url http://127.0.0.1:8091/v1
memi server start --mcp              # queues every memory for embedding on first start
```

## D11. Bulk operations

There is no job system. Bulk operations run within a request and commit in batches:
- `import`: the CLI reads stdin or `--in FILE` and sends records in batches of up to 1,000, each one
  request, each committed on its own. Skip-on-conflict makes a rerun after an interruption safe.
- `export`: the server streams records; the CLI writes stdout or `--out FILE`.
- `sources sync`: the server reads the directory and reconciles in one request.
- `purge`: one request; `--vacuum` adds a WAL checkpoint and `VACUUM`.
- `embeddings reindex`: only queues; the worker does the rest in the background.

At personal-store sizes each request fits in the default 30 s deadline; `--deadline` raises it.

## D12. The CLI

| Contract | memi |
|---|---|
| commands are clients of `serve`; `daemon_unavailable`; no autostart | yes; `--start-server` is an explicit opt-in |
| local paths and files handled by the CLI | yes |
| agent client CLI: JSON on stdout, logs on stderr, `--quiet`, `--pretty` | the same, plus `--text` |
| agent client CLI: exit codes 0 to 4 | 0 ok, 1 usage, 2 unavailable (no server, mismatch, lost connection, store), 3 operation, 4 timeout or interrupt |
| agent client CLI: `recovery` with IDs | committed IDs, `outcome: unknown` on a lost connection |
| agent client CLI: explicit `--timeout` | `--wait D` on writes, `wait`, and `events --follow --until-count` |
| agent client CLI: `exec` batches | `exec` over one connection, with the same rules |
| a deadline on every request | `--deadline` (default 30 s) |

**Commands, tools and toolsets:**

| CLI | MCP tool | Toolset |
|---|---|---|
| `remember`, `recall`, `context`, `get`, `list`, `update`, `history`, `used`, `supersede`, `invalidate`, `restore`, `forget`, `consolidate`, `similar`, `stats`, `scopes` | `memory_<same>` | agent |
| `link add\|remove` | `memory_link {action}` | agent |
| `purge`, `export`, `import`, `wait`, `events`, `doctor` | `memory_purge`, `memory_export`, `memory_import`, `memory_wait`, `memory_events` (no follow), `memory_doctor` | admin |
| `sources sync\|list`, `embeddings status\|retry\|reindex` | `memory_sources`, `memory_embeddings` `{action}` | admin |
| `serve`, `server status\|start\|stop\|restart`, `mcp`, `exec`, `config show\|path\|init`, `completions`, `version`, `help` | none | CLI only |

**Global options:** `--socket`, `--deadline`, `--start-server`, `--config`, `--scope`, `--no-touch`,
`--quiet`, `--pretty`, `--text`, `-v`.

```sh
memi server start --mcp                                  # or the systemd user unit, D17
memi --quiet remember --scope myapp --kind preference --importance high \
  'Prefer small focused commits with conventional messages'
memi --quiet recall --scope myapp --explain 'how should I commit?'
memi --quiet used 0199a1b2-…                             # this memory helped
memi --quiet list --scope myapp --stale 90d              # candidates to consolidate or forget
memi --quiet context --scope myapp --text
```

## D13. MCP inside the server

memi is a generic MCP server. It has no client-specific tools and never asks a client where it works.
The agent names the scope of every memory, or relies on the session's default scope.

**Engine.** One hand-written `rmcp::ServerHandler` type, instantiated per session with its profile: its
tool list is filtered from the catalog, and its handlers call the same operation functions as the
control protocol. Capabilities: tools, resources (no subscriptions), prompts, and the Skills extension
when negotiated. Tools describe their purpose and key behaviour, and each input property has a
short description. Input schemas omit `$schema` and Rust type titles, and actions taking identical
arguments share one schema with an `action` enum. Successful calls always return structured content and a text rendering. Output
schemas are advertised only when `[mcp] output_schema` is enabled.

**Transports:**

| Transport | Used by | How |
|---|---|---|
| `mcp.sock`, Streamable HTTP | clients that speak HTTP over a Unix socket | axum over `tokio::net::UnixListener`. One `StreamableHttpService` per profile, at `/mcp` and `/mcp/<profile>`. rmcp `LocalSessionManager`. |
| `memi mcp` stdio bridge | Claude Code, IDEs, anything that launches a process | the bridge sends `hello` and `mcp.attach` on `memi.sock`, then copies bytes between stdio and the socket |
| TCP, Streamable HTTP | clients that need a URL; remote or containerized clients | the same router on `mcp_host:mcp_port`, plus the optional bearer check and the Origin check |

**Profiles:** `[mcp.profiles.<name>]` sets `toolset` (`agent`, `admin`, `all` or a list of tools),
`read_only`, `scopes` and `default_scope`. Built-ins: `default` and `admin`. The effective policy is the
intersection of the server policy and the profile; read-only is an OR. A profile can drop
`memory_used` if a client should not see it.

**Resources:** `memi://scopes`, `memi://scopes/{scope}/context`, `memi://scopes/{scope}/stats`,
`memi://memories/{id}` (records an access), and `memi://health` (the `server.status` data without
paths).

**Prompts:** `consolidate`, `recall_answer` (asks the model to cite IDs and mark helpful memories with
`memory_used`), `session_start` and `capture`.

**Purge** needs `confirm: true`. `memory_wait` is bounded (default 30 s, at most 300).

**Client examples:**

```sh
# Claude Code, through the stdio bridge:
claude mcp add memi -- memi mcp --start-server
# Claude Code over HTTP (server started with --mcp --mcp-port 3040, token optional):
claude mcp add --transport http memi http://127.0.0.1:3040/mcp \
  --header "Authorization: Bearer $MEMI_MCP_TOKEN"
```

```toml
# A client that supports HTTP over a Unix socket, for example an agent profile of the upstream runtime:
[[mcp]]
name = "memi"
transport = "http"
url = "http://localhost/mcp"
socket_path = "/run/user/1000/memi/mcp.sock"   # absolute; `memi server status` prints it
```

## D14. Change feed

- **Writing.** Events are inserted in the mutation's transaction (an outbox) and published on the
  broadcast channel after the commit.
- **`events.follow`** subscribes to the broadcast first, then reads the backlog since the cursor, and
  drops broadcast items the backlog already covered, so no event is missed or repeated. Delivery is
  immediate, which is what lets memory-events promise one second.
- **Pruning.** The maintenance task deletes events older than 30 days or beyond 100,000, in batches.
- **Restricted policies.** Each event stores one scope. Under a restricted access policy, the feed also
  omits `memory.superseded`, `link.added` and `link.removed` events whose referenced IDs do not all
  resolve to allowed scopes (including IDs since purged), so an allowed-scope event never discloses a
  memory of a disallowed scope (DEV-10).
- **Example: a threshold trigger** (what the upstream runtime does with in-process events), as a script that wakes
  an agent session after every 10 new memories. The first follow has no `--since`, so it starts at the
  current tail (`events --limit 1` would return the oldest kept event, not the tail; DEV-9):

  ```sh
  while out=$(memi --quiet events --follow ${cursor:+--since "$cursor"} --scope myapp \
                --kind memory.created --until-count 10 --timeout 0); do
    cursor=$(printf '%s\n' "$out" | tail -n1 | jq -er '.next_since')
    agentctl --quiet prompt "$SESSION_ID" \
      'Run a memory consolidation cycle with the memi consolidate prompt for scope myapp.' || break
  done
  ```

## D15. Managed sources and transfer

**Sources.** The CLI resolves the directory to an absolute path; the server reads it. Frontmatter is
parsed with the YAML crate that rmcp's `skills-fs` already pulls in. Keys are `<source>:<layer>:<id>`,
IDs trimmed and lowercased, fingerprints the SHA-256 of the file, as in the upstream runtime's reconciliation.

```sh
memi sources sync ~/.agents/memories --source agentdocs --layer global    --scope global
memi sources sync .agents/memories   --source agentdocs --layer workspace --scope myapp
```

A sync owns only its own (source, layer, scope), so the two syncs never deactivate each other's
memories. Sync is explicit; a directory watcher is a follow-up.

**Transfer.** No built-in importers for other systems. The export format is documented
(`docs/export-format.md`), and a one-off script converts another store, for example the upstream runtime's
`sessions.db` knowledge tables via `sqlite3` and `jq`, into memi JSONL.

```json
{"type":"header","format":"memi-export","version":1,"schema":1,"exported_at":"…"}
{"type":"scope","name":"myapp","created_at":"…"}
{"type":"memory","id":"0199…","scope":"myapp","kind":"note","summary":"…","text":"…","usage":{"…":"…"},"…":"…"}
{"type":"version","id":"0199…","version":1,"snapshot":{"…":"…"},"replaced_at":"…"}
{"type":"link","from":"0199…","to":"0199…","relation":"derived_from","created_at":"…"}
{"type":"vectors","id":"0199…","embedding":{"model":"embeddinggemma-2","dims":768,"fingerprint":"…"},"chunks":[[0.01,-0.02]]}
```

## D16. Configuration

```toml
# $XDG_CONFIG_HOME/memi/config.toml (or $MEMI_HOME/config.toml)
default_scope = "global"

[server]                         # read by `memi serve`; changes need `memi server restart`
mcp = false                      # --mcp
# mcp_host = "127.0.0.1"         # --mcp-host, MEMI_MCP_HOST
# mcp_port = 3040                # --mcp-port, MEMI_MCP_PORT; enables MCP over TCP
# mcp_token = "…"                # --mcp-token, MEMI_MCP_TOKEN; prefer the env var
read_only = false                # --read-only, MEMI_READ_ONLY
max_text_bytes = 262144          # largest accepted memory text (memory-records; DEV-4)

[client]                         # read by every other command
# socket = "/run/user/1000/memi/memi.sock"   # --socket, MEMI_SOCKET; default: platform socket
deadline_secs = 30               # --deadline, MEMI_DEADLINE
start_server = false             # --start-server, MEMI_START_SERVER

[embedding]                      # omit it to run keyword-only
preset = "embeddinggemma-2"
url = "http://127.0.0.1:8091/v1"
model = "embeddinggemma-2"
dims = 768                       # 512, 256 or 128 for smaller stores; changing it re-embeds
# api_key_env = "MEMI_EMBEDDING_API_KEY"
batch_size = 16
# query_template = "…{text}…"    # override the preset's templates and input size
# document_template = "…{text}…" # (embedding-pipeline / Templates can be customized)
# chunk_chars = 1500
max_attempts = 8                 # transient failures before `failed` (embedding-pipeline; DEV-14)
circuit_failures = 3             # consecutive failures that open the breaker (DEV-14)
circuit_cooldown_secs = 30       # how long recall skips the endpoint (DEV-14)

[retrieval]
semantic_budget_ms = 1500
near_duplicate_threshold = 0.92
recall_counts_as_use = false
weights = { relevance = 0.70, importance = 0.15, activation = 0.10, pinned = 0.05 }

[events]                         # feed retention (memory-events: both configurable)
retention_days = 30
max_events = 100000

[policy]
# allowed_scopes = ["work:*", "global"]   # --allow-scope PATTERN (repeatable) on `memi serve`

[mcp]
output_schema = false            # advertise tool output schemas; does not change call results

[mcp.profiles.notes]             # served at /mcp/notes, or `memi mcp --profile notes`
toolset = "agent"
read_only = true
scopes = ["notes:*"]
default_scope = "notes:inbox"
```

## D17. Deployment

**systemd user service**, shipped in `contrib/systemd/memi.service` and generated by the NixOS module:

```ini
[Unit]
Description=memi memory server

[Service]
ExecStart=%h/.nix-profile/bin/memi serve --mcp
Restart=on-failure

[Install]
WantedBy=default.target
```

**NixOS module** `services.memi`: `mode = "user" | "system"`, `mcp.enable`, `mcp.host`, `mcp.port`,
`mcp.tokenFile` (read into `MEMI_MCP_TOKEN` at start, never placed in the Nix store), `extraArgs`, and
`settings` rendered to TOML. The service restarts on upgrade.

**Containers:** `memi serve --mcp` with `MEMI_MCP_HOST=0.0.0.0`, `MEMI_MCP_PORT=3040` and optionally
`MEMI_MCP_TOKEN`; the CLI runs inside the container.

macOS runs `memi server start` or `memi serve` by hand in v1; a launchd agent is a follow-up.

## D18. Testing strategy

**Isolation.** Every test owns a temporary `MEMI_HOME` and its own `memi serve` child. `TestServer`
starts `env!("CARGO_BIN_EXE_memi") serve …` and waits for readiness, runs CLI commands with the same
environment, and stops the server on drop (`server stop`, then a kill after a timeout). No test reads
a real memi home or a real socket.

**Test-only hooks**, behind a `test-hooks` cargo feature that releases never enable:
- `MEMI_TEST_FAULT`: named faults such as `crash_after_commit:<method>` and `drop_reply:<method>`.
- `MEMI_TEST_SCALE`: shortens default intervals (waits, grace periods, the usage flush).
- `MEMI_TEST_NOW`: a fixed or offset clock, for activation and staleness tests.

**Fake embedder.** An in-process axum server with deterministic concept hashing: tokens are
lowercased and stop-worded, template tokens are ignored, a synonym table maps words to concepts, and
the result is feature-hashed and L2-normalized. It captures requests, and can inject latency, status
sequences, wrong dimensions, out-of-order indexes and a "too large" threshold.

**Protocol tests** use a raw `UnixStream` with hand-written JSON lines: framing, `hello`, limits,
streams, cancellation, and every example in `docs/protocol.md`.

**MCP tests:** an rmcp client through `mcp.sock` (rmcp's `transport-streamable-http-client-unix-socket`
as a dev feature), through the spawned `memi mcp` bridge, and over TCP with and without a token.

**Live tests** are `#[ignore]`, and run when `MEMI_LIVE_EMBEDDINGS_URL` points at the llama-server from
D10: the probe and MRL normalization; paraphrase recall@5 ≥ 0.8 and not below keyword recall;
cross-lingual recall; the "too large" path against a second server started with `-ub 512`.

**Perf smoke** is `#[ignore]`: 50k memories at 256 and 768 dimensions, recall latency p50 and p95
through the server. The target is p95 ≤ 150 ms at 256 dimensions.

**CI** runs `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and
`cargo test --features test-hooks` on Ubuntu using `rust-toolchain.toml`, without Nix. The tests
need `bash`, `jq` (the documented-example tests in `tests/docs.rs`) and standard POSIX tools on
`PATH`; the `ubuntu-latest` image provides them, so the job installs nothing else. Linux and
macOS remain supported targets. Release verification, including `nix build` and `nix flake check`,
runs locally in the Nix devShell; it does not require a hosted run.

## D19. Milestones

`tasks.md` groups its sections into four milestones; each is usable on its own and reviewed before the
next starts.

1. **M1 Core:** scaffold, server and lifecycle, control protocol, CLI contract, records, usage
   tracking, keyword recall with activation, context, retention (forget, purge, expiry), events.
   Usable without embeddings.
2. **M2 Semantic:** embedding client and queue, re-embedding on configuration change, semantic and
   hybrid recall, similar, near-duplicates, live EmbeddingGemma 2 tests.
3. **M3 MCP:** `mcp.sock`, the stdio bridge, TCP with the optional token, profiles, tools, resources
   including health, prompts, the skill.
4. **M4 Sync, transfer and release:** Markdown sources, JSONL export and import, deployment, docs, perf
   smoke.

## Decisions to confirm in review

1. **No implicit autostart.** Commands fail with `daemon_unavailable`. Servers start through
   `memi serve`, `memi server start`, `--start-server` (or `MEMI_START_SERVER=1`), `memi mcp
   --start-server`, or the systemd user service.
2. **How MCP is reached:** Streamable HTTP over `mcp.sock` and the `memi mcp` bridge with `--mcp`;
   TCP when a port is set, with an optional token.
3. **Profiles choose session behaviour.** The default profile has the 17 `agent` tools; the admin tools
   need the `admin` profile.
4. **Recall searches the default scope plus `global`** unless scopes are given.
5. **Forget is reversible; purge is separate and confirmed; nothing is removed automatically.**
6. **Scopes are opaque and chosen by the agent.**
7. **Exact duplicates are folded unless `allow_duplicate` is set**, and `differences` reports values
   that were not applied.
8. **Activation is the decay model:** ACT-R base-level learning over counted uses, weight 0.10, only
   for ranking. Recall appearances count only with `recall_counts_as_use`.

## Risks / Trade-offs

- [Nothing works without a running server] → `daemon_unavailable` names `memi serve` and
  `memi server start`; the systemd user service keeps it running; `--start-server` exists for ad-hoc
  use.
- [After an upgrade the old server is still running] → `hello` fails with `protocol_mismatch` and
  suggests `memi server restart`; the NixOS module restarts the service on upgrade.
- [A lost reply leaves an unknown outcome] → idempotency keys on remember and consolidate, duplicate
  folding, and naturally safe repeats for the other writes (D3).
- [Unauthenticated MCP over TCP when no token is set] → TCP is off unless a port is set, binds to
  loopback by default, and browser origins are refused. Setting a token or a proxy is the user's call.
- [Unix socket path limits, missing `XDG_RUNTIME_DIR` on macOS and some containers] → a fallback under
  the state directory, a clear length error, and `--socket`.
- [A slow client or a burst of events] → bounded per-connection queues; a follower that falls behind
  ends with `lagged` and resumes from its cursor.
- [Re-embedding after a configuration change takes time] → keyword recall meanwhile, `reembedding`
  reported in results and health; minutes on local llama.cpp for a personal store.
- [A wrong configuration edit triggers a re-embed] → it is logged at `info` and visible in status; the
  cost is time only, no memory is lost.
- [Usage feedback loops] → only gets and explicit uses count by default; activation has a small weight
  and never hides anything.
- [Usage counts lost in a crash] → at most the last 2 s.
- [Exact KNN cost grows with each scope's size] → scope partitions, a 256-d option, the perf smoke
  test, ANN once sqlite-vec 0.1.10 is stable.
- [sqlite-vec is pre-1.0] → pinned exactly; a format change means re-embedding; `export
  --include-vectors` keeps a portable copy.
- [Memory poisoning or prompt injection] → memories are data: renderings quote them and show their
  source, managed sources are protected, read-only profiles and scope allowlists exist, and the skill
  says recalled text is evidence, not instructions.
- [Secrets stored as memories] → the store is local; purge with `secure_delete` and `--vacuum` removes
  them. Redaction is a follow-up.
- [FTS5's porter stemmer is English-only] → the upstream runtime made the same choice; semantic recall covers other
  languages.
- [Agents pick inconsistent scope names] → `memi scopes` lists what exists, and the skill tells agents
  to reuse existing scopes. memi does not normalize them.

## Migration Plan

Getting started:
1. `memi config init --preset embeddinggemma-2 --url …`, then `memi server start --mcp`, or enable the
   user service.
2. Add memi to MCP clients (D13).
3. Optionally, convert memories from another system to memi JSONL with a one-off script and
   `memi import` them.

Upgrading memi: install the new binary, then `memi server restart`. Migrations run at start. Run
`memi export` before minor upgrades while memi is below 1.0.

## Open Questions

None at the design level. Review additions (supersede by an existing memory, cross-scope
consolidation, scope patterns in recall, `new_scope` on writes, batch remember, Markdown headings as
titles, scope rename, backup, author field) are still to be decided.

## Follow-ups (not in this change)

- A job system with receipts and MCP tasks, if bulk operations outgrow a request deadline.
- MCP resource subscriptions, completion, elicitation, progress and client logging.
- Retention policies and archiving.
- A reranker and MMR diversification, if live recall tests show a need.
- Multiple embedding spaces with background builds.
- Socket activation and a launchd agent.
- Consolidation suggested by the server through MCP sampling.
- ANN indexes, once sqlite-vec 0.1.10 is stable.
- Multimodal memories; TLS; enabling MCP without a restart; Windows; secret redaction; a CJK
  tokenizer option; graph queries over links; a directory watcher for sources.
