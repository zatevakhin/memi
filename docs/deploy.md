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

## SSH tunnels

Keep TCP MCP on loopback on the server: `memi server start --mcp --mcp-host 127.0.0.1 --mcp-port 3040`. On the client, forward that port:

```sh
ssh -N -L 127.0.0.1:3040:127.0.0.1:3040 your-server
```

Configure the MCP client for `http://127.0.0.1:3040/mcp` and send `Authorization: Bearer …` if the server requires a token. The tunnel encrypts traffic in transit; memi does not serve TLS itself. Use `memi mcp` or the Unix socket directly when the client is local.
