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
            "remember",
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
            server.ok(&["remember", document])["memory"]["id"]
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
        server.ok(&["remember", document]);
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
        server.ok(&["remember", document]);
    }
    let target = server.ok(&[
        "remember",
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
    let result = run(&server, &["remember", "--wait", "45s", &text]);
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
