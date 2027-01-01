# Keep it running

At the end, memi is there whenever you log in, with its page for the browser.

If your agent starts memi with `--start-server`, you may not need this: memi comes back with the first session. Then only do step 1.

## 1. Always show the page

`memi config path` says where the settings file is, on Linux `~/.config/memi/config.toml`. Create it if it is not there, and write:

```toml
[server]
ui = true
```

Then stop memi and start it again. `memi server restart` is not enough here: it keeps the page as it was.

<!-- tested: page -->
```sh
memi server stop
memi server start
```

From now on, you no longer need `--ui`. If you start memi with other options, give them again.

## 2. Start when you log in (Linux with systemd)

Most Linux systems have systemd: `systemctl --version` tells you. Without it, and on macOS, let your agent start memi, or run `memi server start` after you log in.

This makes memi a service of your user:

<!-- tested: unit -->
```sh
mkdir -p ~/.config/systemd/user
cat > ~/.config/systemd/user/memi.service <<'EOF'
[Unit]
Description=memi memory server

[Service]
ExecStart=%h/.cargo/bin/memi serve
Restart=on-failure

[Install]
WantedBy=default.target
EOF
```

If `command -v memi` shows another place, write that one after `ExecStart=`. Then stop the server you have, and start the service:

```sh
memi server stop
systemctl --user daemon-reload
systemctl --user enable --now memi.service
memi server status
```

The answer of the last command should have `"state":"running"` in it. To keep memi running while you are logged out, run `loginctl enable-linger "$USER"`.

[NixOS](../reference/server.md#nixos) and [Docker](../reference/server.md#docker) have their own ways.

## Update

```sh
cargo install memi --locked
systemctl --user restart memi.service
```

Without the service, the second command is `memi server restart`.

Before returning to 0.6.0 or older (including 0.5.0), reapply definitions without the new type setting keys using the newer server, or restore your pre-update backup. The old server can refuse startup with `store_unavailable` if it finds an unknown type key. Without the new keys, 0.6.0 can open otherwise compatible stores. Removing settings does not recover forgotten records.
