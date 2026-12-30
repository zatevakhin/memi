## MODIFIED Requirements

### Requirement: config init writes a starter configuration

`memi config init` SHALL write a commented example `[embedding]` section when no embedding options are given, or an active section using `--provider`, `--model` and `--url` as applicable. Infer HTTP from a URL, never local inference from a model name. Keep `--force` necessary to overwrite. Neither `config init` nor `config show` SHALL load or download a model. Remove the public preset selector, not HTTP support.

#### Scenario: Init with the EmbeddingGemma 2 preset
- **WHEN** `memi config init --preset embeddinggemma-2 --url http://127.0.0.1:8091/v1` is used after the configuration change
- **THEN** it exits 1 with guidance to use `--model embeddinggemma-2` and does not create or overwrite the configuration

#### Scenario: Init with the EmbeddingGemma 2 model
- **WHEN** `memi config init --model embeddinggemma-2 --url http://127.0.0.1:8091/v1` runs without an existing file
- **THEN** it exits 0, the file has the HTTP model and URL and `memi config show` reports them without a `preset` setting

#### Scenario: Minimal local setup
- **WHEN** `memi config init --provider local` runs in a fresh home
- **THEN** the resulting configuration selects local llama.cpp without a URL, defaults to `ggml-org/embeddinggemma-2-GGUF` with `embeddinggemma-2-Q8_0.gguf`, `device = "auto"`, `auto_download = true` and `idle_timeout = "10m"`, and a second init without `--force` leaves the file untouched

### Requirement: The wait command observes background embedding

`memi wait` SHALL wait within its timeout until the given memories are `embedded`, `failed` or `disabled` (`--ids`), or the selected scopes have no pending embeddings (`--pending`). Waiting SHALL report the final states observed and never itself change them. A local provider preparing a model is not disabled.

#### Scenario: Wait with embeddings disabled
- **WHEN** neither provider is configured and `memi write --wait 5s "x"` and then `memi wait --ids <id> --timeout 5s` run
- **THEN** both exit 0 immediately and report the memory's embedding state as `disabled`

#### Scenario: Wait for all pending embeddings
- **WHEN** 20 memories are pending and `memi wait --pending --timeout 60s` runs while the server embeds them
- **THEN** memi exits 0 after the last one is embedded, reporting 20 embedded and 0 failed

#### Scenario: Cold start exceeds an explicit wait
- **WHEN** the local GGUF is still loading after `memi write --wait 1s "x"` commits
- **THEN** the CLI exits 4 with the committed ID in recovery, and background processing can finish later

### Requirement: Doctor reports health

`memi doctor` SHALL report each check as `ok`, `warn` or `fail`, exiting 0 without failures and 3 with any. It SHALL always check configuration, server reachability and protocol. With a server, also check the store, extensions, dimension and queue. Check an HTTP endpoint within 5 seconds or report the server's actual local readiness, device and failures. Diagnosis SHALL NOT wake an unloaded model or start a download.

#### Scenario: Healthy store
- **WHEN** the HTTP endpoint is up, returns the configured dimension, and no embedding failed
- **THEN** `memi doctor` reports `config`, `server`, `store`, `sqlite`, `fts5`, `sqlite_vec`, `endpoint`, `dimension` and `embeddings` as `ok`, and exits 0

#### Scenario: Unreachable endpoint
- **WHEN** the endpoint refuses connections
- **THEN** `memi doctor` reports the endpoint check as `fail` within 6 seconds, and exits 3

#### Scenario: No server
- **WHEN** no server runs and `memi doctor` runs
- **THEN** the `server` check fails with `daemon_unavailable`, the configuration check still runs, and memi exits 3

#### Scenario: No configuration file
- **WHEN** no configuration file exists and `memi doctor` runs
- **THEN** the `config` check is `ok` and its details include `exists: false` and the path it checked

#### Scenario: Local diagnosis does not probe a URL
- **WHEN** an otherwise healthy local server is unloaded, running on fallback CPU or unable to load its model
- **THEN** `memi doctor` reports idle as healthy, fallback as a warning with exit 0 and failed preparation as a failure with exit 3, not an HTTP endpoint error

## ADDED Requirements

### Requirement: Local settings are explicit and fail safely

`memi config show` SHALL distinguish HTTP, local and disabled configuration. Use `[embedding]` keys `provider`, `model`, `file`, `device`, `auto_download`, `idle_timeout`, `cpu_threads`, `max_tokens` and `batch_size`. Preserve existing URL, model, dimension and API key variable overrides. Reject conflicting provider settings and obsolete preset selectors with an actionable diagnostic, never silently change providers or apply different prompts.

#### Scenario: Retired presets have migration guidance
- **WHEN** the user supplies `--preset`, `[embedding] preset` or `MEMI_EMBEDDING_PRESET`
- **THEN** the command exits 1 naming the replacement `--model`, `model` or `MEMI_EMBEDDING_MODEL` and guidance covers retaining explicit templates for custom HTTP aliases

#### Scenario: Invalid local configuration never sends data
- **WHEN** a local configuration also supplies an HTTP URL or API key setting, selects an invalid device, specifies zero threads or tokens, gives a negative timeout or requests a file outside the repository
- **THEN** startup exits 1 with `invalid_config` identifying the offending setting before fetching anything, changing the index or transmitting user data, and an invalid device diagnostic lists only `auto` and `cpu` as valid
