#![cfg(feature = "ui")]

#[path = "support/fake_embedder.rs"]
mod fake_embedder;
mod support;

use std::time::Duration;

use fake_embedder::FakeEmbedder;
use reqwest::{Client, StatusCode};
use serde_json::{Value, json};
use support::server::{TestHome, TestServer};

fn fixture(extra: &str) -> (TestHome, FakeEmbedder, Client) {
    let home = TestHome::new();
    let endpoint = FakeEmbedder::start();
    home.embedding_config(&endpoint.url, extra);
    let http = Client::builder()
        .tls_certs_only([]) // Plain HTTP; the Nix build sandbox has no CA certificates.
        .no_proxy()
        .timeout(Duration::from_secs(3))
        .build()
        .unwrap();
    (home, endpoint, http)
}

async fn post(http: &Client, url: &str, operation: &str, args: Value) -> (StatusCode, Value) {
    let response = http
        .post(format!("{url}/api/{operation}"))
        .json(&args)
        .send()
        .await
        .unwrap();
    (response.status(), response.json().await.unwrap())
}

#[tokio::test]
async fn embedded_page_and_catalog_reads() {
    let (home, _endpoint, _) = fixture("");
    let server = TestServer::start(home, &["--ui", "--ui-port", "0"], &[]);
    let record = server.ok(&["write", "browser inspection"]);
    // Settle the embedding first: the two `stats` reads below must see the same pending/embedded counts.
    server.wait_embedding(record["memory"]["id"].as_str().unwrap(), "embedded");
    let url = server.ui_url();
    let http = Client::builder()
        .tls_certs_only([]) // Plain HTTP; the Nix build sandbox has no CA certificates.
        .no_proxy()
        .timeout(Duration::from_secs(3))
        .default_headers(
            [
                (
                    reqwest::header::ORIGIN,
                    "http://other.example.test".parse().unwrap(),
                ),
                (reqwest::header::HOST, "other.example.test".parse().unwrap()),
            ]
            .into_iter()
            .collect(),
        )
        .build()
        .unwrap();
    let html = http
        .get(&url)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .text()
        .await
        .unwrap();
    let asset = html
        .split_once("href=\"/assets/")
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0;
    http.get(format!("{url}/assets/{asset}"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let (status, stats) = post(&http, &url, "stats", json!({})).await;
    assert_eq!(status, StatusCode::OK);
    let mut cli = server.ok(&["stats"]);
    cli.as_object_mut().unwrap().remove("ok");
    assert_eq!(cli, stats);
    assert_eq!(
        post(&http, &url, "server.status", json!({})).await.1["pid"],
        server.pid()
    );
    assert_eq!(
        post(&http, &url, "query", json!({"limit":"bad"})).await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        post(
            &http,
            &url,
            "get",
            json!({"ids":["00000000-0000-7000-8000-000000000000"]})
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn ui_refuses_mutations() {
    let (home, _endpoint, http) = fixture("");
    let mut server = TestServer::start(home.clone(), &["--ui", "--ui-port", "0"], &[]);
    let record = server.ok(&["write", "protected record"]);
    let id = record["memory"]["id"].as_str().unwrap();
    server.wait_embedding(id, "embedded");
    let before = server.ok(&["query"]);
    let usage_before = server.ok(&["get", "--no-touch", id])["memories"][0]["usage"].clone();
    let catalog_before = server.ok(&["catalog"]);
    let url = server.ui_url();
    for (operation, args) in [
        ("write", json!({"text":"should not exist"})),
        ("maintenance.used", json!({"ids":[id]})),
        ("maintenance.purge", json!({"ids":[id]})),
        (
            "view.save",
            json!({"scope":"global","name":"local.sneaky","query":{}}),
        ),
        (
            "view.remove",
            json!({"scope":"global","name":"local.sneaky"}),
        ),
        (
            "package.apply",
            json!({"name":"sneaky","description":"must not install"}),
        ),
        ("package.bind", json!({"package":"sneaky","pattern":"*"})),
        ("list", json!({})),
        ("scopes", json!({})),
        ("embeddings.reindex", json!({})),
        ("server.stop", json!({})),
    ] {
        assert_eq!(
            post(&http, &url, operation, args).await.0,
            StatusCode::NOT_FOUND,
            "{operation}"
        );
    }
    // Other methods are refused the same way, including on the UI's own routes.
    for (method, path) in [
        (reqwest::Method::GET, "write"),
        (reqwest::Method::DELETE, "stats"),
        (reqwest::Method::POST, "events"),
        (reqwest::Method::PUT, "map"),
    ] {
        let response = http
            .request(method, format!("{url}/api/{path}"))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{path}");
        let body: Value = response.json().await.unwrap();
        assert_eq!(body["error"]["code"], "method_not_found", "{path}");
    }
    assert_eq!(server.ok(&["server", "status"])["pid"], server.pid());
    assert_eq!(server.ok(&["catalog"]), catalog_before);
    assert_eq!(
        server.ok(&["get", "--no-touch", id])["memories"][0]["usage"],
        usage_before
    );
    assert!(server.stop().success());
    let reopened = TestServer::start(home, &[], &[]);
    assert_eq!(reopened.ok(&["query"]), before);
    assert_eq!(reopened.ok(&["catalog"]), catalog_before);
}

#[tokio::test]
async fn ui_honors_the_existing_scope_policy() {
    let (home, _endpoint, http) = fixture("");
    let seed = TestServer::start(home.clone(), &[], &[]);
    let hidden = seed.ok(&["write", "private information"]);
    seed.ok(&["write", "work information", "--scope", "work:alpha"]);
    let commitments = concat!(env!("CARGO_MANIFEST_DIR"), "/docs/packages/commitments.json");
    seed.ok(&["package", "apply", "--in", commitments]);
    seed.ok(&["package", "bind", "commitments", "global"]);
    seed.ok(&["package", "bind", "commitments", "work:alpha"]);
    for (scope, name) in [
        ("global", "local.hidden-plan"),
        ("work:alpha", "local.shared-plan"),
    ] {
        let file = seed.home.path().join(format!("{name}.json"));
        std::fs::write(
            &file,
            json!({"name":name,"description":format!("{name} wording"),"query":{"type":"commitment"}})
                .to_string(),
        )
        .unwrap();
        seed.ok(&["view", "save", "--scope", scope, "--in", file.to_str().unwrap()]);
    }
    drop(seed);
    let server = TestServer::start(
        home,
        &["--ui", "--ui-port", "0", "--allow-scope", "work:*"],
        &[],
    );
    let url = server.ui_url();
    let (status, scopes) = post(&http, &url, "catalog", json!({"section":"scopes"})).await;
    assert_eq!(status, StatusCode::OK);
    assert!(scopes.to_string().contains("work:alpha"));
    assert!(!scopes.to_string().contains("global"));
    // Discovery lists the visible local view and no hidden one.
    let (status, catalog) = post(&http, &url, "catalog", json!({})).await;
    assert_eq!(status, StatusCode::OK, "{catalog}");
    assert!(!catalog.to_string().contains("hidden-plan"), "{catalog}");
    assert!(catalog.to_string().contains("shared-plan"), "{catalog}");
    assert!(catalog.to_string().contains("commitments.by-person"), "{catalog}");
    // Explicit reads from a hidden scope fail without echoing its content.
    for (operation, args) in [
        ("get", json!({"ids":[hidden["memory"]["id"]]})),
        ("query", json!({"scopes":["global"]})),
        (
            "query",
            json!({"scopes":["global"],"view":"local.hidden-plan"}),
        ),
        (
            "query",
            json!({"scopes":["global"],"view":"commitments.by-person","parameters":{"person":"person:alex"}}),
        ),
        ("catalog", json!({"scope":"global"})),
        (
            "catalog",
            json!({"scope":"global","view":"local.hidden-plan"}),
        ),
        ("context", json!({"scopes":["global"]})),
    ] {
        let (status, body) = post(&http, &url, operation, args).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{operation}: {body}");
        assert_eq!(body["error"]["code"], "permission_denied", "{operation}");
        assert!(!body.to_string().contains("private information"));
        assert!(!body.to_string().contains("hidden-plan wording"));
    }
    // An all-scopes query searches only what is allowed.
    let (status, page) = post(&http, &url, "query", json!({"scopes":["*"]})).await;
    assert_eq!(status, StatusCode::OK, "{page}");
    assert_eq!(page["searched_scopes"], json!(["work:alpha"]));
    assert!(!page.to_string().contains("private information"));
}

#[tokio::test]
async fn ui_serves_the_graph_read() {
    let (home, _endpoint, http) = fixture("");
    let server = TestServer::start(
        home,
        &["--ui", "--ui-port", "0"],
        &[("MEMI_TEST_SCALE", "0.01")],
    );
    let software = concat!(env!("CARGO_MANIFEST_DIR"), "/docs/packages/software.json");
    server.ok(&["package", "apply", "--in", software]);
    let record = server.ok(&["write", "graph probe", "--entity", "host:node1"]);
    let id = record["memory"]["id"].as_str().unwrap();
    server.ok(&["link", "add", id, "person:alex", "--relation", "about"]);
    let control = server.ok(&["write", "control record"]);
    let control = control["memory"]["id"].as_str().unwrap();
    let usage = |id| server.ok(&["get", "--no-touch", id])["memories"][0]["usage"].clone();
    let state = || {
        [
            server.ok(&["catalog"]),
            server.ok(&["entity", "list"]),
            server.ok(&["get", "--no-touch", id]),
        ]
    };
    let before = usage(id);
    let url = server.ui_url();
    let (status, graph) = post(&http, &url, "graph", json!({"node":id,"depth":2})).await;
    assert_eq!(status, StatusCode::OK, "{graph}");
    let mut cli = server.ok(&["graph", id, "--depth", "2"]);
    cli.as_object_mut().unwrap().remove("ok");
    assert_eq!(graph, cli);
    assert_eq!(graph["nodes"].as_array().unwrap().len(), 3, "{graph}");
    let changed = state();
    for (operation, args) in [
        (
            "package.bind",
            json!({"package":"software","pattern":"project:*"}),
        ),
        ("entity.set", json!({"entity":"person:alex","name":"Alex"})),
        ("entity.list", json!({})),
        (
            "link.add",
            json!({"from":id,"to":"org:acme","relation":"about"}),
        ),
    ] {
        assert_eq!(
            post(&http, &url, operation, args).await.0,
            StatusCode::NOT_FOUND,
            "{operation}"
        );
    }
    assert_eq!(state(), changed);
    server.ok(&["get", control]);
    tokio::time::timeout(Duration::from_secs(5), async {
        while usage(control)["access_count"] == 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(usage(id), before);
}

#[tokio::test]
async fn ui_probes_leave_usage_unchanged() {
    let (home, _endpoint, http) = fixture("");
    let server = TestServer::start(
        home,
        &["--ui", "--ui-port", "0"],
        &[("MEMI_TEST_SCALE", "0.01")],
    );
    let record = server.ok(&["write", "aurora inspection"]);
    let id = record["memory"]["id"].as_str().unwrap();
    // Observe real scheduled flushes using a separate control memory.
    let control = server.ok(&["write", "control record"]);
    let control = control["memory"]["id"].as_str().unwrap();
    let usage = |id| server.ok(&["get", "--no-touch", id])["memories"][0]["usage"].clone();
    let before = usage(id);
    let url = server.ui_url();
    for (operation, args) in [
        (
            "get",
            json!({"ids":[id],"no_touch":false,"_meta":{"no_touch":false,"timeout_ms":0}}),
        ),
        ("history", json!({"id":id})),
        (
            "recall",
            json!({"query":"aurora","mode":"keyword","explain":false,"_meta":{"no_touch":false}}),
        ),
    ] {
        let (status, result) = post(&http, &url, operation, args).await;
        assert_eq!(status, StatusCode::OK, "{operation}: {result}");
        if operation == "recall" {
            assert_eq!(result["results"][0]["id"], id);
            assert!(result["results"][0]["explain"].is_object());
        }
    }
    server.ok(&["get", control]);
    tokio::time::timeout(Duration::from_secs(5), async {
        while usage(control)["access_count"] == 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(usage(id), before);
}

#[tokio::test]
async fn context_preview_is_the_actual_briefing() {
    let (home, _endpoint, http) = fixture("");
    let server = TestServer::start(
        home,
        &["--ui", "--ui-port", "0"],
        &[("MEMI_TEST_SCALE", "0.01")],
    );
    let record = server.ok(&["write", "aurora inspection checklist", "--scope", "work:a"]);
    let id = record["memory"]["id"].as_str().unwrap();
    server.wait_embedding(id, "embedded");
    server.ok(&["write", "aurora budget note", "--scope", "work:a", "--pin"]);
    let control = server.ok(&["write", "control record"]);
    let control = control["memory"]["id"].as_str().unwrap();
    let usage = |id| server.ok(&["get", "--no-touch", id])["memories"][0]["usage"].clone();
    let before = usage(id);
    let url = server.ui_url();
    for (args, cli) in [
        (
            json!({"scopes":["work:a"],"query":"aurora","budget":4000,"_meta":{"no_touch":false}}),
            vec!["context", "--scope", "work:a", "--query", "aurora"],
        ),
        (
            json!({"scopes":["work:a"],"query":"aurora","budget":60}),
            vec![
                "context", "--scope", "work:a", "--query", "aurora", "--budget", "60",
            ],
        ),
        (
            json!({"scopes":["work:a"]}),
            vec!["context", "--scope", "work:a"],
        ),
    ] {
        let (status, preview) = post(&http, &server.ui_url(), "context", args).await;
        assert_eq!(status, StatusCode::OK, "{preview}");
        let mut cli = server.ok(&cli);
        cli.as_object_mut().unwrap().remove("ok");
        assert_eq!(preview, cli);
        assert!(preview["searched_scopes"] == json!(["work:a"]));
    }
    let (status, bad) = post(&http, &url, "context", json!({"budget":"large"})).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}");
    server.ok(&["get", control]);
    tokio::time::timeout(Duration::from_secs(5), async {
        while usage(control)["access_count"] == 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(usage(id), before);
}

#[tokio::test]
async fn ui_context_honors_the_existing_scope_policy() {
    let (home, _endpoint, http) = fixture("");
    let seed = TestServer::start(home.clone(), &[], &[]);
    seed.ok(&["write", "private information"]);
    seed.ok(&["write", "work information", "--scope", "work:alpha"]);
    drop(seed);
    let server = TestServer::start(
        home,
        &["--ui", "--ui-port", "0", "--allow-scope", "work:*"],
        &[],
    );
    let url = server.ui_url();
    let (status, body) = post(&http, &url, "context", json!({"scopes":["global"]})).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["error"]["code"], "permission_denied");
    assert!(!body.to_string().contains("private information"));
    let (status, body) = post(&http, &url, "context", json!({"scopes":["*"]})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["searched_scopes"], json!(["work:alpha"]));
    assert!(!body.to_string().contains("private information"));
}

#[tokio::test]
async fn ui_entity_reads_follow_policy_and_leave_usage_unchanged() {
    let (home, _endpoint, http) = fixture("");
    let seed = TestServer::start(home.clone(), &[], &[]);
    let allowed = seed.ok(&[
        "write",
        "Atlas rack inspection",
        "--scope",
        "work:alpha",
        "--entity",
        "device:atlas",
    ]);
    let allowed = allowed["memory"]["id"].as_str().unwrap().to_owned();
    seed.ok(&[
        "write",
        "Atlas private maintenance",
        "--entity",
        "device:atlas",
    ]);
    seed.ok(&[
        "maintenance",
        "describe-scope",
        "--description",
        "Hidden scope description",
        "global",
    ]);
    seed.ok(&[
        "maintenance",
        "describe-scope",
        "--description",
        "Visible scope description",
        "work:alpha",
    ]);
    drop(seed);
    let server = TestServer::start(
        home,
        &["--ui", "--ui-port", "0", "--allow-scope", "work:*"],
        &[("MEMI_TEST_SCALE", "0.01")],
    );
    let control = server.ok(&["write", "control record", "--scope", "work:alpha"]);
    let control = control["memory"]["id"].as_str().unwrap();
    let usage = |id| server.ok(&["get", "--no-touch", id])["memories"][0]["usage"].clone();
    let before = usage(&allowed);
    let url = server.ui_url();
    let request = json!({"scopes":["*"],"entities":["device:atlas"],"state":"live","order":"newest","limit":20});
    let (status, page) = post(&http, &url, "query", request.clone()).await;
    assert_eq!(status, StatusCode::OK, "{page}");
    let mut cli = server.ok(&[
        "query",
        "--scope",
        "*",
        "--entity",
        "device:atlas",
        "--limit",
        "20",
    ]);
    cli.as_object_mut().unwrap().remove("ok");
    assert_eq!(page, cli);
    let ids: Vec<&Value> = page["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|memory| &memory["id"])
        .collect();
    assert_eq!(ids, [&json!(allowed)], "{page}");
    assert!(!page.to_string().contains("private maintenance"));
    let (_, scopes) = post(
        &http,
        &url,
        "catalog",
        json!({"section":"scopes","all":true}),
    )
    .await;
    assert!(scopes.to_string().contains("Visible scope description"));
    assert!(!scopes.to_string().contains("Hidden scope description"));
    let (_, details) = post(&http, &url, "get", json!({"ids":[allowed]})).await;
    assert_eq!(details["memories"][0]["entities"], json!(["device:atlas"]));
    let (status, denied) = post(
        &http,
        &url,
        "query",
        json!({"scopes":["global"],"entities":["device:atlas"]}),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{denied}");
    let (status, graph) = post(
        &http,
        &url,
        "graph",
        json!({"node":"device:atlas","depth":2}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{graph}");
    assert!(!graph.to_string().contains("private maintenance"));
    server.ok(&["get", control]);
    tokio::time::timeout(Duration::from_secs(5), async {
        while usage(control)["access_count"] == 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(usage(&allowed), before);
}
