## 1. Loader

- [ ] 1.1 Add the package file loader (extension, JSON/YAML/TOML to JSON value, positioned errors) and use it in `package apply`. Unit tests for the mapping, errors and extensions in `src/package_file.rs`.
- [ ] 1.2 Test Each format is accepted by its extension, The same definition from three formats is one version, A parse error names file, format and position and An unknown extension is refused in `tests/vocab.rs`.

## 2. Repository packages in TOML

- [ ] 2.1 Convert `docs/packages/*.json` and `src/core.json` to TOML, with tests holding the expected JSON objects. Verify Starter packages are TOML.
- [ ] 2.2 Update docs, README, skill, tests and fixtures; run the repository checks and `nix build`.
