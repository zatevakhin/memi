## Why

Installing memi from a Cargo crate should give users the complete program without requiring a frontend toolchain.

## What Changes

- Ship a prebuilt UI in the Cargo package and keep source builds unchanged.
- Use Cargo's recorded commit for builds from the crate and verify an installation without Node in CI.

## Capabilities

### Modified Capabilities

- `memory-server`: Default crate builds embed packaged assets without running npm.

## Impact

Cargo build and packaging, CI, and installation documentation. No runtime configuration or API changes.
