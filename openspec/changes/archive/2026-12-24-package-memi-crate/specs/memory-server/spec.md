## MODIFIED Requirements

### Requirement: Builds embed the current UI

Default checkout builds SHALL build and embed the UI from `web/ui` when inputs change, ignoring leftover `web/ui/dist`. Default crate builds SHALL embed the shipped UI without running npm or writing outside `OUT_DIR`. In either build, `MEMI_UI_DIST` SHALL override the UI with a prebuilt directory. Compressible assets SHALL be embedded as gzip, served as gzip to clients that accept it and uncompressed otherwise, with ETag revalidation.

#### Scenario: Changed UI sources are rebuilt
- **WHEN** a file under `web/ui/src` changes and the default build runs again in a checkout
- **THEN** the new binary serves the changed UI, even if a stale `web/ui/dist` exists

#### Scenario: Packaged assets are embedded
- **WHEN** the default build runs from an unpacked Cargo package without Node or npm
- **THEN** the resulting server serves the bundled page and assets

#### Scenario: Prebuilt UI directory is embedded
- **WHEN** `MEMI_UI_DIST` names a directory with `index.html`
- **THEN** that directory is embedded without running npm, and a directory without `index.html` fails the build with a clear message

#### Scenario: Assets are served compressed
- **WHEN** a client requests a compressible asset with and without `Accept-Encoding: gzip`
- **THEN** it receives gzip with `Content-Encoding: gzip`, or the identical uncompressed bytes, and a matching `If-None-Match` gets 304
