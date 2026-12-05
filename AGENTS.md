# Working on memi

- Follow the current OpenSpec proposal, design, delta specs and tasks. Work in milestone order. Record any deviations in the change's ledger and tick tasks only after verification.
- Keep scope minimal and literal: no unrequested auth, tokens, knobs, caps, background machinery or automatic removal. Scopes are opaque; memi does not infer a project or workspace.
- Tests must never touch a real memi home, server or socket. Use a temporary `MEMI_HOME`, a test-owned server, and fake external endpoints. Fault and clock hooks are behind `test-hooks`, never enabled in releases.
- Use the Nix devShell. Before handing off, run:

  ```sh
  nix develop -c cargo fmt --check
  nix develop -c cargo clippy --all-targets -- -D warnings
  nix develop -c cargo test --features test-hooks
  nix develop -c nix build
  ```
