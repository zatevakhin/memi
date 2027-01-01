//! memory-vocabularies scenarios (milestone V1: definitions, bindings, reads and check).

mod support;

#[path = "support/mcp_client.rs"]
mod mcp_client;

use std::fs;

use serde_json::{Value, json};
use support::server::{TestHome, TestServer, fault, ok};

/// A small software vocabulary for tests (the documented example is `docs/packages/`).
fn software() -> Value {
    json!({
        "name": "software",
        "description": "Software work",
        "entities": [
            {"name": "ci", "pattern": "^[a-z0-9._/-]*[0-9]+$", "case": "lower",
             "description": "CI run", "examples": ["build/12"]},
            {"name": "commit", "pattern": "^([a-z0-9._-]+@)?[0-9a-f]{7,40}$", "case": "lower",
             "description": "Commit", "examples": ["abc1234"]},
            {"name": "mr", "pattern": "^[a-z0-9][a-z0-9._-]*![0-9]+$", "case": "lower",
             "description": "Merge request <repo>!<n>", "examples": ["webapp!61"]},
            {"name": "path", "case": "exact", "description": "File path", "examples": []},
            {"name": "release", "pattern": "^[a-z0-9][a-z0-9._-]*@[0-9][0-9a-z.+-]*$", "case": "lower",
             "description": "Release", "examples": ["webapp@1.2.0"]}
        ],
        "relations": [
            {"name": "stacked_on", "from": ["mr"], "to": ["mr"],
             "description": "Source is stacked on target", "inverse": "stacked_under", "roles": []}
        ]
    })
}

fn apply(server: &TestServer, definition: &Value) -> Value {
    let file = server.home.path().join(format!(
        "{}-{}.json",
        definition["name"].as_str().unwrap(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::write(&file, definition.to_string()).unwrap();
    server.ok(&["package", "apply", "--in", file.to_str().unwrap()])
}

fn restricted(home: &TestHome) {
    fs::write(
        home.path().join("config.toml"),
        "[policy]\nallowed_scopes = ['work:*']\n",
    )
    .unwrap();
}

// ─── Definitions (task 2.1) ──────────────────────────────────────────────────

#[test]
fn a_duplicate_name_across_vocabularies_is_refused() {
    let server = TestServer::new();
    apply(&server, &software());
    let error = fault(
        &server.run(
            &{
                let file = server.home.path().join("infra.json");
                fs::write(
                    &file,
                    json!({"name":"infra","description":"Infrastructure","entities":[
                    {"name":"mr","description":"x"}]})
                    .to_string(),
                )
                .unwrap();
                vec![
                    "package".to_owned(),
                    "apply".into(),
                    "--in".into(),
                    file.to_str().unwrap().into(),
                ]
            }
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        ),
        1,
        "invalid_argument",
    );
    let message = error["message"].as_str().unwrap();
    assert!(
        message.contains("`mr`") && message.contains("`software`"),
        "{message}"
    );
    let missing = fault(
        &server.run(&["catalog", "--package", "infra"]),
        3,
        "not_found",
    );
    assert!(missing["message"].as_str().unwrap().contains("infra"));
}

#[test]
fn an_example_that_breaks_its_type_is_refused() {
    let server = TestServer::new();
    apply(&server, &software());
    let mut broken = software();
    broken["entities"].as_array_mut().unwrap().push(json!({
        "name":"pr","pattern":"^[a-z0-9-]+#[0-9]+$","case":"exact","description":"x",
        "examples":["Repo#1"]}));
    let file = server.home.path().join("broken.json");
    fs::write(&file, broken.to_string()).unwrap();
    let error = fault(
        &server.run(&["package", "apply", "--in", file.to_str().unwrap()]),
        1,
        "invalid_argument",
    );
    assert!(error["message"].as_str().unwrap().contains("Repo#1"));
    let shown = server.ok(&["catalog", "--package", "software"]);
    assert!(
        shown["entities"]
            .as_array()
            .unwrap()
            .iter()
            .all(|t| t["name"] != "pr")
    );
    assert_eq!(shown["packages"][0]["version"], 1);
}

#[test]
fn core_cannot_be_changed() {
    let server = TestServer::new();
    let file = server.home.path().join("core.json");
    fs::write(&file, json!({"name":"core","description":"x"}).to_string()).unwrap();
    for args in [
        vec!["package", "apply", "--in", file.to_str().unwrap()],
        vec!["package", "unbind", "core", "*"],
    ] {
        let error = fault(&server.run(&args), 1, "invalid_argument");
        assert!(
            error["message"].as_str().unwrap().contains("built in"),
            "{error}"
        );
    }
    let core = server.ok(&["catalog", "--package", "core"]);
    assert!(
        core["entities"]
            .as_array()
            .unwrap()
            .iter()
            .all(|t| t["name"] != "thing")
    );
}

// ─── Admin changes (task 2.2) ────────────────────────────────────────────────

#[test]
fn a_vocabulary_is_applied_and_shown() {
    let server = TestServer::new();
    let definition = software();
    let applied = apply(&server, &definition);
    assert_eq!(
        (applied["version"].clone(), applied["changed"].clone()),
        (json!(1), json!(true))
    );
    let shown = server.ok(&["catalog", "--package", "software"]);
    assert_eq!(shown["packages"][0]["version"], 1);
    assert_eq!(names(&shown["entities"]), names(&definition["entities"]));
    assert_eq!(names(&shown["relations"]), names(&definition["relations"]));
    assert_eq!(shown["packages"][0]["description"], "Software work");
    // Applying the same definition again is a no-op.
    let again = apply(&server, &definition);
    assert_eq!(
        (again["version"].clone(), again["changed"].clone()),
        (json!(1), json!(false))
    );
    // D16: one package.changed event, with no definition in it.
    let events = server.ok(&["events", "--kind", "package.changed"])["events"].clone();
    assert_eq!(events.as_array().unwrap().len(), 1, "{events}");
    assert_eq!(
        events[0]["data"],
        json!({"package":"software","version":1,"action":"apply"})
    );
}

#[test]
fn additive_change_bumps_the_version() {
    let server = TestServer::new();
    apply(&server, &software());
    let mut extended = software();
    extended["relations"].as_array_mut().unwrap().push(json!({
        "name":"backports","from":["commit"],"to":["release"],"description":"x"}));
    let first = apply(&server, &extended);
    assert_eq!(
        (first["version"].clone(), first["changed"].clone()),
        (json!(2), json!(true))
    );
    let second = apply(&server, &extended);
    assert_eq!(
        (second["version"].clone(), second["changed"].clone()),
        (json!(2), json!(false))
    );
}

#[test]
fn restricted_session_cannot_change_vocabularies() {
    let home = TestHome::new();
    {
        let server = TestServer::start(home.clone(), &[], &[]);
        apply(&server, &software());
    }
    restricted(&home);
    let server = TestServer::start(home, &[], &[]);
    fault(
        &server.run(&["package", "bind", "software", "work:*"]),
        3,
        "permission_denied",
    );
    let listed = server.ok(&["catalog"]);
    let software = listed["packages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["name"] == "software")
        .unwrap();
    assert_eq!(software["bindings"], json!([]));
}

/// DEV-13 ruling: a restricted session sees only bindings that can match an allowed scope,
/// and `vocab show --scope` of a disallowed scope is refused (memory-records policy).
#[test]
fn restricted_reads_hide_disallowed_bindings() {
    let home = TestHome::new();
    {
        let server = TestServer::start(home.clone(), &[], &[]);
        apply(&server, &software());
        for pattern in ["home:secret", "ho*", "work:a", "wo*", "*"] {
            server.ok(&["package", "bind", "software", pattern]);
        }
    }
    restricted(&home);
    let server = TestServer::start(home, &[], &[]);
    let visible = json!(["*", "wo*", "work:a"]);
    let listed = server.ok(&["catalog"]);
    let software = listed["packages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["name"] == "software")
        .unwrap();
    assert_eq!(software["bindings"], visible);
    let named = server.ok(&["catalog", "--package", "software"]);
    assert_eq!(named["packages"][0]["bindings"], visible);
    let shown = server.ok(&["catalog", "--scope", "work:a"]);
    let refs = shown["packages"].as_array().unwrap();
    let software = refs.iter().find(|v| v["name"] == "software").unwrap();
    assert_eq!(software["bindings"], visible);
    fault(
        &server.run(&["catalog", "--scope", "home:secret"]),
        3,
        "permission_denied",
    );
}

// ─── Reads (task 2.3) ────────────────────────────────────────────────────────

#[tokio::test]
async fn show_returns_the_union_for_a_scope() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    apply(&server, &software());
    server.ok(&["package", "bind", "software", "project:*"]);
    let client = mcp_client::connect(&server.home, "/mcp").await;
    let result = mcp_client::call(
        &client,
        "memory_catalog",
        json!({"action":"show","scope":"project:a"}),
    )
    .await;
    assert_ne!(result.is_error, Some(true), "{result:?}");
    let tool = result.structured_content.unwrap();
    let cli = server.ok(&["catalog", "--scope", "project:a"]);
    assert_eq!(tool, cli);
    let vocabulary = |name: &str| -> Vec<String> {
        cli["entities"]
            .as_array()
            .unwrap()
            .iter()
            .chain(cli["relations"].as_array().unwrap())
            .filter(|item| item["package"] == name)
            .map(|item| item["name"].as_str().unwrap().to_owned())
            .collect()
    };
    assert!(vocabulary("core").contains(&"person".to_owned()));
    assert!(vocabulary("core").contains(&"related".to_owned()));
    assert!(vocabulary("software").contains(&"mr".to_owned()));
    assert!(vocabulary("software").contains(&"stacked_on".to_owned()));
    assert!(
        cli["entities"]
            .as_array()
            .unwrap()
            .iter()
            .chain(cli["relations"].as_array().unwrap())
            .all(|item| item["package"].is_string())
    );
    // An unbound scope gets core only.
    let global = server.ok(&["catalog", "--scope", "global"]);
    assert_eq!(global["packages"].as_array().unwrap().len(), 1);
    mcp_client::cancel(client).await;
}

#[test]
fn list_shows_bindings_and_versions() {
    let server = TestServer::new();
    apply(&server, &software());
    for (name, pattern) in [
        ("pr", "^[a-z0-9][a-z0-9._-]*#[0-9]+$"),
        ("issue", "^[a-z0-9][a-z0-9._-]*#[0-9]+$"),
    ] {
        let mut next = software();
        let known = server.ok(&["catalog", "--package", "software"])["entities"].clone();
        let mut entities: Vec<Value> = serde_json::from_value(strip(&known)).unwrap();
        entities.push(json!({"name": name, "pattern": pattern, "description": "x"}));
        next["entities"] = json!(entities);
        apply(&server, &next);
    }
    server.ok(&["package", "bind", "software", "project:*"]);
    server.ok(&["package", "bind", "software", "work:acme*"]);
    let listed = server.ok(&["catalog"]);
    let vocabularies = listed["packages"].as_array().unwrap();
    let software = vocabularies
        .iter()
        .find(|v| v["name"] == "software")
        .unwrap();
    assert_eq!(software["version"], 3);
    assert_eq!(software["bindings"], json!(["project:*", "work:acme*"]));
    let core = vocabularies.iter().find(|v| v["name"] == "core").unwrap();
    assert_eq!(core["bindings"], json!([]));
}

// ─── Narrowing (task 3.2) ────────────────────────────────────────────────────

#[test]
fn unbind_refused_while_in_use() {
    let server = TestServer::new();
    apply(&server, &software());
    server.ok(&["package", "bind", "software", "project:*"]);
    let memory = server.ok(&[
        "write",
        "--scope",
        "project:a",
        "--entity",
        "mr:demo!1",
        "x",
    ]);
    let id = memory["memory"]["id"].as_str().unwrap();
    let error = fault(
        &server.run(&["package", "unbind", "software", "project:*"]),
        3,
        "invalid_state",
    );
    assert_eq!(error["details"]["total"], 1);
    assert_eq!(error["details"]["violations"][0]["memory"], id);
    assert_eq!(
        error["details"]["violations"][0]["rule"],
        "entity_type_unknown"
    );
    let listed = server.ok(&["catalog"]);
    let software = listed["packages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["name"] == "software")
        .unwrap()
        .clone();
    assert_eq!(software["bindings"], json!(["project:*"]));
}

#[test]
fn unused_type_can_be_removed() {
    let server = TestServer::new();
    let mut definition = software();
    apply(&server, &definition);
    server.ok(&["package", "bind", "software", "project:*"]);
    server.ok(&[
        "write",
        "--scope",
        "project:a",
        "--entity",
        "mr:demo!1",
        "x",
    ]);
    definition["entities"]
        .as_array_mut()
        .unwrap()
        .retain(|t| t["name"] != "ci");
    let applied = apply(&server, &definition);
    assert_eq!(
        (applied["version"].clone(), applied["changed"].clone()),
        (json!(2), json!(true))
    );
    let shown = server.ok(&["catalog", "--package", "software"]);
    assert!(
        shown["entities"]
            .as_array()
            .unwrap()
            .iter()
            .all(|t| t["name"] != "ci")
    );
    // Removing a type in use is a narrowing that breaks stored data: refused, nothing written.
    definition["entities"]
        .as_array_mut()
        .unwrap()
        .retain(|t| t["name"] != "mr");
    definition["relations"] = json!([]);
    let error = fault(&ok_or_fault(&server, &definition), 3, "invalid_state");
    assert_eq!(error["details"]["violations"][0]["value"], "mr:demo!1");
    assert_eq!(
        server.ok(&["catalog", "--package", "software"])["packages"][0]["version"],
        2
    );
}

fn ok_or_fault(server: &TestServer, definition: &Value) -> std::process::Output {
    let file = server.home.path().join("narrowed.json");
    fs::write(&file, definition.to_string()).unwrap();
    server.run(&["package", "apply", "--in", file.to_str().unwrap()])
}

#[test]
fn vocabulary_changes_in_read_only_mode_are_refused() {
    let home = TestHome::new();
    fs::write(
        home.path().join("config.toml"),
        "[server]\nread_only = true\n",
    )
    .unwrap();
    let server = TestServer::start(home, &[], &[]);
    fault(
        &server.run(&["package", "bind", "software", "project:*"]),
        3,
        "read_only",
    );
    ok(&server.run(&["catalog"]));
}

// ─── Enforcement (task 6.1) ──────────────────────────────────────────────────

fn rule(error: &Value) -> &str {
    error["details"]["violations"][0]["rule"].as_str().unwrap()
}

fn bound_server(pattern: &str) -> TestServer {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    apply(&server, &software());
    server.ok(&["package", "bind", "software", pattern]);
    server
}

#[test]
fn core_works_in_an_unbound_scope() {
    let server = TestServer::new();
    let memory = server.ok(&["write", "--scope", "global", "--entity", "person:Alex", "x"]);
    assert_eq!(memory["memory"]["entities"], json!(["person:alex"]));
    assert_eq!(memory["memory"]["kind"], "note");
    let core = server.ok(&["catalog", "--package", "core"]);
    let reference = core["types"]
        .as_array()
        .unwrap()
        .iter()
        .find(|ty| ty["name"] == "reference")
        .unwrap();
    assert_eq!(reference["identity"], json!(["place"]));
}

#[test]
fn a_binding_applies_to_matching_scopes_only() {
    let server = bound_server("project:*");
    server.ok(&[
        "write",
        "--scope",
        "project:new",
        "--entity",
        "mr:demo!1",
        "x",
    ]);
    let error = fault(
        &server.run(&["write", "--scope", "global", "--entity", "mr:demo!1", "y"]),
        1,
        "invalid_argument",
    );
    assert_eq!(rule(&error), "entity_type_unknown");
}

#[test]
fn the_union_of_bindings_applies() {
    let server = bound_server("project:*");
    apply(
        &server,
        &json!({"name":"workspace","description":"Workspace records","entities":[
            {"name":"decision","pattern":"^[0-9]{4}$","case":"lower",
             "description":"Decision record","examples":["0067"]}]}),
    );
    server.ok(&["package", "bind", "workspace", "project:a"]);
    let memory = server.ok(&[
        "write",
        "--scope",
        "project:a",
        "--entity",
        "mr:demo!1",
        "--entity",
        "decision:0067",
        "x",
    ]);
    assert_eq!(
        memory["memory"]["entities"],
        json!(["mr:demo!1", "decision:0067"])
    );
}

#[test]
fn case_is_normalized_by_the_types_rule() {
    let server = bound_server("*");
    let memory = server.ok(&[
        "write",
        "--entity",
        "MR:WebApp!61",
        "--entity",
        "path:src/Main.rs",
        "x",
    ]);
    assert_eq!(
        memory["memory"]["entities"],
        json!(["mr:webapp!61", "path:src/Main.rs"])
    );
}

#[test]
fn untyped_and_broken_entities_are_refused() {
    let server = bound_server("*");
    for (entity, text, expected) in [
        ("Node1", "x", "entity_untyped"),
        ("mr:webapp 61", "y", "entity_key_invalid"),
    ] {
        let error = fault(
            &server.run(&["write", "--entity", entity, text]),
            1,
            "invalid_argument",
        );
        assert_eq!(rule(&error), expected, "{error}");
    }
    assert_eq!(server.ok(&["stats"])["total"], 0);
}

#[tokio::test]
async fn every_write_refuses_an_unknown_type() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    let id = server.ok(&["write", "--entity", "person:alex", "first"])["memory"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let state = || {
        (
            server.ok(&["get", "--no-touch", &id]),
            server.ok(&["stats"]),
            server.ok(&["history", &id]),
        )
    };
    let before = state();
    for args in [
        vec!["write", "--id", &id, "--entity", "thing:x"],
        vec!["write", "--supersede", &id, "--entity", "thing:x", "second"],
        vec![
            "maintenance",
            "consolidate",
            "--summary",
            "s",
            "--insight",
            "insight",
            "--source",
            &id,
            "--entity",
            "thing:x",
        ],
    ] {
        let error = fault(&server.run(&args), 1, "invalid_argument");
        assert_eq!(rule(&error), "entity_type_unknown", "{args:?}: {error}");
    }
    let client = mcp_client::connect(&server.home, "/mcp").await;
    let reply = mcp_client::call(
        &client,
        "memory_write",
        json!({"text":"third","entities":["thing:x"]}),
    )
    .await;
    assert_eq!(reply.is_error, Some(true));
    let error = reply.structured_content.unwrap()["error"].clone();
    assert_eq!(error["code"], "invalid_argument");
    assert_eq!(rule(&error), "entity_type_unknown");
    mcp_client::cancel(client).await;
    assert_eq!(state(), before);
}

#[test]
fn numeric_width_suggestions_are_deterministic_and_writes_stay_atomic() {
    let server = TestServer::new();
    let fixed = "^[0-9]{4}$";
    let ambiguous = "^([0-9]{3}|[0-9]{5})$";
    apply(
        &server,
        &json!({"name":"workspace","description":"Workspace decisions","entities":[
            {"name":"decision","description":"Decision ID","pattern":fixed},
            {"name":"ticket","description":"Ticket ID","pattern":ambiguous}
        ]}),
    );
    server.ok(&["package", "bind", "workspace", "*"]);
    for (key, pattern, suggestion) in [
        ("decision:101", fixed, Some("decision:0101")),
        ("ticket:12", ambiguous, None),
        ("decision:01x", fixed, None),
    ] {
        let error = fault(
            &server.run(&[
                "write",
                "--entity",
                "project:demo",
                "--entity",
                key,
                "Check the release",
            ]),
            1,
            "invalid_argument",
        );
        let message = error["message"].as_str().unwrap();
        assert!(
            message.contains(pattern) && message.contains("entity_key_invalid"),
            "{message}"
        );
        let item = &error["details"]["violations"][0];
        assert_eq!(item["pattern"], pattern);
        assert_eq!(item["suggestion"], json!(suggestion));
        assert_eq!(error["recovery"]["suggestions"][key], json!(suggestion));
        if let Some(suggestion) = suggestion {
            assert!(message.contains(suggestion), "{message}");
        }
        assert_eq!(server.ok(&["query"])["items"], json!([]));
        assert_eq!(server.ok(&["entity", "list"])["entities"], json!([]));
    }
    let created = server.ok(&["write", "--entity", "decision:0101", "Check the release"]);
    assert_eq!(created["memory"]["entities"], json!(["decision:0101"]));
}

#[test]
fn the_closest_valid_form_is_suggested() {
    let server = bound_server("*");
    let error = fault(
        &server.run(&["write", "--entity", "mr:WebApp !61", "x"]),
        1,
        "invalid_argument",
    );
    let message = error["message"].as_str().unwrap();
    assert!(
        message.contains("entity_key_invalid")
            && message.contains("`mr`")
            && message.contains("`software`"),
        "{message}"
    );
    assert_eq!(
        error["recovery"]["suggestions"],
        json!({"mr:WebApp !61": "mr:webapp!61"})
    );
    assert_eq!(
        error["details"]["violations"][0]["suggestion"],
        "mr:webapp!61"
    );
    assert_eq!(error["details"]["violations"][0]["field"], "entities");
    assert_eq!(error["details"]["violations"][0]["index"], 0);
}

#[test]
fn an_untyped_key_finds_its_entity() {
    let server = TestServer::new();
    server.ok(&["write", "--entity", "host:node1", "x"]);
    let error = fault(
        &server.run(&["write", "--entity", "Node1", "y"]),
        1,
        "invalid_argument",
    );
    assert_eq!(rule(&error), "entity_untyped");
    assert_eq!(
        error["recovery"]["suggestions"],
        json!({"Node1": "host:node1"})
    );
}

#[test]
fn suggestions_disclose_no_disallowed_scope() {
    let run = |with_hidden: bool| {
        let home = TestHome::new();
        {
            let server = TestServer::start(home.clone(), &[], &[]);
            server.ok(&["write", "--scope", "work:a", "visible"]);
            if with_hidden {
                server.ok(&[
                    "write",
                    "--scope",
                    "home:a",
                    "--entity",
                    "host:node1",
                    "hidden",
                ]);
            }
        }
        restricted(&home);
        let server = TestServer::start(home, &[], &[]);
        fault(
            &server.run(&["write", "--scope", "work:a", "--entity", "Node1", "x"]),
            1,
            "invalid_argument",
        )
    };
    let with = run(true);
    assert_eq!(with, run(false));
    assert_eq!(rule(&with), "entity_untyped");
    assert_eq!(with["recovery"]["suggestions"], json!({}));
    assert_eq!(with["details"]["violations"][0]["suggestion"], Value::Null);
}

// ─── Relations (task 10.1) ───────────────────────────────────────────────────

const SESSION: &str = "session:01abcdef-0000-4000-8000-000000000001";

/// A vocabulary with the D11 `worked_on` relation and its roles.
fn work() -> Value {
    json!({
        "name": "work",
        "description": "Work history",
        "entities": [
            {"name": "pr", "pattern": "^[a-z0-9][a-z0-9._-]*#[0-9]+$", "case": "lower",
             "description": "Pull request", "examples": ["demo#1"]},
            {"name": "session", "case": "lower", "description": "Agent session", "examples": []}
        ],
        "relations": [
            {"name": "worked_on", "from": ["session"], "to": ["entity", "memory"],
             "description": "Worked on, in a role", "roles": ["operator", "worker", "reviewer"]}
        ]
    })
}

#[test]
fn ends_must_be_allowed() {
    let server = bound_server("project:*");
    let link = |from: &str| {
        server.run(&[
            "--scope",
            "project:a",
            "link",
            "add",
            from,
            "mr:demo!1",
            "--relation",
            "stacked_on",
        ])
    };
    assert_eq!(ok(&link("mr:demo!2"))["changed"], true);
    let error = fault(&link("host:node1"), 1, "invalid_argument");
    assert_eq!(rule(&error), "relation_end_not_allowed", "{error}");
    // Nothing was written: the refused end created no entity.
    fault(
        &server.run(&["entity", "show", "host:node1"]),
        3,
        "not_found",
    );
}

#[test]
fn unknown_relations_and_roles_are_refused() {
    let server = bound_server("project:*");
    apply(&server, &work());
    server.ok(&["package", "bind", "work", "project:*"]);
    let a = server.ok(&["write", "--scope", "project:a", "a"])["memory"]["id"].clone();
    let b = server.ok(&["write", "--scope", "project:a", "b"])["memory"]["id"].clone();
    let (a, b) = (a.as_str().unwrap(), b.as_str().unwrap());
    let error = fault(
        &server.run(&["link", "add", a, b, "--relation", "split_from"]),
        1,
        "invalid_argument",
    );
    assert_eq!(rule(&error), "relation_unknown", "{error}");
    let error = fault(
        &server.run(&[
            "--scope",
            "project:a",
            "link",
            "add",
            SESSION,
            "pr:demo#1",
            "--relation",
            "worked_on",
            "--role",
            "boss",
        ]),
        1,
        "invalid_argument",
    );
    assert_eq!(rule(&error), "relation_role_not_allowed", "{error}");
    assert_eq!(error["details"]["violations"][0]["package"], "work");
}

// ─── Packages describe data (change add-knowledge-packages) ──────────────────

fn package_with(types: Value, kinds: Value, relations: Value) -> Value {
    json!({"name":"probe","description":"Probe","kinds":kinds,"types":types,"relations":relations})
}

fn fact(fields: Value, extra: Value) -> Value {
    let mut ty =
        json!({"kind":"fact","description":"A probe type","behavior":"record","fields":fields});
    for (key, value) in extra.as_object().cloned().unwrap_or_default() {
        ty[key] = value;
    }
    json!({"t": ty})
}

#[test]
fn check_a_definition_before_use() {
    let server = TestServer::new();
    apply(&server, &software());
    let cases = [
        // unknown field type
        (
            package_with(
                fact(json!({"a":{"type":"decimal"}}), json!({})),
                json!({}),
                json!([]),
            ),
            "types.t.fields.a",
        ),
        // default outside an enum
        (
            package_with(
                fact(
                    json!({"a":{"type":"enum","values":["x"],"default":"y"}}),
                    json!({}),
                ),
                json!({}),
                json!([]),
            ),
            "types.t.fields.a",
        ),
        // missing kind definition
        (
            package_with(
                json!({"t":{"kind":"ghost","description":"d","behavior":"record"}}),
                json!({}),
                json!([]),
            ),
            "types.t.kind",
        ),
        // malformed derived edge: not an entity field
        (
            package_with(
                fact(
                    json!({"a":{"type":"string"}}),
                    json!({"derive":[{"from":"a","relation":"related","to":"a"}]}),
                ),
                json!({}),
                json!([]),
            ),
            "derive[0]",
        ),
        // current without identity
        (
            package_with(
                fact(
                    json!({"a":{"type":"string","required":true}}),
                    json!({"behavior":"current"}),
                ),
                json!({}),
                json!([]),
            ),
            "types.t.identity",
        ),
        // optional identity component
        (
            package_with(
                fact(
                    json!({"a":{"type":"string"}}),
                    json!({"behavior":"current","identity":["a"]}),
                ),
                json!({}),
                json!([]),
            ),
            "types.t.identity",
        ),
        // matching patches on an event
        (
            package_with(
                fact(json!({}), json!({"behavior":"event","on_match":"patch"})),
                json!({}),
                json!([]),
            ),
            "types.t",
        ),
        // insight is reserved
        (
            package_with(
                json!({"t":{"kind":"insight","description":"d","behavior":"record"}}),
                json!({}),
                json!([]),
            ),
            "types.t.kind",
        ),
    ];
    for (definition, path) in cases {
        let file = server.home.path().join("probe.json");
        fs::write(&file, definition.to_string()).unwrap();
        let error = fault(
            &server.run(&["package", "apply", "--in", file.to_str().unwrap()]),
            1,
            "invalid_argument",
        );
        assert!(
            error["message"].as_str().unwrap().contains(path),
            "{path}: {error}"
        );
        let missing = server.run(&["catalog", "--package", "probe"]);
        fault(&missing, 3, "not_found");
    }
    // A duplicate field is refused rather than silently keeping the last one.
    let file = server.home.path().join("probe.json");
    fs::write(
        &file,
        r#"{"name":"probe","description":"Probe","types":{"t":{"kind":"fact",
        "description":"A probe type","behavior":"record",
        "fields":{"a":{"type":"string"},"a":{"type":"integer"}}}}}"#,
    )
    .unwrap();
    let error = fault(
        &server.run(&["package", "apply", "--in", file.to_str().unwrap()]),
        1,
        "invalid_argument",
    );
    assert!(
        error["message"]
            .as_str()
            .unwrap()
            .contains("duplicate name `a`"),
        "{error}"
    );
    fault(
        &server.run(&["catalog", "--package", "probe"]),
        3,
        "not_found",
    );
    // A valid current type installs.
    let good = package_with(
        fact(
            json!({"a":{"type":"string","required":true}}),
            json!({"behavior":"current","identity":["a"],"on_match":"patch"}),
        ),
        json!({}),
        json!([]),
    );
    assert_eq!(apply(&server, &good)["version"], 1);
}

fn inventory(required: bool) -> Value {
    let mut fields = json!({
        "tag": {"type": "string", "required": true},
        "note": {"type": "string"}
    });
    if required {
        fields["priority"] = json!({"type": "enum", "values": ["low", "normal"],
            "required": true, "default": "normal"});
    }
    json!({"name": "inventory", "description": "Assets", "types": {"asset": {
        "description": "One asset", "kind": "fact", "behavior": "record", "fields": fields}}})
}

#[test]
fn persisted_privacy_filters_package_check_before_the_diagnostic_limit() {
    let server = TestServer::new();
    apply(&server, &inventory(false));
    server.ok(&["package", "bind", "inventory", "fixture:*"]);
    let names = ["fixture:z", "fixture:y", "fixture:x"];
    let levels = ["normal", "private", "confidential"];
    let records = std::array::from_fn::<_, 3, _>(|i| {
        let scope = names[i];
        let row = server.ok(&[
            "write",
            "--scope",
            scope,
            "--type",
            "asset",
            "--fields",
            r#"{"tag":"fixture"}"#,
        ]);
        server.ok(&[
            "maintenance",
            "describe-scope",
            scope,
            "--privacy",
            levels[i],
        ]);
        row["memory"]["id"].as_str().unwrap().to_owned()
    });
    apply(&server, &inventory(true));
    for (i, level) in levels.into_iter().enumerate() {
        let result = server.ok(&[
            "package",
            "check",
            "--name",
            "inventory",
            "--scope",
            "fixture:*",
            "--privacy",
            level,
            "--limit",
            "1",
        ]);
        assert_eq!(result["check"]["total"], i + 1, "{result}");
        assert_eq!(result["check"]["items"][0]["memory"], records[i]);
        for omitted in &records[i + 1..] {
            assert!(!result.to_string().contains(omitted));
        }
    }
    let result = server.ok(&[
        "package",
        "check",
        "--name",
        "inventory",
        "--scope",
        names[2],
    ]);
    assert_eq!(result["check"]["total"], 1);
    assert_eq!(result["check"]["items"][0]["memory"], records[2]);

    server.ok(&["package", "unbind", "inventory", "fixture:*"]);
    server.ok(&["package", "bind", "inventory", names[2]]);
    let broad = [
        "package",
        "check",
        "--name",
        "inventory",
        "--scope",
        "fixture:*",
    ];
    fault(&server.run(&broad), 3, "not_found");
    let mut elevated = broad.to_vec();
    elevated.extend(["--privacy", "confidential"]);
    assert!(server.ok(&elevated)["check"]["total"].is_number());
}

#[test]
fn new_requirements_do_not_invent_facts() {
    let server = TestServer::new();
    apply(&server, &inventory(false));
    server.ok(&["package", "bind", "inventory", "*"]);
    let old =
        server.ok(&["write", "--type", "asset", "--fields", r#"{"tag":"a1"}"#])["memory"]["id"]
            .as_str()
            .unwrap()
            .to_owned();
    assert_eq!(
        server.ok(&["get", &old])["memories"][0]["validation"]["status"],
        "complete"
    );
    let changed = apply(&server, &inventory(true));
    assert_eq!(changed["changed"], true, "{changed}");
    // The old record is incomplete when read, with no new version and no invented value.
    let read = &server.ok(&["get", &old])["memories"][0];
    assert_eq!(read["validation"]["status"], "incomplete", "{read}");
    assert_eq!(read["validation"]["issues"][0]["field"], "priority");
    assert_eq!(read["validation"]["issues"][0]["code"], "missing_required");
    assert_eq!(read["version"], 1);
    assert!(read["fields"].get("priority").is_none());
    assert_eq!(server.ok(&["history", &old])["versions"], json!([]));
    let checked = server.ok(&["package", "check"])["check"].clone();
    let field = checked["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["kind"] == "field")
        .unwrap_or_else(|| panic!("{checked}"));
    assert_eq!(field["memory"], old.as_str());
    assert_eq!(field["value"], "priority");
    assert_eq!(field["rule"], "missing_required");
    // A new write gets the default; the old record can be completed in place.
    let fresh = server.ok(&["write", "--type", "asset", "--fields", r#"{"tag":"a2"}"#]);
    assert_eq!(fresh["memory"]["fields"]["priority"], "normal");
    assert_eq!(fresh["memory"]["validation"]["status"], "complete");
    let patched = server.ok(&[
        "write",
        "--id",
        &old,
        "--fields",
        r#"{"priority":"low"}"#,
        "--expected-version",
        "1",
    ]);
    assert_eq!(patched["memory"]["validation"]["status"], "complete");
    assert_eq!(patched["memory"]["version"], 2);
    assert_eq!(
        server.ok(&["package", "check"])["check"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|i| i["kind"] == "field")
            .count(),
        0
    );
}

/// Catalog entries name their package; a definition does not.
fn strip(items: &Value) -> Value {
    Value::Array(
        items
            .as_array()
            .unwrap()
            .iter()
            .map(|item| {
                let mut item = item.clone();
                item.as_object_mut().unwrap().remove("package");
                item
            })
            .collect(),
    )
}

fn names(items: &Value) -> Vec<&str> {
    items
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["name"].as_str().unwrap())
        .collect()
}

// ─── Discovery (change simplify-knowledge-access) ────────────────────────────

fn commitments(server: &TestServer, pattern: &str) {
    let file = format!(
        "{}/docs/packages/commitments.toml",
        env!("CARGO_MANIFEST_DIR")
    );
    server.ok(&["package", "apply", "--in", &file]);
    server.ok(&["package", "bind", "commitments", pattern]);
}

#[test]
fn an_unfamiliar_agent_discovers_a_useful_question() {
    let server = TestServer::new();
    commitments(&server, "*");
    let found = server.ok(&["catalog", "--scope", "personal", "--search", "commitment"]);
    let ty = &found["types"][0];
    assert_eq!(ty["name"], "commitment");
    assert_eq!(
        ty["fields"]["status"]["values"],
        json!(["open", "waiting", "done", "cancelled"])
    );
    assert_eq!(
        ty["fields"]["beneficiary"]["accepts"],
        json!(["person", "agent", "org"])
    );
    assert_eq!(ty["fields"]["beneficiary"]["required"], true);
    let view = &found["views"][0];
    assert_eq!(view["name"], "commitments.by-person");
    assert!(
        view["description"]
            .as_str()
            .unwrap()
            .contains("Open promises")
    );
    assert_eq!(view["parameters"]["person"]["type"], "entity");
    assert_eq!(view["version"], 1);
    // The search needs no embedding endpoint and no prior write, and matches only what it names.
    let none = server.ok(&["catalog", "--scope", "personal", "--search", "zzz-nothing"]);
    assert!(none["types"].as_array().is_none_or(|t| t.is_empty()));
    assert!(none["views"].as_array().is_none_or(|t| t.is_empty()));
    // The view's query is shown by name, enough to run it in one more call.
    let shown = server.ok(&[
        "catalog",
        "--scope",
        "personal",
        "--view",
        "commitments.by-person",
    ]);
    assert_eq!(shown["views"][0]["query"]["type"], "commitment");
}

#[test]
fn discovery_discloses_nothing_outside_the_policy() {
    let home = TestHome::new();
    {
        let server = TestServer::start(home.clone(), &[], &[]);
        commitments(&server, "home:*");
        server.ok(&["write", "--scope", "work:a", "--kind", "fact", "Visible"]);
        server.ok(&["write", "--scope", "home:x", "--kind", "fact", "Hidden"]);
        let file = server.home.path().join("view.json");
        fs::write(
            &file,
            json!({"name":"private","description":"Hidden question","query":{"kind":"fact"}})
                .to_string(),
        )
        .unwrap();
        server.ok(&["saved", "add", file.to_str().unwrap(), "--scope", "home:x"]);
    }
    restricted(&home);
    let server = TestServer::start(home, &[], &[]);
    // The package is bound only outside the policy: no binding, view or type leaks.
    let all = server.ok(&["catalog", "--search", "private"]).to_string();
    assert!(
        !all.contains("Hidden") && !all.contains("local.private"),
        "{all}"
    );
    fault(
        &server.run(&["catalog", "--package", "commitments"]),
        3,
        "not_found",
    );
    // Unknown or invisible definitions are not found; a forbidden scope is refused.
    fault(
        &server.run(&["catalog", "--view", "commitments.nothing"]),
        3,
        "not_found",
    );
    fault(
        &server.run(&["catalog", "--view", "local.private", "--scope", "work:a"]),
        3,
        "not_found",
    );
    fault(
        &server.run(&["catalog", "--scope", "home:x"]),
        3,
        "permission_denied",
    );
    // A pattern is not a literal scope for a lookup.
    fault(
        &server.run(&["catalog", "--scope", "work:*"]),
        1,
        "invalid_argument",
    );
    // Nor can the hidden view run.
    fault(
        &server.run(&["query", "--scope", "work:a", "--view", "local.private"]),
        3,
        "not_found",
    );
}

// ─── Package file formats ────────────────────────────────────────────────────

const DEMO_JSON: &str = r#"{
  "name": "demo",
  "description": "Format parity",
  "entities": [
    {"name": "ticket", "pattern": "^[a-z]+-[0-9]+$", "case": "lower", "description": "A ticket", "examples": ["abc-12"]}
  ],
  "relations": [
    {"name": "blocks", "from": ["ticket"], "to": ["ticket"], "description": "Blocks", "roles": []}
  ],
  "kinds": {"task": {"description": "Work to do"}},
  "types": {
    "task": {
      "kind": "task",
      "description": "A task",
      "behavior": "record",
      "fields": {
        "status": {"type": "enum", "values": ["open", "done"], "default": "open"},
        "points": {"type": "integer"},
        "due": {"type": "date", "default": "2026-01-02"}
      }
    }
  }
}"#;

const DEMO_YAML: &str = r#"
name: demo
description: Format parity
entities:
  - {name: ticket, pattern: '^[a-z]+-[0-9]+$', case: lower, description: A ticket, examples: [abc-12]}
relations:
  - {name: blocks, from: [ticket], to: [ticket], description: Blocks, roles: []}
kinds:
  task: {description: Work to do}
types:
  task:
    kind: task
    description: A task
    behavior: record
    fields:
      status: {type: enum, values: [open, done], default: open}
      points: {type: integer}
      due: {type: date, default: "2026-01-02"}
"#;

const DEMO_TOML: &str = r#"
name = "demo"
description = "Format parity"
entities = [
  { name = "ticket", pattern = '^[a-z]+-[0-9]+$', case = "lower", description = "A ticket", examples = ["abc-12"] },
]
relations = [
  { name = "blocks", from = ["ticket"], to = ["ticket"], description = "Blocks", roles = [] },
]

[kinds.task]
description = "Work to do"

[types.task]
kind = "task"
description = "A task"
behavior = "record"

[types.task.fields]
status = { type = "enum", values = ["open", "done"], default = "open" }
points = { type = "integer" }
due = { type = "date", default = 2026-01-02 }
"#;

fn apply_text(server: &TestServer, name: &str, text: &str) -> std::process::Output {
    let file = server.home.path().join(name);
    fs::write(&file, text).unwrap();
    server.run(&["package", "apply", "--in", file.to_str().unwrap()])
}

#[test]
fn schema_narrowing_blocks_hidden_records_without_disclosing_them() {
    let home = TestHome::new();
    let mut server = TestServer::start(home.clone(), &[], &[]);
    let file = home.path().join("narrowing.json");
    let mut definition = json!({"name":"samples","description":"Synthetic","types":{"sample_note":{
        "kind":"note","description":"Sample","behavior":"record",
        "fields":{"label":{"type":"string"},"secret_field":{"type":"string"}}}}});
    apply(&server, &definition);
    server.ok(&["package", "bind", "samples", "*"]);
    let write = |scope, fields| {
        server.ok(&[
            "write",
            "--scope",
            scope,
            "--type",
            "sample_note",
            "--fields",
            fields,
        ])["memory"]["id"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let open = write("fixture:open", r#"{"label":"ok"}"#);
    let hidden = write(
        "fixture:hidden",
        r#"{"secret_field":"synthetic confidential value"}"#,
    );
    server.ok(&[
        "maintenance",
        "describe-scope",
        "fixture:hidden",
        "--privacy",
        "confidential",
    ]);
    let events = server.ok(&["events"]);
    for mixed in [false, true] {
        let fields = definition["types"]["sample_note"]["fields"]
            .as_object_mut()
            .unwrap();
        fields.remove("secret_field");
        if mixed {
            fields.remove("label");
        }
        fs::write(&file, definition.to_string()).unwrap();
        let args = ["package", "apply", "--in", file.to_str().unwrap()];
        for extra in [&[][..], &["--dry-run"][..]] {
            let error = fault(
                &server.run(&[args.as_slice(), extra].concat()),
                3,
                "invalid_state",
            );
            let serialized = error.to_string();
            for private in [
                &hidden,
                "secret_field",
                "fixture:hidden",
                "synthetic confidential value",
            ] {
                assert!(!serialized.contains(private), "{error}");
            }
            assert_eq!(error["details"]["total"], usize::from(mixed));
            assert_eq!(error["details"]["warnings"].as_array().unwrap().len(), 1);
            assert_eq!(
                error["details"]["warnings"][0]["counts"],
                json!({"confidential": 1})
            );
            assert_eq!(serialized.contains(&open), mixed);
        }
        assert_eq!(server.ok(&["events"]), events);
        assert!(
            server.ok(&["catalog", "--type", "sample_note"])["types"][0]["fields"]
                .get("secret_field")
                .is_some()
        );
    }
    assert!(server.stop().success());
    let admin = TestServer::start(home, &[], &[]);
    let error = fault(
        &admin.run(&[
            "package",
            "apply",
            "--in",
            file.to_str().unwrap(),
            "--dry-run",
            "--privacy",
            "confidential",
        ]),
        3,
        "invalid_state",
    );
    assert_eq!(error["details"]["total"], 2);
    assert!(error.to_string().contains(&hidden));
    assert!(error["details"].get("warnings").is_none());
    let mut admin = admin;
    let home = admin.home.clone();
    assert!(admin.stop().success());
    let restricted = TestServer::start(home, &["--allow-scope", "fixture:open"], &[]);
    for flags in [&[][..], &["--dry-run"][..]] {
        let error = fault(
            &restricted.run(
                &[
                    &[
                        "package",
                        "apply",
                        "--in",
                        file.to_str().unwrap(),
                        "--privacy",
                        "confidential",
                    ][..],
                    flags,
                ]
                .concat(),
            ),
            3,
            "permission_denied",
        );
        assert!(!error.to_string().contains(&hidden));
        assert!(error.get("details").is_none());
    }
}

#[test]
fn type_expiry_preview_limits_visible_groups_not_changes() {
    let server = TestServer::new();
    let definition = json!({"name":"samples","description":"Synthetic","types":{"sample_note":{
        "kind":"note","description":"Sample","behavior":"record",
        "fields":{"status":{"type":"enum","values":["open","closed"]}}}}});
    apply(&server, &definition);
    server.ok(&["package", "bind", "samples", "*"]);
    let ids = ["a", "b", "hidden"].map(|scope| {
        server.ok(&[
            "write",
            "--scope",
            scope,
            "--type",
            "sample_note",
            "--fields",
            r#"{"status":"closed"}"#,
        ])["memory"]["id"]
            .as_str()
            .unwrap()
            .to_owned()
    });
    server.ok(&[
        "maintenance",
        "describe-scope",
        "hidden",
        "--privacy",
        "confidential",
    ]);
    let file = server.home.path().join("preview.json");
    let mut definition = definition;
    for (field, state) in [("statuz", "closed"), ("status", "closd")] {
        definition["types"]["sample_note"]["expire"] = json!({"after":"1d","when":{field:state}});
        fs::write(&file, definition.to_string()).unwrap();
        let error = fault(
            &server.run(&[
                "package",
                "apply",
                "--in",
                file.to_str().unwrap(),
                "--dry-run",
            ]),
            1,
            "invalid_argument",
        );
        let message = error["message"].as_str().unwrap();
        assert!(
            message.contains(&format!("expire.when.{field}")) && message.contains("status"),
            "{error}"
        );
    }
    definition["types"]["sample_note"]["expire"] = json!({"after":"1d","when":{"status":"closed"}});
    fs::write(&file, definition.to_string()).unwrap();
    let before = server.ok(&["events"]);
    let args = ["package", "apply", "--in", file.to_str().unwrap()];
    let result = server.ok(&[args.as_slice(), &["--dry-run", "--limit", "1"]].concat());
    assert_eq!(result["preview"]["total"], 2);
    assert_eq!(result["preview"]["groups"].as_array().unwrap().len(), 1);
    assert_eq!(result["preview"]["groups"][0]["scope"], "a");
    assert_eq!(result["preview"]["warnings"].as_array().unwrap().len(), 1);
    assert_eq!(result["preview"]["warnings"][0]["code"], "privacy");
    assert_eq!(
        result["preview"]["warnings"][0]["counts"],
        json!({"confidential":1})
    );
    assert_eq!(result["preview"]["truncated"], true);
    assert_eq!(server.ok(&["events"]), before);
    fault(&server.run(&args), 1, "confirmation_required");
    server.ok(&[args.as_slice(), &["--yes"]].concat());
    for id in ids {
        assert_eq!(
            server.ok(&["get", &id])["memories"][0]["expires_at_source"],
            "type"
        );
    }
    assert_eq!(server.ok(&args)["changed"], false);
}

#[cfg(feature = "test-hooks")]
#[test]
fn retention_preview_caps_groups_without_capping_the_package_change() {
    let home = TestHome::new();
    let db = home.path().join("preview.db");
    let start = || {
        TestServer::start(
            TestHome::new(),
            &["--db", db.to_str().unwrap()],
            &[("MEMI_TEST_NOW", "2026-05-04T00:00:00Z")],
        )
    };
    let mut definition = json!({"name":"samples","description":"Synthetic","types":{"sample_note":{
        "kind":"note","description":"Sample","behavior":"record"}}});
    let mut setup = start();
    apply(&setup, &definition);
    setup.ok(&["package", "bind", "samples", "*"]);
    assert!(setup.stop().success());
    let seed = rusqlite::Connection::open(&db).unwrap();
    seed.execute_batch("WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<1001)
        INSERT INTO scopes(name,created_at,updated_at)
        SELECT printf('preview:%04d',i),'2026-05-01T00:00:00.000000Z','2026-05-01T00:00:00.000000Z' FROM n;
        INSERT INTO memories(public_id,scope_id,kind,summary,text,text_hash,source,created_at,updated_at,type)
        SELECT printf('01940000-0000-7000-8000-%012d',id),id,'note','Synthetic','Synthetic','fixture','test',created_at,updated_at,'sample_note'
        FROM scopes WHERE name LIKE 'preview:%';").unwrap();
    drop(seed);
    let mut server = start();
    definition["types"]["sample_note"]["expire"] = json!({"after":"1d"});
    definition["types"]["sample_note"]["forget"] = json!({"after":"7d", "only_if_linked":true});
    let file = server.home.path().join("preview.json");
    fs::write(&file, definition.to_string()).unwrap();
    let args = ["package", "apply", "--in", file.to_str().unwrap()];
    let before = server.ok(&["events"]);
    let preview = server.ok(&[args.as_slice(), &["--dry-run", "--limit", "1000"]].concat());
    assert_eq!(preview["preview"]["total"], 1001);
    assert_eq!(preview["preview"]["truncated"], true);
    assert_eq!(preview["preview"]["groups"].as_array().unwrap().len(), 1000);
    assert_eq!(preview["preview"]["groups"][999]["scope"], "preview:1000");
    assert_eq!(preview["preview"]["groups"][999]["scheduled_forgetting"], 1);
    assert_eq!(preview["preview"]["groups"][999]["waiting_for_link"], 1);
    assert_eq!(server.ok(&["events"]), before);
    assert_eq!(server.ok(&["stats"])["states"]["live"], 1001);
    server.ok(&[args.as_slice(), &["--yes"]].concat());
    assert_eq!(server.ok(&["stats"])["states"]["expired"], 1001);
    assert_eq!(
        server.ok(&["query", "--scope", "preview:1001", "--state", "expired"])["items"][0]["forget_wait"],
        "delay"
    );
    assert_eq!(server.ok(&args)["changed"], false);
    assert!(server.stop().success());
    let db = rusqlite::Connection::open(&db).unwrap();
    assert_eq!(
        db.query_row("SELECT count(*) FROM memory_versions", [], |row| row
            .get::<_, i64>(0))
            .unwrap(),
        0
    );
    assert_eq!(
        db.query_row(
            "SELECT count(*) FROM memory_cleanup WHERE due_at='2026-05-11T00:00:00.000000Z'",
            [],
            |row| row.get::<_, i64>(0)
        )
        .unwrap(),
        1001
    );
}

#[test]
fn invalid_type_limits_leave_definition_binding_records_and_events_unchanged() {
    let server = TestServer::new();
    let definition = json!({"name":"testlimits", "description":"Synthetic limits",
        "types":{"sample_note":{"kind":"note", "behavior":"record", "description":"Sample",
            "fields":{"rating":{"type":"integer"}}}}});
    apply(&server, &definition);
    server.ok(&["package", "bind", "testlimits", "samples"]);
    let written = server.ok(&[
        "write",
        "--scope",
        "samples",
        "--type",
        "sample_note",
        "record",
    ]);
    let id = written["memory"]["id"].as_str().unwrap();
    let catalog = || server.ok(&["catalog", "--scope", "samples", "--type", "sample_note"]);
    let get = || server.ok(&["get", id])["memories"][0]["summary"].clone();
    let events = || server.ok(&["events", "--limit", "20"]);
    let before = (catalog(), get(), events());
    assert!(before.0["types"][0].get("limits").is_none());
    assert!(before.0["types"][0].get("embed").is_none());
    let mut invalid = definition.clone();
    invalid["types"]["sample_note"]["embed"] = json!("false");
    let error = fault(&ok_or_fault(&server, &invalid), 1, "invalid_argument");
    assert!(
        error["message"]
            .as_str()
            .unwrap()
            .contains("types.sample_note.embed")
    );
    assert_eq!((catalog(), get(), events()), before);
    for (limits, path) in [
        (json!({}), "types.sample_note.limits"),
        (json!({"summary":{}}), "types.sample_note.limits.summary"),
        (
            json!({"summary":{"warn_above":0}}),
            "types.sample_note.limits.summary.warn_above",
        ),
        (
            json!({"summary":{"refuse_above":-1}}),
            "types.sample_note.limits.summary.refuse_above",
        ),
        (
            json!({"text":{"warn_above":1}}),
            "types.sample_note.limits.text",
        ),
        (
            json!({"fields":{"rating":{"warn_above":2}}}),
            "types.sample_note.limits.fields.rating",
        ),
    ] {
        let mut invalid = definition.clone();
        invalid["types"]["sample_note"]["limits"] = limits;
        let error = fault(&ok_or_fault(&server, &invalid), 1, "invalid_argument");
        assert!(error["message"].as_str().unwrap().contains(path), "{error}");
        assert_eq!((catalog(), get(), events()), before);
    }
}

#[test]
fn the_same_package_from_json_yaml_and_toml_is_one_definition() {
    let server = TestServer::new();
    let first = ok(&apply_text(&server, "demo.json", DEMO_JSON));
    assert_eq!(
        (first["version"].clone(), first["changed"].clone()),
        (json!(1), json!(true))
    );
    let stored = server.ok(&["catalog", "--package", "demo"]);
    for (name, text) in [
        ("demo.yaml", DEMO_YAML),
        ("demo.yml", DEMO_YAML),
        ("demo.toml", DEMO_TOML),
        ("DEMO.TOML", DEMO_TOML),
    ] {
        let again = ok(&apply_text(&server, name, text));
        assert_eq!(
            (again["version"].clone(), again["changed"].clone()),
            (json!(1), json!(false)),
            "{name}"
        );
        assert_eq!(
            server.ok(&["catalog", "--package", "demo"]),
            stored,
            "{name}"
        );
    }
}

#[test]
fn each_format_installs_the_same_definition_in_a_fresh_store() {
    let mut shown = Vec::new();
    for (name, text) in [
        ("demo.json", DEMO_JSON),
        ("demo.yaml", DEMO_YAML),
        ("demo.toml", DEMO_TOML),
    ] {
        let server = TestServer::new();
        let applied = ok(&apply_text(&server, name, text));
        assert_eq!(applied["changed"], json!(true), "{name}");
        shown.push(server.ok(&["catalog", "--package", "demo"]));
    }
    assert_eq!(shown[0], shown[1]);
    assert_eq!(shown[0], shown[2]);
    assert_eq!(shown[0]["packages"][0]["version"], json!(1));
}

#[test]
fn a_syntax_error_names_file_format_and_position() {
    let server = TestServer::new();
    for (name, text, format, line) in [
        (
            "bad.json",
            "{\n  \"name\": \"demo\",\n  oops\n}",
            "JSON",
            "line 3",
        ),
        (
            "bad.yaml",
            "name: demo\nentities: [a, b\nkinds: x\n",
            "YAML",
            "line ",
        ),
        (
            "bad.toml",
            "name = \"demo\"\nentities = oops\n",
            "TOML",
            "line 2",
        ),
    ] {
        let output = apply_text(&server, name, text);
        let error = fault(&output, 1, "invalid_argument");
        let message = error["message"].as_str().unwrap();
        assert!(message.contains(name), "{message}");
        assert!(message.contains(&format!("({format}): ")), "{message}");
        assert!(message.contains(line), "{message}");
        assert!(message.contains("column "), "{message}");
    }
    fault(
        &server.run(&["catalog", "--package", "demo"]),
        3,
        "not_found",
    );
}

#[test]
fn an_unknown_extension_is_refused() {
    let server = TestServer::new();
    for name in ["demo.txt", "demo", "demo.json.bak"] {
        let error = fault(&apply_text(&server, name, DEMO_JSON), 1, "invalid_argument");
        let message = error["message"].as_str().unwrap();
        for extension in [".json", ".yaml", ".yml", ".toml"] {
            assert!(message.contains(extension), "{name}: {message}");
        }
    }
    // Package apply has no standard-input form, so `-` is not a supported file either.
    let output = server.home.run_script(&format!(
        "printf '%s' '{}' | \"$MEMI_BIN\" package apply --in -",
        DEMO_JSON.replace('\n', " ")
    ));
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stdout).contains(".toml"));
    fault(
        &server.run(&["catalog", "--package", "demo"]),
        3,
        "not_found",
    );
}

#[test]
fn a_yaml_merge_key_is_not_expanded_and_is_refused() {
    let server = TestServer::new();
    let top = format!("{DEMO_YAML}<<: {{views: {{}}}}\n");
    let fields = DEMO_YAML.replace(
        "      points: {type: integer}\n",
        "      points: &int {type: integer}\n      <<: *int\n",
    );
    for (name, text) in [("top.yaml", top), ("fields.yaml", fields)] {
        let error = fault(&apply_text(&server, name, &text), 1, "invalid_argument");
        let message = error["message"].as_str().unwrap();
        assert!(message.contains("<<"), "{name}: {message}");
    }
    fault(
        &server.run(&["catalog", "--package", "demo"]),
        3,
        "not_found",
    );
}

#[test]
fn json_on_standard_input_still_works_for_other_inputs() {
    let server = TestServer::new();
    apply_text(&server, "demo.toml", DEMO_TOML);
    server.ok(&["package", "bind", "demo", "s"]);
    let output = server.home.run_script(
        "printf '%s' '{\"scopes\":[\"s\"],\"type\":\"task\"}' | \"$MEMI_BIN\" query --in -",
    );
    assert!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
