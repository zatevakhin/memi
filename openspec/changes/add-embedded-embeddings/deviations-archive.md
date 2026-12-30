# Deviations archive

## DEV-1: HTTP generation protection implemented ahead of local loading
- Ref: tasks.md 2.1-2.4, 3.1-3.2 and 5.1-5.2
- Planned: Finish local acquisition and inference before integrating generation protection and documenting the delivered provider choices.
- Implemented: Model-first configuration and HTTP generation protection are in place, with migration documentation. FastEmbed build features resolve, but local startup still rejects local inference. Tasks that require a running local provider remain unticked.
- Why: FastEmbed 8.1.2 has no path-based BERT or Gemma constructor. The Hub constructors can request absent files. This round protected the existing index without introducing a network-capable offline path or releasing a partial local provider.
- Decision: arbiter
- Status: accepted
- Decided by: arbiter
  > (Defer further integration) Dispatch explicitly requires task order, and `src/embed.rs:298` still rejects local inference. Preserve the existing HTTP safeguards, resume incomplete prerequisites in order, and leave unfinished tasks unticked.

## DEV-2: HTTP endpoint changes require a replacement probe
- Ref: design.md "One semantic space" and tasks.md 3.1-3.2
- Planned: Preserve equivalent legacy HTTP spaces only where compatibility can be proven; probe before incompatible replacement.
- Implemented: The HTTP fingerprint includes the sanitized endpoint, model, dimension, templates, character cap and normalization. Legacy fingerprints omit the endpoint and cap, so they are retained but not reused after upgrade without a successful probe and rebuild. The browser outage fixture now expects old coverage to be excluded when switching to an unreachable URL.
- Why: Separate endpoints can use different weights under the same model label and output length. The previous metadata cannot prove the identity of those endpoints or the original cap.
- Decision: arbiter
- Status: accepted
- Decided by: arbiter
  > (Require replacement probes) Changed sanitized endpoints and unverifiable legacy fingerprints cannot establish equivalent vector spaces. Retain the probe-before-activation behavior at `src/embed/worker.rs:542` and the existing outage assertions at `web/ui/e2e/server.spec.ts:67`.

## DEV-3: Some assertions were added after the implementation
- Ref: tasks.md 1.3 and 3.1; task instruction on red-before-green tests
- Planned: Run each new behavior assertion against the old implementation before implementing it.
- Implemented: Retrospective red in an isolated copy without the BGE profile or staged identity guard: `small_english_encoder` received plain `y` instead of the prefixed query (`tests/embedding.rs:248`); `failed_replacement_preserves_the_previous_index` exported vectors (`tests/embedding.rs:669`). Both exact tests then passed unchanged in the current tree with `--locked --features test-hooks --test embedding`.
- Why: These assertions were added during subsequent formatting and transfer coverage checks.
- Decision: arbiter
- Status: resolved
- Decided by: arbiter
  > (Require retrospective red-first verification) Dispatch explicitly requires red before green. Retain both regressions at `tests/embedding.rs:246` and `tests/embedding.rs:661`, demonstrate their intended failures against the pre-implementation behavior, then rerun green and document the retrospective verification.

## DEV-4: Path-only Candle implementations for BERT and Gemma
- Ref: design.md "Model and device choices" and task 2.1
- Planned: Use FastEmbed's Candle text loaders with a cache-only loader or small upstream adaptation where required.
- Implemented: In-tree Candle encoders load BERT CLS and EmbeddingGemma 2 from local paths. Gemma uses FastEmbed's config type and Qwen3 uses its public path-based loaders. Synthetic assets exercise inference without Hub calls.
- Why: FastEmbed 8.1.2 keeps BERT and Gemma weight loading private. A Cargo path/git patch would not ship with a crates.io install.
- Decision: arbiter
- Status: accepted
- Decided by: arbiter
  > (Accept in-tree encoders) The path-only Candle loaders at `src/embed/local.rs:577` and `src/embed/local.rs:584` satisfy the permitted cache-only approach without requiring an upstream patch. Retain real-checkpoint verification under task 5.2 before claiming support.

## DEV-5: Cache acceptance fixtures live with the server-backed embedding tests
- Ref: tasks.md 2.2
- Planned: Exercise offline reuse, an offline miss and a refused or interrupted download in `tests/embedding.rs` and `tests/server.rs`.
- Implemented: All three scenarios start the actual server from `tests/embedding.rs` using the shared `TestServer` fixture, isolated homes and a test-only loopback Hub. No separate cache case was added to `tests/server.rs`.
- Why: Keeping the synthetic model, Hub and daemon cases together avoids duplicating fixtures. The Gemma no-listener case also runs without an optional prompts file.
- Decision: arbiter
- Status: accepted
- Decided by: arbiter
  > (Accept shared fixtures) The acquisition tests at `tests/embedding.rs:1156`, `tests/embedding.rs:1188` and `tests/embedding.rs:1209` exercise the actual server with isolated homes and a controlled Hub; separate server tests would duplicate coverage.

## DEV-6: Device and idle work remains incomplete
- Ref: tasks.md 2.3 and 3.1
- Planned: Finish device selection, bounded CPU parallelism, fallback and idle acceptance before moving on to generations.
- Implemented: Device selection, CPU fallback, idle release and coalesced reload compile. Injected initialization failure and idle reload pass. Candle pool wiring for `cpu_threads`, runtime failure tests and busy idle-boundary coverage remain outstanding.
- Why: Work stopped during 2.3. The activation guard keeps unverified GPU-to-CPU fallback results separate from the old generation.
- Decision: arbiter
- Status: accepted
- Decided by: arbiter
  > (Retain partial implementation and activation guard) The guard at `src/embed/local.rs:258` prevents unverified backend changes from silently sharing vectors, as required by the specification. Leave tasks 2.3 and 3.1 unticked pending their remaining implementation and acceptance coverage.

## DEV-7: Local token splits retain deterministic source inputs
- Ref: design.md "One semantic space"; task 2.4
- Planned: Reproduce tokenizer inputs and test recall in `tests/retrieval.rs`.
- Implemented: Hash character windows, cutoff flag and rendered title boundary. Indexing and recall share the splitter and offline fixtures in `tests/embedding.rs`. The chunk 2 regression returned the whole body before the fix and now returns the exact token window.
- Why: Writes and imports need no tokenizer. Recall uses the active generation's tokenizer without waking the model.
- Decision: arbiter
- Status: accepted
- Decided by: arbiter
  > (Accept deterministic fingerprints and shared offline fixtures) The design explicitly permits equivalent deterministic inputs. `src/retrieval.rs:844` still reconstructs character windows, so exact token-window recall coverage remains outstanding.

## DEV-8: Transfer records carry an input fingerprint
- Ref: `specs/memory-sync/spec.md`; task 3.2
- Planned: Keep the existing JSONL format while proving both space and record input compatibility.
- Implemented: The additive `input_fingerprint` field was set aside. The wire shape is unchanged. Combined proof and mixed-input verification remain for the transfer round (task 3.2).
- Why: Model identity alone cannot detect an edited record paired with its old vectors.
- Decision: user
- Status: resolved
- Decided by: user
  > **Keep the existing JSONL record shape.** Bind the space and the input identity into the existing per-vector fingerprint, and re-embed records that cannot be verified on import. Reason: the approved proposal retains the JSONL format (Impact section). The work that was set aside for this is in result `62e6daa1`; take from it what fits this ruling.

## DEV-9: Adaptive local batches added without a red-first regression
- Ref: task 3.3; dispatch red-first instruction
- Planned: Demonstrate a failing closest fixture before implementing each new behavior.
- Implemented: Reverted the four/eight-input defaults. Restored the configured batch size and default ceiling. HTTP ceiling and local shutdown regressions passed. Adaptive sizing and priority remain unticked.
- Why: The shutdown regression was verified red then green; adaptive sizing was wired before a focused assertion.
- Decision: arbiter
- Status: resolved
- Decided by: arbiter
  > (Revert adaptive batching pending dedicated tests) The explicit red-first instruction precludes accepting an implementation-first exception. Revert only the adaptive sizing behavior at `src/embed.rs:373`, retaining unrelated shutdown and cancellation fixes.

## DEV-10: Remaining acceptance deferred at context warning
- Ref: tasks 1.1, 2.3, 3.1-3.4, 4.1-4.3, 5.1-5.2
- Planned: Complete and verify each scenario, including real hardware.
- Implemented: Synthetic thread, runtime fallback, idle, generation, shutdown and local diagnosis checks passed. Remaining coverage, provider/engine status work, MCP, UI, documentation and real Linux and Apple exercises are unticked. No checkpoint was downloaded and no hardware inference result is claimed.
- Why: The round reached its context warning while finishing the local doctor path. The Linux CUDA compile check does not verify acceleration or cross-device compatibility.
- Decision: arbiter
- Status: accepted
- Decided by: arbiter
  > (Accept deferral) Small rounds and hardware verification after task 2.3 merges are explicitly requested. Keep every incomplete task unticked, preserve all acceptance requirements, and record actual device results separately from synthetic tests and compilation checks.

## DEV-11: Verify backend compatibility at activation
- Ref: Tasks 3.1 and 5.2; A compatible device change is not a model change.
- Planned: Reuse vectors across verified compatible execution paths.
- Implemented: Linux compared vectors and rankings offline. Backend switches still rebuild. Implementation belongs to 3.1.
- Why: One machine's results cannot establish compatibility elsewhere. The user superseded the wait for criteria.
- Decision: user
- Status: resolved
- Decided by: user
  > Criterion for compatible execution paths: the one you measured with, minimum dot product at least 0.99999 and largest component difference at most 0.001. Check it at the switch, on the machine itself: when only the backend changed, embed a small sample of stored inputs with the new backend, including the longest one, and compare with the stored vectors. If it passes, keep the index. If it fails, or nothing can be compared, use a separate identity and rebuild, as today. No list of approved models or GPUs.
  >
  > If this needs more than a small change in the activation code, keep separate indexes, report the scenario as not met, and go on. It must not hold up the other tasks.

- Replaced: 2026-12-30
- Decision: operator
- Decided by: operator
  > DEV-11 dot >= 0.999 only, no component cutoff production and tests/live.rs, near-boundary tests above/below, tasks.md DEV-11 and backend paragraph docs/reference/embeddings.md; retain prior ruling deviations-archive.md mark replaced 2026-12-30 decision operator not owner. Record rationale: stock llama.cpp 1.2.0 EmbeddingGemma 2 1762 private-store texts minima Q8_0 AMD integrated vs CPU 0.999375, NVIDIA vs CPU 0.999637, AMD vs NVIDIA 0.999628, BF16 vs Q8_0 same NVIDIA 0.999621, BF16 NVIDIA vs Q8_0 CPU 0.999067. 260 short texts four platforms incl Jetson/Mac CPU/GPU 0.99978–0.99988. None real reached 0.99999 between devices; 0.9995 excludes two AMD/CPU even though 20 longest >=0.99975 (comparison samples three longest). Search overlap top-10 >=159 of 160 over 16 questions; 1479–1491 of 1500 over 150 others. Digest always separates files; preserve different_gguf_digest_rebuilds_without_device_comparison. Never change checkpoint-verification.md.

- D1 release evidence: Qwen3 0.6B retained the index in both directions (activation dot 0.99945245 CPU to Vulkan and 0.99949538 back) even though a full fresh comparison over all 265 chunks measured an individual minimum of 0.99888744. Qwen3 4B rebuilt in both directions in the reviewed baseline; with context reuse the CPU-to-Vulkan switch rebuilt (0.99811894) and the Vulkan child exited unsuccessfully before the reverse switch. The 0.999 gate still applies at activation; the full-index result only describes this fixture and is no longer an acceptance assertion under DEV-21. See [D1 verification](llama-verification.md).

## DEV-12: Bound the GGUF live queue and measure outside the default query budget
- Ref: Task 5.2; Interactive demand during reindex.
- Planned: Exercise the normal reindex workload and interactive recall on every checkpoint.
- Implemented: Use 12 records, `batch_size=1` and a 50 s semantic budget for the GGUF hardware fixture only. Report warm CPU latency against the ordinary 3 s budget; do not count it as a pass at that budget.
- Why: With the default batch ceiling, the original 68-record GGUF CPU exercise still had 52 pending at 180 s. Uncached single CPU queries averaged about 7.5 s with two threads. Production defaults, query handling and queue scheduling are unchanged.
- Decision: arbiter
- Status: accepted
- Decided by: arbiter
  > (Accept extended-budget evidence only) The reduced GGUF fixture demonstrates interactive overlap, but warm CPU inference took 7,484 ms against the default 3,000 ms budget. Record that budget miss explicitly; do not claim a default-budget pass or mark task 5.2 complete.

## DEV-13: FastEmbed's Metal feature also selects its vision dependencies
- Ref: design.md, Model and device choices; task 5.2 Metal follow-up
- Planned: Enable text inference and the selected accelerator without image support or ONNX.
- Implemented: memi `metal` forwards to FastEmbed 8.1.2's `metal`, which also pulls in `qwen3-vl` and `image`; memi still exposes only text inference. There is no ONNX in any graph, and default, CPU FastEmbed and CUDA do not enable vision.
- Why: FastEmbed gates Qwen3's Metal kernels on its `metal` feature and offers no narrower feature for them. Direct Candle Metal support alone reproduced a missing-kernel error. CUDA has no analogous FastEmbed gate and remains unchanged.
- Decision: arbiter
- Status: accepted
- Decided by: arbiter
  > (accept) Retain `fastembed/metal` at `Cargo.toml:44` and accept its unavoidable Metal-only vision dependencies, as explicitly authorized by the user. Keep inference text-only, default and CPU dependency graphs unchanged, and ONNX excluded from every configuration.

## DEV-14: Rebuild unverifiable HTTP indexes from 0.3.0
- Ref: design.md, One semantic space; task 5.1
- Planned: Preserve an unchanged legacy HTTP index where its identity is provably equivalent.
- Implemented: A migrated 0.3.0 index stays on disk until the configured endpoint passes a probe, then the live records are re-embedded. The migration guide and Unreleased changelog say so explicitly.
- Why: The released fingerprint omits the HTTP endpoint and chunk size, including for a preset paired with a custom alias. Matching model, dimensions and templates alone cannot prove compatibility.
- Decision: user
- Status: accepted
- Decided by: user
  > Re-embedding explicitly permitted if impossible to prove compatibility, documented.

## DEV-15: Qwen3 4B GGUF Apple CPU exception
- Ref: `tasks.md`, task 5.2; `design.md`, Prototype acceptance and follow-ups.
- Planned: Run the full Qwen3 4B GGUF live case on Apple Silicon CPU and Metal.
- Implemented: Verified Metal inference without fallback in a standalone check. Qwen3 4B GGUF was not run on Apple CPU, so the full live case and CPU/Metal index reuse were not verified for this checkpoint. Intel Macs and Linux ARM were also untested.
- Why: An Apple CPU run would not change the search recommendation: warm recall already averaged about 7.4 s on the faster Linux CPU against the 3 s default budget.
- Decision: arbiter
- Status: resolved

## DEV-16: Remove the explicit GPU device preference
- Ref: `design.md`, Model and device choices; `specs/embedding-pipeline/spec.md`, Device selection is observable and recoverable; tasks 2.3 and 5.2.
- Planned: Accept `auto`, `cpu` and `gpu`, with visible fallback for an unmet explicit GPU request or a recoverable accelerator failure.
- User decision: Only auto default and cpu valid; gpu rejected same as unknown, error names auto and cpu, no alias. Keep actual device gpu backend cuda/metal in status and UI. auto in accelerator builds must warn and show fallback reason for missing accelerator or failure incl formerly silent cases; normal CPU-only auto silent. cpu bypasses accelerator.
- Implemented: Use `auto` to verify accelerator execution in the live harness and retain `gpu` only as an actual execution device or rejected input. Preserve historical checkpoint measurements.
- Why: Automatic selection already prefers the supported accelerator; the explicit preference did not require GPU execution.
- Decision: user
- Decided by: user
- Status: resolved

## DEV-17: Reuse the base Lua reference and saved-program interface
- Ref: `design.md`, Where it fits; task 3.4.
- Planned: Preserve the Lua integration tests and CLI reference alongside the embedded provider.
- Implemented: Use the base's self-describing view definitions and `saved.add` in the socket integration tests. Keep Lua examples in `docs/reference/lua.md` and link to provider degradation there rather than duplicating the Lua reference in CLI docs.
- Why: This preserves the tested behavior without bringing back the retired publishing API or its examples.
- Decision: user
- Status: resolved
- Decided by: user
  > User explicitly requires new Lua names and wording everywhere, memi saved, memory_saved, version, lua, dry_run, max_answer_bytes, self-describing files instead of retired API, Lua docs in docs/reference/lua.md.

## DEV-19: Gate embedding tests that require test hooks
- Ref: `tasks.md`, tasks 2.3 and 3.1–3.4; `tests/embedding.rs`, local fixtures.
- Planned: Exercise fault injection, a controlled clock, and batch instrumentation with synthetic inputs.
- Implemented: Compile the hook-dependent cases only with `test-hooks`; keep CPU and HTTP cases that need no hooks in release-feature test runs. All gated cases still run in the full hook-enabled Cargo suite.
- Why: The CPU Nix build and check phases intentionally enable only `fastembed`. Without this gate, tests wait for clocks, faults, and traces that the release binary does not implement.
- Decision: user
- Status: resolved
- Decided by: user
  > Verify only genuinely injected hook tests are gated.

## DEV-20: Pin llama-cpp-2 at the package gate
- Ref: Part 1 package gate; `tasks.md`, tasks 1.1 and 5.2.
- Planned: Prove source-only CPU and Vulkan builds before switching the engine.
- User decision: Use only `llama-cpp-2 = { git = "https://github.com/dialai-ca/llama-cpp-rs", rev = "6edb00fcd64aae49e81687e9f1b3e8634a403e38", version = "0.1.161", optional = true, default-features = false }`. Do not build either rejected engine again.
- Why: `llama-cpp-sys-4` missed the Linux Vulkan toolchain, linked without `ggml_backend_vk_reg`, and defaulted to downloading Shaderc and sources. The `0.35.0` split bindings family was rejected over CPU flag/toolchain handling and dependency maintenance breadth. The selected bindings have broader maintenance and adoption; their safe APIs still require correct model, context and backend lifetimes.
- Publishing: Default source Cargo builds fetch the pin even though they do not compile the engine. The default unpacked crate builds; its `llama` variant resolves registry `0.1.161`, which lacks EmbeddingGemma 2 support and has two incompatible device API signatures. No registry adaptation was made. Remove the git pin when `0.1.162` is published with support; see [D1 build evidence](llama-verification.md#build-and-packaging).
- Decision: user
- Decided by: user
- Status: resolved

## DEV-21: GGUF replacement verification is incomplete
- Ref: `tasks.md`, tasks 1.1, 2.1–3.4 and 5.2.
- Planned: Recheck device selection, cache, lifecycle, retrieval and transfer against the replacement local engine.
- Implemented: Ported offline and live checks. [D1 evidence](llama-verification.md) covers CPU and RTX 3090 Vulkan, the BF16-to-Q8_0 digest rebuild and release reruns.
- Why: Both Qwen fresh comparisons fell below 0.999. BF16 failed baseline teardown but passed one optimized rerun. Apple Silicon, AMD and Jetson remain unverified.
- Decision: arbiter
- Status: accepted
- Decided by: arbiter
  > RULING DEV-21: (Accept recorded failures) Accept the precise D1 evidence without claiming failed or unverified cases passed. Record the requested release baseline and BF16 rerun, retain any persistent limitation without remediation, treat full Qwen comparisons as diagnostic, preserve the 0.999 activation sample gate, and leave AMD, Jetson and Apple verification to the operator.

## DEV-22: Replace FastEmbed-only test inputs with GGUF fixtures
- Ref: `tasks.md`, tasks 2.1, 2.2, 2.4 and 5.2.
- Planned: Exercise a Qwen safetensors checkpoint and explicit GGUF with a separate tokenizer, and acquire the live checkpoint through the server.
- Implemented: Offline cases check nested GGUFs, pooling, native WordPiece and EOS, and sanitized accelerator errors. The provider-only fixture disables GPU discovery. Live tests use staged revision-pinned GGUFs.
- Why: The replacement engine does not support safetensors or separate tokenizers. Staging keeps device comparisons on identical bytes.
- Decision: arbiter
- Status: accepted
- Decided by: arbiter
  > RULING DEV-22: (Accept replacement fixtures) Accept the GGUF fixtures and revision-pinned staged live artifacts for D1 verification. Existing fake-Hub tests cover server acquisition, interrupted downloads, recovery and cache-only restart (`tests/embedding.rs:1270`, `tests/embedding.rs:1337`), so additional acquisition coverage is unnecessary.

## DEV-24: Optimized Qwen3 4B live run stopped at Vulkan process exit
- Ref: `tasks.md`, tasks 2.3 and 5.2; D1 RTX 3090 release rerun.
- Planned: Exercise the full CPU/Vulkan lifecycle and both backend switches on the optimized build.
- Implemented: Both optimized runs passed CPU indexing and recall, rebuilt on CPU to Vulkan at 0.99811894, found the recall targets, reported `unloaded`, and dropped VRAM from 2,486 to 63 MiB. Both children exited unsuccessfully. The optimized unchanged Vulkan restart, reverse switch and failed replacement remain unverified.
- Why: The reviewer reproduced the exit assertion failure after the first Vulkan pass. Cause unknown; assertion retained. See [D1 verification](llama-verification.md).
- Decision: user
- Status: accepted
- Decided by: user
  > Operator accepts precise hardware failures, BF16 if persists just record; full comparison diagnostic only.

## DEV-23: Restore the scratch package archive from its unpacked contents
- Ref: D1 scratch cleanup instruction.
- Planned: Remove unused target directories while retaining the original `.crate` archive and logs.
- Implemented: Restored `packaging.bVyHBK/memi-0.5.0.crate` from the exact unpacked archive contents and checked it against that directory. The packaging logs and retained binaries were not changed.
- Why: The original archive was inside the removed packaging target. The restored archive preserves its entries, not the original compressed byte stream.
- Decision: reviewer
- Status: accepted
- Decided by: reviewer
