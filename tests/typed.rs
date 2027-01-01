//! typed-memory scenarios and the starter packages (change add-knowledge-packages).

mod support;

use std::fs;

use serde_json::{Value, json};
use support::server::{TestServer, fault};

fn docs(name: &str) -> String {
    format!("{}/docs/packages/{name}.toml", env!("CARGO_MANIFEST_DIR"))
}

fn apply_starters(server: &TestServer) {
    for name in ["software", "personal", "infrastructure", "commitments"] {
        server.ok(&["package", "apply", "--in", &docs(name)]);
    }
    server.ok(&["package", "bind", "software", "project:*"]);
    for name in ["personal", "infrastructure", "commitments"] {
        server.ok(&["package", "bind", name, "*"]);
    }
}

fn write(server: &TestServer, request: Value) -> Value {
    let file = server.home.path().join(format!(
        "write-{}.json",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::write(&file, request.to_string()).unwrap();
    server.ok(&["write", "--in", file.to_str().unwrap()])
}

fn write_fails(server: &TestServer, request: Value) -> Value {
    let file = server.home.path().join("failing.json");
    fs::write(&file, request.to_string()).unwrap();
    let output = server.run(&["write", "--in", file.to_str().unwrap()]);
    assert!(!output.status.success(), "{output:?}");
    serde_json::from_slice::<Value>(&output.stdout).unwrap()["error"].clone()
}

fn patch(server: &TestServer, id: &str, version: i64, fields: Value) -> Value {
    server.ok(&[
        "write",
        "--id",
        id,
        "--expected-version",
        &version.to_string(),
        "--fields",
        &fields.to_string(),
    ])
}

#[test]
fn typed_length_limits_preserve_authored_values_and_rebuild_only_automatic_summaries() {
    let server = TestServer::new();
    let path = server.home.path().join("demo_limits.json");
    let mut definition = json!({
        "name":"demo_limits", "description":"Synthetic limits",
        "types":{"sample_note":{"kind":"note", "behavior":"record", "description":"Sample",
            "fields":{"summary":{"type":"string"}}}}
    });
    let install = |definition: &Value| {
        fs::write(&path, definition.to_string()).unwrap();
        server.ok(&["package", "apply", "--in", path.to_str().unwrap()]);
    };
    install(&definition);
    server.ok(&["package", "bind", "demo_limits", "notes"]);
    let body = format!("{} searchableword", "z".repeat(220));
    let automatic = write(
        &server,
        json!({"scope":"notes","type":"sample_note","text":body}),
    );
    let authored = write(
        &server,
        json!({"scope":"notes","type":"sample_note","text":"example","summary":body}),
    );
    assert_eq!(
        automatic["memory"]["summary"]
            .as_str()
            .unwrap()
            .chars()
            .count(),
        201
    );

    definition["types"]["sample_note"]["limits"] = json!({
        "summary":{"warn_above":200}, "fields":{"summary":{"warn_above":1,"refuse_above":2}}
    });
    install(&definition);
    let get = |write: &Value| {
        let response = server.ok(&["get", write["memory"]["id"].as_str().unwrap()]);
        response["memories"][0].clone()
    };
    let shortened = get(&automatic);
    assert_eq!(shortened["summary"], format!("{}\u{2026}", "z".repeat(199)));
    assert_eq!(shortened["version"], automatic["memory"]["version"]);
    assert_eq!(shortened["updated_at"], automatic["memory"]["updated_at"]);
    assert_eq!(get(&authored)["summary"], body);
    let written = write(
        &server,
        json!({"scope":"notes","type":"sample_note","fields":{"summary":"\u{e9}\u{6c34}"}}),
    );
    assert_eq!(written["warnings"][0]["path"], "fields.summary");
    assert_eq!(written["warnings"][0]["length"], 2);
    let refused = write_fails(
        &server,
        json!({"scope":"notes","writes":[
            {"type":"sample_note","text":"rolledbackmarker"},
            {"type":"sample_note","fields":{"summary":"\u{e9}\u{6c34}\u{e9}"}}
        ]}),
    );
    assert_eq!(refused["code"], "invalid_argument");
    assert!(
        refused["message"]
            .as_str()
            .unwrap()
            .contains("writes[1]: fields.summary has 3 characters")
    );
    let check = server.ok(&["package", "check"]);
    assert_eq!(check["check"]["total"], 2);
    definition["types"]["sample_note"]
        .as_object_mut()
        .unwrap()
        .remove("limits");
    install(&definition);
    assert_eq!(get(&automatic)["summary"], automatic["memory"]["summary"]);
}

#[test]
fn invented_names_use_all_four_type_settings() {
    let server = TestServer::new();
    let package = server.home.path().join("lumo.json");
    let settings = json!({"expire":{"after":"1d","when":{"tavi":"blue"}}, "forget":{"after":"7d"},
        "limits":{"fields":{"tavi":{"warn_above":3}}},"embed":false});
    let mut ty = settings.clone();
    ty.as_object_mut().unwrap().extend(json!({"kind":"note","description":"Sample", "behavior":"record", "fields":{"tavi":{"type":"string"}}}).as_object().unwrap().clone());
    fs::write(
        &package,
        json!({"name":"samples","description":"Synthetic","types":{"lumo":ty}}).to_string(),
    )
    .unwrap();
    server.ok(&["package", "apply", "--in", package.to_str().unwrap()]);
    server.ok(&["package", "bind", "samples", "test"]);
    let catalog = server.ok(&["catalog", "--scope", "test", "--type", "lumo"]);
    for (name, value) in settings.as_object().unwrap() {
        assert_eq!(catalog["types"][0][name], *value);
    }
    let saved = write(
        &server,
        json!({"scope":"test","type":"lumo","fields":{"tavi":"blue"}}),
    );
    assert_eq!(saved["memory"]["fields"]["tavi"], "blue");
    assert_eq!(saved["warnings"][0]["path"], "fields.tavi");
    assert_eq!(saved["memory"]["expires_at_source"], "type");
    assert_eq!(saved["memory"]["embedding"]["reason"], "type");
}

#[cfg(feature = "test-hooks")]
#[test]
fn a_kept_commitment_expires_only_when_the_effective_fields_match() {
    use support::server::TestHome;

    let home = TestHome::new();
    let start = |now| TestServer::start(home.clone(), &[], &[("MEMI_TEST_NOW", now)]);
    let mut before = start("2026-05-01T00:00:00Z");
    let file = home.path().join("commitments.toml");
    fs::write(&file, format!("{}\n[types.commitment.expire]\nafter = '7d'\nwhen.status = ['done', 'cancelled']\nwhen.responsible = 'person:alex'\n", fs::read_to_string(docs("commitments")).unwrap())).unwrap();
    before.ok(&["package", "apply", "--in", file.to_str().unwrap()]);
    before.ok(&["package", "bind", "commitments", "*"]);
    before.ok(&["write", "--entity", "person:alex", "Synthetic alias target"]);
    before.ok(&["entity", "alias", "person:alex", "person:alexander"]);
    let save = |responsible| {
        write(
            &before,
            json!({"type":"commitment", "fields":{
        "responsible":responsible,"beneficiary":"person:robin"}}),
        )
    };
    let matching = save("person:alexander");
    let other = save("person:other");
    let id = matching["memory"]["id"].as_str().unwrap();
    assert!(matching["memory"]["expires_at"].is_null());
    assert_eq!(matching["memory"]["fields"]["responsible"], "person:alex");
    let finish = |id| patch(&before, id, 1, json!({"status":"done"}));
    assert!(finish(other["memory"]["id"].as_str().unwrap())["memory"]["expires_at"].is_null());
    let kept = finish(id);
    assert_eq!(kept["memory"]["expires_at_source"], "type");
    assert_eq!(kept["memory"]["expires_at"], "2026-05-08T00:00:00.000000Z");
    assert!(before.stop().success());
    let after = start("2026-05-08T00:00:00Z");
    assert_eq!(
        after.ok(&["query", "--state", "expired"])["items"][0]["id"],
        id
    );
    let reopened = patch(&after, id, 2, json!({"status":"open"}));
    assert_eq!(reopened["memory"]["state"], "live");
    assert!(reopened["memory"].get("expires_at_source").is_none());
}

#[test]
fn starter_packages_apply_and_bind_together() {
    let server = TestServer::new();
    apply_starters(&server);
    let shown = server.ok(&["catalog", "--scope", "personal"]);
    let types: Vec<_> = shown["types"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_owned())
        .collect();
    assert!(
        ["birthday", "machine", "commitment"]
            .iter()
            .all(|t| types.iter().any(|n| n == t))
    );
    // A birthday accepts month and day without a year.
    let birthday = write(
        &server,
        json!({"scope":"personal","type":"birthday","fields":{"person":"person:alex","month":3,"day":14}}),
    );
    assert_eq!(
        birthday["memory"]["validation"]["status"], "complete",
        "{birthday}"
    );
    // The agent alternative exists only where software is bound: elsewhere the value stays an issue.
    let elsewhere = write(
        &server,
        json!({"scope":"personal","type":"commitment","text":"Review",
               "fields":{"responsible":"agent:reviewer","beneficiary":"person:alex"}}),
    );
    let issues = &elsewhere["memory"]["validation"]["issues"];
    assert_eq!(issues[0]["field"], "responsible", "{elsewhere}");
    assert_eq!(issues[0]["code"], "unresolved_entity");
    assert_eq!(issues[0]["rejected"], "agent:reviewer");
    let bound = write(
        &server,
        json!({"scope":"project:demo","type":"commitment","text":"Review",
               "fields":{"responsible":"agent:reviewer","beneficiary":"person:alex"}}),
    );
    assert_eq!(
        bound["memory"]["validation"]["status"], "complete",
        "{bound}"
    );
}

#[test]
fn one_promise_in_one_call_and_typos() {
    let server = TestServer::new();
    apply_starters(&server);
    let promise = write(
        &server,
        json!({"scope":"personal","type":"commitment","text":"Review the proposal",
               "fields":{"responsible":"person:me","beneficiary":"person:alex"}}),
    );
    let memory = &promise["memory"];
    assert_eq!(memory["version"], 1);
    assert_eq!(memory["kind"], "commitment");
    assert_eq!(memory["type"], "commitment");
    assert_eq!(memory["fields"]["status"], "open");
    assert_eq!(memory["entities"], json!(["person:alex", "person:me"]));
    assert!(
        memory["rendered_text"]
            .as_str()
            .unwrap()
            .contains("status: open")
    );
    assert_eq!(memory["text"], "Review the proposal");
    let typo = write_fails(
        &server,
        json!({"scope":"personal","type":"commitment","fields":{"statuz":"open"}}),
    );
    assert_eq!(typo["code"], "invalid_argument");
    assert!(
        typo["message"].as_str().unwrap().contains("statuz"),
        "{typo}"
    );
    let unbound = write_fails(
        &server,
        json!({"scope":"personal","type":"nothing","text":"x"}),
    );
    assert!(
        unbound["message"].as_str().unwrap().contains("catalog"),
        "{unbound}"
    );
    // Plain text needs nothing: untyped, no fields.
    let plain = server.ok(&["write", "Deploys run on Fridays"]);
    assert_eq!(plain["memory"]["kind"], "note");
    assert_eq!(plain["memory"]["type"], Value::Null);
    assert_eq!(plain["memory"]["fields"], json!({}));
    assert_eq!(plain["memory"]["validation"]["status"], "untyped");
}

#[test]
fn capture_first_then_clarify_and_bad_patches_keep_good_data() {
    let server = TestServer::new();
    apply_starters(&server);
    let id_of = |v: &Value| v["memory"]["id"].as_str().unwrap().to_owned();
    let captured = write(
        &server,
        json!({"scope":"personal","type":"commitment","text":"Send the notes",
               "fields":{"responsible":"person:me","due":"2027-02-31"}}),
    );
    let id = id_of(&captured);
    let memory = &captured["memory"];
    assert_eq!(memory["validation"]["status"], "incomplete");
    let fields: Vec<_> = memory["validation"]["issues"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["field"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(fields, ["beneficiary", "due"]);
    assert!(memory["fields"].get("due").is_none());
    let fixed = patch(
        &server,
        &id,
        1,
        json!({"beneficiary":"person:alex","due":"2027-02-28"}),
    );
    assert_eq!(
        fixed["memory"]["validation"]["status"], "complete",
        "{fixed}"
    );
    assert_eq!(fixed["memory"]["version"], 2);
    assert_eq!(id_of(&fixed), id);
    // A bad patch leaves the valid deadline and shows the rejected input.
    let bad = patch(&server, &id, 2, json!({"due":"2027-13-01"}));
    assert_eq!(bad["memory"]["fields"]["due"], "2027-02-28");
    assert_eq!(
        bad["memory"]["validation"]["issues"][0]["rejected"],
        "2027-13-01"
    );
    let history = server.ok(&["history", &id]);
    assert_eq!(history["versions"].as_array().unwrap().len(), 2);
    // Clearing a date does not touch other fields or the text.
    let cleared = patch(&server, &id, 3, json!({"due":null}));
    assert!(cleared["memory"]["fields"].get("due").is_none());
    assert_eq!(cleared["memory"]["fields"]["beneficiary"], "person:alex");
    assert_eq!(cleared["memory"]["text"], "Send the notes");
    assert_eq!(cleared["memory"]["validation"]["status"], "complete");
    // A stale version is a conflict that reports the current fields.
    let stale = server.run(&[
        "write",
        "--id",
        &id,
        "--expected-version",
        "1",
        "--fields",
        "{\"status\":\"done\"}",
    ]);
    let error = fault(&stale, 3, "conflict");
    assert_eq!(error["details"]["version"], 4, "{error}");
}

#[test]
fn current_records_are_scoped_conflict_safe_and_render_without_stale_prose() {
    let server = TestServer::new();
    apply_starters(&server);
    let first = write(
        &server,
        json!({"scope":"fleet:home","type":"machine","text":"Primary development machine.",
               "fields":{"host":"host:desk","ram_gb":64,"os":"NixOS"}}),
    );
    let id = first["memory"]["id"].as_str().unwrap().to_owned();
    assert!(
        first["memory"]["rendered_text"]
            .as_str()
            .unwrap()
            .contains("ram_gb: 64")
    );
    server.ok(&["entity", "add", "host:desk"]);
    server.ok(&["entity", "alias", "host:desk", "host:workstation"]);
    // on_match patch: an alias resolves to the same owner; the OS and text survive.
    let second = write(
        &server,
        json!({"scope":"fleet:home","type":"machine","fields":{"host":"host:workstation","ram_gb":128}}),
    );
    assert_eq!(second["memory"]["id"], id, "{second}");
    assert_eq!(second["created"], false);
    assert_eq!(second["memory"]["fields"]["os"], "NixOS");
    assert_eq!(second["memory"]["text"], "Primary development machine.");
    let rendered = second["memory"]["rendered_text"].as_str().unwrap();
    assert!(
        rendered.contains("ram_gb: 128") && !rendered.contains("64"),
        "{rendered}"
    );
    assert!(
        server.ok(&["recall", "--scope", "fleet:home", "--mode", "keyword", "64"])["results"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    // Another scope has an independent owner.
    let other = write(
        &server,
        json!({"scope":"fleet:lab","type":"machine","fields":{"host":"host:desk","ram_gb":8}}),
    );
    assert_ne!(other["memory"]["id"], id);
    // The default policy is conflict, with the owner in the error.
    let strict = json!({"name":"strict","description":"Strict","types":{"badge":{
        "kind":"fact","description":"One badge per person","behavior":"current",
        "identity":["person"],
        "fields":{"person":{"type":"entity","accepts":["person"],"required":true},
                  "level":{"type":"integer"}}}}});
    let file = server.home.path().join("strict.json");
    fs::write(&file, strict.to_string()).unwrap();
    server.ok(&["package", "apply", "--in", file.to_str().unwrap()]);
    server.ok(&["package", "bind", "strict", "*"]);
    let created = write(
        &server,
        json!({"type":"badge","fields":{"person":"person:alex","level":1}}),
    );
    let conflict = write_fails(
        &server,
        json!({"type":"badge","fields":{"person":"person:alex","level":2}}),
    );
    assert_eq!(conflict["code"], "conflict");
    assert_eq!(
        conflict["details"]["id"], created["memory"]["id"],
        "{conflict}"
    );
    // Changing an in-use identity is refused.
    let mut changed = strict.clone();
    changed["types"]["badge"]["identity"] = json!(["person", "level"]);
    changed["types"]["badge"]["fields"]["level"]["required"] = json!(true);
    fs::write(&file, changed.to_string()).unwrap();
    let refused = fault(
        &server.run(&["package", "apply", "--in", file.to_str().unwrap()]),
        3,
        "invalid_state",
    );
    assert_eq!(refused["details"]["total"], 1, "{refused}");
}

#[test]
fn a_batch_commits_everything_or_nothing_and_links_evidence() {
    let server = TestServer::new();
    apply_starters(&server);
    let batch = write(
        &server,
        json!({"scope":"personal","writes":[
            {"as":"meeting","kind":"event","text":"At lunch I agreed to review a proposal."},
            {"type":"commitment","text":"Review the proposal.","fields":{"responsible":"person:me"},
             "evidence":["$meeting"]}]}),
    );
    let items = batch["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    let meeting = items[0]["memory"]["id"].as_str().unwrap();
    let promise = items[1]["memory"]["id"].as_str().unwrap();
    let got = server.ok(&["get", promise]);
    let text = got.to_string();
    assert!(text.contains(meeting), "{text}");
    assert!(!text.contains("$meeting"));
    // The source stays unconsolidated and keeps its kind.
    assert_eq!(server.ok(&["get", meeting])["memories"][0]["kind"], "event");
    assert_eq!(
        server.ok(&["get", meeting])["memories"][0]["consolidated_at"],
        Value::Null
    );
    let before = server.ok(&["query", "--scope", "personal"])["items"]
        .as_array()
        .unwrap()
        .len();
    let failure = write_fails(
        &server,
        json!({"scope":"personal","writes":[
            {"text":"first of a failing batch"},
            {"text":"second","evidence":["$nowhere"]}]}),
    );
    assert_eq!(failure["details"]["index"], 1, "{failure}");
    let after = server.ok(&["query", "--scope", "personal"])["items"]
        .as_array()
        .unwrap()
        .len();
    assert_eq!(before, after);
}

#[test]
fn kinds_are_open_and_a_note_can_be_promoted_in_place() {
    let server = TestServer::new();
    apply_starters(&server);
    server.ok(&["package", "bind", "personal", "*"]);
    let intention = server.ok(&["write", "--kind", "intention", "Visit the coast"]);
    assert_eq!(intention["memory"]["kind"], "intention");
    assert_eq!(intention["memory"]["type"], Value::Null);
    let filtered = server.ok(&["query", "--kind", "intention"]);
    assert_eq!(filtered["items"].as_array().unwrap().len(), 1);
    let unknown = server.run(&["write", "--kind", "nonsense", "x"]);
    let error = fault(&unknown, 1, "invalid_argument");
    assert!(
        error["message"].as_str().unwrap().contains("kind"),
        "{error}"
    );
    // Promote an untyped note: same ID, original text kept in history, no stale prose.
    let note = server.ok(&["write", "--scope", "fleet:home", "Desk has 64 GB"]);
    let id = note["memory"]["id"].as_str().unwrap();
    let promoted = server.ok(&[
        "write",
        "--id",
        id,
        "--expected-version",
        "1",
        "--type",
        "machine",
        "",
        "--fields",
        &json!({"host":"host:desk","ram_gb":64}).to_string(),
    ]);
    assert_eq!(promoted["memory"]["id"], id);
    assert!(promoted["memory"].get("text").is_none(), "{promoted}");
    assert_eq!(promoted["memory"]["kind"], "fact");
    let history = server.ok(&["history", id]);
    assert_eq!(history["versions"][0]["snapshot"]["text"], "Desk has 64 GB");
}
