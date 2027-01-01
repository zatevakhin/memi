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
