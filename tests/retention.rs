#[cfg(feature = "test-hooks")]
#[path = "support/mcp_client.rs"]
mod mcp_client;
mod support;

use serde_json::json;
#[cfg(feature = "test-hooks")]
use support::server::TestHome;
use support::server::{TestServer, fault};

fn remember(server: &TestServer, text: &str, options: &[&str]) -> String {
    let mut args = vec!["write", text];
    args.extend(options);
    server.ok(&args)["memory"]["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[test]
fn persisted_privacy_keeps_managed_sync_and_retention_deliberate() {
    let server = TestServer::new();
    let root = server.home.path().join("bundle");
    std::fs::create_dir(&root).unwrap();
    let file = root.join("page.md");
    remember(&server, "fixture scope seed", &["--scope", "reading"]);
    server.ok(&[
        "maintenance",
        "describe-scope",
        "reading",
        "--privacy",
        "confidential",
    ]);
    std::fs::write(&file, "---\ntype: Metric\ntitle: Source title\n---\nbody").unwrap();
    let sync = || {
        server.ok(&[
            "sources",
            "sync",
            root.to_str().unwrap(),
            "--source",
            "docs",
            "--scope",
            "reading",
            "--format",
            "okf",
        ])
    };
    sync();
    let rows = server.ok(&["query", "--scope", "reading", "--managed-source", "docs"]);
    let id = rows["items"][0]["id"].as_str().unwrap();
    for level in ["normal", "private", "confidential"] {
        let count = usize::from(level == "confidential");
        let sources = server.ok(&["sources", "list", "--privacy", level]);
        assert_eq!(sources["sources"].as_array().unwrap().len(), count);
        let visible = server.ok(&[
            "query",
            "--scope",
            "*",
            "--privacy",
            level,
            "--managed-source",
            "docs",
        ]);
        assert_eq!(visible["items"].as_array().unwrap().len(), count);
        assert_eq!(visible.to_string().contains(id), count != 0);
    }
    let source = server.ok(&["sources", "list", "--scope", "reading"]);
    assert_eq!(source["sources"][0]["counts"]["live"], 1);
    let get =
        || server.ok(&["--no-touch", "get", id, "--include-forgotten"])["memories"][0].clone();
    server.ok(&["write", "--id", id, "Keep my summary"]);
    std::fs::remove_file(&file).unwrap();
    assert_eq!(sync()["updated"], 1);
    assert_eq!(get()["fields"]["outdated"], true);
    let pinned = server.ok(&["write", "--id", id, "--pin"]);
    assert_eq!(pinned["memory"]["fields"]["outdated"], true);
    let stale_version = (pinned["memory"]["version"].as_i64().unwrap() - 1).to_string();
    fault(
        &server.run(&[
            "write",
            "--id",
            id,
            "--expected-version",
            &stale_version,
            "Keep my summary",
        ]),
        3,
        "conflict",
    );
    for args in [
        vec![
            "write",
            "--id",
            id,
            "--summary",
            "My replacement title",
            "Keep my summary",
        ],
        vec![
            "write",
            "--id",
            id,
            "--fields",
            r#"{"outdated":false}"#,
            "Keep my summary",
        ],
    ] {
        fault(&server.run(&args), 3, "managed_by_source");
    }
    assert_eq!(get()["fields"]["outdated"], true);
    let reviewed = server.ok(&["write", "--id", id, "Keep my summary"])["memory"].clone();
    assert_eq!(reviewed["summary"], "Source title");
    assert_eq!(reviewed["fields"]["outdated"], false);
    let before_repeat = get();
    assert_eq!(sync()["updated"], 0);
    assert_eq!(get(), before_repeat);
    fault(
        &server.run(&["maintenance", "forget", id]),
        3,
        "managed_by_source",
    );
    server.ok(&["maintenance", "forget", id, "--force"]);
    let forgotten = get();
    std::fs::write(
        &file,
        "---\ntype: Metric\ntitle: Changed title\npinned: false\n---\nchanged",
    )
    .unwrap();
    assert_eq!(sync()["unchanged"], 1);
    assert_eq!(get(), forgotten);
    server.ok(&["maintenance", "restore", id]);
    assert_eq!(sync()["updated"], 1);
    let restored = get();
    assert_eq!(restored["summary"], "Changed title");
    assert_eq!(restored["text"], "Keep my summary");
    assert_eq!(restored["pinned"], true);
    assert_eq!(restored["fields"]["outdated"], true);
}

#[test]
fn forget_then_restore() {
    let server = TestServer::new();
    let id = remember(&server, "orchard memo", &[]);
    let before = server.ok(&["get", &id])["memories"][0]["embedding"].clone();
    server.ok(&["maintenance", "forget", &id, "--reason", "wrong project"]);
    assert_eq!(server.ok(&["recall", "orchard"])["results"], json!([]));
    let forgotten = server.ok(&["get", &id, "--include-forgotten"]);
    assert_eq!(forgotten["memories"][0]["state"], "forgotten");
    assert_eq!(forgotten["memories"][0]["status_reason"], "wrong project");
    server.ok(&["maintenance", "restore", &id]);
    let restored = server.ok(&["recall", "orchard"]);
    assert_eq!(restored["results"][0]["id"], id);
    assert_eq!(restored["results"][0]["state"], "live");
    assert_eq!(restored["results"][0]["embedding"], before);
    server.ok(&["maintenance", "invalidate", &id]);
    server.ok(&["maintenance", "forget", &id]);
    assert_eq!(
        server.ok(&["maintenance", "restore", &id])["memories"][0]["state"],
        "invalidated"
    );
}

#[test]
fn forgetting_an_unknown_memory() {
    let server = TestServer::new();
    fault(
        &server.run(&[
            "maintenance",
            "forget",
            "00000000-0000-7000-8000-000000000000",
        ]),
        3,
        "not_found",
    );
}

#[test]
fn purge_needs_confirmation() {
    let server = TestServer::new();
    let id = remember(&server, "purge me", &[]);
    server.ok(&["maintenance", "forget", &id]);
    let error = fault(
        &server.run(&["maintenance", "purge", &id]),
        1,
        "confirmation_required",
    );
    assert!(
        error["message"].as_str().unwrap().contains("--yes"),
        "{error}"
    );
    assert_eq!(
        server.ok(&["get", "--include-forgotten", &id])["memories"][0]["id"],
        id
    );
}

#[test]
fn purge_removes_relations_and_evidence() {
    let server = TestServer::new();
    let definition = json!({"name":"software","description":"Software work",
        "entities":[{"name":"mr","pattern":"^[a-z0-9][a-z0-9._-]*![0-9]+$","case":"lower",
            "description":"Merge request","examples":["demo!1"]}],
        "relations":[{"name":"stacked_on","from":["mr"],"to":["mr"],
            "description":"Source is stacked on target"}]});
    let file = server.home.path().join("software.json");
    std::fs::write(&file, definition.to_string()).unwrap();
    server.ok(&["package", "apply", "--in", file.to_str().unwrap()]);
    server.ok(&["package", "bind", "software", "project:*"]);
    // `person:alex` is also mentioned elsewhere, so it stays a node after the purge.
    remember(&server, "other", &["--entity", "person:alex"]);
    let m = remember(&server, "evidence and subject", &[]);
    server.ok(&["link", "add", &m, "person:alex", "--relation", "about"]);
    server.ok(&[
        "link",
        "add",
        "mr:demo!2",
        "mr:demo!1",
        "--relation",
        "stacked_on",
        "--evidence",
        &m,
        "--scope",
        "project:a",
    ]);
    let before = server.ok(&["graph", "person:alex"]);
    assert!(before.to_string().contains(&m), "{before}");
    server.ok(&["maintenance", "forget", &m]);
    server.ok(&["maintenance", "purge", "--yes", &m]);
    let alex = server.ok(&["graph", "person:alex"]);
    assert!(!alex.to_string().contains(&m), "{alex}");
    let stacked = server.ok(&["graph", "mr:demo!2"]);
    let edges = stacked["edges"].as_array().unwrap();
    assert_eq!(edges.len(), 1, "{stacked}");
    assert_eq!(edges[0]["relation"], "stacked_on");
    assert!(edges[0].get("evidence").is_none(), "{stacked}");
}

#[test]
fn live_memory_cannot_be_purged() {
    let server = TestServer::new();
    let id = remember(&server, "retain me", &[]);
    fault(
        &server.run(&["maintenance", "purge", &id, "--yes"]),
        3,
        "invalid_state",
    );
    assert_eq!(server.ok(&["get", &id])["memories"][0]["state"], "live");
}

#[cfg(feature = "test-hooks")]
fn at(db: &std::path::Path, date: &str) -> TestServer {
    TestServer::start(
        TestHome::new(),
        &["--db", db.to_str().unwrap()],
        &[("MEMI_TEST_NOW", date)],
    )
}

#[cfg(feature = "test-hooks")]
#[test]
fn purge_by_age() {
    let home = TestHome::new();
    let db = home.path().join("memi.db");
    let mut old = at(&db, "2026-03-22T00:00:00Z");
    let a = remember(&old, "first", &[]);
    let b = remember(&old, "second", &[]);
    let c = remember(&old, "third", &[]);
    old.ok(&["maintenance", "forget", &a, &b]);
    old.stop();
    let mut recent = at(&db, "2026-04-26T00:00:00Z");
    recent.ok(&["maintenance", "forget", &c]);
    recent.stop();
    let server = at(&db, "2026-05-01T00:00:00Z");
    let result = server.ok(&["maintenance", "purge", "--forgotten-before", "30d", "--yes"]);
    assert_eq!(result["ids"], json!([a, b]));
    assert_eq!(
        server.ok(&["query", "--state", "forgotten"])["items"][0]["id"],
        c
    );
}

#[test]
fn vacuumed_purge() {
    let server = TestServer::new();
    let text = "zebra-canary-42";
    let locator = "notes/purge-reference-canary";
    let references = serde_json::json!([{"locator":locator}]).to_string();
    let id = remember(&server, text, &["--references", &references]);
    server.ok(&["write", "--id", &id, "edited", "--references", "[]"]);
    let conn = rusqlite::Connection::open(server.home.path().join("memi.db")).unwrap();
    let count = |table| {
        conn.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| {
            r.get::<_, i64>(0)
        })
        .unwrap()
    };
    assert_eq!(count("scope_references"), 0);
    assert_eq!(count("memory_attachments"), 0);
    // Attach it again so the purge exercises current attachments as well as history.
    server.ok(&["write", "--id", &id, "--references", &references]);
    assert_eq!(count("scope_references"), 1);
    server.ok(&["maintenance", "forget", &id]);
    assert_eq!(
        server.ok(&["maintenance", "purge", &id, "--yes", "--vacuum"])["vacuumed"],
        true
    );
    assert_eq!(count("scope_references"), 0);
    assert_eq!(count("memory_attachments"), 0);
    assert_eq!(count("memory_versions"), 0);
    for name in ["memi.db", "memi.db-wal"] {
        let data = match std::fs::read(server.home.path().join(name)) {
            Ok(data) => data,
            Err(e) if name.ends_with("-wal") && e.kind() == std::io::ErrorKind::NotFound => {
                continue;
            }
            Err(e) => panic!("read {name}: {e}"),
        };
        for secret in [text, locator] {
            assert!(!data.windows(secret.len()).any(|s| s == secret.as_bytes()));
        }
    }
}

/// The search index stores words, not sentences, so this looks for words that it keeps as they are.
/// It may shorten the start of a word that it shares with a neighbour; the ends here are unique.
#[test]
fn vacuumed_purge_leaves_no_word() {
    let mut server = TestServer::new();
    let secret = |n: usize| {
        let id = remember(&server, &format!("Once it was otterxyzzy{n}0"), &[]);
        server.ok(&[
            "write",
            "--id",
            &id,
            &format!("The password is hunterxyzzy{n}1"),
            "--summary",
            &format!("About quokkaxyzzy{n}2"),
            "--topic",
            &format!("walrusxyzzy{n}3"),
            "--entity",
            &format!("person:ibexxyzzy{n}4"),
            "--source",
            &format!("gnuxyzzy{n}5"),
        ]);
        id
    };
    let other = |n: usize| remember(&server, &format!("Shelf{n} holds paint"), &[]);
    let mut others: Vec<String> = (0..10).map(other).collect();
    let secrets = [secret(1), secret(2)];
    others.extend((10..20).map(other));
    let notes = server.home.path().join("notes.txt");
    std::fs::write(&notes, "hunterxyzzy11").unwrap();

    let left = |home: &std::path::Path, n: usize| -> Vec<String> {
        let mut left = Vec::new();
        for name in ["memi.db", "memi.db-wal"] {
            let data = match std::fs::read(home.join(name)) {
                Ok(data) => data,
                Err(e) if name.ends_with("-wal") && e.kind() == std::io::ErrorKind::NotFound => {
                    continue;
                }
                Err(e) => panic!("read {name}: {e}"),
            };
            for field in 0..6 {
                let end = format!("xyzzy{n}{field}");
                if data.windows(end.len()).any(|s| s == end.as_bytes()) {
                    left.push(format!("{end} in {name}"));
                }
            }
        }
        left
    };
    assert!(!left(server.home.path(), 1).is_empty());
    // The first purge leaves an index of one piece; the second has to clean that one as well.
    for (n, id) in [(1, &secrets[0]), (2, &secrets[1])] {
        server.ok(&["maintenance", "forget", id]);
        server.ok(&["maintenance", "purge", id, "--yes", "--vacuum"]);
        assert_eq!(left(server.home.path(), n), [""; 0], "memi is running");
    }
    for (n, id) in others.iter().enumerate() {
        let found = server.ok(&["recall", &format!("shelf{n}")]);
        assert_eq!(found["results"][0]["id"], id.as_str(), "{found}");
    }
    assert!(server.stop().success());
    for n in [1, 2] {
        assert_eq!(left(server.home.path(), n), [""; 0], "memi has stopped");
    }
    let conn = rusqlite::Connection::open(server.home.path().join("memi.db")).unwrap();
    let check: String = conn
        .query_row("PRAGMA integrity_check", [], |r| r.get(0))
        .unwrap();
    assert_eq!(check, "ok");
    // Only the database is cleaned.
    assert_eq!(std::fs::read_to_string(&notes).unwrap(), "hunterxyzzy11");
}

#[test]
fn purged_memory_is_gone_everywhere() {
    let server = TestServer::new();
    let id = remember(&server, "canary", &["--key", "old-key"]);
    server.ok(&["write", "--id", &id, "--pin"]);
    server.ok(&["maintenance", "forget", &id]);
    server.ok(&["maintenance", "purge", &id, "--yes"]);
    fault(
        &server.run(&["get", "--include-forgotten", &id]),
        3,
        "not_found",
    );
    fault(&server.run(&["history", &id]), 3, "not_found");
    assert_eq!(server.ok(&["recall", "canary"])["results"], json!([]));
    assert_ne!(remember(&server, "new record", &["--key", "old-key"]), id);
}

#[test]
fn persisted_privacy_keeps_purged_source_citations_only_for_unfiltered_reads() {
    let server = TestServer::new();
    let a = remember(&server, "first", &[]);
    let b = remember(&server, "second", &[]);
    let i = server.ok(&[
        "maintenance",
        "consolidate",
        "--source",
        &a,
        "--source",
        &b,
        "--summary",
        "summary",
        "--insight",
        "orchard memo",
    ]);
    let id = i["memory"]["id"].as_str().unwrap();
    server.ok(&["maintenance", "forget", &a]);
    server.ok(&["maintenance", "purge", &a, "--yes"]);
    let expected = json!([{"id":a,"state":"purged","captured_version":1,"reason":"unavailable"},
                          {"id":b,"state":"live","captured_version":1}]);
    assert_eq!(
        server.ok(&["get", id])["memories"][0]["derived_from"],
        expected
    );
    assert_eq!(
        server.ok(&["recall", "orchard"])["results"][0]["derived_from"],
        expected
    );
    assert!(server.ok(&["get", &b])["memories"][0]["consolidated_at"].is_string());

    remember(&server, "fixture", &["--scope", "hidden"]);
    server.ok(&[
        "maintenance",
        "describe-scope",
        "hidden",
        "--privacy",
        "private",
    ]);
    let filtered = server.ok(&["get", id]);
    assert_eq!(filtered["memories"][0]["support"], "needs_review");
    assert!(!filtered.to_string().contains(&a));
    for (args, key) in [
        (
            &["recall", "--scope", "*", "--mode", "keyword", "orchard"][..],
            "results",
        ),
        (&["query", "--scope", "*", "--needs-review"][..], "items"),
    ] {
        let result = server.ok(args);
        assert_eq!(result[key][0]["id"], id);
        assert_eq!(result[key][0]["support"], "needs_review");
        assert!(!result.to_string().contains(&a));
    }
    for args in [
        vec!["context", "--scope", "*"],
        vec!["context", "--scope", "*", "--query", "orchard"],
    ] {
        let result = server.ok(&args);
        assert!(!result["items"].to_string().contains(id));
        assert!(!result.to_string().contains(&a));
    }
    assert_eq!(
        server.ok(&["get", id, "--privacy", "private"])["memories"][0]["derived_from"],
        expected
    );
}

#[cfg(feature = "test-hooks")]
#[test]
fn short_lived_note() {
    let home = TestHome::new();
    let db = home.path().join("memi.db");
    let mut initial = at(&db, "2026-05-01T00:00:00Z");
    let id = remember(&initial, "temp token rotated", &["--ttl", "1s"]);
    assert_eq!(initial.ok(&["recall", "token"])["results"][0]["id"], id);
    initial.stop();
    let expired = at(&db, "2026-05-01T00:00:02Z");
    assert_eq!(expired.ok(&["recall", "token"])["results"], json!([]));
    assert_eq!(expired.ok(&["get", &id])["memories"][0]["state"], "expired");
    assert_eq!(
        expired.ok(&["write", "--id", &id, "--expires-at", "none"])["memory"]["state"],
        "live"
    );
}

#[cfg(feature = "test-hooks")]
#[test]
fn type_expiry_preview_and_manual_override_use_the_record_edit_time() {
    let home = TestHome::new();
    let db = home.path().join("memi.db");
    let file = home.path().join("sample.toml");
    let plain = "name = 'samples'\ndescription = 'Synthetic'\n[types.sample_note]\nkind = 'note'\ndescription = 'Sample'\nbehavior = 'record'\n";
    std::fs::write(&file, plain).unwrap();
    let mut before = at(&db, "2026-05-01T00:00:00Z");
    before.ok(&["package", "apply", "--in", file.to_str().unwrap()]);
    before.ok(&["package", "bind", "samples", "*"]);
    let write = before.ok(&["write", "--type", "sample_note", "Synthetic note"]);
    let id = write["memory"]["id"].as_str().unwrap();
    assert!(before.stop().success());
    let server = at(&db, "2026-05-10T00:00:00Z");
    std::fs::write(
        &file,
        format!("{plain}[types.sample_note.expire]\nafter = '7d'\n"),
    )
    .unwrap();
    let pkg = ["package", "apply", "--in", file.to_str().unwrap()];
    let mut dry = pkg.to_vec();
    dry.push("--dry-run");
    let preview = server.ok(&dry);
    assert_eq!(preview["preview"]["groups"][0]["expiring_now"], 1);
    assert_eq!(server.ok(&["get", id])["memories"][0]["state"], "live");
    fault(&server.run(&pkg), 1, "confirmation_required");
    let mut yes = pkg.to_vec();
    yes.push("--yes");
    server.ok(&yes);
    let row = server.ok(&["get", id]);
    let row = &row["memories"][0];
    assert_eq!(row["state"], "expired");
    assert_eq!(row["expires_at_source"], "type");
    assert_eq!(row["version"], 1);
    assert_eq!(row["updated_at"], write["memory"]["updated_at"]);
    let history = server.ok(&["history", id]);
    server.ok(&["package", "bind", "samples", "global"]);
    server.ok(&["package", "unbind", "samples", "global"]);
    fault(
        &server.run(&["package", "unbind", "samples", "*"]),
        3,
        "invalid_state",
    );
    let date = |duration| format!("{plain}[types.sample_note.expire]\nafter = '{duration}'\n");
    for (definition, state, expiry) in [
        (date("60d"), "live", json!("2026-06-30T00:00:00.000000Z")),
        (plain.to_owned(), "live", json!(null)),
        (date("7d"), "expired", json!("2026-05-08T00:00:00.000000Z")),
    ] {
        std::fs::write(&file, definition).unwrap();
        server.ok(&yes);
        let row = &server.ok(&["get", id])["memories"][0];
        assert_eq!(row["state"], state);
        assert_eq!(row["expires_at"], expiry);
        assert_eq!(row["version"], 1);
        assert_eq!(row["updated_at"], write["memory"]["updated_at"]);
    }
    let after_apply = server.ok(&["history", id]);
    assert_eq!(after_apply["versions"], history["versions"]);
    server.ok(&["maintenance", "forget", id]);
    let renewed = server.ok(&["maintenance", "restore", id]);
    assert_eq!(renewed["memories"][0]["state"], "live");
    assert_eq!(renewed["memories"][0]["expires_at_source"], "type");
    assert!(
        renewed["memories"][0]["expires_at"]
            .as_str()
            .unwrap()
            .starts_with("2026-05-17T")
    );
    let patched = server.ok(&["write", "--id", id, "--expires-at", "none"]);
    assert_eq!(patched["memory"]["state"], "live");
    assert_eq!(patched["memory"]["expires_at_source"], "manual");
    server.ok(&["maintenance", "forget", id]);
    let restored = server.ok(&["maintenance", "restore", id]);
    assert_eq!(restored["memories"][0]["expires_at_source"], "manual");
    assert!(restored["memories"][0]["expires_at"].is_null());
}

#[cfg(feature = "test-hooks")]
#[test]
fn planned_cleanup_waits_and_restore_explicitly_opts_out() {
    use std::time::{Duration, Instant};

    let home = TestHome::new();
    let db = home.path().join("memi.db");
    let file = home.path().join("samples.toml");
    std::fs::write(&file, "name = 'samples'\ndescription = 'Synthetic'\n[types.sample_note]\nkind = 'note'\ndescription = 'Sample'\nbehavior = 'record'\nembed = false\n[types.sample_note.expire]\nafter = '1d'\n[types.sample_note.forget]\nafter = '7d'\n").unwrap();
    let mut before = at(&db, "2026-05-01T00:00:00Z");
    before.ok(&["package", "apply", "--in", file.to_str().unwrap()]);
    before.ok(&["package", "bind", "samples", "*"]);
    let a = remember(&before, "Synthetic note A", &["--type", "sample_note"]);
    let b = remember(&before, "Synthetic note B", &["--type", "sample_note"]);
    assert!(before.stop().success());
    let mut waiting = at(&db, "2026-05-08T23:59:59Z");
    let get = waiting.ok(&["get", &a]);
    assert_eq!(get["memories"][0]["state"], "expired");
    assert_eq!(get["memories"][0]["forget_wait"], "delay");
    assert!(waiting.stop().success());
    let mut due = at(&db, "2026-05-09T00:00:00Z");
    let deadline = Instant::now() + Duration::from_secs(3);
    let event = loop {
        let events = due.ok(&["events"]);
        if let Some(event) = events["events"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["kind"] == "memory.forgotten")
        {
            break event.clone();
        }
        assert!(Instant::now() < deadline, "cleanup did not run: {events}");
        std::thread::sleep(Duration::from_millis(20));
    };
    assert_eq!(event["data"]["reason"], "type_cleanup");
    assert_eq!(event["data"]["count"], 2);
    let ids = event["ids"].as_array().unwrap();
    assert!(ids.contains(&json!(a)) && ids.contains(&json!(b)));
    let row = due.ok(&["get", "--include-forgotten", &a]);
    assert_eq!(row["memories"][0]["forgotten_by"], "type");
    let backup = home.path().join("snapshot.jsonl");
    due.ok(&[
        "export",
        "--include-forgotten",
        "--include-vectors",
        "--out",
        backup.to_str().unwrap(),
    ]);
    let copy_home = TestHome::new();
    let copy = at(&copy_home.path().join("memi.db"), "2026-05-09T00:00:00Z");
    copy.ok(&["import", "--in", backup.to_str().unwrap()]);
    let copy_row = copy.ok(&["get", "--include-forgotten", &a]);
    for key in [
        "id",
        "state",
        "forgotten_by",
        "forgotten_at",
        "expires_at_source",
        "expires_at",
        "embedding",
    ] {
        assert_eq!(copy_row["memories"][0][key], row["memories"][0][key]);
    }
    let restored = due.ok(&["maintenance", "restore", &a]);
    assert_eq!(restored["memories"][0]["expires_at_source"], "manual");
    assert!(restored["memories"][0].get("forgotten_by").is_none());
    assert!(due.stop().success());
    let later = at(&db, "2027-01-01T00:00:00Z");
    assert_eq!(later.ok(&["get", &a])["memories"][0]["state"], "live");
    assert_eq!(
        later.ok(&["get", "--include-forgotten", &b])["memories"][0]["state"],
        "forgotten"
    );
}

#[cfg(feature = "test-hooks")]
#[test]
fn external_authority_reports_managed_wait_and_prevents_cleanup() {
    let home = TestHome::new();
    let db = home.path().join("memi.db");
    let mut before = at(&db, "2026-05-01T00:00:00Z");
    let file = home.path().join("samples.toml");
    std::fs::write(&file, "name = 'samples'\ndescription = 'Synthetic'\n[types.sample_note]\nkind = 'note'\ndescription = 'Sample'\nbehavior = 'record'\n[types.sample_note.expire]\nafter = '1d'\n[types.sample_note.forget]\nafter = '1d'\n").unwrap();
    before.ok(&["package", "apply", "--in", file.to_str().unwrap()]);
    before.ok(&["package", "bind", "samples", "*"]);
    let id = remember(
        &before,
        "Synthetic tracker note",
        &[
            "--type",
            "sample_note",
            "--authority",
            "external",
            "--authority-locator",
            "issue://fixture/1",
            "--references",
            r#"[{"locator":"issue://fixture/1"}]"#,
        ],
    );
    assert!(before.stop().success());
    let after = at(&db, "2026-05-08T00:00:00Z");
    let got = after.ok(&["get", &id]);
    let row = &got["memories"][0];
    assert_eq!(row["state"], "expired");
    assert_eq!(row["forget_wait"], "managed");
    assert_eq!(row["authority"], "external");
    assert_eq!(
        after.ok(&["query", "--state", "expired"])["items"][0]["forget_wait"],
        "managed"
    );
    assert!(
        !after
            .ok(&["events", "--kind", "memory.forgotten"])
            .to_string()
            .contains(&id)
    );
}

#[cfg(feature = "test-hooks")]
#[test]
fn cleanup_checks_lasting_links_and_scope_privacy_at_commit() {
    use std::time::{Duration, Instant};

    let home = TestHome::new();
    let db = home.path().join("memi.db");
    let file = home.path().join("samples.toml");
    std::fs::write(&file, "name = 'samples'\ndescription = 'Synthetic'\n[types.sample_note]\nkind = 'note'\ndescription = 'Sample'\nbehavior = 'record'\n[types.sample_note.expire]\nafter = '1d'\n[types.sample_note.forget]\nafter = '1d'\nonly_if_linked = true\n").unwrap();
    let mut before = at(&db, "2026-05-01T00:00:00Z");
    before.ok(&["package", "apply", "--in", file.to_str().unwrap()]);
    before.ok(&["package", "bind", "samples", "*"]);
    let target = remember(
        &before,
        "Synthetic target",
        &["--scope", "target", "--type", "sample_note"],
    );
    let private_target = remember(
        &before,
        "Private target",
        &["--scope", "private-target", "--type", "sample_note"],
    );
    let source = remember(&before, "Synthetic source", &["--scope", "source"]);
    let temporary = remember(
        &before,
        "Temporary origin",
        &["--scope", "source", "--ttl", "30d"],
    );
    before.ok(&[
        "link",
        "add",
        &temporary,
        &target,
        "--relation",
        "elaborates",
    ]);
    let future = remember(&before, "Origin of inactive link", &["--scope", "source"]);
    before.ok(&[
        "link",
        "add",
        &future,
        &target,
        "--relation",
        "elaborates",
        "--since",
        "2026-05-05T00:00:00Z",
    ]);
    let normal = remember(&before, "Public lasting record", &["--scope", "public"]);
    before.ok(&["link", "add", &source, &target, "--relation", "elaborates"]);
    let cyclic = remember(
        &before,
        "Synthetic cycle",
        &["--scope", "target", "--type", "sample_note"],
    );
    for (from, to) in [(&cyclic, &target), (&target, &cyclic)] {
        before.ok(&["link", "add", from, to, "--relation", "elaborates"]);
    }
    before.ok(&[
        "link",
        "add",
        &normal,
        &target,
        "--relation",
        "elaborates",
        "--since",
        "2026-05-03T23:30:00-01:00",
    ]);
    before.ok(&[
        "link",
        "add",
        &normal,
        &private_target,
        "--relation",
        "elaborates",
    ]);
    before.ok(&[
        "maintenance",
        "describe-scope",
        "source",
        "--privacy",
        "confidential",
    ]);
    before.ok(&[
        "maintenance",
        "describe-scope",
        "private-target",
        "--privacy",
        "private",
    ]);
    assert!(before.stop().success());
    let mut blocked = at(&db, "2026-05-04T00:00:00Z");
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let resolved = blocked.ok(&["get", "--include-forgotten", &private_target]);
        if resolved["memories"][0]["state"] == "forgotten" {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "normal origin did not count for a private target"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    let got = blocked.ok(&["--no-touch", "get", &target]);
    assert_eq!(got["memories"][0]["forget_wait"], "link");
    assert!(got["memories"][0].get("forget_wait_detail").is_none());
    assert!(!got.to_string().contains(&source));
    let elevated = blocked.ok(&["--no-touch", "--privacy", "confidential", "get", &target]);
    assert_eq!(elevated["memories"][0]["forget_wait"], "link");
    assert_eq!(elevated["memories"][0]["forget_wait_detail"], "privacy");
    let below = blocked.ok(&["--no-touch", "--privacy", "private", "get", &target]);
    assert_eq!(below, got);
    let named = blocked.ok(&["--scope", "target", "query", "--state", "expired"]);
    assert!(
        named["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row.get("forget_wait_detail").is_none())
    );
    let permitted = blocked.ok(&[
        "--privacy",
        "confidential",
        "query",
        "--scope",
        "target",
        "--state",
        "expired",
    ]);
    for row in permitted["items"].as_array().unwrap() {
        if row["id"] == target {
            assert_eq!(row["forget_wait_detail"], "privacy");
        } else {
            assert!(row.get("forget_wait_detail").is_none());
        }
    }
    let text = "Waiting for a lasting link: an existing link is more private than this record.";
    for args in [
        vec!["get", &target],
        vec!["query", "--scope", "target", "--state", "expired"],
    ] {
        let output = blocked.run(&[&["--text", "--privacy", "confidential"][..], &args].concat());
        assert!(output.status.success());
        assert!(String::from_utf8_lossy(&output.stdout).contains(text));
    }
    let expired = blocked.ok(&["query", "--scope", "target", "--state", "expired"]);
    assert_eq!(expired["items"].as_array().unwrap().len(), 2);
    assert!(
        expired["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["forget_wait"] == "link")
    );
    let visible = blocked.ok(&["events"]);
    assert!(!visible.to_string().contains(&private_target));
    let cleanup = blocked.ok(&["events", "--kind", "memory.forgotten"]);
    let stats = blocked.ok(&["stats"]);
    let updated = std::fs::read_to_string(&file)
        .unwrap()
        .replace("forget]\nafter = '1d'", "forget]\nafter = '2d'");
    std::fs::write(&file, updated).unwrap();
    let preview = || {
        blocked.ok(&[
            "package",
            "apply",
            "--in",
            file.to_str().unwrap(),
            "--dry-run",
        ])
    };
    let with_link = preview();
    blocked.ok(&[
        "link",
        "remove",
        &source,
        &target,
        "--relation",
        "elaborates",
    ]);
    assert_eq!(
        blocked.ok(&["query", "--scope", "target", "--state", "expired"]),
        expired
    );
    assert_eq!(blocked.ok(&["stats"]), stats);
    assert_eq!(preview(), with_link);
    assert_eq!(blocked.ok(&["--no-touch", "get", &target]), got);
    let without = blocked.ok(&["--no-touch", "--privacy", "confidential", "get", &target]);
    assert!(without["memories"][0].get("forget_wait_detail").is_none());
    let without = blocked.ok(&["events", "--kind", "memory.forgotten"]);
    for key in ["events", "warnings"] {
        assert_eq!(without[key], cleanup[key]);
    }
    blocked.ok(&["link", "add", &source, &target, "--relation", "elaborates"]);
    blocked.ok(&[
        "maintenance",
        "describe-scope",
        "source",
        "--privacy",
        "normal",
    ]);
    assert!(blocked.stop().success());
    let eligible = at(&db, "2026-05-04T00:00:00Z");
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let resolved = eligible.ok(&["get", "--include-forgotten", &target]);
        if resolved["memories"][0]["state"] == "forgotten" {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "lowering privacy should let the existing link count"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[cfg(feature = "test-hooks")]
#[tokio::test]
async fn privacy_wait_checks_both_scopes_on_cli_and_mcp() {
    use crate::mcp_client as mcp;

    let home = TestHome::new();
    let db = home.path().join("memi.db");
    let file = home.path().join("samples.toml");
    let definition = "name = 'samples'\ndescription = 'Synthetic'\n[types.sample_note]\nkind = 'note'\ndescription = 'Sample'\nbehavior = 'record'\n[types.sample_note.forget]\nafter = '1d'\nonly_if_linked = true\n";
    std::fs::write(&file, definition).unwrap();
    let mut before = at(&db, "2026-05-01T00:00:00Z");
    before.ok(&["package", "apply", "--in", file.to_str().unwrap()]);
    before.ok(&["package", "bind", "samples", "*"]);
    let target = remember(
        &before,
        "Target",
        &["--scope", "target", "--type", "sample_note", "--ttl", "1d"],
    );
    let source = remember(&before, "Lasting origin", &["--scope", "origin"]);
    remember(&before, "Link scope fixture", &["--scope", "links"]);
    before.ok(&["link", "add", &source, &target, "--relation", "elaborates"]);
    for (scope, privacy) in [("origin", "private"), ("links", "confidential")] {
        before.ok(&["maintenance", "describe-scope", scope, "--privacy", privacy]);
    }
    let pinned = remember(
        &before,
        "Pinned",
        &["--type", "sample_note", "--ttl", "1d", "--pin"],
    );
    let delay = remember(&before, "Delay", &["--type", "sample_note", "--ttl", "60h"]);
    let managed = remember(
        &before,
        "Externally managed",
        &[
            "--type",
            "sample_note",
            "--ttl",
            "1d",
            "--authority",
            "external",
            "--authority-locator",
            "issue://fixture/2",
            "--references",
            r#"[{"locator":"issue://fixture/2"}]"#,
        ],
    );
    for id in [&pinned, &delay, &managed] {
        before.ok(&["link", "add", &source, id, "--relation", "elaborates"]);
    }
    assert!(before.stop().success());
    let seed = rusqlite::Connection::open(&db).unwrap();
    // Exercise different origin and link scopes as in a portable-store fixture.
    assert_eq!(seed.execute("UPDATE relations SET scope_id=(SELECT id FROM scopes WHERE name='links') WHERE from_id=?1 AND to_id=?2", [&source,&target]).unwrap(), 1);
    drop(seed);
    let start = |scopes: &[&str]| {
        let mut args = vec!["--db", db.to_str().unwrap(), "--mcp"];
        for scope in scopes {
            args.extend(["--allow-scope", scope]);
        }
        TestServer::start(
            TestHome::new(),
            &args,
            &[("MEMI_TEST_NOW", "2026-05-04T00:00:00Z")],
        )
    };
    let mut admin = start(&[]);
    let show =
        |server: &TestServer, level| server.ok(&["--no-touch", "--privacy", level, "get", &target]);
    assert_eq!(
        show(&admin, "confidential")["memories"][0]["forget_wait_detail"],
        "privacy"
    );
    assert!(
        show(&admin, "private")["memories"][0]
            .get("forget_wait_detail")
            .is_none()
    );
    for (id, wait) in [
        (&pinned, "pinned"),
        (&delay, "delay"),
        (&managed, "managed"),
    ] {
        let row = admin.ok(&["--privacy", "confidential", "get", id]);
        assert_eq!(row["memories"][0]["forget_wait"], wait, "{row}");
        assert!(row["memories"][0].get("forget_wait_detail").is_none());
    }
    let client = mcp::connect(&admin.home, "/mcp").await;
    for (tool, args, array) in [
        ("memory_get", json!({"ids":[target]}), "memories"),
        (
            "memory_query",
            json!({"scopes":["target"],"state":"expired"}),
            "items",
        ),
    ] {
        for level in ["normal", "confidential"] {
            let mut args = args.clone();
            args["privacy"] = json!(level);
            let result = mcp::call(&client, tool, args).await;
            let content = result.structured_content.unwrap();
            assert_eq!(content[array][0]["forget_wait"], "link", "{content}");
            assert_eq!(
                content[array][0].get("forget_wait_detail").is_some(),
                level == "confidential"
            );
            assert_eq!(
                serde_json::to_string(&result.content)
                    .unwrap()
                    .contains("an existing link is more private than this record."),
                level == "confidential"
            );
        }
    }
    mcp::cancel(client).await;
    assert!(admin.stop().success());
    for allowed in [["target", "origin"], ["target", "links"]] {
        let server = start(&allowed);
        assert!(
            show(&server, "confidential")["memories"][0]
                .get("forget_wait_detail")
                .is_none()
        );
        let query = server.ok(&[
            "--privacy",
            "confidential",
            "query",
            "--scope",
            "target",
            "--state",
            "expired",
        ]);
        assert!(query["items"][0].get("forget_wait_detail").is_none());
    }
}

#[cfg(feature = "test-hooks")]
#[test]
fn catchup_batches_do_not_starve_a_later_scope() {
    use std::time::{Duration, Instant};

    let home = TestHome::new();
    let db = home.path().join("memi.db");
    let mut setup = at(&db, "2026-05-01T00:00:00Z");
    let pkg = home.path().join("sample.toml");
    std::fs::write(&pkg, "name = 'samples'\ndescription = 'Synthetic'\n[types.sample_note]\nkind = 'note'\ndescription = 'Sample'\nbehavior = 'record'\n").unwrap();
    setup.ok(&["package", "apply", "--in", pkg.to_str().unwrap()]);
    setup.ok(&["package", "bind", "samples", "*"]);
    for scope in ["first", "later"] {
        remember(&setup, "Scope initializer", &["--scope", scope]);
    }
    assert!(setup.stop().success());
    let db_seed = rusqlite::Connection::open(&db).unwrap();
    db_seed.execute_batch("WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<10000)
        INSERT INTO memories(public_id,scope_id,kind,summary,text,text_hash,source,created_at,updated_at,expires_at,type)
        SELECT printf('01940000-0000-7000-8000-%012d',i),
               (SELECT id FROM scopes WHERE name=CASE WHEN i<=9900 THEN 'first' ELSE 'later' END),
               'note','Synthetic','Synthetic','fixture','test','2026-05-01T00:00:00.000000Z','2026-05-01T00:00:00.000000Z','2026-05-02T00:00:00.000000Z','sample_note' FROM n;
        INSERT INTO memory_cleanup(memory_id,started_at,due_at,requires_link)
        SELECT m.id,'2026-05-01T00:00:00.000000Z','2026-05-03T00:00:00.000000Z',s.name='first' AND m.id<9652
        FROM memories m JOIN scopes s ON s.id=m.scope_id WHERE m.type='sample_note';").unwrap();
    drop(db_seed);
    let readonly = TestServer::start(
        TestHome::new(),
        &["--read-only", "--db", db.to_str().unwrap()],
        &[("MEMI_TEST_NOW", "2026-05-04T00:00:00Z")],
    );
    assert_eq!(readonly.ok(&["stats"])["states"]["forgotten"], 0);
    drop(readonly);
    let server = at(&db, "2026-05-04T00:00:00Z");
    let deadline = Instant::now() + Duration::from_secs(8);
    let concurrent = server.ok(&["write", "Unrelated synthetic write"]);
    assert_eq!(concurrent["created"], true);
    loop {
        let stats = server.ok(&["stats"]);
        if stats["states"]["forgotten"] == 351 {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "cleanup did not catch up: {stats}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    let events = server.ok(&["events", "--kind", "memory.forgotten"]);
    let events = events["events"].as_array().unwrap();
    assert!(events.iter().any(|e| e["scope"] == "later"));
    assert_eq!(
        events
            .iter()
            .flat_map(|e| e["ids"].as_array().unwrap())
            .filter_map(|id| id.as_str())
            .collect::<std::collections::BTreeSet<_>>()
            .len(),
        351
    );
    assert!(
        events
            .iter()
            .all(|e| e["ids"].as_array().unwrap().len() <= 100)
    );
}

#[test]
fn expired_memories_can_be_cleaned_up() {
    let server = TestServer::new();
    let a = remember(&server, "first", &["--expires-at", "2020-01-01T00:00:00Z"]);
    let b = remember(&server, "second", &["--expires-at", "2020-01-01T00:00:00Z"]);
    assert_eq!(server.ok(&["query"])["items"], json!([]));
    assert_eq!(
        server.ok(&["query", "--state", "expired"])["items"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    server.ok(&["maintenance", "forget", &a, &b]);
    assert_eq!(
        server.ok(&["maintenance", "purge", &a, &b, "--yes"])["ids"],
        json!([a, b])
    );
    assert_eq!(server.ok(&["stats"])["total"], 0);
}

#[test]
fn entity_of_a_purged_memory_is_gone() {
    let server = TestServer::new();
    let id = remember(&server, "a note", &["--entity", "person:zebracanary"]);
    remember(&server, "another note", &["--entity", "person:alex"]);
    assert_eq!(
        server.ok(&["entity", "show", "person:zebracanary"])["memories"],
        1
    );
    server.ok(&["maintenance", "forget", &id]);
    server.ok(&["maintenance", "purge", &id, "--yes", "--vacuum"]);
    fault(
        &server.run(&["entity", "show", "person:zebracanary"]),
        3,
        "not_found",
    );
    assert_eq!(
        server.ok(&["entity", "list", "--match", "zebracanary"])["entities"],
        json!([])
    );
    let needle = b"zebracanary";
    for name in ["memi.db", "memi.db-wal"] {
        let data = match std::fs::read(server.home.path().join(name)) {
            Ok(data) => data,
            Err(e) if name.ends_with("-wal") && e.kind() == std::io::ErrorKind::NotFound => {
                continue;
            }
            Err(e) => panic!("read {name}: {e}"),
        };
        assert!(
            !data.windows(needle.len()).any(|s| s == needle),
            "{name} holds the purged key"
        );
    }
}

/// A package whose `asset` is a current record with the default conflict policy.
fn inventory(server: &TestServer) {
    let file = server.home.path().join("inventory.json");
    std::fs::write(
        &file,
        json!({"name":"inventory","description":"Assets","types":{"asset":{
            "description":"One asset per tag","kind":"fact","behavior":"current","identity":["tag"],
            "fields":{"tag":{"type":"string","required":true},"note":{"type":"string"}}}}})
        .to_string(),
    )
    .unwrap();
    server.ok(&["package", "apply", "--in", file.to_str().unwrap()]);
    server.ok(&["package", "bind", "inventory", "*"]);
}

fn asset(server: &TestServer, tag: &str) -> String {
    server.ok(&[
        "write",
        "--type",
        "asset",
        "--fields",
        &json!({"tag": tag}).to_string(),
    ])["memory"]["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[cfg(feature = "test-hooks")]
#[test]
fn a_clock_correction_does_not_revive_a_displaced_owner() {
    let home = TestHome::new();
    let db = home.path().join("memi.db");
    let mut before = at(&db, "2026-05-01T00:00:00Z");
    inventory(&before);
    let first = asset(&before, "demo");
    before.ok(&["write", "--id", &first, "--ttl", "1d"]);
    let ordinary = remember(
        &before,
        "Clock control",
        &["--scope", "control", "--ttl", "1d"],
    );
    before.ok(&[
        "maintenance",
        "describe-scope",
        "control",
        "--privacy",
        "private",
    ]);
    assert!(before.stop().success());
    let mut fast = at(&db, "2026-05-03T00:00:00Z");
    let owner = asset(&fast, "demo");
    assert_eq!(
        fast.ok(&["graph", &ordinary])["nodes"][0]["state"],
        "expired"
    );
    assert!(fast.stop().success());
    let corrected = at(&db, "2026-05-01T02:00:00Z");
    let active = corrected.ok(&["query", "--type", "asset"]);
    assert_eq!(active["items"].as_array().unwrap().len(), 1);
    assert_eq!(active["items"][0]["id"], owner);
    let recall = corrected.ok(&["recall", "demo", "--mode", "keyword"]);
    assert!(!recall["results"].to_string().contains(&first));
    assert!(recall["results"].to_string().contains(&owner));
    let scopes = corrected.ok(&["catalog", "--scopes"]);
    let global = scopes["scopes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|scope| scope["scope"] == "global")
        .unwrap();
    assert_eq!(global["live"], 1, "{scopes}");
    let stats = corrected.ok(&["stats"]);
    assert_eq!(stats["states"]["live"], 1);
    assert_eq!(stats["states"]["expired"], 1);
    assert_eq!(stats["unconsolidated"], 1);
    assert_eq!(
        corrected.ok(&["get", &first])["memories"][0]["state"],
        "expired"
    );
    let conflict = fault(
        &corrected.run(&["write", "--id", &first, "--expires-at", "none"]),
        3,
        "conflict",
    );
    assert_eq!(conflict["details"]["id"], owner);
    let graph = corrected.ok(&["graph", &first]);
    assert_eq!(graph["nodes"][0]["state"], "expired", "{graph}");
    corrected.ok(&["link", "add", &owner, &first, "--relation", "elaborates"]);
    let graph = corrected.ok(&["graph", &owner]);
    let predecessor = graph["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == first)
        .unwrap();
    assert_eq!(predecessor["state"], "expired", "{graph}");
    let query = corrected.ok(&["query", "--type", "asset"]);
    let neighbour = &query["items"][0]["neighbours"]["first"][0]["node"];
    assert_eq!(neighbour["id"], first, "{query}");
    assert_eq!(neighbour["state"], "expired", "{query}");
    assert_eq!(
        corrected.ok(&["graph", &ordinary])["nodes"][0]["state"],
        "live"
    );
}

#[test]
fn reactivation_cannot_claim_a_taken_key() {
    let server = TestServer::new();
    inventory(&server);
    let first = asset(&server, "t1");
    server.ok(&["maintenance", "forget", &first]);
    let second = asset(&server, "t1");
    // Restoring a forgotten owner and reactivating an invalidated one both need the key.
    let error = fault(
        &server.run(&["maintenance", "restore", &first]),
        3,
        "conflict",
    );
    assert_eq!(error["details"]["id"], second, "{error}");
    let still = server.ok(&["get", &first, "--include-forgotten"]);
    assert_eq!(still["memories"][0]["state"], "forgotten");
    server.ok(&["maintenance", "invalidate", &second]);
    server.ok(&["maintenance", "restore", &first]);
    let error = fault(
        &server.run(&["maintenance", "restore", &second]),
        3,
        "conflict",
    );
    assert_eq!(error["details"]["id"], first, "{error}");
    // Neither record was merged or edited by the refusals.
    assert_eq!(server.ok(&["get", &first])["memories"][0]["version"], 1);
}

#[test]
fn an_explicit_same_key_replacement_transfers_ownership() {
    let server = TestServer::new();
    inventory(&server);
    let old = server.ok(&[
        "write",
        "--type",
        "asset",
        "--fields",
        r#"{"tag":"t1"}"#,
        "--topic",
        "racks",
    ])["memory"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    // A plain create is refused, but superseding the owner hands the key over atomically.
    fault(
        &server.run(&["write", "--type", "asset", "--fields", r#"{"tag":"t1"}"#]),
        3,
        "conflict",
    );
    let replaced = server.ok(&[
        "write",
        "--supersede",
        &old,
        "Replaced asset",
        "--type",
        "asset",
        "--fields",
        r#"{"tag":"t1","note":"new"}"#,
    ]);
    let new = replaced["memory"]["id"].as_str().unwrap();
    assert_eq!(replaced["memory"]["type"], "asset");
    assert_eq!(replaced["previous"]["state"], "superseded");
    assert_eq!(replaced["memory"]["fields"]["note"], "new");
    // As on an untyped supersede, fields the call does not set are inherited.
    assert_eq!(replaced["memory"]["topics"], json!(["racks"]));
    // A replacement for a key held by someone else changes nothing.
    let other = asset(&server, "t2");
    let error = fault(
        &server.run(&[
            "write",
            "--supersede",
            &other,
            "Steal",
            "--type",
            "asset",
            "--fields",
            r#"{"tag":"t1"}"#,
        ]),
        3,
        "conflict",
    );
    assert_eq!(error["details"]["id"], new, "{error}");
    assert_eq!(server.ok(&["get", &other])["memories"][0]["state"], "live");
}
