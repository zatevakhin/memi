mod support;

use serde_json::{Value, json};
use support::server::{TestHome, TestServer, fault};

#[path = "support/fake_embedder.rs"]
mod fake_embedder;

fn semantic_fixture() -> (TestServer, fake_embedder::FakeEmbedder) {
    let home = TestHome::new();
    let fake = fake_embedder::FakeEmbedder::start();
    home.embedding_config(&fake.url, "");
    (TestServer::start(home, &[], &[]), fake)
}

#[test]
fn hybrid_finds_a_paraphrase() {
    let (server, fake) = semantic_fixture();
    let id = remember(&server, "The user drives an automobile to work", &[]);
    server.wait_embedding(&id, "embedded");
    let results = server.ok(&["recall", "what car does the user have"]);
    assert_eq!(results["results"][0]["id"], id);
    assert!(
        results["results"][0]["matched_by"]
            .as_array()
            .unwrap()
            .contains(&json!("semantic"))
    );
    let before = fake.requests().len();
    server.ok(&["recall", "what car does the user have"]);
    assert_eq!(fake.requests().len(), before);
}

#[test]
fn semantic_mode_ranks_by_similarity_only() {
    let (server, _fake) = semantic_fixture();
    let first = remember(&server, "car", &["--importance", "0.01"]);
    let second = remember(
        &server,
        "automobile database recipe",
        &["--importance", "1", "--pin"],
    );
    for id in [&first, &second] {
        server.wait_embedding(id, "embedded");
    }
    let response = server.ok(&["recall", "--mode", "semantic", "automobile"]);
    assert_eq!(ids(&response["results"]), [&first, &second]);
    assert!(
        response["results"]
            .as_array()
            .unwrap()
            .iter()
            .all(|hit| hit["matched_by"] == json!(["semantic"]))
    );
}

#[test]
fn keyword_mode_does_not_call_the_embedding_endpoint() {
    let (server, fake) = semantic_fixture();
    let id = remember(&server, "postgres", &[]);
    server.wait_embedding(&id, "embedded");
    let before = fake.requests().len();
    assert_eq!(ids(&recall(&server, "postgres", &[])), [&id]);
    server.ok(&["recall", "   "]);
    assert_eq!(fake.requests().len(), before);
    let results = server.ok(&["recall", "the a an"]);
    assert_eq!(fake.requests().len(), before + 1);
    assert_eq!(results["results"], json!([]));
}

#[test]
fn explain_fields() {
    let (server, _fake) = semantic_fixture();
    let id = remember(&server, "postgres", &[]);
    let paraphrase = remember(&server, "a relational data store", &[]);
    for id in [&id, &paraphrase] {
        server.wait_embedding(id, "embedded");
    }
    let results = server.ok(&["recall", "--explain", "postgres"]);
    let explanation = &results["results"][0]["explain"];
    for name in [
        "keyword",
        "semantic",
        "fused",
        "importance",
        "activation",
        "pinned",
        "weights",
    ] {
        assert!(
            explanation.get(name).is_some(),
            "missing {name}: {explanation}"
        );
    }
    assert_eq!(explanation["semantic"]["rank"], 1);
    assert!(explanation["semantic"]["similarity"].is_number());
    assert!(results["results"][1]["explain"]["keyword"]["rank"].is_null());
}

#[test]
fn match_in_a_later_chunk() {
    let (server, _fake) = semantic_fixture();
    let text = format!("{}\n\nkubernetes", "unrelated content ".repeat(333));
    let id = remember(&server, &text, &[]);
    server.wait_embedding(&id, "embedded");
    let response = server.ok(&["recall", "--mode", "semantic", "--explain", "kubernetes"]);
    assert_eq!(response["results"][0]["id"], id);
    assert!(
        response["results"][0]["explain"]["semantic"]["chunk"]
            .as_u64()
            .unwrap()
            >= 3
    );
}

#[test]
fn endpoint_down() {
    let (server, fake) = semantic_fixture();
    let id = remember(&server, "postgres", &[]);
    server.wait_embedding(&id, "embedded");
    drop(fake);
    let start = std::time::Instant::now();
    let response = server.ok(&["recall", "postgres"]);
    assert!(start.elapsed() < std::time::Duration::from_secs(3));
    assert_eq!(response["results"][0]["id"], id);
    assert_eq!(
        response["degraded"],
        json!([{"signal":"semantic","reason":"endpoint_unavailable"}])
    );
}

#[cfg(feature = "lua")]
#[test]
fn lua_semantic_results_compose_with_exact_reads() {
    let home = TestHome::new();
    let fake = fake_embedder::FakeEmbedder::start();
    home.embedding_config(&fake.url, "\n[lua]\nenabled = true\n");
    let server = TestServer::start(home, &[], &[]);
    let id = remember(&server, "postgres", &["--scope", "work"]);
    server.wait_embedding(&id, "embedded");
    let path = server.home.path().join("semantic.lua");
    std::fs::write(
        &path,
        r#"
        local results = memi.recall({query='postgres', mode='semantic'})
        local id = results.results[1].id
        return {id=memi.get(id).id, semantic=results.results[1].parts.semantic,
            hybrid=memi.recall({query='postgres',mode='hybrid'}).results[1].id,
            context=memi.context({query='postgres'}).items[1].id,
            similar=memi.similar({text='postgres'}).results[1].id}
    "#,
    )
    .unwrap();
    let evaluate = || {
        server.ok(&[
            "--scope",
            "work",
            "lua",
            "eval",
            "--in",
            path.to_str().unwrap(),
        ])
    };
    let value = evaluate()["value"].clone();
    for key in ["id", "hybrid", "context", "similar"] {
        assert_eq!(value[key], id, "{value}");
    }
    let direct = server.ok(&[
        "recall",
        "--scope",
        "work",
        "--no-touch",
        "--mode",
        "semantic",
        "postgres",
    ]);
    assert_eq!(
        value["semantic"].as_f64(),
        direct["results"][0]["parts"]["semantic"].as_f64()
    );
    assert!(fake.requests().len() >= 2);

    let calls = fake.requests().len();
    fake.configure(|b| b.latency = std::time::Duration::from_secs(2));
    std::fs::write(
        &path,
        "return memi.recall({query='a new postgres query',mode='semantic'})",
    )
    .unwrap();
    std::thread::scope(|scope| {
        let pending = scope.spawn(evaluate);
        let until = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while fake.requests().len() == calls {
            assert!(
                std::time::Instant::now() < until,
                "script did not request an embedding"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(
            server.ok(&["--deadline", "750ms", "write", "concurrent write"])["memory"]["id"]
                .is_string()
        );
        assert!(
            !pending.is_finished(),
            "write completed only after script retrieval"
        );
        assert_eq!(pending.join().unwrap()["value"]["results"][0]["id"], id);
    });
    drop(fake);
    std::fs::write(&path, "return memi.recall({query='postgres server'})").unwrap();
    let fallback = evaluate()["value"].clone();
    assert_eq!(fallback["results"][0]["id"], id);
    assert_eq!(fallback["degraded"][0]["reason"], "endpoint_unavailable");
}

#[test]
fn endpoint_slower_than_the_budget() {
    let (server, fake) = semantic_fixture();
    let status = server.ok(&["server", "status"]);
    assert_eq!(
        status["config"]["semantic_budget_ms"],
        json!({"value":3000,"source":"default"})
    );
    let id = remember(&server, "postgres", &[]);
    server.wait_embedding(&id, "embedded");
    // The budget of 3 s has room for waits that take twice as long, before the endpoint answers.
    fake.configure(|b| b.latency = std::time::Duration::from_secs(10));
    let start = std::time::Instant::now();
    let response = server.ok(&["recall", "postgres"]);
    assert!(start.elapsed() < std::time::Duration::from_secs(8));
    assert_eq!(response["results"][0]["id"], id);
    assert_eq!(
        response["degraded"],
        json!([{"signal":"semantic","reason":"endpoint_timeout","message":"semantic query budget expired (3000 ms)"}])
    );
}

#[test]
fn semantic_mode_fails_without_the_endpoint() {
    let (server, fake) = semantic_fixture();
    drop(fake);
    fault(
        &server.run(&["recall", "--mode", "semantic", "x"]),
        2,
        "embedding_unavailable",
    );
}

#[test]
fn pending_memories_are_found_by_keyword() {
    let (server, fake) = semantic_fixture();
    fake.configure(|b| b.latency = std::time::Duration::from_secs(5));
    let id = remember(&server, "postgres pending", &[]);
    let response = server.ok(&["recall", "postgres"]);
    assert_eq!(response["results"][0]["id"], id);
    assert_eq!(response["results"][0]["embedding"]["state"], "pending");
    assert_eq!(response["results"][0]["matched_by"], json!(["keyword"]));
}

#[test]
fn similar_to_a_memory() {
    let (server, fake) = semantic_fixture();
    let main = remember(&server, "automobile", &[]);
    let peer = remember(&server, "car", &[]);
    let other = remember(&server, "database", &[]);
    let excluded = remember(&server, "auto", &["--scope", "other"]);
    for id in [&main, &peer, &other, &excluded] {
        server.wait_embedding(id, "embedded");
    }
    let before = fake.requests().len();
    let result = server.ok(&["similar", &main, "--limit", "5"]);
    assert_eq!(ids(&result["results"]), [&peer, &other]);
    let scores = result["results"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["similarity"].as_f64().unwrap())
        .collect::<Vec<_>>();
    assert!(scores[0] > scores[1]);
    assert_eq!(fake.requests().len(), before);
    let result = server.ok(&["similar", "--query", "car", "--min-similarity", "0.9"]);
    assert_eq!(result["results"].as_array().unwrap().len(), 2);
}

#[test]
fn pending_memory() {
    let (server, fake) = semantic_fixture();
    fake.configure(|b| b.latency = std::time::Duration::from_secs(5));
    let id = remember(&server, "pending document", &[]);
    fault(&server.run(&["similar", &id]), 3, "embedding_pending");
}

#[test]
fn paraphrase_flagged() {
    let (server, fake) = semantic_fixture();
    let text_a = "Use pnpm, not npm";
    let text_b = "We use pnpm instead of npm";
    fake.configure(|b| {
        let mut a = vec![0.0; 768];
        a[0] = 1.0;
        let mut z = vec![0.0; 768];
        z[0] = 0.95;
        z[1] = (1.0_f32 - 0.95_f32.powi(2)).sqrt();
        b.vectors.insert(format!("title: none | text: {text_a}"), a);
        b.vectors.insert(format!("title: none | text: {text_b}"), z);
    });
    let a = remember(&server, text_a, &[]);
    let b = remember(&server, text_b, &[]);
    for id in [&a, &b] {
        server.wait_embedding(id, "embedded");
    }
    for (x, y) in [(&a, &b), (&b, &a)] {
        let reply = server.ok(&["get", "--no-touch", x]);
        let memory = &reply["memories"][0];
        assert_eq!(memory["state"], "live");
        let other = &memory["near_duplicates"][0];
        assert_eq!(other["id"], *y);
        assert!((other["similarity"].as_f64().unwrap() - 0.95).abs() < 1e-6);
    }
    assert_eq!(
        server.ok(&["query", "--has-near-duplicates"])["items"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let events = server.ok(&["events", "--kind", "memory.near_duplicate"]);
    let events = events["events"].as_array().unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0]["ids"], json!([a, b]));
}

/// Review regression for DEV-13: duplicate KNN runs before the batch commits, so a pair embedded in
/// the same batch is found by the in-memory comparison.
#[test]
fn near_duplicates_within_one_batch() {
    let (server, fake) = semantic_fixture();
    let (text_a, text_b) = ("Use pnpm, not npm", "We use pnpm instead of npm");
    let (input_a, input_b) = (
        format!("title: none | text: {text_a}"),
        format!("title: none | text: {text_b}"),
    );
    fake.configure(|b| {
        b.latency = std::time::Duration::from_millis(400);
        let mut a = vec![0.0; 768];
        a[0] = 1.0;
        let mut z = vec![0.0; 768];
        z[0] = 0.95;
        z[1] = (1.0_f32 - 0.95_f32.powi(2)).sqrt();
        b.vectors.insert(input_a.clone(), a);
        b.vectors.insert(input_b.clone(), z);
    });
    // The worker is busy with the filler while both paraphrases are queued.
    let filler = remember(&server, "unrelated filler", &[]);
    let a = remember(&server, text_a, &[]);
    let b = remember(&server, text_b, &[]);
    for id in [&filler, &a, &b] {
        server.wait_embedding(id, "embedded");
    }
    assert!(
        fake.requests()
            .iter()
            .any(|r| r.input.contains(&input_a) && r.input.contains(&input_b)),
        "expected both paraphrases in one batch"
    );
    let memory = &server.ok(&["get", "--no-touch", &a])["memories"][0];
    assert_eq!(memory["near_duplicates"][0]["id"], json!(b));
    assert!((memory["near_duplicates"][0]["similarity"].as_f64().unwrap() - 0.95).abs() < 1e-6);
    let events = server.ok(&["events", "--kind", "memory.near_duplicate"]);
    assert_eq!(events["events"].as_array().unwrap().len(), 1);
}

/// D9: the KNN over-fetches the scope's partition and filters afterwards. A filter that matches
/// only distant memories must still find them, both by growing `k` and, past vec0's cap of 4,096,
/// through the exact scan.
#[test]
fn semantic_filters_apply_after_the_knn() {
    let home = TestHome::new();
    let fake = fake_embedder::FakeEmbedder::start();
    home.embedding_config(&fake.url, "dims = 256");
    let server = TestServer::start(home, &[], &[]);
    let probe = remember(&server, "configuration probe", &["--scope", "seed"]);
    server.wait_embedding(&probe, "embedded");
    let seed = server.run(&["export", "--scope", "seed", "--include-vectors"]);
    assert!(seed.status.success(), "{seed:?}");
    let identity = String::from_utf8(seed.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .find(|record| record["type"] == "vectors")
        .unwrap()["embedding"]
        .clone();
    let mut jsonl = json!({"type":"header","format":"memi-export","version":4,"schema":4,"exported_at":"2025-01-01T00:00:00Z"}).to_string();
    let mut record = |id: String, kind: &str, text: &str, created_at: &str| {
        // The server truncates the endpoint's 768-d vectors to 256 and normalizes them (D10).
        let mut vector = fake_embedder::vector(text, 768);
        vector.truncate(256);
        let norm = vector.iter().map(|x| x * x).sum::<f32>().sqrt();
        vector.iter_mut().for_each(|x| *x /= norm);
        jsonl.push('\n');
        jsonl.push_str(&json!({"type":"memory","id":id,"scope":"filtered","kind":kind,"text":text,"created_at":created_at}).to_string());
        jsonl.push('\n');
        jsonl.push_str(
            &json!({"type":"vectors","id":id,"embedding":identity,"chunks":[vector]}).to_string(),
        );
    };
    let notes = 4200;
    for i in 0..notes {
        record(
            format!("01940000-0000-7000-8000-{i:012x}"),
            "note",
            &format!("automobile model{i}"),
            "2025-01-01T00:00:00Z",
        );
    }
    let near = "01940000-0000-7000-9000-000000000001";
    let far = "01940000-0000-7000-9000-000000000002";
    record(near.into(), "fact", "automobile", "2025-01-02T00:00:00Z");
    record(
        far.into(),
        "procedure",
        "recipe soup",
        "2025-01-02T00:00:00Z",
    );
    jsonl.push('\n');
    std::fs::write(server.home.path().join("filtered.jsonl"), jsonl).unwrap();
    // Over 8,000 records in 1,000-record batches take several seconds in an unoptimized build,
    // longer on a busy runner, so bound this import by its own deadline, not the default 12 s.
    let output = server
        .home
        .run_bounded(
            &["--deadline", "60s", "import", "--in", "filtered.jsonl"],
            std::time::Duration::from_secs(60),
        )
        .expect("import timed out");
    let imported = support::server::ok(&output);
    assert_eq!(imported["imported"], notes + 2);

    let semantic = |flags: &[&str]| {
        let mut args = vec!["recall", "--mode", "semantic", "--scope", "filtered"];
        args.extend(flags);
        args.push("automobile");
        server.ok(&args)["results"].clone()
    };
    // Unfiltered: the exact match ranks first among the closest notes.
    assert_eq!(ids(&semantic(&["--limit", "3"]))[0], near);
    // Fewer `fact` memories than the limit: k grows to vec0's cap, then the exact scan runs.
    assert_eq!(ids(&semantic(&["--kind", "fact"])), [near]);
    // The only `procedure` is far from the query and still found.
    assert_eq!(ids(&semantic(&["--kind", "procedure"])), [far]);
}

fn remember(server: &TestServer, text: &str, flags: &[&str]) -> String {
    let mut args = vec!["write", text];
    args.extend(flags);
    server.ok(&args)["memory"]["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn recall(server: &TestServer, query: &str, flags: &[&str]) -> Value {
    let mut args = vec!["recall", "--mode", "keyword", query];
    args.extend(flags);
    server.ok(&args)["results"].clone()
}

fn ids(results: &Value) -> Vec<&str> {
    results
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].as_str().unwrap())
        .collect()
}

#[test]
fn inflections_match() {
    let server = TestServer::new();
    let old = remember(&server, "configuration of the build", &[]);
    assert_eq!(ids(&recall(&server, "configuring", &[])), [&old]);
    server.ok(&[
        "write",
        "--id",
        &old,
        "revised vocabulary",
        "--summary",
        "new summary",
    ]);
    assert!(ids(&recall(&server, "configuring", &[])).is_empty());
    assert_eq!(ids(&recall(&server, "vocabulary", &[])), [&old]);
}

#[test]
fn operator_words_are_plain_text() {
    let server = TestServer::new();
    let id = remember(&server, "the operator is NEAR", &[]);
    remember(&server, "unrelated memory", &[]);
    assert_eq!(
        ids(&recall(&server, "NOT NEAR \"unbalanced (quote", &[])),
        [&id]
    );
}

#[test]
fn blank_query() {
    let server = TestServer::new();
    let a = remember(&server, "first", &[]);
    let b = remember(&server, "second", &[]);
    let c = remember(&server, "third", &[]);
    assert_eq!(ids(&recall(&server, "   ", &[])), [&c, &b, &a]);
    // DEV-8: the recent fallback is for blank queries only, not for stop-word-only ones.
    assert!(ids(&recall(&server, "the a an", &[])).is_empty());
}

#[test]
fn discover_without_knowing_a_scope() {
    let mut server = TestServer::new();
    let a = remember(&server, "marker", &["--scope", "a"]);
    remember(&server, "marker", &["--scope", "b"]);
    server.stop();
    let server = TestServer::start(server.home.clone(), &["--allow-scope", "a"], &[]);
    let recall = server.ok(&["recall", "--mode", "keyword", "marker"]);
    let context = server.ok(&["context", "--query", "marker"]);
    for (response, field) in [(&recall, "results"), (&context, "items")] {
        assert_eq!(response["searched_scopes"], json!(["a"]));
        assert_eq!(response["warnings"], json!([]));
        assert_eq!(ids(&response[field]), [&a]);
    }
}

#[test]
fn default_recall_includes_global() {
    let server = TestServer::start(TestHome::new(), &["--scope", "project:/a"], &[]);
    let a = remember(&server, "marker", &["--scope", "project:/a"]);
    let global = remember(&server, "marker", &["--scope", "global"]);
    remember(&server, "marker", &["--scope", "project:/b"]);
    let results = recall(&server, "marker", &[]);
    assert_eq!(ids(&results), [&global, &a]);
    let context = server.ok(&["context", "--query", "marker"]);
    assert_eq!(context["searched_scopes"], json!(["project:/a"]));
    assert_eq!(ids(&context["items"]), [&a]);
}

#[test]
fn default_recall_skips_disallowed_defaults() {
    let server = TestServer::start(
        TestHome::new(),
        &["--scope", "project:/a", "--allow-scope", "project:*"],
        &[],
    );
    let a = remember(&server, "marker", &["--scope", "project:/a"]);
    let b = remember(&server, "marker", &["--scope", "project:/b"]);
    assert_eq!(ids(&recall(&server, "marker", &[])), [&a]);
    // The CLI's MEMI_SCOPE is an implicit default too.
    let output = server
        .home
        .command(&["recall", "--mode", "keyword", "marker"])
        .env("MEMI_SCOPE", "project:/b")
        .output()
        .unwrap();
    assert_eq!(ids(&support::server::ok(&output)["results"]), [&b]);
    // Explicitly requested disallowed scopes still fail.
    fault(
        &server.run(&[
            "recall",
            "--scope",
            "project:/a",
            "--scope",
            "global",
            "marker",
        ]),
        3,
        "permission_denied",
    );
}

#[test]
fn no_allowed_default_scope() {
    let server = TestServer::start(
        TestHome::new(),
        &["--scope", "global", "--allow-scope", "project:*"],
        &[],
    );
    remember(&server, "marker", &["--scope", "project:/a"]);
    fault(&server.run(&["recall", "marker"]), 3, "permission_denied");
    fault(&server.run(&["context"]), 3, "permission_denied");
}

#[test]
fn explicit_scopes() {
    let server = TestServer::new();
    let a = remember(&server, "marker", &["--scope", "project:/a"]);
    let b = remember(&server, "marker", &["--scope", "project:/b"]);
    remember(&server, "marker", &[]);
    assert_eq!(
        ids(&recall(&server, "marker", &["--scope", "project:/b"])),
        [&b]
    );
    assert_eq!(
        ids(&recall(
            &server,
            "marker",
            &["--scope", "project:/a", "--scope", "project:/b"]
        )),
        [&b, &a]
    );
}

fn correction(server: &TestServer) -> (String, String) {
    let old = remember(server, "User lives in Berlin", &["--kind", "fact"]);
    let replaced = server.ok(&["write", "--supersede", &old, "User lives in Paris"]);
    (old, replaced["memory"]["id"].as_str().unwrap().to_owned())
}

#[test]
fn superseded_fact_is_hidden() {
    let server = TestServer::new();
    let (_, new) = correction(&server);
    assert_eq!(
        ids(&recall(&server, "where does the user live", &[])),
        [&new]
    );
}

#[test]
fn superseded_fact_on_request() {
    let server = TestServer::new();
    let (old, new) = correction(&server);
    let results = recall(
        &server,
        "where does the user live",
        &["--include", "superseded"],
    );
    assert_eq!(ids(&results), [&new, &old]);
    assert_eq!(results[1]["state"], "superseded");
}

#[test]
fn kind_filter() {
    let server = TestServer::new();
    let preferred = remember(&server, "editor", &["--kind", "preference"]);
    remember(&server, "editor", &["--allow-duplicate"]);
    assert_eq!(
        ids(&recall(&server, "editor", &["--kind", "preference"])),
        [&preferred]
    );
}

#[test]
fn result_shape() {
    let server = TestServer::new();
    let text = format!("{} postgres notes", "é ".repeat(200));
    let id = remember(&server, &text, &["--summary", "database"]);
    let results = recall(&server, "postgres", &[]);
    let hit = &results[0];
    assert_eq!(hit["id"], id);
    assert_eq!(hit["scope"], "global");
    assert_eq!(hit["summary"], "database");
    assert_eq!(hit["importance"], 0.5);
    assert_eq!(hit["matched_by"], json!(["keyword"]));
    assert!(hit["score"].is_number());
    assert!(hit.get("text").is_none());
    let snippet = hit["snippet"].as_str().unwrap();
    assert!(snippet.contains("postgres") && snippet.chars().count() <= 300);
    assert_eq!(
        recall(&server, "postgres", &["--include-text"])[0]["text"],
        text
    );
}

#[test]
fn result_without_relations_has_empty_neighbours() {
    let server = TestServer::new();
    let id = remember(&server, "postgres tuning notes", &[]);
    let results = recall(&server, "postgres", &[]);
    assert_eq!(results[0]["id"], id);
    assert_eq!(
        results[0]["neighbours"],
        json!({"total":0,"counts":{"out":{},"in":{}},"first":[]})
    );
}

#[test]
fn no_automatic_expansion() {
    let server = TestServer::new();
    let flags = ["--no-touch"];
    let entity = ["--entity", "project:demo"];
    let hit = remember(&server, "Inventory is signed", &entity);
    let before = recall(&server, "inventory signed", &flags);
    for i in 0..7 {
        remember(&server, &format!("Unrelated milestone {i}"), &entity);
    }
    let after = recall(&server, "inventory signed", &flags);
    assert_eq!(ids(&after), [&hit]);
    assert_eq!(before[0]["neighbours"], after[0]["neighbours"]);
    assert!(after[0].get("leads").is_none());
    assert!(after[0].get("leads_truncated").is_none());
}

#[test]
fn an_exception_is_not_full_supersession() {
    let server = TestServer::new();
    let rule = remember(
        &server,
        "Release procedure requires two reviewers",
        &["--scope", "demo"],
    );
    let exception = server.ok(&[
        "write",
        "--scope",
        "shared",
        "--type",
        "reference",
        "--summary",
        "Weekend hotfixes need one approver",
        "--fields",
        r#"{"place":"Runbook appendix","outdated":true}"#,
    ]);
    let exception = exception["memory"]["id"].as_str().unwrap().to_owned();
    server.ok(&["link", "add", &exception, &rule, "--relation", "elaborates"]);
    let args = [
        "context",
        "--scope",
        "demo",
        "--scope",
        "shared",
        "--query",
        "release procedure",
    ];
    let briefing = server.ok(&args);
    assert_eq!(ids(&briefing["items"]), [&rule, &exception]);
    assert_eq!(briefing["items"][1]["section"], "qualification");
    assert_eq!(briefing["truncated"], false);
    let text = briefing["text"].as_str().unwrap();
    assert!(text.contains("Weekend hotfixes need one approver [outdated]"));
    for id in [&rule, &exception] {
        assert_eq!(text.matches(id).count(), 1);
        assert_eq!(
            server.ok(&["get", "--no-touch", id])["memories"][0]["state"],
            "live"
        );
    }
    let warning = &briefing["warnings"][0];
    assert_eq!(warning["from"], exception);
    assert_eq!(warning["to"], rule);
    assert_eq!(warning["relation"], "elaborates");
    let cli = server.run(&[args.as_slice(), &["--text"]].concat());
    let text = String::from_utf8(cli.stdout).unwrap();
    assert!(
        text.contains(&format!("{exception} elaborates {rule}")),
        "{text}"
    );
    assert!(text.contains("not a replacement"), "{text}");
    let both = server.ok(&[
        "context",
        "--scope",
        "demo",
        "--scope",
        "shared",
        "--query",
        "release hotfixes",
    ]);
    assert_eq!(both["items"].as_array().unwrap().len(), 2);
    assert!(
        both["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|item| item["section"] == "recall")
    );
}

#[test]
fn limit_out_of_range() {
    let server = TestServer::new();
    fault(
        &server.run(&["recall", "--limit", "0", "marker"]),
        1,
        "invalid_argument",
    );
}

fn insight(server: &TestServer, scope: &str) -> (String, String, String) {
    let a = remember(server, "first source", &["--scope", scope]);
    let b = remember(server, "second source", &["--scope", scope]);
    let result = server.ok(&[
        "maintenance",
        "consolidate",
        "--source",
        &a,
        "--source",
        &b,
        "--summary",
        "synthesis",
        "--insight",
        "combined procedure",
    ]);
    (result["memory"]["id"].as_str().unwrap().to_owned(), a, b)
}

#[test]
fn insight_result_lists_sources() {
    let server = TestServer::new();
    let (insight, a, b) = insight(&server, "global");
    server.ok(&["maintenance", "invalidate", &a]);
    let results = recall(&server, "synthesis", &[]);
    assert_eq!(ids(&results), [&insight]);
    assert_eq!(
        results[0]["derived_from"],
        json!([{"id":a,"state":"invalidated","captured_version":1,"reason":"unavailable"},
               {"id":b,"state":"live","captured_version":1}])
    );
}

#[test]
fn affected_insights_stay_searchable_but_are_excluded_from_briefings() {
    let server = TestServer::new();
    let staging = remember(&server, "Staging runs version 15", &[]);
    let old = server.ok(&[
        "maintenance",
        "consolidate",
        "--source",
        &staging,
        "--summary",
        "Staging version",
        "--insight",
        "Staging version",
        "--pin",
    ]);
    let insight = old["memory"]["id"].as_str().unwrap();
    server.ok(&["write", "--supersede", &staging, "Staging version is 16"]);
    let matching = remember(&server, "Staging version", &["--allow-duplicate"]);
    let recalled = server.ok(&["recall", "--mode", "keyword", "Staging version"]);
    let rows = recalled["results"].as_array().unwrap();
    let rank = |id| rows.iter().position(|row| row["id"] == id).unwrap();
    assert!(rank(matching.as_str()) < rank(insight), "{recalled}");
    assert!(recalled["warnings"].to_string().contains(insight));
    assert!(recalled["warnings"].to_string().contains("unsupported"));
    for query in [&["--query", "Staging version"][..], &[]] {
        let mut args = vec!["context"];
        args.extend_from_slice(query);
        let result = server.ok(&args);
        let warnings = result["warnings"].to_string();
        assert!(
            warnings.contains(insight) && warnings.contains("unsupported"),
            "{result}"
        );
        assert!(!result["items"].to_string().contains(insight));
        assert!(!result["text"].as_str().unwrap().contains(insight));
        if !query.is_empty() {
            assert!(
                result["text"]
                    .as_str()
                    .unwrap()
                    .contains("Staging version is 16")
            );
        }
        let text = server.run(&[args, vec!["--text"]].concat());
        let output = String::from_utf8_lossy(&text.stdout);
        assert!(
            text.status.success() && output.contains(&format!("{insight}: unsupported")),
            "{text:?}"
        );
    }
}

#[test]
fn superseding_one_premise_leaves_the_other_cited() {
    let server = TestServer::new();
    let (insight, staging, production) = insight(&server, "servers");
    let before = server.ok(&["get", "--no-touch", &insight]);
    assert_eq!(before["memories"][0]["support"], "supported");
    let replacement = server.ok(&[
        "write",
        "--supersede",
        &staging,
        "--change-reason",
        "changed",
        "Staging runs version 16",
    ]);
    let after = server.ok(&["get", "--no-touch", &insight]);
    let current = &after["memories"][0];
    assert_eq!(current["support"], "needs_review");
    assert_eq!(
        current["derived_from"],
        json!([
            {"id":staging,"state":"superseded","captured_version":1,"reason":"unavailable"},
            {"id":production,"state":"live","captured_version":1}
        ])
    );
    assert!(
        !current["derived_from"]
            .to_string()
            .contains(replacement["memory"]["id"].as_str().unwrap())
    );
    for key in ["version", "text", "updated_at", "usage"] {
        assert_eq!(before["memories"][0][key], current[key]);
    }
}

#[test]
fn evidence_changes_propagate_but_pins_do_not() {
    let server = TestServer::new();
    let premise = remember(&server, "Verified service port 9000", &[]);
    server.ok(&["write", "--id", &premise, "--recorded-by", "agent:a"]);
    let make = |source: &str, text: &str| {
        server.ok(&[
            "maintenance",
            "consolidate",
            "--source",
            source,
            "--summary",
            text,
            "--insight",
            text,
        ])["memory"]["id"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let a = make(&premise, "Port overview");
    let b = make(&a, "Deployment overview");
    let get = || server.ok(&["get", "--no-touch", &a, &b]);
    assert_eq!(
        get()["memories"][0]["derived_from"][0]["captured_version"],
        2
    );
    server.ok(&["write", "--id", &premise, "--pin"]);
    let pinned = get();
    assert_eq!(pinned["memories"][0]["support"], "supported");
    assert_eq!(pinned["memories"][1]["support"], "supported");
    server.ok(&["write", "--id", &premise, "Verified service port 9001"]);
    let edited = get();
    assert_eq!(edited["memories"][0]["support"], "needs_review");
    assert_eq!(
        edited["memories"][0]["derived_from"][0]["reason"],
        "evidence_edited"
    );
    assert_eq!(edited["memories"][1]["support"], "needs_review");
    assert_eq!(
        edited["memories"][1]["derived_from"][0]["reason"],
        "affected_insight"
    );
    server.ok(&["maintenance", "forget", &premise]);
    server.ok(&["maintenance", "purge", "--yes", &premise]);
    let purged = get();
    assert_eq!(purged["memories"][0]["support"], "unsupported");
    assert_eq!(purged["memories"][0]["derived_from"][0]["state"], "purged");
    assert!(!purged.to_string().contains("Verified service port"));
}

#[test]
fn persisted_privacy_does_not_promote_partially_visible_evidence() {
    let home = TestHome::new();
    let mut server = TestServer::start(home.clone(), &[], &[]);
    let (claim, visible, _) = insight(&server, "global");
    let hidden = remember(
        &server,
        "fixture additional premise",
        &["--scope", "hidden"],
    );
    server.ok(&[
        "maintenance",
        "describe-scope",
        "hidden",
        "--privacy",
        "private",
    ]);
    assert!(server.stop().success());
    let conn = rusqlite::Connection::open(home.path().join("memi.db")).unwrap();
    conn.execute("INSERT INTO relations(from_kind,from_id,to_kind,to_id,relation,scope_id,created_at,source_version)
        SELECT 'memory',?1,'memory',public_id,'derived_from',scope_id,created_at,version FROM memories WHERE public_id=?2", [&claim, &hidden]).unwrap();
    drop(conn);
    let server = TestServer::start(home, &[], &[]);

    let result = server.ok(&["get", "--no-touch", &claim]);
    assert_eq!(result["memories"][0]["support"], "needs_review");
    assert!(result.to_string().contains(&visible));
    assert!(!result.to_string().contains(&hidden));
    let briefing = server.ok(&["context", "--scope", "*"]);
    assert!(!ids(&briefing["items"]).contains(&claim.as_str()));
    let briefing = server.ok(&["context", "--scope", "*", "--privacy", "private"]);
    assert!(ids(&briefing["items"]).contains(&claim.as_str()));
}

#[test]
fn cyclic_lineage_cannot_confirm_support() {
    let home = TestHome::new();
    let mut server = TestServer::start(home.clone(), &[], &[]);
    let (a, _, _) = insight(&server, "global");
    let b = server.ok(&[
        "maintenance",
        "consolidate",
        "--source",
        &a,
        "--summary",
        "cycle probe",
        "--insight",
        "cycle probe",
    ])["memory"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(server.stop().success());
    let conn = rusqlite::Connection::open(home.path().join("memi.db")).unwrap();
    conn.execute("INSERT INTO relations(from_kind,from_id,to_kind,to_id,relation,scope_id,created_at,source_version)
        SELECT 'memory',?1,'memory',public_id,'derived_from',scope_id,created_at,version FROM memories WHERE public_id=?2", [&a, &b]).unwrap();
    drop(conn);
    let server = TestServer::start(home, &[], &[]);
    let got = server.ok(&["get", "--no-touch", &a, &b]);
    let rows = got["memories"].as_array().unwrap();
    assert!(rows.iter().all(|m| m["support"] == "needs_review"));
    assert!(
        rows.iter()
            .flat_map(|m| m["derived_from"].as_array().unwrap())
            .any(|s| s["reason"] == "cycle")
    );
}

#[test]
fn insights_excluded() {
    let server = TestServer::new();
    insight(&server, "global");
    let note = remember(&server, "synthesis", &[]);
    assert_eq!(
        ids(&recall(&server, "synthesis", &["--no-insights"])),
        [&note]
    );
}

#[test]
fn persisted_privacy_keeps_hidden_records_out_of_search_and_briefing_slots() {
    const QUERY: &str = "quartz topaz";
    const VISIBLE_SCOPE: &str = "slot:visible";
    const HIDDEN_SCOPE: &str = "slot:withheld";
    const MARKER: &str = "slotcanary";
    const BUDGET: usize = 195;
    let visible_texts = ["quartz latch", "topaz hinge", "spare fasteners"];
    // All 41 hidden records outrank the visible ones on both query-term coverage and
    // vector similarity. A recall page of 2 or 3 uses a 40-candidate cut.
    let hidden_texts = (0..41)
        .map(|i| format!("{QUERY} {MARKER}{i}"))
        .collect::<Vec<_>>();
    let home = TestHome::new();
    let fake = fake_embedder::FakeEmbedder::start();
    fake.configure(|b| {
        b.dimensions = Some(2);
        b.vectors.insert(
            format!("task: search result | query: {QUERY}"),
            vec![1.0, 0.0],
        );
        for (text, vector) in visible_texts
            .into_iter()
            .zip([[0.8, 0.6], [0.6, 0.8], [0.96, 0.28]])
            .chain(hidden_texts.iter().map(|text| (text.as_str(), [1.0, 0.0])))
        {
            b.vectors
                .insert(format!("title: none | text: {text}"), vector.to_vec());
        }
    });
    home.embedding_config(&fake.url, "dims = 2");
    let server = TestServer::start(home, &[], &[]);
    let visible = visible_texts.map(|text| remember(&server, text, &["--scope", VISIBLE_SCOPE]));
    let hidden = hidden_texts
        .iter()
        .map(|text| remember(&server, text, &["--scope", HIDDEN_SCOPE, "--pin"]))
        .collect::<Vec<_>>();
    server.ok(&[
        "maintenance",
        "describe-scope",
        HIDDEN_SCOPE,
        "--privacy",
        "confidential",
    ]);
    for id in visible.iter().chain(&hidden) {
        server.wait_embedding(id, "embedded");
    }

    let assert_filtered = |result: &Value| {
        assert_eq!(result["searched_scopes"], json!([VISIBLE_SCOPE]));
        assert!(result.get("degraded").is_none(), "{result}");
        let output = result.to_string();
        for marker in [MARKER, HIDDEN_SCOPE]
            .into_iter()
            .chain(hidden.iter().map(String::as_str))
        {
            assert!(!output.contains(marker), "leaked {marker}: {result}");
        }
    };
    let assert_slots = |items: &Value, expected: &[String], label: &str| {
        let mut actual = ids(items);
        let mut expected = expected.iter().map(String::as_str).collect::<Vec<_>>();
        actual.sort_unstable();
        expected.sort_unstable();
        assert_eq!(actual, expected, "{label}: {items}");
    };
    for (mode, count) in [("keyword", 2), ("hybrid", 3), ("semantic", 3)] {
        let limit = count.to_string();
        let args = [
            "recall",
            QUERY,
            "--mode",
            mode,
            "--scope",
            "slot:*",
            "--limit",
            &limit,
            "--no-touch",
        ];
        let result = server.ok(&args);
        assert_filtered(&result);
        assert_slots(&result["results"], &visible[..count], mode);
        for hit in result["results"].as_array().unwrap() {
            let signals = match mode {
                "keyword" => json!(["keyword"]),
                "hybrid" if hit["id"] != visible[2] => json!(["keyword", "semantic"]),
                _ => json!(["semantic"]),
            };
            assert_eq!(hit["matched_by"], signals, "{mode}: {hit}");
        }

        let mut admitted_args = args.to_vec();
        admitted_args.extend(["--privacy", "confidential"]);
        let admitted = server.ok(&admitted_args);
        assert!(admitted.get("degraded").is_none(), "{admitted}");
        let top = ids(&admitted["results"]);
        assert_eq!(top.len(), count, "{mode}: {admitted}");
        assert!(
            top.iter().all(|id| hidden.iter().any(|h| h == id)),
            "{mode}: {admitted}"
        );
    }

    let budget = BUDGET.to_string();
    let args = [
        "context", "--query", QUERY, "--scope", "slot:*", "--budget", &budget,
    ];
    let brief = server.ok(&args);
    assert_filtered(&brief);
    assert_slots(&brief["items"], &visible, "task briefing");
    let text = brief["text"].as_str().unwrap();
    assert!(visible.iter().all(|id| text.contains(id)));
    assert!(text.chars().count() <= BUDGET);
    assert_eq!(brief["used_chars"], text.chars().count());
    assert_eq!(brief["truncated"], false);

    // Opting in proves hidden records would actually compete for this same budget.
    let mut admitted_args = args.to_vec();
    admitted_args.extend(["--privacy", "confidential"]);
    let admitted = server.ok(&admitted_args);
    assert!(
        admitted["text"].as_str().unwrap().contains(MARKER),
        "{admitted}"
    );
    assert_eq!(admitted["truncated"], true);
}

#[test]
fn persisted_privacy_filters_duplicate_hints_without_disabling_write_deduplication() {
    let home = TestHome::new();
    let mut server = TestServer::start(home.clone(), &[], &[]);
    let a = remember(&server, "duplicate fixture", &[]);
    let b = remember(&server, "duplicate fixture", &["--scope", "hidden"]);
    server.ok(&[
        "maintenance",
        "describe-scope",
        "hidden",
        "--privacy",
        "confidential",
    ]);
    assert_eq!(
        remember(&server, "duplicate fixture", &["--scope", "hidden"]),
        b
    );
    assert!(server.stop().success());
    // The current worker only makes same-scope pairs; exercise an existing cross-scope pair.
    let conn = rusqlite::Connection::open(home.path().join("memi.db")).unwrap();
    conn.execute(
        "INSERT INTO near_duplicates VALUES (?1,?2,0.98,'2025-01-01T00:00:00Z')",
        [&a, &b],
    )
    .unwrap();
    drop(conn);
    let server = TestServer::start(home, &[], &[]);
    let get = |level| server.ok(&["get", "--no-touch", &a, "--privacy", level]);
    assert!(
        get("normal")["memories"][0]
            .get("near_duplicates")
            .is_none()
    );
    assert_eq!(
        get("confidential")["memories"][0]["near_duplicates"][0]["id"],
        b
    );
    for (level, count) in [("normal", 0), ("private", 0), ("confidential", 2)] {
        let result = server.ok(&[
            "query",
            "--scope",
            "*",
            "--has-near-duplicates",
            "--privacy",
            level,
        ]);
        assert_eq!(ids(&result["items"]).len(), count);
    }
}

#[test]
fn answer_beats_a_shared_word() {
    let (server, fake) = semantic_fixture();
    let fact_text = "Staging database runs Postgres 16";
    let pin_text = "Staging deploys require approval";
    let query = "Which Postgres version runs on staging?";
    fake.configure(|b| {
        let mut vector = vec![0.0; 768];
        vector[0] = 1.0;
        for input in [
            format!("title: none | text: {fact_text}"),
            format!("title: none | text: {pin_text}"),
            format!("task: search result | query: {query}"),
        ] {
            b.vectors.insert(input, vector.clone());
        }
    });
    let fact = remember(&server, fact_text, &[]);
    let pin = remember(&server, pin_text, &["--pin", "--importance", "critical"]);
    for id in [&fact, &pin] {
        server.wait_embedding(id, "embedded");
    }
    let assert_rank = |server: &TestServer, fact: &str, mode: &str, degraded: bool| {
        for limit in ["1", "10"] {
            let response = server.ok(&[
                "recall",
                "--mode",
                mode,
                "--limit",
                limit,
                "--explain",
                query,
            ]);
            let rows = response["results"].as_array().unwrap();
            assert_eq!(rows[0]["id"], fact, "{response}");
            assert_eq!(response.get("degraded").is_some(), degraded, "{response}");
            for row in rows {
                assert_parts_sum(row);
                assert_eq!(row["parts"]["importance"], row["explain"]["importance"]);
                assert_eq!(
                    row["parts"]["activation"],
                    row["explain"]["activation"]["contribution"]
                );
                assert_eq!(row["parts"]["pinned"], row["explain"]["pinned"]);
            }
            if limit == "10" && mode == "hybrid" && !degraded {
                assert_eq!(rows[0]["parts"]["semantic"], rows[1]["parts"]["semantic"]);
                assert!(rows[0]["parts"]["semantic"].as_f64().unwrap() > 0.0);
            }
        }
    };
    assert_rank(&server, &fact, "keyword", false);
    assert_rank(&server, &fact, "hybrid", false);
    let offline = TestServer::new();
    let fact = remember(&offline, fact_text, &[]);
    remember(&offline, pin_text, &["--pin", "--importance", "critical"]);
    assert_rank(&offline, &fact, "hybrid", true);
}

#[test]
fn importance_breaks_a_relevance_tie() {
    let server = TestServer::new();
    let high = remember(&server, "marker", &["--importance", "0.9"]);
    let low = remember(
        &server,
        "marker",
        &["--importance", "0.2", "--allow-duplicate"],
    );
    assert_eq!(ids(&recall(&server, "marker", &[])), [&high, &low]);
}

#[test]
fn irrelevant_important_memory_is_not_recalled() {
    let server = TestServer::new();
    let relevant = remember(&server, "marker", &[]);
    remember(&server, "unrelated", &["--importance", "1.0", "--pin"]);
    assert_eq!(
        ids(&server.ok(&["recall", "marker"])["results"]),
        [&relevant]
    );

    let (server, fake) = semantic_fixture();
    fake.configure(|b| {
        for (input, x, y) in [
            ("task: search result | query: marker", 1.0, 0.0),
            ("title: none | text: marker", 1.0, 0.0),
            ("title: none | text: unrelated", 0.0, 1.0),
            ("title: none | text: orthogonal", -1.0, 0.0),
        ] {
            let mut vector = vec![0.0; 768];
            vector[0] = x;
            vector[1] = y;
            b.vectors.insert(input.into(), vector);
        }
    });
    let relevant = remember(&server, "marker", &[]);
    let zero = remember(&server, "unrelated", &["--importance", "1.0", "--pin"]);
    let negative = remember(&server, "orthogonal", &["--importance", "1.0", "--pin"]);
    for id in [&relevant, &zero, &negative] {
        server.wait_embedding(id, "embedded");
    }
    let hybrid = server.ok(&["recall", "marker"]);
    assert!(hybrid.get("degraded").is_none(), "{hybrid}");
    assert_eq!(ids(&hybrid["results"]), [&relevant]);
    let semantic = server.ok(&["recall", "--mode", "semantic", "marker"]);
    assert_eq!(ids(&semantic["results"]), [&relevant, &zero, &negative]);
}

#[cfg(feature = "test-hooks")]
fn at(db: &std::path::Path, date: &str) -> TestServer {
    TestServer::start(
        TestHome::new(),
        &["--db", db.to_str().unwrap()],
        &[("MEMI_TEST_NOW", date), ("MEMI_TEST_SCALE", "0.01")],
    )
}

#[cfg(feature = "test-hooks")]
#[test]
fn used_memory_outranks_an_unused_one() {
    let home = TestHome::new();
    let db = home.path().join("memi.db");
    let mut initial = at(&db, "2026-03-02T00:00:00Z");
    let used = remember(&initial, "marker", &[]);
    let unused = remember(&initial, "marker", &["--allow-duplicate"]);
    initial.stop();
    let mut past = at(&db, "2026-04-28T00:00:00Z");
    for _ in 0..5 {
        past.ok(&["maintenance", "used", &used]);
    }
    past.stop();
    let server = at(&db, "2026-05-01T00:00:00Z");
    assert_eq!(ids(&recall(&server, "marker", &[])), [&used, &unused]);
}

#[cfg(feature = "test-hooks")]
#[test]
fn unused_memory_fades() {
    let home = TestHome::new();
    let db = home.path().join("memi.db");
    let mut initial = at(&db, "2025-07-05T00:00:00Z");
    let old = remember(&initial, "marker", &[]);
    initial.stop();
    let mut past = at(&db, "2026-04-30T00:00:00Z");
    let new = remember(&past, "marker", &["--allow-duplicate"]);
    past.stop();
    let server = at(&db, "2026-05-01T00:00:00Z");
    let results = recall(&server, "marker", &["--explain"]);
    assert_eq!(ids(&results), [&new, &old]);
    assert!(activation(&results[0]) > activation(&results[1]));
}

#[cfg(feature = "test-hooks")]
#[test]
fn an_old_memory_used_again_recovers() {
    let home = TestHome::new();
    let db = home.path().join("memi.db");
    let mut initial = at(&db, "2025-07-05T00:00:00Z");
    let old = remember(&initial, "marker", &[]);
    initial.stop();
    let mut past = at(&db, "2026-04-01T00:00:00Z");
    let new = remember(&past, "marker", &["--allow-duplicate"]);
    past.stop();
    let mut today = at(&db, "2026-05-01T00:00:00Z");
    today.ok(&["maintenance", "used", &old]);
    today.stop();
    let server = at(&db, "2026-05-01T00:00:00Z");
    assert_eq!(ids(&recall(&server, "marker", &[])), [&old, &new]);
}

#[cfg(feature = "test-hooks")]
fn activation(row: &Value) -> f64 {
    row["explain"]["activation"]["value"].as_f64().unwrap()
}

#[cfg(feature = "test-hooks")]
fn feedback(enabled: bool) -> (f64, f64) {
    let home = TestHome::new();
    std::fs::write(
        home.path().join("config.toml"),
        format!("[retrieval]\nrecall_counts_as_use = {enabled}\n"),
    )
    .unwrap();
    let server = TestServer::start(
        home,
        &[],
        &[
            ("MEMI_TEST_NOW", "2026-05-01T00:00:00Z"),
            ("MEMI_TEST_SCALE", "0.01"),
        ],
    );
    let called = remember(&server, "marker", &["--scope", "called"]);
    let uncalled = remember(&server, "marker", &["--scope", "uncalled"]);
    for _ in 0..10 {
        assert_eq!(
            ids(&recall(&server, "marker", &["--scope", "called"])),
            [&called]
        );
    }
    let bound = std::time::Instant::now() + std::time::Duration::from_secs(3);
    loop {
        let seen = recall(&server, "marker", &["--scope", "called", "--explain"]);
        if seen[0]["usage"]["recall_count"] == 10 {
            let unseen = recall(&server, "marker", &["--scope", "uncalled", "--explain"]);
            assert_eq!(ids(&unseen), [&uncalled]);
            assert_eq!(unseen[0]["usage"]["recall_count"], 0);
            return (activation(&seen[0]), activation(&unseen[0]));
        }
        assert!(
            std::time::Instant::now() < bound,
            "recall counters did not flush"
        );
    }
}

#[cfg(feature = "test-hooks")]
#[test]
fn appearances_do_not_boost_by_default() {
    let (called, uncalled) = feedback(false);
    assert_eq!(called, uncalled);
}

#[cfg(feature = "test-hooks")]
#[test]
fn appearances_boost_when_enabled() {
    let (called, uncalled) = feedback(true);
    assert!(called > uncalled);
}

#[test]
fn probes_leave_no_trace() {
    let store_home = TestHome::new();
    let db = store_home.path().join("memi.db");
    let args = ["--db", db.to_str().unwrap()];
    let mut server = TestServer::start(TestHome::new(), &args, &[]);
    let id = remember(&server, "marker", &[]);
    recall(&server, "marker", &["--no-touch"]);
    server.ok(&["get", &id, "--no-touch"]);
    server.stop();
    let server = TestServer::start(TestHome::new(), &args, &[]);
    let row = &server.ok(&["get", &id, "--no-touch"])["memories"][0]["usage"];
    for key in ["access_count", "use_count", "recall_count"] {
        assert_eq!(row[key], 0);
    }
}

#[test]
fn repeated_recall_is_stable() {
    let server = TestServer::start(
        TestHome::new(),
        &[],
        &[("MEMI_TEST_NOW", "2026-05-01T00:00:00Z")],
    );
    let mut expected = (0..4)
        .map(|_| remember(&server, "marker", &["--allow-duplicate"]))
        .collect::<Vec<_>>();
    expected.sort_by(|a, b| b.cmp(a));
    let a = recall(&server, "marker", &["--no-touch"]);
    let b = recall(&server, "marker", &["--no-touch"]);
    assert_eq!(ids(&a), expected);
    assert_eq!(ids(&a), ids(&b));
    if cfg!(feature = "test-hooks") {
        assert!(
            a.as_array()
                .unwrap()
                .iter()
                .all(|row| row["score"] == a[0]["score"])
        );
    }
}

#[test]
fn pinned_memories_come_first() {
    let server = TestServer::new();
    let pinned = remember(&server, "pinned marker", &["--scope", "s", "--pin"]);
    let (insight, _, _) = insight(&server, "s");
    let recent = remember(
        &server,
        "recent marker",
        &["--scope", "s", "--importance", "high"],
    );
    let result = server.ok(&["context", "--scope", "s", "--query", "   "]);
    assert_eq!(result, server.ok(&["context", "--scope", "s"]));
    let items = &result["items"];
    assert_eq!(ids(items), [&pinned, &insight, &recent]);
    assert_eq!(items[0]["section"], "pinned");
    assert_eq!(items[1]["section"], "insights");
    assert_eq!(items[2]["section"], "recent");
}

#[test]
fn outdated_reference_citation_must_fit_the_budget_with_its_label() {
    let server = TestServer::new();
    let managed = support::server::stale_okf_reference(&server, "reading");
    let manual = server.ok(&[
        "write",
        "--scope",
        "manual",
        "--type",
        "reference",
        "--summary",
        "Quarterly sales",
        "--fields",
        r#"{"place":"Top shelf","outdated":true}"#,
        "Use the quarterly checklist",
        "--pin",
    ]);
    let manual = manual["memory"]["id"].as_str().unwrap();
    for (scope, id) in [("reading", managed.as_str()), ("manual", manual)] {
        for task in [&[][..], &["--query", "quarterly checklist"][..]] {
            let expected = format!("- [reference] Quarterly sales [outdated] ({id})\n");
            let budget = expected.chars().count();
            let exact = budget.to_string();
            let base = ["context", "--scope", scope, "--budget"];
            let result = server.ok(&[base.as_slice(), &[exact.as_str()], task].concat());
            assert_eq!(result["text"], expected);
            assert_eq!(result["used_chars"], budget);
            assert_eq!(result["items"][0]["summary"], "Quarterly sales");
            let short = (budget - 1).to_string();
            let result = server.ok(&[base.as_slice(), &[short.as_str()], task].concat());
            assert_eq!(result["text"], "");
            assert_eq!(result["truncated"], true);
        }
    }
}

#[test]
fn budget_is_respected() {
    let server = TestServer::new();
    for n in 0..50 {
        remember(
            &server,
            &format!("a new memory number {n}"),
            &["--scope", "s", "--pin"],
        );
    }
    let result = server.ok(&["context", "--scope", "s", "--budget", "500"]);
    let text = result["text"].as_str().unwrap();
    assert!(text.chars().count() <= 500 && !text.is_empty());
    assert_eq!(result["used_chars"], text.chars().count());
    assert_eq!(result["truncated"], true);
}

#[test]
fn an_oversized_line_does_not_end_selection() {
    let server = TestServer::new();
    let small = remember(&server, "small caf\u{e9} marker", &["--pin"]);
    let large = format!("marker {}", "large ".repeat(60));
    remember(&server, &large, &["--pin"]);
    let result = server.ok(&["context", "--budget", "70"]);
    let text = result["text"].as_str().unwrap();
    assert_eq!(ids(&result["items"]), [&small]);
    assert!(text.contains(&small));
    assert_eq!(result["used_chars"], text.chars().count());
    assert_eq!(result["truncated"], true);
    let empty = server.ok(&["context", "--budget", "1"]);
    assert_eq!(empty["text"], "");
    assert_eq!(empty["used_chars"], 0);
    assert_eq!(empty["items"], json!([]));
    assert_eq!(empty["truncated"], true);
}

#[test]
fn project_requirements_survive_a_full_playbook() {
    let server = TestServer::new();
    let first = remember(
        &server,
        "Release procedure uses a signed tag",
        &["--scope", "demo", "--importance", "high"],
    );
    let second = remember(
        &server,
        "Release procedure posts a changelog",
        &["--scope", "demo"],
    );
    let shared = remember(
        &server,
        "Keep a release checklist",
        &["--scope", "shared", "--pin"],
    );
    for i in 0..5 {
        remember(
            &server,
            &format!("Rule {i}: {}", "expense approval ".repeat(20)),
            &["--scope", "shared", "--pin"],
        );
    }
    let briefing = |budget| {
        server.ok(&[
            "context",
            "--scope",
            "shared",
            "--scope",
            "demo",
            "--query",
            "release procedure",
            "--budget",
            budget,
        ])
    };
    let fitting = briefing("170");
    assert_eq!(ids(&fitting["items"]), [&first, &shared]);
    assert_eq!(fitting["degraded"][0]["reason"], "not_configured");
    assert_eq!(fitting["truncated"], true);
    let all = briefing("4000");
    assert_eq!(ids(&all["items"]), [&first, &shared, &second]);
    assert_eq!(all["truncated"], false);
}

#[test]
fn task_briefing_can_fit_a_match_beyond_the_recall_page() {
    let server = TestServer::new();
    let clutter = "large ".repeat(45);
    for i in 0..101 {
        remember(
            &server,
            &format!("release procedure {i} {clutter}"),
            &["--scope", "demo"],
        );
    }
    let shared = remember(&server, "release checklist", &["--scope", "shared"]);
    let args = ["--scope", "demo", "--scope", "shared", "--limit", "100"];
    assert!(!ids(&recall(&server, "release procedure", &args)).contains(&shared.as_str()));

    let result = server.ok(&["context", "--query", "release procedure", "--budget", "80"]);
    assert_eq!(ids(&result["items"]), [&shared]);
    assert_eq!(result["truncated"], true);
}

#[test]
fn task_briefing_can_fit_a_semantic_match_beyond_the_candidate_cut() {
    let home = TestHome::new();
    let fake = fake_embedder::FakeEmbedder::start();
    fake.configure(|b| {
        b.dimensions = Some(2);
        b.vectors.insert(
            "task: search result | query: automobile".into(),
            vec![1.0, 0.0],
        );
    });
    home.embedding_config(&fake.url, "dims = 2");
    let server = TestServer::start(home, &[], &[]);
    let seed = remember(&server, "configuration probe", &["--scope", "seed"]);
    server.wait_embedding(&seed, "embedded");
    let export = server.run(&["export", "--scope", "seed", "--include-vectors"]);
    assert!(export.status.success(), "{export:?}");
    let identity = String::from_utf8(export.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .find(|record| record["type"] == "vectors")
        .unwrap()["embedding"]
        .clone();
    let mut jsonl = json!({"type":"header","format":"memi-export","version":4,"schema":4,"exported_at":"2025-01-01T00:00:00Z"}).to_string();
    for i in 0..=400 {
        let id = format!("01940000-0000-7000-8000-{i:012x}");
        let (text, vector) = if i < 400 {
            (format!("Vehicle {i}: {}", "large ".repeat(45)), [1.0, 0.0])
        } else {
            ("Car keys".to_owned(), [0.8, 0.6])
        };
        jsonl.push_str(&format!(
            "\n{}\n{}",
            json!({"type":"memory","id":id,"scope":"demo","kind":"note","text":text,"created_at":"2025-01-01T00:00:00Z"}),
            json!({"type":"vectors","id":id,"embedding":identity,"chunks":[vector]})
        ));
    }
    std::fs::write(server.home.path().join("briefing.jsonl"), jsonl + "\n").unwrap();
    assert_eq!(
        server.ok(&["import", "--in", "briefing.jsonl"])["imported"],
        401
    );
    let result = server.ok(&[
        "context",
        "--scope",
        "demo",
        "--query",
        "automobile",
        "--budget",
        "80",
    ]);
    assert!(result.get("degraded").is_none(), "{result}");
    assert_eq!(
        ids(&result["items"]),
        ["01940000-0000-7000-8000-000000000190"]
    );
    assert_eq!(result["truncated"], true);
}

#[test]
fn keyword_coverage_survives_the_candidate_cut() {
    let server = TestServer::new();
    for term in ["quartz", "topaz"] {
        for i in 0..41 {
            remember(&server, &format!("{term} {term} {i}"), &[]);
        }
    }
    let answer = remember(
        &server,
        &format!("{} quartz topaz", "padding ".repeat(75)),
        &["--summary", "Gemstone comparison"],
    );
    let results = recall(&server, "quartz topaz", &["--limit", "1"]);
    assert_eq!(ids(&results), [&answer]);
}

/// Scopes `fleet`, `fleet:a`, `fleet:b` and `project:x`, each with one pinned memory matching
/// "backup". Returns the IDs in that order.
fn fleet(server: &TestServer) -> [String; 4] {
    ["fleet", "fleet:a", "fleet:b", "project:x"].map(|scope| {
        remember(
            server,
            &format!("backup on {scope}"),
            &["--scope", scope, "--pin"],
        )
    })
}

fn scopes_of(results: &Value) -> std::collections::BTreeSet<&str> {
    results
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["scope"].as_str().unwrap())
        .collect()
}

#[test]
fn prefix_pattern_in_recall() {
    let server = TestServer::new();
    let [_, a, b, _] = fleet(&server);
    let results = recall(&server, "backup", &["--scope", "fleet:*"]);
    let mut found = ids(&results);
    found.sort_unstable();
    let mut expected = [a.as_str(), b.as_str()];
    expected.sort_unstable();
    assert_eq!(found, expected);
    assert_eq!(scopes_of(&results), ["fleet:a", "fleet:b"].into());
}

#[test]
fn pattern_combined_with_a_literal_scope() {
    let server = TestServer::new();
    let [fleet_id, a, b, _] = fleet(&server);
    let results = recall(
        &server,
        "backup",
        &[
            "--scope", "fleet:*", "--scope", "fleet", "--scope", "fleet:a",
        ],
    );
    let mut found = ids(&results);
    found.sort_unstable();
    let mut expected = [fleet_id.as_str(), a.as_str(), b.as_str()];
    expected.sort_unstable();
    assert_eq!(found, expected);
}

#[test]
fn pattern_in_context_and_similar() {
    let (server, _fake) = semantic_fixture();
    for id in fleet(&server) {
        server.wait_embedding(&id, "embedded");
    }
    let allowed = ["fleet:a", "fleet:b"].into();
    let context = server.ok(&["context", "--scope", "fleet:*"]);
    assert_eq!(scopes_of(&context["items"]), allowed);
    let similar = server.ok(&["similar", "--query", "backup", "--scope", "fleet:*"]);
    assert_eq!(scopes_of(&similar["results"]), allowed);
}

#[test]
fn persisted_privacy_filters_before_limit_and_reports_distinct_omissions() {
    let home = TestHome::new();
    let mut server = TestServer::start(home.clone(), &[], &[]);
    let normal = remember(&server, "fixture marker", &["--scope", "notes:normal"]);
    let private = remember(&server, "fixture marker", &["--scope", "notes:private"]);
    let confidential = remember(&server, "fixture marker", &["--scope", "notes:one"]);
    remember(&server, "another fixture", &["--scope", "notes:two"]);
    let denied = remember(&server, "fixture marker", &["--scope", "notes:denied"]);
    for (scope, level) in [
        ("notes:private", "private"),
        ("notes:one", "confidential"),
        ("notes:two", "confidential"),
        ("notes:denied", "confidential"),
    ] {
        server.ok(&["maintenance", "describe-scope", scope, "--privacy", level]);
    }
    assert!(server.stop().success());
    let server = TestServer::start(
        home,
        &[
            "--allow-scope",
            "notes:normal",
            "--allow-scope",
            "notes:private",
            "--allow-scope",
            "notes:one",
            "--allow-scope",
            "notes:two",
        ],
        &[],
    );

    let query = |level| {
        let mut args = vec![
            "query",
            "--scope",
            "*",
            "--text-contains",
            "marker",
            "--limit",
            "1",
        ];
        if let Some(level) = level {
            args.extend(["--privacy", level]);
        }
        server.ok(&args)
    };
    for (level, expected) in [
        (None, &normal),
        (Some("private"), &private),
        (Some("confidential"), &confidential),
        (None, &normal),
    ] {
        assert_eq!(query(level)["items"][0]["id"], expected.as_str());
    }

    let empty = server.ok(&[
        "recall",
        "--mode",
        "keyword",
        "--scope",
        "*",
        "--scope",
        "notes:*",
        "nonmatching",
    ]);
    assert_eq!(empty["results"], json!([]));
    assert_eq!(empty["searched_scopes"], json!(["notes:normal"]));
    let warnings = empty["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|warning| warning["code"] == "privacy")
        .collect::<Vec<_>>();
    assert_eq!(warnings.len(), 1);
    assert_eq!(
        warnings[0]["counts"],
        json!({"private": 1, "confidential": 2})
    );
    let output = server.run(&[
        "--text",
        "recall",
        "--mode",
        "keyword",
        "--scope",
        "*",
        "--scope",
        "notes:*",
        "nonmatching",
    ]);
    assert!(output.status.success());
    let text = String::from_utf8(output.stdout).unwrap();
    let warning = "1 private scope and 2 confidential scopes not searched. Use --privacy private or --privacy confidential only if the task needs them.";
    assert_eq!(text.lines().filter(|line| *line == warning).count(), 1);

    let mixed = server.ok(&[
        "recall",
        "--mode",
        "keyword",
        "--scope",
        "notes:*",
        "--scope",
        "notes:one",
        "--privacy",
        "private",
        "marker",
    ]);
    assert_eq!(
        mixed["searched_scopes"],
        json!(["notes:normal", "notes:one", "notes:private"])
    );
    assert_eq!(mixed["warnings"].as_array().unwrap().len(), 1);
    assert_eq!(mixed["warnings"][0]["counts"], json!({"confidential": 1}));
    let mixed_ids = ids(&mixed["results"]);
    assert_eq!(mixed_ids.len(), 3);
    for id in [&normal, &private, &confidential] {
        assert!(mixed_ids.contains(&id.as_str()));
    }
    assert!(!mixed.to_string().contains(&denied));
    fault(
        &server.run(&[
            "recall",
            "--mode",
            "keyword",
            "--scope",
            "notes:*",
            "--scope",
            "notes:denied",
            "--privacy",
            "confidential",
            "marker",
        ]),
        3,
        "permission_denied",
    );
}

#[test]
fn persisted_privacy_recall_modes_and_similarity_share_the_scope_cut() {
    let (server, fake) = semantic_fixture();
    let scopes = ["fixture:normal", "fixture:private", "fixture:confidential"];
    let levels = ["normal", "private", "confidential"];
    fake.configure(|b| {
        let mut query = vec![0.0; 768];
        query[0] = 1.0;
        b.vectors
            .insert("task: search result | query: quartz".into(), query);
        for (i, similarity) in [0.8_f32, 0.9, 1.0].into_iter().enumerate() {
            let mut vector = vec![0.0; 768];
            vector[0] = similarity;
            vector[1] = (1.0 - similarity.powi(2)).sqrt();
            b.vectors
                .insert(format!("title: none | text: quartz fixture {i}"), vector);
        }
    });
    let records = scopes.map(|scope| {
        let i = scopes.iter().position(|name| *name == scope).unwrap();
        let id = remember(&server, &format!("quartz fixture {i}"), &["--scope", scope]);
        server.ok(&[
            "maintenance",
            "describe-scope",
            scope,
            "--privacy",
            levels[i],
        ]);
        server.wait_embedding(&id, "embedded");
        id
    });
    for (i, level) in levels.into_iter().enumerate() {
        let mut expected = scopes[..=i].to_vec();
        expected.sort_unstable();
        for (mode, term) in [
            ("keyword", "quartz"),
            ("hybrid", "quartz"),
            ("semantic", "quartz"),
            ("hybrid", ""),
        ] {
            let result = server.ok(&[
                "recall",
                "--mode",
                mode,
                "--scope",
                "fixture:*",
                "--privacy",
                level,
                "--limit",
                "1",
                "--no-touch",
                term,
            ]);
            assert_eq!(ids(&result["results"]), [&records[i]], "{mode} {level}");
            assert_eq!(result["searched_scopes"], json!(expected));
            assert!(result.get("degraded").is_none(), "{result}");
        }
        let similar = server.ok(&[
            "similar",
            "--scope",
            "fixture:*",
            "--privacy",
            level,
            "--limit",
            "1",
            "--query",
            "quartz",
        ]);
        assert_eq!(ids(&similar["results"]), [&records[i]]);
    }
    let anchor = server.ok(&[
        "similar",
        &records[2],
        "--scope",
        "fixture:*",
        "--limit",
        "1",
    ]);
    assert_eq!(ids(&anchor["results"]), [&records[0]]);
    assert_eq!(
        anchor["warnings"][0]["counts"],
        json!({"private":1,"confidential":1})
    );
}

#[test]
fn persisted_privacy_keeps_a_deliberate_default_but_not_its_global_fallback() {
    let server = TestServer::new();
    let global = remember(&server, "fixture marker", &["--scope", "global", "--pin"]);
    let local = remember(&server, "fixture marker", &["--scope", "notes", "--pin"]);
    for scope in ["global", "notes"] {
        server.ok(&[
            "maintenance",
            "describe-scope",
            scope,
            "--privacy",
            "confidential",
        ]);
    }
    let run = |scope, args: &[&str]| {
        let output = server
            .home
            .command(args)
            .env("MEMI_SCOPE", scope)
            .output()
            .unwrap();
        support::server::ok(&output)
    };
    let args = &["recall", "--mode", "keyword", "marker"];
    assert_eq!(ids(&run("global", args)["results"]), [&global]);
    let notes = run("notes", args);
    assert_eq!(ids(&notes["results"]), [&local]);
    assert_eq!(notes["searched_scopes"], json!(["notes"]));
    assert_eq!(notes["warnings"][0]["counts"], json!({"confidential": 1}));
    assert_eq!(run("notes", &["query", "--scope", "*"])["items"], json!([]));
    assert_eq!(server.ok(&["query"])["items"][0]["id"], global.as_str());

    let before = run("notes", &["context", "--scope", "*", "--budget", "100"]);
    assert_eq!(before["items"], json!([]));
    let exact = run("notes", &["context", "--budget", "100"]);
    assert_eq!(exact["items"][0]["id"], local.as_str());
    assert_eq!(server.ok(&["stats"])["total"], 0);
    assert_eq!(server.ok(&["stats", "--scope", "notes"])["total"], 1);
    assert_eq!(
        server.ok(&["stats", "--scope", "absent"])["scopes"],
        json!({})
    );
    assert_eq!(
        server.ok(&["stats", "--privacy", "confidential"])["total"],
        2
    );
}

#[test]
fn pattern_scopes_skip_the_defaults() {
    let server = TestServer::start(TestHome::new(), &["--scope", "project:/a"], &[]);
    remember(&server, "marker", &["--scope", "project:/a"]);
    remember(&server, "marker", &["--scope", "global"]);
    let b = remember(&server, "marker", &["--scope", "project:/b"]);
    assert_eq!(
        ids(&recall(&server, "marker", &["--scope", "project:/b*"])),
        [&b]
    );
    let empty = server.ok(&["recall", "--scope", "missing:*", "marker"]);
    assert_eq!(empty["results"], json!([]));
    assert_eq!(empty["searched_scopes"], json!([]));
    assert_eq!(empty["warnings"], json!([]));
}

fn assert_parts_sum(result: &Value) {
    let parts = &result["parts"];
    let sum = [
        "keyword",
        "semantic",
        "structured",
        "importance",
        "activation",
        "pinned",
    ]
    .iter()
    .map(|name| {
        parts[*name]
            .as_f64()
            .unwrap_or_else(|| panic!("{name} in {parts}"))
    })
    .sum::<f64>();
    let score = result["score"].as_f64().unwrap();
    assert!((sum - score).abs() < 0.001, "{sum} vs {score}: {result}");
}

#[test]
fn every_result_carries_its_score_parts() {
    let (server, _fake) = semantic_fixture();
    let ids = [
        remember(&server, "postgres runs the staging database", &[]),
        remember(&server, "nightly dumps", &["--topic", "postgres"]),
        remember(&server, "postgresql tuning notes", &["--pin"]),
    ];
    for id in &ids {
        server.wait_embedding(id, "embedded");
    }
    let hybrid = server.ok(&["recall", "postgres"])["results"].clone();
    assert!(hybrid.as_array().unwrap().len() >= 2, "{hybrid}");
    for result in hybrid.as_array().unwrap() {
        assert!(result.get("explain").is_none());
        assert_parts_sum(result);
        let matched = result["matched_by"].as_array().unwrap();
        let found = |signal: &str| matched.contains(&json!(signal));
        for (signal, part) in [("keyword", "keyword"), ("semantic", "semantic")] {
            if !found(signal) {
                assert_eq!(result["parts"][part], 0.0, "{result}");
            }
        }
        if !found("topic") && !found("entity") {
            assert_eq!(result["parts"]["structured"], 0.0, "{result}");
        }
    }
    let semantic = server.ok(&["recall", "--mode", "semantic", "postgres"])["results"].clone();
    assert!(!semantic.as_array().unwrap().is_empty());
    for result in semantic.as_array().unwrap() {
        assert_parts_sum(result);
        assert_eq!(result["parts"]["semantic"], result["score"], "{result}");
    }
}

#[test]
fn unrelated_query_scores_clearly_lower() {
    let (server, _fake) = semantic_fixture();
    let scope = ["--scope", "project:demo", "--importance", "0.5"];
    let postgres = remember(&server, "The staging database is Postgres 16", &scope);
    let deploys = remember(
        &server,
        "Deploys run on Fridays",
        &[&scope[..], &["--topic", "deploy"]].concat(),
    );
    let backups = remember(
        &server,
        "Backups go to node1",
        &[&scope[..], &["--entity", "host:node1"]].concat(),
    );
    for id in [&postgres, &deploys, &backups] {
        server.wait_embedding(id, "embedded");
    }
    let related = server.ok(&[
        "recall",
        "--scope",
        "project:demo",
        "which postgres runs on staging",
    ])["results"]
        .clone();
    assert_eq!(related[0]["id"], postgres.as_str(), "{related}");
    let first = related[0]["score"].as_f64().unwrap();
    let unrelated = server.ok(&[
        "recall",
        "--scope",
        "project:demo",
        "favourite pizza topping",
    ])["results"]
        .clone();
    if let Some(top) = unrelated[0]["score"].as_f64() {
        assert!(top < first / 2.0, "{top} vs {first}: {unrelated}");
    }
}

#[test]
fn literal_tokens_rank_first() {
    let server = TestServer::new();
    let scope = ["--scope", "project:demo"];
    let literal = remember(&server, "demo --version prints 0.1.0", &scope);
    remember(
        &server,
        "demo version notes: demo prints the demo version",
        &scope,
    );
    remember(
        &server,
        "demo prints a banner, version 2 of the demo",
        &scope,
    );
    let results = recall(&server, "demo --version prints 0.1.0", &scope);
    assert_eq!(results[0]["id"], literal.as_str(), "{results}");
}

#[test]
fn entity_type_filter_in_recall() {
    let server = TestServer::new();
    let file = server.home.path().join("software.json");
    std::fs::write(
        &file,
        json!({"name":"software","description":"Software work","entities":[
            {"name":"pr","pattern":"^[a-z0-9][a-z0-9._-]*#[0-9]+$","case":"lower",
             "description":"Pull request","examples":["webapp#1"]}]})
        .to_string(),
    )
    .unwrap();
    server.ok(&["package", "apply", "--in", file.to_str().unwrap()]);
    server.ok(&["package", "bind", "software", "*"]);
    let mut prs = Vec::new();
    for n in 0..15 {
        let entity = format!("pr:demo#{n}");
        prs.push(remember(
            &server,
            &format!("review of change {n}"),
            &["--entity", &entity],
        ));
        let person = format!("person:p{n}");
        remember(
            &server,
            &format!("review with colleague {n}"),
            &["--entity", &person],
        );
    }
    let results = recall(&server, "review", &["--entity-type", "pr", "--limit", "10"]);
    let hits = results.as_array().unwrap();
    assert_eq!(hits.len(), 10, "{results}");
    for hit in hits {
        assert!(
            hit["entities"]
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e.as_str().unwrap().starts_with("pr:")),
            "{hit}"
        );
        assert!(prs.contains(&hit["id"].as_str().unwrap().to_owned()));
    }
}

// ─── Typed records with evidence (change add-knowledge-packages) ─────────────

fn package(name: &str) -> String {
    format!("{}/docs/packages/{name}.toml", env!("CARGO_MANIFEST_DIR"))
}

fn typed_id(server: &TestServer, ty: &str, fields: Value, extra: &[&str]) -> String {
    let fields = fields.to_string();
    let mut args = vec![
        "write", "--scope", "personal", "--type", ty, "--fields", &fields,
    ];
    args.extend_from_slice(extra);
    server.ok(&args)["memory"]["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[test]
fn two_claims_share_one_conversation() {
    let server = TestServer::new();
    for name in ["personal", "commitments"] {
        server.ok(&["package", "apply", "--in", &package(name)]);
        server.ok(&["package", "bind", name, "*"]);
    }
    let talk = server.ok(&[
        "write",
        "--scope",
        "personal",
        "--kind",
        "event",
        "At lunch Alex shared her birthday and I agreed to review a proposal.",
    ])["memory"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let birthday = typed_id(
        &server,
        "birthday",
        json!({"person":"person:alex","month":3,"day":14}),
        &["--evidence", &talk],
    );
    let promise = typed_id(
        &server,
        "commitment",
        json!({"responsible":"person:me","beneficiary":"person:alex"}),
        &["Review the proposal.", "--evidence", &talk],
    );
    for id in [&birthday, &promise] {
        let read = &server.ok(&["get", id])["memories"][0];
        assert_eq!(read["support"], "supported", "{read}");
        assert_eq!(read["derived_from"][0]["id"], talk.as_str());
        assert_ne!(read["kind"], "insight");
    }
    assert!(server.ok(&["get", &talk])["memories"][0]["consolidated_at"].is_null());
    // The original assertion is materially edited.
    server.ok(&[
        "write",
        "--id",
        &talk,
        "At lunch Alex declined the proposal.",
    ]);
    for id in [&birthday, &promise] {
        let read = &server.ok(&["get", id])["memories"][0];
        assert_eq!(read["support"], "needs_review", "{read}");
        assert_eq!(read["derived_from"][0]["reason"], "evidence_edited");
    }
    // Recall warns, and the automatic briefing leaves them out.
    let recalled = server.ok(&["recall", "review proposal", "--scope", "personal"]);
    let hit = recalled["results"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == promise.as_str())
        .unwrap_or_else(|| panic!("{recalled}"));
    assert_eq!(hit["support"], "needs_review");
    assert!(recalled["warnings"].to_string().contains(promise.as_str()));
    let context = server.ok(&[
        "context",
        "--scope",
        "personal",
        "--query",
        "review proposal",
    ]);
    assert!(
        !context["items"].to_string().contains(&promise),
        "{context}"
    );
    // Needs-review typed records can be paged, and each stays independently editable.
    let listed = server.ok(&["query", "--scope", "personal", "--needs-review"]);
    assert_eq!(listed["items"].as_array().unwrap().len(), 2, "{listed}");
    let done = server.ok(&[
        "write",
        "--id",
        &promise,
        "--fields",
        r#"{"status":"done"}"#,
        "--expected-version",
        "1",
    ]);
    assert_eq!(done["memory"]["version"], 2);
    assert_eq!(server.ok(&["get", &birthday])["memories"][0]["version"], 1);
}

#[test]
fn legacy_evidence_snapshots_distinguish_automatic_shortening_from_edits() {
    let home = TestHome::new();
    let mut server = TestServer::start(home.clone(), &[], &[]);
    let file = home.path().join("limits.toml");
    let plain = "name = 'samples'\ndescription = 'Synthetic'\n[types.sample_note]\nkind = 'note'\ndescription = 'Sample'\nbehavior = 'record'\n";
    std::fs::write(&file, plain).unwrap();
    let apply = ["package", "apply", "--in", file.to_str().unwrap()];
    server.ok(&apply);
    server.ok(&["package", "bind", "samples", "*"]);
    let cases = ["topic", "body", "summary"].map(|case| {
        let source = server.ok(&[
            "write",
            "--type",
            "sample_note",
            &format!("Original synthetic {case}"),
        ]);
        let source = source["memory"]["id"].as_str().unwrap();
        let derived = server.ok(&[
            "write",
            "--type",
            "sample_note",
            "--evidence",
            source,
            &format!("Claim {case}"),
        ]);
        match case {
            "topic" => server.ok(&["write", "--id", source, "--topic", "synthetic"]),
            "body" => server.ok(&["write", "--id", source, "Changed actual evidence"]),
            _ => server.ok(&["write", "--id", source, "--summary", "Manual correction"]),
        };
        derived["memory"]["id"].as_str().unwrap().to_owned()
    });
    assert!(server.stop().success());
    let db = rusqlite::Connection::open(home.path().join("memi.db")).unwrap();
    assert_eq!(db.execute("UPDATE memory_versions SET snapshot_json=json_remove(snapshot_json,'$.snapshot_summary_defaulted')", []).unwrap(), 3);
    drop(db);
    let server = TestServer::start(home, &[], &[]);
    std::fs::write(
        &file,
        format!("{plain}[types.sample_note.limits]\nsummary = {{ warn_above = 3 }}\n"),
    )
    .unwrap();
    server.ok(&apply);
    for (id, support) in cases
        .iter()
        .zip(["supported", "needs_review", "needs_review"])
    {
        assert_eq!(server.ok(&["get", id])["memories"][0]["support"], support);
    }
}

#[test]
fn shortened_automatic_summary_preserves_keyword_matches_and_evidence() {
    let server = TestServer::new();
    let file = server.home.path().join("limits.toml");
    let plain = "name = 'samples'\ndescription = 'Synthetic'\n[types.sample_note]\nkind = 'note'\ndescription = 'Sample'\nbehavior = 'record'\n";
    std::fs::write(&file, plain).unwrap();
    server.ok(&["package", "apply", "--in", file.to_str().unwrap()]);
    server.ok(&["package", "bind", "samples", "*"]);
    let premise = server.ok(&["write", "--type", "sample_note", "Start beyondshortsummary"]);
    let source = premise["memory"]["id"].as_str().unwrap();
    let claim = server.ok(&[
        "write",
        "--type",
        "sample_note",
        "--evidence",
        source,
        "A derived note",
    ]);
    let id = claim["memory"]["id"].as_str().unwrap();
    let before = server.ok(&["get", id])["memories"][0]["support"].clone();
    assert!(before.to_string().contains("supported"), "{before}");
    std::fs::write(
        &file,
        format!("{plain}[types.sample_note.limits]\nsummary = {{ warn_above = 3 }}\n"),
    )
    .unwrap();
    server.ok(&["package", "apply", "--in", file.to_str().unwrap()]);
    let found = server.ok(&["recall", "beyondshortsummary", "--mode", "keyword"]);
    assert!(ids(&found["results"]).contains(&source), "{found}");
    assert_eq!(server.ok(&["get", id])["memories"][0]["support"], before);
}

#[cfg(feature = "test-hooks")]
#[test]
fn type_expired_evidence_counts_but_a_manual_end_does_not() {
    let home = TestHome::new();
    let db = home.path().join("memi.db");
    let mut before = at(&db, "2026-05-01T00:00:00Z");
    let file = home.path().join("age.toml");
    std::fs::write(&file, "name = 'samples'\ndescription = 'Synthetic'\n[types.sample_note]\nkind = 'note'\ndescription = 'Sample'\nbehavior = 'record'\n[types.sample_note.expire]\nafter = '1d'\n").unwrap();
    before.ok(&["package", "apply", "--in", file.to_str().unwrap()]);
    before.ok(&["package", "bind", "samples", "*"]);
    let type_end = remember(
        &before,
        "Synthetic type premise",
        &["--type", "sample_note"],
    );
    let manual_end = remember(
        &before,
        "Synthetic manual premise",
        &["--type", "sample_note", "--ttl", "1d"],
    );
    let insight = |source| {
        before.ok(&[
            "maintenance",
            "consolidate",
            "--pin",
            "--source",
            source,
            "--summary",
            "Synthetic conclusion",
            "--insight",
            "Synthetic conclusion",
        ])["memory"]["id"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let kept = insight(&type_end);
    let gone = insight(&manual_end);
    let claim = remember(
        &before,
        "Synthetic lasting claim",
        &[
            "--type",
            "sample_note",
            "--evidence",
            &type_end,
            "--expires-at",
            "none",
        ],
    );
    assert!(before.stop().success());
    let after = at(&db, "2026-05-03T00:00:00Z");
    let read = |id| after.ok(&["get", id])["memories"][0].clone();
    assert_eq!(read(&kept)["support"], "supported");
    assert_eq!(read(&kept)["derived_from"][0]["state"], "expired");
    assert_eq!(read(&gone)["support"], "unsupported");
    assert_eq!(read(&claim)["support"], "supported");
    assert_eq!(read(&claim)["derived_from"][0]["state"], "expired");
    let recall = recall(&after, "Synthetic conclusion", &[]);
    assert!(!ids(&recall).contains(&type_end.as_str()));
    let mut after = after;
    std::fs::write(
        &file,
        format!(
            "{}[types.sample_note.forget]\nafter = '1d'\n",
            std::fs::read_to_string(&file).unwrap()
        ),
    )
    .unwrap();
    after.ok(&["package", "apply", "--in", file.to_str().unwrap(), "--yes"]);
    assert!(after.stop().success());
    let cleaned = at(&db, "2026-05-04T00:00:00Z");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    loop {
        let got = cleaned.ok(&["get", "--include-forgotten", &type_end, &manual_end]);
        if got["memories"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["forgotten_by"] == "type")
        {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "cleanup did not run: {got}"
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let read = |id| cleaned.ok(&["get", id])["memories"][0].clone();
    for id in [&kept, &claim] {
        let record = read(id);
        assert_eq!(record["support"], "supported");
        assert_eq!(record["derived_from"][0]["state"], "forgotten");
    }
    assert_eq!(read(&gone)["support"], "unsupported");
}

#[test]
fn semantic_recall_explains_type_exclusion_once_without_word_matches() {
    let (server, _fake) = semantic_fixture();
    let pkg = server.home.path().join("embed.toml");
    std::fs::write(&pkg, "name = 'samples'\ndescription = 'Synthetic'\n[types.sample_note]\nkind = 'note'\ndescription = 'Sample'\nbehavior = 'record'\nembed = false\n").unwrap();
    server.ok(&["package", "apply", "--in", pkg.to_str().unwrap()]);
    server.ok(&["package", "bind", "samples", "*"]);
    for body in ["Synthetic receipt one", "Synthetic receipt two"] {
        server.ok(&["write", "--type", "sample_note", body]);
    }
    let got = server.ok(&[
        "recall",
        "receipt",
        "--type",
        "sample_note",
        "--mode",
        "semantic",
    ]);
    assert_eq!(got["results"], json!([]));
    assert_eq!(
        got["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|w| w["code"] == "embedding_excluded")
            .count(),
        1
    );
}

#[test]
fn a_record_made_only_of_fields_is_searchable() {
    let server = TestServer::new();
    server.ok(&["package", "apply", "--in", &package("infrastructure")]);
    server.ok(&["package", "bind", "infrastructure", "*"]);
    let machine = typed_id(
        &server,
        "machine",
        json!({"host":"host:desk","ram_gb":64,"os":"NixOS"}),
        &[],
    );
    let found = server.ok(&["recall", "NixOS", "--scope", "personal"]);
    assert_eq!(found["results"][0]["id"], machine.as_str(), "{found}");
    assert!(
        found["results"][0]["snippet"]
            .as_str()
            .unwrap()
            .contains("NixOS")
    );
    server.ok(&[
        "write",
        "--id",
        &machine,
        "--fields",
        r#"{"ram_gb":128}"#,
        "--expected-version",
        "1",
    ]);
    let old = server.ok(&["recall", "64", "--scope", "personal"]);
    assert!(
        !old["results"].to_string().contains(&machine),
        "the old capacity must not match: {old}"
    );
    let new = server.ok(&["recall", "128", "--scope", "personal"]);
    assert_eq!(new["results"][0]["id"], machine.as_str());
}
