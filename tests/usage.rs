mod support;

#[path = "support/mcp_client.rs"]
mod mcp_client;

use serde_json::{Value, json};
use support::server::{TestHome, TestServer, fault};

const UNKNOWN: &str = "00000000-0000-7000-8000-000000000000";

fn remember(server: &TestServer, text: &str) -> Value {
    server.ok(&["write", text])["memory"].clone()
}

fn get(server: &TestServer, id: &str) -> Value {
    server.ok(&["get", "--no-touch", id])["memories"][0].clone()
}

fn wait_count(server: &TestServer, id: &str, field: &str, expected: i64) -> Value {
    use std::time::{Duration, Instant};
    let bound = Instant::now() + Duration::from_secs(5);
    loop {
        let memory = get(server, id);
        if memory["usage"][field] == expected {
            return memory;
        }
        assert!(Instant::now() < bound, "no flush: {}", memory["usage"]);
        std::thread::sleep(Duration::from_millis(25));
    }
}

#[test]
fn get_records_an_access() {
    let server = TestServer::new();
    let m = remember(&server, "usage fixture");
    let id = m["id"].as_str().unwrap();
    server.ok(&["get", id]);
    server.ok(&["get", id]);
    let fetched = wait_count(&server, id, "access_count", 2);
    let stamp = fetched["usage"]["last_accessed_at"].as_str().unwrap();
    let when = chrono::DateTime::parse_from_rfc3339(stamp).unwrap();
    assert!((chrono::Utc::now() - when.to_utc()).num_seconds() < 10);
}

#[test]
fn usage_does_not_version_a_memory() {
    let home = TestHome::new();
    let mut server = TestServer::start(home, &[], &[]);
    let m = remember(&server, "same version after use");
    let id = m["id"].as_str().unwrap();
    server.ok(&["get", id]);
    server.ok(&["maintenance", "used", id]);
    assert!(server.stop().success());
    // SQLite is only inspected after the isolated server has stopped. The CLI feed is added in 6.1.
    let store = rusqlite::Connection::open_with_flags(
        server.home.path().join("memi.db"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    let (version, updated_at, access_count, use_count): (i64, String, i64, i64) = store
        .query_row(
            "SELECT version,updated_at,access_count,use_count FROM memories WHERE public_id=?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .unwrap();
    assert_eq!(json!(version), m["version"]);
    assert_eq!(json!(updated_at), m["updated_at"]);
    assert_eq!((access_count, use_count), (1, 1));
    let events: i64 = store
        .query_row("SELECT count(*) FROM events", [], |r| r.get(0))
        .unwrap();
    assert_eq!(events, 1);
}

#[cfg(feature = "test-hooks")]
#[test]
fn inspection_and_maintenance_are_not_reinforcement() {
    let home = TestHome::new();
    let mut initial = TestServer::start(
        home.clone(),
        &[],
        &[("MEMI_TEST_NOW", "2025-07-05T00:00:00Z")],
    );
    let edited = initial.ok(&["write", "marker"])["memory"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    initial.ok(&["write", "--allow-duplicate", "marker"]);
    assert!(initial.stop().success());
    let server = TestServer::start(
        home,
        &[],
        &[
            ("MEMI_TEST_NOW", "2026-05-01T00:00:00Z"),
            ("MEMI_TEST_SCALE", "0.01"),
        ],
    );
    server.ok(&["write", "--id", &edited, "--metadata", "{\"audited\":true}"]);
    server.ok(&["get", &edited]);
    wait_count(&server, &edited, "access_count", 1);
    let response = server.ok(&["recall", "--mode", "keyword", "--explain", "marker"]);
    let rows = response["results"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    let changed = rows.iter().find(|row| row["id"] == edited).unwrap();
    let unchanged = rows.iter().find(|row| row["id"] != edited).unwrap();
    assert_eq!(changed["version"], 2);
    assert_ne!(changed["updated_at"], unchanged["updated_at"]);
    assert_eq!(changed["usage"]["access_count"], 1);
    assert_eq!(unchanged["usage"]["access_count"], 0);
    assert_eq!(
        changed["explain"]["activation"],
        unchanged["explain"]["activation"]
    );
    assert_eq!(
        changed["explain"]["activation"]["last_use"],
        changed["created_at"]
    );
}

#[test]
fn task_briefing_records_no_usage() {
    let home = TestHome::new();
    let mut server = TestServer::start(home.clone(), &[], &[]);
    let ids = ["demo", "shared"].map(|scope| {
        server.ok(&["write", "--scope", scope, "Release procedure"])["memory"]["id"]
            .as_str()
            .unwrap()
            .to_owned()
    });
    let result = server.ok(&[
        "context",
        "--scope",
        "demo",
        "--scope",
        "shared",
        "--query",
        "release procedure",
    ]);
    assert_eq!(result["items"].as_array().unwrap().len(), 2);
    assert!(server.stop().success());
    let server = TestServer::start(home, &[], &[]);
    for id in &ids {
        let usage = &get(&server, id)["usage"];
        for field in ["access_count", "use_count", "recall_count"] {
            assert_eq!(usage[field], 0);
        }
    }
}

#[test]
fn persisted_privacy_briefings_filter_before_budget_without_recording_usage() {
    let server = TestServer::new();
    let ids = ["fixture:normal", "fixture:private", "fixture:confidential"].map(|scope| {
        server.ok(&["write", "--scope", scope, "--pin", "quartz fixture"])["memory"]["id"]
            .as_str()
            .unwrap()
            .to_owned()
    });
    for (scope, level) in [
        ("fixture:private", "private"),
        ("fixture:confidential", "confidential"),
    ] {
        server.ok(&["maintenance", "describe-scope", scope, "--privacy", level]);
    }
    for task in [false, true] {
        let briefing = |scope| {
            let mut args = vec!["context", "--scope", scope, "--budget", "100"];
            if task {
                args.extend(["--query", "quartz"]);
            }
            server.ok(&args)
        };
        let broad = briefing("*");
        let exact = briefing("fixture:normal");
        assert_eq!(broad["items"][0]["id"], ids[0]);
        for field in ["items", "text", "used_chars", "truncated"] {
            assert_eq!(broad[field], exact[field]);
        }
        assert_eq!(briefing("fixture:private")["items"][0]["id"], ids[1]);
        let mut args = vec!["context", "--budget", "100"];
        if task {
            args.extend(["--query", "quartz"]);
        }
        let defaulted = support::server::ok(
            &server
                .home
                .command(&args)
                .env("MEMI_SCOPE", "fixture:confidential")
                .output()
                .unwrap(),
        );
        assert_eq!(defaulted["items"][0]["id"], ids[2]);
    }
    for id in &ids {
        let usage = &get(&server, id)["usage"];
        for field in ["access_count", "use_count", "recall_count"] {
            assert_eq!(usage[field], 0);
        }
    }
}

#[test]
fn listing_records_nothing() {
    let server = TestServer::start(TestHome::new(), &[], &[("MEMI_TEST_SCALE", "0.01")]);
    let m = remember(&server, "no touch on list");
    let id = m["id"].as_str().unwrap();
    for _ in 0..10 {
        assert_eq!(server.ok(&["query"])["items"][0]["id"], id);
    }
    assert_eq!(get(&server, id)["usage"], m["usage"]);
}

#[cfg(feature = "lua")]
#[test]
fn lua_listing_records_no_usage() {
    let home = TestHome::new();
    std::fs::write(home.path().join("config.toml"), "[lua]\nenabled = true\n").unwrap();
    let server = TestServer::start(home, &[], &[]);
    let m = remember(&server, "no touch on script reads");
    let source = server.home.path().join("passive.lua");
    std::fs::write(
        &source,
        "local row = memi.query({})(); return memi.get(row.id).id",
    )
    .unwrap();
    let result = server.ok(&["lua", "eval", "--in", source.to_str().unwrap()]);
    assert_eq!(result["value"], m["id"]);
    assert_eq!(server.ok(&["query"])["items"][0]["usage"], m["usage"]);
}

#[test]
fn marking_memories_used() {
    let server = TestServer::start(TestHome::new(), &[], &[("MEMI_TEST_SCALE", "0.01")]);
    let a = remember(&server, "a");
    let b = remember(&server, "b");
    let (a, b) = (a["id"].as_str().unwrap(), b["id"].as_str().unwrap());
    let response = server.ok(&["maintenance", "used", a, b, UNKNOWN]);
    assert_eq!(response["missing"], json!([UNKNOWN]));
    for id in [a, b] {
        assert_eq!(wait_count(&server, id, "use_count", 1)["version"], 1);
    }
    fault(
        &server.run(&["maintenance", "used", UNKNOWN]),
        3,
        "not_found",
    );
}

#[cfg(feature = "test-hooks")]
#[test]
fn stale_memories() {
    let store_home = TestHome::new();
    let db = store_home.path().join("memi.db");
    let args = ["--db", db.to_str().unwrap()];
    let mut created = TestServer::start(
        TestHome::new(),
        &args,
        &[("MEMI_TEST_NOW", "2026-01-01T00:00:00Z")],
    );
    let a = remember(&created, "old a");
    let b = remember(&created, "old b");
    let (a, b) = (a["id"].as_str().unwrap(), b["id"].as_str().unwrap());
    assert!(created.stop().success());
    let mut yesterday = TestServer::start(
        TestHome::new(),
        &args,
        &[("MEMI_TEST_NOW", "2026-04-30T00:00:00Z")],
    );
    yesterday.ok(&["get", b]);
    assert!(yesterday.stop().success());
    let server = TestServer::start(
        TestHome::new(),
        &args,
        &[("MEMI_TEST_NOW", "2026-05-01T00:00:00Z")],
    );
    let result = server.ok(&["query", "--stale", "90d"]);
    assert_eq!(result["items"].as_array().unwrap().len(), 1);
    assert_eq!(result["items"][0]["id"], a);
    let page = server.ok(&["query", "--order", "last_used", "--limit", "1"]);
    assert_eq!(page["items"][0]["id"], b);
    assert_eq!(
        server.ok(&[
            "query",
            "--order",
            "last_used",
            "--cursor",
            page["next_cursor"].as_str().unwrap()
        ])["items"][0]["id"],
        a
    );
}

#[test]
fn recall_records_usage_only_for_direct_hits() {
    let home = TestHome::new();
    let mut server = TestServer::start(home.clone(), &[], &[]);
    let a = server.ok(&["write", "--entity", "host:node1", "Service manual"]);
    let b = server.ok(&["write", "--entity", "host:node1", "Replaced PSU"]);
    let a = a["memory"]["id"].as_str().unwrap();
    let b = b["memory"]["id"].as_str().unwrap();
    let result = server.ok(&[
        "recall",
        "--mode",
        "keyword",
        "--limit",
        "1",
        "--related",
        "service manual",
    ]);
    assert_eq!(result["results"][0]["id"], a);
    assert_eq!(result["results"][0]["leads"][0]["id"], b);
    assert!(server.stop().success());
    let server = TestServer::start(home, &[], &[]);
    assert_eq!(get(&server, a)["usage"]["recall_count"], 1);
    for field in ["access_count", "use_count", "recall_count"] {
        assert_eq!(get(&server, b)["usage"][field], 0);
    }
}

#[tokio::test]
async fn graph_records_no_usage() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[("MEMI_TEST_SCALE", "0.01")]);
    let a = server.ok(&["write", "--entity", "person:alex", "graph start"])["memory"].clone();
    let b = server.ok(&["write", "--entity", "person:alex", "graph neighbour"])["memory"].clone();
    let c = remember(&server, "graph far end");
    let ids = [&a, &b, &c].map(|m| m["id"].as_str().unwrap().to_owned());
    // Depth 2: the start, `c` (a link) and `person:alex` at one hop, `b` at two.
    server.ok(&["link", "add", &ids[0], &ids[2], "--relation", "related"]);
    let before = ids.clone().map(|id| get(&server, &id)["usage"].clone());
    let client = mcp_client::connect(&server.home, "/mcp/admin").await;
    let result =
        mcp_client::call(&client, "memory_graph", json!({"node": ids[0], "depth": 2})).await;
    assert_ne!(result.is_error, Some(true), "{result:?}");
    let graph = result.structured_content.unwrap();
    let returned = graph["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|node| node["kind"] == "memory")
        .count();
    assert_eq!(returned, 3, "{graph}");
    mcp_client::cancel(client).await;
    // A recorded access to another memory shows that a flush has happened since.
    let sentinel = remember(&server, "sentinel");
    let sentinel = sentinel["id"].as_str().unwrap();
    server.ok(&["get", sentinel]);
    wait_count(&server, sentinel, "access_count", 1);
    let after = ids.map(|id| get(&server, &id)["usage"].clone());
    assert_eq!(after, before);
}
