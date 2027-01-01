//! memory-graph scenarios (milestone V2: entities as nodes).

mod support;

#[path = "support/mcp_client.rs"]
mod mcp_client;

use std::fs;

use serde_json::{Value, json};
use support::server::{TestHome, TestServer, fault};

const FULL: &str = "01abcdef-0000-4000-8000-000000000001";

/// A small software vocabulary with the types the graph scenarios name.
fn software() -> Value {
    json!({
        "name": "software",
        "description": "Software work",
        "entities": [
            {"name": "mr", "pattern": "^[a-z0-9][a-z0-9._-]*![0-9]+$", "case": "lower",
             "description": "Merge request", "examples": ["webapp!61"]},
            {"name": "pr", "pattern": "^[a-z0-9][a-z0-9._-]*#[0-9]+$", "case": "lower",
             "description": "Pull request", "examples": ["webapp#1"]},
            {"name": "service", "case": "lower", "description": "A service", "examples": []},
            {"name": "session",
             "pattern": "^01[0-9a-f]{6}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$",
             "case": "lower", "description": "An agent session ID", "examples": []}
        ],
        "relations": [
            {"name": "stacked_on", "from": ["mr"], "to": ["mr"],
             "description": "Source is stacked on target"},
            {"name": "worked_on", "from": ["session", "person"], "to": ["entity", "memory"],
             "description": "The source worked on the thing, in a role",
             "roles": ["operator", "worker", "reviewer"]}
        ]
    })
}

fn restricted(home: &TestHome) {
    fs::write(
        home.path().join("config.toml"),
        "[policy]\nallowed_scopes = ['work:*']\n",
    )
    .unwrap();
}

fn ids(values: &Value, key: &str) -> Vec<String> {
    let mut ids = values[key]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["id"].as_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    ids.sort();
    ids
}

/// A vocabulary with the D11 session type, for alias scenarios.
fn agents() -> Value {
    json!({
        "name": "agents",
        "description": "Agent work",
        "entities": [
            {"name": "session",
             "pattern": "^01[0-9a-f]{6}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$",
             "case": "lower", "description": "An agent session ID", "examples": []}
        ],
        "relations": []
    })
}

fn apply_and_bind(server: &TestServer, definition: &Value, pattern: &str) {
    let name = definition["name"].as_str().unwrap();
    let file = server.home.path().join(format!("{name}.json"));
    fs::write(&file, definition.to_string()).unwrap();
    server.ok(&["package", "apply", "--in", file.to_str().unwrap()]);
    server.ok(&["package", "bind", name, pattern]);
}

fn remember(server: &TestServer, args: &[&str]) -> Value {
    let mut all = vec!["write"];
    all.extend_from_slice(args);
    server.ok(&all)["memory"].clone()
}

// ─── Entities (task 5.1) ─────────────────────────────────────────────────────

#[test]
fn one_entity_across_scopes() {
    let server = TestServer::new();
    remember(
        &server,
        &["--scope", "home:a", "--entity", "person:alex", "x"],
    );
    remember(
        &server,
        &["--scope", "work:a", "--entity", "person:Alex", "y"],
    );
    let entity = server.ok(&["entity", "show", "person:alex"]);
    assert_eq!(entity["key"], "person:alex");
    assert_eq!(entity["memories"], 2);
    let id = entity["id"].as_str().unwrap();
    assert_eq!(id.len(), 36, "{id}");
    let listed = server.ok(&["entity", "list"]);
    assert_eq!(listed["entities"].as_array().unwrap().len(), 1, "{listed}");
    assert_eq!(listed["entities"][0]["id"], id);
}

#[test]
fn persisted_privacy_keeps_shared_and_independently_described_entities() {
    let server = TestServer::new();
    let public = remember(
        &server,
        &[
            "--scope",
            "visible",
            "--entity",
            "person:shared",
            "visible fixture",
        ],
    );
    let hidden = remember(
        &server,
        &[
            "--scope",
            "hidden",
            "--entity",
            "person:shared",
            "--entity",
            "person:omitted",
            "--entity",
            "person:curated",
            "hidden fixture",
        ],
    );
    server.ok(&[
        "entity",
        "add",
        "person:curated",
        "--name",
        "Independent fixture",
    ]);
    server.ok(&[
        "maintenance",
        "describe-scope",
        "hidden",
        "--privacy",
        "private",
    ]);
    let list = server.ok(&["entity", "list"]);
    let rows = list["entities"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    for (key, count) in [("person:shared", 1), ("person:curated", 0)] {
        assert_eq!(
            rows.iter().find(|row| row["key"] == key).unwrap()["memories"],
            count
        );
    }
    let graph = server.ok(&["graph", "person:shared"]);
    assert!(graph.to_string().contains(public["id"].as_str().unwrap()));
    assert!(!graph.to_string().contains(hidden["id"].as_str().unwrap()));
    let exact = server.ok(&["graph", "person:shared", "--scope", "hidden"]);
    assert!(exact.to_string().contains(hidden["id"].as_str().unwrap()));
    assert!(!exact.to_string().contains(public["id"].as_str().unwrap()));
    let changed = server.ok(&["entity", "add", "person:shared", "--name", "Shared fixture"]);
    assert_eq!(changed["entity"]["memories"], 1, "{changed}");
    let curated = server.ok(&["entity", "show", "person:curated"]);
    assert_eq!(curated["name"], "Independent fixture");
    assert_eq!(curated["memories"], 0);
    let exact = server.ok(&[
        "entity",
        "list",
        "--scope",
        "hidden",
        "--match",
        "person:omitted",
    ]);
    assert_eq!(exact["entities"][0]["memories"], 1);
}

#[test]
fn first_write_creates_the_entity() {
    let server = TestServer::new();
    fault(
        &server.run(&["entity", "show", "person:ana"]),
        3,
        "not_found",
    );
    remember(&server, &["--entity", "person:ana", "x"]);
    let entity = server.ok(&["entity", "show", "person:ana"]);
    assert_eq!(entity["memories"], 1);
    assert_eq!(entity["name"], Value::Null);
    assert_eq!(entity["aliases"], json!([]));
    assert_eq!(entity["curated"], false);
}

#[test]
fn alias_resolves_to_the_canonical_key() {
    let server = TestServer::new();
    apply_and_bind(&server, &agents(), "*");
    let full = format!("session:{FULL}");
    remember(&server, &["--entity", &full, "first"]);
    server.ok(&["entity", "alias", &full, "session:01abcdef"]);
    let memory = remember(&server, &["--entity", "session:01ABCDEF", "x"]);
    assert_eq!(memory["entities"], json!([full]));
    assert_eq!(server.ok(&["entity", "show", &full])["memories"], 2);
    // The alias also finds the entity.
    assert_eq!(
        server.ok(&["entity", "show", "session:01abcdef"])["key"],
        full
    );
}

#[test]
fn unreferenced_entity_is_removed() {
    let server = TestServer::new();
    let memory = remember(&server, &["--entity", "person:ana", "x"]);
    let id = memory["id"].as_str().unwrap();
    server.ok(&["write", "--id", id, "--entity", "person:bo"]);
    fault(
        &server.run(&["entity", "show", "person:ana"]),
        3,
        "not_found",
    );
    assert_eq!(server.ok(&["entity", "show", "person:bo"])["memories"], 1);
    // A curated entity stays when its last memory goes.
    server.ok(&["entity", "set", "person:bo", "--name", "Bo"]);
    server.ok(&["write", "--id", id, "--entity", "person:cy"]);
    let bo = server.ok(&["entity", "show", "person:bo"]);
    assert_eq!(
        (bo["name"].clone(), bo["memories"].clone()),
        (json!("Bo"), json!(0))
    );
}

/// D13: `entity remove` of a curated entity that nothing references deletes it, also when it
/// had aliases (whose removal re-resolves the store first).
#[test]
fn removing_an_aliased_unreferenced_entity_deletes_it() {
    let server = TestServer::new();
    server.ok(&["entity", "add", "host:node9", "--name", "Spare"]);
    server.ok(&["entity", "alias", "host:node9", "host:n9"]);
    let removed = server.ok(&["entity", "remove", "host:node9"]);
    assert_eq!(
        (removed["changed"].clone(), removed["deleted"].clone()),
        (json!(true), json!(true)),
        "{removed}"
    );
    fault(
        &server.run(&["entity", "show", "host:node9"]),
        3,
        "not_found",
    );
}

/// D13: re-resolution on bind. A string written before its type was bound gets its entity
/// when the binding is made, and loses it when the binding goes.
#[test]
fn binding_re_resolves_stored_strings() {
    let server = TestServer::new();
    let full = format!("session:{FULL}");
    let file = server.home.path().join("agents.json");
    fs::write(&file, agents().to_string()).unwrap();
    server.ok(&["package", "apply", "--in", file.to_str().unwrap()]);
    server.ok(&["package", "bind", "agents", "project:a"]);
    remember(&server, &["--scope", "project:a", "--entity", &full, "x"]);
    assert_eq!(server.ok(&["entity", "show", &full])["memories"], 1);
    server.ok(&["package", "bind", "agents", "project:*"]);
    server.ok(&["package", "unbind", "agents", "project:a"]);
    assert_eq!(server.ok(&["entity", "show", &full])["memories"], 1);
}

// ─── Entity group (task 5.2) ─────────────────────────────────────────────────

#[test]
fn conflicting_alias_is_refused() {
    let server = TestServer::new();
    remember(&server, &["--entity", "host:node1", "x"]);
    remember(&server, &["--entity", "host:node2", "y"]);
    let error = fault(
        &server.run(&["entity", "alias", "host:node2", "host:node1"]),
        1,
        "invalid_argument",
    );
    assert!(
        error["message"].as_str().unwrap().contains("host:node1"),
        "{error}"
    );
    assert_eq!(
        server.ok(&["entity", "show", "host:node2"])["aliases"],
        json!([])
    );
    // An alias already held by another entity of the type is refused too.
    server.ok(&["entity", "alias", "host:node1", "host:n1"]);
    fault(
        &server.run(&["entity", "alias", "host:node2", "host:N1"]),
        1,
        "invalid_argument",
    );
}

#[tokio::test]
async fn match_finds_an_entity_by_alias() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    remember(&server, &["--entity", "host:node1", "x"]);
    remember(&server, &["--entity", "host:node2", "y"]);
    server.ok(&["entity", "set", "host:node1", "--name", "Node1 laptop"]);
    server.ok(&["entity", "alias", "host:node1", "host:node1.local"]);
    let client = mcp_client::connect(&server.home, "/mcp/admin").await;
    let result = mcp_client::call(
        &client,
        "memory_entity",
        json!({"action":"list","match":"LOCAL"}),
    )
    .await;
    assert_ne!(result.is_error, Some(true), "{result:?}");
    let tool = result.structured_content.unwrap();
    let cli = server.ok(&["entity", "list", "--match", "LOCAL"]);
    let mut without_ok = cli.clone();
    without_ok.as_object_mut().unwrap().remove("ok");
    let mut tool_without_ok = tool.clone();
    tool_without_ok.as_object_mut().unwrap().remove("ok");
    assert_eq!(tool_without_ok, without_ok);
    let entities = cli["entities"].as_array().unwrap();
    assert_eq!(entities.len(), 1, "{cli}");
    assert_eq!(entities[0]["key"], "host:node1");
    assert_eq!(entities[0]["name"], "Node1 laptop");
    assert_eq!(entities[0]["aliases"], json!(["host:node1.local"]));
    mcp_client::cancel(client).await;
}

#[test]
fn entity_counts_honour_the_policy() {
    let home = TestHome::new();
    {
        let server = TestServer::start(home.clone(), &[], &[]);
        remember(
            &server,
            &["--scope", "work:a", "--entity", "person:alex", "x"],
        );
        remember(
            &server,
            &["--scope", "home:a", "--entity", "person:alex", "y"],
        );
        assert_eq!(server.ok(&["entity", "show", "person:alex"])["memories"], 2);
    }
    restricted(&home);
    let server = TestServer::start(home, &[], &[]);
    assert_eq!(server.ok(&["entity", "show", "person:alex"])["memories"], 1);
    let listed = server.ok(&["entity", "list"]);
    assert_eq!(listed["entities"][0]["memories"], 1, "{listed}");
}

#[test]
fn entity_from_a_disallowed_scope_stays_hidden() {
    let run = |with_hidden: bool| {
        let home = TestHome::new();
        {
            let server = TestServer::start(home.clone(), &[], &[]);
            remember(
                &server,
                &["--scope", "work:a", "--entity", "person:alex", "x"],
            );
            if with_hidden {
                remember(
                    &server,
                    &["--scope", "home:a", "--entity", "person:ana", "y"],
                );
            }
        }
        restricted(&home);
        let server = TestServer::start(home, &[], &[]);
        let shown = fault(
            &server.run(&["entity", "show", "person:ana"]),
            3,
            "not_found",
        );
        let listed = server.ok(&["entity", "list", "--match", "ana"]);
        assert_eq!(listed["entities"], json!([]), "{listed}");
        (shown["message"].clone(), listed)
    };
    assert_eq!(run(true), run(false));
}

// ─── Entity filters (task 7.1) ───────────────────────────────────────────────

fn recall(server: &TestServer, args: &[&str]) -> Value {
    let mut all = vec!["recall"];
    all.extend_from_slice(args);
    server.ok(&all)
}

#[test]
fn an_entity_bridges_different_wording() {
    let server = TestServer::new();
    let manual = remember(
        &server,
        &["--scope", "ops", "--entity", "host:node1", "Service manual"],
    );
    server.ok(&["entity", "alias", "host:node1", "host:node1.local"]);
    let event = remember(
        &server,
        &[
            "--scope",
            "maintenance",
            "--entity",
            "host:node1.local",
            "Replaced PSU",
        ],
    );
    assert_eq!(event["entities"], json!(["host:node1"]));
    let direct = recall(
        &server,
        &[
            "--scope",
            "ops",
            "--scope",
            "maintenance",
            "--no-touch",
            "--mode",
            "keyword",
            "--limit",
            "1",
            "service manual",
        ],
    );
    assert_eq!(ids(&direct, "results"), [manual["id"].as_str().unwrap()]);
    assert_eq!(direct["results"][0]["neighbours"]["total"], 0);
    let follow_up = recall(&server, &["--mode", "keyword", "host:node1"]);
    assert!(has_entity_match(&follow_up, &event["id"], 2));
    let mut related = recall(
        &server,
        &[
            "--scope",
            "ops",
            "--scope",
            "maintenance",
            "--no-touch",
            "--mode",
            "keyword",
            "--limit",
            "1",
            "--related",
            "service manual",
        ],
    );
    let row = related["results"][0].as_object_mut().unwrap();
    assert_eq!(
        row.remove("leads").unwrap(),
        json!([{"id":event["id"], "scope":"maintenance", "via":"entity", "entity":"host:node1"}])
    );
    assert_eq!(row.remove("leads_truncated").unwrap(), false);
    assert_eq!(direct, related);
}

#[test]
fn many_paths_do_not_flood_the_answer() {
    let server = TestServer::new();
    let entities = ["--entity", "host:node1", "--entity", "project:demo"];
    let seed = |text: &str| {
        remember(
            &server,
            &entities.into_iter().chain([text]).collect::<Vec<_>>(),
        )["id"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let hit = seed("Service manual");
    let linked = seed("Replacement power supply");
    server.ok(&["link", "add", &hit, &linked, "--relation", "depends_on"]);
    let others = (0..6)
        .map(|i| seed(&format!("Unrelated milestone {i}")))
        .collect::<Vec<_>>();
    let result = recall(
        &server,
        &[
            "--mode",
            "keyword",
            "--limit",
            "1",
            "--related",
            "service manual",
        ],
    );
    let row = &result["results"][0];
    assert_eq!(row["id"], hit);
    assert_eq!(
        row["leads"][0],
        json!({"id":linked,"scope":"global","via":"relation","relation":"depends_on","direction":"out"})
    );
    let ids = row["leads"]
        .as_array()
        .unwrap()
        .iter()
        .skip(1)
        .map(|lead| lead["id"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(ids, others.iter().rev().take(4).collect::<Vec<_>>());
    assert_eq!(row["leads_truncated"], true);
}

#[test]
fn hidden_or_expired_evidence_cannot_influence_a_suggestion() {
    let home = TestHome::new();
    let mut server = TestServer::start(home.clone(), &[], &[]);
    let seed = |scope, text| {
        remember(&server, &["--scope", scope, text])["id"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let hit = seed("work:a", "Service manual");
    let hidden = seed("home:a", "Private note");
    let excluded = seed("work:b", "Other project note");
    let forgotten = seed("work:a", "Discarded note");
    let ended = seed("work:a", "Old note");
    let future = seed("work:a", "Upcoming note");
    let supported = seed("work:a", "Public note");
    let source = seed("work:a", "Original experiment");
    let insight = server.ok(&[
        "maintenance",
        "consolidate",
        "--source",
        &source,
        "--summary",
        "Generalization",
        "--insight",
        "Generalization",
    ]);
    let insight = insight["memory"]["id"].as_str().unwrap();
    let probe = |server: &TestServer| {
        let result = recall(
            server,
            &[
                "--scope",
                "work:a",
                "--no-touch",
                "--mode",
                "keyword",
                "--related",
                "service manual",
            ],
        );
        let row = &result["results"][0];
        assert_eq!(row["id"], hit);
        (
            row["leads"].clone(),
            row["leads_truncated"].clone(),
            result["warnings"].clone(),
        )
    };
    let before = probe(&server);
    for (from, to, suffix) in [
        (&*hit, &*hidden, vec![]),
        (&*hit, &*excluded, vec![]),
        (&*hit, &*forgotten, vec![]),
        (&*hit, &*ended, vec!["--until", "2000-01-01"]),
        (&*future, &*hit, vec!["--since", "2999-01-01"]),
        (insight, &*hit, vec![]),
        (&*hit, &*supported, vec!["--evidence", &*hidden]),
    ] {
        let mut args = vec!["link", "add", from, to, "--relation", "contradicts"];
        args.extend(suffix);
        server.ok(&args);
    }
    server.ok(&["maintenance", "forget", &forgotten]);
    server.ok(&["maintenance", "invalidate", &source]);
    assert_eq!(before, probe(&server));
    assert!(server.stop().success());
    restricted(&home);
    let server = TestServer::start(home, &[], &[]);
    assert_eq!(before, probe(&server));
}

#[test]
fn type_embedding_exclusion_keeps_explicit_links() {
    let server = TestServer::new();
    let file = server.home.path().join("embed.toml");
    std::fs::write(&file, "name = 'samples'\ndescription = 'Synthetic'\n[types.sample_note]\nkind = 'note'\ndescription = 'Sample'\nbehavior = 'record'\nembed = false\n").unwrap();
    server.ok(&["package", "apply", "--in", file.to_str().unwrap()]);
    server.ok(&["package", "bind", "samples", "*"]);
    let source = remember(&server, &["--type", "sample_note", "Synthetic receipt"]);
    let target = remember(&server, &["Unrelated fixture"]);
    let from = source["id"].as_str().unwrap();
    let to = target["id"].as_str().unwrap();
    assert_eq!(source["embedding"]["reason"], "type");
    server.ok(&["link", "add", from, to, "--relation", "elaborates"]);
    let got = server.ok(&["get", from]);
    assert!(got.to_string().contains(to), "{got}");
}

#[test]
fn recall_warns_on_incoming_amendments_within_its_filters() {
    let server = TestServer::new();
    let rule = remember(&server, &["--kind", "procedure", "Release procedure"]);
    let exception = remember(&server, &["--kind", "fact", "Weekend hotfix"]);
    let rule_id = rule["id"].as_str().unwrap();
    let exception_id = exception["id"].as_str().unwrap();
    server.ok(&[
        "link",
        "add",
        exception_id,
        rule_id,
        "--relation",
        "elaborates",
    ]);
    let result = recall(&server, &["--mode", "keyword", "release procedure"]);
    assert_eq!(result["warnings"][0]["from"], exception_id);
    assert_eq!(result["warnings"][0]["to"], rule_id);
    assert_eq!(result["warnings"][0]["relation"], "elaborates");
    assert!(result["results"][0].get("leads").is_none());
    let filtered = recall(
        &server,
        &[
            "--mode",
            "keyword",
            "--kind",
            "procedure",
            "--related",
            "release procedure",
        ],
    );
    assert_eq!(filtered["warnings"], json!([]));
    assert_eq!(filtered["results"][0]["leads"], json!([]));
    let outgoing = recall(&server, &["--mode", "keyword", "weekend hotfix"]);
    assert_eq!(outgoing["warnings"], json!([]));
}

#[cfg(feature = "test-hooks")]
#[test]
fn relationship_validity_compares_instants_not_offset_spellings() {
    let server = TestServer::start(
        TestHome::new(),
        &[],
        &[("MEMI_TEST_NOW", "2026-12-13T10:00:00Z")],
    );
    let hit = remember(&server, &["Service manual"]);
    let hit = hit["id"].as_str().unwrap();
    let mut active = None;
    for (text, flag, bound) in [
        ("Active exception", "--since", "2026-12-13T10:30:00+01:00"),
        ("Future exception", "--since", "2026-12-13T09:30:00-01:00"),
        ("Ended exception", "--until", "2026-12-13T10:30:00+01:00"),
        ("Just ended exception", "--until", "2026-12-13T10:00:00Z"),
    ] {
        let other = remember(&server, &[text]);
        let id = other["id"].as_str().unwrap();
        server.ok(&[
            "link",
            "add",
            id,
            hit,
            "--relation",
            "elaborates",
            flag,
            bound,
        ]);
        if text == "Active exception" {
            active = Some(other["id"].clone());
        }
    }
    let active = active.unwrap();
    let result = recall(
        &server,
        &["--mode", "keyword", "--related", "service manual"],
    );
    assert_eq!(result["warnings"].as_array().unwrap().len(), 1);
    assert_eq!(result["warnings"][0]["from"], active);
    assert_eq!(result["results"][0]["leads"].as_array().unwrap().len(), 1);
    assert_eq!(result["results"][0]["leads"][0]["id"], active);
}

#[test]
fn short_id_filter_matches_through_an_alias() {
    let server = TestServer::new();
    apply_and_bind(&server, &software(), "*");
    let full = format!("session:{FULL}");
    let memory = remember(&server, &["--entity", &full, "x marks the spot"]);
    remember(&server, &["x without the session"]);
    server.ok(&["entity", "alias", &full, "session:01abcdef"]);
    let results = recall(&server, &["--entity", "session:01abcdef", "x"]);
    let hits = results["results"].as_array().unwrap();
    assert_eq!(hits.len(), 1, "{results}");
    assert_eq!(hits[0]["id"], memory["id"]);
    assert!(
        hits[0]["matched_by"]
            .as_array()
            .unwrap()
            .contains(&json!("entity")),
        "{results}"
    );
}

#[test]
fn filters_no_longer_stem_keys() {
    let server = TestServer::new();
    apply_and_bind(&server, &software(), "*");
    remember(&server, &["--entity", "service:caches", "first"]);
    let second = remember(&server, &["--entity", "service:cache", "second"]);
    let listed = server.ok(&["query", "--entity", "service:cache"]);
    assert_eq!(
        ids(&listed, "items"),
        vec![second["id"].as_str().unwrap().to_owned()],
        "{listed}"
    );
    // Without a resolved entity, the fallback ignores case only.
    let listed = server.ok(&["query", "--entity", "SERVICE:Cache"]);
    assert_eq!(listed["items"].as_array().unwrap().len(), 1, "{listed}");
}

#[test]
fn entity_type_filter() {
    let server = TestServer::new();
    let mut definition = software();
    definition["entities"]
        .as_array_mut()
        .unwrap()
        .retain(|t| t["name"] != "mr");
    definition["relations"] = json!([]);
    apply_and_bind(&server, &definition, "*");
    let mut with_mr = software();
    with_mr["relations"] = json!([]);
    apply_and_bind(&server, &with_mr, "*");
    let pr = remember(&server, &["--entity", "pr:demo#1", "first"]);
    let mr = remember(&server, &["--entity", "mr:demo!2", "second"]);
    remember(&server, &["--entity", "person:alex", "third"]);
    let listed = server.ok(&["query", "--entity-type", "pr", "--entity-type", "mr"]);
    let mut expected = vec![
        pr["id"].as_str().unwrap().to_owned(),
        mr["id"].as_str().unwrap().to_owned(),
    ];
    expected.sort();
    assert_eq!(ids(&listed, "items"), expected, "{listed}");
}

// ─── Query recognition (task 7.2) ────────────────────────────────────────────

fn has_entity_match(results: &Value, id: &Value, top: usize) -> bool {
    results["results"]
        .as_array()
        .unwrap()
        .iter()
        .take(top)
        .any(|hit| {
            hit["id"] == *id
                && hit["matched_by"]
                    .as_array()
                    .unwrap()
                    .contains(&json!("entity"))
        })
}

#[test]
fn query_names_an_entity_with_or_without_its_type() {
    let server = TestServer::new();
    apply_and_bind(&server, &software(), "project:*");
    let session = format!("session:{FULL}");
    let event = remember(
        &server,
        &[
            "--scope",
            "project:webapp",
            "--kind",
            "event",
            "--entity",
            "pr:webapp#1286",
            "--entity",
            &session,
            "Review round finished",
        ],
    );
    for text in [
        "The session started late",
        "Another session ran tests",
        "Someone worked on the release notes",
        "webapp builds are slow",
        "webapp needs a new logo, worked out by design",
    ] {
        remember(&server, &["--scope", "project:webapp", text]);
    }
    for query in [
        "which session worked on webapp#1286",
        "which session worked on pr:webapp#1286",
    ] {
        let results = recall(&server, &["--scope", "project:webapp", query]);
        assert!(
            has_entity_match(&results, &event["id"], 3),
            "{query}: {results}"
        );
    }
}

#[test]
fn query_names_an_alias() {
    let server = TestServer::new();
    apply_and_bind(&server, &software(), "*");
    let full = format!("session:{FULL}");
    let memory = remember(&server, &["--entity", &full, "Deployment finished"]);
    remember(&server, &["Nothing related here"]);
    server.ok(&["entity", "alias", &full, "session:01abcdef"]);
    let results = recall(&server, &["what did 01abcdef do"]);
    assert!(has_entity_match(&results, &memory["id"], 10), "{results}");
}

// ─── Relations (task 10.1) ───────────────────────────────────────────────────

fn session() -> String {
    format!("session:{FULL}")
}

fn edges<'a>(graph: &'a Value, relation: &str) -> Vec<&'a Value> {
    graph["edges"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|edge| edge["relation"] == relation)
        .collect()
}

fn node_id(graph: &Value, key: &str) -> String {
    graph["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["key"] == key)
        .unwrap_or_else(|| panic!("no node {key} in {graph}"))["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[test]
fn role_qualifies_a_relation() {
    let server = TestServer::new();
    apply_and_bind(&server, &software(), "project:*");
    let session = session();
    for role in ["operator", "reviewer"] {
        let added = server.ok(&[
            "link",
            "add",
            &session,
            "pr:demo#1",
            "--relation",
            "worked_on",
            "--role",
            role,
            "--scope",
            "project:a",
        ]);
        assert_eq!(added["changed"], true, "{added}");
    }
    let graph = server.ok(&["graph", &session]);
    let worked = edges(&graph, "worked_on");
    let mut roles = worked
        .iter()
        .map(|edge| edge["role"].as_str().unwrap())
        .collect::<Vec<_>>();
    roles.sort();
    assert_eq!(roles, ["operator", "reviewer"], "{graph}");
    assert!(
        worked
            .iter()
            .all(|edge| edge["to"] == node_id(&graph, "pr:demo#1").as_str())
    );
}

#[test]
fn changed_values_conflict() {
    let server = TestServer::new();
    apply_and_bind(&server, &software(), "project:*");
    let add = |since: &str| {
        server.run(&[
            "link",
            "add",
            "mr:demo!2",
            "mr:demo!1",
            "--relation",
            "stacked_on",
            "--since",
            since,
            "--scope",
            "project:a",
        ])
    };
    assert!(add("2026-12-01").status.success());
    let again = support::server::ok(&add("2026-12-01"));
    assert_eq!(again["changed"], false, "{again}");
    let error = fault(&add("2026-12-02"), 3, "conflict");
    assert_eq!(error["details"]["since"], "2026-12-01", "{error}");
    let graph = server.ok(&["graph", "mr:demo!2"]);
    let stacked = edges(&graph, "stacked_on");
    assert_eq!(stacked.len(), 1, "{graph}");
    assert_eq!(stacked[0]["since"], "2026-12-01");
}

#[test]
fn persisted_privacy_keeps_a_known_root_without_opening_its_neighbours() {
    let server = TestServer::new();
    let visible = remember(&server, &["--scope", "public", "fixture visible"]);
    let hidden = remember(&server, &["--scope", "hidden", "fixture hidden"]);
    let peer = remember(&server, &["--scope", "hidden", "fixture hidden peer"]);
    let visible = visible["id"].as_str().unwrap();
    let hidden = hidden["id"].as_str().unwrap();
    let peer = peer["id"].as_str().unwrap();
    server.ok(&["link", "add", visible, hidden, "--relation", "related"]);
    server.ok(&["link", "add", hidden, peer, "--relation", "related"]);
    server.ok(&[
        "maintenance",
        "describe-scope",
        "hidden",
        "--privacy",
        "private",
    ]);

    let result = server.ok(&["get", visible]);
    assert_eq!(result["memories"][0]["links"]["outgoing"], json!([]));
    let result = server.ok(&["get", hidden]);
    assert_eq!(result["memories"][0]["id"], hidden);
    assert!(!result.to_string().contains(peer));
    let result = server.ok(&["graph", hidden]);
    assert_eq!(result["nodes"][0]["id"], hidden);
    assert!(!result.to_string().contains(peer));
    let result = server.ok(&["graph", hidden, "--scope", "hidden"]);
    assert!(result.to_string().contains(peer));

    let other = remember(&server, &["--scope", "public", "fixture other"]);
    let other = other["id"].as_str().unwrap();
    let link = ["link", "add", visible, other, "--relation", "related"];
    let mut with_evidence = link.to_vec();
    with_evidence.extend(["--evidence", peer]);
    server.ok(&with_evidence);
    for command in ["get", "graph"] {
        assert!(!server.ok(&[command, visible]).to_string().contains(peer));
        let elevated = server.ok(&[command, visible, "--privacy", "private"]);
        assert!(elevated.to_string().contains(peer));
    }
    let conflict = fault(&server.run(&link), 3, "conflict");
    assert!(!conflict.to_string().contains(peer));
}

#[test]
fn memory_gets_its_relations_to_things() {
    let server = TestServer::new();
    let m = remember(&server, &["the memory"]);
    let n = remember(&server, &["the other memory"]);
    let (m, n) = (m["id"].as_str().unwrap(), n["id"].as_str().unwrap());
    server.ok(&["link", "add", m, "person:alex", "--relation", "about"]);
    server.ok(&["link", "add", m, n, "--relation", "related"]);
    let got = &server.ok(&["get", m])["memories"][0];
    let links = got["links"]["outgoing"].as_array().unwrap();
    assert_eq!(links.len(), 1, "{got}");
    assert_eq!(links[0]["to"], n);
    assert_eq!(links[0]["relation"], "related");
    let entity = server.ok(&["entity", "show", "person:alex"]);
    let relations = got["relations"]["outgoing"].as_array().unwrap();
    assert_eq!(relations.len(), 1, "{got}");
    assert_eq!(relations[0]["relation"], "about");
    assert_eq!(relations[0]["entity"]["id"], entity["id"]);
    assert_eq!(relations[0]["entity"]["key"], "person:alex");
}

#[test]
fn work_history_is_written_and_read_back() {
    // Owner item 9: the documented software vocabulary, as shipped.
    let server = TestServer::new();
    let file = concat!(env!("CARGO_MANIFEST_DIR"), "/docs/packages/software.toml");
    server.ok(&["package", "apply", "--in", file]);
    server.ok(&["package", "bind", "software", "project:*"]);
    let session = session();
    let event = remember(
        &server,
        &[
            "--scope",
            "project:webapp",
            "--kind",
            "event",
            "Reviewed the release checklist",
        ],
    );
    let m = event["id"].as_str().unwrap();
    let link = |args: &[&str]| {
        let mut all = vec!["link", "add"];
        all.extend_from_slice(args);
        let added = server.ok(&all);
        assert_eq!(added["changed"], true, "{added}");
    };
    let pr = [
        session.as_str(),
        "pr:webapp#1286",
        "--relation",
        "worked_on",
        "--since",
        "2026-12-01",
        "--until",
        "2026-12-03",
        "--scope",
        "project:webapp",
        "--role",
    ];
    link(&[&pr[..], &["worker"]].concat());
    link(&[
        &session,
        m,
        "--relation",
        "worked_on",
        "--role",
        "reviewer",
        "--since",
        "2026-12-04",
    ]);
    link(&[&pr[..], &["operator"]].concat());
    let got = &server.ok(&["get", m])["memories"][0];
    let incoming = got["relations"]["incoming"].as_array().unwrap();
    assert_eq!(incoming.len(), 1, "{got}");
    assert_eq!(incoming[0]["relation"], "worked_on");
    assert_eq!(incoming[0]["role"], "reviewer");
    assert_eq!(incoming[0]["since"], "2026-12-04");
    assert_eq!(incoming[0]["entity"]["key"], session);
    let graph = server.ok(&["graph", &session]);
    let mut worked = edges(&graph, "worked_on")
        .into_iter()
        .map(|edge| {
            (
                edge["role"].as_str().unwrap().to_owned(),
                edge["since"].as_str().unwrap().to_owned(),
                edge["until"].as_str().map(str::to_owned),
            )
        })
        .collect::<Vec<_>>();
    worked.sort();
    assert_eq!(
        worked,
        [
            (
                "operator".into(),
                "2026-12-01".into(),
                Some("2026-12-03".into())
            ),
            ("reviewer".into(), "2026-12-04".into(), None),
            (
                "worker".into(),
                "2026-12-01".into(),
                Some("2026-12-03".into())
            ),
        ],
        "{graph}"
    );
}

// ─── Graph read (task 11.1) ──────────────────────────────────────────────────

#[test]
fn thing_to_thing_relation_with_validity_and_evidence() {
    let server = TestServer::new();
    apply_and_bind(&server, &software(), "project:*");
    let evidence = remember(&server, &["--scope", "project:a", "the stack was set up"]);
    let m = evidence["id"].as_str().unwrap();
    server.ok(&[
        "link",
        "add",
        "mr:demo!2",
        "mr:demo!1",
        "--relation",
        "stacked_on",
        "--since",
        "2026-12-01",
        "--evidence",
        m,
        "--scope",
        "project:a",
    ]);
    let graph = server.ok(&["graph", "mr:demo!2"]);
    let stacked = edges(&graph, "stacked_on");
    assert_eq!(stacked.len(), 1, "{graph}");
    assert_eq!(stacked[0]["from"], node_id(&graph, "mr:demo!2").as_str());
    assert_eq!(stacked[0]["to"], node_id(&graph, "mr:demo!1").as_str());
    assert_eq!(stacked[0]["since"], "2026-12-01");
    assert_eq!(stacked[0]["evidence"], m);
}

#[test]
fn hidden_relation_and_evidence() {
    let run = |with_hidden: bool| {
        let home = TestHome::new();
        {
            let server = TestServer::start(home.clone(), &[], &[]);
            let mut link = vec![
                "link",
                "add",
                "person:alex",
                "org:acme",
                "--relation",
                "member_of",
                "--scope",
                "work:a",
            ];
            let evidence;
            if with_hidden {
                evidence = remember(&server, &["--scope", "home:a", "evidence at home"]);
                link.extend(["--evidence", evidence["id"].as_str().unwrap()]);
                server.ok(&[
                    "link",
                    "add",
                    "person:alex",
                    "org:acme",
                    "--relation",
                    "related",
                    "--scope",
                    "home:a",
                ]);
            }
            server.ok(&link);
        }
        restricted(&home);
        let server = TestServer::start(home, &[], &[]);
        let mut graph = server.ok(&["graph", "person:alex"]);
        graph.as_object_mut().unwrap().remove("ok");
        // Entity IDs differ between the two stores; compare keys and relations.
        let keys = graph["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|node| {
                (
                    node["key"].clone(),
                    node["memories"].clone(),
                    node["relations"].clone(),
                )
            })
            .collect::<Vec<_>>();
        let edges = graph["edges"]
            .as_array()
            .unwrap()
            .iter()
            .map(|edge| {
                let mut edge = edge.clone();
                let object = edge.as_object_mut().unwrap();
                object.remove("from");
                object.remove("to");
                edge
            })
            .collect::<Vec<_>>();
        (keys, edges)
    };
    let with = run(true);
    assert_eq!(with, run(false));
    assert_eq!(
        with.1,
        [json!({"relation":"member_of","scope":"work:a"})],
        "{with:?}"
    );
}

/// DEV-19: a relation's identity includes its scope, so writes in an allowed scope give the
/// same results whether or not an equal relation exists in a disallowed scope.
#[test]
fn hidden_relation_does_not_change_a_write() {
    let run = |with_hidden: bool| {
        let home = TestHome::new();
        if with_hidden {
            let server = TestServer::start(home.clone(), &[], &[]);
            server.ok(&[
                "link",
                "add",
                "person:alex",
                "org:acme",
                "--relation",
                "related",
                "--since",
                "2026-01-01",
                "--scope",
                "home:a",
            ]);
        }
        restricted(&home);
        let server = TestServer::start(home.clone(), &[], &[]);
        let link = |verb: &str, since: Option<&str>| -> std::process::Output {
            let mut args = vec![
                "link",
                verb,
                "person:alex",
                "org:acme",
                "--relation",
                "related",
                "--scope",
                "work:a",
            ];
            if let Some(since) = since {
                args.extend(["--since", since]);
            }
            server.run(&args)
        };
        let ok = |output: std::process::Output| support::server::ok(&output);
        let mut results = vec![
            ok(link("add", Some("2026-02-01"))),
            ok(link("add", Some("2026-02-01"))),
            fault(&link("add", Some("2026-02-02")), 3, "conflict"),
        ];
        let graph = server.ok(&["graph", "person:alex"]);
        let related = edges(&graph, "related")
            .into_iter()
            .map(|edge| (edge["since"].clone(), edge["scope"].clone()))
            .collect::<Vec<_>>();
        results.push(ok(link("remove", None)));
        results.push(ok(link("remove", None)));
        drop(server);
        (results, related, home)
    };
    let (with, with_graph, home) = run(true);
    let (without, without_graph, _) = run(false);
    assert_eq!(with, without);
    assert_eq!(with_graph, without_graph);
    assert_eq!(with[0]["changed"], true, "{with:?}");
    assert_eq!(with[1]["changed"], false, "{with:?}");
    assert_eq!(with[2]["details"]["since"], "2026-02-01", "{with:?}");
    assert_eq!(with[2]["details"]["scope"], "work:a");
    assert_eq!(with_graph, [(json!("2026-02-01"), json!("work:a"))]);
    assert_eq!(with[3]["changed"], true, "{with:?}");
    assert_eq!(with[4]["changed"], false, "{with:?}");
    // The relation in the disallowed scope is untouched.
    fs::remove_file(home.path().join("config.toml")).unwrap();
    let server = TestServer::start(home, &[], &[]);
    let graph = server.ok(&["graph", "person:alex"]);
    let related = edges(&graph, "related");
    assert_eq!(related.len(), 1, "{graph}");
    assert_eq!(related[0]["since"], "2026-01-01");
    assert_eq!(related[0]["scope"], "home:a");
}

/// Two equal relations between things in different scopes are two edges for a session that
/// may read both, each with its scope.
#[test]
fn equal_relations_in_two_scopes_are_two_edges() {
    let server = TestServer::new();
    for scope in ["home:a", "work:a"] {
        let added = server.ok(&[
            "link",
            "add",
            "person:alex",
            "org:acme",
            "--relation",
            "related",
            "--scope",
            scope,
        ]);
        assert_eq!(added["changed"], true, "{added}");
    }
    let graph = server.ok(&["graph", "person:alex"]);
    let mut scopes = edges(&graph, "related")
        .iter()
        .map(|edge| edge["scope"].as_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    scopes.sort();
    assert_eq!(scopes, ["home:a", "work:a"], "{graph}");
    let graph = server.ok(&["graph", "person:alex", "--scope", "work:a"]);
    assert_eq!(edges(&graph, "related").len(), 1, "{graph}");
}

#[test]
fn depth_and_relation_filter() {
    let server = TestServer::new();
    apply_and_bind(&server, &software(), "project:*");
    for (from, to) in [("mr:demo!3", "mr:demo!2"), ("mr:demo!2", "mr:demo!1")] {
        server.ok(&[
            "link",
            "add",
            from,
            to,
            "--relation",
            "stacked_on",
            "--scope",
            "project:a",
        ]);
    }
    remember(
        &server,
        &["--scope", "project:a", "--entity", "mr:demo!1", "x"],
    );
    let graph = server.ok(&[
        "graph",
        "mr:demo!3",
        "--depth",
        "2",
        "--relation",
        "stacked_on",
    ]);
    let mut keys = graph["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|node| node["key"].as_str().unwrap())
        .collect::<Vec<_>>();
    keys.sort();
    assert_eq!(keys, ["mr:demo!1", "mr:demo!2", "mr:demo!3"], "{graph}");
    assert_eq!(edges(&graph, "stacked_on").len(), 2, "{graph}");
    assert_eq!(graph["edges"].as_array().unwrap().len(), 2, "{graph}");
    assert!(edges(&graph, "mentions").is_empty());
    // Without the filter the mention one hop further out is there.
    let all = server.ok(&["graph", "mr:demo!3", "--depth", "3"]);
    assert_eq!(edges(&all, "mentions").len(), 1, "{all}");
}

#[tokio::test]
async fn graph_start_node_carries_the_entity() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    remember(&server, &["--entity", "host:node1", "x"]);
    server.ok(&["entity", "set", "host:node1", "--name", "Node1 laptop"]);
    server.ok(&["entity", "alias", "host:node1", "host:node1.local"]);
    let client = mcp_client::connect(&server.home, "/mcp/admin").await;
    let result =
        mcp_client::call(&client, "memory_graph", json!({"node":"host:node1.local"})).await;
    assert_ne!(result.is_error, Some(true), "{result:?}");
    let mut tool = result.structured_content.unwrap();
    tool.as_object_mut().unwrap().remove("ok");
    let mut cli = server.ok(&["graph", "host:node1.local"]);
    cli.as_object_mut().unwrap().remove("ok");
    assert_eq!(tool, cli);
    let start = &cli["nodes"][0];
    assert_eq!(start["key"], "host:node1", "{cli}");
    assert_eq!(start["name"], "Node1 laptop");
    assert_eq!(start["aliases"], json!(["host:node1.local"]));
    assert_eq!(start["memories"], 1);
    mcp_client::cancel(client).await;
}

#[test]
fn graph_is_capped() {
    let server = TestServer::new();
    let mut script = String::new();
    for index in 0..150 {
        script.push_str(&format!("write --entity person:alex \"memory {index}\"\n"));
    }
    let file = server.home.path().join("many.txt");
    fs::write(&file, script).unwrap();
    let output = server.run(&["exec", "--in", file.to_str().unwrap()]);
    assert!(output.status.success(), "{output:?}");
    let graph = server.ok(&["graph", "person:alex"]);
    assert_eq!(graph["nodes"].as_array().unwrap().len(), 100, "{graph}");
    assert_eq!(graph["truncated"], true);
    assert_eq!(edges(&graph, "mentions").len(), 99);
}

#[cfg(feature = "lua")]
#[test]
fn lua_graph_preserves_bounds_in_a_narrower_scope() {
    let home = TestHome::new();
    fs::write(home.path().join("config.toml"), "[lua]\nenabled = true\n").unwrap();
    let server = TestServer::start(home, &[], &[]);
    let batch = server.home.path().join("many.txt");
    let script = (0..110)
        .map(|i| format!("write --scope visible --entity person:alex \"memory {i}\"\n"))
        .collect::<String>();
    fs::write(&batch, script).unwrap();
    let output = server.run(&["exec", "--in", batch.to_str().unwrap()]);
    assert!(output.status.success(), "{output:?}");
    let hidden = remember(
        &server,
        &[
            "--scope",
            "hidden",
            "--entity",
            "person:alex",
            "hidden evidence",
        ],
    );
    let source = server.home.path().join("graph.lua");
    fs::write(&source, "assert(not pcall(memi.get, args.hidden)); return memi.graph({node='person:alex',depth=2,scopes={'*'}})").unwrap();
    let result = server.ok(&[
        "--scope",
        "visible",
        "lua",
        "eval",
        "--in",
        source.to_str().unwrap(),
        "--parameters",
        &json!({"hidden":hidden["id"]}).to_string(),
        "--max-answer-bytes",
        "65536",
    ]);
    let graph = &result["value"];
    assert_eq!(graph["nodes"].as_array().unwrap().len(), 100);
    assert_eq!(graph["truncated"], true);
    assert_eq!(edges(graph, "mentions").len(), 99);
    assert!(!graph.to_string().contains(hidden["id"].as_str().unwrap()));
}

#[test]
fn graph_has_live_neighbours_first() {
    let server = TestServer::new();
    let write = |count: usize, text: &str| {
        let lines: String = (0..count)
            .map(|n| format!("write --entity person:alex \"{text} {n}\"\n"))
            .collect();
        let file = server.home.path().join("many.txt");
        fs::write(&file, lines).unwrap();
        let output = server.run(&["exec", "--in", file.to_str().unwrap()]);
        assert!(output.status.success(), "{output:?}");
    };
    write(60, "current");
    write(90, "past");
    let mut cursor: Option<String> = None;
    let mut past = Vec::new();
    loop {
        let mut args = vec!["query", "--text-contains", "past", "--limit", "100"];
        if let Some(cursor) = &cursor {
            args.extend(["--cursor", cursor]);
        }
        let page = server.ok(&args);
        past.extend(ids(&page, "items"));
        cursor = page["next_cursor"].as_str().map(str::to_owned);
        if cursor.is_none() {
            break;
        }
    }
    assert_eq!(past.len(), 90);
    let mut args = vec!["maintenance", "invalidate"];
    args.extend(past.iter().map(String::as_str));
    server.ok(&args);
    // A relation, which otherwise comes before every mention.
    server.ok(&[
        "link",
        "add",
        &past[0],
        "person:alex",
        "--relation",
        "about",
    ]);

    let graph = server.ok(&["graph", "person:alex"]);
    let states: Vec<_> = graph["nodes"].as_array().unwrap()[1..]
        .iter()
        .map(|node| node["state"].as_str().unwrap())
        .collect();
    assert_eq!(states.len(), 99);
    assert!(states[..60].iter().all(|state| *state == "live"));
    assert!(states[60..].iter().all(|state| *state == "invalidated"));
    assert_eq!(graph["nodes"][61]["id"], past[0]);
    assert_eq!(graph["truncated"], true);
    assert_eq!(server.ok(&["graph", "person:alex"]), graph);
}

#[test]
fn graph_of_an_invisible_node() {
    let home = TestHome::new();
    let hidden;
    {
        let server = TestServer::start(home.clone(), &[], &[]);
        remember(&server, &["--scope", "work:a", "visible"]);
        hidden = remember(
            &server,
            &["--scope", "home:a", "--entity", "person:ana", "y"],
        )["id"]
            .as_str()
            .unwrap()
            .to_owned();
    }
    restricted(&home);
    let server = TestServer::start(home, &[], &[]);
    let unknown = fault(&server.run(&["graph", "person:nobody"]), 3, "not_found");
    let ana = fault(&server.run(&["graph", "person:ana"]), 3, "not_found");
    assert_eq!(
        ana["message"].as_str().unwrap().replace("ana", "nobody"),
        unknown["message"].as_str().unwrap()
    );
    let got = server.run(&["get", &hidden]);
    let code = got.status.code().unwrap();
    let got = fault(&got, code, "permission_denied");
    let graph = fault(&server.run(&["graph", &hidden]), code, "permission_denied");
    assert_eq!(graph, got);
    assert!(graph.get("nodes").is_none());
}

// ─── Neighbour summary (task 14.1) ───────────────────────────────────────────

fn find<'a>(items: &'a Value, id: &str) -> &'a Value {
    items
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == id)
        .unwrap_or_else(|| panic!("{id} not in {items}"))
}

#[test]
fn neighbour_summary_on_recall_and_list() {
    let server = TestServer::new();
    let old = remember(&server, &["harbour crane schedule draft"]);
    let m = server.ok(&[
        "write",
        "--supersede",
        old["id"].as_str().unwrap(),
        "harbour crane schedule final",
    ])["memory"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    server.ok(&["link", "add", &m, "person:alex", "--relation", "about"]);
    for insight in ["first insight", "second insight"] {
        server.ok(&[
            "maintenance",
            "consolidate",
            "--summary",
            insight,
            "--insight",
            insight,
            "--source",
            &m,
        ]);
    }
    let recall = server.ok(&["recall", "--mode", "keyword", "harbour crane final"]);
    let list = server.ok(&["query"]);
    for neighbours in [
        &find(&recall["results"], &m)["neighbours"],
        &find(&list["items"], &m)["neighbours"],
    ] {
        assert_eq!(neighbours["total"], 4, "{neighbours}");
        assert_eq!(
            neighbours["counts"],
            json!({"out":{"about":1,"supersedes":1},"in":{"derived_from":2}})
        );
        let first = neighbours["first"].as_array().unwrap();
        assert_eq!(first.len(), 4, "{neighbours}");
        let order = first
            .iter()
            .map(|n| {
                (
                    n["direction"].as_str().unwrap(),
                    n["relation"].as_str().unwrap(),
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(
            order,
            [
                ("out", "about"),
                ("out", "supersedes"),
                ("in", "derived_from"),
                ("in", "derived_from")
            ]
        );
        assert_eq!(first[0]["node"]["kind"], "entity");
        assert_eq!(first[0]["node"]["key"], "person:alex");
        assert_eq!(first[1]["node"]["id"], old["id"]);
        assert_eq!(first[1]["node"]["state"], "superseded");
        assert_eq!(first[2]["node"]["memory_kind"], "insight");
    }
    assert_eq!(
        find(&recall["results"], &m)["neighbours"],
        find(&list["items"], &m)["neighbours"]
    );
}

#[test]
fn neighbours_honour_the_policy() {
    let run = |with_link: bool| {
        let home = TestHome::new();
        let w;
        {
            let server = TestServer::start(home.clone(), &[], &[]);
            w = remember(&server, &["--scope", "work:a", "work memory"])["id"]
                .as_str()
                .unwrap()
                .to_owned();
            let h = remember(&server, &["--scope", "home:a", "home memory"]);
            if with_link {
                server.ok(&[
                    "link",
                    "add",
                    &w,
                    h["id"].as_str().unwrap(),
                    "--relation",
                    "related",
                ]);
            }
        }
        restricted(&home);
        let server = TestServer::start(home, &[], &[]);
        let mut list = server.ok(&["query", "--scope", "work:a"]);
        list.as_object_mut().unwrap().remove("ok");
        assert_eq!(find(&list["items"], &w)["neighbours"]["total"], 0, "{list}");
        // Memory IDs differ between the two stores; compare everything else.
        let mut item = list["items"][0].clone();
        for field in ["id", "created_at", "updated_at"] {
            item.as_object_mut().unwrap().remove(field);
        }
        (item, list["items"].as_array().unwrap().len())
    };
    assert_eq!(run(true), run(false));
}

// ─── Projections of typed records (change add-knowledge-packages) ────────────

fn employment() -> Value {
    json!({
        "name": "employment",
        "description": "Who works where",
        "relations": [
            {"name": "works_at", "from": ["person"], "to": ["org"], "description": "Employment"}
        ],
        "types": {"employment": {
            "description": "A claim that a person works at an organisation",
            "kind": "fact", "behavior": "record",
            "fields": {
                "person": {"type": "entity", "accepts": ["person"], "required": true},
                "employer": {"type": "entity", "accepts": ["org"], "required": true}
            },
            "derive": [{"from": "person", "relation": "works_at", "to": "employer"}]
        }}
    })
}

fn employed(server: &TestServer, scope: &str, employer: &str, extra: &[&str]) -> String {
    let fields = json!({"person": "person:alex", "employer": employer}).to_string();
    let mut args = vec![
        "write",
        "--scope",
        scope,
        "--type",
        "employment",
        "--fields",
        &fields,
    ];
    args.extend_from_slice(extra);
    server.ok(&args)["memory"]["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// The `works_at` edges of the graph around `person:alex`: derived ones with their supports.
fn works_at(server: &TestServer, extra: &[&str]) -> (Vec<Value>, Vec<Value>) {
    let mut args = vec!["graph", "person:alex", "--depth", "1"];
    args.extend_from_slice(extra);
    let graph = server.ok(&args);
    let edges: Vec<Value> = graph["edges"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["relation"] == "works_at")
        .cloned()
        .collect();
    let (derived, manual) = edges
        .into_iter()
        .partition(|e| e.get("supported_by").is_some());
    (derived, manual)
}

#[test]
fn persisted_privacy_does_not_promote_a_typed_claim_with_hidden_evidence() {
    let home = TestHome::new();
    let mut server = TestServer::start(home.clone(), &[], &[]);
    apply_and_bind(&server, &employment(), "*");
    let premise = remember(&server, &["--scope", "hidden", "fixture premise"]);
    let premise = premise["id"].as_str().unwrap();
    let baseline = remember(&server, &["quartz baseline"]);
    let baseline = baseline["id"].as_str().unwrap();
    let claim = employed(&server, "global", "org:example", &[]);
    let good = employed(&server, "global", "org:other", &[]);
    server.ok(&["link", "add", &claim, baseline, "--relation", "elaborates"]);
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
        SELECT 'memory',public_id,'memory',?2,'derived_from',scope_id,created_at,1 FROM memories WHERE public_id=?1", [&claim, premise]).unwrap();
    drop(conn);
    let server = TestServer::start(home, &[], &[]);
    let shown = server.ok(&["get", &claim, "--no-touch"]);
    assert_eq!(shown["memories"][0]["support"], "unsupported");
    assert!(shown["memories"][0].get("derived_relations").is_none());
    assert!(!shown.to_string().contains(premise));
    let (derived, _) = works_at(&server, &[]);
    assert_eq!(derived.len(), 1);
    assert_eq!(derived[0]["supported_by"], json!([good]));
    let (derived, _) = works_at(&server, &["--privacy", "private"]);
    assert_eq!(derived.len(), 2);
    assert!(
        derived
            .iter()
            .any(|edge| edge["supported_by"] == json!([claim]))
    );
    for (level, visible) in [("normal", false), ("private", true)] {
        let brief = server.ok(&[
            "context",
            "--scope",
            "*",
            "--privacy",
            level,
            "--query",
            "quartz",
        ]);
        let ids = ids(&brief, "items");
        assert_eq!(ids.contains(&claim), visible);
        assert!(ids.iter().any(|id| id == baseline));
        assert!(!brief.to_string().contains(premise));
    }
}

#[test]
fn one_changed_job_cannot_erase_another_claim() {
    let server = TestServer::new();
    apply_and_bind(&server, &employment(), "*");
    let first = employed(&server, "work:a", "org:acme", &["--entity", "place:oslo"]);
    let second = employed(&server, "work:a", "org:acme", &[]);
    server.ok(&[
        "link",
        "add",
        "person:alex",
        "org:acme",
        "--relation",
        "works_at",
        "--scope",
        "work:a",
    ]);
    let elsewhere = employed(&server, "other:x", "org:acme", &[]);
    let (derived, manual) = works_at(&server, &[]);
    assert_eq!(manual.len(), 1, "{manual:?}");
    let mut support = vec![first.clone(), second.clone()];
    support.sort();
    let acme = derived
        .iter()
        .find(|e| e["scope"] == "work:a")
        .unwrap_or_else(|| panic!("{derived:?}"));
    assert_eq!(acme["supported_by"], json!(support));
    // A reader limited to one scope sees no support from another.
    let (limited, _) = works_at(&server, &["--scope", "work:a"]);
    assert!(
        limited
            .iter()
            .all(|e| !e["supported_by"].to_string().contains(&elsewhere)),
        "{limited:?}"
    );
    // One record moves to another employer: only its own projection changes.
    server.ok(&[
        "write",
        "--id",
        &first,
        "--fields",
        r#"{"employer":"org:globex"}"#,
        "--expected-version",
        "1",
    ]);
    let (derived, manual) = works_at(&server, &["--scope", "work:a"]);
    assert_eq!(manual.len(), 1);
    let by_target = |name: &str| {
        derived
            .iter()
            .find(|e| e["supported_by"] == json!([name]))
            .cloned()
    };
    assert!(by_target(&second).is_some(), "{derived:?}");
    assert!(by_target(&first).is_some(), "{derived:?}");
    let shown = &server.ok(&["get", &first])["memories"][0];
    assert_eq!(shown["derived_relations"][0]["relation"], "works_at");
    assert_eq!(shown["derived_relations"][0]["to"], "org:globex");
    assert_eq!(
        shown["derived_relations"][0]["supported_by"],
        json!([first])
    );
    // Explicit mentions survive field edits.
    assert!(
        shown["entities"]
            .as_array()
            .unwrap()
            .contains(&json!("place:oslo"))
    );
    assert!(
        shown["entities"]
            .as_array()
            .unwrap()
            .contains(&json!("org:globex"))
    );
    assert!(
        !shown["entities"]
            .as_array()
            .unwrap()
            .contains(&json!("org:acme"))
    );
    // Forgetting the other claim removes its support and nothing else.
    server.ok(&["maintenance", "forget", &second]);
    let (derived, manual) = works_at(&server, &["--scope", "work:a"]);
    assert_eq!(manual.len(), 1, "the manual link stays");
    assert_eq!(derived.len(), 1, "{derived:?}");
    assert_eq!(derived[0]["supported_by"], json!([first]));
}

#[cfg(feature = "test-hooks")]
#[test]
fn automatic_cleanup_and_restore_change_only_the_forgotten_projection() {
    use std::time::{Duration, Instant};

    let home = TestHome::new();
    let db = home.path().join("memi.db");
    let start = |now| {
        TestServer::start(
            TestHome::new(),
            &["--db", db.to_str().unwrap()],
            &[("MEMI_TEST_NOW", now)],
        )
    };
    let mut before = start("2026-05-01T00:00:00Z");
    let mut pkg = employment();
    pkg["types"]["employment"]["expire"] = json!({"after":"1d"});
    pkg["types"]["employment"]["forget"] = json!({"after":"1d"});
    apply_and_bind(&before, &pkg, "*");
    let first = employed(&before, "work:a", "org:acme", &[]);
    let other = employed(&before, "work:a", "org:acme", &["--expires-at", "none"]);
    before.ok(&[
        "link",
        "add",
        "person:alex",
        "org:acme",
        "--relation",
        "works_at",
        "--scope",
        "work:a",
    ]);
    let original = works_at(&before, &["--scope", "work:a"]);
    assert_eq!(original.0[0]["supported_by"].as_array().unwrap().len(), 2);
    assert_eq!(original.1.len(), 1);
    assert!(before.stop().success());

    let server = start("2026-05-03T00:00:00Z");
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let row = server.ok(&["get", "--include-forgotten", &first]);
        if row["memories"][0]["forgotten_by"] == "type" {
            break;
        }
        assert!(Instant::now() < deadline, "cleanup did not run: {row}");
        std::thread::sleep(Duration::from_millis(20));
    }
    let (derived, manual) = works_at(&server, &["--scope", "work:a"]);
    assert_eq!(derived[0]["supported_by"], json!([other]));
    assert_eq!(manual, original.1);
    let restored = server.ok(&["maintenance", "restore", &first]);
    assert_eq!(restored["memories"][0]["expires_at_source"], "manual");
    assert_eq!(works_at(&server, &["--scope", "work:a"]), original);
}
