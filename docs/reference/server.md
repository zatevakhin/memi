# Server and network

```sh
memi server start
memi server status --pretty
memi server stop
```

One server owns one store. The store is one SQLite file with the records, the keyword index, the vectors, the embedding queue and the change feed. Only the server opens it, and it does all background work. The command line and MCP clients ask it. `memi serve` is the same server in the foreground.

The guides [Keep it running](../guides/keep-it-running.md) and [Other machines](../guides/other-machines.md) are the short way. This page has the details.

## The HTTP listener

The server listens on one port, `127.0.0.1:3040` unless you change it. Each service has a path:

| Path | Service | On by default | Token |
| --- | --- | --- | --- |
| `/mcp`, `/mcp/<profile>` | [MCP](mcp.md) (Streamable HTTP) | Yes | `mcp_token` |
| `/api` | The API for the [remote command line](#remote-command-line) | Yes | `api_token` |
| `/` | The read-only [web UI](ui.md), with its reads under `/ui/api/` | No | None: the UI has no login |

The switches, the address, the port and the tokens are in [Settings](settings.md#the-server).

- **Sockets.** The server also listens on a private Unix control socket, and on `mcp.sock` when MCP is on. `http = false` leaves only those. When every service is off, no port is opened.
- **Status.** `memi server status` reports `http` (the address, the services that are on, whether each token is set) and `mcp.url`, `api.url` and `ui.url`.
- **A port that is taken.** The server does not start, and names the address and the settings to change.

## Tokens

- A client sends a token as `Authorization: Bearer <token>`.
- A token protects its own path only. A path without a token is open to everybody who can reach the port.
- Put tokens in the environment or in a protected file, not in a flag. `server start` and `server restart` hand a flag's token to the background server through its environment. A token that was only given as a flag must be given again on a restart.
- Requests from a web page on another machine (a non-loopback `Origin`) are refused on `/mcp` and `/api`.

memi has no TLS: data and tokens travel as plain text. Keep the listener on `127.0.0.1` and use an [SSH tunnel](#ssh-tunnels), a reverse proxy with TLS or a private network you trust. The server warns at the start when the UI, or `/api` without a token, can be reached from other machines.

## Remote command line

```sh
memi --url http://your-server:3040 recall 'deployment notes'
```

The client adds `/api` to the address, asks the server to upgrade the connection and then speaks the same [control protocol](protocol.md) as on the socket. So `export`, `exec` and `events --follow` work from other machines too.

- The client and the server must speak the same version of the control protocol. If they do not, the error is `protocol_mismatch`; install the same memi on both.
- The address is `http://host:port`, or `https://` behind a TLS proxy. It may have a path, but no user, query or fragment.
- With a token on the server (`MEMI_API_TOKEN`), set `MEMI_TOKEN` to the same value on the client.
- An address wins over the socket and turns off the automatic start of a local server.
- `server status` works remotely. `server start`, `stop` and `restart` need the local socket.

## SSH tunnels

The server keeps listening on `127.0.0.1`. On the client:

```sh
ssh -N -L 127.0.0.1:3040:127.0.0.1:3040 your-server
```

Now `http://127.0.0.1:3040` on the client is the server: for `memi --url`, for an MCP client with `/mcp`, and for the browser if the UI is on. SSH encrypts what goes through. Tokens are still checked.

## systemd

[`contrib/systemd/memi.service`](../../contrib/systemd/memi.service) is a user service. It expects memi in `~/.nix-profile/bin`; change `ExecStart` if yours is elsewhere.

```sh
install -Dm644 contrib/systemd/memi.service "$HOME/.config/systemd/user/memi.service"
systemctl --user daemon-reload
systemctl --user enable --now memi.service
memi server status
journalctl --user -u memi.service
```

- Stop a server you started by hand first: only one can have the store.
- After a change of the settings: `systemctl --user restart memi.service`.
- To keep it running after you log out: `loginctl enable-linger "$USER"`, if your system allows it.
- macOS has no systemd. Use `memi serve` or `memi server start`.

## NixOS

Add the repository as a flake input and `inputs.memi.nixosModules.memi` to your modules:

```nix
{
  services.memi = {
    enable = true;
    mode = "user";
    settings.default_scope = "global";
  };
}
```

| Option | Meaning |
| --- | --- |
| `mode = "user"` | One server for each user, with the usual folders. Set `users.users.<name>.linger = true;` to start it before login. |
| `mode = "system"` | One server that runs as `memi`, with `MEMI_HOME=/var/lib/memi` and `XDG_CACHE_HOME=/var/cache/memi` |
| `http.enable`, `http.host`, `http.port` | The listener: on, `127.0.0.1`, `3040` |
| `mcp.enable`, `api.enable`, `ui.enable` | The services: on, on, off |
| `mcp.tokenFile`, `api.tokenFile` | Absolute paths of secret files, as strings, such as `"/run/secrets/memi-api-token"` |
| `settings` | Everything else, written to the server's `config.toml` |

- The secret files are loaded with `LoadCredential` at the start and never copied to the Nix store. Do not put secrets in `settings` or `extraArgs`: those do end up there.
- In user mode all servers want the same port. With more than one user, set `http.enable = false`, or run the servers without the module.
- To look into the store of system mode: `sudo -u memi env MEMI_HOME=/var/lib/memi memi stats`. To restart it: `systemctl restart memi.service`.
- `settings` are the server's. A setting of the command line, such as another default scope, goes into the configuration of its user.
- To enable local embeddings, set `services.memi.package = inputs.memi.packages.${pkgs.stdenv.hostPlatform.system}.full;` and `services.memi.settings.embedding.provider = "local";`. The default package does not include the engine.

### GPU driver cache

Keep the GPU driver's shader cache writable by the account running memi and persistent across starts. The NixOS system service sets `XDG_CACHE_HOME=/var/cache/memi` and systemd creates that directory for `memi` (`CacheDirectory=memi`). User services normally inherit the user's cache location, usually `~/.cache`. For a custom service or container with a read-only or absent home, give the service user a writable cache directory or volume and set `XDG_CACHE_HOME` to its path. This cache is separate from the GGUF model cache under `MEMI_HOME/models`. The standard Docker image does not include local inference; for a GPU-backed HTTP embedder in a separate container, provide the driver cache to that container instead.

## Docker

The image `ghcr.io/zatevakhin/memi` exists for linux/amd64 and linux/arm64. It runs `memi serve` as a normal user, with `MEMI_HOME=/data` and the listener on `0.0.0.0:3040` inside the container.

Make the two tokens first, one for agents and one for the command line:

```sh
export MEMI_MCP_TOKEN=$(openssl rand -hex 32) MEMI_API_TOKEN=$(openssl rand -hex 32)
```

Keep them: your clients need them too. These examples use the released 0.5 image, which still uses `MEMI_EMBEDDING_PRESET`. If you build an image from the unreleased source, use `MEMI_EMBEDDING_MODEL` instead (see [Migrating from presets](embeddings.md#migrating-from-presets)). Then start memi:

```sh
docker run -d --name memi \
  -v memi-data:/data \
  -p 127.0.0.1:3040:3040 \
  -e MEMI_MCP_TOKEN -e MEMI_API_TOKEN \
  -e MEMI_EMBEDDING_PRESET=embeddinggemma-2 \
  -e MEMI_EMBEDDING_URL=http://embedder:8080/v1 \
  ghcr.io/zatevakhin/memi:0.5
```

`http://embedder:8080/v1` stands for the address of your own [embedding service](embeddings.md). Without the two lines with `EMBEDDING`, search goes by words.

Compose brings everything, also the embedding service. Save this as `compose.yaml`, make the two tokens as above, and run `docker compose up -d`:

```yaml
services:
  memi:
    image: ghcr.io/zatevakhin/memi:0.5
    restart: unless-stopped
    depends_on:
      embedder:
        condition: service_healthy
    ports:
      - "127.0.0.1:3040:3040"
    volumes:
      - memi-data:/data
    environment:
      MEMI_MCP_TOKEN: ${MEMI_MCP_TOKEN:?set MEMI_MCP_TOKEN}
      MEMI_API_TOKEN: ${MEMI_API_TOKEN:?set MEMI_API_TOKEN}
      MEMI_EMBEDDING_PRESET: embeddinggemma-2
      MEMI_EMBEDDING_URL: http://embedder:8080/v1
  embedder:
    image: ghcr.io/ggml-org/llama.cpp:server
    restart: unless-stopped
    command: >-
      --embedding -hf ggml-org/embeddinggemma-2-GGUF:Q8_0 --no-mmproj
      --alias embeddinggemma-2 -c 8192 -b 8192 -ub 8192
    environment:
      LLAMA_CACHE: /models
    volumes:
      - models:/models
    healthcheck:
      test: ["CMD", "curl", "-f", "http://localhost:8080/health"]
      interval: 5s
      start_period: 15m
volumes:
  memi-data:
  models:
```

The first start downloads the model, and memi starts after that. Try it:

```sh
docker compose exec memi memi write 'A car is parked in the garage.' --wait 10s
docker compose exec memi memi recall --text 'automobile'
```

`docker compose down` stops both and keeps the volumes with your memories and the model.

- **`/data`** holds the store, the settings and the sockets. Keep it on a volume.
- **The port** belongs on `127.0.0.1`, unless a TLS proxy or a private network is in front of it.
- **Embeddings** come from the `MEMI_EMBEDDING_*` variables or from `/data/config.toml`. Without them, search goes by words only. All other settings can go into that file too.
- **MCP** is at `http://127.0.0.1:3040/mcp`, with `Authorization: Bearer $MEMI_MCP_TOKEN`.
- **The web UI** is off. `MEMI_UI=true` turns it on. It has **no login**: whoever reaches the port can read every memory.
- **Commands** work inside the container: `docker exec memi memi server status`. The health check runs the same one.
- **From another machine**, open an [SSH tunnel](#ssh-tunnels), or publish the port in a private network. Then set `MEMI_URL` to the address and `MEMI_TOKEN` to the API token.

## Back up and restore

Run this on the machine where memi runs, and while it is running:

```sh
store=$(memi config show | jq -r .server.db.value)
sqlite3 "$store" ".backup '/path/to/memi-backup.db'"
```

SQLite's online backup makes a complete copy while the server runs. Do not copy the file with `cp`: recent changes may still be in the `-wal` file beside it.

To restore:

1. Stop the server, and whatever restarts it.
2. Move the store away, with the `-wal`, `-shm` and `-journal` files beside it.
3. Copy the backup to the path of the store.
4. Start the server. What was written after the backup is gone.

`memi export` and `memi import` make a copy that is not tied to SQLite: records, packages and views as [JSONL](export-format.md).

This memi opens only stores with schema 4. It refuses any other store and leaves it as it is (`schema_unsupported`).
