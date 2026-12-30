mod support;

use std::time::Duration;

use serde_json::Value;
use support::server::{TestHome, TestServer, ok};

fn start(url: &str, extra: &str) -> TestServer {
    let home = TestHome::new();
    home.embedding_config(url, extra);
    TestServer::start(home, &[], &[])
}

fn live_url() -> Option<String> {
    let url = std::env::var("MEMI_LIVE_EMBEDDINGS_URL").ok();
    if url.is_none() {
        eprintln!("skipped: MEMI_LIVE_EMBEDDINGS_URL is not set");
    }
    url
}

fn run(server: &TestServer, args: &[&str]) -> Value {
    ok(&server
        .home
        .run_bounded(args, Duration::from_secs(60))
        .expect("live CLI command timed out"))
}

#[tokio::test]
#[ignore = "requires a local llama-server running EmbeddingGemma 2"]
async fn probe_768_and_mrl_normalizes_to_256() {
    let Some(url) = live_url() else { return };
    let native = start(&url, "");
    let health = native.ok(&["doctor"]);
    assert_eq!(health["checks"]["dimension"]["details"]["received"], 768);
    assert_eq!(health["checks"]["dimension"]["details"]["expected"], 768);
    drop(native);

    let mut mrl = start(&url, "dims = 256");
    let health = mrl.ok(&["doctor"]);
    assert_eq!(health["checks"]["dimension"]["details"]["received"], 768);
    assert_eq!(health["checks"]["dimension"]["details"]["expected"], 256);
    run(
        &mrl,
        &[
            "write",
            "--wait",
            "45s",
            "A compact embedding retains its leading dimensions.",
        ],
    );
    assert!(mrl.stop().success());
    let store = memi::store::Store::open(&mrl.home.path().join("memi.db")).unwrap();
    let vector: Vec<u8> = tokio::time::timeout(
        Duration::from_secs(2),
        store.read(|conn| {
            Ok(conn.query_row("SELECT embedding FROM memory_vectors", [], |r| r.get(0))?)
        }),
    )
    .await
    .unwrap()
    .unwrap();
    tokio::time::timeout(Duration::from_secs(2), store.close())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(vector.len(), 256 * 4);
    let norm = vector
        .as_chunks::<4>()
        .0
        .iter()
        .map(|v| f64::from(f32::from_ne_bytes(*v)).powi(2))
        .sum::<f64>()
        .sqrt();
    assert!((norm - 1.0).abs() < 1e-5, "L2 norm is {norm}");
}

#[test]
#[ignore = "requires a local llama-server running EmbeddingGemma 2"]
fn paraphrase_recall_at_five() {
    let Some(url) = live_url() else { return };
    let server = start(&url, "");
    let pairs = [
        (
            "The nightly snapshot is copied to encrypted offsite storage.",
            "Where do we keep backups made every evening?",
        ),
        (
            "Raw onions make the customer ill; omit them from their meals.",
            "Which ingredient should the chef leave out for this diner?",
        ),
        (
            "To reduce heating costs, add insulation in the attic.",
            "What home improvement will lower winter energy bills?",
        ),
        (
            "A failed deployment is reversed by restoring the last known good release.",
            "How do we roll back a bad production rollout?",
        ),
        (
            "The seedlings need regular watering until they establish roots.",
            "How do I care for young plants before they are established?",
        ),
    ];
    let relevant: Vec<_> = pairs
        .iter()
        .map(|(document, _)| {
            server.ok(&["write", document])["memory"]["id"]
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect();
    for document in [
        "The storage shed is locked at dusk.",
        "Rotate the office door code every month.",
        "Peppers are roasted before adding them to the sauce.",
        "Dinner reservations open at noon.",
        "The building has a metal roof and brick walls.",
        "Gas prices rose in December.",
        "The production schedule is unchanged for the holiday.",
        "Release notes must include the ticket number.",
        "The city raised the price of water.",
        "Mature oaks can be pruned in winter.",
        "The last train departs from platform four.",
        "A library card is free for residents.",
    ] {
        server.ok(&["write", document]);
    }
    let coverage = run(&server, &["wait", "--pending", "--timeout", "50s"]);
    assert_eq!(coverage["embedded"], 17);
    let recall_at_five = |mode| {
        let hits = pairs
            .iter()
            .zip(&relevant)
            .filter(|((_, query), id)| {
                let response =
                    server.ok(&["recall", "--mode", mode, "--limit", "5", "--explain", query]);
                assert!(
                    response["degraded"].as_array().is_none_or(Vec::is_empty),
                    "{response}"
                );
                response["results"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|result| result["id"].as_str() == Some(id))
            })
            .count();
        hits as f64 / pairs.len() as f64
    };
    let keyword = recall_at_five("keyword");
    let hybrid = recall_at_five("hybrid");
    eprintln!("paraphrase recall@5: hybrid={hybrid:.2}, keyword={keyword:.2}");
    assert!(hybrid >= 0.8 && hybrid >= keyword);
}

#[test]
#[ignore = "requires a local llama-server running EmbeddingGemma 2"]
fn german_query_finds_an_english_memory() {
    let Some(url) = live_url() else { return };
    let server = start(&url, "");
    for document in [
        "The test suite runs before releases.",
        "The visitor badges are blue.",
        "The cafeteria closes at noon.",
        "The office printer uses recycled paper.",
    ] {
        server.ok(&["write", document]);
    }
    let target = server.ok(&[
        "write",
        "The spare key is hidden under the flowerpot by the front door.",
    ]);
    let coverage = run(&server, &["wait", "--pending", "--timeout", "45s"]);
    assert_eq!(coverage["embedded"], 5);
    let result = server.ok(&[
        "recall",
        "--mode",
        "semantic",
        "--limit",
        "1",
        "Wo ist der Ersatzschl\u{fc}ssel versteckt?",
    ]);
    assert_eq!(result["results"][0]["id"], target["memory"]["id"]);
}

#[test]
#[ignore = "requires a second local llama-server with -ub 512"]
fn live_llama_cpp_reduces_chunk_size_at_batch_limit() {
    let Some(_) = live_url() else { return };
    let url = std::env::var("MEMI_LIVE_SMALL_EMBEDDINGS_URL")
        .expect("set MEMI_LIVE_SMALL_EMBEDDINGS_URL to the second server with -ub 512");
    let mut server = start(&url, "");
    // Dense tokenization makes a 1500-character chunk exceed 512 tokens.
    let text = "a!7#?% ".repeat(215);
    let result = run(&server, &["write", "--wait", "45s", &text]);
    assert_eq!(result["memory"]["embedding"]["state"], "embedded");
    assert!(server.stop().success());
    let conn = rusqlite::Connection::open_with_flags(
        server.home.path().join("memi.db"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    let chunk_chars: i64 = conn
        .query_row("SELECT chunk_chars FROM memory_embeddings", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert!(
        chunk_chars < 1500,
        "endpoint did not force smaller chunks: {chunk_chars}"
    );
}

#[cfg(feature = "llama")]
mod checkpoints {
    use super::*;
    use std::{collections::BTreeMap, fs, path::PathBuf, process::Command, thread, time::Instant};

    const BGE: (&str, &str, &str, usize) = (
        "CompendiumLabs/bge-small-en-v1.5-gguf",
        "bge-small-en-v1.5-f16.gguf",
        "d32f8c040ea3b516330eeb75b72bcc2d3a780ab7",
        384,
    );
    const GEMMA: (&str, &str, &str, usize) = (
        "ggml-org/embeddinggemma-2-GGUF",
        "embeddinggemma-2-BF16.gguf",
        "6ea3e3a309d12a4779cfda98b8c19800d2d5da71",
        768,
    );
    const GEMMA_Q8: (&str, &str, &str, usize) =
        (GEMMA.0, "embeddinggemma-2-Q8_0.gguf", GEMMA.2, 768);
    const QWEN: (&str, &str, &str, usize) = (
        "Qwen/Qwen3-Embedding-0.6B-GGUF",
        "Qwen3-Embedding-0.6B-Q8_0.gguf",
        "370f27d7550e0def9b39c1f16d3fbaa13aa67728",
        1024,
    );
    const GGUF: (&str, &str, &str, usize) = (
        "Qwen/Qwen3-Embedding-4B-GGUF",
        "Qwen3-Embedding-4B-Q4_K_M.gguf",
        "f4602530db1d980e16da9d7d3a70294cf5c190be",
        2560,
    );
    const PAIRS: [(&str, &str); 3] = [
        (
            "The nightly snapshot is copied to encrypted offsite storage.",
            "Where do we keep backups made every evening?",
        ),
        (
            "To reduce heating costs, add insulation in the attic.",
            "What home improvement will lower winter energy bills?",
        ),
        (
            "The seedlings need regular watering until they establish roots.",
            "How do I care for young plants before they are established?",
        ),
    ];
    const TAIL_QUERY: &str = "How do I extinguish a grease fire in a frying pan?";
    const IDLE: Duration = Duration::from_secs(8);
    const BACKLOG: usize = 256;
    static LIVE_DEVICE: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    #[ignore = "downloads public assets; requires isolated installed binaries"]
    fn live_checkpoint_bge() {
        exercise(BGE);
    }

    #[test]
    #[ignore = "downloads public assets; requires isolated installed binaries"]
    fn live_checkpoint_gemma() {
        exercise(GEMMA);
    }

    #[test]
    #[ignore = "requires staged public assets and isolated installed binaries"]
    fn live_checkpoint_gemma_q8() {
        exercise(GEMMA_Q8);
    }

    #[test]
    #[ignore = "downloads public assets; requires isolated installed binaries"]
    fn live_checkpoint_qwen() {
        exercise(QWEN);
    }

    #[test]
    #[ignore = "downloads public assets; requires isolated installed binaries"]
    fn live_checkpoint_gguf() {
        exercise(GGUF);
    }

    fn status(server: &TestServer) -> Value {
        run(server, &["embeddings", "status"])
    }

    fn until(
        server: &TestServer,
        timeout: Duration,
        failed: bool,
        condition: impl FnMut(&Value) -> bool,
    ) -> Value {
        poll_status(server, timeout, failed, condition).unwrap_or_else(|state| {
            panic!(
                "checkpoint timed out: {state}; server log: {}",
                server.stderr()
            )
        })
    }

    fn poll_status(
        server: &TestServer,
        timeout: Duration,
        allow_failed: bool,
        mut condition: impl FnMut(&Value) -> bool,
    ) -> Result<Value, Value> {
        let start = Instant::now();
        loop {
            let state = status(server);
            assert!(
                allow_failed || state["model_state"] != "failed",
                "checkpoint failed: {state}; server log: {}",
                server.stderr()
            );
            if condition(&state) {
                return Ok(state);
            }
            if start.elapsed() >= timeout {
                return Err(state);
            }
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn restore_after_cpu_timeout(
        expected: &str,
        state: &Value,
        backup: Option<&[u8]>,
        db: &std::path::Path,
    ) -> bool {
        // A healthy CPU index still doing work is optional when a GPU pass is planned.
        let Some(backup) = backup else {
            return false;
        };
        if expected != "cpu"
            || state["backend"] != "cpu"
            || state["model_state"] != "ready"
            || state["worker"] != "running"
            || state["consecutive_failures"] != 0
            || !state["last_error"].is_null()
            || !state["fallback_reason"].is_null()
            || state["failed"] != 0
            || state["pending"].as_u64().is_none_or(|pending| pending == 0)
        {
            return false;
        }
        for file in ["memi.db-wal", "memi.db-shm"] {
            assert!(!db.with_file_name(file).exists(), "store was not closed");
        }
        fs::write(db, backup).unwrap();
        true
    }

    #[test]
    fn healthy_cpu_drain_timeout_restores_the_seed_but_not_other_errors() {
        let home = TestHome::embedding_home();
        let db = home.path().join("memi.db");
        let seed: &[u8] = b"seed";
        let healthy = serde_json::json!({
            "backend":"cpu", "model_state":"ready", "pending":120, "failed":0,
            "worker":"running", "consecutive_failures":0, "last_error":null
        });
        fs::write(&db, b"partial CPU index").unwrap();
        assert!(!restore_after_cpu_timeout(
            "vulkan",
            &healthy,
            Some(seed),
            &db
        ));
        assert!(!restore_after_cpu_timeout("cpu", &healthy, None, &db));
        for (key, value) in [
            ("model_state", "failed".into()),
            ("worker", "backoff".into()),
            ("worker", "idle".into()),
            ("consecutive_failures", 1.into()),
            (
                "last_error",
                serde_json::json!({"code":"model_unavailable"}),
            ),
            ("failed", 1.into()),
            ("pending", 0.into()),
            ("fallback_reason", "accelerator failed".into()),
            ("backend", "vulkan".into()),
        ] {
            let mut failed = healthy.clone();
            failed[key] = value;
            assert!(!restore_after_cpu_timeout("cpu", &failed, Some(seed), &db));
        }
        assert_eq!(fs::read(&db).unwrap(), b"partial CPU index");
        assert!(restore_after_cpu_timeout("cpu", &healthy, Some(seed), &db));
        assert_eq!(fs::read(&db).unwrap(), seed);
    }

    fn recall(server: &TestServer, mode: &str, query: &str) -> Value {
        run(
            server,
            &[
                "--deadline",
                "55s",
                "recall",
                "--mode",
                mode,
                "--limit",
                "5",
                "--explain",
                query,
            ],
        )
    }

    fn target_match(reply: &Value, target: &str, min_chunk: u64) -> Option<(usize, u64)> {
        reply["results"]
            .as_array()?
            .iter()
            .take(5)
            .enumerate()
            .find_map(|(index, result)| {
                let chunk = result["explain"]["semantic"]["chunk"].as_u64()?;
                (result["id"] == target
                    && chunk >= min_chunk
                    && result["matched_by"]
                        .as_array()
                        .is_some_and(|signals| signals.iter().any(|signal| signal == "semantic")))
                .then_some((index + 1, chunk))
            })
    }

    #[test]
    fn active_recall_rejects_wrong_target_and_first_window() {
        let response = serde_json::json!({"results": [
            {"id": "other", "matched_by": ["semantic"], "explain": {"semantic": {"chunk": 2}}},
            {"id": "target", "matched_by": ["semantic"], "explain": {"semantic": {"chunk": 0}}},
        ]});
        assert_eq!(target_match(&response, "target", 0), Some((2, 0)));
        assert_eq!(target_match(&response, "other", 1), Some((1, 2)));
        assert!(target_match(&response, "target", 1).is_none());
        assert!(target_match(&response, "missing", 0).is_none());
    }

    type Vectors = BTreeMap<(String, i64), Vec<f32>>;

    async fn snapshot(home: &TestHome) -> (String, Vectors) {
        let store = memi::store::Store::open(&home.path().join("memi.db")).unwrap();
        let result = store.read(|conn| {
            let generation = conn.query_row("SELECT value FROM meta WHERE key='embedding.generation'", [], |r| r.get(0))?;
            let mut query = conn.prepare("SELECT memories.text, chunk, embedding FROM memory_vectors JOIN memories ON memories.id=memory_vectors.memory_id")?;
            let vectors = query.query_map([], |r| {
                let bytes: Vec<u8> = r.get(2)?;
                Ok(((r.get(0)?, r.get(1)?), bytes.as_chunks::<4>().0.iter().map(|b| f32::from_ne_bytes(*b)).collect()))
            })?.collect::<rusqlite::Result<_>>()?;
            Ok((generation, vectors))
        }).await.unwrap();
        store.close().await.unwrap();
        result
    }

    type VectorRow = (i64, i64, i64, i64, Vec<u8>);

    struct StoredIndex {
        fingerprint: String,
        rows: Vec<VectorRow>,
    }

    async fn stored_index(home: &TestHome) -> StoredIndex {
        let store = memi::store::Store::open(&home.path().join("memi.db")).unwrap();
        let index = store.read(|conn| {
            let tx = conn.unchecked_transaction()?;
            let fingerprint = tx.query_row("SELECT value FROM meta WHERE key='embedding.fingerprint'", [], |r| r.get(0))?;
            let mut query = tx.prepare("SELECT rowid, scope_id, memory_id, chunk, embedding FROM memory_vectors ORDER BY rowid")?;
            let rows = query.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?
                .collect::<rusqlite::Result<_>>()?;
            Ok(StoredIndex { fingerprint, rows })
        }).await.unwrap();
        store.close().await.unwrap();
        index
    }

    fn ram(pid: u32) -> (Option<u64>, Option<u64>) {
        if cfg!(target_os = "linux") {
            let status = fs::read_to_string(format!("/proc/{pid}/status")).unwrap();
            let kib = |key| {
                status.lines().find_map(|line| {
                    line.strip_prefix(key)?
                        .split_whitespace()
                        .next()?
                        .parse()
                        .ok()
                })
            };
            (kib("VmHWM:"), kib("VmRSS:"))
        } else {
            let rss = Command::new("ps")
                .args(["-o", "rss=", "-p", &pid.to_string()])
                .output()
                .unwrap();
            (
                None,
                String::from_utf8_lossy(&rss.stdout).trim().parse().ok(),
            )
        }
    }

    fn vram(pid: u32) -> Option<u64> {
        let output = Command::new("nvidia-smi")
            .args([
                "--query-compute-apps=pid,used_gpu_memory",
                "--format=csv,noheader,nounits",
            ])
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        parse_vram(&String::from_utf8_lossy(&output.stdout), pid)
    }

    fn parse_vram(output: &str, pid: u32) -> Option<u64> {
        output
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(|line| {
                let (owner, mib) = line.split_once(',')?;
                let owner = owner.trim().parse::<u32>().ok()?;
                if owner == pid {
                    mib.trim().parse::<u64>().ok()
                } else {
                    Some(0)
                }
            })
            .sum()
    }

    #[test]
    fn jetson_unavailable_process_telemetry_is_not_zero() {
        assert_eq!(parse_vram("[N/A], [N/A]\n", 42), None);
        assert_eq!(parse_vram("42, [N/A]\n", 42), None);
        assert_eq!(parse_vram("", 42), Some(0));
        assert_eq!(parse_vram("17, [N/A]\n", 42), Some(0));
        assert_eq!(parse_vram("17, 332\n42, 70\n42, 30\n", 42), Some(100));
    }

    fn cache_asset(home: &TestHome, checkpoint: (&str, &str, &str, usize)) {
        use sha2::{Digest, Sha256};
        let (model, file, revision, _) = checkpoint;
        let dir = PathBuf::from(
            std::env::var_os("MEMI_LIVE_MODEL_DIR")
                .expect("set MEMI_LIVE_MODEL_DIR to the directory containing the pinned GGUFs"),
        );
        let source = dir.join(revision).join(file);
        let slot = memi::embed::fingerprint(&[model.into(), file.into()]);
        let target = home.path().join("models").join(slot).join(model).join(file);
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::hard_link(&source, &target).unwrap_or_else(|_| {
            fs::copy(&source, &target).unwrap();
        });
        let mut reader = std::io::BufReader::new(fs::File::open(&target).unwrap());
        let mut hash = Sha256::new();
        let bytes = std::io::copy(&mut reader, &mut hash).unwrap();
        eprintln!(
            "asset={model}/{file} revision={revision} sha256={:x} bytes={bytes}",
            hash.finalize()
        );
    }

    fn compare(cpu: &Vectors, other: &Vectors) -> Option<(f64, f32)> {
        if cpu.is_empty() || !cpu.keys().eq(other.keys()) {
            return None;
        }
        let mut min_dot: f64 = 1.0;
        let mut max_delta: f32 = 0.0;
        for (key, a) in cpu {
            let b = &other[key];
            if a.len() != b.len() {
                return None;
            }
            min_dot = min_dot.min(
                a.iter()
                    .zip(b)
                    .map(|(&a, &b)| f64::from(a) * f64::from(b))
                    .sum(),
            );
            for (&a, &b) in a.iter().zip(b) {
                max_delta = max_delta.max((a - b).abs());
            }
        }
        Some((min_dot, max_delta))
    }

    fn config(
        home: &TestHome,
        checkpoint: (&str, &str, &str, usize),
        device: &str,
        _download: bool,
        tokens: usize,
    ) {
        let (model, file, _, _) = checkpoint;
        let mut settings = format!(
            "[embedding]\nprovider='local'\ndevice='{device}'\nauto_download=false\ncpu_threads=2\nidle_timeout='{}s'\nmax_tokens={tokens}\n",
            IDLE.as_secs()
        );
        if checkpoint != GEMMA_Q8 {
            settings.push_str(&format!("model='{model}'\nfile='{file}'\n"));
        }
        if checkpoint == GGUF {
            settings.push_str("batch_size=1\n[retrieval]\nsemantic_budget_ms=50000\n");
        }
        fs::write(home.path().join("config.toml"), settings).unwrap();
    }

    fn switch_reuse(state: &Value, log: &str, total: usize) -> Option<bool> {
        if let Some(line) = log
            .lines()
            .find(|line| line.contains("embedding backend comparison"))
        {
            let min_dot: f64 = line
                .split_whitespace()
                .find_map(|field| field.strip_prefix("min_dot="))
                .and_then(|value| value.parse().ok())
                .unwrap_or_else(|| panic!("expected a measured activation sample: {line}"));
            assert!(min_dot.is_finite(), "{line}");
            let keep = min_dot >= 0.999;
            if keep {
                assert!(line.contains("passed; keeping index"), "{line}");
                // Success is logged inside the transaction. Wait for committed coverage.
                return (state["pending"] == 0 && state["embedded"] == total).then_some(true);
            }
            assert!(line.contains("failed; rebuilding index"), "{line}");
            // Even a rebuild that already drained is not reuse.
            return log.contains("live memories queued").then_some(false);
        }
        assert!(
            state["reembedding"] == true && state["embedded"] == 0,
            "missing switch-time comparison: {state}"
        );
        None
    }

    #[test]
    fn switch_waits_for_comparison_and_commit() {
        let ready = serde_json::json!({"model_state":"ready", "dims":384, "embedded":0, "pending":260, "reembedding":true});
        let committed = serde_json::json!({"embedded":260, "pending":0, "reembedding":false});
        let passed = "embedding backend comparison passed; keeping index min_dot=0.999";
        let failed = "embedding backend comparison failed; rebuilding index min_dot=0.998999";
        assert_eq!(switch_reuse(&ready, "", 260), None);
        assert_eq!(switch_reuse(&ready, passed, 260), None);
        assert_eq!(switch_reuse(&committed, passed, 260), Some(true));
        assert_eq!(switch_reuse(&ready, failed, 260), None);
        let rebuilt = format!("{failed}\nembedding configuration changed; live memories queued");
        assert_eq!(switch_reuse(&ready, &rebuilt, 260), Some(false));
        assert_eq!(switch_reuse(&committed, &rebuilt, 260), Some(false));
    }

    fn rebuild_logged(log: &str) -> bool {
        log.contains("live memories queued") || log.contains("rebuilding index")
    }

    fn restart_reuse(state: &Value, log: &str, total: usize) -> Option<bool> {
        if rebuild_logged(log) {
            return Some(false);
        }
        // Readiness and configured dimensions can precede fingerprint confirmation.
        (state["model_state"] == "ready"
            && state["reembedding"] == false
            && state["pending"] == 0
            && state["embedded"] == total)
            .then_some(true)
    }

    fn wait_for_restart_reuse(server: &TestServer, total: usize) {
        until(server, Duration::from_secs(180), false, |state| {
            let log = server.stderr();
            match restart_reuse(state, &log, total) {
                None => false,
                Some(kept) => {
                    assert!(
                        kept,
                        "an unchanged execution path rebuilt the index: {state}; server log: {log}"
                    );
                    true
                }
            }
        });
    }

    fn assert_restart_reused(before: &StoredIndex, after: &StoredIndex, log: &str) {
        assert!(!rebuild_logged(log), "restart logged a rebuild: {log}");
        assert_eq!(
            before.fingerprint, after.fingerprint,
            "restart changed the fingerprint"
        );
        assert!(
            before.rows == after.rows,
            "restart changed stored vector rows or chunks"
        );
    }

    #[test]
    fn unchanged_restart_rejects_a_drained_rebuild() {
        let committed = serde_json::json!({"model_state":"ready", "embedded":260, "pending":0, "reembedding":false});
        for log in [
            "embedding configuration changed; live memories queued",
            "embedding backend comparison failed; rebuilding index",
        ] {
            assert_eq!(restart_reuse(&committed, log, 260), Some(false), "{log}");
        }
        let preparing = serde_json::json!({"model_state":"ready", "embedded":0, "pending":260, "reembedding":true});
        assert_eq!(restart_reuse(&preparing, "", 260), None);
        assert_eq!(restart_reuse(&committed, "", 260), Some(true));
    }

    fn exercise(checkpoint: (&str, &str, &str, usize)) {
        let _exclusive = LIVE_DEVICE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let cpu = PathBuf::from(
            std::env::var_os("MEMI_LIVE_CPU_BIN")
                .expect("set MEMI_LIVE_CPU_BIN to the locked install"),
        );
        let accelerator = std::env::var_os("MEMI_LIVE_GPU_BIN").map(PathBuf::from);
        let backend = std::env::var("MEMI_LIVE_GPU_BACKEND").unwrap_or_else(|_| "vulkan".into());
        assert!(matches!(backend.as_str(), "vulkan" | "metal"));
        let home = TestHome::embedding_home();
        cache_asset(&home, checkpoint);
        let driver = std::env::var("VK_DRIVER_FILES").ok();
        let driver_env: Vec<_> = driver
            .as_deref()
            .into_iter()
            .map(|path| ("VK_DRIVER_FILES", path))
            .collect();
        let start = |bin: &PathBuf| {
            TestServer::start(
                home.clone().with_installed_binary(bin.clone()),
                &["--http=false"],
                &driver_env,
            )
        };
        let mut seed = start(&cpu);
        let tail = "a!7#?% ".repeat(30)
            + "Smother burning cooking oil by sliding a metal lid over the skillet.";
        let mut names = BTreeMap::new();
        let mut insert = |server: &TestServer, doc: &str| {
            let result = run(server, &["write", doc]);
            let id = result["memory"]["id"].as_str().unwrap().to_owned();
            names.insert(id.clone(), doc.to_owned());
            id
        };
        let paraphrase_id = insert(&seed, PAIRS[0].0);
        let tail_id = insert(&seed, &tail);
        for (doc, _) in &PAIRS[1..] {
            insert(&seed, doc);
        }
        // Use different queries for active recall so the warm probes remain uncached.
        let targets = [
            (
                "paraphrase",
                "Where are the backup files from each evening kept?",
                paraphrase_id.as_str(),
                0,
            ),
            (
                "tail",
                "What is a safe way to extinguish a grease fire?",
                tail_id.as_str(),
                1,
            ),
        ];
        let backlog = BACKLOG;
        for n in 0..backlog {
            let topic = [
                "train schedules",
                "library books",
                "roof tiles",
                "ink cartridges",
                "tennis rackets",
                "storm drains",
                "boat repairs",
                "lunar craters",
            ][n % 8];
            let entry = format!("Catalog entry {n} describes {topic} in the reference guide.");
            insert(&seed, &entry);
        }
        assert!(seed.stop().success());
        let tokio = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let mut passes = vec![(&cpu, "cpu", "cpu")];
        if backend != "metal" {
            // Linux's llama-only binary has no accelerator. On Apple Silicon the
            // llama binary includes Metal; the CPU control must explicitly bypass it.
            passes.push((&cpu, "auto", "cpu"));
        }
        if let Some(bin) = &accelerator {
            passes.extend([
                (bin, "auto", backend.as_str()),
                // Restart without changing the backend or preference to check index reuse.
                (bin, "auto", backend.as_str()),
                (bin, "cpu", "cpu"),
            ]);
        }
        let mut baseline = None;
        let mut previous_generation = None;
        let mut previous_backend = None;
        let mut previous_index: Option<StoredIndex> = None;
        let mut problems = Vec::new();
        let mut cpu_too_slow = false;
        let mut verified_server = None;
        let db = home.path().join("memi.db");
        for (index, (bin, device, expected)) in passes.into_iter().enumerate() {
            if expected == "cpu" && cpu_too_slow {
                eprintln!("pass {index}: skipped CPU follow-up after the CPU indexing deadline");
                continue;
            }
            let backup =
                (expected == "cpu" && accelerator.is_some()).then(|| fs::read(&db).unwrap());
            let mut unchanged_backend = false;
            let mut measured_reindex = false;
            let start_load = Instant::now();
            config(&home, checkpoint, device, index == 0, 64);
            let mut server = start(bin);
            let pid = server.pid();
            let monitor = std::sync::atomic::AtomicBool::new(true);
            let (peak, timeout, pending_queries) = thread::scope(|scope| {
                let sampler = scope.spawn(|| {
                    let mut peak = None;
                    while monitor.load(std::sync::atomic::Ordering::Relaxed) {
                        if let Some(mib) = vram(pid) {
                            peak = peak.max(Some(mib));
                        }
                        thread::sleep(Duration::from_millis(100));
                    }
                    peak
                });
                // Catch the result before joining the sampler, including on an assertion failure.
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let ready = until(&server, Duration::from_secs(1200), false, |s| {
                        // The model can be ready before the probed generation is visible.
                        s["model_state"] == "ready" && s["dims"] == checkpoint.3
                    });
                    let observed_ready = Instant::now();
                    let cold = observed_ready.duration_since(start_load);
                    eprintln!(
                        "{} pass={index} requested={device} cold_ms={} ready={ready}",
                        checkpoint.0,
                        cold.as_millis()
                    );
                    if let Some(selected) = server
                        .stderr()
                        .lines()
                        .rfind(|line| line.contains("selected local embedding device"))
                    {
                        eprintln!("{selected}");
                    }
                    let actual = ready["backend"].as_str().unwrap();
                    assert_eq!(actual, expected, "pass {index}: {ready}");
                    assert_eq!(ready["model"], checkpoint.0);
                    assert_eq!(ready["requested_device"], device);
                    assert_eq!(ready["device"], if actual == "cpu" { "cpu" } else { "gpu" });
                    assert!(ready["endpoint"].is_null());
                    assert!(ready["fallback_reason"].is_null(), "{ready}");
                    let drained = |s: &Value| {
                        assert_eq!(
                            s["failed"],
                            0,
                            "indexing failed: {s}; server log: {}",
                            server.stderr()
                        );
                        s["pending"] == 0 && s["embedded"] == names.len()
                    };
                    let mut reused = false;
                    if let Some(prior) = previous_backend.as_deref() {
                        unchanged_backend = prior == actual;
                        if unchanged_backend {
                            wait_for_restart_reuse(&server, names.len());
                            reused = true;
                            if actual != "cpu" && actual == expected {
                                // Verify the restart before generating fresh device vectors. A
                                // snapshot of a reused CPU index cannot measure GPU equivalence.
                                assert_restart_reused(
                                    previous_index.as_ref().unwrap(),
                                    &tokio.block_on(stored_index(&home)),
                                    &server.stderr(),
                                );
                                let reindex = run(&server, &["embeddings", "reindex"]);
                                assert_eq!(reindex["queued"], names.len());
                                measured_reindex = true;
                            }
                        } else {
                            until(&server, Duration::from_secs(180), false, |s| {
                                let Some(kept) = switch_reuse(s, &server.stderr(), names.len())
                                else {
                                    return false;
                                };
                                reused = kept;
                                true
                            });
                            let log = server.stderr();
                            let decision = log
                                .lines()
                                .find(|line| line.contains("embedding backend comparison"))
                                .unwrap();
                            eprintln!("activation pass={index} {prior}->{actual} {decision}");
                            let old = previous_index.as_ref().unwrap();
                            let new = tokio.block_on(stored_index(&home));
                            assert_ne!(old.fingerprint, new.fingerprint);
                            if reused {
                                assert!(!rebuild_logged(&log), "{log}");
                                assert!(
                                    old.rows == new.rows,
                                    "activation changed retained vectors"
                                );
                            }
                        }
                    }
                    let mut rate = None;
                    let mut pending_queries = Vec::new();
                    if !reused || measured_reindex {
                        let (batch_start, at_start) = if measured_reindex {
                            (Instant::now(), status(&server))
                        } else {
                            (observed_ready, ready.clone())
                        };
                        let drain = thread::scope(|scope| {
                            let drain = scope.spawn(|| {
                                let end =
                                    poll_status(&server, Duration::from_secs(300), false, drained);
                                end.map(|end| (Instant::now(), end))
                            });
                            // Both targets were queued first. Wait for them, not the whole queue.
                            let has_targets = |s: &Value| s["embedded"].as_u64().unwrap() >= 2;
                            let before = if has_targets(&at_start) {
                                at_start["pending"].as_u64().unwrap()
                            } else {
                                until(&server, Duration::from_secs(180), false, has_targets)["pending"]
                                    .as_u64()
                                    .unwrap()
                            };
                            let queries = targets.map(|(label, query, id, min_chunk)| {
                                let server = &server;
                                scope.spawn(move || {
                                    let started = Instant::now();
                                    let reply = recall(server, "hybrid", query);
                                    let elapsed = started.elapsed();
                                    let state = status(server);
                                    let after = state["pending"].as_u64().unwrap();
                                    let hit = target_match(&reply, id, min_chunk);
                                    let degraded = &reply["degraded"];
                                    eprintln!(
                                        "active {label} pending={before}->{after} elapsed_ms={} hit_rank_chunk={hit:?} backend={} degraded={degraded}",
                                        elapsed.as_millis(), state["backend"]
                                    );
                                    let deadline = before > 0 && after > 0 && state["backend"] == expected
                                        && degraded.as_array().is_some_and(|signals| {
                                            signals.iter().any(|s| s["reason"] == "endpoint_timeout")
                                                && signals.iter().all(|s| matches!(s["reason"].as_str(), Some("endpoint_timeout" | "reembedding")))
                                        });
                                    (before == 0
                                        || after == 0
                                        || hit.is_none()
                                        || state["backend"] != expected
                                        || degraded.as_array().is_some_and(|signals| {
                                            signals.iter().any(|s| s["reason"] != "reembedding")
                                        }))
                                    .then(|| (deadline, format!("pass {index}: {label} active recall failed (pending {before}->{after}, hit_rank_chunk={hit:?}, backend={}, degraded={degraded})", state["backend"])))
                                })
                            });
                            // Repeat an existing write without adding inference demand.
                            let write = run(&server, &["--deadline", "1s", "write", PAIRS[0].0]);
                            assert_eq!(write["memory"]["id"], paraphrase_id);
                            let keyword = run(
                                &server,
                                &[
                                    "--deadline",
                                    "1s",
                                    "recall",
                                    "--mode",
                                    "keyword",
                                    "snapshot",
                                ],
                            );
                            assert!(!keyword["results"].as_array().unwrap().is_empty());
                            pending_queries
                                .extend(queries.into_iter().filter_map(|q| q.join().unwrap()));
                            drain.join().unwrap()
                        });
                        let (observed_drain, end) = match drain {
                            Ok(done) => done,
                            Err(state) => return (Some(state), pending_queries),
                        };
                        let elapsed = observed_drain.duration_since(batch_start);
                        let from = at_start["embedded"].as_u64().unwrap();
                        let to = end["embedded"].as_u64().unwrap();
                        // Work completed before the first ready observation is outside this interval.
                        rate = (to > from).then(|| (to - from) as f64 / elapsed.as_secs_f64());
                        eprintln!(
                            "reindex embedded={from}->{to} observed_ms={}",
                            elapsed.as_millis()
                        );
                    }
                    let mut ranks = Vec::new();
                    let mut hits = 0;
                    let warm = Instant::now();
                    for (doc, query) in PAIRS.into_iter().chain([(&*tail, TAIL_QUERY)]) {
                        let response = recall(&server, "semantic", query);
                        assert!(
                            response["degraded"].as_array().is_none_or(Vec::is_empty),
                            "{response}"
                        );
                        let ranked: Vec<_> = response["results"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .map(|r| names[r["id"].as_str().unwrap()].clone())
                            .collect();
                        hits += usize::from(ranked.iter().any(|name| name == doc));
                        ranks.push(ranked);
                    }
                    let warm = warm.elapsed() / 4;
                    let (generation, vectors) = tokio.block_on(snapshot(&home));
                    if let Some(prior) = previous_generation.replace(generation.clone()) {
                        assert_eq!(
                            prior == generation,
                            reused && !measured_reindex,
                            "coverage and generation disagree"
                        );
                    }
                    assert!(
                        vectors
                            .keys()
                            .any(|(doc, chunk)| doc == &tail && *chunk > 0)
                    );
                    let warm_status = status(&server);
                    assert_eq!(warm_status["dims"], checkpoint.3);
                    if warm_status["backend"] != expected {
                        problems.push(format!(
                            "pass {index}: expected {expected} after warm recall, got {warm_status}"
                        ));
                    }
                    for vector in vectors.values() {
                        let norm = vector.iter().map(|&v| f64::from(v).powi(2)).sum::<f64>();
                        assert_eq!(vector.len(), checkpoint.3);
                        assert!((norm - 1.0).abs() < 1e-5, "squared norm={norm}");
                    }
                    let tail_found = ranks.last().unwrap().contains(&tail);
                    eprintln!(
                        "warm_ms={} records_per_s={rate:?} paraphrase_at_5={}/3 tail_at_5={tail_found} prior_generation_reused={reused}",
                        warm.as_millis(),
                        hits - usize::from(tail_found)
                    );
                    if hits < 4 {
                        problems.push(format!(
                            "pass {index}: expected all four recall hits, got {hits}"
                        ));
                    }
                    if let Some((cpu_vectors, cpu_ranks)) = &baseline {
                        if actual == expected && actual != "cpu" && (!reused || measured_reindex) {
                            let same = cpu_ranks == &ranks;
                            if let Some((dot, delta)) = compare(cpu_vectors, &vectors) {
                                eprintln!(
                                    "compare fresh (diagnostic) chunks={} min_dot={dot:.8} max_delta={delta:.8} ranks_equal={same}",
                                    vectors.len()
                                );
                            } else {
                                eprintln!(
                                    "compare fresh (diagnostic) skipped: CPU and GPU vector shapes differ; ranks_equal={same}"
                                );
                            }
                        }
                    } else if actual == "cpu" && (!reused || measured_reindex) {
                        baseline = Some((vectors, ranks));
                    }
                    let (_, warm_rss) = ram(pid);
                    let warm_vram = vram(pid);
                    let idle = Instant::now();
                    let unloaded = until(&server, IDLE + Duration::from_secs(4), false, |s| {
                        s["model_state"] == "unloaded"
                    });
                    assert!(unloaded["device"].is_null());
                    let (hwm, idle_rss) = ram(pid);
                    let mut idle_vram = vram(pid);
                    let unload_elapsed = idle.elapsed();
                    // NVIDIA's per-process counter need not update in the same poll as
                    // model_state. The residual driver context can outlive the model.
                    if actual == "vulkan"
                        && let Some(warm_vram) = warm_vram
                    {
                        while idle_vram.is_some_and(|mib| mib >= warm_vram)
                            && idle.elapsed() < IDLE + Duration::from_secs(4)
                        {
                            thread::sleep(Duration::from_millis(100));
                            idle_vram = vram(pid);
                        }
                        if idle_vram.is_none_or(|mib| mib >= warm_vram) {
                            problems.push(format!(
                                "pass {index}: no Vulkan memory decrease observed after unload"
                            ));
                        }
                    }
                    eprintln!(
                        "idle_ms={} ram_kib={hwm:?}/{warm_rss:?}/{idle_rss:?} vram_mib={warm_vram:?}->{idle_vram:?}",
                        unload_elapsed.as_millis()
                    );
                    (None, pending_queries)
                }));
                monitor.store(false, std::sync::atomic::Ordering::Relaxed);
                let peak = sampler.join().unwrap();
                eprintln!("peak_vram_mib={peak:?}");
                let (timeout, pending_queries) =
                    result.unwrap_or_else(|panic| std::panic::resume_unwind(panic));
                (peak, timeout, pending_queries)
            });
            if expected == "vulkan" && peak == Some(0) {
                problems.push(format!("pass {index}: no per-PID Vulkan allocations"));
            }
            if expected == "cpu" && peak.unwrap_or_default() != 0 {
                problems.push(format!("pass {index}: CPU run allocated GPU memory"));
            }
            assert!(server.stop().success(), "{}", server.stderr());
            if let Some(state) = timeout {
                assert!(
                    restore_after_cpu_timeout(expected, &state, backup.as_deref(), &db),
                    "indexing timed out: {state}; server log: {}",
                    server.stderr()
                );
                eprintln!(
                    "pass {index}: CPU indexing exceeded 300s, remaining work not verified: {state}"
                );
                // The query budget is also a latency measurement. Only disregard
                // its expiry on this already unverified CPU pass, not other errors.
                problems.extend(
                    pending_queries
                        .into_iter()
                        .filter_map(|(deadline, problem)| (!deadline).then_some(problem)),
                );
                cpu_too_slow = true;
                continue;
            }
            problems.extend(pending_queries.into_iter().map(|(_, problem)| problem));
            verified_server = Some((bin, device, expected));
            previous_backend = Some(expected.to_owned());
            let stored = tokio.block_on(stored_index(&home));
            if unchanged_backend && !measured_reindex {
                assert_restart_reused(previous_index.as_ref().unwrap(), &stored, &server.stderr());
            }
            previous_index = Some(stored);
        }

        let (last_bin, last_device, last_backend) = verified_server.expect("no verified backend");
        let before = tokio.block_on(snapshot(&home));
        config(&home, checkpoint, last_device, false, 1);
        let mut rejected = start(last_bin);
        let failed = until(&rejected, Duration::from_secs(180), true, |s| {
            s["model_state"] == "failed"
        });
        eprintln!("rejected replacement: {failed}");
        assert!(
            !recall(&rejected, "keyword", "snapshot")["results"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        let semantic = rejected
            .home
            .run_bounded(
                &["recall", "--mode", "semantic", "snapshot"],
                Duration::from_secs(5),
            )
            .unwrap();
        assert_eq!(semantic.status.code(), Some(2));
        assert!(rejected.stop().success());
        assert_eq!(
            before,
            tokio.block_on(snapshot(&home)),
            "a failed probe replaced the existing vectors"
        );
        config(&home, checkpoint, last_device, false, 64);
        let mut restored = start(last_bin);
        wait_for_restart_reuse(&restored, names.len());
        until(&restored, IDLE + Duration::from_secs(4), false, |s| {
            s["model_state"] == "unloaded"
        });
        assert!(restored.stop().success());
        assert_restart_reused(
            previous_index.as_ref().unwrap(),
            &tokio.block_on(stored_index(&home)),
            &restored.stderr(),
        );
        assert_eq!(
            before,
            tokio.block_on(snapshot(&home)),
            "the original configuration did not reuse its vectors"
        );
        if checkpoint == GEMMA {
            cache_asset(&home, GEMMA_Q8);
            config(&home, GEMMA_Q8, last_device, false, 64);
            let mut switched = start(last_bin);
            until(&switched, Duration::from_secs(300), false, |s| {
                s["backend"] == last_backend
                    && s["fallback_reason"].is_null()
                    && s["pending"] == 0
                    && s["embedded"] == names.len()
            });
            until(&switched, IDLE + Duration::from_secs(4), false, |s| {
                s["model_state"] == "unloaded"
            });
            assert!(switched.stop().success());
            let log = switched.stderr();
            assert!(rebuild_logged(&log), "{log}");
            assert!(!log.contains("embedding backend comparison"), "{log}");
            let after = tokio.block_on(snapshot(&home));
            assert_ne!(before.0, after.0);
            eprintln!("BF16 to Q8_0 rebuilt without a backend comparison");
        }
        assert!(problems.is_empty(), "{}", problems.join("\n"));
    }
}
