# llama.cpp verification

## Operator measurements at `0a2e635`

The default EmbeddingGemma 2 Q8_0 runs indexed 260 short texts, used two CPU threads, returned all expected results, and completed 30 stops per machine without a crash. Each pair is GPU / CPU. Warm recall is the median of five distinct whole memi recall commands after startup; startup is time to model ready, not process launch alone.

| Machine | Records/s | Warm recall (ms) | First recall after idle (s) | Second start (s) |
| --- | ---: | ---: | ---: | ---: |
| Radeon 840M integrated Vulkan | 138 / 30 | 20 / 33 | 0.4 / 0.3 | 1 / 0.8 |
| RTX 3090 Vulkan | 362 / 28 | 35 / 37 | 1 / 0.3 | 11.1 / 0.8 |
| Jetson AGX Orin Vulkan | 106 / 8 | 50 / 105 | 1 / 1.1 | 3.3 / 3.2 |
| Apple M2 Pro Metal | 208 / 14 | 20 / 62 | 0.3 / 0.5 | 1.5 / 1.6 |

RTX 3090 was ready in about 1 s on the third start; an RTX 5080 laptop took 16–18 s on its first two starts and 1.4 s later. The original Jetson measurement had no cache directory. With a normal home where `~/.cache` exists, the driver uses `~/.cache/nvidia`: about 10 s first and 3.3 s later. On all three Linux machines, removing driver availability produced CPU execution with a fallback reason. x86 builds used x86-64-v3; Jetson was native, not a generic ARM speed claim.

For DEV-11, 1,874 real texts with the default Q8_0 file had minimum normalized dot products of 0.99865 (AMD vs CPU; the next lowest was 0.99943), 0.99957 (NVIDIA vs CPU), and 0.99946 (AMD vs NVIDIA). The activation sample scored 0.99984–0.99987. At least 249 of 250 top results overlapped over 25 queries. Retain the `>= 0.999` sample threshold, not a full-corpus or component cutoff. File digests are never compared as a device move.

## Five-file live cases at `0a2e635`

All five files passed the live cases on all four machines without a crash, with the CPU timeout exceptions below. The run used 260 records, two CPU threads and a 64-token cap. Each cell is GPU and CPU, respectively, in `warm ms / records per second`. NVIDIA rates can include shader compilation; use the separate warm-default figures above for the default model.

| File | Radeon GPU; CPU | RTX 3090 GPU; CPU | Jetson GPU; CPU | M2 Pro GPU; CPU |
| --- | --- | --- | --- | --- |
| BGE Small F16 | 20 / 364; 20 / 223 | 10 / 245; 20 / 192 | 30 / 46; 53 / 46 | 29 / 613; 29 / 90 |
| EmbeddingGemma 2 Q8_0 | 30 / 125; 45 / 29 | 20 / 23; 48 / 27 | 61 / 25; 131 / 7.5 | 26 / 200; 83 / 14 |
| EmbeddingGemma 2 BF16 | 41 / 70; 56 / 26 | 20 / 29; 55 / 23 | 48 / 25; unusable | 36 / 190; unusable |
| Qwen3 0.6B Q8_0 | 32 / 89; 129 / 16 | 20 / 58; 141 / 14 | 81 / 44; 224 / 8.1 | 38 / 156; 75 / 29 |
| Qwen3 4B Q4_K_M | 215 / 4.9; 789 / 1.9 | 30 / 44; 830 / 1.8 | 181 / 6.2; unusable | 107 / 16; 555 / 2.8 |

Unusable means below one record/s and timed out at 300 seconds. BF16 needed GPU on both tested ARM machines. Only 4B rebuilt on measured device switches. Whole-index CPU/GPU minimum dots (AMD, NVIDIA, Jetson, Apple) are diagnostic: BGE `.99999 / 1 / .99997 / 1`; Q8_0 `.99977 / .99981 / .99977 / .99983`; BF16 `.99999 / .99999 / — / —`; 0.6B `.99923 / .99889 / .99937 / .99942`; 4B `.998 / .99773 / — / .99792`.

## Repeat

Build from a complete checkout with the [platform flags and tools](../../../docs/reference/embeddings.md#local-inference). Stage the exact files under `MEMI_LIVE_MODEL_DIR/<revision>/<file>` and set `MEMI_LIVE_CPU_BIN` and `MEMI_LIVE_GPU_BIN` to your installed binaries. Set `MEMI_LIVE_GPU_BACKEND=metal` on Apple Silicon (`vulkan` is the default). The CPU control explicitly requests `cpu`; the GPU run uses `auto` and asserts actual acceleration. The harness stages isolated homes and disables model downloads. On Linux, run `nix develop .#local -c cargo test --release --locked --features vulkan --test live live_checkpoint -- --ignored --test-threads=1 --nocapture` with the build flags for the host, or use `--features llama` on Apple Silicon. The 4B fixture uses `batch_size=1` and a 50 s semantic budget, not the default budget. The focused warm-default and repeated-stop measurements are separate from that fixture: wait for `model_state=ready`, index 260 short records, time five distinct whole recall commands and one after idle, and repeat isolated stops and unchanged starts.

| Repository | File | Revision | Bytes |
| --- | --- | --- | ---: |
| `CompendiumLabs/bge-small-en-v1.5-gguf` | `bge-small-en-v1.5-f16.gguf` | `d32f8c040ea3b516330eeb75b72bcc2d3a780ab7` | 67,308,128 |
| `ggml-org/embeddinggemma-2-GGUF` | `embeddinggemma-2-Q8_0.gguf` | `6ea3e3a309d12a4779cfda98b8c19800d2d5da71` | 309,855,456 |
| `ggml-org/embeddinggemma-2-GGUF` | `embeddinggemma-2-BF16.gguf` | `6ea3e3a309d12a4779cfda98b8c19800d2d5da71` | 557,950,176 |
| `Qwen/Qwen3-Embedding-0.6B-GGUF` | `Qwen3-Embedding-0.6B-Q8_0.gguf` | `370f27d7550e0def9b39c1f16d3fbaa13aa67728` | 639,150,592 |
| `Qwen/Qwen3-Embedding-4B-GGUF` | `Qwen3-Embedding-4B-Q4_K_M.gguf` | `f4602530db1d980e16da9d7d3a70294cf5c190be` | 2,496,703,776 |

## Build and packaging

The locked source default, `llama` and `lua,vulkan` builds passed at Rust 1.89.0 on Linux. Default source resolves the Git pin on a fresh Cargo cache (about 660 MB) without compiling llama.cpp. An unpacked crate built with default features; optional registry builds remain blocked pending `llama-cpp-2` 0.1.162 (0.1.161 lacks EmbeddingGemma 2 and the required device signatures). Earlier native amd64 Docker source build passed; native ARM64 Docker, hosted CI and a new release were not run.

The x86_64-linux Nix builds and two-node NixOS test passed serially with `--cores 8 --max-jobs 1` at `329de46` plus the review fixes. The table gives file sizes from `stat` and closure sizes from `nix path-info -S`. The system node ran `.#full`, served a local `stats` request, and the test verified both environment variables and service-user ownership and writability of `/var/cache/memi`. The user-mode API and socket checks still passed.

| Nix build | `bin/memi` bytes | Runtime closure bytes |
| --- | ---: | ---: |
| `.#default` | 38,755,984 | 88,008,360 |
| `.#lua` | 41,167,704 | 90,420,080 |
| `.#full` | 86,752,976 | 136,790,728 |

Separately from the `0a2e635` benchmarks, an earlier x86_64-linux `.#full` smoke test reported `local`, `llama.cpp`, `gpu`, `vulkan` and `NVIDIA GeForce RTX 3090`. With a temporary home, writable driver cache and pre-staged offline BGE Small, it embedded a record, found it by semantic-only recall, and stopped successfully. No timing comparison is implied.
