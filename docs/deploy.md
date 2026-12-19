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
  ghcr.io/zatevakhin/memi:0.2
```

The same with Compose:

```yaml
services:
  memi:
    image: ghcr.io/zatevakhin/memi:0.2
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

## Upgrade to store schema 4

The new server upgrades schema 1, 2 or 3 to schema 4 before listening. It creates one consistent backup of the original store beside the database (`memi.db.schema1-<UTC time>.bak`, `schema2` or `schema3`, named for the starting schema, for the default name) and runs every step of the chain in one transaction; the backup opens with the server that wrote that schema, and a restart on schema 4 creates no further backup. Schema 1 goes through the [vocabulary conversion](packages.md#schema-2-migration) and every store through the schema 4 conversion in that transaction. The schema 4 conversion renames vocabularies to packages with their definitions, versions, history and bindings, adds the typed columns and keeps every existing memory and historical version untyped with empty fields: no kind, type or field is inferred, and no model or agent is involved. Nothing in existing data is rewritten and no vector rebuild is requested because of the upgrade. Each converted package must pass the same checks as `memi package apply`; one that does not (for example a stored vocabulary that reuses a core name) fails the migration with `cannot convert vocabulary` and its name. If the backup or migration fails, the server refuses to listen and the original store stays at its starting schema. A completed backup is kept even if migration fails. Older binaries cannot open schema 4.

### Rehearse on an isolated copy

Keep absolute paths to both binaries. Find the database path in `memi config show` (`server.db.value`) and check free space with `df -h` on both the rehearsal and database filesystems. Leave room for the database copy, backup, migration journal and comparison output. The rehearsal only reads the source store; use SQLite `.backup`, not `cp`, so committed writes in a live WAL are included.

Set `store` to the source database and `candidate` to the absolute path of the new binary, then run:

<!-- tested: schema-4-rehearsal -->
```sh
set -eu
umask 077
rehearsal=$(mktemp -d)
printf 'Rehearsal: %s\n' "$rehearsal"
before=$(sqlite3 -readonly "$store" 'PRAGMA user_version;')
case "$before" in 1|2|3) ;; *) echo 'Expected schema 1, 2 or 3' >&2; exit 1 ;; esac
sqlite3 -readonly "$store" ".backup '$rehearsal/memi.db'"
rehearse() { env -i PATH="$PATH" HOME="$rehearsal" MEMI_HOME="$rehearsal" MEMI_HTTP=false "$candidate" "$@"; }
rehearse server start
trap 'rehearse server stop >/dev/null' EXIT
rehearse server status > "$rehearsal/status.json"
rehearse stats > "$rehearsal/stats.json"
rehearse export --include-forgotten --include-vectors --out "$rehearsal/after.jsonl"
rehearse server stop
trap - EXIT
test "$(sqlite3 -readonly "$rehearsal/memi.db" 'PRAGMA user_version;')" = 4
set -- "$rehearsal"/memi.db.schema"$before"-*.bak
test "$#" -eq 1
test -f "$1"
test "$(sqlite3 -readonly "$1" 'PRAGMA user_version;')" = "$before"
printf 'Pre-upgrade backup: %s\n' "$1"
```

The empty environment and temporary home prevent use of the live configuration, embedding endpoint or control socket. `MEMI_HTTP=false` keeps the rehearsal server off TCP: it listens only on its own `run/memi.sock` and `run/mcp.sock`. Keep the files private: the export and backup contain memory content.

Verify the backup with the previous binary, not by opening it with the candidate. Copy the backup to `memi.db` in a **second** temporary home. Use the same `env -i` wrapper with that home and the absolute path to the previous binary. Start it, check `server status` reports the starting schema, take an export with `--include-forgotten --include-vectors`, and stop it. Do not copy production configuration to either home.

Compare the previous and candidate exports by memory ID. Check text, versions and timestamps, links (schema 1 links become relations), vector payloads and embedding configuration. Use `memi --no-touch get <id>`, `memi history <id>`, `memi stats` and passive keyword recall against each isolated server to compare usage counters, history and representative results. Account for the new export header and fields and the expected schema 1 vocabulary conversion; matching row totals alone are not sufficient. Without an embedding endpoint, check existing vectors in the export rather than using semantic recall.

### Cut over or recover

Pause writers and stop the old server or its service manager before starting the candidate on the live store. Keep writers paused until startup reports schema 4, the pre-upgrade backup is present and readable with the old binary on an isolated copy, and representative passive reads succeed. Keep the previous binary and backup until the upgrade is accepted.

To roll back, **stop the upgraded server** and disable automatic restarts. Set `store` to the live database path and `backup` to the verified pre-upgrade `.bak` file. Run as the service user. The example stages the restore on the same filesystem and saves the upgraded database and any sidecars together before installing the backup:

<!-- tested: schema-4-restore -->
```sh
set -eu
umask 077
before=$(sqlite3 -readonly "$backup" 'PRAGMA user_version;')
case "$before" in 1|2|3) ;; *) echo 'Expected schema 1, 2 or 3 backup' >&2; exit 1 ;; esac
saved=$(mktemp -d "$(dirname "$store")/memi-upgraded.XXXXXX")
printf 'Keeping the upgraded store in %s\n' "$saved"
cp "$backup" "$saved/restore.db"
for suffix in '' -wal -shm -journal; do
    if [ -e "$store$suffix" ]; then mv "$store$suffix" "$saved/"; fi
done
mv "$saved/restore.db" "$store"
```

Start the previous binary on the restored database. Verify its schema and smoke-test before reopening writes. **Writes after the upgrade are not in the restored backup**; recover them separately if needed. If the initial migration failed and the store is still at its starting version, do not replace the unchanged store unnecessarily.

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
