# Control protocol (version 2)

Connect to the control Unix socket, or to `/api` on the server's [HTTP listener](deploy.md#the-http-listener), not to an MCP endpoint. `memi server status` reports `socket` and `api.url`. Send UTF-8 JSON-RPC 2.0, one object per newline. The first request on every connection is `hello`; a version mismatch is reported and the connection closes.

Over HTTP, first upgrade the connection with an HTTP/1.1 request, then use the upgraded connection exactly like the socket:

```http
GET /api HTTP/1.1
Host: 127.0.0.1:3040
Connection: Upgrade
Upgrade: memi-control
Authorization: Bearer <api_token>
```

The server answers `101 Switching Protocols` with `Upgrade: memi-control`. If the server has an `api_token`, the `Authorization` header must carry it; a missing or wrong token gets `401` before any upgrade. A request without the upgrade gets `426 Upgrade Required`, a non-loopback browser `Origin` gets `403`, and `/api` is `404` when the API is off. Unix socket clients do not need a token. memi serves no TLS.

```json
{"jsonrpc":"2.0","id":1,"method":"hello","params":{"protocol":2,"client":{"name":"example","version":"1"}}}
{"jsonrpc":"2.0","id":2,"method":"write","params":{"scope":"notes","text":"Deploys run on Fridays","idempotency_key":"deploy-day","_meta":{"timeout_ms":3000}}}
{"jsonrpc":"2.0","id":3,"method":"events.follow","params":{"since":0,"scope":"notes","until_count":1,"timeout_ms":3000}}
```

Send these in order, waiting for the reply to each request before submitting the next. The first reply has `result.protocol` and `result.server`; the write has `result.created` and `result.memory`. The follow request emits a `stream` notification with `params.id` equal to 3 and the event in `params.item`. It then replies once to ID 3 with a `result` whose `type` is `done` and whose `reason` is `count`. `next_since` is the cursor for the next request.

Server operations use the CLI command names (`get`, `stats`, `recall`, `write`, `query`, `catalog`); groups use dots (`link.add`, `package.apply`, `view.save`, `maintenance.purge`, `server.status`). Protocol 1 names (`remember`, `update`, `supersede`, `list`, `scopes`, `package.show`, `package.list`, `package.check`, `used`, `consolidate`, `invalidate`, `restore`, `forget`, `purge`, `scope.describe`) are unknown methods, and a protocol 1 peer is refused at `hello` with `protocol_mismatch`. Responses echo request IDs and contain either `result` or `error`. Domain failures use JSON-RPC code `-32000`; `error.data` contains memi's stable `code`, `retryable`, and optional `details` and `recovery`. Unknown methods use `-32601`. The CLI adds its own `ok` envelope; it is not part of this protocol.

Set `_meta.timeout_ms` on ordinary requests for a relative deadline (the CLI defaults to 30 seconds). `_meta.no_touch` suppresses usage recording. Cancel a request by sending this notification with the in-flight request's ID:

```json
{"jsonrpc":"2.0","id":4,"method":"events.follow","params":{"timeout_ms":0}}
{"jsonrpc":"2.0","method":"cancel","params":{"id":4}}
```

The cancelled request receives error code `interrupted`. A closed connection cancels outstanding work but does not roll back a write that already committed. Retry a lost `write` or `maintenance.consolidate` reply with the same idempotency key rather than assuming it failed.

`wait` takes `ids`, or `pending: true` with optional `scopes`. Its `timeout_ms` defaults to 120000; zero opts out of the wait deadline. `write`, `maintenance.consolidate` and each `import` batch accept a positive `wait_ms`. A wait ends once none of its memories is `pending`; with no embedding endpoint configured it succeeds at once and reports `disabled`. When a write opts in, it emits a `stream` item with `type: committed` and `recovery` after committing, before waiting for its embedding. Keep those IDs if the connection is lost before the final response. A committed write that times out or fails to embed also returns `error.data.recovery`.

The `hello` reply advertises `features.mcp`. After `hello`, `mcp.attach` with parameters `profile` and `client` upgrades an idle connection to one MCP session. If disabled, the server replies with `mcp_disabled`. After the success response, all further lines are MCP JSON-RPC, not memi control requests. `memi mcp` performs this exchange for stdio clients.

There are at most 32 in-flight requests per connection and 256 connections. Responses can arrive out of order across IDs. The line limit is 8 MiB and the write timeout is 30 seconds. A slow follower can receive `done` with reason `lagged`; resume with its `next_since` cursor.
