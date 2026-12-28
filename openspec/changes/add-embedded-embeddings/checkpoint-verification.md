# Real checkpoint verification (task 5.2)

These measurements predate the removal of `device = "gpu"`; the current harness uses `auto` for accelerator runs, including the unchanged restart.

## Linux x86_64

Ryzen 9 7950X; RTX 3090 (24 GiB, 18,768 MiB available before the run), NVIDIA driver 595.99.02, Nix CUDA 12.9.86, GCC 14.4 for `nvcc`, `CUDA_COMPUTE_CAP=86`, Rust 1.100.1. Both locked release installs use the default UI feature set. The fixture clears inherited server variables and sets an isolated home and explicit loader path on this Nix host; this is not a portability claim.

| Checkpoint and Hub revision | License | Selected asset bytes |
| --- | --- | ---: |
| `BAAI/bge-small-en-v1.5` `5c38ec7c405ec4b44b94cc5a9bb96e735b38267a` | MIT | 134,178,633 |
| `google/embeddinggemma-2` `f9972ac22e696a105c482202646979e33e4b5a1e` | Apache-2.0 | 1,521,090,343 |
| `Qwen/Qwen3-Embedding-0.6B` `97b0c614be4d77ee51c0cef4e5f07c00f9eb65b3` | Apache-2.0 | 1,203,011,161 |
| `Qwen/Qwen3-Embedding-4B-GGUF` `f4602530db1d980e16da9d7d3a70294cf5c190be`, `Qwen3-Embedding-4B-Q4_K_M.gguf`; tokenizer `Qwen/Qwen3-Embedding-4B` `5cf2132abc99cad020ac570b19d031efec650f2b` | Apache-2.0 (both repositories) | 2,508,126,723 |

Revisions, license declarations and sizes are from public Hub metadata; the content ID reported by the exercise identifies the actual bytes loaded. The tests use one isolated server at a time, with the same cache and downloads disabled after first acquisition. They report startup-to-ready wall time (first pass includes acquisition), mean wall time of four uncached warm queries, observed drain rate during generation reindex and per-PID memory. Linux RAM is `VmHWM` and `VmRSS`; VRAM is sampled using `nvidia-smi` per PID. The CPU thread limit is 2 and the cap is 64 rendered tokens. After drain, three paraphrase queries and one query for content beyond the first token window measure document recall@5. This is a fixed smoke corpus, not a quality benchmark. Ranked lists and normalized vectors are compared by document text and chunk, not assigned IDs.

### Linux commands

With Nix CUDA 12.9.86 in `CUDA_PATH` and `NVCC_CCBIN` pointing to the matching GCC 14.4 `g++`, from the worktree root:

```sh
export CARGO_BUILD_JOBS=8 CUDA_COMPUTE_CAP=86
mkdir -p /tmp/memi-embeddings
base=$(mktemp -d /tmp/memi-embeddings/linux.XXXXXX)
nix develop -c cargo install --path . --locked --features fastembed \
  --root "$base/cpu" --target-dir "$base/target-cpu"
nix develop -c cargo install --path . --locked --features cuda \
  --root "$base/cuda" --target-dir "$base/target-cuda"
for model in bge gemma qwen gguf; do
  MEMI_LIVE_CPU_BIN="$base/cpu/bin/memi" MEMI_LIVE_GPU_BIN="$base/cuda/bin/memi" \
    MEMI_LIVE_LD_LIBRARY_PATH="$CUDA_PATH/lib:/run/opengl-driver/lib" \
    nix develop -c cargo test --release --locked --features fastembed \
    --target-dir "$base/target-cpu" --test live "checkpoints::live_checkpoint_$model" \
    -- --ignored --exact --nocapture --test-threads=1
done
```

The fixture clears the child environment, opts in to only the given loader library path and starts the installed binaries without HTTP. It creates a new scratch home under `/tmp/memi-embeddings` for each case and reuses it across device selections.

### Initial Linux results (historical)

These earlier runs tested any semantic hit during reindex and target identity only after drain. Their throughput used the entire corpus rather than only the records completed within the timing interval. Keep these numbers as historical evidence, not the corrected active-recall measurement.

Each CPU row combines passes on the CPU-only install: cached cold time is `auto`, while initial acquisition (in parentheses) and reindex use `cpu`; CUDA `auto` and forced `gpu` are both cached. RAM is peak / warm / idle MiB for the measured process (rounded); VRAM is sampled peak -> idle MiB. `-` means no reindex occurred because the previous generation was reused.

| Checkpoint | Requested -> actual | Cold / warm ms | RAM MiB | VRAM MiB | Records/s | Interactive ms (pending before -> after) | Paraphrase / tail @5 |
| --- | --- | ---: | ---: | ---: | ---: | --- | --- |
| BGE | `cpu` -> CPU | 282 (2746) / 28 | 285 / 177 / 74 | 0 -> 0 | 83.7 | 182 (244 -> 228) | 3/3 / yes |
| BGE | `auto` -> CUDA | 5637 / 70 | 549 / 549 / 549 | 468 -> 298 | 403.0 | 151 (228 -> 164) | 3/3 / yes |
| BGE | `gpu` -> CUDA | 443 / 75 | 490 / 481 / 481 | 436 -> 298 | - | - | 3/3 / yes |
| Gemma 2 | `cpu` -> CPU | 4719 (17724) / 70 | 2003 / 1285 / 749 | 0 -> 0 | 13.5 | 1040 (52 -> 36) | 3/3 / yes |
| Gemma 2 | `auto` -> CUDA | 8126 / 93 | 1195 / 827 / 827 | 1652 -> 298 | 64.9 | 383 (52 -> 36) | 3/3 / yes |
| Gemma 2 | `gpu` -> CUDA | 2396 / 85 | 1181 / 685 / 685 | 1652 -> 298 | - | - | 3/3 / yes |
| Qwen3 0.6B | `cpu` -> CPU | 2640 (14573) / 232 | 3592 / 2507 / 1878 | 0 -> 0 | 12.6 | 1209 (244 -> 228) | 3/3 / yes |
| Qwen3 0.6B | `auto` -> CUDA | 7006 / 80 | 1730 / 644 / 645 | 2772 -> 298 | 286.7 | 161 (244 -> 196) | 3/3 / yes |
| Qwen3 0.6B | `gpu` -> CUDA | 1580 / 80 | 1588 / 562 / 562 | 2772 -> 298 | - | - | 3/3 / yes |
| Qwen3 4B GGUF | `cpu` -> CPU | 12967 (37024) / 7484 | 2624 / 2624 / 2254 | 0 -> 0 | 0.084 | 9958 (11 -> 10) | 3/3 / yes |
| Qwen3 4B GGUF | `auto` -> CUDA | 7883 / 85 | 1054 / 986 / 682 | 2410 -> 352 | 27.7 | 171 (9 -> 2) | 3/3 / yes |
| Qwen3 4B GGUF | `gpu` -> CUDA | 3152 / 88 | 1054 / 871 / 567 | 2408 -> 350 | - | - | 3/3 / yes |

BGE and Qwen3 0.6B had 260 records; Gemma 2 had 68 in the measured run; the current commands use 260 for Gemma 2 too. GGUF had 12 records, a one-input batch ceiling and a 50 s semantic budget. Its CPU queries exceeded the ordinary 3 s semantic budget even warm; do not read the extended-budget measurement as a default-budget pass. The original 68-record BGE CUDA run drained before the query could overlap (0 -> 0 pending); the 260-record fixture tests actual overlap without inserting an artificial delay. CPU `auto` and `gpu` on a CPU-only install both used CPU; only the latter logged and reported `no accelerator backend in this build`. `cpu` on the CUDA install allocated 0 MiB of VRAM. CUDA `auto` and `gpu` preserved the same CUDA generation; CPU/CUDA switches rebuilt after the probe. Release at the configured 8 s idle boundary dropped model allocations; a residual 298 MiB (350-352 MiB for GGUF) persisted until process exit. The failed replacement (`max_tokens=1`, `input_too_large`) hid old vectors from semantic recall, preserved the generation and decoded vector values, and restarting the original config reused them.

| Checkpoint | Loaded content ID | CPU/CUDA min dot / max delta | Top-five document order |
| --- | --- | --- | --- |
| BGE | `9923a95d4d1e5e49da8a41857ecdf5cf3de05c46cced7d0d36325ee4ede96aa2` | 0.99999998 / 0.00000019 | Identical |
| Gemma 2 | `beb0541fab4de9dd90a1a068a7eff31e64e10ad71caa6a0ebff3f3f7df6c8bd1` | 0.99999998 / 0.00000020 | Identical |
| Qwen3 0.6B | `04ff8471e881f374b4f974dc8cd16b68680126bb18cf03a0a23f95f4e64521c6` | 0.99999995 / 0.00000047 | Identical |
| Qwen3 4B GGUF | `56b532d3a47e581731eb29ab0b79ec8d4c5e1ce151763d93b025a708a6699d20` | 0.99713530 / 0.01438413 | Different |

Only BGE, Gemma 2 and Qwen3 0.6B passed the sampled CPU/CUDA comparison (dot >= 0.99999, max component difference <= 0.001 and identical ranked document text). GGUF ran successfully on both devices but the run exited 101 with `pass 3: vector/rank comparison differs` and `pass 4: vector/rank comparison differs` before the fixture separated inference from equivalence. Keep its spaces separate; unchanged recall counts do not make the vectors interchangeable. No CPU/CUDA pair is enabled for generation reuse by this round (DEV-11).

### Failures reproduced before changes

| Checkpoint | First locked Linux run |
| --- | --- |
| BGE | `auto` and `gpu` on the CUDA build reported `accelerator could not load or probe this model` and ran on CPU. The CUDA attempt peaked at 436 MiB; fallback was not a GPU pass. A standalone Candle tensor reproduction returned 0 for the mean of four rows of 384, despite successful CUDA matrix multiply and GELU. BERT now uses the fused last-axis softmax on CUDA. |
| EmbeddingGemma 2 | CPU preparation reported `unsupported embedding.model pooling: expected pooling_mode_mean_tokens`. The published metadata uses `"pooling_mode":"mean"` and includes the prompt. Accept the named mode without accepting conflicting flags. CUDA uses an equivalent matrix multiply for sub-warp mean pooling. |
| Qwen3 0.6B | CUDA `auto` produced actual CUDA vectors with minimum CPU/CUDA dot product 0.99999997, max component difference 0.00000046 and identical top-five document ordering. Reindex drained before the query returned (20 -> 0 pending); idle state left 2,762 of 2,772 MiB resident. Use a dedicated stream instead of the thread-relative stream for the model that moves between blocking workers. |
| Qwen3 4B GGUF | CPU preparation passed at 2,560 dimensions (38.46 s including acquisition). A 68-record backlog with the default batch ceiling timed out at the fixture's 180 s drain bound (16 embedded, 52 pending); this is not a failure to load. Re-run the slow checkpoint with a smaller fixture, explicit one-input batches and a separate measurement budget for single queries. |

### Offline checks

Tree `3b05c78b0604f1cbfa8e2a21876f3f65c7a1cb14` (change records excluded): format and both all-target Clippy runs passed; 687 default tests (8 ignored), 710 FastEmbed tests (12 ignored), 15 strict OpenSpec items and `git diff --check` passed. The focused real-metadata Gemma fixture passed. These hardware cases do not exercise cancellation or authenticated downloads. The GGUF hardware run above measured the mismatch before the fixture classified it separately; the revised classification compiled in the offline checks and had not yet been rerun on hardware at that point. The follow-up below exercised it.

### Linux active target recall follow-up

The revised live cases start the two queries after the first two records (the targets) are embedded. Both queries must return the intended memory in the top five with a semantic match, and the tail query must report a nonzero semantic chunk. Each query records elapsed wall time and checks for pending work and the expected backend after its reply; `reembedding` is the only allowed degradation. The duplicate write and keyword recall still have separate 1 s deadlines. The four warm probes use different query strings. Throughput divides the change in embedded-record count from the first ready observation to the first drained observation by the elapsed wall time between those polls, including the concurrent workload. Drain is polled independently of query completion. It is not a full-generation or inference-only benchmark.

The focused regression rejected the original any-semantic-hit predicate (rank 1 from an unrelated record instead of rank 2 for the target; exit 101) and passed with the target-specific check, which also rejects a first-window match for the tail. The first Qwen3 0.6B follow-up attempt exited 101 in pass 2 with `unexpected reuse across backend selection`: a status poll had `model_state=ready`, `dims=null`, and `pending=260` before activation. The fixture now waits for both readiness and stored dimensions before measuring or inferring reuse. The short-filler GGUF CUDA `auto` attempt returned both targets (paraphrase rank 1/chunk 0 at 111 ms, tail rank 1/chunk 4 at 90 ms), but the backlog drained from 5 to 0 before either reply; this is not active recall evidence. That attempt measured 12 records in 394 ms (30.429 records/s). The short-filler case exited 101 for both pass-3 overlap assertions. Padding all eight distractors then exited 101 before reaching CUDA: CPU found both targets with 10 -> 9 pending (20,196 ms paraphrase and 12,328 ms tail), but after the 300 s drain timeout it had embedded 8 of 12 records, with 4 pending and none failed. The fixture now adds genuine token work only to the last three distractors on both backends, with no delay injection and no change to the 12-record limit, batch size or budget. No production code or generation rules were changed in the follow-up.

In the table, each recall cell shows `ms; rank/chunk; pending before -> after`. `CPU` is the CPU install; `CUDA / CPU` is the CUDA install forced to CPU. `CUDA / auto` confirms actual CUDA execution. The pending count before both queries is a shared observation. Intervals are truncated to whole milliseconds for display; rates use the full elapsed duration and are rounded to three decimals.

| Checkpoint / pass | Paraphrase | Later window | Embedded / observed ms / records/s |
| --- | --- | --- | --- |
| BGE / CPU | 201; 1/0; 244 -> 228 | 191; 1/5; 244 -> 228 | 0 -> 260 / 3247 / 80.062 |
| BGE / CUDA auto | 100; 1/0; 244 -> 180 | 101; 1/5; 244 -> 180 | 16 -> 260 / 646 / 377.527 |
| BGE / CUDA CPU | 221; 1/0; 244 -> 228 | 211; 1/5; 244 -> 228 | 0 -> 260 / 3320 / 78.309 |
| Gemma 2 / CPU | 1137; 1/0; 244 -> 228 | 1207; 1/5; 244 -> 228 | 0 -> 260 / 18678 / 13.920 |
| Gemma 2 / CUDA auto | 221; 1/0; 244 -> 228 | 201; 1/5; 244 -> 228 | 0 -> 260 / 3228 / 80.536 |
| Gemma 2 / CUDA CPU | 1217; 1/0; 244 -> 228 | 1137; 1/5; 244 -> 228 | 0 -> 260 / 18669 / 13.927 |
| Qwen3 0.6B / CPU (retry) | 1469; 1/0; 244 -> 228 | 1247; 1/5; 244 -> 228 | 0 -> 260 / 22233 / 11.694 |
| Qwen3 0.6B / CUDA auto (retry) | 90; 1/0; 244 -> 196 | 100; 1/5; 244 -> 196 | 0 -> 260 / 888 / 292.608 |
| Qwen3 0.6B / CUDA CPU (retry) | 1288; 1/0; 244 -> 228 | 1519; 1/5; 244 -> 228 | 0 -> 260 / 22533 / 11.538 |
| Qwen3 4B GGUF / CPU | 18744; 1/0; 10 -> 9 | 11380; 1/4; 10 -> 9 | 0 -> 12 / 244483 / 0.049. Too slow for interactive CPU search: 7.4–7.5 s warm vs the 3 s default budget. |
| Qwen3 4B GGUF / CUDA auto | 110; 1/0; 9 -> 1 | 90; 1/4; 9 -> 2 | 0 -> 12 / 484 / 24.767 |
| Qwen3 4B GGUF / CUDA CPU | 21056; 1/0; 10 -> 9 | 11926; 1/4; 10 -> 9 | 0 -> 12 / 259245 / 0.046 |

The final GGUF corpus still uses 12 records, `batch_size=1` and a 50 s budget. Warm CPU recall averaged 7,405 ms across four uncached CLI queries on pass 0, versus the 3,000 ms default; the initial Linux result was 7,484 ms. These are explicit default-budget misses, not default-budget passes. The final GGUF CPU/CUDA comparison gave minimum dot 0.99644926, maximum component difference 0.00884623 and different top-five document ordering. This does not invalidate the active recall hits, and it does not permit generation reuse.

The exact-case commands returned exit 0 for BGE (71.26 s), Gemma 2 (138.38 s), Qwen3 0.6B after the activation guard (142.71 s), and GGUF with the last three distractors padded (808.43 s). The BGE and Gemma 2 samples preceded the guard, but each ready observation already showed stored dimensions. All four asset IDs and byte counts repeat the initial Linux results. Both CUDA `auto` and forced `gpu` ran on CUDA; forced `gpu` on the CPU-only install reported CPU fallback and is not included as CUDA evidence. Each pass observed unload before stopping the server, and the next checkpoint ran only after the previous invocation exited. The same-backend generations were reused and CPU/CUDA switches still rebuilt after a probe. Each case checked 3/3 paraphrases and the tail after drain and verified preservation on a failed replacement probe.

Follow-up checks on tree `c62a594029f5ed16920800c5ad3740855d36cb28` (change records excluded): format and both all-target Clippy runs passed; 687 default tests (8 ignored) and 711 FastEmbed tests (12 ignored) passed with `test-hooks`. Strict OpenSpec validation passed all 15 items and `git diff --check` passed.

The DEV-11 switch-time probe is implemented after these Linux measurements. When only the backend changes, activation compares a sample of stored inputs, including the longest, on the new backend. It retains the index only when the minimum dot product is at least 0.99999 and the largest component difference is at most 0.001; no comparison or a mismatch means a separate identity and a rebuild. The historical Linux runs above did not exercise this implementation on physical accelerators.

## Apple Silicon

For the full Apple Silicon cases, run from the worktree root on `aarch64-apple-darwin` with Xcode command-line tools and Metal available. The operator used two build jobs:

```sh
export CARGO_BUILD_JOBS=2
mkdir -p /tmp/memi-embeddings
base=$(mktemp -d /tmp/memi-embeddings/apple.XXXXXX)
nix develop -c cargo install --path . --locked --features fastembed \
  --root "$base/cpu" --target-dir "$base/target-cpu"
nix develop -c cargo install --path . --locked --features metal \
  --root "$base/metal" --target-dir "$base/target-metal"
for model in bge gemma qwen; do
  MEMI_LIVE_CPU_BIN="$base/cpu/bin/memi" MEMI_LIVE_GPU_BIN="$base/metal/bin/memi" \
    MEMI_LIVE_GPU_BACKEND=metal nix develop -c cargo test --release --locked \
    --features fastembed --target-dir "$base/target-cpu" --test live \
    "checkpoints::live_checkpoint_$model" -- --ignored --exact --nocapture --test-threads=1
done
```

Each invocation exercises CPU, accelerator `auto` and `gpu`, and forced CPU on the accelerator binary. Do not count fallback as Metal. The harness reports macOS process RSS; it does not measure Metal allocations. The Linux RSS high-water mark and NVIDIA VRAM counters do not apply.

### Operator results before the Metal feature fix

Apple M2 Pro, 16 GB, macOS 26.6.2, commit `a613ca5`. Recall cells show latency and rank/chunk. `Reused` means the same Metal generation was reused without reindexing. All listed passes found 3/3 paraphrases and the tail after drain, with identical ranks and the same loaded asset IDs as on Linux. A failed replacement preserved the previous index.

| Checkpoint / pass | Cold ms | Warm ms | Paraphrase; tail ms (rank/chunk) | Pending | Records/s | Warm to idle RSS MiB | Min dot / max delta vs CPU |
| --- | ---: | ---: | --- | --- | ---: | --- | --- |
| BGE / CPU | 4871 (with download) | 29 | 257 (1/0); 232 (1/5) | 244 -> 228 | 65.0 | 182 -> 182 | - |
| BGE / Metal auto | 9247 | 28 | 84 (1/0); 78 (1/5) | 244 -> 228 | 139.0 | 218 -> 105 | 0.99999998 / 0.00000024 |
| BGE / Metal gpu | 539 | 28 | Reused | - | - | 196 -> 80 | 0.99999998 / 0.00000024 |
| Gemma 2 / CPU | 42125 (with download) | 93 | 1371 (1/0); 1438 (1/5) | 244 -> 228 | 11.5 | 1447 -> 848 | - |
| Gemma 2 / Metal auto | 5504 | 43 | 499 (1/0); 481 (1/5) | 244 -> 228 | 32.1 | 449 -> 433 | 0.99999998 / 0.00000030 |
| Gemma 2 / Metal gpu | 5245 | 45 | Reused | - | - | 362 -> 346 | 0.99999998 / 0.00000030 |
| Qwen3 0.6B / CPU | 33165 (with download) | 240 | 1469 (1/0); 1679 (1/5) | 244 -> 228 | 10.5 | 2877 -> 783 | - |

Qwen3 0.6B fell back to CPU for both Metal requests (`auto` and `gpu`), so neither was a Metal pass. A standalone FastEmbed 8.1.2 run reproduced `no metal implementation for qk-norm-rope`; adding `fastembed/metal` there gave dot product 0.9999995 against CPU and a 40 ms warm batch of two. This was not a memi run. This round did not test GGUF.

### Apple Silicon after the Metal feature fix

External results on `7cfb694`, Apple M2 Pro, 16 GB, macOS 26.6.2:

- Qwen3 0.6B passed the full live case (exit 0, 157 s). Both `auto` and `gpu` ran on Metal and retained all 260/260 CPU records. Switch-time comparison passed (minimum dot product 0.99999994); switching back to CPU also kept the index.
- Cold loads took 7,032 ms for the first `auto` run and 4,053 ms for `gpu`. Warm recall took 42 ms on Metal versus 240 ms on CPU. CPU reindexing reached 8.76 records/s. There is no Metal reindex rate because the index was reused. Warm process RSS on Metal was about 230 MiB, excluding Metal allocations.
- BGE and Gemma 2 full cases failed on pass 3 with `missing switch-time comparison`. The test read readiness before the switch decision. Independent CPU → Metal → CPU runs for each model used 62 records including a long one. Comparisons passed in both directions, all 62 records were retained without new embedding, and recall found the intended record.

These runs verified physical switch reuse. The harness waits for the comparison and committed coverage before counting reuse on a backend switch.

### Apple Silicon operator follow-up

External results on `861fc7a`, Apple M2 Pro, 16 GB, macOS 26.6.2:

- EmbeddingGemma 2 passed the full live case (exit 0). The index was kept at both backend switches and on the unchanged Metal restart.
- Qwen3 4B GGUF loaded and embedded on Metal without fallback at 2,560 dimensions. Indexing 12 records took 69 s including the approximately 2.5 GB download. Three warm queries took 114, 99 and 96 ms, with the intended record ranked first each time. This was a Metal-only check; GGUF was not run on Mac CPU, and this does not verify CPU/Metal equivalence or the full live case.
- BGE stopped on pass 4, the unchanged Metal restart. The test read `ready` with 0 embedded, 260 pending and `reembedding=true` before the fingerprint decision was committed. In 10 separate CPU restarts, the operator observed no change in stored vector rows, chunks or fingerprint.

The harness was updated to wait for confirmed coverage on unchanged-backend restarts and reject rebuild log markers even after the queue drains.

### Final Apple Silicon results

On an Apple M2 Pro with 16 GB of RAM and macOS 26.6.2, the operator ran the full BGE, EmbeddingGemma 2 and Qwen3 0.6B live cases at commit `6eb40c2`. All three passed on CPU and actual Metal (exit 0 for each case); both `auto` and `gpu` used Metal without CPU fallback. All three kept the index across CPU -> Metal, the unchanged Metal -> Metal restart, and Metal -> CPU. The unchanged Metal restart compared stored vector bytes, rows, chunks and the index fingerprint.

| Checkpoint | Cold ms Metal auto / gpu | Warm ms Metal auto / gpu | Warm ms CPU (last pass) | Min dot to the CPU index |
| --- | ---: | ---: | ---: | ---: |
| BGE | 544 / 538 | 27 / 29 | 32 | 0.99999997 |
| EmbeddingGemma 2 | 5277 / 5249 | 48 / 44 | 95 | 0.99999998 |
| Qwen3 0.6B | 4116 / 4065 | 42 / 45 | 237 | 0.99999994 |

Task 5.2 closes with the [DEV-15 exception](deviations.md#dev-15-qwen3-4b-gguf-apple-cpu-exception): Qwen3 4B GGUF was not run on Apple CPU because it already took about 7.4 s for warm search on the faster Linux CPU, exceeding the 3 s default budget. The Metal-only evidence above does not establish CPU/Metal equivalence or a full live-case pass for GGUF. Intel Macs and Linux ARM were not tested.
