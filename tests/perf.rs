mod support;

#[path = "support/fake_embedder.rs"]
mod fake_embedder;

use std::{
    fs::File,
    io::{BufWriter, Write},
    time::{Duration, Instant},
};

use memi::client::Client;
use serde_json::{Value, json};
use support::server::{TestHome, TestServer, ok};

#[tokio::test]
#[ignore = "seeds 50,000 memories twice and measures end-to-end semantic recall"]
async fn perf_smoke() {
    let count: usize = std::env::var("MEMI_PERF_COUNT")
        .map_or(Ok(50_000), |value| value.parse())
        .expect("MEMI_PERF_COUNT must be an integer");
    assert!(count >= 5, "the corpus must fill a five-result page");
    let dimensions = match std::env::var("MEMI_PERF_DIMS").as_deref() {
        Ok("256") => &[256][..],
        Ok("768") => &[768][..],
        Err(std::env::VarError::NotPresent) => &[256, 768][..],
        _ => panic!("MEMI_PERF_DIMS must be 256 or 768"),
    };
    for &dims in dimensions {
        let fake = fake_embedder::FakeEmbedder::start();
        let home = TestHome::new();
        home.embedding_config(&fake.url, &format!("dims = {dims}"));
        let server = TestServer::start(home, &[], &[]);
        server.ok(&[
            "remember",
            "--scope",
            "seed",
            "--wait",
            "10s",
            "configuration probe",
        ]);
        let seed = server.run(&["export", "--scope", "seed", "--include-vectors"]);
        assert!(seed.status.success(), "{seed:?}");
        let identity = String::from_utf8(seed.stdout)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .find(|record| record["type"] == "vectors")
            .unwrap()["embedding"]
            .clone();
        assert_eq!(identity["dims"], dims);

        // Stage fake vectors through normal import to isolate recall from the worker's
        // all-neighbours duplicate detection while loading the corpus.
        let path = server.home.path().join("perf.jsonl");
        let mut file = BufWriter::new(File::create(&path).unwrap());
        let timestamp = "2025-01-01T00:00:00Z";
        writeln!(file, "{}", json!({"type":"header","format":"memi-export","version":4,"schema":4,"exported_at":timestamp})).unwrap();
        for i in 0..count {
            let id = format!("01940000-0000-7000-8000-{i:012x}");
            let text = format!("benchmark concept{i}");
            let vector = fake_embedder::vector(&text, dims);
            writeln!(
                file,
                "{}",
                json!({"type":"memory","id":id,"scope":"perf","text":text,"created_at":timestamp})
            )
            .unwrap();
            writeln!(
                file,
                "{}",
                json!({"type":"vectors","id":id,"embedding":identity,"chunks":[vector]})
            )
            .unwrap();
        }
        file.flush().unwrap();
        drop(file);
        let output = server
            .home
            .run_bounded(
                &["--deadline", "60s", "import", "--in", "perf.jsonl"],
                Duration::from_secs(360),
            )
            .expect("perf fixture import timed out");
        assert_eq!(ok(&output)["imported"], count);
        let stats = server.ok(&["stats", "--scope", "perf"]);
        assert_eq!(stats["total"], count);
        assert_eq!(stats["embedding"]["embedded"], count);
        eprintln!("loaded {count} memories at {dims} dimensions");

        let mut client = Client::connect(
            &server.home.socket(),
            tokio::time::Instant::now() + Duration::from_secs(3),
        )
        .await
        .unwrap();
        let mut samples = Vec::new();
        for i in 0..55 {
            let started = Instant::now();
            let recall = client.request("recall", json!({"query":format!("benchmark concept{}", i * 701),"scopes":["perf"],"mode":"semantic","limit":5}),
                tokio::time::Instant::now() + Duration::from_secs(5), true, false).await.unwrap();
            let elapsed = started.elapsed();
            assert_eq!(recall["results"].as_array().unwrap().len(), 5);
            if i >= 5 {
                samples.push(elapsed);
            }
        }
        samples.sort_unstable();
        let percentile =
            |p: usize| samples[(samples.len() * p).div_ceil(100) - 1].as_secs_f64() * 1_000.0;
        println!(
            "{dims} dimensions: p50={:.2} ms p95={:.2} ms (n={})",
            percentile(50),
            percentile(95),
            samples.len()
        );
    }
}

/// Design D22: neighbour summaries and `vocab check` stay bounded on 10 000 memories, one of
/// them a hub that every other memory links to.
#[test]
#[ignore = "seeds 10,000 memories with 19,998 relations and times neighbour summaries and check"]
fn neighbours_and_check_on_10k_memories() {
    const COUNT: usize = 10_000;
    let server = TestServer::new();
    let path = server.home.path().join("neighbours.jsonl");
    let mut file = BufWriter::new(File::create(&path).unwrap());
    let timestamp = "2025-01-01T00:00:00Z";
    let id = |i: usize| format!("01940000-0000-7000-8000-{i:012x}");
    writeln!(file, "{}", json!({"type":"header","format":"memi-export","version":4,"schema":4,"exported_at":timestamp})).unwrap();
    for i in 0..COUNT {
        writeln!(file, "{}", json!({"type":"memory","id":id(i),"scope":"perf","text":format!("neighbour concept{i}"),"entities":["person:alex","project:demo"],"created_at":timestamp})).unwrap();
    }
    for i in 1..COUNT {
        writeln!(file, "{}", json!({"type":"relation","from":{"memory":id(i)},"to":{"memory":id(0)},"relation":"related","created_at":timestamp})).unwrap();
        writeln!(file, "{}", json!({"type":"relation","from":{"memory":id(i)},"to":{"entity":"person:alex"},"relation":"about","created_at":timestamp})).unwrap();
    }
    file.flush().unwrap();
    drop(file);
    let output = server
        .home
        .run_bounded(
            &["--deadline", "120s", "import", "--in", "neighbours.jsonl"],
            Duration::from_secs(240),
        )
        .expect("neighbour fixture import timed out");
    assert_eq!(ok(&output)["imported"], COUNT);

    let started = Instant::now();
    let list = server.ok(&[
        "list", "--scope", "perf", "--order", "oldest", "--limit", "100",
    ]);
    let listed = started.elapsed();
    let items = list["memories"].as_array().unwrap();
    assert_eq!(items.len(), 100);
    let hub = items.iter().find(|item| item["id"] == id(0)).unwrap();
    assert_eq!(hub["neighbours"]["total"], COUNT - 1);
    assert_eq!(hub["neighbours"]["first"].as_array().unwrap().len(), 5);
    assert_eq!(items[1]["neighbours"]["total"], 2);

    let started = Instant::now();
    let recall = server.ok(&[
        "recall",
        "--mode",
        "keyword",
        "--scope",
        "perf",
        "--limit",
        "100",
        "neighbour",
    ]);
    let recalled = started.elapsed();
    assert_eq!(recall["results"].as_array().unwrap().len(), 100);

    let started = Instant::now();
    let check = server.ok(&["package", "check", "--scope", "perf"]);
    let checked = started.elapsed();
    assert_eq!(check["total"], 0, "{check}");
    eprintln!("list {listed:?}, recall {recalled:?}, check {checked:?}");
    for (name, elapsed) in [("list", listed), ("recall", recalled), ("check", checked)] {
        assert!(elapsed < Duration::from_secs(5), "{name} took {elapsed:?}");
    }
}

/// Design D10: `POST /api/map` with label terms on 10 000 memories (and `MEMI_PERF_COUNT` when
/// set) returns within 5 s. The terms step alone is timed by the ignored unit test
/// `terms_step_on_10k_rows` in `src/ui/map_terms.rs`.
#[tokio::test]
#[ignore = "seeds 10,000 memories and reads the map with label terms"]
async fn map_labels_on_10k_memories() {
    const DIMS: usize = 256;
    let mut counts = vec![10_000];
    if let Ok(value) = std::env::var("MEMI_PERF_COUNT") {
        let count = value.parse().expect("MEMI_PERF_COUNT must be an integer");
        if count != 10_000 {
            counts.push(count);
        }
    }
    for count in counts {
        let fake = fake_embedder::FakeEmbedder::start();
        let home = TestHome::new();
        home.embedding_config(&fake.url, &format!("dims = {DIMS}"));
        let server = TestServer::start(home, &["--ui", "--ui-port", "0"], &[]);
        server.ok(&[
            "remember",
            "--scope",
            "seed",
            "--wait",
            "10s",
            "configuration probe",
        ]);
        let seed = server.run(&["export", "--scope", "seed", "--include-vectors"]);
        assert!(seed.status.success(), "{seed:?}");
        let identity = String::from_utf8(seed.stdout)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .find(|record| record["type"] == "vectors")
            .unwrap()["embedding"]
            .clone();
        let path = server.home.path().join("map-labels.jsonl");
        let mut file = BufWriter::new(File::create(&path).unwrap());
        let timestamp = "2025-01-01T00:00:00Z";
        writeln!(file, "{}", json!({"type":"header","format":"memi-export","version":4,"schema":4,"exported_at":timestamp})).unwrap();
        let words = [
            "scheduler",
            "billing",
            "cluster",
            "rollout",
            "invoice",
            "gateway",
            "storage",
            "network",
        ];
        for i in 0..count {
            let id = format!("01940000-0000-7000-8000-{i:012x}");
            let text = format!(
                "the {} of the {} needs a review of {} deployments before concept{i}",
                words[i % 8],
                words[(i / 8) % 8],
                words[(i / 64) % 8]
            );
            let vector = fake_embedder::vector(&text, DIMS);
            writeln!(
                file,
                "{}",
                json!({"type":"memory","id":id,"scope":"perf","text":text,
                    "topics":[words[i % 8], words[(i / 3) % 8]],
                    "entities":["person:alex","project:demo"],
                    "created_at":timestamp})
            )
            .unwrap();
            writeln!(
                file,
                "{}",
                json!({"type":"vectors","id":id,"embedding":identity,"chunks":[vector]})
            )
            .unwrap();
        }
        file.flush().unwrap();
        drop(file);
        let output = server
            .home
            .run_bounded(
                &["--deadline", "60s", "import", "--in", "map-labels.jsonl"],
                Duration::from_secs(360),
            )
            .expect("map fixture import timed out");
        assert_eq!(ok(&output)["imported"], count);

        let url = format!("{}/api/map", server.ui_url());
        let client = reqwest::Client::builder()
            .tls_certs_only([])
            .no_proxy()
            .timeout(Duration::from_secs(60))
            .build()
            .unwrap();
        let started = Instant::now();
        let response = client.post(&url).json(&json!({})).send().await.unwrap();
        let body = response.bytes().await.unwrap();
        let elapsed = started.elapsed();
        let map: Value = serde_json::from_slice(&body).unwrap();
        // The corpus plus the probe memory that read the embedding identity.
        assert_eq!(map["rows"].as_array().unwrap().len(), count + 1);
        assert!(!map["terms"].as_array().unwrap().is_empty());
        // Design D10: the bytes the label terms add to the response (the three fields' JSON values).
        let added: usize = ["terms", "row_terms_u32le", "row_term_starts_u32le"]
            .iter()
            .map(|field| map[*field].to_string().len())
            .sum();
        eprintln!(
            "map read of {count} memories: {elapsed:?}, {} bytes, {} terms, {added} bytes of label terms",
            body.len(),
            map["terms"].as_array().unwrap().len()
        );
        if count <= 10_000 {
            assert!(
                elapsed < Duration::from_secs(5),
                "map read took {elapsed:?}"
            );
        }
    }
}
