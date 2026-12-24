# Deploying memi

Run one `memi serve` per store. The service owns the database and runtime sockets; the CLI runs as the same user. The service can run with no embedding endpoint (keyword search only). For model setup, see `memi config init --help`.

## The HTTP listener

The server listens on one HTTP port, `127.0.0.1:3040` by default, with a path per service:

| Path | Service | Switch (default) | Token |
| --- | --- | --- | --- |
| `/mcp`, `/mcp/<profile>` | [MCP](mcp.md) (Streamable HTTP) | `mcp` (on) | `mcp_token` |
| `/api` | The CLI control API, for [remote CLI access](#remote-cli-access) | `api` (on) | `api_token` |
| `/` | The read-only [web UI](ui.md), with its reads under `/ui/api/` | `ui` (off) | none: the UI has no login |

Beside it, the server always listens on its private Unix control socket, and on `mcp.sock` when MCP is on. `http = false` turns the HTTP listener off, leaving only those sockets. When every service is off, no port is bound either.

| Config key | Environment | Flag | Default |
| --- | --- | --- | --- |
| `[server] http` | `MEMI_HTTP` | `--http[=BOOL]` | `true` |
| `[server] http_host` | `MEMI_HTTP_HOST` | `--http-host` | `127.0.0.1` |
| `[server] http_port` | `MEMI_HTTP_PORT` | `--http-port` | `3040` |
| `[server] mcp` | `MEMI_MCP` | `--mcp[=BOOL]` | `true` |
| `[server] api` | `MEMI_API` | `--api[=BOOL]` | `true` |
| `[server] ui` | `MEMI_UI` | `--ui[=BOOL]` | `false` |
| `[server] mcp_token` | `MEMI_MCP_TOKEN` | `--mcp-token` | Unset |
| `[server] api_token` | `MEMI_API_TOKEN` | `--api-token` | Unset |

Flags override environment, which overrides the file. Switches in the environment accept `true`, `false`, `1` and `0`. A token is checked as `Authorization: Bearer <token>` on its own path only; a path without a token is open to anyone who can reach the port. Browser requests from a non-loopback `Origin` are refused on `/mcp` and `/api`. Prefer the environment or a protected config file over token flags; `server start` and `server restart` hand a flag token to the detached server through its environment, and a flag-only token must be passed again on restart. `memi server status` reports `http` (the bound address, which services are on and whether each token is set), and `mcp.url`, `api.url` and `ui.url`; `memi config show` reports each setting with its source and only the presence of tokens. If the address cannot be bound, the server does not start and names the address and these settings.

memi does not serve TLS. Keep the listener on loopback and use an [SSH tunnel](#ssh-tunnels), a TLS reverse proxy or a trusted private network for remote use. The server warns at start when the UI, or `/api` without a token, is reachable beyond loopback.

The embedding endpoint can also come from the environment, so a server can run without a config file: `MEMI_EMBEDDING_PRESET`, `MEMI_EMBEDDING_URL`, `MEMI_EMBEDDING_MODEL`, `MEMI_EMBEDDING_DIMS` and `MEMI_EMBEDDING_API_KEY_ENV` override the matching `[embedding]` keys, and setting any of them enables embedding as the `[embedding]` section does.

## systemd user service

Install `memi` so it is available at `$HOME/.nix-profile/bin/memi`, or set `ExecStart` in the installed unit to your absolute binary path. Stop an existing detached server before starting the service for the same store.

```sh
install -Dm644 contrib/systemd/memi.service "$HOME/.config/systemd/user/memi.service"
systemctl --user daemon-reload
systemctl --user enable --now memi.service
memi server status
journalctl --user -u memi.service
```

Use `systemctl --user restart memi.service` after changing the server configuration. If it should keep running after logout, enable lingering for the service user with `loginctl enable-linger "$USER"` (subject to system policy). On macOS, use `memi serve` or `memi server start` instead.

## NixOS

Add this checkout as a flake input and include `inputs.memi.nixosModules.memi` in your NixOS modules. Example configuration:

```nix
{
  services.memi = {
    enable = true;
    mode = "user";
    settings.default_scope = "global";
  };
}
```

User mode starts one instance per user manager with the usual per-user paths. Configure `users.users.<name>.linger = true;` if it should start before login. In `mode = "system"`, one service runs as `memi` with `MEMI_HOME=/var/lib/memi`; use `sudo -u memi env MEMI_HOME=/var/lib/memi memi stats` to inspect that store. Manage it with `systemctl restart memi.service`.

The module passes the [HTTP listener](#the-http-listener) settings as flags: `http.enable`, `http.host` (default `127.0.0.1`) and `http.port` (default `3040`), and the switches `mcp.enable`, `api.enable` (both on) and `ui.enable` (off). In user mode every instance uses the same port, so with more than one user set `http.enable = false` or give each user their own server outside the module. Set `mcp.tokenFile` and `api.tokenFile` to absolute, runtime-provisioned secret paths as strings, such as `"/run/secrets/memi-api-token"`. The service loads them with `LoadCredential` and reads them into `MEMI_MCP_TOKEN` and `MEMI_API_TOKEN` at launch. The secret values are not placed in the Nix store. Do not put secrets in `settings` or `extraArgs`, which become Nix store files. `settings` is rendered as the server's TOML; if assigning a client-side default such as a different scope, set it for your client separately.

## Docker

The image `ghcr.io/zatevakhin/memi` (linux/amd64 and linux/arm64) runs `memi serve` as a non-root user with `MEMI_HOME=/data` and the HTTP listener on `0.0.0.0:3040` inside the container. Keep `/data` on a volume: it holds the store, the configuration and the sockets. Publish the port on loopback unless a TLS proxy or a trusted private network is in front, and pass the tokens through the environment:

```sh
docker run -d --name memi \
  -v memi-data:/data \
  -p 127.0.0.1:3040:3040 \
  -e MEMI_MCP_TOKEN -e MEMI_API_TOKEN \
  -e MEMI_EMBEDDING_PRESET=embeddinggemma-2 \
  -e MEMI_EMBEDDING_URL=http://embedder:8080/v1 \
  ghcr.io/zatevakhin/memi:0.3
```

The same with Compose:

```yaml
services:
  memi:
    image: ghcr.io/zatevakhin/memi:0.3
    restart: unless-stopped
    ports:
      - "127.0.0.1:3040:3040"
    volumes:
      - memi-data:/data
    environment:
      MEMI_MCP_TOKEN: ${MEMI_MCP_TOKEN:?set MEMI_MCP_TOKEN}
      MEMI_API_TOKEN: ${MEMI_API_TOKEN:?set MEMI_API_TOKEN}
      MEMI_EMBEDDING_PRESET: embeddinggemma-2
      MEMI_EMBEDDING_URL: http://embedder:8080/v1
volumes:
  memi-data:
```

- Embeddings come from the `MEMI_EMBEDDING_*` variables ([above](#the-http-listener)) or from an `[embedding]` section in `/data/config.toml`; without either, search is keyword-only. Any other setting goes in `/data/config.toml` too.
- MCP is at `http://127.0.0.1:3040/mcp` with `Authorization: Bearer $MEMI_MCP_TOKEN`.
- The web UI is off. `MEMI_UI=true` serves it at `/`; it has **no login**, so anyone who reaches the port can read every memory.
- The health check runs `memi server status` in the container; so can you: `docker exec memi memi server status`. CLI commands work the same way inside the container.
- From another machine, set `MEMI_URL=http://host:3040` and `MEMI_TOKEN` to the API token. The CLI must be the same memi version as the server.

## Back up and restore

Back up the store with SQLite's online backup, which makes a consistent copy even while the server runs and only reads the store. Do not use `cp` on a live store: committed writes may still be in the WAL. The store is the path `memi config show` reports as `server.db.value`:

```sh
sqlite3 "$store" ".backup '/path/to/memi-backup.db'"
```

To restore, stop the server (and disable automatic restarts), move the store and any `-wal`, `-shm` or `-journal` files beside it out of the way, copy the backup to the store path, and start the server again. Writes made after the backup are not in it. For a portable copy of memories, packages and views, use `memi export` and `memi import` (see the [JSONL format](export-format.md)).

This memi opens only store schema 4. A store with any other schema is refused with `schema_unsupported` and left untouched.

## Remote CLI access

The CLI reaches a remote server through `/api` on its [HTTP listener](#the-http-listener). Give the client the server's base URL; the client adds `/api`:

```sh
memi server start --http-host 0.0.0.0
memi --url http://your-server:3040 recall "deployment notes"
```

The client asks the server to upgrade the HTTP connection on `/api` and then speaks the same [control protocol](protocol.md) as on the Unix socket, so streaming commands such as `export`, `exec` and `events --follow` work remotely. The client must run the same memi version as the server.

Without `api_token`, anyone who can reach the port can use the control API. Set `MEMI_API_TOKEN` on the server and `MEMI_TOKEN` to the same value on the client to require it. HTTP does **not** use TLS here: data and tokens are sent in plaintext. Keep the listener on loopback and forward the port over SSH (see below), or use a trusted private network.

| Config key | Environment | Flag | Default |
| --- | --- | --- | --- |
| `[client] url` | `MEMI_URL` | `--url` | Unset (Unix socket) |
| `[client] token` | `MEMI_TOKEN` | `--token` | Unset |

The URL is `http://host:port` (or `https://` behind a TLS proxy), optionally with a path prefix, without credentials, query or fragment. A remote URL takes precedence over the socket and disables automatic local startup. `server status` works remotely; `server start`, `stop` and `restart` require a local socket.

## SSH tunnels

Keep the HTTP listener on loopback on the server (the default). On the client, forward its port:

```sh
ssh -N -L 127.0.0.1:3040:127.0.0.1:3040 your-server
```

Then use `memi --url http://127.0.0.1:3040` for the CLI and `http://127.0.0.1:3040/mcp` for an MCP client, sending `Authorization: Bearer …` if the server requires a token. The tunnel encrypts traffic in transit; memi does not serve TLS itself. Use `memi mcp` or the Unix socket directly when the client is local.
