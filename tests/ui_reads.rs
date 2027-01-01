//! The reads that exist for the UI alone: overview, entities and the activity stream.
#![cfg(feature = "ui")]

#[path = "support/fake_embedder.rs"]
mod fake_embedder;
#[path = "support/sse.rs"]
mod sse;
mod support;

use std::time::Duration;

use fake_embedder::FakeEmbedder;
use reqwest::{Client, StatusCode};
use serde_json::{Value, json};
use sse::TestSse;
use support::server::{TestHome, TestServer};

const UNFAMILIAR: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/unfamiliar.toml"
);

async fn call(url: &str, operation: &str, args: Value) -> (StatusCode, Value) {
    let http = Client::builder()
        .tls_certs_only([]) // Plain HTTP; the Nix build sandbox has no CA certificates.
        .no_proxy()
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap();
    let response = http
        .post(format!("{url}/ui/api/{operation}"))
        .json(&args)
        .send()
        .await
        .unwrap();
    (response.status(), response.json().await.unwrap())
}

async fn read(url: &str, operation: &str, args: Value) -> Value {
    let (status, body) = call(url, operation, args).await;
    assert_eq!(status, StatusCode::OK, "{operation}: {body}");
    body
}

/// Opens the activity stream and returns it with its first frame.
async fn open(url: &str, query: &str, since: Option<i64>) -> (TestSse, sse::Frame) {
    let mut stream = TestSse::open(&format!("{url}/ui/api/activity{query}"), since).await;
    let first = stream.recv().await.unwrap();
    (stream, first)
}

/// The recent events of a freshly opened stream.
async fn recent(url: &str, query: &str) -> Value {
    let (_stream, frame) = open(url, query, None).await;
    assert_eq!(frame.name, "recent");
    frame.data
}

fn write(server: &TestServer, args: &[&str]) -> String {
    let mut all = vec!["write"];
    all.extend(args);
    server.ok(&all)["memory"]["id"].as_str().unwrap().to_owned()
}

fn typed(server: &TestServer, scope: &str, name: &str, fields: Value, text: &str) -> String {
    let fields = fields.to_string();
    write(
        server,
        &["--scope", scope, "--type", name, "--fields", &fields, text],
    )
}

fn install(server: &TestServer, pattern: &str) {
    server.ok(&["package", "apply", "--in", UNFAMILIAR]);
    server.ok(&["package", "bind", "jabber", pattern]);
}

fn kinds(events: &Value) -> Vec<&str> {
    events["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|event| event["kind"].as_str().unwrap())
        .collect()
}

#[tokio::test]
async fn an_empty_store_has_an_empty_overview_and_activity() {
    let server = TestServer::start(TestHome::new(), &["--ui"], &[]);
    let url = server.ui_url();
    let empty = json!({"items":[],"total":0});
    assert_eq!(
        read(&url, "overview", json!({})).await,
        json!({
            "records": 0, "scopes": empty, "kinds": empty, "record_types": empty,
            "entity_types": empty, "topics": empty, "connections": empty,
            "topic_connections": empty,
        })
    );
    assert_eq!(
        read(&url, "entities", json!({})).await,
        json!({"entities":[],"total":0,"next_cursor":null})
    );
    let (mut stream, first) = open(&url, "", None).await;
    assert_eq!(first.id, Some(0));
    assert_eq!(
        first.data,
        json!({"events":[],"covers_from":null,"expired":false})
    );
    let id = write(&server, &["the first record"]);
    let event = stream.recv().await.unwrap();
    assert_eq!(event.id, Some(1));
    assert_eq!(event.data["records"][0]["id"], id);
}

/// A package nobody has seen before, installed into a running store: every read names its
/// groups and connections from the data alone.
#[tokio::test]
async fn overview_describes_a_package_with_unknown_names() {
    let server = TestServer::start(TestHome::new(), &["--ui"], &[]);
    let url = server.ui_url();
    let plain = write(
        &server,
        &["--topic", "Tea", "--topic", "maps", "a plain note"],
    );
    write(&server, &["--topic", "tea", "--topic", "maps", "another"]);
    write(&server, &["--topic", "tea", "--topic", "ink", "a third"]);
    assert!(
        read(&url, "overview", json!({})).await["entity_types"]["items"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    install(&server, "*");
    let tove = typed(
        &server,
        "lab",
        "tove",
        json!({"gyre":"vorpal:snicker","slithy":true}),
        "Snicker is slithy",
    );
    for (rath, day) in [
        ("rath_9:Out/A", "2026-01-02"),
        ("rath_9:Out/B", "2026-01-03"),
    ] {
        typed(
            &server,
            "lab",
            "blicket",
            json!({"chortle":"vorpal:snicker","manxome":rath,"brillig":day}),
            "They met",
        );
    }
    let wug = write(
        &server,
        &[
            "--scope",
            "lab",
            "--kind",
            "wug",
            "--entity",
            "vorpal:other",
            "an untyped wug",
        ],
    );
    typed(&server, "lab", "wug", json!({"whiffle":"x"}), "a typed wug");
    server.ok(&["link", "add", &tove, &wug, "--relation", "burbles"]);
    server.ok(&[
        "link",
        "add",
        &wug,
        "vorpal:snicker",
        "--relation",
        "burbles",
    ]);
    server.ok(&[
        "link",
        "add",
        "vorpal:other",
        "rath_9:Out/A",
        "--relation",
        "galumphs",
        "--role",
        "beamish",
        "--scope",
        "lab",
    ]);
    server.ok(&["entity", "set", "vorpal:snicker", "--name", "Snicker-Snack"]);

    let overview = read(&url, "overview", json!({})).await;
    assert_eq!(overview["records"], 8);
    assert_eq!(
        overview["scopes"]["items"],
        json!([{"scope":"lab","records":5},{"scope":"global","records":3}])
    );
    assert_eq!(
        overview["kinds"]["items"],
        json!([{"kind":"note","records":3},{"kind":"wug","records":3},{"kind":"frabjous","records":2}])
    );
    let groups: Vec<_> = overview["record_types"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| json!([g["type"], g["kind"], g["records"], g["identity_field"]]))
        .collect();
    assert_eq!(
        groups,
        [
            json!([null, "note", 3, null]),
            json!(["blicket", "frabjous", 2, null]),
            json!([null, "wug", 1, null]),
            json!(["tove", "wug", 1, "gyre"]),
            json!(["wug", "wug", 1, null]),
        ]
    );
    let entities: Vec<_> = overview["entity_types"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| json!([g["type"], g["entities"], g["records"]]))
        .collect();
    assert_eq!(entities, [json!(["rath_9", 2, 2]), json!(["vorpal", 2, 4])]);
    // Snicker: the tove, two blickets, the wug that burbles at it and two raths.
    let snicker = &overview["entity_types"]["items"][1]["members"][0];
    assert_eq!(snicker["key"], "vorpal:snicker");
    assert_eq!(snicker["label"], "Snicker-Snack");
    assert_eq!(snicker["connections"], 6);
    // The untyped wug: Snicker, the other vorpal thing and the tove.
    assert_eq!(
        overview["record_types"]["items"][2]["members"],
        json!([{"id":wug,"scope":"lab","label":"an untyped wug","connections":3}])
    );
    assert_eq!(
        overview["record_types"]["items"][0]["members"][2]["id"], plain,
        "unconnected members are listed newest first"
    );
    let connections = overview["connections"]["items"].as_array().unwrap();
    assert_eq!(overview["connections"]["total"], connections.len());
    let has = |expected: Value| {
        assert!(
            connections.contains(&expected),
            "{expected} not in {connections:#?}"
        );
    };
    let blicket = json!({"type":"blicket"});
    let vorpal = json!({"entity_type":"vorpal"});
    let rath = json!({"entity_type":"rath_9"});
    has(json!({"from":blicket,"to":vorpal,"via":"field","name":"chortle","count":2}));
    has(json!({"from":blicket,"to":rath,"via":"field","name":"manxome","count":2}));
    has(json!({"from":{"type":"tove"},"to":vorpal,"via":"field","name":"gyre","count":1}));
    has(json!({"from":vorpal,"to":rath,"via":"derived","name":"galumphs","count":2}));
    has(json!({"from":vorpal,"to":rath,"via":"relation","name":"galumphs","count":1}));
    has(
        json!({"from":{"type":"tove"},"to":{"kind":"wug"},"via":"relation","name":"burbles","count":1}),
    );
    has(json!({"from":{"kind":"wug"},"to":vorpal,"via":"relation","name":"burbles","count":1}));
    // The untyped wug also mentions the other vorpal thing; a field is never a plain mention too.
    has(json!({"from":{"kind":"wug"},"to":vorpal,"via":"mention","count":1}));
    assert_eq!(connections.len(), 8);
    assert_eq!(
        overview["topics"],
        json!({"items":[{"topic":"tea","records":3},{"topic":"maps","records":2},{"topic":"ink","records":1}],"total":3})
    );
    assert_eq!(
        overview["topic_connections"]["items"],
        json!([{"topics":["tea","maps"],"records":2},{"topics":["tea","ink"],"records":1}])
    );

    // A typed record without a summary of its own brings what the page needs to title it.
    let member = &overview["record_types"]["items"][3]["members"][0];
    assert_eq!(member["id"], tove);
    assert_eq!(
        member["fields"],
        json!({"gyre":"vorpal:snicker","mimsy":"borogove","slithy":true})
    );
    assert_eq!(member["text"], "Snicker is slithy");

    // Only live records count, and a pattern narrows everything.
    server.ok(&["maintenance", "invalidate", &wug]);
    let narrowed = read(&url, "overview", json!({"scopes":["la*"]})).await;
    assert_eq!(narrowed["records"], 4);
    assert_eq!(narrowed["topics"]["total"], 0);
    assert_eq!(narrowed["scopes"]["total"], 1);
    assert!(!narrowed["connections"].to_string().contains("mention"));

    // The other reads carry the same names.
    let found = read(&url, "entities", json!({"type":["rath_9"]})).await;
    assert_eq!(found["entities"][0]["key"], "rath_9:Out/A");
    let named = read(
        &url,
        "entities",
        json!({"keys":["rath_9:Out/B","vorpal:nobody"]}),
    )
    .await;
    assert_eq!(named["total"], 1);
    assert_eq!(named["entities"][0]["key"], "rath_9:Out/B");
    let shown = recent(&url, "?kind=memory.created&scope=lab").await;
    assert_eq!(shown["events"][0]["records"][0]["type"], "tove");
    assert_eq!(shown["events"][0]["records"][0]["kind"], "wug");
    assert_eq!(
        shown["events"][0]["records"][0]["fields"]["gyre"],
        "vorpal:snicker"
    );
    let changed = recent(&url, "?kind=entity.changed").await;
    assert_eq!(changed["events"][0]["entities"][0]["name"], "Snicker-Snack");
}

#[tokio::test]
async fn overview_names_the_identity_only_when_it_is_one_entity_type() {
    let server = TestServer::start(TestHome::new(), &["--ui"], &[]);
    let package = server.home.path().join("zorp.toml");
    std::fs::write(
        &package,
        r#"name = "zorp"
description = "Two types that are one entity each"
entities = [
  { name = "quib", description = "A quib" },
  { name = "snarp", description = "A snarp" }
]
[types.single]
kind = "fact"
description = "About one quib"
behavior = "current"
identity = ["it"]
[types.single.fields]
it = { type = "entity", accepts = ["quib"], required = true }
[types.either]
kind = "fact"
description = "About one quib or one snarp"
behavior = "current"
identity = ["it"]
[types.either.fields]
it = { type = "entity", accepts = ["quib", "snarp"], required = true }
"#,
    )
    .unwrap();
    server.ok(&["package", "apply", "--in", package.to_str().unwrap()]);
    server.ok(&["package", "bind", "zorp", "*"]);
    for name in ["single", "either"] {
        typed(&server, "lab", name, json!({"it":"quib:a"}), name);
    }
    let overview = read(&server.ui_url(), "overview", json!({})).await;
    let groups: Vec<_> = overview["record_types"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| json!([g["type"], g["identity_field"]]))
        .collect();
    assert_eq!(groups, [json!(["either", null]), json!(["single", "it"])]);
}

#[tokio::test]
async fn overview_lists_every_group() {
    let home = TestHome::new();
    let types: serde_json::Map<_, _> = (0..45)
        .map(|n| {
            (
                format!("t{n:02}"),
                json!({"kind":"note","description":"One of many","behavior":"record",
                    "fields":{"subject":{"type":"entity","accepts":[format!("e{n:02}")]}}}),
            )
        })
        .collect();
    let entities: Vec<_> = (0..45)
        .map(|n| json!({"name":format!("e{n:02}"),"description":"One of many"}))
        .collect();
    let package = home.path().join("many.json");
    std::fs::write(
        &package,
        json!({"name":"many","description":"Many types","entities":entities,"types":types})
            .to_string(),
    )
    .unwrap();
    let writes: Vec<_> = (0..45)
        .flat_map(|n| {
            // The last type has two records, so it is the largest group.
            (0..if n == 44 { 2 } else { 1 }).map(move |copy| {
                json!({"type":format!("t{n:02}"),"text":format!("record {n} {copy}"),
                    "fields":{"subject":format!("e{n:02}:x")},"topics":[format!("q{n:02}x")]})
            })
        })
        .collect();
    let batch = home.path().join("batch.json");
    std::fs::write(
        &batch,
        json!({"scope":"global","writes":writes}).to_string(),
    )
    .unwrap();
    let server = TestServer::start(home, &["--ui"], &[]);
    server.ok(&["package", "apply", "--in", package.to_str().unwrap()]);
    server.ok(&["package", "bind", "many", "*"]);
    server.ok(&["write", "--in", batch.to_str().unwrap()]);
    let overview = read(&server.ui_url(), "overview", json!({})).await;
    for list in ["record_types", "entity_types", "topics", "connections"] {
        assert_eq!(overview[list]["items"].as_array().unwrap().len(), 45);
        assert_eq!(overview[list]["total"], 45, "{list}");
    }
    assert_eq!(overview["record_types"]["items"][0]["type"], "t44");
}

#[tokio::test]
async fn overview_cuts_pairs_of_topics_and_completes_those_of_one() {
    let home = TestHome::new();
    // Sixteen topics on one record are 120 pairs; the two on two records come first.
    let topics: Vec<_> = (0..16).map(|n| format!("q{n:02}x")).collect();
    let writes = json!({"scope":"global","writes":[
        {"text":"all of them","topics":topics}, {"text":"two of them","topics":["q14x","q15x"]},
    ]});
    let batch = home.path().join("batch.json");
    std::fs::write(&batch, writes.to_string()).unwrap();
    let server = TestServer::start(home, &["--ui"], &[]);
    server.ok(&["write", "--in", batch.to_str().unwrap()]);
    let url = server.ui_url();
    let with = |overview: &Value, topic: &str| {
        let pairs = overview["topic_connections"]["items"].as_array().unwrap();
        let of = pairs
            .iter()
            .filter(|pair| pair["topics"].as_array().unwrap().contains(&json!(topic)));
        (pairs.len(), of.count())
    };
    let cut = read(&url, "overview", json!({})).await;
    assert_eq!(cut["topic_connections"]["total"], 120);
    assert_eq!(
        cut["topic_connections"]["items"][0],
        json!({"topics":["q14x","q15x"],"records":2})
    );
    let (listed, of_last) = with(&cut, "q13x");
    assert_eq!(listed, 100);
    assert!(of_last < 15);
    let whole = read(&url, "overview", json!({"topic":"q13x"})).await;
    assert_eq!(with(&whole, "q13x"), (100 + 15 - of_last, 15));
    assert_eq!(whole["topic_connections"]["total"], 120);
}

#[tokio::test]
async fn entities_are_ordered_by_use_filtered_and_paged_with_privacy_cursors() {
    let server = TestServer::start(TestHome::new(), &["--ui"], &[]);
    install(&server, "*");
    let url = server.ui_url();
    for (n, uses) in [("one", 1), ("three", 3), ("two", 2), ("also-two", 2)] {
        for i in 0..uses {
            write(
                &server,
                &["--entity", &format!("vorpal:{n}"), &format!("{n} {i}")],
            );
        }
    }
    let old = write(&server, &["--entity", "vorpal:past", "over"]);
    server.ok(&["maintenance", "invalidate", &old]);
    write(&server, &["--entity", "rath_9:Two", "a rath"]);
    server.ok(&["entity", "set", "vorpal:one", "--name", "Überfluss"]);
    server.ok(&["entity", "alias", "vorpal:three", "vorpal:drei"]);
    server.ok(&["entity", "add", "vorpal:unused", "--name", "Curated"]);

    let mut keys = Vec::new();
    let mut cursor = Value::Null;
    loop {
        let page = read(
            &url,
            "entities",
            json!({"type":["vorpal"],"limit":2,"cursor":cursor}),
        )
        .await;
        assert_eq!(page["total"], 6);
        for entity in page["entities"].as_array().unwrap() {
            keys.push(entity["key"].as_str().unwrap().to_owned());
        }
        cursor = page["next_cursor"].clone();
        if cursor.is_null() {
            break;
        }
    }
    assert_eq!(
        keys,
        [
            "vorpal:three",
            "vorpal:also-two",
            "vorpal:two",
            "vorpal:one",
            "vorpal:past",
            "vorpal:unused"
        ]
    );
    for (text, expected) in [
        ("TWO", vec!["vorpal:also-two", "vorpal:two", "rath_9:Two"]),
        ("überfluss", vec!["vorpal:one"]),
        ("drei", vec!["vorpal:three"]),
        ("nothing", vec![]),
    ] {
        let page = read(&url, "entities", json!({"match":text})).await;
        let found: Vec<_> = page["entities"]
            .as_array()
            .unwrap()
            .iter()
            .map(|entity| entity["key"].as_str().unwrap())
            .collect();
        assert_eq!(found, expected, "{text}");
    }
    // It lists the entities `entity.list` lists, with the same counts, and more in one order.
    let ours = read(&url, "entities", json!({"limit":100})).await;
    let theirs = read(&url, "entity.list", json!({"limit":100})).await;
    let mut listed = ours["entities"].as_array().unwrap().clone();
    for entity in &mut listed {
        let entity = entity.as_object_mut().unwrap();
        entity.remove("live").unwrap();
        entity.remove("not_live").unwrap();
    }
    listed.sort_by_key(|entity| entity["key"].as_str().unwrap().to_owned());
    assert_eq!(json!(listed), theirs["entities"]);
    let past = ours["entities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entity| entity["key"] == "vorpal:past")
        .unwrap();
    assert_eq!((&past["live"], &past["memories"]), (&json!(0), &json!(1)));
    let named = read(&url, "entities", json!({"keys":["vorpal:past","no:body"]})).await;
    assert_eq!(named["entities"], json!([past]));

    for operation in ["entities", "entity.list", "query"] {
        let scopes = if operation == "query" {
            vec!["*"]
        } else {
            vec![]
        };
        let mut args = json!({"limit":1,"scopes":scopes});
        let first = read(&url, operation, args.clone()).await;
        args["cursor"] = first["next_cursor"].clone();
        assert!(args["cursor"].is_string());
        assert_ne!(read(&url, operation, args.clone()).await, first);
        let mut higher = args.clone();
        higher["privacy"] = json!("private");
        let (status, error) = call(&url, operation, higher).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{operation}: {error}");
        assert!(error.to_string().contains("restart"), "{error}");
        let set_global = |level| {
            server.ok(&[
                "maintenance",
                "describe-scope",
                "global",
                "--privacy",
                level,
            ]);
        };
        set_global("private");
        let (status, error) = call(&url, operation, args).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{operation}: {error}");
        assert!(error.to_string().contains("restart"), "{error}");
        let fresh = read(&url, operation, json!({"limit":1,"scopes":scopes})).await;
        if operation == "query" {
            assert_eq!(fresh["items"], json!([]));
        } else {
            assert_eq!(fresh["entities"][0]["memories"], 0, "{fresh}");
            let next = read(
                &url,
                operation,
                json!({"limit":1,"cursor":fresh["next_cursor"]}),
            )
            .await;
            assert_ne!(fresh["entities"][0]["id"], next["entities"][0]["id"]);
            assert_eq!(next["entities"][0]["memories"], 0, "{next}");
        }
        set_global("normal");
    }
    for bad in [
        json!({"limit":0}),
        json!({"limit":101}),
        json!({"cursor":"x"}),
        json!({"order":"key"}),
    ] {
        assert_eq!(call(&url, "entities", bad).await.0, StatusCode::BAD_REQUEST);
    }
}

/// The overview names the first entities of a type and `entities` lists them all: one order, the
/// same numbers, each entity once.
#[tokio::test]
async fn entities_go_on_where_the_overview_stops() {
    let home = TestHome::new();
    // Every third entity has a second record, every fifth is on one with another entity.
    let mut writes = Vec::new();
    for n in 0..230 {
        let mut entities = vec![format!("vorpal:v{n:03}")];
        if n % 5 == 0 {
            entities.push("rath_9:R".into());
        }
        writes.push(json!({"text":format!("record {n}"),"entities":entities}));
        if n % 3 == 0 {
            writes.push(json!({"text":format!("again {n}"),"entities":[entities[0]]}));
        }
    }
    let batch = home.path().join("batch.json");
    std::fs::write(&batch, json!({"scope":"lab","writes":writes}).to_string()).unwrap();
    let server = TestServer::start(home, &["--ui"], &[]);
    install(&server, "*");
    let url = server.ui_url();
    server.ok(&["write", "--in", batch.to_str().unwrap()]);
    // Only a record of the past mentions this one, however well it is connected.
    let old = write(&server, &["--scope", "lab", "--entity", "vorpal:past", "x"]);
    for n in 0..4 {
        server.ok(&[
            "link",
            "add",
            "vorpal:past",
            &format!("rath_9:R{n}"),
            "--relation",
            "galumphs",
            "--role",
            "beamish",
            "--scope",
            "lab",
        ]);
    }
    server.ok(&["maintenance", "invalidate", &old]);
    // No record mentions this one, so none of the past does.
    server.ok(&["entity", "add", "vorpal:unused", "--name", "Curated"]);

    for scopes in [json!([]), json!(["*"]), json!(["lab"])] {
        let overview = read(&url, "overview", json!({"scopes":scopes})).await;
        let group = overview["entity_types"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|group| group["type"] == "vorpal")
            .unwrap();
        let mut listed = Vec::new();
        let mut cursor = Value::Null;
        loop {
            let request = json!({"type":["vorpal"],"scopes":scopes,"order":"connections",
                "limit":100,"cursor":cursor});
            let page = read(&url, "entities", request).await;
            assert_eq!(page["total"], group["entities"]);
            listed.extend(page["entities"].as_array().unwrap().clone());
            cursor = page["next_cursor"].clone();
            if cursor.is_null() {
                break;
            }
        }
        assert_eq!(listed.len(), group["entities"]);
        let keys: std::collections::HashSet<_> =
            listed.iter().map(|one| one["key"].to_string()).collect();
        assert_eq!(keys.len(), listed.len());
        let members = group["members"].as_array().unwrap();
        assert_eq!(members.len(), 8);
        for (member, entity) in members.iter().zip(&listed) {
            assert_eq!(member["key"], entity["key"]);
            assert_eq!(member["connections"], entity["connections"]);
        }
        let past = listed.pop().unwrap();
        assert_eq!(past["key"], "vorpal:past");
        assert_eq!(past["connections"], 4);
        let numbers: Vec<_> = listed
            .iter()
            .map(|one| one["connections"].as_u64().unwrap())
            .collect();
        assert!(numbers.is_sorted_by(|a, b| a >= b), "{numbers:?}");
        let unused = listed.iter().any(|one| one["key"] == "vorpal:unused");
        assert_eq!(unused, scopes != json!(["lab"]));
    }
    server.ok(&["write", "--scope", "attic", "--entity", "blicket:b", "y"]);
    let gone = write(&server, &["--scope", "attic", "--entity", "blicket:a", "z"]);
    server.ok(&["maintenance", "invalidate", &gone]);
    let overview = read(&url, "overview", json!({"scopes":["attic"]})).await;
    let members = &overview["entity_types"]["items"][0]["members"];
    assert_eq!(members[0].get("past"), None);
    assert_eq!(
        (&members[1]["key"], &members[1]["past"]),
        (&json!("blicket:a"), &json!(true))
    );
}

#[tokio::test]
async fn entities_count_what_is_not_current_by_state() {
    let home = TestHome::new();
    {
        let server = TestServer::start(home.clone(), &["--ui"], &[]);
        let about = |scope: &str, text: &str, more: &[&str]| {
            let mut args = vec!["--scope", scope, "--entity", "person:mirela", text];
            args.extend(more);
            write(&server, &args)
        };
        about("lab", "current", &[]);
        for text in ["one", "two"] {
            about("lab", text, &["--ttl", "1s"]);
        }
        let old = about("shed", "old", &[]);
        about("shed", "new", &["--supersede", &old]);
        for scope in ["lab", "secret"] {
            let wrong = about(scope, "wrong", &[]);
            server.ok(&["maintenance", "invalidate", &wrong]);
        }
        let gone = about("lab", "gone", &[]);
        server.ok(&["maintenance", "forget", &gone]);
        std::thread::sleep(std::time::Duration::from_millis(1100));
    }
    let options = ["--ui", "--allow-scope", "lab", "--allow-scope", "shed"];
    let server = TestServer::start(home, &options, &[]);
    let url = server.ui_url();
    let all = read(&url, "entities", json!({"keys":["person:mirela"]})).await;
    let entity = &all["entities"][0];
    assert_eq!(entity["live"], 2);
    assert_eq!(
        entity["not_live"],
        json!({"expired":2,"invalidated":1,"superseded":1})
    );
    let shed = read(
        &url,
        "entities",
        json!({"keys":["person:mirela"],"scopes":["shed"]}),
    )
    .await;
    assert_eq!(shed["entities"][0]["not_live"], json!({"superseded":1}));
}

#[tokio::test]
async fn ui_reads_reveal_nothing_of_hidden_scopes() {
    let home = TestHome::new();
    let seed = TestServer::start(home.clone(), &[], &[]);
    install(&seed, "secret");
    let hidden = write(
        &seed,
        &[
            "--scope",
            "secret",
            "--topic",
            "zeppelin",
            "--entity",
            "vorpal:concealed",
            "a hidden summary",
        ],
    );
    typed(
        &seed,
        "secret",
        "tove",
        json!({"gyre":"vorpal:concealed"}),
        "a hidden tove",
    );
    let open_id = write(
        &seed,
        &[
            "--scope",
            "lab",
            "--topic",
            "tea",
            "--entity",
            "person:alex",
            "an open summary",
        ],
    );
    // Links between a visible and a hidden record, and a relation in the hidden scope between
    // things of which one is visible.
    seed.ok(&["link", "add", &open_id, &hidden, "--relation", "related"]);
    seed.ok(&[
        "link",
        "add",
        "person:alex",
        "org:veiled",
        "--relation",
        "member_of",
        "--scope",
        "secret",
    ]);
    let moved = write(&seed, &["--scope", "lab", "a note that moved away"]);
    write(
        &seed,
        &[
            "--scope",
            "secret",
            "--supersede",
            &moved,
            "a hidden replacement",
        ],
    );
    drop(seed);
    let server = TestServer::start(home, &["--ui", "--allow-scope", "lab"], &[]);
    let url = server.ui_url();

    let overview = read(&url, "overview", json!({})).await;
    assert_eq!(overview["records"], 1);
    assert_eq!(
        overview["connections"]["items"],
        json!([{"from":{"kind":"note"},"to":{"entity_type":"person"},"via":"mention","count":1}])
    );
    assert_eq!(
        overview["record_types"]["items"][0]["members"][0]["connections"],
        1
    );
    assert_eq!(
        read(&url, "overview", json!({"scopes":["*"]})).await["records"],
        1
    );
    let entities = read(&url, "entities", json!({})).await;
    assert_eq!(entities["total"], 1);
    assert_eq!(entities["entities"][0]["relations"], 0);
    let (_stream, opened) = open(&url, "?technical=true", None).await;
    let events = opened.data;
    // The hidden scope's own events, the link and the replacement across scopes are absent; the
    // package change has no scope and is part of the feed.
    assert_eq!(
        kinds(&events),
        [
            "package.changed",
            "package.changed",
            "memory.created",
            "memory.created"
        ]
    );
    let seqs = |events: &Value| {
        let events = events["events"].as_array().unwrap();
        events.iter().map(|e| e["seq"].clone()).collect::<Vec<_>>()
    };
    assert_eq!(seqs(&events), seqs(&server.ok(&["events"])));
    let query = json!({"query":"hidden open summary","mode":"keyword"});
    let search = read(&url, "search", query).await;
    assert_eq!(ids(&search["results"]), [&open_id]);
    let records = read(&url, "records", json!({"scopes":["*"]})).await;
    assert_eq!(ids(&records["items"]), [&open_id]);
    let tally = read(&url, "tally", json!({})).await;
    assert_eq!(tally["records"], 1);
    let failed = read(&url, "failed", json!({})).await;
    assert_eq!(failed["total"], 0);
    let alex = json!({"entity":"person:alex"});
    let changes = read(&url, "changes", alex.clone()).await;
    assert_eq!(kinds(&changes), ["memory.created"]);
    let relations = read(&url, "relations", alex).await;
    assert_eq!(relations, json!({"relations":[],"total":0}));
    let everything = format!(
        "{overview}{entities}{events}{}{records}{tally}{failed}{changes}{relations}",
        search["results"]
    );
    for secret in [
        "hidden",
        "secret",
        "zeppelin",
        "concealed",
        "veiled",
        "vorpal",
        "tove",
        &hidden,
    ] {
        assert!(
            !everything.contains(secret),
            "{secret} leaked: {everything}"
        );
    }
    for (operation, args) in [
        ("overview", json!({"scopes":["secret"]})),
        ("entities", json!({"scopes":["lab","secret"]})),
        ("entity.show", json!({"entity":"vorpal:concealed"})),
        ("search", json!({"query":"a","scopes":["secret"]})),
        ("records", json!({"scopes":["secret"]})),
        ("tally", json!({"scopes":["secret"]})),
        ("changes", json!({"entity":"vorpal:concealed"})),
        ("relations", json!({"entity":"vorpal:concealed"})),
        ("relations", json!({"entity":"org:veiled"})),
    ] {
        let (status, body) = call(&url, operation, args).await;
        assert!(
            [StatusCode::FORBIDDEN, StatusCode::NOT_FOUND].contains(&status),
            "{operation}: {body}"
        );
    }
    // An entity known only to hidden scopes and one that nobody knows get the same answer.
    for operation in ["graph", "changes", "relations"] {
        let ask = |key: &str| match operation {
            "graph" => json!({"node":key,"scopes":["*"]}),
            _ => json!({"entity":key}),
        };
        let hidden = call(&url, operation, ask("vorpal:concealed")).await;
        let unknown = call(&url, operation, ask("vorpal:nobody12")).await;
        assert_eq!(hidden.0, StatusCode::NOT_FOUND, "{operation}");
        assert_eq!(
            hidden.1.to_string().replace("concealed", "nobody12"),
            unknown.1.to_string()
        );
    }
    let response = Client::builder()
        .tls_certs_only([])
        .no_proxy()
        .build()
        .unwrap()
        .get(format!("{url}/ui/api/activity?scope=secret"))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn web_graph_and_overview_use_the_filtered_snapshot() {
    let home = TestHome::new();
    let seed = TestServer::start(home.clone(), &[], &[]);
    let thing = "person:sculptor";
    let scopes = ["tiles:open", "tiles:studio", "tiles:vault", "locked:annex"];
    let levels = ["normal", "private", "confidential", "confidential"];
    let mut records = Vec::new();
    for (scope, level) in scopes.into_iter().zip(levels) {
        let id = write(
            &seed,
            &[
                "--scope", scope, "--entity", thing, "--topic", "mosaic", scope,
            ],
        );
        if level != "normal" {
            seed.ok(&["maintenance", "describe-scope", scope, "--privacy", level]);
        }
        if let Some(first) = records.first().map(String::as_str) {
            // Enrichment must also filter the links of a record that was admitted.
            seed.ok(&["link", "add", first, &id, "--relation", "related"]);
        }
        records.push(id);
    }
    drop(seed);
    let server = TestServer::start(home, &["--ui", "--allow-scope", "tiles:*"], &[]);
    let url = server.ui_url();

    for (privacy, selection, included, omitted) in [
        (
            "normal",
            json!(["*"]),
            &scopes[..1],
            json!({"private":1,"confidential":1}),
        ),
        (
            "private",
            json!(["*"]),
            &scopes[..2],
            json!({"confidential":1}),
        ),
        ("confidential", json!(["*"]), &scopes[..3], Value::Null),
        ("normal", json!([scopes[2]]), &scopes[2..3], Value::Null),
    ] {
        let overview = read(
            &url,
            "overview",
            json!({"scopes":selection,"privacy":privacy}),
        )
        .await;
        let graph = read(
            &url,
            "graph",
            json!({"node":thing,"scopes":selection,"privacy":privacy}),
        )
        .await;
        for (operation, body) in [("graph", &graph), ("overview", &overview)] {
            if omitted.is_null() {
                assert!(body.get("warnings").is_none(), "{operation}: {body}");
            } else {
                let warnings = body["warnings"].as_array().unwrap();
                assert_eq!(warnings.len(), 1, "{operation}: {body}");
                assert_eq!(warnings[0]["code"], "privacy");
                assert_eq!(warnings[0]["counts"], omitted, "{operation}: {body}");
            }
            let raw = body.to_string();
            for (scope, id) in scopes.iter().zip(&records) {
                if !included.contains(scope) {
                    assert!(!raw.contains(scope), "{operation} leaked {scope}: {raw}");
                    assert!(!raw.contains(id), "{operation} leaked {id}: {raw}");
                }
            }
        }

        let count = included.len();
        let nodes = graph["nodes"].as_array().unwrap();
        assert_eq!(nodes.len(), count + 1);
        assert_eq!(nodes[0]["key"], thing);
        assert_eq!(nodes[0]["memories"], count);
        assert_eq!(graph["edges"].as_array().unwrap().len(), count);
        assert_eq!(graph["truncated"], false);
        let graph_records = nodes.iter().filter(|n| n["kind"] == "memory");
        let memories = graph["memories"].as_array().unwrap();
        let members = overview["record_types"]["items"][0]["members"]
            .as_array()
            .unwrap();
        for rows in [
            graph_records.collect::<Vec<_>>(),
            memories.iter().collect(),
            members.iter().collect(),
        ] {
            assert_eq!(rows.len(), count, "{rows:?}");
            for (scope, id) in scopes
                .iter()
                .zip(&records)
                .filter(|(scope, _)| included.contains(scope))
            {
                let row = rows.iter().find(|row| row["id"] == *id).unwrap();
                assert_eq!(row["scope"], *scope, "{row}");
            }
        }
        assert_eq!(overview["records"], count);
        assert_eq!(overview["scopes"]["total"], count);
        assert_eq!(
            overview["kinds"]["items"],
            json!([{"kind":"note","records":count}])
        );
        assert_eq!(overview["record_types"]["total"], 1);
        assert_eq!(overview["record_types"]["items"][0]["records"], count);
        let entity = &overview["entity_types"]["items"][0];
        assert_eq!(entity["entities"], 1);
        assert_eq!(entity["records"], count);
        assert_eq!(entity["members"][0]["connections"], count);
        assert!(entity["members"][0].get("scope").is_none());
        assert_eq!(
            overview["topics"]["items"],
            json!([{"topic":"mosaic","records":count}])
        );
        let mentions = overview["connections"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|link| link["via"] == "mention")
            .unwrap();
        assert_eq!(mentions["count"], count);
    }
}

#[tokio::test]
async fn activity_leaves_technical_events_out_before_counting() {
    let home = TestHome::new();
    let endpoint = FakeEmbedder::start();
    home.embedding_config(&endpoint.url, "");
    let server = TestServer::start(home, &["--ui"], &[]);
    let url = server.ui_url();
    let mut ids = Vec::new();
    for n in 0..4 {
        let id = write(&server, &[&format!("record number {n}")]);
        server.wait_embedding(&id, "embedded");
        ids.push(id);
    }
    let shown = recent(&url, "?last=3").await;
    assert_eq!(kinds(&shown), ["memory.created"; 3]);
    let named: Vec<_> = shown["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|event| event["ids"][0].as_str().unwrap())
        .collect();
    assert_eq!(named, ids[1..]);
    // One matching event was cut, so nothing is missing only since the oldest one shown.
    assert_eq!(shown["covers_from"], shown["events"][0]["time"]);
    assert_eq!(recent(&url, "").await["covers_from"], Value::Null);
    let technical = recent(&url, "?last=200&technical=true").await;
    assert_eq!(
        kinds(&technical)
            .iter()
            .filter(|kind| **kind == "embedding.completed")
            .count(),
        4
    );
    assert_eq!(
        kinds(&recent(&url, "?kind=embedding.completed&last=2").await),
        ["embedding.completed"; 2]
    );
    let none = recent(&url, "?last=0").await;
    assert!(kinds(&none).is_empty());
    assert_ne!(none["covers_from"], Value::Null);
}

#[tokio::test]
async fn activity_filters_by_type_before_counting() {
    let server = TestServer::start(TestHome::new(), &["--ui"], &[]);
    let url = server.ui_url();
    install(&server, "lab");
    let tove = |name: &str| {
        let fields = json!({"gyre": format!("vorpal:{name}")});
        typed(&server, "lab", "tove", fields, name)
    };
    let first = tove("one");
    let second = tove("two");
    let fact = write(&server, &["--kind", "fact", "a fact"]);
    for n in 0..3 {
        write(&server, &[&format!("note number {n}")]);
    }
    let named = |events: &Value| -> Vec<String> {
        let events = events["events"].as_array().unwrap();
        events
            .iter()
            .map(|event| event["ids"][0].as_str().unwrap().to_owned())
            .collect()
    };
    let (mut stream, toves) = open(&url, "?type=tove&last=2", None).await;
    assert_eq!(named(&toves.data), [first.clone(), second.clone()]);
    assert_eq!(
        named(&recent(&url, "?type=tove&last=1").await),
        std::slice::from_ref(&second)
    );
    assert_eq!(
        named(&recent(&url, "?type=tove&untyped=fact").await),
        [first, second, fact]
    );
    // The kind a typed record has is not that of a record without a type.
    let kind = toves.data["events"][0]["records"][0]["kind"]
        .as_str()
        .unwrap();
    let notes = recent(&url, &format!("?untyped={kind}")).await;
    assert!(!notes.to_string().contains("tove"));
    assert!(named(&recent(&url, "?type=fact").await).is_empty());
    write(&server, &["another note"]);
    let third = tove("three");
    let live = stream.recv().await.unwrap();
    assert_eq!(live.data["ids"], json!([third]));
}

#[tokio::test]
async fn activity_describes_records_as_they_are_now() {
    let server = TestServer::start(TestHome::new(), &["--ui"], &[]);
    let url = server.ui_url();
    let kept = write(&server, &["--scope", "lab", "the old wording"]);
    let gone = write(&server, &["a vanishing sentence"]);
    server.ok(&["write", "--id", &kept, "--summary", "the new wording"]);
    server.ok(&["maintenance", "forget", &gone]);
    server.ok(&["maintenance", "purge", &gone, "--yes"]);
    let (mut stream, first) = open(&url, "", None).await;
    let events = first.data["events"].as_array().unwrap();
    assert_eq!(
        events[0]["records"],
        json!([{"id":kept,"scope":"lab","kind":"note","type":null,"state":"live","summary":"the new wording"}])
    );
    assert!(!first.data.to_string().contains("old wording"));
    // A purged record leaves its ID in the feed and nothing else.
    assert_eq!(events[1]["ids"], json!([gone]));
    assert_eq!(events[1]["records"], json!([]));
    assert!(!first.data.to_string().contains("vanishing"));
    server.ok(&["maintenance", "invalidate", &kept]);
    let live = stream.recv().await.unwrap();
    assert_eq!(live.name, "message");
    assert_eq!(live.id, live.data["seq"].as_i64());
    assert_eq!(live.data["kind"], "memory.invalidated");
    assert_eq!(live.data["records"][0]["state"], "invalidated");
    assert_eq!(live.data["undescribed"], 0);
}

/// While records are written without pause, every stream shows a gapless run of the feed: the
/// recent events, then the live ones, each once.
#[tokio::test(flavor = "multi_thread")]
async fn activity_hands_over_from_history_to_live_without_gap_or_repeat() {
    const WRITES: usize = 400;
    let server = TestServer::start(TestHome::new(), &["--ui"], &[]);
    let url = server.ui_url();
    // One `exec` batch writes record after record, each in its own transaction.
    let batch: String = (0..WRITES)
        .map(|n| format!("write 'burst {n}'\n"))
        .collect();
    let file = server.home.path().join("burst.txt");
    std::fs::write(&file, batch).unwrap();
    let mut writer = server.home.command(&["exec"]);
    let mut writer = writer
        .stdin(std::fs::File::open(&file).unwrap())
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let mut handovers = 0;
    let mut streams = Vec::new();
    for last in [0, 1, 5, 50, 200, 3, 100, 20] {
        let (stream, first) = open(&url, &format!("?last={last}"), None).await;
        let shown: Vec<_> = first.data["events"]
            .as_array()
            .unwrap()
            .iter()
            .map(|event| event["seq"].as_i64().unwrap())
            .collect();
        assert!(shown.len() <= last);
        let head = first.id.unwrap();
        if (head as usize) < WRITES {
            handovers += 1;
        }
        assert!(shown.is_empty() || shown.last() == Some(&head));
        streams.push((stream, shown, head));
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    for (stream, shown, head) in &mut streams {
        while *head < WRITES as i64 {
            let event = stream.recv().await.unwrap();
            assert_eq!(event.name, "message", "{}", event.data);
            assert_eq!(event.id, Some(*head + 1), "a gap or a repeat");
            assert_eq!(event.data["records"].as_array().unwrap().len(), 1);
            *head += 1;
            shown.push(*head);
        }
        assert!(shown.windows(2).all(|pair| pair[1] == pair[0] + 1));
    }
    assert!(writer.wait().unwrap().success());
    assert!(handovers > 0, "every stream opened after the last write");

    // A browser that reconnects gets what it missed and no recent events again.
    let (mut stream, ready) = open(&url, "", Some(WRITES as i64 - 250)).await;
    assert_eq!((ready.name.as_str(), ready.id), ("ready", Some(150)));
    for seq in 151..=WRITES as i64 {
        assert_eq!(stream.recv().await.unwrap().id, Some(seq));
    }
}

#[tokio::test]
async fn activity_starts_again_from_a_cursor_it_does_not_know() {
    let server = TestServer::start(TestHome::new(), &["--ui"], &[]);
    let id = write(&server, &["only record"]);
    // The browser kept the cursor of another store at the same address.
    let (mut stream, first) = open(&server.ui_url(), "", Some(999)).await;
    assert_eq!((first.name.as_str(), first.id), ("recent", Some(1)));
    assert_eq!(first.data["expired"], true);
    assert_eq!(first.data["events"][0]["ids"], json!([id]));
    write(&server, &["next record"]);
    assert_eq!(stream.recv().await.unwrap().id, Some(2));
}

#[cfg(feature = "test-hooks")]
#[tokio::test]
async fn activity_recovers_from_an_expired_cursor() {
    let home = TestHome::new();
    std::fs::write(
        home.path().join("config.toml"),
        "[events]\nmax_events = 2\n",
    )
    .unwrap();
    let server = TestServer::start(home, &["--ui"], &[("MEMI_TEST_SCALE", "0.001")]);
    for n in 0..5 {
        write(&server, &[&format!("retained event {n}")]);
    }
    let kept = tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let events = server.ok(&["events"])["events"].clone();
            if events.as_array().unwrap().len() == 2 {
                break events;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    let (mut stream, first) = open(&server.ui_url(), "", Some(1)).await;
    assert_eq!(first.name, "recent");
    assert_eq!(first.data["expired"], true);
    assert_eq!(first.data["events"][0]["seq"], kept[0]["seq"]);
    assert_eq!(first.data["covers_from"], kept[0]["time"]);
    write(&server, &["after the gap"]);
    assert_eq!(stream.recv().await.unwrap().id, Some(6));
}

#[tokio::test]
async fn activity_refuses_unknown_parameters() {
    let server = TestServer::start(TestHome::new(), &["--ui"], &[]);
    let http = Client::builder()
        .tls_certs_only([])
        .no_proxy()
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap();
    for query in ["last=201", "last=x", "technical=1", "since=3", "scope="] {
        let response = http
            .get(format!("{}/ui/api/activity?{query}", server.ui_url()))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{query}");
    }
}

/// The IDs of a result list.
fn ids(items: &Value) -> Vec<&str> {
    let items = items.as_array().unwrap().iter();
    items.map(|item| item["id"].as_str().unwrap()).collect()
}

#[tokio::test]
async fn search_ranks_and_tally_counts_within_a_filter() {
    let server = TestServer::start(TestHome::new(), &["--ui"], &[]);
    let url = server.ui_url();
    install(&server, "lab");
    let note = write(&server, &["--scope", "lab", "gimble and gyre"]);
    let mut toves = Vec::new();
    for (n, name) in ["snicker", "snack", "jubjub"].iter().enumerate() {
        let fields = json!({"gyre":format!("vorpal:{name}"),"wabe":n});
        toves.push(typed(&server, "lab", "tove", fields, "gimble"));
    }
    // Without a type it is recall itself.
    let plain = json!({"query":"gimble","scopes":["*"],"mode":"keyword","limit":10});
    assert_eq!(
        ids(&read(&url, "search", plain.clone()).await["results"]),
        ids(&read(&url, "recall", plain.clone()).await["results"])
    );
    let with = |more: Value| {
        let mut request = plain.clone();
        let more = more.as_object().unwrap().clone();
        request.as_object_mut().unwrap().extend(more);
        request
    };
    let typed_only = read(&url, "search", with(json!({"type":"tove"}))).await;
    assert_eq!(typed_only["results"].as_array().unwrap().len(), 3);
    assert!(typed_only["results"][0]["explain"]["keyword"]["rank"].is_u64());
    let large = json!([{"field":"wabe","op":"gte","value":2}]);
    let found = read(
        &url,
        "search",
        with(json!({"type":"tove","where":large.clone()})),
    )
    .await;
    assert_eq!(ids(&found["results"]), [&toves[2]]);
    let found = read(&url, "search", with(json!({"untyped":true}))).await;
    assert_eq!(ids(&found["results"]), [&note]);

    // The list is `query`, but what changed last comes first, page by page.
    server.ok(&["write", "--id", &note, "--summary", "gimble, changed"]);
    let mut changed = vec![note.clone()];
    changed.extend(toves.iter().rev().cloned());
    let query = read(&url, "query", json!({"scopes":["*"]})).await;
    assert_ne!(ids(&query["items"]), changed);
    let page = read(&url, "records", json!({"scopes":["*"],"limit":2})).await;
    let request = json!({"scopes":["*"],"limit":2,"cursor":page["next_cursor"]});
    let rest = read(&url, "records", request).await;
    assert_eq!([ids(&page["items"]), ids(&rest["items"])].concat(), changed);
    let by_field =
        json!({"scopes":["*"],"type":"tove","order_by":{"field":"wabe","direction":"asc"}});
    assert_eq!(
        read(&url, "records", by_field.clone()).await,
        read(&url, "query", by_field).await
    );

    let all = read(&url, "tally", json!({})).await;
    assert_eq!(
        all,
        json!({"records":4,"groups":[
            {"type":"tove","kind":"wug","records":3},{"type":null,"kind":"note","records":1}
        ]})
    );
    let tove = read(&url, "tally", json!({"type":"tove"})).await;
    assert_eq!(tove["fields"], json!({"gyre":3,"mimsy":3,"wabe":3}));
    for (filter, records) in [
        (json!({"entities":["vorpal:snack"]}), 1),
        (json!({"type":"tove","where":large}), 1),
        (json!({"untyped":true}), 1),
        (json!({"kind":"wug","scopes":["lab"]}), 3),
        (json!({"scopes":["elsewhere"]}), 0),
    ] {
        let tally = read(&url, "tally", filter.clone()).await;
        assert_eq!(tally["records"], records, "{filter}");
    }
    for bad in [
        json!({"where":[{"field":"wabe","op":"eq","value":1}]}),
        json!({"type":"tove","where":[{"field":"nope","op":"eq","value":1}]}),
    ] {
        assert_eq!(
            call(&url, "search", with(bad.clone())).await.0,
            StatusCode::BAD_REQUEST
        );
        assert_eq!(call(&url, "tally", bad).await.0, StatusCode::BAD_REQUEST);
    }

    // Another state is asked for alone.
    server.ok(&["maintenance", "invalidate", &toves[0], "--reason", "wrong"]);
    let found = read(&url, "search", with(json!({"state":"invalidated"}))).await;
    assert_eq!(ids(&found["results"]), [&toves[0]]);
    let wrong = call(&url, "search", with(json!({"state":"forgotten"}))).await;
    assert_eq!(wrong.0, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn a_forgotten_record_is_read_only_when_its_panel_asks() {
    let home = TestHome::new();
    let seed = TestServer::start(home.clone(), &[], &[]);
    let gone = write(&seed, &["--scope", "tiles:open", "A chipped tile"]);
    let live = write(&seed, &["--scope", "tiles:open", "A whole tile"]);
    let vault = write(&seed, &["--scope", "tiles:vault", "A vaulted tile"]);
    let denied = write(&seed, &["--scope", "locked:annex", "An annexed tile"]);
    seed.ok(&["maintenance", "forget", &gone, &vault, &denied]);
    seed.ok(&[
        "maintenance",
        "describe-scope",
        "tiles:vault",
        "--privacy",
        "private",
    ]);
    drop(seed);
    let server = TestServer::start(home, &["--ui", "--allow-scope", "tiles:*"], &[]);
    let url = server.ui_url();

    // The list of forgotten records follows the reader's level, and every other list leaves them out.
    let listed = read(
        &url,
        "records",
        json!({"scopes":["*"],"state":"forgotten","privacy":"normal"}),
    )
    .await;
    assert_eq!(listed["items"].as_array().unwrap().len(), 1, "{listed}");
    assert_eq!(listed["items"][0]["id"], json!(gone));
    let ordinary = read(&url, "records", json!({"scopes":["*"],"privacy":"normal"})).await;
    assert_eq!(ordinary["items"].as_array().unwrap().len(), 1, "{ordinary}");
    assert_eq!(ordinary["items"][0]["id"], json!(live));

    let (status, body) = call(&url, "get", json!({"ids":[gone],"privacy":"normal"})).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    let asked = json!({"ids":[gone],"include_forgotten":true,"privacy":"normal"});
    let found = read(&url, "get", asked).await;
    assert_eq!(found["memories"][0]["state"], "forgotten");
    assert_eq!(found["memories"][0]["text"], "A chipped tile");
    assert!(found["memories"][0]["forgotten_at"].is_string(), "{found}");

    // Asking for forgotten ones opens no scope that the server keeps closed.
    let asked = json!({"ids":[denied],"include_forgotten":true,"privacy":"confidential"});
    let (status, body) = call(&url, "get", asked).await;
    assert_ne!(status, StatusCode::OK, "{body}");
    assert!(!body.to_string().contains("annexed"), "{body}");
}

#[tokio::test]
async fn type_settings_reach_the_page_without_widening_it() {
    let endpoint = FakeEmbedder::start();
    let home = TestHome::new();
    home.embedding_config(&endpoint.url, "");
    let package = home.path().join("glaze.toml");
    std::fs::write(
        &package,
        r#"
name = "glaze"
description = "Invented"
[types.shard]
kind = "note"
behavior = "record"
description = "Goes at once"
embed = false
expire.after = "1s"
forget.after = "1s"
limits.summary = { warn_above = 12 }
[types.tile]
kind = "note"
behavior = "record"
description = "Waits for a lasting link"
fields.look = { type = "enum", values = ["plain", "cracked"] }
expire = { after = "1s", when = { look = ["cracked"] } }
forget = { after = "1s", only_if_linked = true, drop_embedding = true }
"#,
    )
    .unwrap();
    let seed = TestServer::start(home.clone(), &[], &[]);
    seed.ok(&["package", "apply", "--in", package.to_str().unwrap()]);
    seed.ok(&["package", "bind", "glaze", "*"]);
    let shard = |scope, text| write(&seed, &["--scope", scope, "--type", "shard", text]);
    let open_shards = [
        shard("kiln:open", "A shard of the blue bowl"),
        shard("kiln:open", "Another"),
    ];
    let vault_shard = shard("kiln:vault", "A vaulted shard");
    shard("locked:annex", "An annexed shard");
    let cracked = typed(
        &seed,
        "kiln:open",
        "tile",
        json!({"look":"cracked"}),
        "Blue tile",
    );
    let whole = typed(
        &seed,
        "kiln:open",
        "tile",
        json!({"look":"plain"}),
        "Green tile",
    );
    // A lasting record that only some may see points to the cracked tile.
    let keeper = write(&seed, &["--scope", "kiln:vault", "The secret ledger"]);
    seed.ok(&["link", "add", &keeper, &cracked, "--relation", "elaborates"]);
    for scope in ["kiln:vault", "locked:annex"] {
        seed.ok(&[
            "maintenance",
            "describe-scope",
            scope,
            "--privacy",
            "private",
        ]);
    }
    seed.ok(&["wait", "--pending"]);
    drop(seed);
    tokio::time::sleep(Duration::from_millis(2200)).await;
    // What is due goes when the server starts, in the closed scope only when that server may write there.
    let server = TestServer::start(home, &["--ui", "--allow-scope", "kiln:*"], &[]);
    let url = server.ui_url();
    let calls = endpoint.requests().len();
    let forgotten = json!({"scopes":["*"],"state":"forgotten","privacy":"private"});
    for _ in 0..50 {
        let listed = read(&url, "records", forgotten.clone()).await;
        if listed["items"].as_array().unwrap().len() == 3 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    let catalog = read(&url, "catalog", json!({"search":""})).await;
    let of = |name: &str| {
        let types = catalog["types"].as_array().unwrap();
        types
            .iter()
            .find(|one| one["name"] == name)
            .unwrap()
            .clone()
    };
    assert_eq!(of("shard")["embed"], false);
    assert_eq!(of("shard")["limits"], json!({"summary":{"warn_above":12}}));
    assert_eq!(
        of("tile")["expire"],
        json!({"after":"1s","when":{"look":["cracked"]}})
    );
    assert_eq!(
        of("tile")["forget"],
        json!({"after":"1s","drop_embedding":true,"only_if_linked":true})
    );
    // What is not set does not look configured.
    assert!(of("tile").get("embed").is_none() && of("tile").get("limits").is_none());

    // A step counts what its reader may see, and another scope is another step.
    for (privacy, counts) in [("normal", vec![2]), ("private", vec![2, 1])] {
        let stream = recent(&url, &format!("?kind=memory.forgotten&privacy={privacy}")).await;
        let steps = stream["events"].as_array().unwrap();
        let seen: Vec<_> = steps
            .iter()
            .map(|step| {
                assert_eq!(step["data"]["reason"], "type_cleanup");
                assert_eq!(step["data"]["count"], step["ids"].as_array().unwrap().len());
                step["data"]["count"].as_u64().unwrap()
            })
            .collect();
        assert_eq!(seen, counts, "{privacy}: {stream}");
        assert_eq!(stream.to_string().contains("vaulted"), privacy == "private");
        assert!(!stream.to_string().contains("annexed"));
    }

    // Each read says the same of a record that waits, and tells nobody of a link they may not see.
    let list = |state| json!({"scopes":["*"],"state":state,"privacy":"normal"});
    let waiting = read(&url, "records", list("expired")).await;
    let opened = read(&url, "get", json!({"ids":[cracked],"privacy":"normal"})).await;
    for record in [&waiting["items"][0], &opened["memories"][0]] {
        assert_eq!(record["id"], json!(cracked));
        assert_eq!(record["expires_at_source"], "type");
        assert_eq!(record["forget_wait"], "link");
    }
    assert_eq!(opened["memories"][0]["links"]["incoming"], json!([]));
    assert!(!format!("{waiting}{opened}").contains(&keeper));

    // So does each read of a forgotten one, whose summary stays within the limit of its type.
    let gone = read(&url, "records", list("forgotten")).await;
    let gone = gone["items"].as_array().unwrap();
    assert_eq!(gone.len(), 2);
    let asked = json!({"ids":[open_shards[0]],"include_forgotten":true,"privacy":"normal"});
    let opened = read(&url, "get", asked).await;
    let listed = gone.iter().find(|one| one["id"] == json!(open_shards[0]));
    for record in [listed.unwrap(), &opened["memories"][0]] {
        assert_eq!(record["forgotten_by"], "type");
        assert_eq!(
            record["embedding"],
            json!({"state":"disabled","reason":"type"})
        );
        assert_eq!(record["summary"], "A shard of \u{2026}");
    }
    let (status, _) = call(&url, "get", json!({"ids":[vault_shard]})).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Without a condition that matches there is no end.
    let whole = read(&url, "get", json!({"ids":[whole]})).await;
    assert!(whole["memories"][0]["expires_at"].is_null());
    assert!(whole["memories"][0].get("expires_at_source").is_none());

    // The page has no way to change any of this, and reading it asked the embedding service for nothing.
    for operation in [
        "package.apply",
        "package.bind",
        "forget",
        "restore",
        "write",
    ] {
        let (status, _) = call(&url, operation, json!({"ids":[open_shards[1]]})).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{operation}");
    }
    assert_eq!(endpoint.requests().len(), calls);
}

/// `records` and `get` say that a link is too private only to a reader who may see its origin and its scope.
#[tokio::test]
async fn a_link_that_is_too_private_is_told_only_within_the_effective_visibility() {
    let home = TestHome::new();
    let package = home.path().join("glaze.toml");
    std::fs::write(
        &package,
        r#"
name = "glaze"
description = "Invented"
[types.tile]
kind = "note"
behavior = "record"
description = "Waits for a lasting link"
expire.after = "1s"
forget = { after = "1s", only_if_linked = true }
"#,
    )
    .unwrap();
    let mut seed = TestServer::start(home.clone(), &[], &[]);
    seed.ok(&["package", "apply", "--in", package.to_str().unwrap()]);
    seed.ok(&["package", "bind", "glaze", "*"]);
    let tile = write(&seed, &["--scope", "open", "--type", "tile", "Blue tile"]);
    let alone = write(&seed, &["--scope", "open", "--type", "tile", "Lone tile"]);
    let origin = write(&seed, &["--scope", "origin", "The secret ledger"]);
    write(&seed, &["--scope", "links", "Another matter"]);
    seed.ok(&["link", "add", &origin, &tile, "--relation", "elaborates"]);
    for (scope, privacy) in [("origin", "private"), ("links", "confidential")] {
        seed.ok(&["maintenance", "describe-scope", scope, "--privacy", privacy]);
    }
    assert!(seed.stop().success());
    // A link can have a scope of its own, as after an import.
    let db = rusqlite::Connection::open(home.path().join("memi.db")).unwrap();
    let moved = db.execute(
        "UPDATE relations SET scope_id=(SELECT id FROM scopes WHERE name='links') WHERE from_id=?1",
        [&origin],
    );
    assert_eq!(moved.unwrap(), 1);
    drop(db);
    tokio::time::sleep(Duration::from_millis(2200)).await;

    // The details of the reads that tell it, once for each body that narrows them.
    async fn details(url: &str, tile: &str, more: Value) -> [Value; 3] {
        let body = |own: Value| {
            let mut body = own;
            let object = body.as_object_mut().unwrap();
            object.extend(more.as_object().unwrap().clone());
            body
        };
        let list = json!({"scopes":["*"],"state":"expired"});
        let listed = read(url, "records", body(list)).await;
        let opened = read(url, "get", body(json!({"ids":[tile]}))).await;
        let walked = read(url, "graph", body(json!({"node":tile,"scopes":["*"]}))).await;
        let walked = walked["memories"].as_array().unwrap();
        let root = walked.iter().find(|one| one["id"] == tile).unwrap();
        let items = listed["items"].as_array().unwrap();
        let row = items.iter().find(|one| one["id"] == tile).unwrap();
        for one in items.iter().filter(|one| one["id"] != tile) {
            assert!(one.get("forget_wait_detail").is_none(), "{one}");
        }
        [row, &opened["memories"][0], root].map(|record| {
            assert_eq!(record["forget_wait"], "link", "{record}");
            record["forget_wait_detail"].clone()
        })
    }
    let told = [json!("privacy"), json!("privacy"), json!("privacy")];
    let silent = [Value::Null, Value::Null, Value::Null];
    let mut server = TestServer::start(home.clone(), &["--ui"], &[]);
    let url = server.ui_url();
    for (more, expected) in [
        (json!({}), &silent),
        (json!({"privacy":"normal"}), &silent),
        (json!({"privacy":"private"}), &silent),
        (json!({"privacy":"confidential"}), &told),
        (
            json!({"privacy":"confidential","exclude_scopes":["origin"]}),
            &silent,
        ),
        (
            json!({"privacy":"confidential","exclude_scopes":["links"]}),
            &silent,
        ),
        (
            json!({"privacy":"confidential","scopes":["open","origin","links"]}),
            &told,
        ),
        (
            json!({"privacy":"confidential","scopes":["open","origin"]}),
            &silent,
        ),
        (
            json!({"privacy":"confidential","scopes":["open","links"]}),
            &silent,
        ),
        // To name a scope is not to be granted its level.
        (
            json!({"privacy":"normal","scopes":["*","origin","links"]}),
            &silent,
        ),
    ] {
        assert_eq!(
            &details(&url, &tile, more.clone()).await,
            expected,
            "{more}"
        );
    }
    // The panel reads within the scopes it is given, like its links.
    let narrow = json!({"ids":[tile],"privacy":"confidential","scopes":["open"]});
    let narrow = read(&url, "get", narrow).await;
    assert!(narrow["memories"][0].get("forget_wait_detail").is_none());
    assert_eq!(narrow["memories"][0]["links"]["incoming"], json!([]));

    // An ordinary reader gets the same answers whether or not the link exists.
    let ordinary = async |url: &str| {
        let mut all = Vec::new();
        for (operation, body) in [
            (
                "records",
                json!({"scopes":["*"],"state":"expired","privacy":"normal"}),
            ),
            ("get", json!({"ids":[tile,alone],"privacy":"normal"})),
            (
                "graph",
                json!({"node":tile,"scopes":["*"],"privacy":"normal"}),
            ),
            ("tally", json!({"privacy":"normal"})),
            ("overview", json!({"privacy":"normal"})),
            ("stats", json!({"privacy":"normal"})),
        ] {
            let mut answer = read(url, operation, body).await;
            if let Some(stats) = answer.as_object_mut() {
                // The file grows with every write, whoever may read it.
                stats.remove("database_bytes");
            }
            all.push(answer);
        }
        let activity = recent(url, "?privacy=normal").await;
        all.push(activity["events"].clone());
        all
    };
    let with_link = ordinary(&url).await;
    // The CLI removes a link only in the scope of its origin.
    let db = rusqlite::Connection::open(home.path().join("memi.db")).unwrap();
    let removed = db.execute("DELETE FROM relations WHERE from_id=?1", [&origin]);
    assert_eq!(removed.unwrap(), 1);
    drop(db);
    assert_eq!(ordinary(&url).await, with_link);
    let gone = details(&url, &tile, json!({"privacy":"confidential"})).await;
    assert_eq!(gone, silent);
    server.ok(&["link", "add", &origin, &tile, "--relation", "elaborates"]);
    assert!(server.stop().success());

    let db = rusqlite::Connection::open(home.path().join("memi.db")).unwrap();
    db.execute(
        "UPDATE relations SET scope_id=(SELECT id FROM scopes WHERE name='links') WHERE from_id=?1",
        [&origin],
    )
    .unwrap();
    drop(db);
    for (allowed, expected) in [
        (vec!["open", "origin"], &silent),
        (vec!["open", "links"], &silent),
        (vec!["open", "origin", "links"], &told),
    ] {
        let mut args = vec!["--ui"];
        for scope in &allowed {
            args.extend(["--allow-scope", scope]);
        }
        let mut server = TestServer::start(home.clone(), &args, &[]);
        let found = details(&server.ui_url(), &tile, json!({"privacy":"confidential"})).await;
        assert_eq!(&found, expected, "{allowed:?}");
        assert!(server.stop().success());
    }
}

#[tokio::test]
async fn records_left_out_by_their_type_are_counted_apart() {
    let endpoint = FakeEmbedder::start();
    let home = TestHome::new();
    home.embedding_config(&endpoint.url, "");
    let package = home.path().join("glaze.toml");
    std::fs::write(&package, "name = 'glaze'\ndescription = 'Invented'\n[types.shard]\nkind = 'note'\nbehavior = 'record'\ndescription = 'Words only'\nembed = false\n").unwrap();
    let server = TestServer::start(home, &["--ui"], &[]);
    server.ok(&["package", "apply", "--in", package.to_str().unwrap()]);
    server.ok(&["package", "bind", "glaze", "*"]);
    for (scope, text) in [("open", "One"), ("open", "Two"), ("vault", "Three")] {
        write(&server, &["--scope", scope, "--type", "shard", text]);
    }
    write(&server, &["--scope", "open", "An ordinary note"]);
    server.ok(&[
        "maintenance",
        "describe-scope",
        "vault",
        "--privacy",
        "private",
    ]);
    server.ok(&["wait", "--pending"]);
    let url = server.ui_url();
    for (privacy, excluded) in [("normal", 2), ("private", 3)] {
        let status = read(&url, "server.status", json!({"privacy":privacy})).await;
        let embeddings = read(&url, "embeddings.status", json!({"privacy":privacy})).await;
        for counts in [&status["embedding"], &embeddings] {
            let seen = ["excluded", "eligible", "embedded", "pending", "failed"]
                .map(|name| counts[name].as_u64().unwrap());
            assert_eq!(seen, [excluded, 1, 1, 0, 0], "{privacy}: {counts}");
        }
    }
}

/// A fast clock ends a record, another one takes its identity, and the clock is put right. The first
/// stays expired although its date is ahead again; a record that nobody replaced follows the clock.
#[cfg(feature = "test-hooks")]
#[tokio::test]
async fn a_record_that_lost_its_identity_stays_expired_when_the_clock_is_put_right() {
    let endpoint = FakeEmbedder::start();
    let home = TestHome::new();
    home.embedding_config(&endpoint.url, "");
    let package = home.path().join("shop.toml");
    std::fs::write(
        &package,
        r#"
name = "shop"
description = "Invented"
relations = [{ name = "minds", from = ["person"], to = ["org"], description = "Looks after" }]
[types.shift]
kind = "note"
behavior = "current"
description = "Who has the shift"
identity = ["day"]
derive = [{ from = "who", relation = "minds", to = "place" }]
expire.after = "1h"
[types.shift.fields]
day = { type = "string", required = true }
who = { type = "entity", accepts = ["person"] }
place = { type = "entity", accepts = ["org"] }
"#,
    )
    .unwrap();
    let start = |now| TestServer::start(home.clone(), &["--ui"], &[("MEMI_TEST_NOW", now)]);
    let shift = |server: &TestServer, scope, day, who: &str| {
        let fields =
            json!({"day":day,"who":format!("person:{who}"),"place":format!("org:{who}-yard")})
                .to_string();
        let topic = format!("topic-{who}");
        write(
            server,
            &[
                "--scope", scope, "--type", "shift", "--fields", &fields, "--topic", &topic,
                "--topic", "rota", who,
            ],
        )
    };

    let mut early = start("2026-05-01T09:00:00Z");
    early.ok(&["package", "apply", "--in", package.to_str().unwrap()]);
    early.ok(&["package", "bind", "shop", "*"]);
    let over = shift(&early, "yard", "sunday", "gus");
    assert!(early.stop().success());
    let mut right = start("2026-05-01T12:00:00Z");
    let replaced = shift(&right, "yard", "monday", "ada");
    let kept = shift(&right, "yard", "tuesday", "cyd");
    let hidden = shift(&right, "vault", "monday", "eve");
    right.ok(&[
        "maintenance",
        "describe-scope",
        "vault",
        "--privacy",
        "private",
    ]);
    assert!(right.stop().success());
    let mut fast = start("2026-05-01T14:00:00Z");
    let successor = shift(&fast, "yard", "monday", "ben");
    let hidden_successor = shift(&fast, "vault", "monday", "fay");
    fast.ok(&["wait", "--pending"]);
    // By the fast clock nothing else is live, whether or not it was replaced.
    let url = fast.ui_url();
    let tally = read(&url, "tally", json!({"privacy":"private"})).await;
    assert_eq!(tally["records"], 2, "{tally}");
    assert!(fast.stop().success());

    let server = start("2026-05-01T12:30:00Z");
    let url = server.ui_url();
    let private = [&hidden, &hidden_successor];
    for (privacy, live, ended) in [
        ("normal", vec![&kept, &successor], vec![&over, &replaced]),
        (
            "private",
            vec![&kept, &successor, &hidden_successor],
            vec![&over, &replaced, &hidden],
        ),
    ] {
        let count = live.len();
        let state = |id: &Value| {
            let has = |ids: &[&String]| ids.iter().any(|one| *id == json!(one));
            match (has(&live), has(&ended)) {
                (true, false) => "live",
                (false, true) => "expired",
                _ => panic!("{privacy}: {id} is not for this reader"),
            }
        };
        let body = |more: Value| {
            let mut body = json!({"privacy":privacy});
            body.as_object_mut()
                .unwrap()
                .extend(more.as_object().unwrap().clone());
            body
        };

        // What `get` and `records` say is the measure for everything below.
        for wanted in ["live", "expired"] {
            let listed = read(
                &url,
                "records",
                body(json!({"scopes":["*"],"state":wanted})),
            )
            .await;
            let items = listed["items"].as_array().unwrap();
            assert_eq!(
                items.len(),
                if wanted == "live" { count } else { ended.len() }
            );
            assert!(items.iter().all(|item| state(&item["id"]) == wanted));
        }

        let overview = read(&url, "overview", body(json!({}))).await;
        assert_eq!(overview["records"], count, "{privacy}: {overview}");
        assert_eq!(
            overview["kinds"]["items"],
            json!([{"kind":"note","records":count}])
        );
        assert_eq!(overview["record_types"]["items"][0]["records"], count);
        let members = overview["record_types"]["items"][0]["members"]
            .as_array()
            .unwrap();
        assert!(members.iter().all(|member| state(&member["id"]) == "live"));
        let yard = json!({"scope":"yard","records":2});
        assert!(
            overview["scopes"]["items"]
                .as_array()
                .unwrap()
                .contains(&yard)
        );
        let topics = overview["topics"]["items"].as_array().unwrap();
        assert_eq!(topics[0], json!({"topic":"rota","records":count}));
        assert!(!topics.iter().any(|one| one["topic"] == "topic-ada"));
        // The relation that only the replaced record supports is gone with it.
        let connections = overview["connections"]["items"].as_array().unwrap();
        let derived = connections
            .iter()
            .find(|one| one["via"] == "derived")
            .unwrap();
        assert_eq!(derived["count"], count, "{privacy}: {connections:?}");

        let tally = read(&url, "tally", body(json!({"type":"shift"}))).await;
        assert_eq!(tally["records"], count);
        assert_eq!(tally["groups"][0]["records"], count);
        assert_eq!(tally["fields"]["who"], count);

        let map = read(&url, "map", body(json!({}))).await;
        let rows = map["rows"].as_array().unwrap();
        // What ended is still on the Map, as before; only what it says is right.
        assert_eq!(rows.len(), live.len() + ended.len());
        for row in rows {
            assert_eq!(row["state"], state(&row["id"]), "{privacy} map: {row}");
        }

        for order in ["use", "connections"] {
            let listed = read(&url, "entities", body(json!({"order":order,"limit":100}))).await;
            let entity = |key: &str| {
                let all = listed["entities"].as_array().unwrap();
                all.iter().find(|one| one["key"] == key).cloned()
            };
            for (key, now) in [("ada", 0), ("gus", 0), ("cyd", 1), ("ben", 1)] {
                let one = entity(&format!("person:{key}")).unwrap();
                let counts = (&one["live"], &one["memories"], &one["not_live"]);
                let past = if now == 0 {
                    json!({"expired":1})
                } else {
                    json!({})
                };
                assert_eq!(counts, (&json!(now), &json!(1), &past), "{order}: {one}");
            }
            assert_eq!(entity("person:eve").is_some(), privacy == "private");
        }

        let activity = recent(&url, &format!("?privacy={privacy}")).await;
        let mut told = 0;
        let changes = read(&url, "changes", body(json!({"entity":"person:ada"}))).await;
        for event in [&activity, &changes]
            .iter()
            .flat_map(|stream| stream["events"].as_array().unwrap())
        {
            for record in event["records"].as_array().unwrap() {
                assert_eq!(record["state"], state(&record["id"]), "{privacy}: {event}");
                told += 1;
            }
        }
        assert_eq!(told, live.len() + ended.len() + 1);
        if privacy == "normal" {
            let all = format!("{overview}{tally}{map}{activity}{changes}");
            assert!(private.iter().all(|id| !all.contains(id.as_str())), "{all}");
        }
    }
}

#[tokio::test]
async fn failed_embeddings_are_listed() {
    let fake = FakeEmbedder::start();
    let home = TestHome::new();
    home.embedding_config(&fake.url, "");
    let server = TestServer::start(home, &["--ui"], &[]);
    let url = server.ui_url();
    assert_eq!(
        read(&url, "failed", json!({})).await,
        json!({"ids":[],"total":0})
    );
    fake.configure(|behavior| {
        behavior
            .errors
            .extend(vec![(400, "input refused".to_owned()); 20]);
    });
    let id = write(&server, &["cannot be embedded"]);
    for _ in 0..100 {
        let failed = read(&url, "failed", json!({})).await;
        if failed["total"] == 1 {
            assert_eq!(failed["ids"], json!([id]));
            let rest = read(&url, "failed", json!({"offset":1})).await;
            assert_eq!(rest, json!({"ids":[],"total":1}));
            let status = read(&url, "embeddings.status", json!({})).await;
            assert_eq!(status["failed"], 1);
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("the embedding did not fail");
}

#[tokio::test]
async fn failed_embeddings_use_web_selection_before_counting_and_paging() {
    let fake = FakeEmbedder::start();
    let home = TestHome::new();
    home.embedding_config(&fake.url, "");
    let seed = TestServer::start(home.clone(), &["--ui"], &[]);
    fake.configure(|behavior| {
        behavior
            .errors
            .extend(vec![(400, "input refused".to_owned()); 20]);
    });
    let open = write(&seed, &["--scope", "tiles:open", "Unembedded tile"]);
    let vault = write(&seed, &["--scope", "tiles:vault", "Unembedded vault"]);
    let denied = write(&seed, &["--scope", "locked:annex", "Unembedded annex"]);
    for scope in ["tiles:vault", "locked:annex"] {
        seed.ok(&[
            "maintenance",
            "describe-scope",
            scope,
            "--privacy",
            "confidential",
        ]);
    }
    let mut total = 0;
    for _ in 0..100 {
        let failed = read(&seed.ui_url(), "failed", json!({"privacy":"confidential"})).await;
        total = failed["total"].as_u64().unwrap();
        if total == 3 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(
        total, 3,
        "all three embeddings must fail before testing selection"
    );
    drop(seed);
    let server = TestServer::start(home, &["--ui", "--allow-scope", "tiles:*"], &[]);
    let url = server.ui_url();
    for (selection, expected, omitted) in [
        (json!({"scopes":["tiles:vault"]}), json!([vault]), false),
        (
            json!({"scopes":["*","tiles:vault"],"exclude_scopes":["tiles:open"]}),
            json!([vault]),
            false,
        ),
        (
            json!({"scopes":["*","tiles:vault"],"exclude_scopes":["tiles:vault"]}),
            json!([open]),
            false,
        ),
        (json!({"scopes":["locked:*"]}), json!([]), false),
        (json!({"scopes":["*"]}), json!([open]), true),
        (json!({}), json!([open]), true),
    ] {
        let mut request = selection;
        request["privacy"] = json!("normal");
        let total = expected.as_array().unwrap().len();
        for (offset, ids) in [(0, expected), (1, json!([]))] {
            request["offset"] = json!(offset);
            let (status, mut body) = call(&url, "failed", request.clone()).await;
            assert_eq!(status, StatusCode::OK, "{request}: {body}");
            let raw = body.to_string();
            assert!(
                !raw.contains(&denied) && !raw.contains("locked:annex"),
                "{raw}"
            );
            assert!(!raw.contains("tiles:vault"), "{raw}");
            let warnings = body.as_object_mut().unwrap().remove("warnings");
            if omitted {
                let warnings = warnings.as_ref().and_then(Value::as_array).unwrap();
                assert_eq!(warnings.len(), 1, "{request}: {warnings:?}");
                assert_eq!(warnings[0]["code"], "privacy");
                assert_eq!(warnings[0]["counts"], json!({"confidential":1}));
            } else {
                assert!(warnings.is_none(), "{request}: {warnings:?}");
            }
            assert_eq!(body, json!({"ids": ids,"total":total}), "{request}");
        }
    }
    let (status, body) = call(
        &url,
        "failed",
        json!({"scopes":["locked:annex"],"privacy":"normal"}),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["error"]["code"], "permission_denied");
    assert!(!body.to_string().contains(&denied), "{body}");
    assert!(body.get("ids").is_none() && body.get("total").is_none());
    assert!(body.get("warnings").is_none());
}

#[tokio::test]
async fn an_entity_has_its_changes_and_relations_page_by_page() {
    let home = TestHome::new();
    let server = TestServer::start(home.clone(), &["--ui"], &[]);
    let url = server.ui_url();
    install(&server, "*");
    write(&server, &["--scope", "lab", "about nobody"]);
    let first = write(
        &server,
        &["--scope", "lab", "--entity", "vorpal:snicker", "first"],
    );
    let second = write(
        &server,
        &["--scope", "secret", "--entity", "vorpal:snicker", "second"],
    );
    server.ok(&["write", "--id", &first, "--summary", "first, changed"]);
    let page = read(
        &url,
        "changes",
        json!({"entity":"vorpal:snicker","limit":2}),
    )
    .await;
    assert_eq!(kinds(&page), ["memory.updated", "memory.created"]);
    assert_eq!(page["events"][1]["records"][0]["id"], second);
    assert_eq!(page["more"], true);
    let before = &page["events"][1]["seq"];
    let rest = read(
        &url,
        "changes",
        json!({"entity":"vorpal:snicker","before":before}),
    )
    .await;
    assert_eq!(kinds(&rest), ["memory.created"]);
    assert_eq!(rest["events"][0]["records"][0]["id"], first);
    assert_eq!(rest["more"], false);

    // More relations than the graph shows, and one that records derive.
    let mut batch = String::new();
    for n in 0..105 {
        batch.push_str(&format!("rath_9:R{n:03} "));
    }
    for rath in batch.split_whitespace() {
        server.ok(&[
            "link",
            "add",
            "vorpal:snicker",
            rath,
            "--relation",
            "galumphs",
            "--role",
            "beamish",
            "--since",
            "2026-01-02",
            "--scope",
            "lab",
        ]);
    }
    let source = typed(
        &server,
        "secret",
        "blicket",
        json!({"chortle":"vorpal:snicker","manxome":"rath_9:Derived"}),
        "",
    );
    let mut seen = Vec::new();
    for offset in [0, 60] {
        let request = json!({"entity":"vorpal:snicker","limit":60,"offset":offset});
        let page = read(&url, "relations", request).await;
        assert_eq!(page["total"], 106);
        seen.extend(page["relations"].as_array().unwrap().clone());
    }
    assert_eq!(seen.len(), 106);
    let derived = seen
        .iter()
        .find(|one| one["other"]["key"] == "rath_9:Derived");
    assert_eq!(derived.unwrap()["supported_by"], json!([source]));
    let written = seen.iter().find(|one| one["other"]["key"] == "rath_9:R000");
    assert_eq!(written.unwrap()["role"], "beamish");
    assert_eq!(written.unwrap()["since"], "2026-01-02");
    assert_eq!(written.unwrap()["outgoing"], true);
    drop(server);

    let server = TestServer::start(home, &["--ui", "--allow-scope", "lab"], &[]);
    let url = server.ui_url();
    let changes = read(&url, "changes", json!({"entity":"vorpal:snicker"})).await;
    let relations = read(&url, "relations", json!({"entity":"vorpal:snicker"})).await;
    let tally = read(&url, "tally", json!({"entities":["vorpal:snicker"]})).await;
    assert_eq!(kinds(&changes)[..], ["memory.updated", "memory.created"]);
    assert_eq!(relations["total"], 105);
    assert_eq!(tally["records"], 1);
    let shown = format!("{changes}{relations}{tally}");
    assert!(!shown.contains("secret") && !shown.contains(&second) && !shown.contains("Derived"));
    for operation in ["changes", "relations"] {
        for entity in ["rath_9:Derived", "vorpal:nobody"] {
            let answer = call(&url, operation, json!({"entity":entity})).await;
            assert_eq!(answer.0, StatusCode::NOT_FOUND, "{operation} {entity}");
        }
    }
    let answer = call(&url, "tally", json!({"scopes":["secret"]})).await;
    assert_eq!(answer.0, StatusCode::FORBIDDEN);
    let answer = call(&url, "search", json!({"query":"x","scopes":["secret"]})).await;
    assert_eq!(answer.0, StatusCode::FORBIDDEN);
    let answer = call(&url, "records", json!({"scopes":["secret"]})).await;
    assert_eq!(answer.0, StatusCode::FORBIDDEN);
    let all = read(&url, "records", json!({"scopes":["*"]})).await;
    assert!(!all.to_string().contains(&second));
}
