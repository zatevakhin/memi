# Control protocol (version 2)

This is what the command line speaks with the server. Use it to write a client of your own. Agents use [MCP](mcp.md) instead.

```json
{"jsonrpc":"2.0","id":1,"method":"hello","params":{"protocol":2,"client":{"name":"example","version":"1"}}}
{"jsonrpc":"2.0","id":2,"method":"write","params":{"scope":"notes","text":"Deploys run on Fridays","idempotency_key":"deploy-day","_meta":{"timeout_ms":3000}}}
{"jsonrpc":"2.0","id":3,"method":"events.follow","params":{"since":0,"scope":"notes","until_count":1,"timeout_ms":3000}}
```

Send these one after the other, and wait for each reply:

1. The first reply has `result.protocol` and `result.server`.
2. The write returns `result.created` and `result.memory`.
3. The third request first sends a `stream` notification: `params.id` is 3, and the event is in `params.item`. Then comes one reply to ID 3 whose `result` has the `type` `done` and the `reason` `count`. `next_since` is the position for the next request.

## Connect

Connect to the control socket, or to `/api` on the [HTTP listener](server.md#the-http-listener). `memi server status` reports both as `socket` and `api.url`. Send JSON-RPC 2.0 in UTF-8, one object per line. The first request must be `hello`. If the versions differ, the server says `protocol_mismatch` and closes the connection.

Over HTTP, first upgrade the connection. After that it works like the socket:

```http
GET /api HTTP/1.1
Host: 127.0.0.1:3040
Connection: Upgrade
Upgrade: memi-control
Authorization: Bearer <api_token>
```

| Answer | Means |
| --- | --- |
| `101 Switching Protocols` with `Upgrade: memi-control` | Go on |
| `401` | The server has an `api_token`, and yours is missing or wrong |
| `403` | The request comes from a web page on another machine |
| `404` | The API is off |
| `426 Upgrade Required` | The request did not ask for the upgrade |

The socket needs no token. memi has no TLS.

## Requests and errors

- Methods have the names of the commands: `get`, `stats`, `recall`, `write`, `query`, `catalog`. Groups have a dot: `link.add`, `package.apply`, `view.save`, `maintenance.purge`, `server.status`.
- A reply has the ID of its request and either `result` or `error`. Replies may come in another order. The `ok` of the command line is not part of the protocol.
- An error of memi has the code `-32000`. Its `error.data` has a stable `code`, `retryable`, and sometimes `details` and `recovery`. An unknown method has `-32601`.
- `_meta.timeout_ms` limits a request, counted from its arrival; the command line sets 30 seconds. `_meta.no_touch` records no use.

## Lua and saved definitions

See [Lua: Control and MCP](lua.md#control-and-mcp) for `lua.eval`, `lua.write`, `saved.add`, `saved.remove` and invoking saved definitions. The socket and `/api` use the same request shapes.

## Cancel and retry

To stop a request, send `cancel` with its ID:

```json
{"jsonrpc":"2.0","id":4,"method":"events.follow","params":{"timeout_ms":0}}
{"jsonrpc":"2.0","method":"cancel","params":{"id":4}}
```

The stopped request fails with `interrupted`. Closing the connection stops everything that is still running, but does not undo a write that was saved. If the reply to a `write` or `maintenance.consolidate` is lost, send it again with the same `idempotency_key`.

## Waiting for embeddings

- `wait` takes `ids`, or `pending: true` and perhaps `scopes`. `timeout_ms` is 120000 unless you set it; 0 waits without a limit.
- `write`, `maintenance.consolidate` and each batch of `import` take a `wait_ms` above zero.
- A wait ends when none of its records is `pending`, also if some have `failed`. With `pending: true` it returns only the counts. With neither embedding provider configured it ends at once: with IDs it says `disabled`, with `pending: true` all counts are 0. Local model preparation is not `disabled`; a wait can time out while work remains queued.
- A write that waits first sends a `stream` item with `type: committed` and `recovery`, as soon as it is saved. Keep these IDs in case the connection breaks. If the wait then fails or takes too long, `error.data.recovery` has them too.

## Embedding status and search

`embeddings.status` and `server.status` distinguish `disabled`, `http` and `local`. HTTP endpoint and circuit details concern HTTP inference; a local provider does not require an endpoint. Local status includes the model state, engine, requested and active device, backend, optional device name and fallback reason separately from the worker and queue. `reembedding` reports an actual rebuild, not model preparation. A status read does not trigger a load or download. See [Embedding backends](embeddings.md#prepare-the-cache-and-check-status).

Search uses the configured provider and the same [degradation and error codes](retrieval.md#degradation-and-re-embedding) as the CLI. A semantic-only query that cannot be embedded returns `error.data.code: embedding_unavailable`, including for local inference failure.

## MCP over this connection

The reply to `hello` has `features.mcp`. After it, `mcp.attach` with `profile` and `client` turns an idle connection into one MCP session: once it succeeds, every line is MCP. If MCP is off, the error is `mcp_disabled`. This is what `memi mcp` does. MCP clients can read `memi://health` for provider, model, coverage and local execution state without starting inference. Where the profile exposes `memory_embeddings`, its `status` action reports the same provider and device information.

## Limits

| Limit | Value |
| --- | --- |
| Connections | 256 |
| Requests at the same time, per connection | 32 |
| Length of a line | 8 MiB |
| Time to accept what the server writes | 30 seconds |

A client that follows events too slowly gets `done` with the reason `lagged`. Go on with its `next_since`.
