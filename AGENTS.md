# Working on memi

- Follow the current OpenSpec proposal, design, delta specs and tasks. Work in milestone order. Record any deviations in the change's ledger and tick tasks only after verification.
- Keep scope minimal and literal: no unrequested auth, tokens, knobs, caps, background machinery or automatic removal. Scopes are opaque; memi does not infer a project or workspace.
- What the README lists under [Built this way on purpose](README.md#built-this-way-on-purpose) is intentional. Do not "fix" it. If a task seems to need that, stop and say so.
- Tests must never touch a real memi home, server or socket. Use a temporary `MEMI_HOME`, a test-owned server, and fake external endpoints. Fault and clock hooks are behind `test-hooks`, never enabled in releases.
- Use the Nix devShell. Before handing off, run:

  ```sh
  nix develop -c cargo fmt --check
  nix develop -c cargo clippy --all-targets -- -D warnings
  nix develop -c cargo test --features test-hooks
  ```

- For UI work (`web/ui`, `src/ui*`), also run the following. Give any cargo command with other features its own `--target-dir`; never run it concurrently in the shared `target/` (integration tests and Playwright run the built `memi`).

  ```sh
  nix develop -c cargo test --no-default-features --target-dir target/no-default-features --test ui_build
  nix develop -c cargo test --features test-hooks --test ui_build_support
  nix develop -c npm --prefix web/ui ci
  nix develop -c npm --prefix web/ui run check
  nix develop -c npm --prefix web/ui run test
  nix develop -c npm --prefix web/ui run test:e2e
  ```

  Playwright starts its own server from `target/e2e` with a temporary home, fake embedder and ephemeral port; it is not run in CI. Its reports go to the gitignored `web/ui/artifacts/`.
