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

fn configuration(fake: &FakeEmbedder, model: &str) -> EmbeddingConfig {
    EmbeddingConfig {
        model: Some(model.into()),
        url: Some(fake.url.clone()),
        ..Default::default()
    }
}

fn client(fake: &FakeEmbedder, model: &str) -> EmbedClient {
    EmbedClient::new(Settings::resolve(&configuration(fake, model)).unwrap()).unwrap()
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
    config.url = Some(format!("{}?token=url-secret", fake.url));
    fake.configure(|b| b.errors.push_back((400, "bad token=url-secret".into())));
    let embed = EmbedClient::new(Settings::resolve(&config).unwrap()).unwrap();
    let error = embed.probe().await.unwrap_err();
    assert!(!error.message.contains("url-secret"));
    assert_eq!(
        fake.requests()[0].authorization.as_deref(),
        Some("Bearer s3cret")
    );
}

async fn capture_templates(
    model: &str,
    title: Option<&str>,
    text: &str,
    query: &str,
) -> Vec<String> {
    let fake = FakeEmbedder::start();
    if model == "BAAI/bge-small-en-v1.5" {
        fake.configure(|b| b.dimensions = Some(384));
    }
    let home = TestHome::new();
    std::fs::write(
        home.path().join("config.toml"),
        format!("[embedding]\nmodel='{model}'\nurl='{}'", fake.url),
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
async fn plain_input() {
    assert_eq!(
        capture_templates("custom-model", None, "x", "y").await,
        ["x", "y"]
    );
}

#[tokio::test]
async fn small_english_encoder() {
    let model = "BAAI/bge-small-en-v1.5";
    assert_eq!(
        capture_templates(model, None, "x", "y").await,
        [
            "x",
            "Represent this sentence for searching relevant passages: y",
        ]
    );
    let fake = FakeEmbedder::start();
    assert_eq!(
        Settings::resolve(&configuration(&fake, model))
            .unwrap()
            .dims,
        Some(384)
    );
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
            "[embedding]\nmodel='qwen3-embedding'\nurl='{}'\ndims=1024",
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

#[tokio::test]
async fn released_http_preset_alias_reindexes_only_after_a_valid_probe() {
    // The fingerprint through 0.4.1 for preset='embeddinggemma-2', model='my-embedder', dims=768.
    // The released fingerprint was the ordered length-prefixed model, dims, templates and 'l2'.
    const RELEASED: &str = "d1df1ee833a5ad0b2f55c76c272e1398c0346c333ffca302556903eb3fb5c3ec";
    let home = TestHome::new();
    let fake = FakeEmbedder::start();
    let migrated = format!(
        "[embedding]\nurl='{}'\nmodel='my-embedder'\ndims=768\nchunk_chars=1500\nquery_template='task: search result | query: {{text}}'\ndocument_template='title: {{title}} | text: {{text}}'\n",
        fake.url
    );
    std::fs::write(home.path().join("config.toml"), migrated).unwrap();
    let mut before = server::TestServer::start(home.clone(), &[], &[]);
    let id = remember(&before, "invoice example");
    before.wait_embedding(&id, "embedded");
    assert!(before.stop().success());

    let db = home.path().join("memi.db");
    let store = memi::store::Store::open(&db).unwrap();
    let prior = store
        .write(|tx, _| {
            tx.execute(
                "UPDATE meta SET value=?1 WHERE key='embedding.fingerprint'",
                [RELEASED],
            )?;
            Ok(tx.query_row(
                "SELECT value FROM meta WHERE key='embedding.generation'",
                [],
                |r| r.get::<_, String>(0),
            )?)
        })
        .await
        .unwrap();
    fake.configure(|b| b.dimensions = Some(1));
    let mut rejected = server::TestServer::start(home.clone(), &[], &[]);
    let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while rejected.ok(&["embeddings", "status"])["last_error"]["code"] != "dimension_mismatch" {
        assert!(
            std::time::Instant::now() < until,
            "replacement did not report probe failure"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let (active, rows): (String, i64) = store.read(|conn| {
        Ok(conn.query_row("SELECT value, (SELECT count(*) FROM memory_vectors) FROM meta WHERE key='embedding.generation'", [], |r| Ok((r.get(0)?, r.get(1)?)))?)
    }).await.unwrap();
    assert_eq!((active, rows), (prior.clone(), 1));
    assert_eq!(
        rejected.ok(&["recall", "invoice"])["results"][0]["matched_by"],
        serde_json::json!(["keyword"])
    );
    assert!(rejected.stop().success());

    let requests = fake.requests().len();
    fake.configure(|b| b.dimensions = None);
    let rebuilt = server::TestServer::start(home, &[], &[]);
    rebuilt.wait_embedding(&id, "embedded");
    assert!(
        fake.requests()[requests..]
            .iter()
            .any(|r| r.model == "my-embedder"
                && r.input.iter().any(|input| input.starts_with("title: ")
                    && input.ends_with(" | text: invoice example")))
    );
    let current: String = store
        .read(|conn| {
            Ok(conn.query_row(
                "SELECT value FROM meta WHERE key='embedding.generation'",
                [],
                |r| r.get(0),
            )?)
        })
        .await
        .unwrap();
    assert_ne!(current, prior);
    assert_eq!(
        rebuilt.ok(&["get", &id])["memories"][0]["text"],
        "invoice example"
    );
}

#[test]
fn failed_replacement_preserves_the_previous_index() {
    let home = TestHome::new();
    let original = FakeEmbedder::start();
    home.embedding_config(&original.url, "");
    let mut prior = server::TestServer::start(home.clone(), &[], &[]);
    let [unchanged, edited]: [String; 2] = remember_many(&prior, 2).try_into().unwrap();
    for id in [&unchanged, &edited] {
        prior.wait_embedding(id, "embedded");
    }
    assert!(prior.stop().success());

    let replacement = FakeEmbedder::start();
    replacement.configure(|b| b.dimensions = Some(1));
    std::fs::write(
        home.path().join("config.toml"),
        format!(
            "[embedding]\nmodel='replacement'\nurl='{}'\ndims=768\nchunk_chars=300\n",
            replacement.url,
        ),
    )
    .unwrap();
    let mut staged = server::TestServer::start(home.clone(), &[], &[]);
    let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while replacement.requests().is_empty() {
        assert!(
            std::time::Instant::now() < until,
            "replacement was not probed"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let store = memi::store::Store::open(&home.path().join("memi.db")).unwrap();
    let rows = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(store.read(|conn| {
            Ok(
                conn.query_row("SELECT count(*) FROM memory_vectors", [], |r| {
                    r.get::<_, i64>(0)
                })?,
            )
        }))
        .unwrap();
    assert_eq!(rows, 2);
    drop(store);
    let timeout = server::fault(
        &staged.run(&["wait", "--pending", "--timeout", "100ms"]),
        4,
        "timeout",
    );
    assert_eq!(timeout["details"]["pending"], 2);
    let exported = staged.run(&["export", "--include-vectors"]);
    assert!(exported.status.success());
    let records: Vec<serde_json::Value> = String::from_utf8(exported.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert!(records.iter().any(|r| r["type"] == "memory"));
    assert!(records.iter().all(|r| r["type"] != "vectors"));
    server::fault(
        &staged.run(&["similar", &unchanged]),
        3,
        "embedding_pending",
    );
    server::fault(
        &staged.run(&["recall", "postgres", "--mode", "semantic"]),
        2,
        "embedding_unavailable",
    );
    let matches = staged.ok(&["recall", "postgres"]);
    assert!(
        matches["results"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["id"] == unchanged && r["matched_by"] == serde_json::json!(["keyword"]))
    );
    let body = "postgres edited ".repeat(40);
    staged.ok(&["write", "--id", &edited, &body]);
    assert!(staged.stop().success());

    let before = original.requests().len();
    home.embedding_config(&original.url, "");
    let restored = server::TestServer::start(home, &[], &[]);
    restored.wait_embedding(&unchanged, "embedded");
    restored.wait_embedding(&edited, "embedded");
    let requests = original.requests();
    assert!(
        requests[before..]
            .iter()
            .flat_map(|r| &r.input)
            .any(|s| s.contains(body.trim()))
    );
    assert!(
        !requests[before..]
            .iter()
            .flat_map(|r| &r.input)
            .any(|s| s.contains("postgres item 0"))
    );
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
            "[embedding]\nmodel='qwen3-embedding'\nurl='{}'\ndims=1024\nbatch_size=10",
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

#[cfg(feature = "fastembed")]
mod local {
    use std::{
        fs,
        path::Path,
        time::{Duration, Instant},
    };

    use super::{TestHome, remember, server::TestServer};

    fn home(settings: &str) -> TestHome {
        let home = TestHome::embedding_home();
        configure_home(&home, false, settings);
        home
    }

    fn configure_home(home: &TestHome, download: bool, settings: &str) {
        fs::write(home.path().join("config.toml"), format!(
            "[embedding]\nprovider = \"fastembed\"\ndevice = \"cpu\"\nauto_download = {download}\n{settings}"
        )).unwrap();
    }

    fn snapshot(home: &TestHome, model: &str, file: &str, tokenizer: &str) -> std::path::PathBuf {
        let selector = memi::embed::fingerprint(&[model.into(), file.into(), tokenizer.into()]);
        home.path().join("models").join(selector)
    }

    fn write_asset(root: &Path, path: &str, data: impl AsRef<[u8]>) {
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, data).unwrap();
    }

    fn tokenizer(root: &Path) {
        write_asset(
            root,
            "tokenizer.json",
            r###"{
            "version":"1.0", "truncation":null, "padding":null, "added_tokens":[],
            "normalizer":null, "pre_tokenizer":{"type":"Whitespace"},
            "post_processor":{"type":"BertProcessing","sep":["[SEP]",2],"cls":["[CLS]",1]},
            "decoder":null,
            "model":{"type":"WordPiece","unk_token":"[UNK]","continuing_subword_prefix":"##",
            "max_input_chars_per_word":100,"vocab":{"[UNK]":0,"[CLS]":1,"[SEP]":2,"invoice":3}}
        }"###,
        );
    }

    fn bert(root: &Path, cls: bool) {
        write_asset(
            root,
            "config.json",
            r#"{
            "model_type":"bert","vocab_size":4,"hidden_size":4,"num_hidden_layers":0,
            "num_attention_heads":1,"intermediate_size":4,"max_position_embeddings":32,
            "type_vocab_size":1,"layer_norm_eps":0.00001,"pad_token_id":0
        }"#,
        );
        write_asset(
            root,
            "1_Pooling/config.json",
            serde_json::json!({
                "pooling_mode_cls_token":cls,"pooling_mode_mean_tokens":!cls
            })
            .to_string(),
        );
        tokenizer(root);
        let tensors = [
            (
                "word_embeddings.weight",
                vec![4, 4],
                [1_f32, 2., 4., 8.].repeat(4),
            ),
            ("position_embeddings.weight", vec![32, 4], vec![0.; 128]),
            ("token_type_embeddings.weight", vec![1, 4], vec![0.; 4]),
            ("LayerNorm.weight", vec![4], vec![1.; 4]),
            ("LayerNorm.bias", vec![4], vec![0.; 4]),
        ];
        write_weights(
            root,
            tensors
                .into_iter()
                .map(|(name, shape, values)| (format!("embeddings.{name}"), shape, values)),
        );
    }

    fn write_weights(
        root: &Path,
        tensors: impl IntoIterator<Item = (String, Vec<usize>, Vec<f32>)>,
    ) {
        let mut header = serde_json::Map::new();
        let mut data = Vec::new();
        for (name, shape, values) in tensors {
            let start = data.len();
            data.extend(values.into_iter().flat_map(f32::to_le_bytes));
            header.insert(
                name,
                serde_json::json!({
                    "dtype":"F32", "shape":shape, "data_offsets":[start,data.len()]
                }),
            );
        }
        let header = serde_json::to_vec(&header).unwrap();
        let mut weights = (header.len() as u64).to_le_bytes().to_vec();
        weights.extend(header);
        weights.extend(data);
        write_asset(root, "model.safetensors", weights);
    }

    #[cfg(feature = "test-hooks")]
    mod acquisition {
        use std::{
            net::TcpListener,
            path::PathBuf,
            sync::{
                Arc, Mutex,
                atomic::{AtomicBool, Ordering},
            },
            thread,
        };

        use super::*;
        use axum::{
            Router,
            body::Body,
            extract::{Request, State},
            response::Response,
        };

        const MODEL: &str = "model = \"fixtures/encoder\"\n";
        const REV: &str = "1234567890123456789012345678901234567890";
        const TOKEN: &str = "synthetic-hub-token";

        struct Assets {
            source: PathBuf,
            requests: Mutex<Vec<(String, Option<String>)>>,
            refuse: AtomicBool,
        }

        struct Hub {
            url: String,
            assets: Arc<Assets>,
            stop: Option<tokio::sync::oneshot::Sender<()>>,
            thread: Option<thread::JoinHandle<()>>,
        }

        impl Hub {
            fn start(source: PathBuf) -> Self {
                bert(&source, true);
                let listener = TcpListener::bind("127.0.0.1:0").unwrap();
                listener.set_nonblocking(true).unwrap();
                let url = format!("http://{}", listener.local_addr().unwrap());
                let assets = Arc::new(Assets {
                    source,
                    requests: Mutex::default(),
                    refuse: AtomicBool::new(false),
                });
                let app = Router::new().fallback(asset).with_state(assets.clone());
                let (stop, closed) = tokio::sync::oneshot::channel();
                let thread = thread::spawn(move || {
                    tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                        .unwrap()
                        .block_on(async {
                            let listener = tokio::net::TcpListener::from_std(listener).unwrap();
                            tokio::select! {
                                result = axum::serve(listener, app) => result.unwrap(),
                                _ = closed => {},
                            }
                        });
                });
                Self {
                    url,
                    assets,
                    stop: Some(stop),
                    thread: Some(thread),
                }
            }

            fn server(&self, home: &TestHome) -> TestServer {
                TestServer::start(
                    home.clone(),
                    &[],
                    &[("MEMI_TEST_EMBEDDING_HUB", &self.url), ("HF_TOKEN", TOKEN)],
                )
            }
        }

        impl Drop for Hub {
            fn drop(&mut self) {
                let _ = self.stop.take().unwrap().send(());
                self.thread.take().unwrap().join().unwrap();
            }
        }

        async fn asset(State(assets): State<Arc<Assets>>, request: Request) -> Response {
            let path = request.uri().path();
            let auth = request
                .headers()
                .get("authorization")
                .and_then(|h| h.to_str().ok())
                .map(str::to_owned);
            assets
                .requests
                .lock()
                .unwrap()
                .push((path.to_owned(), auth));
            if path == "/api/models/fixtures/encoder/revision/main" {
                return Response::new(Body::from(
                    serde_json::json!({"sha": REV, "siblings": [
                        {"rfilename":"config.json"}, {"rfilename":"model.safetensors"},
                        {"rfilename":"tokenizer.json"}, {"rfilename":"1_Pooling/config.json"},
                        {"rfilename":"unrelated.bin"}
                    ]})
                    .to_string(),
                ));
            }
            if let Some(name) = path.strip_prefix(&format!("/fixtures/encoder/resolve/{REV}/")) {
                if name == "model.safetensors" && assets.refuse.load(Ordering::Relaxed) {
                    return Response::builder()
                        .status(403)
                        .body(Body::from(TOKEN))
                        .unwrap();
                }
                if let Ok(bytes) = fs::read(assets.source.join(name)) {
                    return Response::new(Body::from(bytes));
                }
            }
            Response::builder().status(404).body(Body::empty()).unwrap()
        }

        #[test]
        fn cache_once_and_restart_offline() {
            let home = home(MODEL);
            let hub = Hub::start(home.path().join("fixture-source"));
            configure_home(&home, true, MODEL);
            let mut first = hub.server(&home);
            let id = remember(&first, "invoice due Friday");
            first.wait_embedding(&id, "embedded");
            assert!(first.stop().success());
            let count = hub.assets.requests.lock().unwrap().len();
            assert!(count > 0);
            for (path, auth) in hub.assets.requests.lock().unwrap().iter() {
                assert!(
                    path.contains(REV) || path.ends_with("/revision/main"),
                    "{path}"
                );
                assert!(
                    !path.contains("unrelated.bin") && !path.contains("invoice"),
                    "{path}"
                );
                assert_eq!(auth.as_deref(), Some("Bearer synthetic-hub-token"));
            }
            configure_home(&home, false, MODEL);
            let server = hub.server(&home);
            server.wait_embedding(&id, "embedded");
            assert_eq!(
                server.ok(&["recall", "--mode", "semantic", "invoice"])["results"][0]["id"],
                id
            );
            assert_eq!(hub.assets.requests.lock().unwrap().len(), count);
        }

        #[test]
        fn offline_cache_miss() {
            let home = home(MODEL);
            let hub = Hub::start(home.path().join("fixture-source"));
            let server = hub.server(&home);
            let status = model_failure(&server);
            assert!(
                status["last_error"]["message"]
                    .as_str()
                    .unwrap()
                    .contains("cache"),
                "{status}"
            );
            let id = remember(&server, "invoice");
            assert_eq!(
                server.ok(&["recall", "--mode", "keyword", "invoice"])["results"][0]["id"],
                id
            );
            let hybrid = server.ok(&["recall", "invoice"]);
            assert_eq!(hybrid["degraded"][0]["reason"], "model_unavailable");
            assert_eq!(hybrid["results"][0]["id"], id);
            let failure = super::super::server::fault(
                &server.run(&["recall", "--mode", "semantic", "invoice"]),
                2,
                "embedding_unavailable",
            );
            assert_eq!(failure["details"]["reason"], "model_unavailable");
            let doctor = server.run(&["doctor"]);
            assert_eq!(doctor.status.code(), Some(3));
            let checks = super::super::server::value(&doctor)["checks"].clone();
            assert_eq!(checks["model"]["status"], "fail");
            assert!(checks.get("endpoint").is_none());
            assert!(hub.assets.requests.lock().unwrap().is_empty());
        }

        #[test]
        fn interrupted_or_refused_download() {
            let home = home(MODEL);
            let hub = Hub::start(home.path().join("fixture-source"));
            configure_home(&home, true, MODEL);
            hub.assets.refuse.store(true, Ordering::Relaxed);
            let mut first = hub.server(&home);
            let status = model_failure(&first);
            assert!(
                status["last_error"]["message"]
                    .as_str()
                    .unwrap()
                    .contains("model.safetensors"),
                "{status}"
            );
            assert!(!status.to_string().contains(TOKEN));
            assert!(!first.stderr().contains(TOKEN));
            let id = remember(&first, "invoice");
            assert!(first.stop().success());
            let cache = home.path().join("models");
            assert!(fs::read_dir(&cache).unwrap().next().is_none());
            hub.assets.refuse.store(false, Ordering::Relaxed);
            // A successful HTTP transfer can still contain a truncated checkpoint.
            let weights = hub.assets.source.join("model.safetensors");
            let complete = fs::read(&weights).unwrap();
            fs::write(&weights, &complete[..complete.len() - 1]).unwrap();
            let mut truncated = hub.server(&home);
            model_failure(&truncated);
            assert!(truncated.stop().success());
            assert!(fs::read_dir(cache).unwrap().next().is_none());
            fs::write(weights, complete).unwrap();
            let server = hub.server(&home);
            server.wait_embedding(&id, "embedded");
        }
    }

    fn model_failure(server: &TestServer) -> serde_json::Value {
        let until = Instant::now() + Duration::from_secs(8);
        loop {
            let status = server.ok(&["embeddings", "status"]);
            if status["model_state"] == "failed" {
                return status;
            }
            assert!(
                Instant::now() < until,
                "model did not report failure: {status}"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn compatible_custom_repository() {
        let home = home("model = \"fixtures/encoder\"\ndocument_template = \"invoice {text}\"\n");
        let model = "fixtures/encoder";
        bert(&snapshot(&home, model, "", model).join(model), true);
        let server = TestServer::start(home, &["--http=false"], &[]);
        let id = remember(&server, "invoice due Friday");
        server.wait_embedding(&id, "embedded");
        let result = server.ok(&["recall", "--mode", "semantic", "invoice"]);
        assert_eq!(result["results"][0]["id"], id);
        assert_eq!(server.ok(&["embeddings", "status"])["dims"], 4);
    }

    #[cfg(feature = "test-hooks")]
    #[test]
    fn gpu_load_and_probe_diagnostics_are_server_only() {
        let repo = "fixtures/encoder";
        let input = "private-diagnostic-input";
        let secret = "hf_fake_diagnostic_secret";
        let payload = format!("{input}\nhttps://example.invalid/?token={secret}");
        for (stage, detail) in [
            ("load", "checkpoint tensor not found"),
            ("probe", "no metal implementation for qk-norm-rope"),
        ] {
            let home = TestHome::new();
            fs::write(
                home.path().join("config.toml"),
                "[embedding]\nprovider = \"fastembed\"\nmodel = \"fixtures/encoder\"\ndevice = \"auto\"\nauto_download = false\n",
            )
            .unwrap();
            bert(&snapshot(&home, repo, "", repo).join(repo), true);
            let server = TestServer::start(
                home,
                &[],
                &[
                    ("MEMI_TEST_EMBEDDING_DEVICE_FAILURE", stage),
                    ("MEMI_TEST_EMBEDDING_ENGINE_PAYLOAD", &payload),
                    ("HF_TOKEN", secret),
                ],
            );
            let id = remember(&server, input);
            server.wait_embedding(&id, "embedded");
            let log = server.stderr();
            assert!(!log.contains(input));
            assert!(!log.contains(secret));
            let diagnostics: Vec<_> = log
                .lines()
                .filter(|line| line.contains("local embedding accelerator engine error"))
                .collect();
            assert_eq!(
                diagnostics.len(),
                1,
                "missing or repeated {stage} diagnostic: {log}"
            );
            assert!(diagnostics[0].contains(detail), "{log}");
            assert!(diagnostics[0].contains("backend=\"metal\""), "{log}");
            assert!(
                diagnostics[0].contains(&format!("stage=\"{stage}\"")),
                "{log}"
            );
            assert_fallback_warning(&server);

            let output = server.run(&["embeddings", "status"]);
            let status = super::server::ok(&output);
            assert_eq!(status["backend"], "cpu");
            assert_eq!(
                status["fallback_reason"],
                "accelerator could not load or probe this model"
            );
            for bytes in [&output.stdout, &output.stderr] {
                let text = String::from_utf8_lossy(bytes);
                assert!(!text.contains(detail));
                assert!(!text.contains(input));
                assert!(!text.contains(secret));
            }
        }
    }

    #[cfg(feature = "test-hooks")]
    #[test]
    fn automatic_fallback_reports_an_unavailable_accelerator() {
        let repo = "fixtures/encoder";
        let home = TestHome::new();
        write_asset(
            home.path(),
            "config.toml",
            "[embedding]\nprovider = 'fastembed'\nmodel = 'fixtures/encoder'\nauto_download = false\n",
        );
        bert(&snapshot(&home, repo, "", repo).join(repo), true);
        let server = TestServer::start(
            home,
            &[],
            &[("MEMI_TEST_EMBEDDING_DEVICE_FAILURE", "unavailable")],
        );
        let id = remember(&server, "invoice");
        server.wait_embedding(&id, "embedded");
        let status = server.ok(&["embeddings", "status"]);
        assert_eq!(status["requested_device"], "auto");
        assert_eq!(status["device"], "cpu");
        assert_eq!(status["backend"], "cpu");
        assert_eq!(
            status["fallback_reason"],
            "accelerator backend is unavailable on this platform"
        );
        assert_fallback_warning(&server);
    }

    #[cfg(feature = "test-hooks")]
    #[test]
    fn automatic_fallback_reports_initialization_failure() {
        let repo = "fixtures/encoder";
        let home = TestHome::embedding_home();
        fs::write(home.path().join("config.toml"), "[embedding]\nprovider = \"fastembed\"\nmodel = \"fixtures/encoder\"\ndevice = \"auto\"\nauto_download = false\n").unwrap();
        bert(&snapshot(&home, repo, "", repo).join(repo), true);
        let server = TestServer::start(home, &[], &[("MEMI_TEST_EMBEDDING_DEVICE_FAILURE", "1")]);
        let id = remember(&server, "invoice");
        server.wait_embedding(&id, "embedded");
        let status = server.ok(&["embeddings", "status"]);
        assert_eq!(status["requested_device"], "auto");
        assert_eq!(status["device"], "cpu");
        assert_eq!(status["backend"], "cpu");
        assert_eq!(
            status["fallback_reason"],
            "accelerator initialization failed"
        );
        assert_fallback_warning(&server);
        let checks = server.ok(&["doctor"])["checks"].clone();
        assert_eq!(checks["model"]["status"], "warn");
        assert_eq!(checks["model"]["details"]["device"], "cpu");
        assert!(checks.get("endpoint").is_none());
        assert_eq!(
            server.ok(&["recall", "--mode", "semantic", "invoice"])["results"][0]["id"],
            id
        );

        // Unreadable queue metadata must not turn a local model into a missing endpoint.
        let db = rusqlite::Connection::open(server.home.path().join("memi.db")).unwrap();
        db.execute("UPDATE meta SET value=x'ff' WHERE key='embedding.dims'", [])
            .unwrap();
        let doctor = server.run(&["doctor"]);
        assert_eq!(doctor.status.code(), Some(3));
        let failed = super::server::value(&doctor)["checks"].clone();
        assert_eq!(failed["embeddings"]["status"], "fail");
        assert!(failed.get("endpoint").is_none());
        assert_eq!(failed["model"], checks["model"]);
    }

    #[test]
    fn failed_local_replacement_with_the_same_label_preserves_vectors() {
        let home = TestHome::new();
        let endpoint = super::FakeEmbedder::start();
        fs::write(
            home.path().join("config.toml"),
            format!(
                "[embedding]\nmodel='fixtures/encoder'\nurl='{}'\ndims=768\n",
                endpoint.url
            ),
        )
        .unwrap();
        let mut original = TestServer::start(home.clone(), &[], &[]);
        let id = remember(&original, "invoice");
        original.wait_embedding(&id, "embedded");
        let fingerprint = original.space_fingerprint();
        assert!(original.stop().success());
        let repo = "fixtures/encoder";
        bert(&snapshot(&home, repo, "", repo).join(repo), true);
        configure_home(&home, false, "model = 'fixtures/encoder'\ndims = 768\n");
        let mut failed = TestServer::start(home.clone(), &[], &[]);
        assert_eq!(model_failure(&failed)["embedded"], 0);
        assert_eq!(failed.space_fingerprint(), fingerprint);
        let hybrid = failed.ok(&["recall", "invoice"]);
        assert_eq!(hybrid["results"][0]["id"], id);
        assert_eq!(hybrid["degraded"][0]["reason"], "model_unavailable");
        assert!(failed.stop().success());
        fs::write(
            home.path().join("config.toml"),
            format!(
                "[embedding]\nmodel='fixtures/encoder'\nurl='{}'\ndims=768\n",
                endpoint.url
            ),
        )
        .unwrap();
        let calls = endpoint.requests().len();
        let restored = TestServer::start(home, &[], &[]);
        assert_eq!(restored.wait_embedding(&id, "embedded")["attempts"], 1);
        assert_eq!(endpoint.requests().len(), calls);
    }

    #[cfg(feature = "test-hooks")]
    #[test]
    fn compatible_runtime_gpu_fallback_keeps_the_index() {
        let repo = "fixtures/encoder";
        let home = TestHome::embedding_home();
        fs::write(home.path().join("config.toml"), "[embedding]\nprovider = \"fastembed\"\nmodel = \"fixtures/encoder\"\ndevice = \"auto\"\nauto_download = false\n").unwrap();
        bert(&snapshot(&home, repo, "", repo).join(repo), true);
        let server = TestServer::start(
            home,
            &[],
            &[
                ("MEMI_TEST_EMBEDDING_DEVICE_FAILURE", "runtime"),
                ("MEMI_TEST_EMBEDDING_HOLD_MS", "800"),
            ],
        );
        let id = remember(&server, "hold invoice");
        server.wait_embedding(&id, "embedded");
        assert_eq!(server.ok(&["embeddings", "status"])["backend"], "cuda");
        let result = server.ok(&["recall", "fallback invoice"]);
        assert_eq!(result["degraded"][0]["reason"], "reembedding");
        assert!(result["results"].as_array().unwrap().iter().all(|hit| {
            !hit["matched_by"]
                .as_array()
                .unwrap()
                .iter()
                .any(|signal| signal == "semantic")
        }));
        assert_eq!(
            server.ok(&["recall", "--mode", "keyword", "invoice"])["results"][0]["id"],
            id
        );
        // The comparison replays the held document. Reuse does not emit another completion.
        assert_eq!(server.ok(&["embeddings", "status"])["pending"], 1);
        let waited = server.ok(&["wait", "--ids", &id, "--timeout", "3s"]);
        assert_eq!(waited["embedded"], 1);
        let until = Instant::now() + Duration::from_secs(8);
        loop {
            let status = server.ok(&["embeddings", "status"]);
            if status["backend"] == "cpu" && status["embedded"] == 1 {
                assert_eq!(status["fallback_reason"], "accelerator inference failed");
                break;
            }
            assert!(Instant::now() < until, "{status}");
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(
            server.ok(&["recall", "--mode", "semantic", "fallback invoice"])["results"][0]["id"],
            id
        );
        assert_fallback_warning(&server);
        assert_eq!(server.stderr().matches("live memories queued").count(), 1);
    }

    #[cfg(feature = "test-hooks")]
    #[test]
    fn backend_switch_rebuilds_when_the_longest_input_disagrees() {
        let repo = "fixtures/encoder";
        let home = home("model = \"fixtures/encoder\"\n");
        bert(&snapshot(&home, repo, "", repo).join(repo), true);
        let mut prior = TestServer::start(home.clone(), &[], &[]);
        let mut ids = super::remember_many(&prior, 4);
        // The plain template omits titles. Long summaries must not displace
        // the longest actual model input from the comparison sample.
        for id in &ids {
            prior.ok(&[
                "write",
                "--id",
                id,
                "--summary",
                "A detailed summary that does not appear in the model input",
            ]);
        }
        let longest = remember(&prior, "A longer invoice with an extended payment schedule");
        ids.push(longest.clone());
        for id in &ids {
            prior.wait_embedding(id, "embedded");
        }
        assert!(prior.stop().success());
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let store = memi::store::Store::open(&home.path().join("memi.db")).unwrap();
        runtime.block_on(async {
            store
                .write(move |tx, _| {
                    let (rowid, bytes): (i64, Vec<u8>) = tx.query_row(
                        "SELECT rowid,embedding FROM memory_vectors
                    WHERE memory_id=(SELECT id FROM memories WHERE public_id=?1)",
                        [longest],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )?;
                    let opposite: Vec<u8> = bytes
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .flat_map(|&bytes| (-f32::from_le_bytes(bytes)).to_le_bytes())
                        .collect();
                    tx.execute(
                        "UPDATE memory_vectors SET embedding=?1 WHERE rowid=?2",
                        rusqlite::params![opposite, rowid],
                    )?;
                    Ok(())
                })
                .await
                .unwrap();
            store.close().await.unwrap();
        });
        fs::write(home.path().join("config.toml"), "[embedding]\nprovider='fastembed'\nmodel='fixtures/encoder'\ndevice='auto'\nauto_download=false\n").unwrap();
        let server = TestServer::start(
            home,
            &[],
            &[("MEMI_TEST_EMBEDDING_DEVICE_FAILURE", "runtime")],
        );
        wait_for_log(
            &server,
            "embedding backend comparison failed; rebuilding index",
        );
        for id in ids {
            server.wait_embedding(&id, "embedded");
        }
        assert_eq!(server.ok(&["embeddings", "status"])["backend"], "cuda");
        assert!(server.stderr().contains("live memories queued"));
    }

    #[cfg(feature = "test-hooks")]
    #[test]
    fn runtime_gpu_and_cpu_failure_degrades_without_retrying() {
        let repo = "fixtures/encoder";
        let home = TestHome::embedding_home();
        fs::write(home.path().join("config.toml"), "[embedding]\nprovider = \"fastembed\"\nmodel = \"fixtures/encoder\"\ndevice = \"auto\"\nauto_download = false\n").unwrap();
        bert(&snapshot(&home, repo, "", repo).join(repo), true);
        let server = TestServer::start(
            home,
            &["--http=false"],
            &[
                ("MEMI_TEST_EMBEDDING_DEVICE_FAILURE", "runtime"),
                ("MEMI_TEST_EMBEDDING_CPU_FAILURE", "1"),
            ],
        );
        let id = remember(&server, "invoice");
        server.wait_embedding(&id, "embedded");
        assert_eq!(server.ok(&["embeddings", "status"])["backend"], "cuda");
        assert_eq!(
            server.ok(&["recall", "fallback invoice"])["degraded"][0]["reason"],
            "model_unavailable"
        );
        let status = server.ok(&["embeddings", "status"]);
        assert_eq!(status["model_state"], "failed");
        assert!(status["device"].is_null() && status["backend"].is_null());
        assert_eq!(status["fallback_reason"], "accelerator inference failed");
        let new_id = remember(&server, "receipt");
        assert_eq!(
            server.ok(&["recall", "--mode", "keyword", "receipt"])["results"][0]["id"],
            new_id
        );
        let result = server
            .home
            .run(&["recall", "--mode", "semantic", "another invoice"]);
        let fault = crate::server::fault(&result, 2, "embedding_unavailable");
        assert_eq!(fault["details"]["reason"], "model_unavailable");
        assert_fallback_warning(&server);
        assert_eq!(preparations(&server), 2);
    }

    #[cfg(feature = "test-hooks")]
    fn assert_fallback_warning(server: &TestServer) {
        let log = server.stderr();
        let warnings: Vec<_> = log
            .lines()
            .filter(|line| line.contains("local embedding is falling back to CPU"))
            .collect();
        assert_eq!(warnings.len(), 1, "{log}");
        assert!(warnings[0].contains("WARN"), "{log}");
    }

    #[cfg(feature = "test-hooks")]
    fn preparations(server: &TestServer) -> usize {
        server
            .stderr()
            .matches("test local model preparation started")
            .count()
    }

    #[cfg(feature = "test-hooks")]
    #[test]
    fn unload_and_wake_on_demand() {
        let repo = "fixtures/encoder";
        let home = home("model = \"fixtures/encoder\"\n");
        bert(&snapshot(&home, repo, "", repo).join(repo), true);
        let clock = home.path().join("idle-clock-ms");
        set_idle_clock(&clock, 0);
        let args: &[&str] = if cfg!(feature = "ui") { &["--ui"] } else { &[] };
        let server = TestServer::start(
            home,
            args,
            &[
                ("MEMI_TEST_EMBEDDING_CLOCK", clock.to_str().unwrap()),
                ("MEMI_TEST_SCALE", "0.01"),
                ("MEMI_TEST_EMBEDDING_HOLD_MS", "1000"),
            ],
        );
        let id = remember(&server, "invoice");
        server.wait_embedding(&id, "embedded");
        set_idle_clock(&clock, 600_000);
        let until = Instant::now() + Duration::from_secs(3);
        loop {
            let status = server.ok(&["embeddings", "status"]);
            if status["model_state"] == "unloaded" {
                assert_eq!(status["embedded"], 1);
                assert!(status["device"].is_null() && status["backend"].is_null());
                break;
            }
            assert!(Instant::now() < until, "model stayed loaded: {status}");
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(
            server.ok(&["recall", "--mode", "keyword", "invoice"])["results"][0]["id"],
            id
        );
        assert_eq!(
            server.ok(&["embeddings", "status"])["model_state"],
            "unloaded"
        );
        assert_eq!(
            server.ok(&["similar", &id])["results"],
            serde_json::json!([])
        );
        #[cfg(feature = "ui")]
        {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            let map: serde_json::Value = runtime.block_on(async {
                reqwest::Client::builder()
                    .tls_certs_only([])
                    .no_proxy()
                    .timeout(Duration::from_secs(3))
                    .build()
                    .unwrap()
                    .post(format!("{}/ui/api/map", server.ui_url()))
                    .json(&serde_json::json!({}))
                    .send()
                    .await
                    .unwrap()
                    .error_for_status()
                    .unwrap()
                    .json()
                    .await
                    .unwrap()
            });
            assert_eq!(map["rows"][0]["id"], id);
        }
        let checks = server.ok(&["doctor"])["checks"].clone();
        assert_eq!(checks["model"]["status"], "ok");
        assert!(checks.get("endpoint").is_none());
        assert_eq!(
            server.ok(&["embeddings", "status"])["model_state"],
            "unloaded"
        );
        assert_eq!(preparations(&server), 1);
        std::thread::scope(|scope| {
            let first =
                scope.spawn(|| server.ok(&["recall", "--mode", "semantic", "hold invoice"]));
            wait_for_held_inference(&server);
            let workers: Vec<_> = ["invoice", "unpaid bill", "payment"]
                .into_iter()
                .map(|text| {
                    let server = &server;
                    scope.spawn(move || server.ok(&["recall", "--mode", "semantic", text]))
                })
                .collect();
            wait_for_log(&server, "test local inference queued");
            assert_eq!(preparations(&server), 1);
            let status = server.ok(&["embeddings", "status"]);
            assert_eq!(status["model_state"], "loading");
            assert!(status["device"].is_null() && status["backend"].is_null());
            assert_eq!(first.join().unwrap()["results"][0]["id"], id);
            for worker in workers {
                assert_eq!(worker.join().unwrap()["results"][0]["id"], id);
            }
        });
        assert_eq!(
            server.ok(&["similar", "--query", "payment reminder"])["results"][0]["id"],
            id
        );
        assert_eq!(preparations(&server), 2);
        let status = server.ok(&["embeddings", "status"]);
        assert_eq!(status["embedded"], 1);
        assert_eq!(status["model_state"], "ready");
        assert_eq!(
            server
                .stderr()
                .matches("embedding configuration changed; live memories queued")
                .count(),
            1
        );
    }

    #[cfg(feature = "test-hooks")]
    #[test]
    fn local_cold_start_falls_back_and_discards_late_results() {
        let repo = "fixtures/encoder";
        let home = home(
            "model = \"fixtures/encoder\"\nidle_timeout = \"500ms\"\n[retrieval]\nsemantic_budget_ms = 80\n",
        );
        bert(&snapshot(&home, repo, "", repo).join(repo), true);
        let clock = home.path().join("idle-clock-ms");
        set_idle_clock(&clock, 0);
        let server = TestServer::start(
            home,
            &[],
            &[
                ("MEMI_TEST_EMBEDDING_CLOCK", clock.to_str().unwrap()),
                ("MEMI_TEST_SCALE", "0.01"),
                ("MEMI_TEST_EMBEDDING_HOLD_MS", "500"),
            ],
        );
        let id = remember(&server, "invoice");
        server.wait_embedding(&id, "embedded");
        set_idle_clock(&clock, 500);
        let until = Instant::now() + Duration::from_secs(3);
        while server.ok(&["embeddings", "status"])["model_state"] != "unloaded" {
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(10));
        }
        let answer = server.ok(&["recall", "hold invoice"]);
        assert_eq!(answer["degraded"][0]["reason"], "endpoint_timeout");
        assert_eq!(answer["results"][0]["id"], id);
        assert_eq!(
            answer["results"][0]["matched_by"],
            serde_json::json!(["keyword"])
        );
        let until = Instant::now() + Duration::from_secs(3);
        while server.ok(&["embeddings", "status"])["model_state"] != "ready" {
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(10));
        }
        let answer = server.ok(&["recall", "hold invoice"]);
        assert_eq!(
            answer["degraded"][0]["reason"], "endpoint_timeout",
            "a late result was cached"
        );
    }

    #[cfg(feature = "test-hooks")]
    fn set_idle_clock(clock: &Path, millis: u64) {
        let next = clock.with_extension("next");
        fs::write(&next, millis.to_string()).unwrap();
        fs::rename(next, clock).unwrap();
    }

    #[cfg(feature = "test-hooks")]
    #[test]
    fn cpu_threads_limit_native_pools() {
        let repo = "fixtures/encoder";
        let home = home("model = \"fixtures/encoder\"\ncpu_threads = 2\n");
        bert(&snapshot(&home, repo, "", repo).join(repo), true);
        let server = TestServer::start(
            home,
            &[],
            &[
                ("RAYON_NUM_THREADS", "4"),
                ("CANDLE_NUM_THREADS", "4"),
                ("MEMI_TEST_EMBEDDING_EXPECT_CPU_THREADS", "2"),
                ("MEMI_TEST_EMBEDDING_DEVICE_FAILURE", "runtime"),
            ],
        );
        let id = remember(&server, "invoice");
        server.wait_embedding(&id, "embedded");
        let status = server.ok(&["embeddings", "status"]);
        assert_eq!(status["requested_device"], "cpu");
        assert_eq!(status["backend"], "cpu");
        assert!(status["fallback_reason"].is_null());
    }

    #[test]
    fn keep_warm_or_busy() {
        let repo = "fixtures/encoder";
        let home = home("model = \"fixtures/encoder\"\nidle_timeout = \"0\"\n");
        bert(&snapshot(&home, repo, "", repo).join(repo), true);
        let server = TestServer::start(home, &[], &[]);
        let id = remember(&server, "invoice");
        server.wait_embedding(&id, "embedded");
        std::thread::sleep(Duration::from_millis(250));
        assert_eq!(server.ok(&["embeddings", "status"])["model_state"], "ready");
    }

    #[cfg(feature = "test-hooks")]
    #[test]
    fn busy_at_the_idle_boundary() {
        let repo = "fixtures/encoder";
        let home = home("model = \"fixtures/encoder\"\nidle_timeout = \"500ms\"\n");
        bert(&snapshot(&home, repo, "", repo).join(repo), true);
        let clock = home.path().join("idle-clock-ms");
        set_idle_clock(&clock, 0);
        let server = TestServer::start(
            home,
            &[],
            &[
                ("MEMI_TEST_EMBEDDING_CLOCK", clock.to_str().unwrap()),
                ("MEMI_TEST_SCALE", "0.01"),
                ("MEMI_TEST_EMBEDDING_HOLD_MS", "2000"),
            ],
        );
        let id = remember(&server, "invoice");
        server.wait_embedding(&id, "embedded");
        std::thread::scope(|scope| {
            let query =
                scope.spawn(|| server.ok(&["recall", "--mode", "semantic", "hold invoice"]));
            wait_for_held_inference(&server);
            let queued =
                scope.spawn(|| server.ok(&["recall", "--mode", "semantic", "queued invoice"]));
            wait_for_log(&server, "test local inference queued");
            set_idle_clock(&clock, 500);
            wait_for_log(&server, "test idle check: busy at 500ms");
            assert_eq!(server.ok(&["embeddings", "status"])["model_state"], "ready");
            assert_eq!(query.join().unwrap()["results"][0]["id"], id);
            assert_eq!(queued.join().unwrap()["results"][0]["id"], id);
        });
        assert_eq!(server.ok(&["embeddings", "status"])["model_state"], "ready");
        assert_eq!(preparations(&server), 1);
    }

    #[cfg(feature = "test-hooks")]
    #[test]
    fn stop_during_long_inference() {
        let repo = "fixtures/encoder";
        let home = home("model = \"fixtures/encoder\"\n");
        bert(&snapshot(&home, repo, "", repo).join(repo), true);
        let mut server = TestServer::start(
            home.clone(),
            &[],
            &[("MEMI_TEST_EMBEDDING_HOLD_MS", "15000")],
        );
        let completed = remember(&server, "previous invoice");
        server.wait_embedding(&completed, "embedded");
        let unfinished = remember(&server, "hold invoice");
        wait_for_held_inference(&server);
        assert_eq!(
            server.ok(&["--deadline", "500ms", "get", &unfinished])["memories"][0]["embedding"]["state"],
            "pending"
        );
        assert!(server.stop().success());
        let restarted = TestServer::start(home, &[], &[]);
        restarted.wait_embedding(&unfinished, "embedded");
        assert_eq!(
            restarted.wait_embedding(&completed, "embedded")["attempts"],
            1
        );
    }

    #[cfg(feature = "test-hooks")]
    #[test]
    fn late_local_batch_cannot_embed_an_edited_record() {
        let repo = "fixtures/encoder";
        let home = home("model = \"fixtures/encoder\"\n");
        bert(&snapshot(&home, repo, "", repo).join(repo), true);
        let server = TestServer::start(home, &[], &[("MEMI_TEST_EMBEDDING_HOLD_MS", "600")]);
        let id = remember(&server, "hold invoice");
        wait_for_held_inference(&server);
        server.ok(&["write", "--id", &id, "updated payment terms"]);
        assert_eq!(
            server.ok(&["get", &id])["memories"][0]["embedding"]["state"],
            "pending"
        );
        server.wait_embedding(&id, "embedded");
        let events = server.ok(&["events", "--kind", "embedding.completed"]);
        assert_eq!(events["events"].as_array().unwrap().len(), 1);
        assert_eq!(events["events"][0]["ids"], serde_json::json!([id]));
        let current = server.ok(&["get", &id]);
        assert_eq!(current["memories"][0]["text"], "updated payment terms");
        assert_eq!(current["memories"][0]["embedding"]["attempts"], 1);
    }

    #[cfg(feature = "test-hooks")]
    #[test]
    fn adaptive_local_batch_sizing() {
        assert_local_batches("", &[4, 4, 4, 1]);
    }

    #[cfg(feature = "test-hooks")]
    #[test]
    fn local_batch_size_override() {
        let high = assert_local_batches("batch_size = 16\n", &[13]);
        assert_local_batches("batch_size = 2\n", &[2, 2, 2, 2, 2, 2, 1]);
        assert_ne!(
            high,
            local_batches(""),
            "an explicit ceiling of 16 must override the adaptive default"
        );
    }

    #[cfg(feature = "test-hooks")]
    fn assert_local_batches(config: &str, expected: &[usize]) -> Vec<usize> {
        let counts = local_batches(config);
        assert_eq!(counts, expected);
        counts
    }

    #[cfg(feature = "test-hooks")]
    fn local_batches(config: &str) -> Vec<usize> {
        let repo = "fixtures/encoder";
        let home = TestHome::embedding_home();
        let mut prior = TestServer::start(home.clone(), &[], &[]);
        let ids = super::remember_many(&prior, 13);
        assert!(prior.stop().success());
        configure_home(
            &home,
            false,
            &format!("model = \"{repo}\"\ncpu_threads = 2\n{config}"),
        );
        bert(&snapshot(&home, repo, "", repo).join(repo), true);
        let server = TestServer::start(home, &[], &[("MEMI_TEST_EMBEDDING_BATCH_TRACE", "1")]);
        for id in ids {
            server.wait_embedding(&id, "embedded");
        }
        server
            .stderr()
            .lines()
            .filter_map(|line| {
                line.split_once("test local batch inputs: ")
                    .map(|(_, count)| count.trim().parse().unwrap())
            })
            .collect()
    }

    #[cfg(feature = "test-hooks")]
    #[test]
    fn interactive_demand_during_reindex() {
        let repo = "fixtures/encoder";
        let home = home(
            "model = \"fixtures/encoder\"\ncpu_threads = 2\nbatch_size = 1\n[retrieval]\nsemantic_budget_ms = 1800\n",
        );
        bert(&snapshot(&home, repo, "", repo).join(repo), true);
        let clock = home.path().join("idle-clock-ms");
        set_idle_clock(&clock, 0);
        let server = TestServer::start(
            home,
            &[],
            &[
                ("MEMI_TEST_EMBEDDING_CLOCK", clock.to_str().unwrap()),
                ("MEMI_TEST_EMBEDDING_EXPECT_CPU_THREADS", "2"),
                ("MEMI_TEST_EMBEDDING_HOLD_MS", "1200"),
            ],
        );
        let id = remember(&server, "previous invoice");
        server.wait_embedding(&id, "embedded");
        std::thread::scope(|scope| {
            let first =
                scope.spawn(|| server.ok(&["recall", "--mode", "semantic", "hold invoice"]));
            wait_for_held_inference(&server);
            let pending = remember(&server, "hold invoice");
            wait_for_log(&server, "test local inference queued");
            let later = remember(&server, "later invoice");
            assert_eq!(
                server.ok(&[
                    "--deadline",
                    "500ms",
                    "recall",
                    "--mode",
                    "keyword",
                    "later invoice"
                ])["results"][0]["id"],
                later
            );
            let query = server.ok(&["recall", "--mode", "semantic", "previous invoice"]);
            assert_eq!(query["results"][0]["id"], id);
            assert_eq!(
                server.ok(&["get", &pending])["memories"][0]["embedding"]["state"],
                "pending"
            );
            first.join().unwrap();
            server.wait_embedding(&later, "embedded");
        });
        let before = server.stderr().matches("test local inference held").count();
        assert_eq!(server.ok(&["embeddings", "reindex"])["queued"], 3);
        let until = Instant::now() + Duration::from_secs(3);
        while server.stderr().matches("test local inference held").count() == before {
            assert!(
                Instant::now() < until,
                "reindex did not start its held batch"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(server.ok(&["embeddings", "status"])["pending"], 2);
        let query = server.ok(&["recall", "--mode", "semantic", "updated invoice query"]);
        assert!(
            query["results"]
                .as_array()
                .unwrap()
                .iter()
                .any(|hit| hit["id"] == id)
        );
    }

    #[cfg(feature = "test-hooks")]
    fn wait_for_held_inference(server: &TestServer) {
        wait_for_log(server, "test local inference held");
    }

    #[cfg(feature = "test-hooks")]
    fn wait_for_log(server: &TestServer, message: &str) {
        let until = Instant::now() + Duration::from_secs(2);
        while !server.stderr().contains(message) {
            assert!(Instant::now() < until, "{}", server.stderr());
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn short_context_one_body_token() {
        let repo = "fixtures/encoder";
        let home = home("model = \"fixtures/encoder\"\nmax_tokens = 3\n");
        bert(&snapshot(&home, repo, "", repo).join(repo), true);
        let server = TestServer::start(home, &[], &[]);
        let id = remember(&server, &"invoice ".repeat(12));
        let embedding = server.wait_embedding(&id, "embedded");
        assert_eq!(embedding["chunks"], 12, "{embedding}");
        assert_ne!(embedding["truncated"], true);
        assert_eq!(
            server.ok(&["recall", "--mode", "semantic", "invoice"])["results"][0]["id"],
            id
        );
    }

    #[test]
    fn short_context_and_dense_text() {
        let repo = "fixtures/encoder";
        let home = home(
            "model = \"fixtures/encoder\"\nmax_tokens = 12\ndocument_template = \"{title}: {text}\"\n",
        );
        let assets = snapshot(&home, repo, "", repo).join(repo);
        bert(&assets, true);
        let definition = fs::read_to_string(assets.join("tokenizer.json"))
            .unwrap()
            .replace("\"invoice\":3", "\"invoice\":3,\"a\":3,\"##a\":3");
        write_asset(&assets, "tokenizer.json", definition);
        let server = TestServer::start(home, &[], &[]);

        let text = format!(
            "{} {} invoice",
            "漢字 élève عربى ".repeat(3),
            "a".repeat(36)
        );
        let id = remember(&server, &text);
        let embedding = server.wait_embedding(&id, "embedded");
        assert!(embedding["chunks"].as_u64().unwrap() > 1, "{embedding}");
        assert_ne!(embedding["truncated"], true);

        let id = remember(&server, &"漢字 élève عربى invoice ".repeat(80));
        let embedding = server.wait_embedding(&id, "embedded");
        assert_eq!(embedding["chunks"], 16);
        assert_eq!(embedding["truncated"], true);
    }

    #[test]
    fn appending_past_the_last_character_chunk_marks_omission() {
        let repo = "fixtures/encoder";
        let home = home("model = \"fixtures/encoder\"\nchunk_chars = 8\n");
        bert(&snapshot(&home, repo, "", repo).join(repo), true);
        let server = TestServer::start(home, &[], &[]);
        let text = "x".repeat(8 + 15 * 4);
        let id = remember(&server, &text);
        let full = server.wait_embedding(&id, "embedded");
        assert_eq!(full["chunks"], 16);
        assert_ne!(full["truncated"], true);
        server.ok(&["write", "--id", &id, &format!("{text}x")]);
        let longer = server.wait_embedding(&id, "embedded");
        assert_eq!(longer["truncated"], true, "{longer}");
    }

    #[test]
    fn short_context_title_round_trip_reuses_vectors() {
        let start = || {
            let repo = "fixtures/encoder";
            let home = home(
                "model = \"fixtures/encoder\"\nmax_tokens = 6\ndocument_template = \"{title} {text}\"\n",
            );
            bert(&snapshot(&home, repo, "", repo).join(repo), true);
            let server = TestServer::start(home, &[], &[]);
            server.wait_embedding(&remember(&server, "warm"), "embedded");
            server
        };
        let from = start();
        let write = from.ok(&["write", "--summary", "one", "two three four invoice"]);
        let id = write["memory"]["id"].as_str().unwrap();
        let original = from.wait_embedding(id, "embedded");
        let export = from.run(&["export", "--include-vectors"]);
        assert!(export.status.success());
        let to = start();
        let file = to.home.path().join("vectors.jsonl");
        fs::write(&file, export.stdout).unwrap();
        to.ok(&["import", "--in", file.to_str().unwrap()]);
        let imported = to.wait_embedding(id, "embedded");
        assert_eq!(imported["chunks"], original["chunks"]);
        assert_eq!(imported["attempts"].as_u64().unwrap_or_default(), 0);
    }

    #[test]
    fn short_context_title_boundary_changes_split() {
        let repo = "fixtures/encoder";
        let home = home(
            "model = \"fixtures/encoder\"\nmax_tokens = 6\ndocument_template = \"{title} {text}\"\n",
        );
        bert(&snapshot(&home, repo, "", repo).join(repo), true);
        let server = TestServer::start(home, &[], &[]);
        let write = server.ok(&["write", "--summary", "one", "two three four invoice"]);
        let id = write["memory"]["id"].as_str().unwrap();
        server.wait_embedding(id, "embedded");
        // Same rendered string, but the repeated title now leaves no room for any body.
        let update = server.ok(&[
            "write",
            "--id",
            id,
            "--summary",
            "one two three four",
            "invoice",
        ]);
        assert_eq!(update["memory"]["embedding"]["state"], "pending");
        let failure = server.wait_embedding(id, "failed");
        assert_eq!(failure["error"]["code"], "input_too_large");
    }

    #[test]
    fn full_title_budget_cannot_hide_a_merged_body_token() {
        let repo = "fixtures/encoder";
        let home = home(
            "model = \"fixtures/encoder\"\nmax_tokens = 4\ndocument_template = \"{title}{text}\"\n",
        );
        bert(&snapshot(&home, repo, "", repo).join(repo), true);
        let server = TestServer::start(home, &[], &[]);
        // Both the title and the full document tokenize as the same two unknown words.
        let write = server.ok(&["write", "--summary", "one two", "invoice"]);
        let id = write["memory"]["id"].as_str().unwrap();
        let failure = server.wait_embedding(id, "failed");
        assert_eq!(failure["error"]["code"], "input_too_large");
    }

    #[test]
    fn oversized_query_or_title() {
        let repo = "fixtures/encoder";
        let home = home(
            "model = \"fixtures/encoder\"\nmax_tokens = 8\ndocument_template = \"{title}: {text}\"\n",
        );
        bert(&snapshot(&home, repo, "", repo).join(repo), true);
        let server = TestServer::start(home, &[], &[]);
        let title = "عنوان 長い 見出し titre title heading";
        let id = server.ok(&["write", "--summary", title, "invoice"])["memory"]["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let healthy = remember(&server, "unpaid invoice");
        let failure = server.wait_embedding(&id, "failed");
        assert_eq!(failure["error"]["code"], "input_too_large", "{failure}");
        server.wait_embedding(&healthy, "embedded");

        let query = "invoice payment due monthly transfer payable due soon";
        let hybrid = server.ok(&["recall", query]);
        assert_eq!(hybrid["degraded"][0]["reason"], "input_too_large");
        assert!(
            hybrid["results"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r["id"] == healthy)
        );
        let semantic = server.run(&["recall", "--mode", "semantic", query]);
        assert_eq!(semantic.status.code(), Some(2));
        assert_eq!(
            super::server::value(&semantic)["error"]["details"]["reason"],
            "input_too_large"
        );
    }

    fn gemma_fixture(model: &Path) {
        tokenizer(model);
        write_asset(
            model,
            "1_Pooling/config.json",
            r#"{"embedding_dimension":768,"pooling_mode":"mean","include_prompt":true}"#,
        );
        write_asset(
            model,
            "config.json",
            r#"{
            "model_type":"embedding_gemma2",
            "text_config":{
                "attention_bias":false,"head_dim":4,"hidden_activation":"gelu_pytorch_tanh",
                "hidden_size":4,"intermediate_size":4,"num_attention_heads":1,"num_hidden_layers":1,
                "num_key_value_heads":1,"rms_norm_eps":0.000001,"vocab_size":4,"max_position_embeddings":32,
                "sliding_window":3,"layer_types":["sliding_attention"],
                "rope_parameters":{"sliding_attention":{"rope_theta":10000.0}},
                "hidden_size_per_layer_input":4,"embedding_dim":768
            }
        }"#,
        );
        let identity = vec![
            1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.,
        ];
        let mut tensors = vec![
            (
                "embed_tokens.weight",
                vec![4, 4],
                [[1., 2., 4., 8.]; 3]
                    .into_iter()
                    .chain([[8., 4., 2., 1.]])
                    .flatten()
                    .collect(),
            ),
            (
                "ple.per_layer_model_projection.weight",
                vec![4, 4],
                identity.clone(),
            ),
            ("ple.per_layer_projection_norm.weight", vec![4], vec![1.; 4]),
            ("norm.weight", vec![4], vec![1.; 4]),
            (
                "embedding_projection.weight",
                vec![768, 4],
                identity.repeat(192),
            ),
            ("layers.0.layer_scalar", vec![1], vec![1.]),
        ];
        for name in [
            "layers.0.self_attn.q_proj.weight",
            "layers.0.self_attn.k_proj.weight",
            "layers.0.self_attn.v_proj.weight",
            "layers.0.self_attn.o_proj.weight",
            "layers.0.mlp.gate_proj.weight",
            "layers.0.mlp.up_proj.weight",
            "layers.0.mlp.down_proj.weight",
            "layers.0.ple_block.per_layer_input_gate.weight",
            "layers.0.ple_block.per_layer_projection.weight",
        ] {
            tensors.push((name, vec![4, 4], identity.clone()));
        }
        for name in [
            "layers.0.self_attn.q_norm.weight",
            "layers.0.self_attn.k_norm.weight",
            "layers.0.input_layernorm.weight",
            "layers.0.post_attention_layernorm.weight",
            "layers.0.pre_feedforward_layernorm.weight",
            "layers.0.post_feedforward_layernorm.weight",
            "layers.0.ple_block.post_per_layer_input_norm.weight",
        ] {
            tensors.push((name, vec![4], vec![1.; 4]));
        }
        write_weights(
            model,
            tensors
                .into_iter()
                .map(|(name, shape, data)| (format!("language_model.{name}"), shape, data)),
        );
    }

    #[test]
    fn semantic_recall_returns_later_token_window() {
        let repo = "google/embeddinggemma-2";
        let home = home(
            "max_tokens = 6\ndocument_template = \"{title} {text}\"\nquery_template = \"heading {text}\"\n",
        );
        gemma_fixture(&snapshot(&home, repo, "", repo).join(repo));
        let server = TestServer::start(home, &[], &[]);
        let write = server.ok(&[
            "write",
            "--summary",
            "heading",
            "one two three four five invoice",
        ]);
        let id = write["memory"]["id"].as_str().unwrap();
        assert_eq!(server.wait_embedding(id, "embedded")["chunks"], 3);

        let recall = server.ok(&[
            "recall",
            "--mode",
            "semantic",
            "--explain",
            "ur five invoice",
        ]);
        let hit = &recall["results"][0];
        assert_eq!(hit["id"], id);
        assert_eq!(hit["explain"]["semantic"]["chunk"], 2, "{hit}");
        assert_eq!(hit["snippet"], "ur five invoice");
    }

    #[test]
    fn local_inference_needs_no_listener() {
        let home = TestHome::embedding_home();
        write_asset(
            home.path(),
            "config.toml",
            "[embedding]\nprovider = \"fastembed\"\n",
        );
        let repo = "google/embeddinggemma-2";
        gemma_fixture(&snapshot(&home, repo, "", repo).join(repo));
        let server = TestServer::start(home, &["--http=false"], &[]);
        let id = remember(&server, "invoice");
        server.wait_embedding(&id, "embedded");
        let result = server.ok(&["recall", "--mode", "semantic", "invoice"]);
        assert_eq!(result["results"][0]["id"], id);
        let status = server.ok(&["embeddings", "status"]);
        assert_eq!(status["model"], repo);
        assert_eq!(status["requested_device"], "auto");
        assert!(status["endpoint"].is_null());
        #[cfg(not(any(feature = "cuda", feature = "metal")))]
        {
            assert_eq!(status["backend"], "cpu");
            assert!(status["fallback_reason"].is_null());
            assert!(
                !server
                    .stderr()
                    .contains("local embedding is falling back to CPU")
            );
        }
        assert_eq!(server.ok(&["server", "status"])["http"]["enabled"], false);
    }

    #[test]
    fn explicit_gguf_and_separate_tokenizer() {
        let home = home(
            "model = \"fixtures/quantized\"\nfile = \"weights/exact.gguf\"\ntokenizer = \"fixtures/tokenizer\"\n",
        );
        // A corrupt exact file must fail as GGUF; neither the model's missing tokenizer
        // nor valid safetensors next to it should be consulted instead.
        let snapshot = snapshot(
            &home,
            "fixtures/quantized",
            "weights/exact.gguf",
            "fixtures/tokenizer",
        );
        let model = snapshot.join("fixtures/quantized");
        bert(&model, true);
        fs::remove_file(model.join("tokenizer.json")).unwrap();
        write_asset(&model, "weights/exact.gguf", b"not GGUF");
        tokenizer(&snapshot.join("fixtures/tokenizer"));
        let mut server = TestServer::start(home.clone(), &[], &[]);
        let status = model_failure(&server);
        assert!(
            status["last_error"]["message"]
                .as_str()
                .unwrap()
                .contains("weights/exact.gguf"),
            "{status}"
        );
        assert!(server.stop().success());
        qwen_gguf(&model.join("weights/exact.gguf"));
        let server = TestServer::start(home, &[], &[]);
        let id = remember(&server, "invoice due Friday");
        server.wait_embedding(&id, "embedded");
        assert_eq!(
            server.ok(&["recall", "--mode", "semantic", "invoice"])["results"][0]["id"],
            id
        );
        assert_eq!(server.ok(&["embeddings", "status"])["dims"], 32);
    }

    #[test]
    fn qwen_safetensors_with_model_prefix() {
        let home = home("model = \"fixtures/qwen\"\n");
        let repo = "fixtures/qwen";
        let root = snapshot(&home, repo, "", repo).join(repo);
        tokenizer(&root);
        write_asset(
            &root,
            "config.json",
            r#"{
            "model_type":"qwen3","attention_bias":false,"attention_dropout":0.0,
            "head_dim":4,"hidden_act":"silu","hidden_size":4,"intermediate_size":4,
            "max_position_embeddings":32,"num_attention_heads":1,"num_hidden_layers":1,
            "num_key_value_heads":1,"rms_norm_eps":0.000001,"rope_theta":10000.0,"vocab_size":4
        }"#,
        );
        let mut tensors = vec![
            (
                "model.embed_tokens.weight".into(),
                vec![4, 4],
                [1., 2., 4., 8.].repeat(4),
            ),
            ("model.norm.weight".into(), vec![4], vec![1.; 4]),
        ];
        let identity = vec![
            1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.,
        ];
        for name in [
            "self_attn.q_proj",
            "self_attn.k_proj",
            "self_attn.v_proj",
            "self_attn.o_proj",
            "mlp.gate_proj",
            "mlp.up_proj",
            "mlp.down_proj",
        ] {
            tensors.push((
                format!("model.layers.0.{name}.weight"),
                vec![4, 4],
                identity.clone(),
            ));
        }
        for name in [
            "self_attn.q_norm",
            "self_attn.k_norm",
            "input_layernorm",
            "post_attention_layernorm",
        ] {
            tensors.push((
                format!("model.layers.0.{name}.weight"),
                vec![4],
                vec![1.; 4],
            ));
        }
        write_weights(&root, tensors);
        write_asset(
            &root,
            "1_Pooling/config.json",
            r#"{"pooling_mode_mean_tokens":true}"#,
        );
        let mut incompatible = TestServer::start(home.clone(), &[], &[]);
        let status = model_failure(&incompatible);
        assert!(
            status["last_error"]["message"]
                .as_str()
                .unwrap()
                .contains("pooling")
        );
        assert!(incompatible.stop().success());
        write_asset(
            &root,
            "1_Pooling/config.json",
            r#"{"pooling_mode_lasttoken":true}"#,
        );
        let server = TestServer::start(home, &[], &[]);
        let id = remember(&server, "invoice");
        server.wait_embedding(&id, "embedded");
        assert_eq!(
            server.ok(&["recall", "--mode", "semantic", "invoice"])["results"][0]["id"],
            id
        );
    }

    fn qwen_gguf(path: &Path) {
        use candle_core::{
            Device, Tensor,
            quantized::{
                GgmlDType, QTensor,
                gguf_file::{self, Value},
            },
        };
        let int = Value::U32;
        let meta = [
            ("general.architecture", Value::String("qwen3".into())),
            ("qwen3.embedding_length", int(32)),
            ("qwen3.attention.head_count", int(1)),
            ("qwen3.feed_forward_length", int(32)),
            ("qwen3.context_length", int(32)),
            ("qwen3.block_count", int(1)),
            ("qwen3.attention.head_count_kv", int(1)),
            ("qwen3.attention.layer_norm_rms_epsilon", Value::F32(1e-6)),
            ("qwen3.rope.freq_base", Value::F32(10000.0)),
        ];
        let table = Tensor::from_vec(
            (0..4 * 32).map(|i| (i % 32 + 1) as f32).collect::<Vec<_>>(),
            (4, 32),
            &Device::Cpu,
        )
        .unwrap();
        let norm = Tensor::new(&[1_f32; 32], &Device::Cpu).unwrap();
        let matrix = Tensor::eye(32, candle_core::DType::F32, &Device::Cpu).unwrap();
        let tokens = QTensor::quantize(&table, GgmlDType::Q4_0).unwrap();
        let norms = QTensor::quantize(&norm, GgmlDType::F32).unwrap();
        let dense = QTensor::quantize(&matrix, GgmlDType::Q4_0).unwrap();
        let tensors = [
            ("token_embd.weight", &tokens),
            ("output_norm.weight", &norms),
            ("blk.0.attn_q_norm.weight", &norms),
            ("blk.0.attn_k_norm.weight", &norms),
            ("blk.0.attn_norm.weight", &norms),
            ("blk.0.ffn_norm.weight", &norms),
            ("blk.0.attn_q.weight", &dense),
            ("blk.0.attn_k.weight", &dense),
            ("blk.0.attn_v.weight", &dense),
            ("blk.0.attn_output.weight", &dense),
            ("blk.0.ffn_gate.weight", &dense),
            ("blk.0.ffn_up.weight", &dense),
            ("blk.0.ffn_down.weight", &dense),
        ];
        let mut file = fs::File::create(path).unwrap();
        let meta: Vec<_> = meta.iter().map(|(key, value)| (*key, value)).collect();
        gguf_file::write(&mut file, &meta, &tensors).unwrap();
    }

    #[test]
    fn missing_tokenizer_or_unsupported_checkpoint() {
        let home = home("model = \"fixtures/unsupported\"\n");
        let repo = "fixtures/unsupported";
        let model = snapshot(&home, repo, "", repo).join(repo);
        bert(&model, false);
        let mut server = TestServer::start(home.clone(), &[], &[]);
        let status = model_failure(&server);
        assert!(
            status["last_error"]["message"]
                .as_str()
                .unwrap()
                .contains("pooling"),
            "{status}"
        );
        let id = remember(&server, "invoice");
        assert_eq!(
            server.ok(&["recall", "--mode", "keyword", "invoice"])["results"][0]["id"],
            id
        );
        assert!(server.stop().success());
        bert(&model, true);
        fs::remove_file(model.join("tokenizer.json")).unwrap();
        let server = TestServer::start(home, &[], &[]);
        let status = model_failure(&server);
        assert!(
            status["last_error"]["message"]
                .as_str()
                .unwrap()
                .contains("embedding.tokenizer"),
            "{status}"
        );
    }
}
