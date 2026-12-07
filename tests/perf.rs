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
        writeln!(file, "{}", json!({"type":"header","format":"memi-export","version":2,"schema":2,"exported_at":timestamp})).unwrap();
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
