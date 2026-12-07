//! memory-graph scenarios (milestone V2: entities as nodes).

mod support;

#[path = "support/mcp_client.rs"]
mod mcp_client;

use std::fs;

use serde_json::{Value, json};
use support::{
    schema_v1::{self, V1Memory},
    server::{TestHome, TestServer, fault},
};

const FULL: &str = "01abcdef-0000-4000-8000-000000000001";

/// A small software vocabulary with the types the graph scenarios name.
fn software() -> Value {
    json!({
        "name": "software",
        "description": "Software work",
        "types": [
            {"name": "mr", "pattern": "^[a-z0-9][a-z0-9._-]*![0-9]+$", "case": "lower",
             "description": "Merge request", "examples": ["webapp!61"]},
            {"name": "pr", "pattern": "^[a-z0-9][a-z0-9._-]*#[0-9]+$", "case": "lower",
             "description": "Pull request", "examples": ["webapp#1"]},
            {"name": "service", "case": "lower", "description": "A service", "examples": []},
            {"name": "session",
             "pattern": "^01[0-9a-f]{6}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$",
             "case": "lower", "description": "An agent session ID", "examples": []}
        ],
        "relations": []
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
        "types": [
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
    server.ok(&["vocab", "apply", "--in", file.to_str().unwrap()]);
    server.ok(&["vocab", "bind", name, pattern]);
}

fn remember(server: &TestServer, args: &[&str]) -> Value {
    let mut all = vec!["remember"];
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
    server.ok(&["update", id, "--entity", "person:bo"]);
    fault(
        &server.run(&["entity", "show", "person:ana"]),
        3,
        "not_found",
    );
    assert_eq!(server.ok(&["entity", "show", "person:bo"])["memories"], 1);
    // A curated entity stays when its last memory goes.
    server.ok(&["entity", "set", "person:bo", "--name", "Bo"]);
    server.ok(&["update", id, "--entity", "person:cy"]);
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
    server.ok(&["vocab", "apply", "--in", file.to_str().unwrap()]);
    server.ok(&["vocab", "bind", "agents", "project:a"]);
    remember(&server, &["--scope", "project:a", "--entity", &full, "x"]);
    assert_eq!(server.ok(&["entity", "show", &full])["memories"], 1);
    server.ok(&["vocab", "bind", "agents", "project:*"]);
    server.ok(&["vocab", "unbind", "agents", "project:a"]);
    assert_eq!(server.ok(&["entity", "show", &full])["memories"], 1);
}

// ─── Entity group (task 5.2) ─────────────────────────────────────────────────

const LEGACY: &str = "01900000-0000-7000-8000-0000000000e1";

#[test]
fn alias_makes_a_short_id_findable() {
    let home = TestHome::new();
    schema_v1::build(
        &home.path().join("memi.db"),
        &[V1Memory {
            id: LEGACY,
            scope: "project:a",
            text: "legacy short session",
            entities: &["session:01abcdef"],
        }],
        &[],
    );
    let server = TestServer::start(home, &[], &[]);
    apply_and_bind(&server, &software(), "project:*");
    let full = format!("session:{FULL}");
    let memory = remember(&server, &["--scope", "project:a", "--entity", &full, "x"]);
    let id = memory["id"].as_str().unwrap().to_owned();
    let version =
        |id: &str| server.ok(&["get", "--no-touch", id])["memories"][0]["version"].clone();
    let before = (version(&id), version(LEGACY));
    let list = ["list", "--scope", "project:a", "--entity", &full];
    let listed = server.ok(&list);
    assert_eq!(ids(&listed, "memories"), vec![id.clone()], "{listed}");
    server.ok(&["entity", "alias", &full, "session:01abcdef"]);
    let listed = server.ok(&list);
    let mut expected = vec![LEGACY.to_owned(), id.clone()];
    expected.sort();
    assert_eq!(ids(&listed, "memories"), expected, "{listed}");
    assert_eq!((version(&id), version(LEGACY)), before);
}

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
    let listed = server.ok(&["list", "--entity", "service:cache"]);
    assert_eq!(
        ids(&listed, "memories"),
        vec![second["id"].as_str().unwrap().to_owned()],
        "{listed}"
    );
    // Without a resolved entity, the fallback ignores case only.
    let listed = server.ok(&["list", "--entity", "SERVICE:Cache"]);
    assert_eq!(listed["memories"].as_array().unwrap().len(), 1, "{listed}");
}

#[test]
fn entity_type_filter() {
    let server = TestServer::new();
    let mut definition = software();
    definition["types"]
        .as_array_mut()
        .unwrap()
        .retain(|t| t["name"] != "mr");
    apply_and_bind(&server, &definition, "*");
    server.ok(&[
        "vocab",
        "add-type",
        "software",
        "mr",
        "--pattern",
        "^[a-z0-9][a-z0-9._-]*![0-9]+$",
        "--description",
        "Merge request",
    ]);
    let pr = remember(&server, &["--entity", "pr:demo#1", "first"]);
    let mr = remember(&server, &["--entity", "mr:demo!2", "second"]);
    remember(&server, &["--entity", "person:alex", "third"]);
    let listed = server.ok(&["list", "--entity-type", "pr", "--entity-type", "mr"]);
    let mut expected = vec![
        pr["id"].as_str().unwrap().to_owned(),
        mr["id"].as_str().unwrap().to_owned(),
    ];
    expected.sort();
    assert_eq!(ids(&listed, "memories"), expected, "{listed}");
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
