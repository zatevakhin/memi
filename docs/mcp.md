# Connect to memi over MCP

MCP runs inside the same server as the CLI and is on by default: `memi serve` or `memi server start` serves it on the private `mcp.sock` and at `/mcp` on the server's one [HTTP listener](deploy.md#the-http-listener) (default `http://127.0.0.1:3040/mcp`). Turn it off with `[server] mcp = false`, `MEMI_MCP=false` or `--mcp=false`. All transports share the same store. `memi server status` reports the MCP socket (`mcp.socket`) and URL (`mcp.url`).

## Stdio (Claude Code)

```sh
claude mcp add memi -- memi mcp --start-server
```

`memi mcp` uses the private control socket by default and also supports [remote CLI access](deploy.md#remote-cli-access). Omit `--start-server` to require an already running server. The flag starts a server only if none is running; it will not restart a server that has MCP disabled. Pass `--profile NAME` after `memi mcp` to select a profile, or set `MEMI_MCP_PROFILE=NAME` in its environment; the flag wins over the variable, and without either the profile is `default`. No token is needed on the Unix socket; over `/api`, the CLI sends the API token if configured, not the MCP bearer token.

## Streamable HTTP over a Unix socket

Configure your client for Streamable HTTP, with URL `http://localhost/mcp` and its HTTP Unix socket option set to the absolute `mcp.socket` path reported by `memi server status`. This is `mcp.sock`, not the `memi.sock` control socket. For example, an rmcp client builds the transport with:

```rust
StreamableHttpClientTransport::from_unix_socket(socket_path, "http://localhost/mcp")
```

## Streamable HTTP over TCP

The HTTP listener binds to loopback by default:

```sh
memi server start
claude mcp add --transport http memi http://127.0.0.1:3040/mcp
```

For authenticated MCP, supply `MEMI_MCP_TOKEN` in the server's environment before starting it, and configure the client to send `Authorization: Bearer <token>` on every request:

```sh
memi server start
claude mcp add --transport http memi http://127.0.0.1:3040/mcp \
  --header "Authorization: Bearer $MEMI_MCP_TOKEN"
```

The token may come from `--mcp-token`, then `MEMI_MCP_TOKEN`, then `[server] mcp_token`; it protects `/mcp` only, and `/api` has its own `api_token`. The address is `http_host` and `http_port` ([settings](deploy.md#the-http-listener)). Prefer the environment or a protected configuration file over putting a token on a command line. `memi server start` and `memi server restart` hand a `--mcp-token` to the background server through its environment, not its command line. Supply a flag-only token again when restarting, or configure the token in the environment or file before the initial start; without it, `memi server restart` refuses with `invalid_argument` and leaves the running server untouched. memi does not implement TLS; use an SSH tunnel or TLS reverse proxy for remote use. Non-loopback browser origins are refused.

## Tool results

Successful calls return `structuredContent` and a text block, for clients that show only text. In the text of `memory_recall`, `memory_query` and `memory_similar`, each memory is one line `<id>\t<scope>\t<kind>\t<summary>`. The text of `memory_recall`, `memory_query` and `memory_context` ends with a line `searched: <scopes>` naming the scopes searched, joined by `, `, then one line `warning: <code>: <message>` per warning, such as `default_scopes_empty` when no scope was named and the default scopes hold no live memory. The text of `memory_get` shows each memory in full as labelled lines (`id:`, `scope:`, `kind:`, `state:`, `importance:`, `pinned:`, then `topics:`, `entities:`, `summary:`, `metadata:`, one `link:` line per memory-to-memory relation and one `relation:` line per relation to a thing, each with its relation, direction, other end and `role=`, `since=`, `until=` and `evidence=` when set, and the set timestamps, and last `text:` followed by the full text), memories separated by a blank line, then a `missing:` line for unknown IDs. A write's first line is `<id>\t<version>\t<result>\t<summary>` (`result` is `created`, `updated`, `formalized`, `superseded`, `reused` or `unchanged`), followed by `issue:` lines for validation problems and, for a reused write, a `reused:` line with the reason and the fields that were not applied. Each `memory_query` row is followed by an indented `version:` line and, when present, `fields:` (typed values) and `issue:` lines; the text then names the `view:` when one ran and ends with `continuation: <cursor>` when more rows follow, before the `searched:` footer. `memi --text` prints the same renderings, and the `consolidate` and `recall_answer` prompts embed the same rows. A failed call's text is `<code>: <message>`. For a `conflict` it ends with the error's `details` as compact JSON, so a client that shows only text sees the current `version`, the `expected_version` and the current typed `fields` (left out when empty, and dropped with `"fields_omitted":true` when the details exceed 2048 bytes); the full details are in `structuredContent.error.details`. Tool listings omit `outputSchema` by default to keep descriptions short in clients that append schemas. To advertise schemas, set `output_schema = true` under `[mcp]` in the server's `config.toml` and restart the server.

## Profiles

`/mcp` and `/mcp/default` select the `default` profile: the seven `agent` tools `memory_context`, `memory_recall`, `memory_get`, `memory_write`, `memory_query`, `memory_catalog` and `memory_history`, whatever packages are installed.
`/mcp/admin` selects all tools, including `memory_package`, `memory_view`, `memory_entity`, `memory_purge` and the other maintenance tools. `/mcp/reader` offers the six read tools (no `memory_write`) and records no usage even through resources and prompts.
`/mcp/contributor` adds `memory_write` to the reader with
ordinary usage tracking. All profiles respect server policy. A configured
profile replaces a built-in profile of the same name. Select it with
`/mcp/<name>` or `memi mcp --profile <name>`:

```toml
[mcp.profiles.notes]
toolset = "agent"
read_only = true
scopes = ["notes:*"]
default_scope = "notes:inbox"
```

`toolset` can be `agent`, `admin` (only the administrative toolset), `all`, or a list of tool names. Profile scope rules can only narrow the server allowlist, and a profile cannot make a read-only server writable. Profiles select what tools and data are available, not who may connect; anyone with access to the listener can choose a profile.
