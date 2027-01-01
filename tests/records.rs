mod support;

use std::{io::Write, process::Stdio};

use support::server::{TestHome, TestServer, fault, ok};

#[path = "support/fake_embedder.rs"]
mod fake_embedder;

#[test]
fn provenance_edits_keep_history_and_corrections_start_fresh() {
    let home = TestHome::new();
    let fake = fake_embedder::FakeEmbedder::start();
    home.embedding_config(&fake.url, "");
    let server = TestServer::start(home, &[], &[]);
    let observed = "2025-01-02T03:04:05.123456+01:00";
    let result = server.ok(&[
        "write",
        "--source",
        " user interview ",
        "--recorded-by",
        "agent:a",
        "--origin",
        "user",
        "--observed-at",
        observed,
        "--references",
        r#"[{"locator":"archive://ports"}]"#,
        "The service uses port 9000",
    ]);
    let id = result["memory"]["id"].as_str().unwrap();
    let embedded = server.wait_embedding(id, "embedded");
    let updated = server.ok(&[
        "write",
        "--id",
        id,
        "--recorded-by",
        "agent:b",
        "--expected-version",
        "1",
    ]);
    let memory = &updated["memory"];
    assert_eq!(memory["recorded_by"], "agent:b");
    assert_eq!(memory["origin"], "user");
    assert_eq!(memory["observed_at"], observed);
    assert_eq!(memory["references"][0]["locator"], "archive://ports");
    assert_eq!(memory["embedding"], embedded);
    assert_eq!(memory["version"], 2);
    let history = server.ok(&["history", id]);
    let prior = &history["versions"][0]["snapshot"];
    assert_eq!(prior["recorded_by"], "agent:a");
    assert_eq!(prior["observed_at"], observed);
    let replacement = server.ok(&[
        "write",
        "--supersede",
        id,
        "--change-reason",
        "correction",
        "The service uses port 9001",
    ]);
    let new = &replacement["memory"];
    assert_eq!(new["change_reason"], "correction");
    assert_eq!(new["source"], " user interview ");
    assert!(new.get("references").is_none());
    for key in ["recorded_by", "origin", "observed_at"] {
        assert!(new[key].is_null());
    }
    let new_id = new["id"].as_str().unwrap();
    let get = server.ok(&["get", "--no-touch", id, new_id]);
    assert_eq!(get["memories"][0]["state"], "superseded");
    assert_eq!(get["memories"][0]["recorded_by"], "agent:b");
    assert_eq!(
        get["memories"][0]["references"][0]["locator"],
        "archive://ports"
    );
    assert_eq!(get["memories"][1]["links"]["outgoing"][0]["to"], id);
    let text = server.run(&["get", "--text", "--no-touch", new_id]);
    assert!(text.status.success());
    assert!(String::from_utf8_lossy(&text.stdout).contains("change_reason: correction"));

    let insight = server.ok(&[
        "maintenance",
        "consolidate",
        "--source",
        new_id,
        "--summary",
        "Service configuration",
        "--insight",
        "Current port is 9001",
        "--recorded-by",
        "agent:c",
        "--origin",
        "inferred",
        "--observed-at",
        observed,
        "--references",
        r#"[{"locator":"archive://deployment"}]"#,
    ]);
    assert_eq!(
        insight["memory"]["references"][0]["locator"],
        "archive://deployment"
    );
    assert_eq!(insight["memory"]["recorded_by"], "agent:c");
    assert_eq!(insight["memory"]["origin"], "inferred");
    assert_eq!(insight["memory"]["observed_at"], observed);
}

#[test]
fn references_are_scope_local_and_match_exactly() {
    let home = TestHome::new();
    let mut server = TestServer::start(home.clone(), &[], &[]);
    let add = |scope: &str, description: &str| {
        let attachment =
            serde_json::json!([{"locator":"notes/manual.md","description": description}]);
        server.ok(&[
            "write",
            "--scope",
            scope,
            "--references",
            &attachment.to_string(),
            description,
        ])["memory"]["id"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let first = add("a", "First manual");
    let second = add("a", "Second manual");
    let other = add("b", "Hidden manual");
    let list = |scope: &str, locator: &str| {
        server.ok(&[
            "query",
            "--scope",
            scope,
            "--reference",
            locator,
            "--order",
            "oldest",
        ])
    };
    assert!(
        list("a", "Notes/manual.md")["items"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    let rows = list("a", "notes/manual.md");
    assert_eq!(rows["items"].as_array().unwrap().len(), 2);
    for (n, id, description) in [(0, &first, "First manual"), (1, &second, "Second manual")] {
        assert_eq!(rows["items"][n]["id"], *id);
        assert_eq!(
            rows["items"][n]["references"][0]["description"],
            description
        );
    }
    let page = server.ok(&[
        "query",
        "--scope",
        "a",
        "--reference",
        "notes/manual.md",
        "--order",
        "oldest",
        "--limit",
        "1",
    ]);
    let cursor = page["next_cursor"].as_str().unwrap();
    let next = server.ok(&[
        "query",
        "--scope",
        "a",
        "--reference",
        "notes/manual.md",
        "--order",
        "oldest",
        "--limit",
        "1",
        "--cursor",
        cursor,
    ]);
    assert_eq!(next["items"][0]["id"], second);
    server.ok(&["maintenance", "forget", &first]);
    server.ok(&["maintenance", "purge", "--yes", &first]);
    assert_eq!(list("a", "notes/manual.md")["items"][0]["id"], second);
    assert_eq!(list("b", "notes/manual.md")["items"][0]["id"], other);
    assert!(server.stop().success());
    let restricted = TestServer::start(home, &["--allow-scope", "a"], &[]);
    let rows = restricted.ok(&["query", "--scope", "*", "--reference", "notes/manual.md"]);
    assert_eq!(rows["items"].as_array().unwrap().len(), 1);
    assert_eq!(rows["items"][0]["id"], second);
}

#[test]
fn invalid_provenance_does_not_change_records_versions_or_events() {
    let server = TestServer::new();
    let result = server.ok(&["write", "The workshop has a pump"]);
    let id = result["memory"]["id"].as_str().unwrap();
    let before = server.ok(&["events", "--since", "0"]);
    let original = server.ok(&["get", "--no-touch", id]);
    for args in [
        &["write", "--id", id, "--origin", "third_party"][..],
        &["write", "--id", id, "--observed-at", "yesterday"],
        &["write", "--id", id, "--recorded-by", ""],
        &[
            "write",
            "--supersede",
            id,
            "--change-reason",
            "unknown",
            "Replacement",
        ],
    ] {
        fault(&server.run(args), 1, "invalid_argument");
    }
    assert_eq!(server.ok(&["get", "--no-touch", id]), original);
    assert_eq!(
        server.ok(&["history", id])["versions"],
        serde_json::json!([])
    );
    assert_eq!(server.ok(&["events", "--since", "0"]), before);
}

#[test]
fn text_change_requires_re_embedding_and_refreshes_automatic_summary() {
    let home = TestHome::new();
    let fake = fake_embedder::FakeEmbedder::start();
    home.embedding_config(&fake.url, "");
    let server = TestServer::start(home, &[], &[]);
    let original_text = "Check sensor calibration manually.";
    let original = server.ok(&["write", original_text]);
    let id = original["memory"]["id"].as_str().unwrap();
    server.wait_embedding(id, "embedded");

    let summary_prefix = "Sensor \u{00e5}: ".repeat(20);
    let replacement_text = format!("{summary_prefix}Switch to automatic checks.");
    let expected_summary = format!("{summary_prefix}\u{2026}");
    let result = server.ok(&["write", "--id", id, &replacement_text]);
    assert_eq!(result["memory"]["embedding"]["state"], "pending");
    assert_eq!(result["memory"]["version"], 2);
    assert_eq!(result["memory"]["text"], replacement_text);
    assert_eq!(result["memory"]["summary"], expected_summary);
    server.wait_embedding(id, "embedded");
    assert_eq!(
        fake.requests().last().unwrap().input,
        [format!("title: none | text: {replacement_text}")]
    );
    let current = server.ok(&["get", "--no-touch", id]);
    assert_eq!(current["memories"][0]["summary"], expected_summary);

    let history = server.ok(&["history", id]);
    assert_eq!(history["versions"][0]["version"], 1);
    assert_eq!(history["versions"][0]["snapshot"]["text"], original_text);
    assert_eq!(history["versions"][0]["snapshot"]["summary"], original_text);
}

#[test]
fn text_change_keeps_authored_summary() {
    let home = TestHome::new();
    let fake = fake_embedder::FakeEmbedder::start();
    home.embedding_config(&fake.url, "");
    let server = TestServer::start(home, &[], &[]);
    let title = "Pump inspection schedule";
    // An authored title stays authored even when it matches the original body.
    let original = server.ok(&["write", "--summary", title, title]);
    let id = original["memory"]["id"].as_str().unwrap();
    server.wait_embedding(id, "embedded");

    let replacement_text = "Inspect the backup pump every week.";
    let result = server.ok(&["write", "--id", id, replacement_text]);
    assert_eq!(result["memory"]["summary"], title);
    server.wait_embedding(id, "embedded");
    assert_eq!(
        fake.requests().last().unwrap().input,
        [format!("title: {title} | text: {replacement_text}")]
    );
}

#[test]
fn importance_change_keeps_the_embedding() {
    let home = TestHome::new();
    let fake = fake_embedder::FakeEmbedder::start();
    home.embedding_config(&fake.url, "");
    let server = TestServer::start(home, &[], &[]);
    let result = server.ok(&["write", "keep vector"]);
    let id = result["memory"]["id"].as_str().unwrap();
    let embedded = server.wait_embedding(id, "embedded");
    let result = server.ok(&["write", "--id", id, "--importance", "0.9"]);
    assert_eq!(result["memory"]["embedding"], embedded);
}

#[test]
fn default_scope_is_used_when_none_is_given() {
    let server = TestServer::new();
    server.ok(&["write", "--scope", "project:demo", "Uses tokio"]);
    assert_eq!(
        server.ok(&["write", "Prefers dark mode"])["memory"]["scope"],
        "global"
    );
}

#[test]
fn environment_selects_the_default_scope() {
    let server = TestServer::new();
    let result = server
        .home
        .command(&["write", "Uses tokio"])
        .env("MEMI_SCOPE", "project:demo")
        .output()
        .unwrap();
    assert_eq!(ok(&result)["memory"]["scope"], "project:demo");
}

#[test]
fn invalid_scope_is_rejected() {
    let server = TestServer::new();
    for scope in ["".to_owned(), "scope\nname".to_owned(), "é".repeat(257)] {
        fault(
            &server.run(&["write", "--scope", &scope, "x"]),
            1,
            "invalid_argument",
        );
    }
    assert_eq!(server.ok(&["stats"])["total"], 0);
}

#[test]
fn scopes_are_opaque() {
    let server = TestServer::new();
    for scope in ["./app", "@here", " A "] {
        assert_eq!(
            server.ok(&["write", "--scope", scope, "x"])["memory"]["scope"],
            scope
        );
    }
}

#[test]
fn minimal_remember() {
    let server = TestServer::new();
    let text = "The staging database is Postgres 16";
    let result = server.ok(&["write", text]);
    assert_eq!(result["created"], true);
    assert_eq!(result["memory"]["kind"], "note");
    assert_eq!(result["memory"]["importance"], 0.5);
    assert_eq!(result["memory"]["summary"], text);
    assert_eq!(result["memory"]["source"], "cli");
}

#[test]
fn long_text_gets_a_truncated_summary() {
    let server = TestServer::new();
    let result = server.ok(&["write", &"å".repeat(500)]);
    assert_eq!(
        result["memory"]["summary"],
        format!("{}\u{2026}", "å".repeat(200))
    );
}

#[test]
fn text_from_standard_input() {
    let server = TestServer::new();
    let mut child = server
        .home
        .command(&["write", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"one\ntwo\n")
        .unwrap();
    let result = ok(&child.wait_with_output().unwrap());
    assert_eq!(result["memory"]["text"], "one\ntwo");
}

#[test]
fn importance_out_of_range() {
    let server = TestServer::new();
    fault(
        &server.run(&["write", "--importance", "1.5", "x"]),
        1,
        "invalid_argument",
    );
    assert_eq!(server.ok(&["stats"])["total"], 0);
}

#[test]
fn insight_kind_is_reserved() {
    let server = TestServer::new();
    let error = fault(
        &server.run(&["write", "--kind", "insight", "x"]),
        1,
        "invalid_argument",
    );
    assert!(error["message"].as_str().unwrap().contains("kind"));
}

#[test]
fn named_level_is_normalized() {
    let server = TestServer::new();
    let result = server.ok(&["write", "--importance", "High", "Never force-push main"]);
    assert_eq!(result["memory"]["importance"], 0.8);
}

#[test]
fn repeated_key_returns_the_existing_memory() {
    let server = TestServer::new();
    let args = ["write", "--key", "standup:2026-12-04", "Shipped search"];
    let first = server.ok(&args);
    let repeated = server.ok(&args);
    assert_eq!(repeated["created"], false);
    assert_eq!(repeated["memory"]["id"], first["memory"]["id"]);
    assert_eq!(repeated["content_matches"], true);
    assert_eq!(server.ok(&["stats"])["total"], 1);
}

#[test]
fn same_key_in_another_scope_is_independent() {
    let server = TestServer::new();
    let a = server.ok(&["write", "--scope", "a", "--key", "shared", "x"]);
    let b = server.ok(&["write", "--scope", "b", "--key", "shared", "x"]);
    assert_eq!(a["memory"]["scope"], "a");
    assert_eq!(b["memory"]["scope"], "b");
    assert_ne!(a["memory"]["id"], b["memory"]["id"]);
}

#[test]
fn duplicate_text_is_folded() {
    let server = TestServer::new();
    let a = server.ok(&["write", "Uses pnpm"]);
    let b = server.ok(&["write", "\tUses pnpm\n"]);
    assert_eq!(b["created"], false);
    assert_eq!(b["reason"], "exact_duplicate");
    assert_eq!(b["memory"]["id"], a["memory"]["id"]);
    assert_eq!(b["differences"], serde_json::json!({}));
}

#[test]
fn duplicates_can_be_forced() {
    let server = TestServer::new();
    let a = server.ok(&["write", "Uses pnpm"]);
    let b = server.ok(&["write", "--allow-duplicate", "Uses pnpm"]);
    assert_eq!(b["created"], true);
    assert_ne!(b["memory"]["id"], a["memory"]["id"]);
}

#[test]
fn ignored_fields_are_reported() {
    let server = TestServer::new();
    let a = server.ok(&["write", "--importance", "0.5", "Uses pnpm"]);
    let b = server.ok(&[
        "write",
        "--importance",
        "high",
        "--topic",
        "tooling",
        "Uses pnpm",
    ]);
    assert_eq!(b["created"], false);
    assert_eq!(
        b["differences"]["importance"],
        serde_json::json!({"stored":0.5,"requested":0.8})
    );
    assert_eq!(
        b["differences"]["topics"],
        serde_json::json!({"stored":[],"requested":["tooling"]})
    );
    assert_eq!(b["memory"], a["memory"]);
}

#[test]
fn fields_are_present_on_a_fresh_memory() {
    let server = TestServer::new();
    let result = server.ok(&["write", "Deploys run on Fridays"]);
    let memory = &result["memory"];
    assert_eq!(memory["kind"], "note");
    assert_eq!(memory["state"], "live");
    assert_eq!(memory["version"], 1);
    assert_eq!(memory["pinned"], false);
    assert_eq!(memory["consolidated_at"], serde_json::Value::Null);
    assert!(chrono::DateTime::parse_from_rfc3339(memory["created_at"].as_str().unwrap()).is_ok());
    for key in ["access_count", "use_count", "recall_count"] {
        assert_eq!(memory["usage"][key], 0);
    }
}

const MISSING: &str = "00000000-0000-7000-8000-000000000000";

#[test]
fn remember_returns_a_public_id() {
    let server = TestServer::new();
    let result = server.ok(&["write", "x"]);
    let id = result["memory"]["id"].as_str().unwrap();
    assert_eq!(uuid::Uuid::parse_str(id).unwrap().get_version_num(), 7);
    assert_eq!(server.ok(&["get", id])["memories"][0]["id"], id);
    assert_public_id_only(&exported_memory(&server), id);
}

#[test]
fn batch_get_reports_missing_ids() {
    let server = TestServer::new();
    let remembered = server.ok(&["write", "x"]);
    let id = remembered["memory"]["id"].as_str().unwrap();
    let reply = server.ok(&["get", id, MISSING]);
    assert_eq!(reply["memories"].as_array().unwrap().len(), 1);
    assert_eq!(reply["memories"][0]["id"], id);
    assert_eq!(reply["missing"], serde_json::json!([MISSING]));
}

#[test]
fn single_unknown_id_is_an_error() {
    let server = TestServer::new();
    fault(&server.run(&["get", MISSING]), 3, "not_found");
}

#[test]
fn literal_text_narrows_the_ordered_list_before_paging() {
    let server = TestServer::new();
    let oldest = server.ok(&["write", "contains a_b% in text", "--summary", "no match"]);
    let newest = server.ok(&[
        "write",
        "different text",
        "--summary",
        "contains A_B% in summary",
    ]);
    server.ok(&["write", "wildcards must not match AxBz"]);
    server.ok(&["write", "different scope a_b%", "--scope", "elsewhere"]);
    let first = server.ok(&["query", "--text-contains", "a_b%", "--limit", "1"]);
    assert_eq!(first["items"][0]["id"], newest["memory"]["id"]);
    let cursor = first["next_cursor"].as_str().unwrap();
    let second = server.ok(&[
        "query",
        "--text-contains",
        "a_b%",
        "--limit",
        "1",
        "--cursor",
        cursor,
    ]);
    assert_eq!(second["items"][0]["id"], oldest["memory"]["id"]);
    assert!(second["next_cursor"].is_null());
}

#[test]
fn cursor_pages_through_results() {
    let server = TestServer::new();
    for i in 0..30 {
        server.ok(&["write", &format!("memory {i}")]);
    }
    let first = server.ok(&["query", "--limit", "20"]);
    let next = first["next_cursor"].as_str().unwrap();
    let second = server.ok(&["query", "--limit", "20", "--cursor", next]);
    assert_eq!(first["items"].as_array().unwrap().len(), 20);
    assert_eq!(second["items"].as_array().unwrap().len(), 10);
    assert!(second.get("next_cursor").is_none());
    let ids = first["items"]
        .as_array()
        .unwrap()
        .iter()
        .chain(second["items"].as_array().unwrap())
        .map(|m| m["id"].as_str().unwrap())
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(ids.len(), 30);
}

#[test]
fn privacy_invalidates_record_and_saved_view_cursors() {
    let server = TestServer::new();
    starter(&server, "commitments");
    for (scope, due) in [
        ("fixture:a", "2027-01-02"),
        ("fixture:a", "2027-01-03"),
        ("fixture:b", "2027-01-04"),
    ] {
        promise(&server, scope, "person:fixture", Some(due), "open");
    }
    let commands = [
        vec!["query", "--scope", "fixture:*", "--limit", "1"],
        vec![
            "query",
            "--scope",
            "fixture:*",
            "--view",
            "commitments.open-promises",
            "--limit",
            "1",
        ],
    ];
    for command in commands {
        let first = server.ok(&command);
        let cursor = first["next_cursor"].as_str().unwrap();
        let mut resume = command.clone();
        resume.extend(["--cursor", cursor]);
        let second = server.ok(&resume);
        assert_ne!(first["items"][0]["id"], second["items"][0]["id"]);
        let mut higher = resume.clone();
        higher.extend(["--privacy", "private"]);
        let error = fault(&server.run(&higher), 1, "invalid_argument");
        assert!(error["message"].as_str().unwrap().contains("restart"));
        server.ok(&[
            "maintenance",
            "describe-scope",
            "fixture:b",
            "--privacy",
            "private",
        ]);
        let error = fault(&server.run(&resume), 1, "invalid_argument");
        assert!(error["message"].as_str().unwrap().contains("restart"));
        let fresh = server.ok(&command);
        let mut resume = command;
        resume.extend(["--cursor", fresh["next_cursor"].as_str().unwrap()]);
        let tail = server.ok(&resume);
        assert_eq!(fresh["items"][0]["scope"], "fixture:a");
        assert_eq!(tail["items"][0]["scope"], "fixture:a");
        assert_ne!(fresh["items"][0]["id"], tail["items"][0]["id"]);
        assert!(tail["next_cursor"].is_null());
        server.ok(&[
            "maintenance",
            "describe-scope",
            "fixture:b",
            "--privacy",
            "normal",
        ]);
    }
}

#[test]
fn imported_submicrosecond_boundary() {
    let server = TestServer::new();
    let path = server.home.path().join("cursor.jsonl");
    let short = "2025-01-01T00:00:00.1234567Z";
    let long = "2025-01-01T00:00:00.123456789Z";
    let fixture = [long, long, short]
        .into_iter()
        .enumerate()
        .map(|(i, time)| {
            serde_json::json!({"type":"memory", "scope":"cursor", "text":format!("row {i}"),
            "id":format!("01940000-0000-7000-8000-{i:012x}"), "created_at":time})
            .to_string()
        })
        .collect::<Vec<_>>()
        .join("\n");
    let header = serde_json::json!({"type":"header", "format":"memi-export", "version":4,
        "schema":4, "exported_at":short});
    std::fs::write(&path, format!("{header}\n{fixture}")).unwrap();
    assert_eq!(
        server.ok(&["import", "--in", path.to_str().unwrap()])["imported"],
        3
    );

    for order in ["newest", "oldest", "last_used"] {
        let base = ["query", "--scope", "cursor", "--order", order];
        let unpaged = server.ok(&base);
        let expected = unpaged["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["id"].as_str().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(expected.len(), 3);
        assert_eq!(
            expected
                .iter()
                .collect::<std::collections::BTreeSet<_>>()
                .len(),
            3
        );
        let args = [&base[..], &["--limit", "1"]].concat();
        let mut page = server.ok(&args);
        for (i, id) in expected.iter().enumerate() {
            assert_eq!(page["items"].as_array().unwrap().len(), 1, "{order}");
            assert_eq!(&page["items"][0]["id"], id, "{order}");
            if i == 2 {
                assert!(page.get("next_cursor").is_none(), "{order}");
            } else {
                let cursor = page["next_cursor"].as_str().unwrap();
                page = server.ok(&[&args[..], &["--cursor", cursor]].concat());
            }
        }
    }
}

#[test]
fn inflected_filter_matches() {
    let server = TestServer::new();
    server.ok(&["write", "build", "--topic", "Configuration"]);
    server.ok(&["write", "coffee"]);
    let found = server.ok(&["query", "--topic", "configuring"]);
    assert_eq!(found["items"].as_array().unwrap().len(), 1);
    assert_eq!(
        found["items"][0]["topics"],
        serde_json::json!(["Configuration"])
    );
}

#[test]
fn kind_is_stored_and_filterable() {
    let server = TestServer::new();
    let chosen = server.ok(&["write", "prefers light mode", "--kind", "preference"]);
    server.ok(&["write", "ordinary note"]);
    let listed = server.ok(&["query", "--kind", "preference"]);
    assert_eq!(listed["items"].as_array().unwrap().len(), 1);
    assert_eq!(listed["items"][0]["id"], chosen["memory"]["id"]);
}

#[test]
fn stale_version_is_refused() {
    let server = TestServer::new();
    let original = server.ok(&["write", "original"]);
    let id = original["memory"]["id"].as_str().unwrap();
    let new = server.ok(&[
        "write",
        "--id",
        id,
        "--expected-version",
        "1",
        "--summary",
        "new",
    ]);
    assert_eq!(new["memory"]["version"], 2);
    fault(
        &server.run(&[
            "write",
            "--id",
            id,
            "--expected-version",
            "1",
            "--summary",
            "y",
        ]),
        3,
        "conflict",
    );
    let current = server.ok(&["get", id]);
    assert_eq!(current["memories"][0]["summary"], "new");
    assert_eq!(current["memories"][0]["version"], 2);
}

#[test]
fn history_shows_the_previous_text() {
    let server = TestServer::new();
    let original = server.ok(&["write", "A"]);
    let id = original["memory"]["id"].as_str().unwrap();
    let new = server.ok(&["write", "--id", id, "B"]);
    assert_eq!(new["memory"]["text"], "B");
    assert_eq!(new["memory"]["version"], 2);
    let history = server.ok(&["history", id]);
    assert_eq!(history["versions"][0]["version"], 1);
    assert_eq!(history["versions"][0]["snapshot"]["text"], "A");
    assert_eq!(
        history["versions"][0]["replaced_at"],
        new["memory"]["updated_at"]
    );
}

#[test]
fn pin_through_update() {
    let server = TestServer::new();
    let original = server.ok(&["write", "x"]);
    let id = original["memory"]["id"].as_str().unwrap();
    let new = server.ok(&["write", "--id", id, "--pin"]);
    assert_eq!(new["memory"]["version"], 2);
    assert_eq!(new["memory"]["pinned"], true);
    assert_eq!(new["memory"]["text"], original["memory"]["text"]);
}

#[test]
fn fact_is_corrected() {
    let server = TestServer::new();
    let old = server.ok(&[
        "write",
        "--scope",
        "facts",
        "--kind",
        "fact",
        "User lives in Berlin",
    ]);
    let old_id = old["memory"]["id"].as_str().unwrap();
    let reply = server.ok(&["write", "--supersede", old_id, "User lives in Paris"]);
    let new_id = reply["memory"]["id"].as_str().unwrap();
    assert_eq!(reply["memory"]["state"], "live");
    assert_eq!(reply["memory"]["scope"], "facts");
    assert_eq!(reply["previous"]["state"], "superseded");
    let new = server.ok(&["get", new_id]);
    assert_eq!(
        new["memories"][0]["links"]["outgoing"][0]["relation"],
        "supersedes"
    );
    assert_eq!(new["memories"][0]["links"]["outgoing"][0]["to"], old_id);
    assert_eq!(
        server.ok(&["get", old_id])["memories"][0]["state"],
        "superseded"
    );
}

#[test]
fn superseded_memory_cannot_be_superseded_again() {
    let server = TestServer::new();
    let old = server.ok(&["write", "old fact"]);
    let id = old["memory"]["id"].as_str().unwrap();
    let new = server.ok(&["write", "--supersede", id, "new fact"]);
    let error = fault(
        &server.run(&["write", "--supersede", id]),
        3,
        "invalid_state",
    );
    assert_eq!(error["details"]["superseded_by"], new["memory"]["id"]);
}

#[test]
fn persisted_privacy_keeps_write_authority_but_hides_cross_scope_replacement_diagnostics() {
    let server = TestServer::new();
    let seed = server.ok(&["write", "--scope", "hidden", "fixture seed"]);
    server.ok(&[
        "maintenance",
        "describe-scope",
        "hidden",
        "--privacy",
        "confidential",
    ]);
    let old = remember_id(&server, "fixture original");
    let replacement = server.ok(&[
        "write",
        "--scope",
        "hidden",
        "--supersede",
        &old,
        "fixture replacement",
    ]);
    let replacement = replacement["memory"]["id"].as_str().unwrap();
    let failure = fault(
        &server.run(&["write", "--supersede", &old]),
        3,
        "invalid_state",
    );
    assert!(!failure.to_string().contains(replacement));
    assert!(failure["details"].is_null());
    let insight = server.ok(&[
        "maintenance",
        "consolidate",
        "--scope",
        "hidden",
        "--source",
        seed["memory"]["id"].as_str().unwrap(),
        "--source",
        replacement,
        "--summary",
        "fixture summary",
        "--insight",
        "fixture insight",
    ]);
    assert_eq!(insight["memory"]["scope"], "hidden");
    let broad = server.ok(&["query", "--scope", "*", "--kind", "insight"]);
    assert_eq!(broad["items"], serde_json::json!([]));
    let direct = server.ok(&["query", "--scope", "hidden", "--kind", "insight"]);
    assert_eq!(direct["items"][0]["support"], "supported");
}

#[test]
fn invalidate_and_restore() {
    let server = TestServer::new();
    let stored = server.ok(&["write", "uses deprecated API"]);
    let id = stored["memory"]["id"].as_str().unwrap();
    let reply = server.ok(&["maintenance", "invalidate", id, "--reason", "API removed"]);
    assert_eq!(reply["memories"][0]["state"], "invalidated");
    assert_eq!(reply["memories"][0]["status_reason"], "API removed");
    let restored = server.ok(&["maintenance", "restore", id]);
    assert_eq!(restored["memories"][0]["state"], "live");
    assert!(restored["memories"][0]["invalidated_at"].is_null());
}

#[test]
fn state_reflects_the_lifecycle() {
    let server = TestServer::new();
    let stored = server.ok(&["write", "x"]);
    let id = stored["memory"]["id"].as_str().unwrap();
    server.ok(&["maintenance", "invalidate", id]);
    let got = server.ok(&["get", id]);
    assert_eq!(got["memories"][0]["state"], "invalidated");
    assert!(got["memories"][0]["invalidated_at"].is_string());
}

#[test]
fn link_appears_on_both_ends() {
    let server = TestServer::new();
    let a = server.ok(&["write", "a"]);
    let b = server.ok(&["write", "b"]);
    let a = a["memory"]["id"].as_str().unwrap();
    let b = b["memory"]["id"].as_str().unwrap();
    let args = ["link", "add", a, b, "--relation", "contradicts"];
    assert_eq!(server.ok(&args)["changed"], true);
    assert_eq!(server.ok(&args)["changed"], false);
    let outgoing = &server.ok(&["get", a])["memories"][0]["links"]["outgoing"][0];
    let incoming = &server.ok(&["get", b])["memories"][0]["links"]["incoming"][0];
    assert_eq!(outgoing, incoming);
    assert_eq!(outgoing["from"], a);
    assert_eq!(outgoing["to"], b);
    assert_eq!(outgoing["relation"], "contradicts");
    assert_eq!(
        server.ok(&["link", "remove", a, b, "--relation", "contradicts"])["changed"],
        true
    );
    assert_eq!(
        server.ok(&["get", a])["memories"][0]["links"]["outgoing"],
        serde_json::json!([])
    );
}

#[test]
fn reserved_relation_is_refused() {
    let server = TestServer::new();
    let a = server.ok(&["write", "a"]);
    let b = server.ok(&["write", "b"]);
    let a = a["memory"]["id"].as_str().unwrap();
    let b = b["memory"]["id"].as_str().unwrap();
    fault(
        &server.run(&["link", "add", a, b, "--relation", "derived_from"]),
        1,
        "invalid_argument",
    );
}

fn remember_id(server: &TestServer, text: &str) -> String {
    server.ok(&["write", text])["memory"]["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn consolidate(server: &TestServer, ids: &[&str], extra: &[&str]) -> serde_json::Value {
    let mut args = vec![
        "maintenance",
        "consolidate",
        "--summary",
        "Prefs",
        "--insight",
        "User prefers terse output",
    ];
    for id in ids {
        args.extend(["--source", id]);
    }
    args.extend(extra);
    server.ok(&args)
}

#[test]
fn consolidation_marks_sources() {
    let server = TestServer::new();
    let a = remember_id(&server, "a");
    let b = remember_id(&server, "b");
    let result = consolidate(&server, &[&a, &b], &[]);
    assert_eq!(result["memory"]["kind"], "insight");
    let insight = result["memory"]["id"].as_str().unwrap();
    let fetched = server.ok(&["get", "--no-touch", insight, &a, &b]);
    let links = fetched["memories"][0]["links"]["outgoing"]
        .as_array()
        .unwrap();
    assert_eq!(links.len(), 2);
    for (index, id) in [a, b].into_iter().enumerate() {
        assert!(
            links
                .iter()
                .any(|link| link["to"] == id && link["relation"] == "derived_from")
        );
        assert!(fetched["memories"][index + 1]["consolidated_at"].is_string());
    }
}

#[test]
fn insights_can_be_consolidated_again() {
    let server = TestServer::new();
    let a = remember_id(&server, "a");
    let b = remember_id(&server, "b");
    let first = consolidate(&server, &[&a], &[]);
    let second = consolidate(&server, &[&b], &[]);
    let a = first["memory"]["id"].as_str().unwrap();
    let b = second["memory"]["id"].as_str().unwrap();
    let top = consolidate(&server, &[a, b], &[]);
    let fetched = server.ok(&["get", top["memory"]["id"].as_str().unwrap()]);
    let outgoing = fetched["memories"][0]["links"]["outgoing"]
        .as_array()
        .unwrap();
    for id in [a, b] {
        assert!(
            outgoing
                .iter()
                .any(|link| link["to"] == id && link["relation"] == "derived_from")
        );
    }
}

#[test]
fn unknown_source_aborts_the_consolidation() {
    let server = TestServer::new();
    let a = remember_id(&server, "a");
    let rejected = fault(
        &server.run(&[
            "maintenance",
            "consolidate",
            "--source",
            &a,
            "--source",
            MISSING,
            "--summary",
            "s",
            "--insight",
            "i",
        ]),
        1,
        "invalid_argument",
    );
    assert_eq!(
        rejected["details"]["sources"],
        serde_json::json!([{"id": MISSING, "code": "not_found"}])
    );
    assert!(server.ok(&["get", &a])["memories"][0]["consolidated_at"].is_null());
    assert_eq!(
        server.ok(&["query", "--kind", "insight"])["items"],
        serde_json::json!([])
    );
}

#[test]
fn sources_from_another_scope_are_refused() {
    let server = TestServer::new();
    let a = remember_id(&server, "a");
    let b = server.ok(&["write", "--scope", "other", "b"]);
    let b = b["memory"]["id"].as_str().unwrap();
    let rejected = fault(
        &server.run(&[
            "maintenance",
            "consolidate",
            "--scope",
            "global",
            "--source",
            &a,
            "--source",
            b,
            "--summary",
            "s",
            "--insight",
            "i",
        ]),
        1,
        "invalid_argument",
    );
    assert_eq!(
        rejected["details"]["sources"],
        serde_json::json!([{"id": b, "code": "scope_mismatch"}])
    );
    assert!(server.ok(&["get", &a])["memories"][0]["consolidated_at"].is_null());
}

#[test]
fn retried_consolidation() {
    let server = TestServer::new();
    let a = remember_id(&server, "a");
    let b = remember_id(&server, "b");
    let first = consolidate(&server, &[&a, &b], &["--key", "weekly-1"]);
    let retry = consolidate(&server, &[&a, &b], &["--key", "weekly-1"]);
    assert_eq!(first["created"], true);
    assert_eq!(retry["created"], false);
    assert_eq!(retry["memory"]["id"], first["memory"]["id"]);
    assert_eq!(
        server.ok(&["query", "--kind", "insight"])["items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn unconsolidated_memories_oldest_first() {
    let server = TestServer::new();
    let a = remember_id(&server, "a");
    let b = remember_id(&server, "b");
    let c = remember_id(&server, "c");
    consolidate(&server, &[&b], &[]);
    let result = server.ok(&["query", "--unconsolidated", "--order", "oldest"]);
    let ids = result["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(ids, [a, c]);
}

#[test]
fn scope_counts() {
    let server = TestServer::new();
    let notes: Vec<_> = ["a", "b", "c"]
        .map(|text| {
            server.ok(&["write", "--scope", "s", text])["memory"]["id"]
                .as_str()
                .unwrap()
                .to_owned()
        })
        .into();
    let insight = consolidate(&server, &[&notes[0], &notes[1]], &[]);
    remember_id(&server, "outside s");
    let result = server.ok(&["stats", "--scope", "s"]);
    assert_eq!(result["states"]["live"], 4);
    assert_eq!(result["kinds"]["note"], 3);
    assert_eq!(result["unconsolidated"], 1);
    assert_eq!(result["insights"], 1);
    assert_eq!(result["latest_insight_at"], insight["memory"]["created_at"]);
    assert_eq!(server.ok(&["stats"])["total"], 5);
}

#[test]
fn prefix_filter() {
    let server = TestServer::new();
    for scope in ["project:/a", "project:/b", "global"] {
        server.ok(&["write", "--scope", scope, "x"]);
    }
    let result = server.ok(&["catalog", "--scopes", "--prefix", "project:"]);
    let scopes = result["scopes"].as_array().unwrap();
    assert_eq!(scopes.len(), 2);
    for (row, scope) in scopes.iter().zip(["project:/a", "project:/b"]) {
        assert_eq!(row["scope"], scope);
        assert_eq!(row["privacy"], "normal");
        assert_eq!(row["live"], 1);
        assert!(row["updated_at"].is_string());
    }
}

#[test]
fn listings_hide_disallowed_scopes() {
    use std::fs;
    use support::server::TestHome;
    let home = TestHome::new();
    ok(&home.run(&["server", "start"]));
    let hidden = ok(&home.run(&["write", "private memory"]));
    let visible = ok(&home.run(&["write", "--scope", "project:a", "public memory"]));
    let id = |memory: serde_json::Value| memory["memory"]["id"].as_str().unwrap().to_owned();
    let hidden_id = id(hidden);
    let visible_id = id(visible);
    ok(&home.run(&[
        "link",
        "add",
        &visible_id,
        &hidden_id,
        "--relation",
        "related",
    ]));
    ok(&home.run(&["server", "stop"]));
    fs::write(
        home.path().join("config.toml"),
        "[policy]\nallowed_scopes = ['project:*']\n",
    )
    .unwrap();
    let server = TestServer::start(home, &[], &[]);
    let scopes = server.ok(&["catalog", "--scopes"]);
    assert_eq!(scopes["scopes"].as_array().unwrap().len(), 1);
    assert_eq!(scopes["scopes"][0]["scope"], "project:a");
    assert_eq!(server.ok(&["stats"])["total"], 1);
    assert_eq!(
        server.ok(&["get", &visible_id])["memories"][0]["links"]["outgoing"],
        serde_json::json!([])
    );
    for args in [
        vec!["get", &hidden_id],
        vec!["write", "--scope", "global", "x"],
        vec!["stats", "--scope", "global"],
    ] {
        fault(&server.run(&args), 3, "permission_denied");
    }
}

#[test]
fn remember_in_read_only_mode() {
    let home = support::server::TestHome::new();
    std::fs::write(
        home.path().join("config.toml"),
        "[server]\nread_only = true\n",
    )
    .unwrap();
    let server = TestServer::start(home, &[], &[]);
    fault(&server.run(&["write", "x"]), 3, "read_only");
    assert_eq!(server.ok(&["stats"])["total"], 0);
}

#[test]
fn disallowed_scope_is_refused() {
    let server = TestServer::start(
        support::server::TestHome::new(),
        &["--allow-scope", "project:*"],
        &[],
    );
    fault(
        &server.run(&["recall", "--scope", "global", "x"]),
        3,
        "permission_denied",
    );
}

#[test]
fn outputs_carry_no_row_identifiers() {
    let server = TestServer::new();
    let created = server.ok(&["write", "public identity fixture"]);
    let id = created["memory"]["id"].as_str().unwrap();
    assert_eq!(uuid::Uuid::parse_str(id).unwrap().get_version_num(), 7);
    let get = server.ok(&["get", id]);
    let list = server.ok(&["query"]);
    let recall = server.ok(&["recall", "identity"]);
    for memory in [
        &exported_memory(&server),
        &created["memory"],
        &get["memories"][0],
        &list["items"][0],
        &recall["results"][0],
    ] {
        assert_public_id_only(memory, id);
    }
}

fn exported_memory(server: &TestServer) -> serde_json::Value {
    let export = server.run(&["export"]);
    assert!(export.status.success(), "{export:?}");
    String::from_utf8(export.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
        .find(|record| record["type"] == "memory")
        .unwrap()
}

fn assert_public_id_only(memory: &serde_json::Value, id: &str) {
    assert_eq!(memory["id"], id);
    for field in [
        "rowid",
        "row_id",
        "public_id",
        "memory_id",
        "scope_id",
        "internal_id",
    ] {
        assert!(memory.get(field).is_none(), "unexpected field {field}");
    }
}

#[test]
fn configured_text_limit_is_enforced_in_bytes() {
    let home = support::server::TestHome::new();
    std::fs::write(
        home.path().join("config.toml"),
        "[server]\nmax_text_bytes = 4\n",
    )
    .unwrap();
    let server = TestServer::start(home, &[], &[]);
    let short = server.ok(&["write", "1234"]);
    fault(&server.run(&["write", "12345"]), 1, "invalid_argument");
    fault(
        &server.run(&[
            "write",
            "--id",
            short["memory"]["id"].as_str().unwrap(),
            "12345",
        ]),
        1,
        "invalid_argument",
    );
    assert_eq!(server.ok(&["stats"])["total"], 1);
}

/// One memory per scope; returns the IDs in the order of `scopes`.
fn seed(home_or_server: impl Fn(&[&str]) -> serde_json::Value, scopes: &[&str]) -> Vec<String> {
    scopes
        .iter()
        .map(|scope| {
            home_or_server(&["write", "--scope", scope, &format!("backup on {scope}")])["memory"]
                ["id"]
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect()
}

fn memory_ids(value: &serde_json::Value) -> Vec<String> {
    let mut ids = value
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].as_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    ids.sort_unstable();
    ids
}

fn scope_keys(stats: &serde_json::Value) -> Vec<&str> {
    stats["scopes"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect()
}

/// Seeds memories with no policy, then restarts the server with `policy` as `--allow-scope`.
fn with_policy(scopes: &[&str], policy: &[&str]) -> (TestServer, Vec<String>) {
    let home = TestHome::new();
    ok(&home.run(&["server", "start"]));
    let ids = seed(|args| ok(&home.run(args)), scopes);
    ok(&home.run(&["server", "stop"]));
    let args = policy
        .iter()
        .flat_map(|scope| ["--allow-scope", scope])
        .collect::<Vec<_>>();
    (TestServer::start(home, &args, &[]), ids)
}

#[test]
fn pattern_in_list_and_stats() {
    let server = TestServer::new();
    let ids = seed(
        |args| server.ok(args),
        &["fleet", "fleet:a", "fleet:b", "project:x"],
    );
    let list = server.ok(&["query", "--scope", "fleet:*"]);
    let listed = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(listed, [ids[2].as_str(), ids[1].as_str()], "newest first");
    let stats = server.ok(&["stats", "--scope", "fleet:*"]);
    assert_eq!(scope_keys(&stats), ["fleet:a", "fleet:b"]);
    assert_eq!(stats["total"], 2);
    assert_eq!(stats["states"]["live"], 2);
    assert_eq!(stats["kinds"]["note"], 2);
}

#[test]
fn pattern_that_matches_nothing() {
    let server = TestServer::new();
    seed(|args| server.ok(args), &["global"]);
    let recall = server.ok(&["recall", "--scope", "nope:*", "backup"]);
    assert_eq!(recall["results"], serde_json::json!([]));
    let list = server.ok(&["query", "--scope", "nope:*"]);
    assert_eq!(list["items"], serde_json::json!([]));
    let stats = server.ok(&["stats", "--scope", "nope:*"]);
    assert_eq!(stats["total"], 0);
    assert_eq!(stats["scopes"], serde_json::json!({}));
}

#[test]
fn pattern_under_a_narrowing_policy() {
    let (server, ids) = with_policy(
        &["fleet:a", "fleet:b", "project:x"],
        &["fleet:a", "project:*"],
    );
    let recall = server.ok(&["recall", "--scope", "*", "backup"]);
    let mut expected = vec![ids[0].clone(), ids[2].clone()];
    expected.sort_unstable();
    assert_eq!(memory_ids(&recall["results"]), expected);
}

#[test]
fn pattern_discloses_no_disallowed_scope() {
    let (with_home, _) = with_policy(&["home:a", "work:a"], &["work:*"]);
    let (without_home, _) = with_policy(&["work:a"], &["work:*"]);
    let mut results = [with_home, without_home].map(|server| {
        let mut stats = server.ok(&["stats", "--scope", "home:*"]);
        stats.as_object_mut().unwrap().remove("ok");
        stats
    });
    assert_eq!(results[0], results[1]);
    let stats = results[0].take();
    assert_eq!(stats["total"], 0);
    assert_eq!(stats["scopes"], serde_json::json!({}));
}

#[test]
fn disallowed_literal_scope_beside_a_pattern() {
    let server = TestServer::start(TestHome::new(), &["--allow-scope", "work:*"], &[]);
    fault(
        &server.run(&["recall", "--scope", "work:*", "--scope", "global", "x"]),
        3,
        "permission_denied",
    );
}

#[test]
fn writes_take_scopes_literally() {
    let server = TestServer::new();
    seed(|args| server.ok(args), &["fleet:a"]);
    let written = server.ok(&["write", "--scope", "fleet:*", "x"]);
    assert_eq!(written["memory"]["scope"], "fleet:*");
    assert_eq!(server.ok(&["stats", "--scope", "fleet:a"])["total"], 1);
}

#[test]
fn default_scope_is_literal() {
    let server = TestServer::new();
    seed(|args| server.ok(args), &["fleet:a"]);
    for args in [&["query"][..], &["recall", "backup"]] {
        let output = server
            .home
            .command(args)
            .env("MEMI_SCOPE", "fleet:*")
            .output()
            .unwrap();
        let result = ok(&output);
        let rows = result
            .get("items")
            .or_else(|| result.get("results"))
            .unwrap();
        assert_eq!(rows, &serde_json::json!([]), "{args:?}");
    }
}

/// Remembers and forgets `count` memories in `scope`.
fn forgotten(server: &TestServer, scope: &str, count: usize) {
    for index in 0..count {
        let id = server.ok(&["write", "--scope", scope, &format!("old {index}")])["memory"]["id"]
            .as_str()
            .unwrap()
            .to_owned();
        server.ok(&["maintenance", "forget", &id]);
    }
}

#[test]
fn forgotten_memories_count_only_as_forgotten() {
    let home = TestHome::new();
    let fake = fake_embedder::FakeEmbedder::start();
    home.embedding_config(&fake.url, "");
    let server = TestServer::start(home, &[], &[]);
    let mut ids = ["first note", "second note"]
        .map(|text| server.ok(&["write", "--scope", "s", text])["memory"]["id"].clone())
        .to_vec();
    ids.push(
        server.ok(&["write", "--scope", "s", "--kind", "fact", "--pin", "a fact"])["memory"]["id"]
            .clone(),
    );
    for id in &ids {
        server.wait_embedding(id.as_str().unwrap(), "embedded");
    }
    server.ok(&["maintenance", "forget", "--force", ids[2].as_str().unwrap()]);
    let stats = server.ok(&["stats"]);
    for counts in [&stats, &stats["scopes"]["s"]] {
        assert_eq!(counts["total"], 2);
        assert_eq!(counts["states"]["forgotten"], 1);
        assert_eq!(counts["kinds"]["note"], 2);
        assert_eq!(counts["kinds"]["fact"], 0);
        assert_eq!(counts["unconsolidated"], 2);
        assert_eq!(counts["pinned"], 0);
        assert_eq!(counts["never_used"], 2);
        assert_eq!(counts["embedding"]["embedded"], 2);
    }
}

#[test]
fn forgotten_only_scope_is_left_out() {
    let server = TestServer::new();
    forgotten(&server, "old", 3);
    seed(|args| server.ok(args), &["s"]);
    let stats = server.ok(&["stats"]);
    assert_eq!(scope_keys(&stats), ["s"]);
    assert_eq!(stats["states"]["forgotten"], 3);
    assert_eq!(stats["total"], 1);
}

#[test]
fn named_forgotten_only_scope_still_reports() {
    let server = TestServer::new();
    forgotten(&server, "old", 3);
    seed(|args| server.ok(args), &["s"]);
    let stats = server.ok(&["stats", "--scope", "old"]);
    assert_eq!(scope_keys(&stats), ["old"]);
    assert_eq!(stats["scopes"]["old"]["states"]["forgotten"], 3);
    assert_eq!(stats["scopes"]["old"]["total"], 0);
}

#[test]
fn forgotten_only_scope_is_hidden() {
    let server = TestServer::new();
    forgotten(&server, "old", 2);
    server.ok(&[
        "maintenance",
        "describe-scope",
        "old",
        "--privacy",
        "confidential",
    ]);
    let [kept] = seed(|args| server.ok(args), &["kept"]).try_into().unwrap();
    server.ok(&[
        "write",
        "--supersede",
        &kept,
        "replacement",
        "--scope",
        "elsewhere",
    ]);
    let scopes = server.ok(&["catalog", "--scopes", "--all"]);
    let rows = scopes["scopes"].as_array().unwrap();
    let names = rows
        .iter()
        .map(|r| r["scope"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert!(!names.contains(&"old"), "{names:?}");
    let kept_row = rows
        .iter()
        .find(|r| r["scope"] == "kept")
        .expect("kept listed");
    assert_eq!(kept_row["live"], 0);
    let list = server.ok(&["query", "--scope", "old", "--state", "forgotten"]);
    assert_eq!(list["items"].as_array().unwrap().len(), 2);
}

/// The result of one MCP `tools/call` through the `memi mcp` stdio bridge, with a bounded wait.
fn mcp_call(server: &TestServer, tool: &str, arguments: serde_json::Value) -> serde_json::Value {
    use std::io::{BufRead, BufReader};
    let mut child = server
        .home
        .command(&["mcp"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let stdout = BufReader::new(child.stdout.take().unwrap());
    let (lines, received) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in stdout.lines() {
            let Ok(line) = line else { break };
            if lines.send(line).is_err() {
                break;
            }
        }
    });
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    let mut reply = |id: u64| loop {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        let line = match received.recv_timeout(left) {
            Ok(line) => line,
            Err(error) => {
                child.kill().ok();
                child.wait().ok();
                panic!("no reply {id} from the bridge: {error}");
            }
        };
        let message: serde_json::Value = serde_json::from_str(&line).unwrap();
        if message["id"] == id {
            return message;
        }
    };
    let initialize = serde_json::json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
        "protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test","version":"0"}}});
    writeln!(stdin, "{initialize}").unwrap();
    reply(1);
    let initialized = serde_json::json!({"jsonrpc":"2.0","method":"notifications/initialized"});
    writeln!(stdin, "{initialized}").unwrap();
    let call = serde_json::json!({"jsonrpc":"2.0","id":2,"method":"tools/call",
        "params":{"name":tool,"arguments":arguments}});
    writeln!(stdin, "{call}").unwrap();
    let message = reply(2);
    drop(stdin);
    child.kill().ok();
    child.wait().ok();
    message["result"].clone()
}

fn listed_ids(value: &serde_json::Value) -> Vec<String> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].as_str().unwrap().to_owned())
        .collect()
}

fn text_output(server: &TestServer, args: &[&str]) -> String {
    let output = server.run(args);
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn list_takes_the_union_of_several_scopes() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    let ids = seed(
        |args| server.ok(args),
        &["project:demo", "fleet:a", "global"],
    );
    let newest_first = vec![ids[1].clone(), ids[0].clone()];
    let cli = server.ok(&["query", "--scope", "project:demo", "--scope", "fleet:a"]);
    assert_eq!(listed_ids(&cli["items"]), newest_first);
    let tool = mcp_call(
        &server,
        "memory_query",
        serde_json::json!({"scopes":["project:demo","fleet:a"]}),
    );
    assert_ne!(tool["isError"], true, "{tool}");
    assert_eq!(
        listed_ids(&tool["structuredContent"]["items"]),
        newest_first
    );
}

#[test]
fn single_scope_field_is_refused() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    seed(|args| server.ok(args), &["project:demo"]);
    let tool = mcp_call(
        &server,
        "memory_query",
        serde_json::json!({"scope":"project:demo"}),
    );
    assert_eq!(tool["isError"], true, "{tool}");
    let error = &tool["structuredContent"]["error"];
    assert_eq!(error["code"], "invalid_argument");
    assert!(
        error["message"].as_str().unwrap().contains("scopes"),
        "{error}"
    );
    let null = mcp_call(&server, "memory_query", serde_json::json!({"scope":null}));
    assert_eq!(null["isError"], true, "{null}");
    assert_eq!(
        null["structuredContent"]["error"]["code"],
        "invalid_argument"
    );
    // The CLI forwards a `--in` request as written, so the field is refused there too.
    let file = server.home.path().join("query.json");
    std::fs::write(&file, r#"{"scope":"project:demo"}"#).unwrap();
    let output = server.run(&["query", "--in", file.to_str().unwrap()]);
    fault(&output, 1, "invalid_argument");
}

#[test]
fn replacement_inherits_unset_fields() {
    let server = TestServer::new();
    let old = server.ok(&[
        "write",
        "--kind",
        "fact",
        "--importance",
        "0.8",
        "--topic",
        "housing",
        "--entity",
        "person:alex",
        "--source",
        "chat",
        "--connection",
        "moved for work",
        "--metadata",
        r#"{"k":"v"}"#,
        "--pin",
        "--ttl",
        "30d",
        "User lives in Berlin",
    ]);
    let old_id = old["memory"]["id"].as_str().unwrap();
    assert!(old["memory"]["expires_at"].is_string());
    let new = server.ok(&[
        "write",
        "--supersede",
        old_id,
        "--importance",
        "0.3",
        "User lives in Paris",
    ])["memory"]
        .clone();
    assert_eq!(new["kind"], "fact");
    assert_eq!(new["importance"], 0.3);
    assert_eq!(new["topics"], serde_json::json!(["housing"]));
    assert_eq!(new["entities"], serde_json::json!(["person:alex"]));
    assert_eq!(new["source"], "chat");
    assert_eq!(new["connections"], serde_json::json!(["moved for work"]));
    assert_eq!(new["metadata"], serde_json::json!({"k":"v"}));
    assert_eq!(new["pinned"], true);
    assert_eq!(new["expires_at"], serde_json::Value::Null);
    assert_eq!(new["summary"], "User lives in Paris");
}

#[test]
fn searched_scopes_are_reported() {
    let server = TestServer::new();
    seed(|args| server.ok(args), &["fleet:a", "fleet:b", "project:x"]);
    for args in [
        &["query", "--scope", "fleet:*"][..],
        &["recall", "--scope", "fleet:*", "backup"],
        &["context", "--scope", "fleet:*"],
    ] {
        let result = server.ok(args);
        assert_eq!(
            result["searched_scopes"],
            serde_json::json!(["fleet:a", "fleet:b"]),
            "{args:?}"
        );
        assert_eq!(result["warnings"], serde_json::json!([]), "{args:?}");
        let text = text_output(&server, &[&["--text"][..], args].concat());
        assert_eq!(
            text.lines().last(),
            Some("searched: fleet:a, fleet:b"),
            "{args:?}: {text}"
        );
    }
}

#[test]
fn empty_default_scopes_warn() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    seed(|args| server.ok(args), &["project:demo"]);
    let cli = server.ok(&["query"]);
    let tool = mcp_call(&server, "memory_query", serde_json::json!({}));
    assert_ne!(tool["isError"], true, "{tool}");
    for result in [&cli, &tool["structuredContent"]] {
        assert_eq!(result["items"], serde_json::json!([]));
        assert_eq!(result["searched_scopes"], serde_json::json!(["global"]));
        assert_eq!(result["warnings"][0]["code"], "default_scopes_empty");
    }
    let text = text_output(&server, &["--text", "query"]);
    let lines = text.lines().collect::<Vec<_>>();
    assert_eq!(lines[0], "searched: global", "{text}");
    assert!(
        lines[1].starts_with("warning: default_scopes_empty: "),
        "{text}"
    );
    assert_eq!(lines.len(), 2, "{text}");
}

#[test]
fn review_pages_only_affected_insights_without_recording_usage() {
    let server = TestServer::new();
    let source = server.ok(&["write", "--scope", "s", "Port number 9000"]);
    let id = source["memory"]["id"].as_str().unwrap();
    let make = |label| {
        server.ok(&[
            "maintenance",
            "consolidate",
            "--source",
            id,
            "--summary",
            label,
            "--insight",
            label,
        ])
    };
    let old = make("First insight");
    server.ok(&["write", "--id", id, "--recorded-by", "agent:a"]);
    let stable = server.ok(&["write", "--scope", "s", "Weather today"]);
    let stable = stable["memory"]["id"].as_str().unwrap();
    server.ok(&[
        "maintenance",
        "consolidate",
        "--source",
        stable,
        "--summary",
        "Third",
        "--insight",
        "Weather conclusion",
    ]);
    let second = make("Second insight");
    server.ok(&[
        "write",
        "--id",
        id,
        "--references",
        r#"[{"locator":"notes/new-evidence"}]"#,
    ]);
    let old_id = old["memory"]["id"].as_str().unwrap();
    let second_id = second["memory"]["id"].as_str().unwrap();
    let opts = [
        "query",
        "--scope",
        "s",
        "--needs-review",
        "--order",
        "oldest",
        "--limit",
        "1",
    ];
    let before = server.ok(&["get", "--no-touch", old_id, second_id]);
    let page = server.ok(&opts);
    assert_eq!(page["items"][0]["id"], old_id);
    let cursor = page["next_cursor"].as_str().unwrap();
    let page = server.ok(&[&opts[..], &["--cursor", cursor]].concat());
    assert_eq!(page["items"][0]["id"], second_id);
    assert_eq!(page["items"][0]["support"], "needs_review");
    assert!(page["next_cursor"].is_null());
    let text = server.run(&[&opts[..], &["--text"]].concat());
    assert!(text.status.success());
    let text = String::from_utf8_lossy(&text.stdout);
    assert!(text.contains(old_id) && text.contains("needs_review"));
    assert_eq!(server.ok(&["get", "--no-touch", old_id, second_id]), before);
}

#[test]
fn descriptions_do_not_create_scopes_or_change_scope_selection() {
    let home = TestHome::new();
    let mut server = TestServer::start(home.clone(), &["--allow-scope", "docs:*"], &[]);
    for (name, code) in [
        ("docs:unknown", "not_found"),
        ("other", "permission_denied"),
    ] {
        fault(
            &server.run(&[
                "maintenance",
                "describe-scope",
                name,
                "--description",
                "Nope",
            ]),
            3,
            code,
        );
    }
    let db = rusqlite::Connection::open(home.path().join("memi.db")).unwrap();
    let count: i64 = db
        .query_row("SELECT count(*) FROM scopes", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, 0);
    drop(db);
    let memory = server.ok(&["write", "--scope", "docs:manuals", "Maintenance procedures"]);
    server.ok(&[
        "maintenance",
        "describe-scope",
        "docs:manuals",
        "--description",
        "Service manuals",
    ]);
    let rows = server.ok(&["catalog", "--scopes"]);
    assert_eq!(rows["scopes"][0]["description"], "Service manuals");
    assert_eq!(rows["scopes"][0]["live"], 1);
    let privacy = [
        "maintenance",
        "describe-scope",
        "docs:manuals",
        "--privacy",
        "private",
    ];
    let updated = server.ok(&privacy);
    assert_eq!(updated["description"], "Service manuals");
    assert_eq!(updated["privacy"], "private");
    assert_eq!(updated["changed"], true);
    assert_eq!(server.ok(&privacy)["changed"], false);
    assert_eq!(
        server.ok(&["catalog", "--scopes"])["scopes"],
        serde_json::json!([{"scope":"docs:manuals","privacy":"private"}])
    );
    assert_eq!(
        server.ok(&["catalog", "--scopes", "--scope", "docs:manuals"])["scopes"][0]["live"],
        1
    );
    let id = memory["memory"]["id"].as_str().unwrap();
    server.ok(&["maintenance", "invalidate", id]);
    assert_eq!(
        server.ok(&["catalog", "--scopes"])["scopes"],
        serde_json::json!([])
    );
    assert_eq!(
        server.ok(&["catalog", "--scopes", "--all"])["scopes"],
        serde_json::json!([{"scope":"docs:manuals","privacy":"private"}])
    );
    assert!(server.stop().success());
    server = TestServer::start(home.clone(), &[], &[]);
    assert_eq!(server.ok(&privacy)["changed"], false);
    let row = &server.ok(&["catalog", "--scopes", "--all", "--privacy", "private"])["scopes"][0];
    assert_eq!(row["description"], "Service manuals");
    assert_eq!(row["live"], 0);
    assert_eq!(row["privacy"], "private");
    for args in [
        vec!["maintenance", "describe-scope", "docs:manuals"],
        vec![
            "maintenance",
            "describe-scope",
            "docs:manuals",
            "--privacy",
            "unknown",
        ],
    ] {
        fault(&server.run(&args), 1, "invalid_argument");
    }
    assert!(server.stop().success());
    let readonly = TestServer::start(home, &["--read-only"], &[]);
    fault(
        &readonly.run(&[
            "maintenance",
            "describe-scope",
            "docs:manuals",
            "--description",
            "",
        ]),
        3,
        "read_only",
    );
    fault(&readonly.run(&privacy), 3, "read_only");
    assert_eq!(
        readonly.ok(&["catalog", "--scopes", "--all"])["scopes"],
        serde_json::json!([{"scope":"docs:manuals","privacy":"private"}])
    );
}

#[test]
fn scope_without_live_memories_is_hidden() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    let [kept, _] = seed(|args| server.ok(args), &["kept", "s"])
        .try_into()
        .unwrap();
    server.ok(&[
        "write",
        "--supersede",
        &kept,
        "replacement",
        "--scope",
        "elsewhere",
    ]);
    let names = |result: &serde_json::Value| {
        result["scopes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["scope"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    let cli = server.ok(&["catalog", "--scopes"]);
    let tool = mcp_call(&server, "memory_catalog", serde_json::json!({}));
    let tool_all = mcp_call(&server, "memory_catalog", serde_json::json!({"all":true}));
    for result in [&cli, &tool["structuredContent"]] {
        assert!(names(result).contains(&"s".to_owned()), "{result}");
        assert!(!names(result).contains(&"kept".to_owned()), "{result}");
    }
    let all = &tool_all["structuredContent"];
    assert!(names(all).contains(&"s".to_owned()), "{all}");
    let kept_row = all["scopes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["scope"] == "kept")
        .expect("kept listed with all");
    assert_eq!(kept_row["live"], 0);
    let mut cli_all = server.ok(&["catalog", "--scopes", "--all"]);
    cli_all.as_object_mut().unwrap().remove("ok");
    let mut all = all.clone();
    all.as_object_mut().unwrap().remove("ok");
    assert_eq!(all, cli_all);
}

// ─── Vocabularies and entities (milestone V2) ────────────────────────────────

#[test]
fn vocabulary_and_entity_changes_in_read_only_mode() {
    let home = TestHome::new();
    {
        let server = TestServer::start(home.clone(), &[], &[]);
        let file = home.path().join("software.json");
        std::fs::write(
            &file,
            serde_json::json!({"name":"software","description":"Software work"}).to_string(),
        )
        .unwrap();
        server.ok(&["package", "apply", "--in", file.to_str().unwrap()]);
        server.ok(&["write", "--entity", "host:node1", "x"]);
    }
    std::fs::write(
        home.path().join("config.toml"),
        "[server]\nread_only = true\n",
    )
    .unwrap();
    let server = TestServer::start(home, &[], &[]);
    let before = (
        server.ok(&["catalog"]),
        server.ok(&["entity", "show", "host:node1"]),
    );
    fault(
        &server.run(&["package", "bind", "software", "project:*"]),
        3,
        "read_only",
    );
    fault(
        &server.run(&["entity", "set", "host:node1", "--name", "Node1"]),
        3,
        "read_only",
    );
    ok(&server.run(&["catalog"]));
    let after = (
        server.ok(&["catalog"]),
        server.ok(&["entity", "show", "host:node1"]),
    );
    assert_eq!(before, after);
    assert_eq!(after.1["name"], serde_json::Value::Null);
}

#[test]
fn entity_outside_the_vocabulary_is_rejected() {
    let server = TestServer::new();
    let error = fault(
        &server.run(&["write", "--scope", "global", "--entity", "mr:demo!1", "x"]),
        1,
        "invalid_argument",
    );
    assert!(
        error["message"]
            .as_str()
            .unwrap()
            .contains("entity_type_unknown"),
        "{error}"
    );
    assert_eq!(server.ok(&["stats"])["total"], 0);
}

#[test]
fn add_meaning_without_a_schema() {
    let server = TestServer::new();
    let personal = format!("{}/docs/packages/personal.toml", env!("CARGO_MANIFEST_DIR"));
    server.ok(&["package", "apply", "--in", &personal]);
    server.ok(&["package", "bind", "personal", "life:*"]);
    let intention = server.ok(&[
        "write",
        "--scope",
        "life:a",
        "--kind",
        "intention",
        "Visit the coast",
    ]);
    assert_eq!(intention["memory"]["kind"], "intention");
    assert_eq!(intention["memory"]["type"], serde_json::Value::Null);
    assert_eq!(intention["memory"]["validation"]["status"], "untyped");
    server.ok(&["write", "--scope", "life:a", "The coast road is closed"]);
    let stats = server.ok(&["stats", "--scope", "life:a"]);
    assert_eq!(stats["kinds"]["intention"], 1, "{stats}");
    assert_eq!(stats["kinds"]["note"], 1, "{stats}");
    let found = server.ok(&["recall", "--scope", "life:a", "--mode", "keyword", "coast"]);
    assert_eq!(found["results"].as_array().unwrap().len(), 2, "{found}");
    // Unbound scopes reject the kind on every write path.
    let refused = fault(
        &server.run(&["write", "--scope", "global", "--kind", "intention", "x"]),
        1,
        "invalid_argument",
    );
    assert!(
        refused["message"].as_str().unwrap().contains("kind"),
        "{refused}"
    );
    let note = server.ok(&["write", "--scope", "global", "Plain note"]);
    let id = note["memory"]["id"].as_str().unwrap();
    fault(
        &server.run(&["write", "--id", id, "--kind", "intention"]),
        1,
        "invalid_argument",
    );
    fault(
        &server.run(&[
            "write",
            "--supersede",
            id,
            "--kind",
            "intention",
            "Replacement",
        ]),
        1,
        "invalid_argument",
    );
    let unchanged = server.ok(&["get", id]);
    assert_eq!(unchanged["memories"][0]["kind"], "note");
    assert_eq!(unchanged["memories"][0]["state"], "live");
    let root = server.home.path().join("notes");
    std::fs::create_dir(&root).unwrap();
    std::fs::write(
        root.join("plan.md"),
        "---\nkind: intention\n---\nSail north",
    )
    .unwrap();
    let output = server.run(&[
        "sources",
        "sync",
        root.to_str().unwrap(),
        "--source",
        "notes",
        "--scope",
        "global",
    ]);
    assert_eq!(output.status.code(), Some(3), "{output:?}");
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["diagnostics"][0]["level"], "error", "{report}");
    assert!(
        report["diagnostics"][0]["message"]
            .as_str()
            .unwrap()
            .contains("kind `intention`"),
        "{report}"
    );
    assert_eq!(report["created"], 0, "{report}");
}

// ─── Typed writes (change add-knowledge-packages) ────────────────────────────

fn bind_package(server: &TestServer, definition: serde_json::Value) {
    let name = definition["name"].as_str().unwrap().to_owned();
    let file = server.home.path().join(format!("{name}.json"));
    std::fs::write(&file, definition.to_string()).unwrap();
    server.ok(&["package", "apply", "--in", file.to_str().unwrap()]);
    server.ok(&["package", "bind", &name, "*"]);
}

fn starter(server: &TestServer, name: &str) {
    let file = format!("{}/docs/packages/{name}.toml", env!("CARGO_MANIFEST_DIR"));
    server.ok(&["package", "apply", "--in", &file]);
    server.ok(&["package", "bind", name, "*"]);
}

#[test]
fn generated_type_summary_at_one_character_keeps_the_body_and_field() {
    let server = TestServer::new();
    bind_package(
        &server,
        serde_json::json!({"name":"limits","description":"Synthetic limits",
        "types":{"sample_note":{"kind":"note","description":"Sample","behavior":"record",
          "fields":{"label":{"type":"string"}},"limits":{"summary":{"refuse_above":1}}}}}),
    );
    let response = server.ok(&[
        "write",
        "--type",
        "sample_note",
        "--fields",
        r#"{"label":"example"}"#,
        "Untruncated body",
    ]);
    assert_eq!(response["memory"]["summary"], "\u{2026}");
    assert!(response.get("warnings").is_none());
    let id = response["memory"]["id"].as_str().unwrap();
    let record = server.ok(&["get", id]);
    assert_eq!(record["memories"][0]["text"], "Untruncated body");
    let queried = server.ok(&["query", "--type", "sample_note"]);
    assert_eq!(queried["items"][0]["fields"]["label"], "example");
}

#[test]
fn two_identical_visits_and_a_retry() {
    let server = TestServer::new();
    bind_package(
        &server,
        serde_json::json!({"name":"visits","description":"Places visited","types":{"visit":{
            "description":"One visit","kind":"event","behavior":"event",
            "fields":{"place":{"type":"string","required":true}}}}}),
    );
    let write = |key: &str, fields: &str| {
        server.ok(&["write", "--type", "visit", "--fields", fields, "--key", key])
    };
    let first = write("v1", r#"{"place":"coast"}"#);
    let second = write("v2", r#"{"place":"coast"}"#);
    assert_eq!(first["created"], true);
    assert_eq!(second["created"], true);
    assert_ne!(first["memory"]["id"], second["memory"]["id"]);
    let retry = write("v2", r#"{"place":"coast"}"#);
    assert_eq!(retry["created"], false);
    assert_eq!(retry["memory"]["id"], second["memory"]["id"]);
    assert_eq!(retry["content_matches"], true);
    let altered = write("v2", r#"{"place":"harbour"}"#);
    assert_eq!(altered["created"], false);
    assert_eq!(altered["content_matches"], false);
    assert_eq!(altered["memory"]["fields"]["place"], "coast");
    assert_eq!(altered["memory"]["version"], 1);
    assert_eq!(server.ok(&["stats"])["total"], 2);
}

#[test]
fn concurrent_agents_update_a_promise() {
    let server = TestServer::new();
    starter(&server, "commitments");
    let promise = server.ok(&[
        "write",
        "--type",
        "commitment",
        "Review the proposal",
        "--fields",
        r#"{"responsible":"person:me","beneficiary":"person:alex"}"#,
    ]);
    let id = promise["memory"]["id"].as_str().unwrap();
    // Two agents move the promise to version 3; a writer still holding version 2 is late.
    server.ok(&[
        "write",
        "--id",
        id,
        "--expected-version",
        "1",
        "--fields",
        r#"{"status":"waiting"}"#,
    ]);
    let done = server.ok(&[
        "write",
        "--id",
        id,
        "--expected-version",
        "2",
        "--fields",
        r#"{"status":"done"}"#,
    ]);
    assert_eq!(done["memory"]["version"], 3);
    let late = server.run(&[
        "write",
        "--id",
        id,
        "--expected-version",
        "2",
        "--fields",
        r#"{"due":"2027-01-08"}"#,
    ]);
    let error = fault(&late, 3, "conflict");
    assert_eq!(error["details"]["version"], 3, "{error}");
    assert_eq!(error["details"]["fields"]["status"], "done", "{error}");
    let read = &server.ok(&["get", id])["memories"][0];
    assert!(read["fields"].get("due").is_none(), "no partial edit");
    let history = server.ok(&["history", id]);
    let mut versions: Vec<_> = history["versions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["version"].as_i64().unwrap())
        .collect();
    versions.sort();
    assert_eq!(versions, [1, 2], "exactly one of each version");
}

#[test]
fn core_reference_keeps_our_summary_on_an_exact_place_match() {
    let server = TestServer::new();
    let place = r#"{"place":"Top shelf, second book"}"#;
    let write = |scope, title, fields| {
        server.ok(&[
            "write",
            "--scope",
            scope,
            "--type",
            "reference",
            "--summary",
            title,
            "--fields",
            fields,
        ])
    };
    let first = write("reading", "Field guide", place);
    let id = first["memory"]["id"].as_str().unwrap();
    assert_eq!(first["memory"]["kind"], "reference");
    assert!(first["memory"].get("text").is_none());
    assert_eq!(first["memory"]["fields"]["outdated"], false);
    let result = mcp_call(
        &server,
        "memory_write",
        serde_json::json!({"id":id,"text":"Use the checklist."}),
    );
    assert_ne!(result["isError"], true, "{result}");
    let updated = write("reading", "Revised field guide", place);
    assert_eq!(updated["memory"]["id"], id);
    assert_eq!(updated["memory"]["summary"], "Revised field guide");
    assert_eq!(updated["memory"]["text"], "Use the checklist.");
    assert_ne!(write("elsewhere", "Field guide", place)["memory"]["id"], id);
    for fields in [
        r#"{"place":"top shelf, second book"}"#,
        r#"{"place":"https://example.org/repo"}"#,
    ] {
        assert_ne!(write("reading", "Field guide", fields)["memory"]["id"], id);
    }
}

#[test]
fn writing_reference_text_keeps_an_implicit_title() {
    let server = TestServer::new();
    let reference = server.ok(&[
        "write",
        "--type",
        "reference",
        "--fields",
        r#"{"place":"Top shelf"}"#,
    ]);
    let id = reference["memory"]["id"].as_str().unwrap();
    let updated = server.ok(&["write", "--id", id, "Use the checklist."]);
    assert_eq!(updated["memory"]["summary"], reference["memory"]["summary"]);
    assert_eq!(updated["memory"]["text"], "Use the checklist.");
}

#[test]
fn a_bookmark_is_not_a_synchronized_task() {
    let server = TestServer::new();
    starter(&server, "commitments");
    let fields = r#"{"responsible":"person:me","beneficiary":"person:alex"}"#;
    let local = server.ok(&[
        "write",
        "--type",
        "commitment",
        "Fix the build",
        "--fields",
        fields,
        "--references",
        r#"[{"locator":"issue://tracker/12"}]"#,
    ]);
    let external = server.ok(&[
        "write",
        "--type",
        "commitment",
        "Fix the pipeline",
        "--fields",
        fields,
        "--references",
        r#"[{"locator":"issue://tracker/13"}]"#,
        "--authority",
        "external",
        "--authority-locator",
        "issue://tracker/13",
    ]);
    let get = |value: &serde_json::Value| {
        server.ok(&["get", value["memory"]["id"].as_str().unwrap()])["memories"][0].clone()
    };
    let (local, external) = (get(&local), get(&external));
    assert_eq!(local["authority"], "local");
    assert!(local.get("authority_locator").is_none());
    assert_eq!(external["authority"], "external");
    assert_eq!(external["authority_locator"], "issue://tracker/13");
    // An external claim names a locator that is among its references.
    let error = fault(
        &server.run(&[
            "write",
            "--type",
            "commitment",
            "x",
            "--fields",
            fields,
            "--authority",
            "external",
            "--authority-locator",
            "issue://tracker/99",
        ]),
        1,
        "invalid_argument",
    );
    assert!(
        error["message"].as_str().unwrap().contains("authority"),
        "{error}"
    );
}

// ─── Typed query and views (change simplify-knowledge-access) ────────────────

fn promise(server: &TestServer, scope: &str, who: &str, due: Option<&str>, status: &str) -> String {
    let mut fields = serde_json::json!({
        "responsible": "person:me", "beneficiary": who, "status": status,
    });
    if let Some(due) = due {
        fields["due"] = due.into();
    }
    let written = server.ok(&[
        "write",
        "--scope",
        scope,
        "--type",
        "commitment",
        "--fields",
        &fields.to_string(),
        &format!("Promise to {who} ({status})"),
    ]);
    written["memory"]["id"].as_str().unwrap().to_owned()
}

fn ids(result: &serde_json::Value) -> Vec<String> {
    result["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"].as_str().unwrap().to_owned())
        .collect()
}

/// Every page of `args` with `--limit 1`: the ids in order, and the number of pages.
fn pages(server: &TestServer, args: &[&str]) -> (Vec<String>, usize) {
    let (mut all, mut cursor, mut count) = (Vec::new(), None::<String>, 0);
    loop {
        let mut command: Vec<&str> = args.to_vec();
        command.extend(["--limit", "1"]);
        if let Some(cursor) = &cursor {
            command.extend(["--cursor", cursor]);
        }
        let page = server.ok(&command);
        count += 1;
        all.extend(ids(&page));
        match page["next_cursor"].as_str() {
            Some(next) => cursor = Some(next.to_owned()),
            None => return (all, count),
        }
        assert!(count < 20, "paging does not end");
    }
}

#[test]
fn a_deadline_list_is_complete() {
    let server = TestServer::new();
    starter(&server, "commitments");
    let a = promise(&server, "work", "person:alex", Some("2027-01-08"), "open");
    let b = promise(
        &server,
        "work",
        "person:alex",
        Some("2027-01-08"),
        "waiting",
    );
    let early = promise(&server, "work", "person:alex", Some("2027-01-02"), "open");
    let undated = promise(&server, "work", "person:alex", None, "open");
    promise(
        &server,
        "elsewhere",
        "person:alex",
        Some("2026-12-31"),
        "open",
    );
    let mut tied = [a.clone(), b.clone()];
    tied.sort();
    for (order, expected) in [
        (
            "due",
            vec![
                early.clone(),
                tied[0].clone(),
                tied[1].clone(),
                undated.clone(),
            ],
        ),
        (
            "due:desc",
            vec![
                tied[0].clone(),
                tied[1].clone(),
                early.clone(),
                undated.clone(),
            ],
        ),
    ] {
        let (found, count) = pages(
            &server,
            &[
                "query",
                "--scope",
                "work",
                "--type",
                "commitment",
                "--order-by",
                order,
            ],
        );
        assert_eq!(found, expected, "{order}");
        assert_eq!(count, 4, "the last page has no cursor: {order}");
    }
    let page = server.ok(&[
        "query",
        "--scope",
        "work",
        "--type",
        "commitment",
        "--order-by",
        "due",
    ]);
    let first = &page["items"][0];
    assert_eq!(first["scope"], "work");
    assert_eq!(first["version"], 1);
    assert_eq!(first["validation"]["status"], "complete");
}

#[test]
fn every_outstanding_promise_is_reachable() {
    let server = TestServer::new();
    starter(&server, "commitments");
    let open = promise(&server, "work", "person:alex", Some("2027-01-02"), "open");
    let waiting = promise(&server, "work", "person:alex", None, "waiting");
    promise(&server, "work", "person:alex", None, "done");
    promise(&server, "work", "person:sam", None, "open");
    // A record that misses a required field is incomplete but its tested fields are valid.
    let incomplete = server.ok(&[
        "write",
        "--scope",
        "work",
        "--type",
        "commitment",
        "--fields",
        r#"{"beneficiary":"person:alex","status":"open"}"#,
        "Promise without a responsible",
    ]);
    let incomplete = incomplete["memory"]["id"].as_str().unwrap().to_owned();
    server.ok(&["entity", "add", "person:alex"]);
    server.ok(&["entity", "alias", "person:alex", "person:al"]);
    let (found, _) = pages(
        &server,
        &[
            "query",
            "--scope",
            "work",
            "--type",
            "commitment",
            "--where",
            r#"{"field":"beneficiary","op":"eq","value":"person:al"}"#,
            "--where",
            r#"{"field":"status","op":"not_in","value":["done","cancelled"]}"#,
        ],
    );
    let mut expected = vec![open, waiting, incomplete];
    expected.sort();
    let mut found_sorted = found.clone();
    found_sorted.sort();
    assert_eq!(found_sorted, expected);
}

#[test]
fn invalid_filters_cannot_silently_broaden_results() {
    let server = TestServer::new();
    starter(&server, "commitments");
    promise(&server, "work", "person:alex", None, "open");
    for (condition, mentions) in [
        (r#"{"field":"colour","op":"eq","value":"red"}"#, "colour"),
        (r#"{"field":"due","op":"eq","value":"tomorrow"}"#, "due"),
        (r#"{"field":"status","op":"eq","value":"later"}"#, "status"),
        (r#"{"field":"status","op":"in","value":"open"}"#, "status"),
        (r#"{"field":"status","op":"like","value":"op"}"#, "like"),
    ] {
        let output = server.run(&[
            "query",
            "--scope",
            "work",
            "--type",
            "commitment",
            "--where",
            condition,
        ]);
        let error = fault(&output, 1, "invalid_argument");
        assert!(
            error["message"].as_str().unwrap().contains(mentions),
            "{error}"
        );
    }
    // Conditions need a type.
    fault(
        &server.run(&[
            "query",
            "--scope",
            "work",
            "--where",
            r#"{"field":"status","op":"eq","value":"open"}"#,
        ]),
        1,
        "invalid_argument",
    );
}

#[test]
fn incomplete_knowledge_is_reviewed_separately() {
    let server = TestServer::new();
    starter(&server, "commitments");
    let complete = promise(&server, "work", "person:alex", None, "open");
    let incomplete = server.ok(&[
        "write",
        "--scope",
        "work",
        "--type",
        "commitment",
        "--fields",
        r#"{"beneficiary":"person:alex"}"#,
        "Promise without a responsible",
    ]);
    let incomplete = incomplete["memory"]["id"].as_str().unwrap().to_owned();
    let plain = server.ok(&["write", "--scope", "work", "An ordinary note"]);
    let plain = plain["memory"]["id"].as_str().unwrap().to_owned();
    let found = server.ok(&["query", "--scope", "*", "--validation", "incomplete"]);
    assert_eq!(ids(&found), [incomplete]);
    assert!(
        !found["items"][0]["validation"]["issues"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        ids(&server.ok(&["query", "--scope", "*", "--validation", "untyped"])),
        [plain]
    );
    assert_eq!(
        ids(&server.ok(&["query", "--scope", "*", "--validation", "complete"])),
        [complete]
    );
}

#[test]
fn a_cursor_does_not_resume_a_different_question() {
    let server = TestServer::new();
    starter(&server, "commitments");
    promise(&server, "work", "person:alex", Some("2027-01-02"), "open");
    promise(&server, "work", "person:alex", Some("2027-01-03"), "open");
    promise(&server, "other", "person:alex", Some("2027-01-04"), "open");
    let base = [
        "query",
        "--scope",
        "work",
        "--type",
        "commitment",
        "--order-by",
        "due",
        "--limit",
        "1",
    ];
    let cursor = server.ok(&base)["next_cursor"].as_str().unwrap().to_owned();
    let tail = ["--limit", "1"];
    let different: [Vec<&str>; 4] = [
        [
            &[
                "query",
                "--scope",
                "work",
                "--type",
                "commitment",
                "--order-by",
                "due:desc",
            ][..],
            &tail,
        ]
        .concat(),
        [
            &[
                "query",
                "--scope",
                "other",
                "--type",
                "commitment",
                "--order-by",
                "due",
            ][..],
            &tail,
        ]
        .concat(),
        [
            &[
                "query",
                "--scope",
                "work",
                "--type",
                "commitment",
                "--order-by",
                "due",
                "--where",
                r#"{"field":"status","op":"eq","value":"open"}"#,
            ][..],
            &tail,
        ]
        .concat(),
        [
            &[
                "query",
                "--scope",
                "work",
                "--type",
                "commitment",
                "--order-by",
                "due",
                "--validation",
                "complete",
            ][..],
            &tail,
        ]
        .concat(),
    ];
    for mut command in different {
        command.extend(["--cursor", &cursor]);
        let error = fault(&server.run(&command), 1, "invalid_argument");
        assert!(
            error["message"].as_str().unwrap().contains("restart"),
            "{error}"
        );
    }
    // The same question accepts it.
    let mut same: Vec<&str> = base.to_vec();
    same.extend(["--cursor", &cursor]);
    assert_eq!(server.ok(&same)["items"].as_array().unwrap().len(), 1);
    // A changed type revision (the package is applied again with a new description) is refused.
    let file = format!(
        "{}/docs/packages/commitments.toml",
        env!("CARGO_MANIFEST_DIR")
    );
    let mut definition: serde_json::Value =
        memi::package_file::load(std::path::Path::new(&file)).unwrap();
    definition["description"] = "Promises, revised".into();
    let revised = server.home.path().join("revised.json");
    std::fs::write(&revised, definition.to_string()).unwrap();
    server.ok(&["package", "apply", "--in", revised.to_str().unwrap()]);
    let error = fault(&server.run(&same), 1, "invalid_argument");
    assert!(
        error["message"].as_str().unwrap().contains("restart"),
        "{error}"
    );
}

#[test]
fn one_view_serves_every_participant() {
    let server = TestServer::new();
    starter(&server, "commitments");
    promise(&server, "work", "person:alex", Some("2027-01-02"), "open");
    promise(&server, "work", "person:alex", None, "waiting");
    promise(&server, "work", "person:alex", None, "done");
    server.ok(&[
        "write",
        "--scope",
        "work",
        "--type",
        "commitment",
        "--fields",
        r#"{"responsible":"person:me","beneficiary":"org:acme","due":"2027-02-01"}"#,
        "For the bot",
    ]);
    for who in ["person:alex", "org:acme"] {
        let view = server.ok(&[
            "query",
            "--scope",
            "work",
            "--view",
            "commitments.by-person",
            "--parameters",
            &serde_json::json!({"person": who}).to_string(),
        ]);
        let direct = server.ok(&[
            "query",
            "--scope",
            "work",
            "--type",
            "commitment",
            "--order-by",
            "due",
            "--where",
            &serde_json::json!({"field":"beneficiary","op":"eq","value":who}).to_string(),
            "--where",
            r#"{"field":"status","op":"in","value":["open","waiting"]}"#,
        ]);
        assert_eq!(view["items"], direct["items"], "{who}");
        assert_eq!(view["view"]["name"], "commitments.by-person");
        assert_eq!(view["view"]["version"], 1);
        assert_eq!(view["searched_scopes"], direct["searched_scopes"]);
    }
}

#[test]
fn a_view_cannot_be_rewritten_by_its_caller() {
    let server = TestServer::new();
    starter(&server, "commitments");
    promise(&server, "work", "person:alex", None, "open");
    let view = [
        "query",
        "--scope",
        "work",
        "--view",
        "commitments.by-person",
    ];
    for extra in [
        &[][..],
        &[
            "--parameters",
            r#"{"person":"person:alex","status":"done"}"#,
        ],
        &["--parameters", r#"{"person":"not an entity"}"#],
        &["--parameters", r#"{"person":7}"#],
        &[
            "--parameters",
            r#"{"person":"person:alex"}"#,
            "--where",
            r#"{"field":"status","op":"eq","value":"done"}"#,
        ],
        &[
            "--parameters",
            r#"{"person":"person:alex"}"#,
            "--type",
            "commitment",
        ],
        &[
            "--parameters",
            r#"{"person":"person:alex"}"#,
            "--order-by",
            "due:desc",
        ],
        &[
            "--parameters",
            r#"{"person":"person:alex"}"#,
            "--state",
            "forgotten",
        ],
    ] {
        let mut command: Vec<&str> = view.to_vec();
        command.extend_from_slice(extra);
        fault(&server.run(&command), 1, "invalid_argument");
    }
    // A parameter in a field position is a definition error and never activates.
    let mut definition: serde_json::Value =
        memi::package_file::load(std::path::Path::new(&format!(
            "{}/docs/packages/commitments.toml",
            env!("CARGO_MANIFEST_DIR")
        )))
        .unwrap();
    definition["views"]["by-person"]["query"]["where"][0]["field"] =
        serde_json::json!({"param":"person"});
    let file = server.home.path().join("bad.json");
    std::fs::write(&file, definition.to_string()).unwrap();
    fault(
        &server.run(&["package", "apply", "--in", file.to_str().unwrap()]),
        1,
        "invalid_argument",
    );
    // Scopes and paging remain the overrides.
    server.ok(&[
        "query",
        "--scope",
        "work",
        "--view",
        "commitments.by-person",
        "--parameters",
        r#"{"person":"person:alex"}"#,
        "--limit",
        "1",
    ]);
}

#[test]
fn package_bindings_constrain_a_view() {
    let server = TestServer::new();
    let file = format!(
        "{}/docs/packages/commitments.toml",
        env!("CARGO_MANIFEST_DIR")
    );
    server.ok(&["package", "apply", "--in", &file]);
    server.ok(&["package", "bind", "commitments", "work:*"]);
    let bound = promise(&server, "work:a", "person:alex", None, "open");
    server.ok(&["write", "--scope", "play:b", "An unbound note"]);
    let parameters = r#"{"person":"person:alex"}"#;
    let found = server.ok(&[
        "query",
        "--scope",
        "*",
        "--view",
        "commitments.by-person",
        "--parameters",
        parameters,
    ]);
    assert_eq!(found["searched_scopes"], serde_json::json!(["work:a"]));
    assert_eq!(ids(&found), [bound]);
    // An empty intersection neither falls back nor reveals the definition.
    let none = |name| {
        fault(
            &server.run(&[
                "query",
                "--scope",
                "play:*",
                "--view",
                name,
                "--parameters",
                r#"{"unknown":true}"#,
            ]),
            3,
            "not_found",
        )
    };
    assert_eq!(
        none("commitments.by-person")
            .to_string()
            .replace("commitments.by-person", "commitments.missing"),
        none("commitments.missing").to_string()
    );
}

#[test]
fn a_type_is_looked_up_in_the_searched_scopes() {
    let server = TestServer::new();
    let file = format!(
        "{}/docs/packages/commitments.toml",
        env!("CARGO_MANIFEST_DIR")
    );
    server.ok(&["package", "apply", "--in", &file]);
    server.ok(&["package", "bind", "commitments", "work:*"]);
    server.ok(&["write", "--scope", "play:b", "A note"]);
    promise(&server, "work:a", "person:alex", None, "open");
    let error = fault(
        &server.run(&["query", "--scope", "play:b", "--type", "commitment"]),
        1,
        "invalid_argument",
    );
    assert!(
        error["message"].as_str().unwrap().contains("not active"),
        "{error}"
    );
    assert_eq!(
        ids(&server.ok(&["query", "--scope", "work:*", "--type", "commitment"])).len(),
        1
    );
}
