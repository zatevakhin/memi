#![cfg(feature = "ui")]

#[path = "support/fake_embedder.rs"]
mod fake_embedder;
#[path = "support/sse.rs"]
mod sse;
mod support;

use std::time::Duration;

use fake_embedder::FakeEmbedder;
use sse::TestSse;
use support::server::{TestHome, TestServer};

fn fixture(extra: &str) -> (TestHome, FakeEmbedder) {
    let home = TestHome::new();
    let endpoint = FakeEmbedder::start();
    home.embedding_config(&endpoint.url, extra);
    (home, endpoint)
}

#[tokio::test]
async fn sse_sends_only_change_events() {
    let (home, _endpoint) = fixture("");
    let seed = TestServer::start(home.clone(), &[], &[]);
    let history = seed.ok(&["remember", "historical record"]);
    seed.wait_embedding(history["memory"]["id"].as_str().unwrap(), "embedded");
    drop(seed);
    let server = TestServer::start(
        home,
        &["--ui", "--ui-port", "0", "--allow-scope", "work:*", "-vv"],
        &[],
    );
    let mut stream = TestSse::connect(&server.ui_url(), None).await;
    let ready = stream.recv().await.unwrap();
    assert_eq!(ready.name, "ready");
    let head = ready.id.unwrap();
    assert!(head >= 2);
    let entry = server.ok(&["remember", "private text sentinel", "--scope", "work:test"]);
    let id = entry["memory"]["id"].as_str().unwrap();
    server.wait_embedding(id, "embedded");
    server.ok(&["update", id, "--pin"]);
    server.ok(&["get", id]);
    for (offset, kind) in [
        (1, "memory.created"),
        (2, "embedding.completed"),
        (3, "memory.updated"),
    ] {
        let frame = stream.recv().await.unwrap();
        assert_eq!(frame.name, "message");
        assert_eq!(frame.id, Some(head + offset));
        assert_eq!(frame.data["seq"], head + offset);
        assert_eq!(frame.data["kind"], kind);
        assert_eq!(frame.data["scope"], "work:test");
        assert_eq!(frame.data["ids"][0], id);
        assert!(!frame.data.to_string().contains("sentinel"));
    }
    assert!(
        server.stdout().contains("request") || server.stderr().contains("request"),
        "server did not generate request logs"
    );
    assert!(
        tokio::time::timeout(Duration::from_millis(100), stream.next())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn sse_resumes_after_the_last_sequence() {
    let (home, _endpoint) = fixture("");
    let server = TestServer::start(home, &["--ui", "--ui-port", "0"], &[]);
    let url = server.ui_url();
    let mut stream = TestSse::connect(&url, None).await;
    let ready = stream.recv().await.unwrap();
    assert_eq!(ready.name, "ready");
    assert_eq!(ready.id, Some(0));
    // Reconnect once before the first message; the ready frame carries the cursor.
    drop(stream);
    server.ok(&["remember", "first change"]);
    let mut stream = TestSse::connect(&url, ready.id).await;
    assert_eq!(stream.recv().await.unwrap().id, Some(0));
    let first = stream.recv().await.unwrap();
    assert_eq!(first.name, "message");
    assert_eq!(first.id, Some(1));
    drop(stream);
    for text in ["second change", "third change"] {
        let record = server.ok(&["remember", text]);
        server.wait_embedding(record["memory"]["id"].as_str().unwrap(), "embedded");
    }
    let backlog = server.ok(&["events", "--since", "1"]);
    let mut stream = TestSse::connect(&url, first.id).await;
    assert_eq!(stream.recv().await.unwrap().name, "ready");
    for event in backlog["events"].as_array().unwrap() {
        let frame = stream.recv().await.unwrap();
        assert_eq!(frame.name, "message");
        assert_eq!(frame.id, event["seq"].as_i64());
        assert_eq!(&frame.data, event);
    }
}

#[cfg(feature = "test-hooks")]
#[tokio::test]
async fn sse_reports_a_retention_gap() {
    let (home, _endpoint) = fixture("[events]\nmax_events = 2");
    let server = TestServer::start(
        home,
        &["--ui", "--ui-port", "0"],
        &[("MEMI_TEST_SCALE", "0.001")],
    );
    for n in 0..5 {
        let record = server.ok(&["remember", &format!("retained event {n}")]);
        server.wait_embedding(record["memory"]["id"].as_str().unwrap(), "embedded");
    }
    let oldest = tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let events = server.ok(&["events"]);
            let kept = events["events"].as_array().unwrap();
            if kept.len() == 2 && kept[0]["seq"].as_i64().unwrap() > 2 {
                break kept[0]["seq"].clone();
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    let mut stream = TestSse::connect(&server.ui_url(), Some(1)).await;
    let frame = stream.recv().await.unwrap();
    assert_eq!(frame.name, "feed-error");
    assert_eq!(frame.data["error"]["code"], "cursor_expired");
    assert_eq!(frame.data["error"]["details"]["oldest_seq"], oldest);
    assert!(stream.recv().await.is_none());
}
