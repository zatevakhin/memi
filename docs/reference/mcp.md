# MCP

```json
{"mcpServers": {"memi": {"command": "memi", "args": ["mcp", "--start-server"]}}}
```

MCP (Model Context Protocol) is how an agent uses memi. It runs inside the memi server and is on by default. [Connect your agent](../guides/connect-your-agent.md) is the short way; this page has the details.

## Three ways to connect

| Way | Address | Token |
| --- | --- | --- |
| [A command](#a-command-stdio) | `memi mcp` | None on this machine |
| [HTTP](#http) | `http://127.0.0.1:3040/mcp` | `mcp_token`, if set |
| [HTTP over a Unix socket](#http-over-a-unix-socket) | `mcp.sock` | None |

All of them reach the same store. `memi server status` reports the socket (`mcp.socket`) and the address (`mcp.url`). To turn MCP off, set `[server] mcp = false`, `MEMI_MCP=false` or `--mcp=false`, then [stop and start](settings.md) the server.

### A command (stdio)

For [QueryMT](https://github.com/querymt/querymt), use its desktop app or put the JSON above into `~/.agents/mcp.json`; [the guide](../guides/connect-your-agent.md#1-connect-memi) shows both. For Claude Code:

```sh
claude mcp add --scope user memi -- memi mcp --start-server
```

- `--start-server` starts a server if none is running. It does not restart one that has MCP turned off. Leave it out if your server is always there.
- `memi mcp --profile NAME` selects a [profile](#profiles). `MEMI_MCP_PROFILE=NAME` does the same; the flag wins. Without either it is `default`.
- `memi mcp` uses the private control socket. With [`MEMI_URL`](server.md#remote-command-line) it goes to another machine; then it sends the API token, not the MCP token.

### HTTP

For QueryMT, in `~/.agents/mcp.json`:

```json
{"mcpServers": {"memi": {"url": "http://127.0.0.1:3040/mcp"}}}
```

For Claude Code:

```sh
claude mcp add --scope user --transport http memi http://127.0.0.1:3040/mcp
```

To require a token, set `MEMI_MCP_TOKEN` in the server's environment before it starts, and let the client send it with every request. For QueryMT, put `"headers": {"Authorization": "Bearer ${MEMI_MCP_TOKEN}"}` beside `url`; it takes the token from its own environment. For Claude Code:

```sh
claude mcp add --scope user --transport http memi http://127.0.0.1:3040/mcp \
  --header "Authorization: Bearer $MEMI_MCP_TOKEN"
```

- The token protects `/mcp` only. `/api` has its own.
- It comes from `--mcp-token`, then `MEMI_MCP_TOKEN`, then `[server] mcp_token`. Prefer the environment or a protected file.
- `server start` and `server restart` give a `--mcp-token` to the background server through its environment, not its command line.
- After a start with only the flag, a restart needs the flag again. Without it, `memi server restart` refuses with `invalid_argument` and leaves the running server alone.
- memi has no TLS, and refuses web pages from other machines. See [Tokens](server.md#tokens).

### HTTP over a Unix socket

Some clients speak Streamable HTTP over a Unix socket. Give them the address `http://localhost/mcp` and the absolute path in `mcp.socket`. That is `mcp.sock`, not the control socket `memi.sock`. With the Rust library rmcp:

```rust
StreamableHttpClientTransport::from_unix_socket(socket_path, "http://localhost/mcp")
```

## Profiles

A profile decides which tools and scopes a client sees.

| Profile | Address | Tools |
| --- | --- | --- |
| `default` | `/mcp` or `/mcp/default` | The seven everyday tools: `memory_context`, `memory_recall`, `memory_get`, `memory_write`, `memory_query`, `memory_catalog`, `memory_history` |
| `reader` | `/mcp/reader` | The same without `memory_write`. Reading is not recorded, not even through resources and prompts. |
| `contributor` | `/mcp/contributor` | The reader's tools and `memory_write`, and reading is recorded as usual |
| `admin` | `/mcp/admin` | All tools, also `memory_package`, `memory_saved`, `memory_entity`, `memory_purge` and the other maintenance |

On a read-only server, every profile shows only the tools that read. A package adds no tools, so the list stays the same when one is applied.

Your own profile goes into `config.toml`. Select it with `/mcp/<name>` or `memi mcp --profile <name>`. One with the name of a built-in profile replaces it.

```toml
[mcp.profiles.notes]
toolset = "agent"
read_only = true
scopes = ["notes:*"]
default_scope = "notes:inbox"
```

- `toolset` is `agent`, `admin` (only the administration), `all`, or a list of tool names.
- `scopes` can only narrow what the server allows. A profile cannot make a read-only server writable.
- A profile is not a login. Whoever reaches the listener can choose any profile. Use an authenticating proxy for protected access.
- `privacy` in `[mcp.profiles.NAME]` sets the default for broad reads, including prompts and resources. A tool request's `privacy` overrides it in either direction for that request only; without either setting it is `normal`. An allowed exact scope or the profile's effective default still counts above the level, and the profile's scope policy always applies. See [Scope privacy](records.md#scope-privacy).

## JSONL transfer

The admin tools `memory_export` and `memory_import` transfer inline `jsonl` up to 5 MiB, also subject to the 8 MiB frame limit. Use the CLI for larger files. Export defaults to all allowed scopes at all privacy levels, independently of profile defaults. Only export accepts selection: one literal `scope`, an inclusive `privacy` limit, or both. `include_forgotten` and `include_vectors` are opt-in. The selection report is outside `structuredContent.jsonl`; it reports coverage, not redaction or delivery.

Import reads the entire file, even one marked partial. Restore into an empty store for a faithful copy; otherwise `skip` keeps existing records and `replace` overwrites included records without lowering scope privacy. Interrupted imports retain committed batches. memi 0.5.0 and older ignore privacy. See [Export format](export-format.md) for header fields, safeguards and recovery.

## Lua tools

See [Lua: Control and MCP](lua.md#control-and-mcp) for authoring, publishing and running Lua with MCP. Declarative views use `memory_saved` (`action: "add"`, `scope`, `view`) and do not require Lua.

## Sync OKF references

In the admin profile, call `memory_sources` with `action: "sync"`, `format: "okf"`, an absolute server `path`, a `source` name and a destination `scope`. `base_url` and `dry_run` are optional. This syncs reference titles, places and any author's description, not page bodies. `memory_export` and `memory_import` still use JSONL.

`memory_query`, `memory_recall` and `memory_context` show `[outdated]` beside any flagged core reference title, including references that are not managed by a source. To confirm a managed summary, call `memory_write` with the record `id`, your `text`, and optionally `expected_version`. This keeps the source title and clears the mark. See [Sync and review OKF references](records.md#sync-and-review-okf-references).

## Tool results

A call that succeeds returns `structuredContent` and a text for clients that show only text. `memi --text` prints the same text, and the prompts `consolidate` and `recall_answer` contain the same rows.

| Tool | Text |
| --- | --- |
| `memory_recall`, `memory_query`, `memory_similar` | One line per record: `<id>\t<scope>\t<kind>\t<summary>` |
| `memory_write` | `<id>\t<version>\t<result>\t<summary>`, then `issue:` lines for values that were not accepted |
| `memory_get` | Summary, text and details of every record, as lines with labels. Type, fields, version and validation are only in the structured result. |
| `memory_context` | The briefing |
| `memory_lua_eval`, `memory_lua_write` | JSON matching `structuredContent`, including false and null values |

**Saved programs.** [Computed results](lua.md#save-a-program) print parseable JSON in text mode, even for a null or false result. Opt-in output schemas distinguish these envelopes from record results.

**After the rows.** `memory_recall`, `memory_query` and `memory_context` end with `searched: <scopes>`, the scopes joined by `, `. Then comes one line `warning: <code>: <message>` for each warning. An example is `default_scopes_empty`: no scope was named, and the default scopes hold no live record.

**`memory_write`.** The result is `created`, `updated`, `formalized`, `superseded`, `reused` or `unchanged`. For a reused record, a `reused:` line gives the reason and the fields that were not applied.

**`memory_query`.** Below each row stands an indented `version:` line, and `fields:` and `issue:` lines when there are any. After the rows the text names the `view:` if one ran, and ends with `continuation: <cursor>` when there is more, before the `searched:` line.

**`memory_get`.** These lines, in this order; records are separated by an empty line:

- `id:`, `scope:`, `kind:`, `state:`, `importance:`, `pinned:`
- `topics:`, `entities:`, `summary:`, `metadata:`
- one `link:` line for each relation to a record, one `relation:` line for each relation to a thing: relation, direction, other end, and `role=`, `since=`, `until=` and `evidence=` when set
- the times that are set
- `text:`, and then the full text
- at the very end a `missing:` line for unknown IDs

**Errors.** The text of a failed call is `<code>: <message>`. For a `conflict`, the details follow as compact JSON: the current `version`, the `expected_version` and the current `fields`. Empty fields are left out. When the details are longer than 2048 bytes, the fields are dropped and `"fields_omitted":true` is there instead. The full details are in `structuredContent.error.details`.

**Schemas.** The tool list has no `outputSchema`, because some clients add it to the description and make that long. To send it, set `output_schema = true` under `[mcp]` and restart the server.
