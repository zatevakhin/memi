# D1 verification: in-process GGUF embeddings

This is the llama.cpp replacement evidence. [Checkpoint verification](checkpoint-verification.md) is the historical FastEmbed/Candle evidence, not evidence for the replacement. D1 pins `llama-cpp-2` at `6edb00fcd64aae49e81687e9f1b3e8634a403e38` and its `llama.cpp` submodule at `1579b02545274244eb159d204218d8dfab37baf0`.

## Build and packaging

- Exact Rust 1.89.0: default and `llama` passed in the preceding runs; `cargo build --locked --features lua,vulkan` passed in this run. The failed combined configure found the Vulkan library and headers but not `glslc`: Nixpkgs splits `shaderc` into multiple outputs. The local development shell now puts the `bin` output on `PATH`. No package feature, profile or default changes were needed for this fix.
- Plain `cargo build` from a clean D1 checkout at `eceb550`, with an empty `CARGO_HOME`, succeeded using Git 2.56.1, Cargo's normal Git transport and no source overrides. It fetched the public fork and recursive submodules; `Cargo.lock` stayed unchanged. `cargo tree --locked -e normal,build` included no llama.cpp, FastEmbed or Candle. A default **source** build still needs access to the pinned Git sources on its first fetch, not the native embedding toolchain. This exercises the Git resolution used by the source Cargo CI job; it is not a run of hosted CI. The earlier Docker source build also fetched the fork and submodule successfully.
- Prior packaging checks: the packaging script, default build from the unpacked crate, default Nix package and native amd64 Docker recipe passed. The unpacked archive rewrites the manifest dependency to crates.io `llama-cpp-2 0.1.161`: its `list_llama_ggml_backend_devices()` takes no backend and `.with_devices(&[...])` takes no backend either. Both calls fail to compile with the `llama` feature. That release also lacks the EmbeddingGemma 2 support in the pin. No API adaptation, upstream switch, or release was made. Default CI's slim-container crate build is a different path from the Git source build; it does not compile the optional engine. No hosted CI or new ARM64 package run is claimed.
- Clean reviewed rerun: `nix develop -c bash scripts/package-crate.sh` passed on detached `4d1170bb3e2320cf2c87b647a656c37abb63f64b`, including default compilation of the unpacked crate. The new archive is 637,223 bytes. `cargo check --features llama` on that archive still failed with two E0061 errors from the crates.io 0.1.161 signatures above. The source pin and packaging configuration are unchanged. Logs: `/tmp/memi-llama/delta.3966e0/{clean-package,registry-llama}.log`. The reviewer repeated packaging on a clean detached clone of `84b80a5386256020c2ff877762279ae5097497ee`: the script and unpacked default build passed. Archive (638,229 bytes) and log: `/tmp/memi-llama/review.WLK0Hu/{memi-0.5.0.crate,package.log}`. This does not verify the optional registry engine.
- Stripped Linux x86_64 release executable sizes (UI included, no weights): default **31,505,624 bytes**, `llama` **37,941,168 bytes**, `vulkan` **75,554,992 bytes**. Built with `cargo build --locked --release --bin memi`, a separate target directory per feature set, `CARGO_PROFILE_RELEASE_STRIP=symbols` and `RUSTFLAGS='-C target-cpu=x86-64-v3'`. These sizes exclude the dynamic Vulkan loader and driver.
- Gate logs: `dialai/{build-cpu-plain,build-cpu-v3,build-vulkan,run-cpu-plain,run-cpu-v3,run-vulkan}.log`, `d1-checked-msrv-combined.log`, `d1-release-sizes.log`, `plain.KrzmsA/{plain,default-tree}.log` and `packaging.bVyHBK/{package,check-crate-default,check-crate-llama,nix-d1-build-fixed,docker}.log` under `/tmp/memi-llama/`.

## Tested artifacts

| Repository | File | Revision | Bytes | SHA-256 |
| --- | --- | --- | ---: | --- |
| `CompendiumLabs/bge-small-en-v1.5-gguf` | `bge-small-en-v1.5-f16.gguf` | `d32f8c040ea3b516330eeb75b72bcc2d3a780ab7` | 67,308,128 | `f0b2fef971e8366438bfd2d9aefea1b0115919389448806d290237f638bae999` |
| `ggml-org/embeddinggemma-2-GGUF` | `embeddinggemma-2-BF16.gguf` | `6ea3e3a309d12a4779cfda98b8c19800d2d5da71` | 557,950,176 | `68bae29d62fb8c7d23e98d21fd4662753ddd636e6b62b8a70dfe059a9844f216` |
| `ggml-org/embeddinggemma-2-GGUF` | `embeddinggemma-2-Q8_0.gguf` (default) | `6ea3e3a309d12a4779cfda98b8c19800d2d5da71` | 309,855,456 | `2188ac1deca4b77dffefd603c2776a9d76d9d74ec01841392982ebb840b09135` |
| `Qwen/Qwen3-Embedding-0.6B-GGUF` | `Qwen3-Embedding-0.6B-Q8_0.gguf` | `370f27d7550e0def9b39c1f16d3fbaa13aa67728` | 639,150,592 | `06507c7b42688469c4e7298b0a1e16deff06caf291cf0a5b278c308249c3e439` |
| `Qwen/Qwen3-Embedding-4B-GGUF` | `Qwen3-Embedding-4B-Q4_K_M.gguf` | `f4602530db1d980e16da9d7d3a70294cf5c190be` | 2,496,703,776 | `2b0cf8f17b4c723c27303015383c27ec4bf2d8314bb677d05e920dd70bb0f16b` |

## Historical debug runs: Ryzen 9 7950X and GeForce RTX 3090

The following debug measurements predate the release rerun and context reuse. Linux x86_64, NVIDIA driver 620.85.02, two CPU threads, 64-token cap, 260 records, 8 s idle timeout and offline staged weights. CPU uses `device=cpu`; the Vulkan binary used `device=auto` and reported `device=gpu`, `backend=vulkan` with real per-PID GPU allocations and no fallback. Each server was isolated and unloaded/stopped before the next model. Initial cold time is server launch to ready, including asset verification and probe, not just weight loading. Warm time is the mean of four uncached semantic commands. Rate is observed records indexed per second between the logged counters. RAM is Linux process RSS (peak, warm and idle); VRAM is per-process `nvidia-smi`, sampled, not total card usage. The 4B case uses `batch_size=1` and a 50 s semantic budget, not the defaults.

| Checkpoint and backend | Cold ms | Warm ms | Records/s | Peak / warm / idle RAM KiB | Peak / warm / idle VRAM MiB |
| --- | ---: | ---: | ---: | --- | --- |
| BGE F16 CPU | 1,480 | 40 | 83.18 | 164180 / 168560 / 102372 | 0 / 0 / 0 |
| BGE F16 Vulkan | 1,988 | 35 | 144.85 | 366292 / 367136 / 343848 | 59 / 54 / 13 |
| Gemma BF16 CPU | 11,946 | 111 | 11.13 | 924880 / 929552 / 400096 | 0 / 0 / 0 |
| Gemma BF16 Vulkan | 26,697 | 61 | 14.92 | 1033800 / 983980 / 752432 | 1558 / 334 / 1297 |
| Gemma Q8_0 (default) CPU | 6,883 | 66 | 21.19 | 632396 / 636540 / 349364 | 0 / 0 / 0 |
| Gemma Q8_0 (default) Vulkan | 17,075 | 50 | 22.65 | 928776 / 862552 / 738176 | 289 / 217 / 77 |
| Qwen3 0.6B CPU | 12,679 | 161 | 12.45 | 925184 / 929832 / 305536 | 0 / 0 / 0 |
| Qwen3 0.6B Vulkan | 13,840 | 61 | 47.19 | 923056 / 631692 / 474604 | 731 / 660 / 63 |
| Qwen3 4B CPU | 49,407 | 836 | 1.76 | 4401972 / 4367336 / 222300 | 0 / 0 / 0 |
| Qwen3 4B Vulkan | 51,277 | 61 | 24.85 | 2736008 / 801632 / 494016 | 2520 / 2438 / 145 |

The OS counters come from different reads; on Linux `VmHWM` can read slightly lower than the separately sampled warm `VmRSS`. All ten measured paths returned 3/3 paraphrases and the tail at top five. The active paraphrase and active tail reached rank 1 with work pending on all ten. The detected tail was chunk 4 for Qwen3 4B and chunk 5 for the other four checkpoints on both backends. The warm queries use different wording from the active probes and are uncached. Failed too-short-context replacements kept the old index in runs that reached that phase.

| Checkpoint | Fresh CPU/Vulkan min dot | Largest component delta | Switch-time sample result | Live verdict |
| --- | ---: | ---: | --- | --- |
| BGE F16 | 0.99999693 | 0.00053787 | Reuse both directions | Passed on retry |
| Gemma BF16 | 0.99998934 | 0.00054739 | Reuse both directions in the first run | Failed memory-release check; retry also hit child exit timeout |
| Gemma Q8_0 (default) | 0.99980827 | 0.00224886 | Reuse both directions | Passed |
| Qwen3 0.6B | 0.99888744 | 0.00859244 | Reuse both directions | Failed full fresh-index comparison |
| Qwen3 4B | 0.99773363 | 0.01017072 | Rebuild both directions | Failed full fresh-index comparison |

Exact full rankings differed on all five; the recall targets still matched. Both Qwen3 fresh comparisons are **below 0.999**, including 0.6B even though its small activation sample passes. The switch-time guard tests selected vectors, not every stored vector. Neither threshold nor assertion was relaxed. The unchanged Vulkan restart was checked independently of manual reindex. The BF16-to-Q8_0 run rebuilt on the same CPU backend from a new GGUF digest and logged no backend comparison.

Gemma BF16's Vulkan switch pass went from 332 to 71 MiB at idle, but the explicit indexing pass reproduced 334 to 1,297 MiB in both runs even though `model_state` changed to `unloaded` at about 8 s. The first run stopped; the second got `child did not exit` after the test's 2 s wait. This is not a GPU idle-release pass. `Engine::unload_idle` drops the loaded model before posting `unloaded`; the pre-existing vocab-only handle does not own model weights. The pinned Vulkan code caches a logical device at process scope, and `llama_backend_free` does not destroy it. This accounts for a possible residual baseline but does not establish the cause of the increase or slow exit. No driver-lifetime override, custom C++, or longer exit allowance was applied.

The default Q8_0 live case omits both `model` and `file` from config, with only the expected artifact staged. It used the real RTX 3090, passed the full run including a fresh GPU reindex, switched back to CPU without rebuilding, and stopped cleanly. The two Vulkan passes released 217 to 73 MiB and 217 to 77 MiB at idle. The BF16 failure did not reproduce on the default weights; that is not a BF16 fix.

The separate native package gate for Gemma Q8_0 confirmed 25/25 layers offloaded to the RTX 3090 and a Vulkan compute buffer, with 768 finite nonzero components. Single warmed query: 190.613 ms on plain CPU, 41.852 ms on x86-64-v3 CPU, 4.228 ms on Vulkan. These are native gate timings, not memi request timings or recall measurements.

Evidence: `d1-live-{bge,retry-bge,gemma,retry-gemma,default-q8,qwen,gguf}.log` and `dialai/run-*.log` under `/tmp/memi-llama/`.

## RTX 3090 release baseline and profile

The baseline used the clean, detached review commit `4d1170bb3e2320cf2c87b647a656c37abb63f64b`. Both server binaries and the harness were built with `--release` and `-C target-cpu=x86-64-v3`. All five pinned artifacts were checked against the digests above and run serially: 260 records, 2 CPU threads, 64 tokens, 8 s idle, no fallbacks. The Vulkan device log identified the RTX 3090, and per-PID allocations confirmed the physical backend. Rates are from the fresh runs (GPU: unchanged restart followed by explicit reindex).

| Checkpoint | CPU cold / warm ms | Vulkan cold / warm ms | CPU / Vulkan records/s | Fresh min dot | Reviewed harness outcome |
| --- | ---: | ---: | ---: | ---: | --- |
| BGE F16 | 112 / 20 | 702 / 20 | 189.49 / 196.76 | 0.99999693 | Passed |
| Gemma BF16 | 985 / 58 | 9,636 / 30 | 23.91 / 25.58 | 0.99998934 | VRAM increased 334 to 1,297 MiB after unload; child exited unsuccessfully |
| Gemma Q8_0 | 843 / 53 | 10,876 / 37 | 26.35 / 21.89 | 0.99980827 | Passed |
| Qwen3 0.6B | 864 / 138 | 2,317 / 45 | 13.75 / 47.53 | 0.99888744 | Failed the old full-index assertion; activation kept the index |
| Qwen3 4B | 3,492 / 851 | 3,990 / 50 | 1.76 / 23.63 | 0.99773363 | Failed the old full-index assertion; activation rebuilt both ways |

The Vulkan rates were below the historical CUDA targets of 403 records/s for BGE, 65 for Gemma 2 (68 records), and 287 for Qwen3 0.6B. The old CUDA measurements used a different runtime and counting interval. Temporary instrumentation in the detached scratch clone measured tokenization, context creation and destruction, compute (including pooled vector copies), and duplicate checking and saving. The first two observations of each stage are omitted from this steady-state table; first-use Vulkan compute and the active queries and tail split are included in the live workload, not this table.

| Vulkan, batch of 8 | Tokenize ms | Context create / drop ms | Compute ms | Worker batch ms | Duplicate check / save ms |
| --- | ---: | ---: | ---: | ---: | ---: |
| BGE F16 | 0.04 | 5.55 / 1.84 | 4.17 | 12.32 | 3.12 / 2.77 |
| Gemma BF16 | 0.30 | 13.86 / 5.72 | 24.16 | 46.41 | 5.65 / 3.52 |
| Qwen3 0.6B | 0.20 | 11.39 / 3.80 | 18.37 | 34.89 | 7.21 / 3.36 |

Context turnover accounted for 33–41% of steady-state worker batch plus duplicate check/save time, although first-use costs reduced its share over the whole run. The first Vulkan probe's compute took 153 ms, 6,201 ms and 450 ms respectively, before the first full batch. Native compute and duplicate checking/saving remain real costs after context reuse; the harness also includes active queries and the explicit tail split. D1 now keeps one single-sequence and one many-sequence context on the resident inference thread, clears all prior sequence positions, and replaces a context only when its power-of-two capacity is exceeded. The existing serial admission, cancellation, fallback and idle state machinery still owns each request and drops both contexts on unload. A synthetic CPU case checks exact vectors from 13 differently sized texts indexed with batch sizes 1 and 4, and bounds the context allocations.

Raw logs: `/tmp/memi-llama/delta.3966e0/baseline-{build,live,bge,gemma,gemma_q8,qwen,gguf}.log`, `profile-{bge,gemma,qwen}.log`, and `context-{red,green}.log` in the same directory.

## RTX 3090 release rerun with resident contexts

| Checkpoint | CPU cold / warm ms | Vulkan cold / warm ms | CPU / Vulkan records/s | Vulkan peak / warm / idle MiB | Live verdict |
| --- | ---: | ---: | ---: | --- | --- |
| BGE F16 | 111 / 20 | 639 / 10 | 201.09 / 261.52 | 65 / 65 / 13 | Pass |
| Gemma BF16 | 1,025 / 55 | 9,848 / 17 | 23.97 / 28.60 | 433 / 433 / 73 | Pass on optimized rerun |
| Gemma Q8_0 | 864 / 50 | 12,654 / 20 | 26.62 / 27.44 | 317 / 317 / 73 | Pass |
| Qwen3 0.6B | 946 / 138 | 2,222 / 20 | 13.85 / 64.21 | 779 / 779 / 57 | Pass; full-index dot is diagnostic |
| Qwen3 4B | 3,606 / 820 | 5,675 / 30 | 1.82 / 52.80 | 2,490 / 2,486 / 63 | Failed at Vulkan child exit after unload |

The 4B Vulkan row is the fresh rebuild on the first switch; it did not reach the unchanged Vulkan restart or the reverse switch. Every measured CPU and Vulkan run returned all four warm targets at five and both active targets at rank 1 with work pending. Warm Vulkan recall was faster than the corresponding baseline, and the fresh CPU warm means were unchanged or faster. BGE, Gemma BF16 and Qwen3 0.6B Vulkan throughput increased but did not reach the historical targets. Raw logs: `/tmp/memi-llama/delta.3966e0/final-{live,bge,gemma,gemma_q8,qwen,gguf}.log`.

| Checkpoint | Activation CPU to Vulkan / reverse | Fresh min dot (265 chunks) |
| --- | --- | ---: |
| BGE F16 | 0.99999857 keep / 0.99999834 keep | 0.99999693 |
| Gemma BF16 | 0.99999182 keep / 0.99999409 keep | 0.99998934 |
| Gemma Q8_0 | 0.99987619 keep / 0.99985340 keep | 0.99980827 |
| Qwen3 0.6B | 0.99945245 keep / 0.99949538 keep | 0.99888744 |
| Qwen3 4B | 0.99811894 rebuild / not reached | 0.99773363 |

The activation test checks the actual sample against 0.999 and verifies the retained rows and generation or the committed rebuild. Exact full rankings differed on all five; full fresh-index results do not drive reuse. The 0.6B minimum below 0.999 is a real individual difference despite the activation pass. The 4B baseline rebuilt in both directions. The BF16-to-Q8_0 digest change rebuilt without a backend sample on the optimized rerun.

BF16's release baseline and profiled run both failed teardown. The optimized BF16 rerun released 372 to 71 MiB on the switch pass and 433 to 73 MiB on the fresh pass, and both children exited successfully. This confirms one passing BF16 rerun, not a general NVIDIA teardown fix. Qwen3 4B reached `unloaded` at 8.05 s and released VRAM, but `server.stop().success()` failed on the process exit status. The cause was not established and the remaining 4B phases are unverified on this tree.

The reviewer reproduced the optimized 4B failure using `delta.3966e0/final-{cpu,vulkan,live-harness}`. CPU and RTX 3090 Vulkan warm means were 808 and 25 ms; fresh rates were 1.86 and 59.11 records/s. CPU to Vulkan rebuilt at 0.99811894; the diagnostic minimum was 0.99773363. Both active targets ranked first and all four warm targets were in the top five. After 8,049 ms idle, VRAM fell from 2,486 to 63 MiB, but the same exit assertion failed. The unchanged Vulkan restart, reverse switch and failed replacement were again not reached. Log: `/tmp/memi-llama/review.WLK0Hu/4b.log`.

## Operator measurements on `7715727`

On the RTX 3090, the retained `final-vulkan` build with default settings indexed 260 short texts at **395–426 records/s** once warm. Memi using stock `llama-server` 1.2.0 over HTTP on the same card reached **339–385 records/s**. Embedded CPU with two threads reached **21–26 records/s**. The roughly **27 records/s** reported in the earlier default-model live run includes mostly first-use shader compilation; it is not warm throughput.

With a cold driver cache, the first two embedded Vulkan starts each took **11 s** to reach ready, and the third and subsequent starts took **1 s**. Stock llama.cpp's first two starts took **5.9 s** and **5.8 s**. The first search after idle unload took **1 s**. These are operator measurements from before the shutdown change; no throughput tuning was done in this follow-up.

## Historical GPU-only shutdown follow-up

This was the first mitigation. It does not explain or fix the CPU shutdown race; see the native shutdown follow-up below for the superseding behavior and verification.

The operator reported five post-`main` NVIDIA crashes with EmbeddingGemma 2 BF16 or Qwen3 4B on Vulkan: `libEGL_nvidia` exit handlers raced a `libnvidia-glvkspirv` compiler thread. Before running the fix, the unchanged release harness with the retained `7715727` binaries reproduced the Qwen3 4B failure after the unchanged Vulkan restart and fresh reindex. It reached `unloaded` (2,486 to 63 MiB), then failed the child exit-status assertion. `coredumpctl` showed `final-vulkan` PID 1417246, `SIGSEGV`, at 2026-12-30 04:02:35 WET. The retained BF16 run passed on that attempt. See `red-live-{gguf,gemma}.log` under `/tmp/memi-llama/shutdown.4UGXyt/`.

Fresh locked release builds (`llama` CPU control, `vulkan` accelerator) and the unchanged release `tests/live.rs` harness used `-C target-cpu=x86-64-v3`, staged offline weights, temporary homes, 260 records, two CPU threads, a 64-token cap, and an 8 s idle timeout. Each case unloaded and stopped its model before the next. The six cases ran serially on an RTX 3090 (NVIDIA 620.85.02, NVIDIA Vulkan ICD), with per-process allocations on GPU and zero on CPU. No GPU pass fell back to CPU. Qwen3 4B retained the fixture's `batch_size=1` and 50 s semantic budget.

| Consecutive round | Qwen3 4B full case | EmbeddingGemma 2 BF16 full case |
| --- | --- | --- |
| 1 | Pass (383.85 s) | Pass (109.67 s) |
| 2 | Pass (370.73 s) | Pass (117.65 s) |
| 3 | Pass (369.14 s) | Pass (110.12 s) |

In every round both models reused the index on the unchanged Vulkan restart before the explicit fresh reindex. Qwen3 4B rebuilt on both CPU/Vulkan switches (minimum dot 0.99811894 each way), and BF16 kept its vectors on both switches (0.99999182 to Vulkan, 0.99999409 back to CPU). Every Vulkan child unloaded and exited 0: Qwen3 4B dropped from 2,486 to 63 MiB on both passes; BF16 dropped from 372 to 71 MiB on the switch and 433 to 73 MiB on the fresh pass. The original recall, failed-replacement preservation and restoration checks passed; the BF16-to-Q8_0 digest switch rebuilt without a backend comparison.

Core-dump window: `2026-12-30T04:09:15+00:00` through `2026-12-30T04:33:42+00:00`. `core_pattern` used `systemd-coredump`, the core limit was unlimited, and the known baseline SIGSEGV was visible before and after the matrix. `coredumpctl list --since` for `memi` found four entries for a different executable outside this matrix. Filtering by each fresh `COREDUMP_EXE` (`bin/cpu/memi` and `bin/vulkan/memi`) returned `No coredumps found.` for both. Logs and binary digests: `/tmp/memi-llama/shutdown.4UGXyt/{live-round,live-*,core-*,program-digests}.log`.

## Native shutdown and GGUF idle reload follow-up

The operator also reproduced crashes on CPU. `shutdown_background` deliberately does not join `spawn_blocking` and the dedicated native embedding thread can outlive the Rust tasks waiting for it. Ordinary process teardown can then free state still used by llama.cpp or its drivers. The CLI server now skips process-exit handlers after its existing cleanup and error reporting if any llama.cpp call has started, including GGUF metadata parsing and early Metal registration. This applies to every backend and to server errors or listener failure, keeps the original exit code, and does not change library callers or non-native commands. A single atomic gate prevents first native entry after a decision to exit normally.

The CPU child regression holds in the native full-model progress callback. Before the fix it reached `stopped` and then ran a test exit handler (code 99). With the fix the same child exits 0 and removes its socket with the native callback still blocked. The existing stop-during-inference test also passed. The idle regression failed before the metadata cache (two reads instead of one), then passed with the vocabulary handle and digest reused. Replacing the GGUF inode while preserving size and mtime triggers preparation; a failed replacement leaves the index intact and a restarted server reads the restored GGUF afresh.

The live harness treats Jetson's `[N/A], [N/A]` compute-process output as unknown. Only a healthy CPU indexing deadline is optional when GPU passes are configured. Its partial database is replaced with the pre-pass snapshot after the daemon exits. GPU passes must still complete without fallback, and comparisons use only completed indexes. These Jetson paths are covered by offline tests; no Jetson hardware was used in this round.

### First search after idle, default Q8_0

Five distinct semantic queries per backend, one embedded record, and a fresh `unloaded` observation before every query. Both old and new builds used two CPU threads, 64 input tokens, a 2 s idle timeout and offline weights. Times are end-to-end CLI wall time including reload, in milliseconds. Vulkan selected the RTX 3090 with no CPU fallback. These are local observations, not a throughput-tuning claim.

| Backend | Prior release, five samples (median) | New release, five samples (median) |
| --- | --- | --- |
| CPU | 1151.3, 1044.0, 918.5, 785.8, 943.9 (943.9) | 463.6, 346.1, 326.5, 320.5, 319.3 (326.5) |
| RTX 3090 Vulkan | 895.7, 792.5, 798.1, 836.5, 1168.9 (836.5) | 494.0, 487.3, 419.6, 422.5, 534.0 (487.3) |

Logs and reproduction script: `/tmp/memi-llama/exit-cache.RXzOpL/{before-*,after-*,q8-proof.py}`. The prior release programs are under `/tmp/memi-llama/shutdown.4UGXyt/bin`.

### Release stop stress, default Q8_0

The fresh locked `llama` CPU and `vulkan` binaries were built with `-C target-cpu=x86-64-v3`, no test hooks, and run in isolated homes with staged weights. The 260-record workload used two threads and a 64-token cap. Every load stop followed a native log from the full model load (20 staggered offsets after native metadata output and 20 after tensor loading began), before context creation. Every indexing stop observed completed records and a live backlog on the intended backend. The test sent SIGTERM, waited for real exit code 0, and checked that the daemon logged `stopped` and removed the control socket.

| Program | Stops during loading | Stops during indexing | Signal to exit |
| --- | ---: | ---: | ---: |
| CPU | 40/40 | 20/20 | 15.4-163.7 ms |
| RTX 3090 Vulkan | 40/40 | 20/20 | 31.4-214.1 ms |

All 120 stops passed. Raw logs include the observed indexing coverage, load marker, offset and process ID per run: `/tmp/memi-llama/exit-cache.RXzOpL/stress-*.log`.

### Full release Qwen3 4B and BF16 cases

The release harness ran serially on an RTX 3090 (NVIDIA 620.85.02, NVIDIA Vulkan ICD), with one model at a time, 260 records, two CPU threads, 64 input tokens and an 8 s idle timeout. Qwen3 4B kept the existing `batch_size=1` and 50 s semantic budget. Real Vulkan was selected without fallback and showed per-process GPU allocations; CPU reported none.

| Full case | Result | Switch-time vectors | VRAM after unload, switch / fresh |
| --- | --- | --- | --- |
| Qwen3 Embedding 4B Q4_K_M | Pass (390.08 s) | Rebuilt both ways (minimum dot 0.99811894) | 2,486 to 63 MiB / 2,486 to 63 MiB |
| EmbeddingGemma 2 BF16, run 1 | Pass (121.29 s) | Retained both ways (0.99999182 to Vulkan; 0.99999409 back to CPU) | 372 to 71 MiB / 433 to 73 MiB |
| EmbeddingGemma 2 BF16, run 2 | Pass (124.49 s) | Same | 372 to 71 MiB / 433 to 73 MiB |
| EmbeddingGemma 2 BF16, run 3 | Pass (123.82 s) | Same | 372 to 71 MiB / 433 to 73 MiB |

Every unchanged Vulkan restart preserved the existing vectors before a fresh GPU reindex. The reverse CPU switch, active and warm recall, idle unload, child exit, and failed-replacement preservation and restoration checks all passed. BF16 to Q8_0 rebuilt without a backend comparison. The Qwen3 4B full-index comparison was diagnostic only (minimum dot 0.99773363); the activation threshold remained 0.999.

`coredumpctl list --since` returned `No coredumps found.` from `2026-12-30T04:58:31+00:00` through `2026-12-30T05:18:08+00:00`, both unfiltered and by each fresh executable. `systemd-coredump` was active, the core limit was unlimited, and the known baseline crash was visible. Logs and binary digests: `/tmp/memi-llama/exit-cache.RXzOpL/{live-gguf,live-bf16-*,hardware-*,core-*,program-digests}.log`.

### Native shutdown follow-up workspace checks

Tree `26ef7cb611af570c80791dfd8791ca9005b53b33` (excluding OpenSpec change records). `cargo fmt --check` and `cargo clippy --locked --all-targets -- -D warnings` passed for the requested matrix. `cargo test --locked --no-fail-fast` with `test-hooks` passed: 749 default, 802 `llama`, and 882 combined `lua,vulkan`. See `/tmp/memi-llama/exit-cache.RXzOpL/{matrix-final,fmt,clippy-*,test-*,tree-id}.log`.

## Historical GPU-only shutdown workspace checks

Tree `c20133d4f62686c296673602cc2d8dae4d109bb0` (excluding OpenSpec change records). `cargo fmt --check` passed. `cargo clippy --locked --all-targets -- -D warnings` passed for default, `llama`, and combined `lua,vulkan`. `cargo test --locked --no-fail-fast` with `test-hooks` passed: 749 default, 798 `llama`, and 878 combined `lua,vulkan`. The focused log-level and stop-during-inference tests also passed. Logs: `/tmp/memi-llama/shutdown.4UGXyt/{workspace-round,focused3,fmt,clippy-*,test-*}.log`.

## Final workspace checks

Tree `0acaa536bb9987a3ad85141d161dba714de8e195` (excluding OpenSpec change records). `cargo fmt --check` and `cargo clippy --locked --all-targets -- -D warnings` passed for the requested feature matrix. `cargo test --locked --no-fail-fast` with `test-hooks` passed: 749 default, 797 `llama`, and 877 combined `lua,vulkan`. Both `llama` test variants include the synthetic `MTL` device registry selection test without platform gating. The live-device results are separate. See `/tmp/memi-llama/delta.3966e0/matrix.log` and the per-command logs in the same directory.

## Historical workspace checks

Tree `66139b79218d3e5b3cb15a3b82457c9e8d22a173` (excluding OpenSpec change records). `cargo fmt --check` passed. `cargo clippy --all-targets -- -D warnings` passed for default, `llama` and `lua,vulkan`. `cargo test --locked --no-fail-fast` with `test-hooks` passed: 749 default, 793 `llama`, 873 `lua,vulkan`. Real-device cases remain opt-in. The specific Q8_0 live case passed separately. See `d1-review-matrix.log` and the per-command logs under `/tmp/memi-llama/`.

## Repeat from a plain clone

Use the reviewed D1 source revision (a crate from crates.io will not exercise the pin). The following are repeat commands, **not** claims of verification on AMD, Jetson or Apple Silicon. Keep the model cases serial and avoid sharing a running service or model cache. Set `MEMI_REPO` and `MEMI_REV` to the source repository and D1 revision under review. The build hosts need Git and network access to the pinned sources, Rust 1.89.0 or newer, Node 24/npm for the default UI, C/C++, CMake, Clang/libclang and pkg-config. On Linux Vulkan builds also need loader headers and library, SPIR-V headers and `glslc` from Shaderc.

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_BUILD_JOBS=8
export CMAKE_BUILD_PARALLEL_LEVEL=8 GIT_EDITOR=true GIT_SEQUENCE_EDITOR=:
unset CARGO_HOME CARGO_TARGET_DIR CARGO_ENCODED_RUSTFLAGS
mkdir -p /tmp/memi-llama
scratch=$(mktemp -d /tmp/memi-llama/repeat.XXXXXX)
git clone "$MEMI_REPO" "$scratch/src"
git -C "$scratch/src" switch --detach "$MEMI_REV"
cd "$scratch/src"
export MEMI_LIVE_MODEL_DIR="$scratch/models"
stage() {
  mkdir -p "$MEMI_LIVE_MODEL_DIR/$2"
  curl -fLS "https://huggingface.co/$1/resolve/$2/$3" -o "$MEMI_LIVE_MODEL_DIR/$2/$3"
}
stage CompendiumLabs/bge-small-en-v1.5-gguf d32f8c040ea3b516330eeb75b72bcc2d3a780ab7 bge-small-en-v1.5-f16.gguf
stage ggml-org/embeddinggemma-2-GGUF 6ea3e3a309d12a4779cfda98b8c19800d2d5da71 embeddinggemma-2-BF16.gguf
stage ggml-org/embeddinggemma-2-GGUF 6ea3e3a309d12a4779cfda98b8c19800d2d5da71 embeddinggemma-2-Q8_0.gguf
stage Qwen/Qwen3-Embedding-0.6B-GGUF 370f27d7550e0def9b39c1f16d3fbaa13aa67728 Qwen3-Embedding-0.6B-Q8_0.gguf
stage Qwen/Qwen3-Embedding-4B-GGUF f4602530db1d980e16da9d7d3a70294cf5c190be Qwen3-Embedding-4B-Q4_K_M.gguf
# Compare each digest to the artifact table before starting a server.
shasum -a 256 "$MEMI_LIVE_MODEL_DIR"/*/*.gguf
```

**AMD Linux (x86_64)**: use the actual RADV ICD advertised by the installed Mesa driver, for example `export VK_DRIVER_FILES=/usr/share/vulkan/icd.d/radeon_icd.x86_64.json` on systems with that path. Use `RUSTFLAGS='-C target-cpu=x86-64-v3'` only on compatible CPUs. **Jetson (Linux aarch64)**: use the JetPack-installed NVIDIA Vulkan ICD for the board and leave x86 flags unset; this is Vulkan, not CUDA. For both, `vulkaninfo --summary` must show the intended physical GPU, not a software rasterizer. Verify at least 25 GB available before each build/test; smaller boards may require a separate build host. Run in the clone's local dev shell on NixOS (`nix develop .#local -c bash`), or with the prerequisites in `PATH` on other Linux distributions:

```sh
check_ram() { free -m; test "$(free -m | awk '/^Mem:/{ print $7 }')" -ge 25000; }
check_ram && cargo build --locked --release --features llama --target-dir "$scratch/cpu" --bin memi
check_ram && cargo build --locked --release --features vulkan --target-dir "$scratch/vulkan" --bin memi
export MEMI_LIVE_CPU_BIN="$scratch/cpu/release/memi"
export MEMI_LIVE_GPU_BIN="$scratch/vulkan/release/memi" MEMI_LIVE_GPU_BACKEND=vulkan
for model in bge gemma gemma_q8 qwen gguf; do
  check_ram || break
  cargo test --locked --release --features llama --target-dir "$scratch/cpu" --test live \
    "checkpoints::live_checkpoint_$model" -- --ignored --exact --nocapture --test-threads=1
  printf '%s exit=%s\n' "$model" "$?"
done
```

`tests/live.rs` keeps the daemon environment isolated and forwards the standard Vulkan loader variable `VK_DRIVER_FILES` when set. Verify the actual device in the `selected local embedding device` output. Never count CPU fallback, llvmpipe or another GPU as the target. Where `nvidia-smi` is not present (AMD, some Jetson images), an absent VRAM measurement is unknown, not zero; record AMD VRAM using the driver's per-process counters, or Jetson shared memory using `tegrastats` with the baseline recorded separately.

**Apple Silicon**: install the Xcode command line tools and use the native arm64 toolchain. The `llama` feature includes Metal, so both binary paths are the same and `MEMI_LIVE_GPU_BACKEND=metal` makes the harness use explicit `device=cpu` for the CPU control. Run all five cases, not just the default model. With Nix use the clone's `nix develop .#local -c bash`; otherwise use the prerequisites above. Check `vm_stat` and confirm sufficient memory before each build and test, and run cases one at a time:

```sh
unset RUSTFLAGS
vm_stat
cargo build --locked --release --features llama --target-dir "$scratch/metal" --bin memi
export MEMI_LIVE_CPU_BIN="$scratch/metal/release/memi"
export MEMI_LIVE_GPU_BIN="$MEMI_LIVE_CPU_BIN" MEMI_LIVE_GPU_BACKEND=metal
for model in bge gemma gemma_q8 qwen gguf; do
  vm_stat
  cargo test --locked --release --features llama --target-dir "$scratch/metal" --test live \
    "checkpoints::live_checkpoint_$model" -- --ignored --exact --nocapture --test-threads=1
  printf '%s exit=%s\n' "$model" "$?"
done
```

`auto` must report `gpu` and `metal` without fallback; `cpu` must report actual CPU. The harness stops each isolated server before proceeding. Metal uses unified memory; RSS is not separate GPU allocation. For all platforms the full fresh-index comparison is diagnostic only; the activation sample must enforce the 0.999 dot threshold and preserve or rebuild the index accordingly. The D1 Apple Silicon, AMD Linux and Jetson runs are operator verification, not results from this checkout.
