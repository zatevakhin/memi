#[path = "support/fake_embedder.rs"]
mod fake_embedder;
#[path = "support/server.rs"]
mod server;

use fake_embedder::{FakeEmbedder, vector};
use memi::{
    config::EmbeddingConfig,
    embed::{EmbedClient, Settings},
};
use server::TestHome;

fn configuration(fake: &FakeEmbedder, preset: &str) -> EmbeddingConfig {
    EmbeddingConfig {
        preset: Some(preset.into()),
        url: Some(fake.url.clone()),
        ..Default::default()
    }
}

fn client(fake: &FakeEmbedder, preset: &str) -> EmbedClient {
    EmbedClient::new(Settings::resolve(&configuration(fake, preset)).unwrap()).unwrap()
}

#[tokio::test]
async fn request_shape() {
    let fake = FakeEmbedder::start();
    let (_server, _) = embed_two(&fake);
    let requests = fake.requests();
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[1].model, "embeddinggemma-2");
    assert_eq!(
        requests[1].input,
        ["title: none | text: car", "title: none | text: postgres"]
    );
    assert_eq!(requests[1].encoding_format, "float");
}

#[tokio::test]
async fn out_of_order_response() {
    let fake = FakeEmbedder::start();
    fake.configure(|b| b.reverse_indexes = true);
    let (server, ids) = embed_two(&fake);
    for (query, id) in ["car", "postgres"].into_iter().zip(ids) {
        let result = server.ok(&["recall", "--mode", "semantic", "--limit", "1", query]);
        assert_eq!(result["results"][0]["id"], id);
    }
}

fn embed_two(fake: &FakeEmbedder) -> (server::TestServer, [String; 2]) {
    let home = TestHome::new();
    let mut prior = server::TestServer::start(home.clone(), &[], &[]);
    let ids = ["car", "postgres"].map(|text| {
        prior.ok(&["write", text])["memory"]["id"]
            .as_str()
            .unwrap()
            .to_owned()
    });
    assert!(prior.stop().success());
    home.embedding_config(&format!("{}/", fake.url), "");
    let server = server::TestServer::start(home, &[], &[]);
    for id in &ids {
        server.wait_embedding(id, "embedded");
    }
    (server, ids)
}

#[tokio::test]
async fn key_is_redacted() {
    const CHILD: &str = "MEMI_TEST_EMBEDDING_REDACTION_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let home = TestHome::new();
        let fake = FakeEmbedder::start();
        home.embedding_config(&fake.url, "api_key_env = 'MEMI_TEST_KEY'");
        let server = server::TestServer::start(home.clone(), &[], &[("MEMI_TEST_KEY", "s3cret")]);
        fake.configure(|b| {
            b.errors
                .push_back((400, "invalid model for Bearer s3cret".into()))
        });
        let doctor = server.run(&["doctor"]);
        server::fault(&doctor, 3, "doctor_failed");
        assert!(!String::from_utf8_lossy(&doctor.stdout).contains("s3cret"));
        assert!(!String::from_utf8_lossy(&doctor.stderr).contains("s3cret"));
        assert!(
            server::value(&doctor)["checks"]["endpoint"]["details"]["message"]
                .as_str()
                .unwrap()
                .contains("[redacted]")
        );
        assert_eq!(
            fake.requests()[0].authorization.as_deref(),
            Some("Bearer s3cret")
        );
        let output = tokio::time::timeout(
            std::time::Duration::from_secs(5),
            tokio::process::Command::from(home.command(&["config", "show"]))
                .env("MEMI_TEST_KEY", "s3cret")
                .kill_on_drop(true)
                .output(),
        )
        .await
        .unwrap()
        .unwrap();
        assert!(output.status.success());
        assert!(!String::from_utf8_lossy(&output.stdout).contains("s3cret"));
        assert!(!String::from_utf8_lossy(&output.stderr).contains("s3cret"));
        let output = tokio::time::timeout(
            std::time::Duration::from_secs(5),
            tokio::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "key_is_redacted"])
                .env(CHILD, "1")
                .env("MEMI_TEST_KEY", "s3cret")
                .kill_on_drop(true)
                .output(),
        )
        .await
        .unwrap()
        .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stdout)
        );
        return;
    }
    let fake = FakeEmbedder::start();
    fake.configure(|b| {
        b.errors
            .push_back((400, "invalid model for Bearer s3cret".into()))
    });
    let mut config = configuration(&fake, "plain");
    config.api_key_env = Some("MEMI_TEST_KEY".into());
    let embed = EmbedClient::new(Settings::resolve(&config).unwrap()).unwrap();
    let error = embed.probe().await.unwrap_err();
    assert!(error.message.contains("[redacted]"));
    assert!(!error.message.contains("s3cret"));
    assert_eq!(
        fake.requests()[0].authorization.as_deref(),
        Some("Bearer s3cret")
    );
}

async fn capture_templates(
    preset: &str,
    title: Option<&str>,
    text: &str,
    query: &str,
) -> Vec<String> {
    let fake = FakeEmbedder::start();
    let home = TestHome::new();
    std::fs::write(
        home.path().join("config.toml"),
        format!("[embedding]\npreset='{preset}'\nurl='{}'", fake.url),
    )
    .unwrap();
    let server = server::TestServer::start(home, &[], &[]);
    let mut args = vec!["write", text];
    if let Some(title) = title {
        args.extend(["--summary", title]);
    }
    let result = server.ok(&args);
    server.wait_embedding(result["memory"]["id"].as_str().unwrap(), "embedded");
    server.ok(&["recall", query]);
    let requests = fake.requests();
    assert_eq!(requests.len(), 3); // Probe, document, query.
    vec![requests[1].input[0].clone(), requests[2].input[0].clone()]
}

#[tokio::test]
async fn embeddinggemma_2_document_input() {
    assert_eq!(
        capture_templates(
            "embeddinggemma-2",
            Some("Prefs"),
            "User likes terse answers",
            "x"
        )
        .await[0],
        "title: Prefs | text: User likes terse answers"
    );
}

#[tokio::test]
async fn defaulted_summary_uses_no_title() {
    assert_eq!(
        capture_templates("embeddinggemma-2", None, "Remember this", "x").await[0],
        "title: none | text: Remember this"
    );
}

#[tokio::test]
async fn embeddinggemma_2_query_input() {
    assert_eq!(
        capture_templates("embeddinggemma-2", None, "x", "deploy days").await[1],
        "task: search result | query: deploy days"
    );
}

#[tokio::test]
async fn embeddinggemma_1_uses_the_same_templates() {
    assert_eq!(
        capture_templates("embeddinggemma", Some("Prefs"), "note", "deploy days").await,
        [
            "title: Prefs | text: note",
            "task: search result | query: deploy days"
        ]
    );
}

#[tokio::test]
async fn nomic_prefixes() {
    assert_eq!(
        capture_templates("nomic-embed-text", None, "x", "y").await,
        ["search_document: x", "search_query: y"]
    );
}

#[tokio::test]
async fn qwen3_instruction() {
    assert_eq!(
        capture_templates("qwen3-embedding", None, "x", "y").await,
        [
            "x",
            "Instruct: Given a question, retrieve memories that answer it\nQuery: y"
        ]
    );
}

#[tokio::test]
async fn plain_preset() {
    assert_eq!(capture_templates("plain", None, "x", "y").await, ["x", "y"]);
}

#[tokio::test]
async fn _768_truncated_to_256() {
    let fake = FakeEmbedder::start();
    let home = TestHome::new();
    home.embedding_config(&fake.url, "dims = 256");
    let mut server = server::TestServer::start(home.clone(), &[], &[]);
    let id = remember(&server, "car");
    server.wait_embedding(&id, "embedded");
    assert_eq!(fake.requests().len(), 2);
    assert!(server.stop().success());
    let store = memi::store::Store::open(&home.path().join("memi.db")).unwrap();
    let blob: Vec<u8> = tokio::time::timeout(
        std::time::Duration::from_secs(2),
        store.read(|conn| {
            Ok(conn.query_row("SELECT embedding FROM memory_vectors", [], |r| r.get(0))?)
        }),
    )
    .await
    .unwrap()
    .unwrap();
    store.close().await.unwrap();
    let truncated: Vec<_> = blob
        .as_chunks::<4>()
        .0
        .iter()
        .map(|x| f32::from_ne_bytes(*x))
        .collect();
    let native = vector("car", 768);
    let expected_norm = native[..256].iter().map(|x| x * x).sum::<f32>().sqrt();
    assert_eq!(truncated.len(), 256);
    let norm = truncated.iter().map(|x| x * x).sum::<f32>().sqrt();
    assert!((norm - 1.0).abs() <= 1e-6);
    for (actual, native) in truncated.iter().zip(native) {
        assert!((actual - native / expected_norm).abs() <= 1e-6);
    }
    assert_eq!(
        client(&fake, "plain")
            .settings
            .check_dimension(256, 768)
            .unwrap_err()
            .code,
        "dimension_mismatch"
    );
}

fn remember(server: &server::TestServer, text: &str) -> String {
    let memory = server.ok(&["write", text])["memory"].clone();
    assert_eq!(memory["embedding"]["state"], "pending");
    memory["id"].as_str().unwrap().into()
}

#[test]
fn endpoint_down_during_a_write() {
    let home = TestHome::new();
    let fake = FakeEmbedder::start();
    home.embedding_config(&fake.url, "");
    drop(fake);
    let server = server::TestServer::start(home, &[], &[]);
    remember(&server, "x");
}

#[cfg(feature = "lua")]
#[test]
fn lua_only_queues_embeddings_for_durable_records() {
    let home = TestHome::new();
    let fake = FakeEmbedder::start();
    home.embedding_config(&fake.url, "\n[lua]\nenabled = true\n");
    let server = server::TestServer::start(home, &[], &[]);
    let path = server.home.path().join("script.lua");
    let write = "local row=memi.write({text='a lua record',idempotency_key='key'}).memory;";
    std::fs::write(&path, format!("{write} return row.id")).unwrap();
    let eval = |mode| {
        server.ok(&[
            "--scope",
            "global",
            "lua",
            "eval",
            mode,
            "--in",
            path.to_str().unwrap(),
        ])
    };
    assert_eq!(eval("--dry-run")["committed"], false);
    std::fs::write(
        &path,
        format!("{write} pcall(memi.recall, {{query='not allowed'}}); return row.id"),
    )
    .unwrap();
    let result = server.run(&[
        "--scope",
        "global",
        "lua",
        "eval",
        "--write",
        "--in",
        path.to_str().unwrap(),
    ]);
    server::fault(&result, 1, "invalid_argument");
    assert_eq!(server.ok(&["query"])["items"], serde_json::json!([]));
    assert!(fake.requests().is_empty());
    std::fs::write(&path, format!("{write} return row.id")).unwrap();
    let commit = eval("--write");
    let id = commit["value"].as_str().unwrap();
    server.wait_embedding(id, "embedded");
    std::fs::write(
        &path,
        format!("return #memi.similar({{id='{id}'}}).results"),
    )
    .unwrap();
    assert_eq!(eval("--dry-run")["value"], 0);
    let inputs = fake
        .requests()
        .into_iter()
        .flat_map(|request| request.input)
        .collect::<Vec<_>>();
    assert_eq!(
        inputs
            .iter()
            .filter(|input| input.contains("a lua record"))
            .count(),
        1
    );
    assert!(inputs.iter().all(|input| !input.contains("not allowed")));
}

#[test]
fn slow_endpoint_does_not_slow_writes() {
    let home = TestHome::new();
    let fake = FakeEmbedder::start();
    fake.configure(|b| b.latency = std::time::Duration::from_secs(5));
    home.embedding_config(&fake.url, "");
    let server = server::TestServer::start(home, &[], &[]);
    let start = std::time::Instant::now();
    remember(&server, "x");
    assert!(start.elapsed() < std::time::Duration::from_secs(1));
}

#[test]
fn no_embedding_configured() {
    let server = server::TestServer::new();
    let result = server.ok(&["write", "postgres"]);
    assert_eq!(result["memory"]["embedding"]["state"], "disabled");
    assert_eq!(
        server.ok(&["recall", "--mode", "keyword", "postgres"])["results"][0]["id"],
        result["memory"]["id"]
    );
}

#[test]
fn summary_set_to_the_same_title() {
    let home = TestHome::new();
    let fake = FakeEmbedder::start();
    home.embedding_config(&fake.url, "");
    let server = server::TestServer::start(home, &[], &[]);
    let result = server.ok(&["write", "--summary", "Title", "test document"]);
    let id = result["memory"]["id"].as_str().unwrap();
    server.wait_embedding(id, "embedded");
    let count = fake.requests().len();
    for args in [["--topic", "example"], ["--summary", "Title"]] {
        assert_eq!(
            server.ok(&["write", "--id", id, args[0], args[1]])["memory"]["embedding"]["state"],
            "embedded"
        );
    }
    assert_eq!(fake.requests().len(), count);
}

#[test]
fn pending_memory_is_embedded_without_further_commands() {
    let home = TestHome::new();
    let fake = FakeEmbedder::start();
    home.embedding_config(&fake.url, "");
    let server = server::TestServer::start(home, &[], &[]);
    let id = remember(&server, "x");
    assert_eq!(server.wait_embedding(&id, "embedded")["chunks"], 1);
}

#[test]
fn batch_size_is_respected() {
    let home = TestHome::new();
    let fake = FakeEmbedder::start();
    let mut prior = server::TestServer::start(home.clone(), &[], &[]);
    let ids: Vec<_> = (0..40)
        .map(|i| {
            prior.ok(&["write", &format!("item {i}")])["memory"]["id"]
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect();
    assert!(prior.stop().success());
    home.embedding_config(&fake.url, "batch_size = 16");
    let server = server::TestServer::start(home, &[], &[]);
    for id in ids {
        server.wait_embedding(&id, "embedded");
    }
    let requests = fake.requests();
    assert!(requests.iter().all(|r| r.input.len() <= 16));
    assert_eq!(
        requests
            .iter()
            .skip(1)
            .map(|r| r.input.len())
            .sum::<usize>(),
        40
    );
    assert!(requests.iter().any(|r| r.input.len() == 16));
}

#[test]
fn pending_work_survives_a_stop() {
    let home = TestHome::new();
    let fake = FakeEmbedder::start();
    fake.configure(|b| {
        b.errors
            .extend(std::iter::repeat_n((503, "down".into()), 16))
    });
    home.embedding_config(&fake.url, "");
    let mut server = server::TestServer::start(home.clone(), &[], &[]);
    let ids: Vec<_> = (0..5)
        .map(|i| remember(&server, &format!("resume {i}")))
        .collect();
    assert!(server.stop().success());
    fake.configure(|b| b.errors.clear());
    let server = server::TestServer::start(home, &[], &[]);
    for id in ids {
        server.wait_embedding(&id, "embedded");
    }
}

#[test]
fn embedding_completion() {
    let home = TestHome::new();
    let fake = FakeEmbedder::start();
    home.embedding_config(&fake.url, "");
    let server = server::TestServer::start(home, &[], &[]);
    let id = remember(&server, "eventful memory");
    server.wait_embedding(&id, "embedded");
    let result = server.ok(&["events", "--kind", "embedding.completed"]);
    let event = &result["events"][0];
    assert_eq!(event["ids"], serde_json::json!([id]));
    assert_eq!(event["data"]["model"], "embeddinggemma-2");
}

#[test]
fn two_server_errors_then_success() {
    let home = TestHome::new();
    let fake = FakeEmbedder::start();
    fake.configure(|b| {
        b.errors
            .extend([(503, "busy".into()), (503, "busy".into())])
    });
    home.embedding_config(&fake.url, "");
    let server = server::TestServer::start(home, &[], &[("MEMI_TEST_SCALE", "0.01")]);
    let id = remember(&server, "retry me");
    assert_eq!(server.wait_embedding(&id, "embedded")["attempts"], 3);
}

#[test]
fn client_error_is_permanent() {
    let home = TestHome::new();
    let fake = FakeEmbedder::start();
    fake.configure(|b| b.errors.push_back((400, "invalid model".into())));
    home.embedding_config(&fake.url, "");
    let server = server::TestServer::start(home, &[], &[]);
    let id = remember(&server, "bad model");
    let embedding = server.wait_embedding(&id, "failed");
    assert_eq!(embedding["error"]["message"], "invalid model");
    assert_eq!(embedding["attempts"], 1);
    assert_eq!(fake.requests().len(), 1);
}

#[test]
fn failed_memories_are_retried_on_request() {
    let home = TestHome::new();
    let fake = FakeEmbedder::start();
    fake.configure(|b| {
        b.errors
            .extend([(400, "invalid model".into()), (400, "invalid model".into())])
    });
    home.embedding_config(&fake.url, "");
    let server = server::TestServer::start(home, &[], &[]);
    let first = remember(&server, "retry all");
    server.wait_embedding(&first, "failed");
    let second = remember(&server, "retry individually");
    server.wait_embedding(&second, "failed");
    assert_eq!(server.ok(&["embeddings", "retry", &second])["queued"], 1);
    assert_eq!(server.wait_embedding(&second, "embedded")["attempts"], 1);
    assert_eq!(server.ok(&["embeddings", "retry", "--failed"])["queued"], 1);
    assert_eq!(server.wait_embedding(&first, "embedded")["attempts"], 1);
}

#[test]
fn llama_cpp_batch_limit() {
    let home = TestHome::new();
    let fake = FakeEmbedder::start();
    fake.configure(|b| b.too_large = Some("title: none | text: ".len() + 750));
    home.embedding_config(&fake.url, "");
    let server = server::TestServer::start(home, &[], &[]);
    let id = remember(&server, &"x".repeat(1500));
    let embedding = server.wait_embedding(&id, "embedded");
    assert_eq!(embedding["chunks"], 3);
    let requests = fake.requests();
    assert_eq!(
        requests[1].input[0]
            .strip_prefix("title: none | text: ")
            .unwrap()
            .len(),
        1500
    );
    assert!(
        requests
            .iter()
            .skip(2)
            .flat_map(|r| &r.input)
            .all(|item| item.strip_prefix("title: none | text: ").unwrap().len() <= 750)
    );
}

#[test]
fn model_swapped_behind_the_endpoint() {
    let home = TestHome::new();
    let fake = FakeEmbedder::start();
    home.embedding_config(&fake.url, "");
    let server = server::TestServer::start(home, &[], &[]);
    let old = remember(&server, "before swap");
    server.wait_embedding(&old, "embedded");
    fake.configure(|b| b.dimensions = Some(1024));
    let new = remember(&server, "after swap");
    let embedding = server.wait_embedding(&new, "failed");
    assert_eq!(embedding["error"]["code"], "dimension_mismatch");
    assert_eq!(
        embedding["error"]["message"],
        "expected 768 dimensions, received 1024"
    );
    let output = server.run(&["doctor"]);
    server::fault(&output, 3, "doctor_failed");
    let report = server::value(&output);
    let dimension = &report["checks"]["dimension"];
    assert_eq!(report["checks"]["endpoint"]["status"], "ok");
    assert_eq!(dimension["status"], "fail");
    assert_eq!(dimension["details"]["code"], "dimension_mismatch");
    assert_eq!(
        dimension["details"]["details"],
        serde_json::json!({"expected":768,"received":1024})
    );
}

fn remember_many(server: &server::TestServer, n: usize) -> Vec<String> {
    (0..n)
        .map(|i| {
            server.ok(&["write", &format!("postgres item {i}")])["memory"]["id"]
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect()
}

#[test]
fn first_configuration_queues_everything() {
    let home = TestHome::new();
    let mut prior = server::TestServer::start(home.clone(), &[], &[]);
    let ids = remember_many(&prior, 5);
    assert!(prior.stop().success());
    let fake = FakeEmbedder::start();
    fake.configure(|b| b.latency = std::time::Duration::from_millis(300));
    home.embedding_config(&fake.url, "");
    let server = server::TestServer::start(home, &[], &[]);
    assert_eq!(server.ok(&["embeddings", "status"])["pending"], 5);
    for id in ids {
        server.wait_embedding(&id, "embedded");
    }
}

#[test]
fn model_change_re_embeds_in_place() {
    let home = TestHome::new();
    let fake = FakeEmbedder::start();
    home.embedding_config(&fake.url, "");
    let mut prior = server::TestServer::start(home.clone(), &[], &[]);
    let ids = remember_many(&prior, 100);
    for id in &ids {
        prior.wait_embedding(id, "embedded");
    }
    assert!(prior.stop().success());
    std::fs::write(
        home.path().join("config.toml"),
        format!(
            "[embedding]\npreset='qwen3-embedding'\nurl='{}'\ndims=1024",
            fake.url
        ),
    )
    .unwrap();
    fake.configure(|b| {
        b.dimensions = Some(1024);
        b.latency = std::time::Duration::from_millis(125);
    });
    let server = server::TestServer::start(home, &[], &[]);
    let status = server.ok(&["embeddings", "status"]);
    assert_eq!(status["pending"], 100);
    assert_eq!(status["embedded"], 0);
    assert_eq!(status["dims"], 1024);
    assert_eq!(status["model"], "qwen3-embedding");
    for id in ids {
        server.wait_embedding(&id, "embedded");
    }
    assert_eq!(server.ok(&["embeddings", "status"])["embedded"], 100);
}

#[test]
fn recall_during_re_embedding() {
    use std::time::{Duration, Instant};
    let home = TestHome::new();
    let fake = FakeEmbedder::start();
    home.embedding_config(&fake.url, "");
    let mut prior = server::TestServer::start(home.clone(), &[], &[]);
    let ids = remember_many(&prior, 100);
    for id in &ids {
        prior.wait_embedding(id, "embedded");
    }
    assert!(prior.stop().success());
    std::fs::write(
        home.path().join("config.toml"),
        format!(
            "[embedding]\npreset='qwen3-embedding'\nurl='{}'\ndims=1024\nbatch_size=10",
            fake.url
        ),
    )
    .unwrap();
    fake.configure(|b| {
        b.dimensions = Some(1024);
        b.latency = Duration::from_millis(150);
    });
    let server = server::TestServer::start(home, &[], &[]);
    let until = Instant::now() + Duration::from_secs(8);
    loop {
        let count = server.ok(&["embeddings", "status"])["embedded"]
            .as_i64()
            .unwrap();
        if count == 40 {
            break;
        }
        assert!(
            Instant::now() < until && count < 40,
            "missed 40 embedded memories: {count}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    let result = server.ok(&["recall", "--limit", "100", "postgres"]);
    // Review regression (D9): semantic mode reports re-embedding too.
    let semantic = server.ok(&["recall", "--mode", "semantic", "postgres"]);
    assert_eq!(
        result["degraded"],
        serde_json::json!([{"signal":"semantic","reason":"reembedding"}])
    );
    assert_eq!(semantic["degraded"], result["degraded"]);
    let results = result["results"].as_array().unwrap();
    assert_eq!(results.len(), 100);
    assert!(
        results
            .iter()
            .any(|r| r["matched_by"] == serde_json::json!(["keyword"]))
    );
    assert!(results.iter().any(|r| {
        r["matched_by"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s == "semantic")
    }));
}

#[test]
fn forced_re_embed() {
    let home = TestHome::new();
    let fake = FakeEmbedder::start();
    home.embedding_config(&fake.url, "");
    let server = server::TestServer::start(home, &[], &[]);
    let ids = remember_many(&server, 50);
    for id in &ids {
        server.wait_embedding(id, "embedded");
    }
    let before = fake.requests().len();
    // Reindex must return while the fake embedder is still holding every response.
    let gate = tokio_util::sync::CancellationToken::new();
    fake.configure(|b| b.response_gate = Some(gate.clone()));
    let release_responses = gate.drop_guard();
    assert_eq!(
        server.ok(&["--deadline", "5s", "embeddings", "reindex"])["queued"],
        50
    );
    assert_eq!(server.ok(&["embeddings", "status"])["pending"], 50);
    drop(release_responses);
    for id in &ids {
        server.wait_embedding(id, "embedded");
    }
    assert_eq!(
        fake.requests()
            .iter()
            .skip(before)
            .map(|r| r.input.len())
            .sum::<usize>(),
        50
    );
    // Review regression: a memory forgotten across a reindex is queued again when restored.
    fake.configure(|b| b.response_gate = None);
    let forgotten = &ids[0];
    server.ok(&["maintenance", "forget", forgotten]);
    assert_eq!(server.ok(&["embeddings", "reindex"])["queued"], 49);
    let restored = server.ok(&["maintenance", "restore", forgotten]);
    assert_eq!(restored["memories"][0]["embedding"]["state"], "pending");
    server.wait_embedding(forgotten, "embedded");
}

#[test]
fn open_circuit_skips_the_network() {
    let home = TestHome::new();
    let fake = FakeEmbedder::start();
    fake.configure(|b| {
        b.errors
            .extend(std::iter::repeat_n((400, "unavailable".into()), 3))
    });
    home.embedding_config(&fake.url, "");
    let server = server::TestServer::start(home, &[], &[]);
    for n in 0..3 {
        let id = remember(&server, &format!("failure {n}"));
        server.wait_embedding(&id, "failed");
    }
    assert_eq!(fake.requests().len(), 3);
    assert_eq!(server.ok(&["embeddings", "status"])["circuit"], "open");
    let result = server.ok(&["recall", "failure"]);
    assert_eq!(result["degraded"][0]["signal"], "semantic");
    assert_eq!(result["degraded"][0]["reason"], "circuit_open");
    assert!((1..=30_000).contains(&result["degraded"][0]["retry_after_ms"].as_u64().unwrap()));
    assert_eq!(fake.requests().len(), 3);
}

#[test]
fn status_after_failures() {
    let home = TestHome::new();
    let fake = FakeEmbedder::start();
    home.embedding_config(&fake.url, "");
    let server = server::TestServer::start(home, &[], &[]);
    for id in remember_many(&server, 10) {
        server.wait_embedding(&id, "embedded");
    }
    fake.configure(|b| b.errors.push_back((400, "invalid model".into())));
    let id = remember(&server, "forced failure");
    server.wait_embedding(&id, "failed");
    fake.configure(|b| b.latency = std::time::Duration::from_secs(2));
    remember(&server, "pending one");
    remember(&server, "pending two");
    let status = server.ok(&["embeddings", "status"]);
    assert_eq!(status["embedded"], 10);
    assert_eq!(status["pending"], 2);
    assert_eq!(status["failed"], 1);
    assert_eq!(status["last_error"]["message"], "invalid model");
}

#[test]
fn persisted_privacy_omits_failed_embedding_counts_and_errors() {
    let home = TestHome::new();
    let fake = FakeEmbedder::start();
    home.embedding_config(&fake.url, "");
    let server = server::TestServer::start(home, &[], &[]);
    fake.configure(|b| {
        b.errors
            .push_back((400, "fixture omitted embedding error".into()))
    });
    let hidden = server.ok(&[
        "write",
        "--scope",
        "hidden",
        "fixture failed record",
        "--topic",
        "hidden-topic",
    ]);
    let id = hidden["memory"]["id"].as_str().unwrap();
    server.wait_embedding(id, "failed");
    server.ok(&[
        "maintenance",
        "describe-scope",
        "hidden",
        "--privacy",
        "confidential",
    ]);

    for level in ["normal", "private"] {
        let stats = server.ok(&["stats", "--privacy", level]);
        assert_eq!(stats["embedding"]["failed"], 0);
        assert_eq!(stats["total"], 0);
        let status = server.ok(&["embeddings", "status", "--privacy", level]);
        assert_eq!(status["failed"], 0);
        assert!(status["last_error"].is_null());
        assert_eq!(
            status["warnings"][0]["counts"],
            serde_json::json!({"confidential": 1})
        );
        let doctor = server.ok(&["doctor", "--privacy", level]);
        assert_eq!(doctor["checks"]["embeddings"]["details"]["failed"], 0);
        assert!(
            !doctor
                .to_string()
                .contains("fixture omitted embedding error")
        );
        assert_eq!(
            server.ok(&["wait", "--pending", "--privacy", level])["failed"],
            0
        );
    }
    let status = server.ok(&["server", "status"]);
    assert_eq!(status["embedding"]["failed"], 0);
    let url = format!("http://{}", status["http"]["address"].as_str().unwrap());
    let local = server.ok(&["server", "status", "--privacy", "confidential"]);
    let http = server.ok(&[
        "--url",
        &url,
        "server",
        "status",
        "--privacy",
        "confidential",
    ]);
    assert_eq!(local["embedding"]["failed"], 1);
    assert_eq!(local["embedding"]["failed"], http["embedding"]["failed"]);
    assert_eq!(local["warnings"], http["warnings"]);
    assert_eq!(
        server.ok(&["embeddings", "status", "--privacy", "confidential"])["failed"],
        1
    );
    assert_eq!(
        server.ok(&["stats", "--scope", "hidden"])["embedding"]["failed"],
        1
    );
}

#[test]
fn partial_replace_rebuilds_only_replaced_vectors_and_duplicates() {
    use serde_json::Value;

    let home = TestHome::new();
    let fake = FakeEmbedder::start();
    let old_text = "orchard apricots";
    let new_text = "meadow violets";
    let peer_text = "grove chestnuts";
    let axis = |coordinate| {
        let mut v = vec![0.0; 768];
        v[coordinate] = 1.0;
        v
    };
    fake.configure(|b| {
        let mut peer = axis(0);
        peer[0] = 0.95;
        peer[1] = (1.0_f32 - 0.95_f32.powi(2)).sqrt();
        for (text, vector) in [(old_text, axis(0)), (new_text, axis(2)), (peer_text, peer)] {
            b.vectors
                .insert(format!("title: none | text: {text}"), vector);
        }
        b.vectors
            .insert(format!("task: search result | query: {new_text}"), axis(2));
    });
    home.embedding_config(&fake.url, "");
    let server = server::TestServer::start(home, &[], &[]);
    let id = remember(&server, old_text);
    server.wait_embedding(&id, "embedded");
    let peer = remember(&server, peer_text);
    server.wait_embedding(&peer, "embedded");
    let get = |id| server.ok(&["--no-touch", "get", id])["memories"][0].clone();
    assert_eq!(get(&id)["near_duplicates"][0]["id"], peer);
    let export = || {
        let output = server.run(&["export", "--include-vectors", "--scope", "global"]);
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .collect::<Vec<_>>()
    };
    let before = export();
    assert_eq!(before[0]["partial"], true);
    let vector_rows = |rows: &[Value]| {
        rows.iter()
            .filter(|row| row["type"] == "vectors")
            .cloned()
            .collect::<Vec<_>>()
    };
    let before_vectors = vector_rows(&before);
    assert_eq!(before_vectors.len(), 2);
    let mut incoming = before
        .iter()
        .find(|row| row["type"] == "memory" && row["id"] == id)
        .unwrap()
        .clone();
    incoming["text"] = Value::String(new_text.into());
    incoming["summary"] = Value::String(new_text.into());
    let peer_memory = before
        .iter()
        .find(|row| row["type"] == "memory" && row["id"] == peer)
        .unwrap();
    let gate = tokio_util::sync::CancellationToken::new();
    fake.configure(|b| b.response_gate = Some(gate.clone()));
    let release_responses = gate.drop_guard();
    std::fs::write(
        server.home.path().join("partial.jsonl"),
        format!("{}\n{incoming}\n", before[0]),
    )
    .unwrap();
    let result = server.ok(&[
        "import",
        "--in",
        "partial.jsonl",
        "--on-conflict",
        "replace",
    ]);
    assert_eq!(result["replaced"], 1, "{result}");
    assert_eq!(get(&id)["embedding"]["state"], "pending");
    assert!(get(&id)["near_duplicates"].is_null());
    assert!(get(&peer)["near_duplicates"].is_null());
    let during = export();
    let peer_vectors = vector_rows(&during);
    assert_eq!(peer_vectors.len(), 1);
    assert!(before_vectors.contains(&peer_vectors[0]));
    assert!(during.contains(peer_memory));
    drop(release_responses);
    server.wait_embedding(&id, "embedded");
    let after = export();
    let after_vectors = vector_rows(&after);
    assert_eq!(after_vectors.len(), 2);
    assert!(after_vectors.contains(&peer_vectors[0]));
    assert_eq!(
        before_vectors
            .iter()
            .filter(|row| after_vectors.contains(row))
            .count(),
        1
    );
    assert!(after.contains(peer_memory));
    assert!(get(&id)["near_duplicates"].is_null());
    assert_eq!(get(&id)["text"], new_text);
    let keyword = |text| server.ok(&["--no-touch", "recall", "--mode", "keyword", text]);
    assert!(
        !keyword(old_text)["results"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["id"] == id)
    );
    assert_eq!(keyword(new_text)["results"][0]["id"], id);
    let semantic = server.ok(&[
        "--no-touch",
        "recall",
        "--mode",
        "semantic",
        "--limit",
        "1",
        new_text,
    ]);
    assert_eq!(semantic["results"][0]["id"], id);
}

#[test]
fn forgotten_memories_are_not_covered() {
    let home = TestHome::new();
    let fake = FakeEmbedder::start();
    home.embedding_config(&fake.url, "");
    let server = server::TestServer::start(home, &[], &[]);
    let ids = remember_many(&server, 5);
    for id in &ids {
        server.wait_embedding(id, "embedded");
    }
    for id in &ids[..2] {
        server.ok(&["maintenance", "forget", id]);
    }
    assert_eq!(server.ok(&["embeddings", "status"])["embedded"], 3);
    assert_eq!(server.ok(&["server", "status"])["embedding"]["embedded"], 3);
    let stats = server.ok(&["stats"]);
    assert_eq!(stats["embedding"]["embedded"], 3);
    assert_eq!(stats["states"]["forgotten"], 2);
}

#[test]
fn okf_sync_embeds_only_reference_data() {
    let home = TestHome::new();
    let fake = FakeEmbedder::start();
    home.embedding_config(&fake.url, "");
    let server = server::TestServer::start(home, &[], &[]);
    let folder = server.home.path().join("bundle");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join("sales.md"), "---\ntype: Metric\ntitle: Net sales\ndescription: Sales less returns\ncontent: NEVER_SETTINGS\n---\n# NEVER_HEADING\nNEVER_BODY").unwrap();
    server.ok(&[
        "sources",
        "sync",
        folder.to_str().unwrap(),
        "--source",
        "docs",
        "--scope",
        "reading",
        "--format",
        "okf",
    ]);
    let result = server.ok(&["query", "--scope", "reading"]);
    server.wait_embedding(result["items"][0]["id"].as_str().unwrap(), "embedded");
    let requests = fake.requests();
    let inputs: Vec<_> = requests.iter().flat_map(|r| &r.input).collect();
    assert!(
        inputs
            .iter()
            .any(|i| i.contains("Net sales") && i.contains("Sales less returns")),
        "{inputs:?}"
    );
    assert!(inputs.iter().all(|i| !i.contains("NEVER_")), "{inputs:?}");
}

#[test]
fn applying_summary_limits_does_not_send_new_embedding_work() {
    let home = TestHome::new();
    let fake = FakeEmbedder::start();
    home.embedding_config(&fake.url, "");
    let server = server::TestServer::start(home, &[], &[]);
    let file = server.home.path().join("limits.toml");
    let plain = "name = 'samples'\ndescription = 'Synthetic'\n[types.sample_note]\nkind = 'note'\ndescription = 'Sample'\nbehavior = 'record'\n";
    std::fs::write(&file, plain).unwrap();
    server.ok(&["package", "apply", "--in", file.to_str().unwrap()]);
    server.ok(&["package", "bind", "samples", "*"]);
    let written = server.ok(&["write", "--type", "sample_note", "Long automatic summary"]);
    let id = written["memory"]["id"].as_str().unwrap();
    server.wait_embedding(id, "embedded");
    let calls = fake.requests().len();
    std::fs::write(
        &file,
        format!("{plain}[types.sample_note.limits]\nsummary = {{ warn_above = 3 }}\n"),
    )
    .unwrap();
    server.ok(&["package", "apply", "--in", file.to_str().unwrap()]);
    let got = server.ok(&["get", id]);
    assert_eq!(got["memories"][0]["summary"], "Lo\u{2026}");
    assert_eq!(got["memories"][0]["embedding"]["state"], "embedded");
    assert_eq!(fake.requests().len(), calls);
}

#[test]
fn type_embedding_switch_discards_delayed_work_and_preserves_word_search() {
    use serde_json::json;
    use std::time::{Duration, Instant};

    let home = TestHome::new();
    let fake = FakeEmbedder::start();
    home.embedding_config(&fake.url, "");
    let server = server::TestServer::start(home, &[], &[]);
    let file = server.home.path().join("embed.toml");
    let apply = |embed| {
        std::fs::write(&file, format!("name = 'samples'\ndescription = 'Synthetic'\n[types.sample_note]\nkind = 'note'\ndescription = 'Sample'\nbehavior = 'record'\nembed = {embed}\n")).unwrap();
        server.ok(&["package", "apply", "--in", file.to_str().unwrap()])
    };
    apply(true);
    server.ok(&["package", "bind", "samples", "*"]);
    let typed = |text| server.ok(&["write", "--type", "sample_note", text]);
    let first = typed("Keep the receipt from the bookshop");
    let id = first["memory"]["id"].as_str().unwrap();
    server.wait_embedding(id, "embedded");
    let unrelated = remember(&server, "Other record eligible for embedding");
    server.wait_embedding(&unrelated, "embedded");
    let gate = tokio_util::sync::CancellationToken::new();
    fake.configure(|b| b.response_gate = Some(gate.clone()));
    let pending = typed("Delayed document fixture");
    let pending_id = pending["memory"]["id"].as_str().unwrap();
    let deadline = Instant::now() + Duration::from_secs(3);
    while !fake.requests().iter().any(|r| {
        r.input
            .iter()
            .any(|s| s.contains("Delayed document fixture"))
    }) {
        assert!(
            Instant::now() < deadline,
            "worker did not send delayed document"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    apply(false);
    assert_eq!(apply(false)["changed"], false);
    fake.configure(|b| b.response_gate = None);
    gate.cancel();
    for id in [id, pending_id] {
        let get = server.ok(&["get", id]);
        assert_eq!(
            get["memories"][0]["embedding"],
            json!({"state":"disabled","reason":"type"})
        );
    }
    let found = server.ok(&["recall", "receipt", "--mode", "keyword"]);
    assert_eq!(found["results"][0]["id"], id);
    let counts = server.ok(&["embeddings", "status"]);
    assert_eq!(counts["eligible"], 1);
    assert_eq!(counts["excluded"], 2);
    assert_eq!(counts["embedded"], 1);
    assert_eq!(server.ok(&["server", "status"])["embedding"]["excluded"], 2);
    assert_eq!(server.ok(&["stats"])["embedding_excluded"], 2);
    let error = server::fault(&server.run(&["similar", id]), 2, "embedding_unavailable");
    assert_eq!(error["details"]["reason"], "type");
    assert_eq!(server.ok(&["embeddings", "retry", id])["queued"], 0);
    server.ok(&["wait", "--ids", id]);
    server.ok(&["maintenance", "forget", pending_id]);
    server.ok(&["maintenance", "restore", pending_id]);
    assert_eq!(
        server.ok(&["get", pending_id])["memories"][0]["embedding"]["reason"],
        "type"
    );
    assert_eq!(server.ok(&["embeddings", "reindex"])["queued"], 1);
    server.wait_embedding(&unrelated, "embedded");
    apply(true);
    server.wait_embedding(id, "embedded");
    server.wait_embedding(pending_id, "embedded");
}

#[test]
fn forgetting_drops_embedding_only_when_configured() {
    let home = TestHome::new();
    let fake = FakeEmbedder::start();
    home.embedding_config(&fake.url, "");
    let server = server::TestServer::start(home, &[], &[]);
    let file = server.home.path().join("embed.toml");
    std::fs::write(&file, "name = 'samples'\ndescription = 'Synthetic'\n[types.sample_note]\nkind = 'note'\ndescription = 'Sample'\nbehavior = 'record'\n[types.sample_note.forget]\ndrop_embedding = true\n").unwrap();
    server.ok(&["package", "apply", "--in", file.to_str().unwrap()]);
    server.ok(&["package", "bind", "samples", "*"]);
    let retained = remember(&server, "Other retained fixture");
    let typed = server.ok(&["write", "--type", "sample_note", "Synthetic document"]);
    let dropped = typed["memory"]["id"].as_str().unwrap();
    for id in [&retained, dropped] {
        server.wait_embedding(id, "embedded");
    }
    let calls = fake.requests().len();
    let forgotten = server.ok(&["maintenance", "forget", dropped]);
    assert_eq!(forgotten["memories"][0]["forgotten_by"], "manual");
    assert_eq!(forgotten["memories"][0]["embedding"]["reason"], "forgotten");
    let forgotten = server.ok(&["maintenance", "forget", &retained]);
    assert_eq!(forgotten["memories"][0]["embedding"]["state"], "embedded");
    let restored = server.ok(&["maintenance", "restore", &retained, dropped]);
    assert_eq!(restored["memories"][0]["embedding"]["state"], "embedded");
    assert_eq!(restored["memories"][1]["embedding"]["state"], "pending");
    server.wait_embedding(dropped, "embedded");
    assert_eq!(fake.requests().len(), calls + 1);
}

#[test]
fn promoting_an_embedded_note_to_an_excluded_type_removes_its_real_index() {
    let home = TestHome::new();
    let fake = FakeEmbedder::start();
    home.embedding_config(&fake.url, "");
    let server = server::TestServer::start(home, &[], &[]);
    let file = server.home.path().join("promotion.toml");
    std::fs::write(&file, "name = 'samples'\ndescription = 'Synthetic'\n[types.sample_note]\nkind = 'note'\ndescription = 'Sample'\nbehavior = 'record'\nembed = false\n[types.enabled_note]\nkind = 'note'\ndescription = 'Enabled'\nbehavior = 'record'\n").unwrap();
    server.ok(&["package", "apply", "--in", file.to_str().unwrap()]);
    server.ok(&["package", "bind", "samples", "*"]);
    let id = remember(&server, "promotionsearchmarker synthetic material");
    let enabled = remember(&server, "Enabled synthetic material");
    for id in [&id, &enabled] {
        server.wait_embedding(id, "embedded");
    }
    let db = rusqlite::Connection::open(server.home.path().join("memi.db")).unwrap();
    let (a, b) = if id < enabled {
        (&id, &enabled)
    } else {
        (&enabled, &id)
    };
    db.execute("INSERT OR IGNORE INTO near_duplicates(a_id,b_id,similarity,detected_at) VALUES (?1,?2,0.99,'2026-05-01T00:00:00Z')", [a,b]).unwrap();
    db.execute_batch("CREATE TRIGGER stop_promotion BEFORE DELETE ON memory_embeddings BEGIN SELECT RAISE(ABORT, 'fixture rollback'); END").unwrap();
    let promote = ["write", "--id", &id, "--type", "sample_note"];
    let events = server.ok(&["events"]);
    assert!(!server.run(&promote).status.success());
    assert_eq!(server.ok(&["events"]), events);
    let row = server.ok(&["get", &id]);
    assert_eq!(row["memories"][0]["embedding"]["state"], "embedded");
    assert!(row["memories"][0]["type"].is_null());
    let pairs = || {
        db.query_row(
            "SELECT count(*) FROM near_duplicates WHERE a_id=?1 OR b_id=?1",
            [&id],
            |r| r.get::<_, i64>(0),
        )
        .unwrap()
    };
    assert_eq!(pairs(), 1);
    db.execute_batch("DROP TRIGGER stop_promotion").unwrap();
    let promoted = server.ok(&promote);
    assert_eq!(promoted["memory"]["embedding"]["reason"], "type");
    assert_eq!(pairs(), 0);
    let active = server.ok(&["write", "--id", &enabled, "--type", "enabled_note"]);
    assert_eq!(active["memory"]["embedding"]["state"], "embedded");
    let backup = server.home.path().join("promotion.jsonl");
    server.ok(&[
        "export",
        "--include-vectors",
        "--out",
        backup.to_str().unwrap(),
    ]);
    let rows = std::fs::read_to_string(backup).unwrap();
    assert_eq!(
        rows.lines()
            .filter(
                |line| serde_json::from_str::<serde_json::Value>(line).unwrap()["type"]
                    == "vectors"
            )
            .count(),
        1
    );
    assert!(
        server.ok(&["recall", "promotionsearchmarker", "--mode", "keyword"])["results"]
            .to_string()
            .contains(&id)
    );
    let gate = tokio_util::sync::CancellationToken::new();
    fake.configure(|b| b.response_gate = Some(gate.clone()));
    let text = "Synthetic in-flight promotion";
    let pending = remember(&server, text);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !fake
        .requests()
        .iter()
        .any(|r| r.input.iter().any(|input| input.contains(text)))
    {
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    server.ok(&["write", "--id", &pending, "--type", "sample_note"]);
    let work = || {
        db.query_row("SELECT count(*) FROM memory_embeddings e JOIN memories m ON m.id=e.memory_id WHERE m.public_id=?1", [&pending], |r| r.get::<_, i64>(0)).unwrap()
    };
    assert_eq!(work(), 0);
    fake.configure(|b| b.response_gate = None);
    gate.cancel();
    let marker = remember(&server, "Worker processed the old inference batch");
    server.wait_embedding(&marker, "embedded");
    assert_eq!(work(), 0);
    assert_eq!(
        server.ok(&["get", &pending])["memories"][0]["embedding"]["reason"],
        "type"
    );
}

#[test]
fn applying_drop_to_forgotten_records_is_atomic_and_backups_keep_only_retained_vectors() {
    let home = TestHome::new();
    let fake = FakeEmbedder::start();
    home.embedding_config(&fake.url, "");
    let mut server = server::TestServer::start(home.clone(), &[], &[]);
    let file = home.path().join("embed.toml");
    let package = "name = 'samples'\ndescription = 'Synthetic'\n[types.sample_note]\nkind = 'note'\ndescription = 'Sample'\nbehavior = 'record'\n";
    std::fs::write(&file, package).unwrap();
    let apply = ["package", "apply", "--in", file.to_str().unwrap()];
    server.ok(&apply);
    server.ok(&["package", "bind", "samples", "*"]);
    let retained = remember(&server, "Other retained fixture");
    let written = server.ok(&["write", "--type", "sample_note", "Synthetic document"]);
    let dropped = written["memory"]["id"].as_str().unwrap();
    let expired = remember(&server, "Synthetic expired fixture");
    for id in [&retained, dropped, &expired] {
        server.wait_embedding(id, "embedded");
    }
    server.ok(&[
        "write",
        "--id",
        &expired,
        "--expires-at",
        "2020-01-01T00:00:00Z",
    ]);
    server.ok(&["maintenance", "forget", dropped, &retained]);
    assert!(server.stop().success());

    let db = home.path().join("memi.db");
    let fixture = rusqlite::Connection::open(&db).unwrap();
    fixture
        .execute_batch(
            "CREATE TRIGGER reject_drop BEFORE INSERT ON memory_cleanup
        WHEN NEW.embedding_dropped BEGIN SELECT RAISE(ABORT, 'fixture rollback'); END",
        )
        .unwrap();
    drop(fixture);
    std::fs::write(
        &file,
        format!("{package}[types.sample_note.forget]\ndrop_embedding = true\n"),
    )
    .unwrap();
    let mut server = server::TestServer::start(home.clone(), &[], &[]);
    let events = server.ok(&["events"]);
    assert!(!server.run(&apply).status.success());
    assert_eq!(server.ok(&["events"]), events);
    assert_eq!(
        server.ok(&["get", "--include-forgotten", dropped])["memories"][0]["embedding"]["state"],
        "embedded"
    );
    assert!(
        server.ok(&["catalog", "--type", "sample_note"])["types"][0]
            .get("forget")
            .is_none()
    );
    assert!(server.stop().success());
    let fixture = rusqlite::Connection::open(&db).unwrap();
    fixture.execute_batch("DROP TRIGGER reject_drop").unwrap();
    drop(fixture);

    let server = server::TestServer::start(home, &[], &[]);
    let preview = server.ok(&[apply.as_slice(), &["--dry-run"]].concat());
    assert_eq!(
        preview["preview"]["groups"][0]["forgotten_losing_embeddings"], 1,
        "{preview}"
    );
    server.ok(&apply);
    assert_eq!(
        server.ok(&["get", "--include-forgotten", dropped])["memories"][0]["embedding"]["reason"],
        "forgotten"
    );
    let backup = server.home.path().join("retention.jsonl");
    server.ok(&[
        "export",
        "--include-forgotten",
        "--include-vectors",
        "--out",
        backup.to_str().unwrap(),
    ]);
    let snapshot = std::fs::read_to_string(&backup).unwrap();
    let rows = snapshot
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(
        rows.iter().filter(|row| row["type"] == "vectors").count(),
        2
    );
    let copy_home = TestHome::new();
    copy_home.embedding_config(&fake.url, "");
    let copy = server::TestServer::start(copy_home, &[], &[]);
    let calls = fake.requests().len();
    copy.ok(&["import", "--in", backup.to_str().unwrap()]);
    for id in [&retained, &expired] {
        assert_eq!(
            copy.ok(&["get", "--include-forgotten", id])["memories"][0]["embedding"]["state"],
            "embedded"
        );
    }
    assert_eq!(
        copy.ok(&["get", "--include-forgotten", dropped])["memories"][0]["embedding"]["reason"],
        "forgotten"
    );
    assert_eq!(fake.requests().len(), calls);
}

#[cfg(feature = "test-hooks")]
#[test]
fn automatic_cleanup_discards_an_in_flight_embedding() {
    use std::time::{Duration, Instant};

    let home = TestHome::new();
    let fake = FakeEmbedder::start();
    home.embedding_config(&fake.url, "");
    let server = server::TestServer::start(home, &[], &[("MEMI_TEST_SCALE", "0.01")]);
    let file = server.home.path().join("cleanup.toml");
    std::fs::write(&file, "name = 'samples'\ndescription = 'Synthetic'\n[types.sample_note]\nkind = 'note'\ndescription = 'Sample'\nbehavior = 'record'\n[types.sample_note.forget]\nafter = '1s'\ndrop_embedding = true\n").unwrap();
    server.ok(&["package", "apply", "--in", file.to_str().unwrap()]);
    server.ok(&["package", "bind", "samples", "*"]);
    let warmup = remember(&server, "Warm up the provider");
    server.wait_embedding(&warmup, "embedded");

    let gate = tokio_util::sync::CancellationToken::new();
    fake.configure(|b| b.response_gate = Some(gate.clone()));
    let text = "Synthetic cleanup during inference";
    let response = server.ok(&["write", "--type", "sample_note", "--ttl", "3s", text]);
    let id = response["memory"]["id"].as_str().unwrap();
    let deadline = Instant::now() + Duration::from_secs(8);
    while !fake
        .requests()
        .iter()
        .any(|r| r.input.iter().any(|input| input.contains(text)))
    {
        assert!(Instant::now() < deadline, "provider request never started");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_ne!(server.ok(&["get", id])["memories"][0]["state"], "forgotten");
    loop {
        let row = server.ok(&["get", "--include-forgotten", id]);
        if row["memories"][0]["state"] == "forgotten" {
            assert_eq!(row["memories"][0]["forgotten_by"], "type");
            assert_eq!(row["memories"][0]["embedding"]["reason"], "forgotten");
            break;
        }
        assert!(
            Instant::now() < deadline,
            "cleanup did not forget the record: {row}"
        );
        std::thread::sleep(Duration::from_millis(30));
    }
    fake.configure(|b| b.response_gate = None);
    gate.cancel();
    let marker = remember(&server, "Worker processed the response");
    server.wait_embedding(&marker, "embedded");
    let row = server.ok(&["get", "--include-forgotten", id]);
    assert_eq!(row["memories"][0]["embedding"]["reason"], "forgotten");
    let events = server.ok(&["events", "--kind", "memory.embedded"]);
    assert!(!events.to_string().contains(id));
}

#[test]
fn a_late_reply_cannot_complete_a_restored_record_with_identical_input() {
    use std::time::{Duration, Instant};

    let home = TestHome::new();
    let fake = FakeEmbedder::start();
    home.embedding_config(&fake.url, "");
    let server = server::TestServer::start(home, &[], &[]);
    let file = server.home.path().join("embed.toml");
    std::fs::write(&file, "name = 'samples'\ndescription = 'Synthetic'\n[types.sample_note]\nkind = 'note'\ndescription = 'Sample'\nbehavior = 'record'\n[types.sample_note.forget]\ndrop_embedding = true\n").unwrap();
    server.ok(&["package", "apply", "--in", file.to_str().unwrap()]);
    server.ok(&["package", "bind", "samples", "*"]);
    let other = remember(&server, "Warm up the provider");
    server.wait_embedding(&other, "embedded");
    let gate = tokio_util::sync::CancellationToken::new();
    fake.configure(|b| b.response_gate = Some(gate.clone()));
    let title = "Synthetic document awaiting a reply";
    let response = server.ok(&["write", "--type", "sample_note", title]);
    let id = response["memory"]["id"].as_str().unwrap();
    let calls = || {
        fake.requests()
            .iter()
            .filter(|r| r.input.iter().any(|s| s.contains(title)))
            .count()
    };
    let deadline = Instant::now() + Duration::from_secs(3);
    while calls() == 0 {
        assert!(
            Instant::now() < deadline,
            "worker never sent the old request"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    server.ok(&["maintenance", "forget", id]);
    let restored = server.ok(&["maintenance", "restore", id]);
    assert_eq!(restored["memories"][0]["embedding"]["state"], "pending");
    fake.configure(|b| b.response_gate = None);
    gate.cancel();
    server.wait_embedding(id, "embedded");
    assert_eq!(calls(), 2);
}

#[test]
fn only_changed_typed_inputs_are_embedded_again() {
    let home = TestHome::new();
    let fake = FakeEmbedder::start();
    home.embedding_config(&fake.url, "");
    let server = server::TestServer::start(home, &[], &[]);
    let package = format!(
        "{}/docs/packages/infrastructure.toml",
        env!("CARGO_MANIFEST_DIR")
    );
    server.ok(&["package", "apply", "--in", &package]);
    server.ok(&["package", "bind", "infrastructure", "*"]);
    let result = server.ok(&[
        "write",
        "--type",
        "machine",
        "--fields",
        r#"{"host":"host:desk","ram_gb":64}"#,
    ]);
    let id = result["memory"]["id"].as_str().unwrap();
    server.wait_embedding(id, "embedded");
    // The embedding input is the generated description of a record made only of fields.
    assert!(
        fake.requests()
            .iter()
            .any(|r| r.input.iter().any(|i| i.contains("ram_gb: 64"))),
        "{:?}",
        fake.requests()
    );
    let count = fake.requests().len();
    let pinned = server.ok(&["write", "--id", id, "--pin"]);
    assert_eq!(pinned["memory"]["embedding"]["state"], "embedded");
    assert_eq!(fake.requests().len(), count, "a pin edit queues no vectors");
    let edited = server.ok(&["write", "--id", id, "--fields", r#"{"ram_gb":128}"#]);
    assert_eq!(edited["memory"]["embedding"]["state"], "pending");
    server.wait_embedding(id, "embedded");
    assert!(fake.requests().len() > count);
    assert!(
        fake.requests()
            .iter()
            .any(|r| r.input.iter().any(|i| i.contains("ram_gb: 128"))),
        "{:?}",
        fake.requests()
    );
}
