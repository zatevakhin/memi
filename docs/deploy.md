# Deploying memi

Run one `memi serve` per store. The service owns the database and runtime sockets; the CLI runs as the same user. The service can run with no embedding endpoint (keyword search only). For model setup, see `memi config init --help`.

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
    mcp.enable = true;
    settings.default_scope = "global";
  };
}
```

User mode starts one instance per user manager with the usual per-user paths. Configure `users.users.<name>.linger = true;` if it should start before login. In `mode = "system"`, one service runs as `memi` with `MEMI_HOME=/var/lib/memi`; use `sudo -u memi env MEMI_HOME=/var/lib/memi memi stats` to inspect that store. Manage it with `systemctl restart memi.service`.

For optional TCP MCP, set `mcp.host` (normally `127.0.0.1`) and `mcp.port`. Set `mcp.tokenFile` to an absolute, runtime-provisioned secret path as a string, such as `"/run/secrets/memi-mcp-token"`. The service reads the credential into `MEMI_MCP_TOKEN` at launch. The secret value is not placed in the Nix store. Do not put secrets in `settings` or `extraArgs`, which become Nix store files. `settings` is rendered as the server's TOML; if assigning a client-side default such as a different scope, set it for your client separately.

## Containers

Run the binary in the foreground, as a non-root user with a writable persistent mount for `MEMI_HOME`. For TCP MCP, inject `MEMI_MCP_HOST=0.0.0.0` and `MEMI_MCP_PORT=3040`; inject `MEMI_MCP_TOKEN` from your secret manager if needed. Bind any published host port to loopback unless there is a trusted TLS proxy or private transport in front. Inside the container:

```sh
MEMI_HOME=/data/memi MEMI_MCP_HOST=0.0.0.0 MEMI_MCP_PORT=3040 memi serve --mcp
```

Run CLI commands inside the container with the same `MEMI_HOME`. TCP carries only MCP, not the CLI control protocol.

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
rehearse() { env -i PATH="$PATH" HOME="$rehearsal" MEMI_HOME="$rehearsal" "$candidate" "$@"; }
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

The empty environment and temporary home prevent use of the live configuration, embedding endpoint or control socket. The rehearsal server listens only on its own `run/memi.sock`, with MCP and UI off. Keep the files private: the export and backup contain memory content.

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

The TCP control listener is off by default. On the server, set a port; the host defaults to `127.0.0.1`:

```sh
memi server start --control-host 0.0.0.0 --control-port 3042
memi --url tcp://your-server:3042 recall "deployment notes"
```

Without a token, anyone who can reach the port can use the control API. The server warns when binding beyond loopback without a token. Set `MEMI_CONTROL_TOKEN` on the server and `MEMI_TOKEN` to the same value on the client to require authentication. TCP does **not** use TLS: both data and tokens are sent in plaintext. Keep the listener on loopback and forward the port over SSH (see below), or use a trusted private network.

| Config key | Environment | Flag | Default |
| --- | --- | --- | --- |
| `[server] control_host` | `MEMI_CONTROL_HOST` | `--control-host` | `127.0.0.1` |
| `[server] control_port` | `MEMI_CONTROL_PORT` | `--control-port` | Unset (off) |
| `[server] control_token` | `MEMI_CONTROL_TOKEN` | `--control-token` | Unset |
| `[client] url` | `MEMI_URL` | `--url` | Unset (Unix socket) |
| `[client] token` | `MEMI_TOKEN` | `--token` | Unset |

Flags override environment, which overrides the file. Prefer environment or a protected config file over token flags; pass a flag-only server token again on restart. A remote URL takes precedence over the socket and disables automatic local startup. `server status` works remotely and reports the bound `control.address`; `server start`, `stop`, and `restart` require a local socket.

## SSH tunnels

Keep TCP MCP on loopback on the server: `memi server start --mcp --mcp-host 127.0.0.1 --mcp-port 3040`. On the client, forward that port:

```sh
ssh -N -L 127.0.0.1:3040:127.0.0.1:3040 your-server
```

Configure the MCP client for `http://127.0.0.1:3040/mcp` and send `Authorization: Bearer …` if the server requires a token. The tunnel encrypts traffic in transit; memi does not serve TLS itself. Use `memi mcp` or the Unix socket directly when the client is local.
