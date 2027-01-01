#![cfg(feature = "ui")]

#[path = "support/fake_embedder.rs"]
mod fake_embedder;
mod support;

use std::{
    io::{Read, Write},
    net::TcpStream,
    time::Duration,
};

use fake_embedder::FakeEmbedder;
use reqwest::{Client, Method, StatusCode, header};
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
        .post(format!("{url}/ui/api/{operation}"))
        .json(&args)
        .send()
        .await
        .unwrap();
    (response.status(), response.json().await.unwrap())
}

#[tokio::test]
async fn embedded_page_and_catalog_reads() {
    let (home, _endpoint, http) = fixture("");
    let server = TestServer::start(home, &["--ui"], &[]);
    let record = server.ok(&["write", "browser inspection"]);
    // Settle the embedding first: the two `stats` reads below must see the same pending/embedded counts.
    server.wait_embedding(record["memory"]["id"].as_str().unwrap(), "embedded");
    let url = server.ui_url();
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
async fn foreign_host_is_refused_on_every_ui_route() {
    let (home, _endpoint, http) = fixture("");
    let server = TestServer::start(home, &["--ui"], &[]);
    server.ok(&["write", "private test memory"]);
    let url = server.ui_url();
    let html = http.get(&url).send().await.unwrap().text().await.unwrap();
    let asset = html
        .split_once("href=\"/assets/")
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0;
    for (method, path) in [
        (Method::GET, "/"),
        (Method::GET, &format!("/assets/{asset}")),
        (Method::POST, "/ui/api/stats"),
        (Method::GET, "/ui/api/activity"),
        (Method::POST, "/ui/api/not-an-operation"),
        (Method::GET, "/ui/api/not/an/operation"),
    ] {
        let response = http
            .request(method, format!("{url}{path}"))
            .header(header::HOST, "other.example.test:8080")
            .json(&json!({}))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::FORBIDDEN, "{path}");
        assert_eq!(
            response.headers()[header::CONTENT_TYPE],
            "text/plain; charset=utf-8"
        );
        assert_eq!(
            response.text().await.unwrap(),
            concat!(
                "The memi web UI does not accept the Host name `other.example.test`. ",
                "Add the name you use to `ui_hosts` in the settings, then restart memi.\n",
            )
        );
    }
}

#[tokio::test]
async fn ui_accepts_only_loopback_and_configured_names() {
    let (home, _endpoint, http) = fixture("[server]\nui_hosts = [\"memi.example.org\"]\n");
    let server = TestServer::start(home, &["--ui"], &[]);
    let url = server.ui_url();
    assert_eq!(
        server.ok(&["config", "show"])["server"]["ui_hosts"],
        json!({"value":["memi.example.org"],"source":"file"})
    );
    for (name, origin) in [
        ("localhost", "http://localhost"),
        ("LOCALHOST:5173", "http://localhost:5174"),
        ("127.0.0.1", "http://127.0.0.1"),
        ("127.0.0.1:5173", "http://127.0.0.42:5174"),
        ("[::1]", "http://[::1]"),
        ("[::1]:5173", "http://[::1]:5174"),
        ("memi.example.org", "https://memi.example.org"),
        ("MEMI.EXAMPLE.ORG:8443", "https://MEMI.EXAMPLE.ORG:443"),
    ] {
        let response = http
            .post(format!("{url}/ui/api/stats"))
            .header(header::HOST, name)
            .header(header::ORIGIN, origin)
            .json(&json!({}))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK, "{name} / {origin}");
    }
    for name in ["memi.example.org.other.test", "xmemi.example.org"] {
        let response = http
            .get(&url)
            .header(header::HOST, name)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::FORBIDDEN, "{name}");
    }
    for origin in [
        "http://other.example.test:8080",
        "null",
        "ftp://localhost",
        "http://localhost/",
        "http://localhost?question",
        "http://localhost#fragment",
        "http://user@localhost",
        "http://localhost http://localhost",
    ] {
        let response = http
            .get(&url)
            .header(header::ORIGIN, origin)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::FORBIDDEN, "{origin}");
        let body = response.text().await.unwrap();
        assert!(body.contains("Origin"), "{body}");
        if origin.starts_with("http://other.example.test") {
            assert!(body.contains("`other.example.test`"));
        } else {
            assert!(!body.contains(origin), "{body}");
        }
    }
}

#[test]
fn ui_requires_one_readable_host_header() {
    let (home, _endpoint, _) = fixture("");
    let server = TestServer::start(home, &["--ui"], &[]);
    let url = server.ui_url();
    for headers in [
        &b""[..],
        b"Host: localhost\r\nHost: localhost\r\n",
        b"Host: localhost, localhost\r\n",
        b"Host: localhost:+80\r\n",
        b"Host: localhost\xff\r\n",
    ] {
        let mut connection = TcpStream::connect(url.strip_prefix("http://").unwrap()).unwrap();
        connection
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        connection
            .write_all(b"GET / HTTP/1.1\r\nConnection: close\r\n")
            .unwrap();
        connection.write_all(headers).unwrap();
        connection.write_all(b"\r\n").unwrap();
        let mut response = String::new();
        connection.read_to_string(&mut response).unwrap();
        assert!(response.starts_with("HTTP/1.1 403"), "{response}");
        let (_, body) = response.split_once("\r\n\r\n").unwrap();
        assert!(
            body.starts_with("The memi web UI requires a single valid Host header"),
            "{body}"
        );
    }
}

#[tokio::test]
async fn agent_paths_ignore_ui_host_names() {
    let (home, _endpoint, http) = fixture("");
    let server = TestServer::start(home, &["--ui"], &[]);
    let url = server.ui_url();
    for path in ["/api", "/mcp"] {
        let local = http
            .get(format!("{url}{path}"))
            .send()
            .await
            .unwrap()
            .status();
        assert!(!matches!(
            local,
            StatusCode::FORBIDDEN | StatusCode::NOT_FOUND
        ));
        let foreign = http
            .get(format!("{url}{path}"))
            .header(header::HOST, "other.example.test")
            .send()
            .await
            .unwrap()
            .status();
        assert_eq!(foreign, local, "{path}");
    }
}

#[tokio::test]
async fn ui_refuses_mutations() {
    let (home, _endpoint, http) = fixture("");
    let mut server = TestServer::start(home.clone(), &["--ui"], &[]);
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
            "saved.add",
            json!({"scope":"global","view":{"name":"sneaky","description":"Sneaky","query":{}}}),
        ),
        (
            "saved.remove",
            json!({"scope":"global","name":"local.sneaky","expected_version":1}),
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
        (reqwest::Method::GET, "events"),
        (reqwest::Method::POST, "events"),
        (reqwest::Method::PUT, "map"),
        (reqwest::Method::POST, "activity"),
        (reqwest::Method::GET, "overview"),
        (reqwest::Method::GET, "entities"),
    ] {
        let response = http
            .request(method, format!("{url}/ui/api/{path}"))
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
async fn lua_source_is_not_accepted_by_the_ui() {
    let (home, _endpoint, http) = fixture("[lua]\nenabled = true\n");
    let server = TestServer::start(home, &["--ui"], &[]);
    assert_eq!(
        server.ok(&["server", "status"])["lua"]["enabled"],
        cfg!(feature = "lua")
    );
    let url = server.ui_url();
    let eval = post(&http, &url, "lua.eval", json!({"lua":"return 42"})).await;
    let write = post(
        &http,
        &url,
        "lua.write",
        json!({
            "lua":"return memi.write({text='must not run'})", "scopes":["global"]
        }),
    )
    .await;
    for ((status, body), method) in [(eval, "lua.eval"), (write, "lua.write")] {
        assert_eq!(status, StatusCode::NOT_FOUND, "{method}: {body}");
        assert_eq!(body["error"]["code"], "method_not_found", "{method}");
    }
    assert_eq!(server.ok(&["query"])["items"], json!([]));
}

#[cfg(feature = "lua")]
#[tokio::test]
async fn ui_reads_the_whole_lua_answer() {
    let (home, _endpoint, http) = fixture("[lua]\nenabled = true\n");
    let server = TestServer::start(home, &["--ui"], &[]);
    server.ok(&["write", "seed"]);
    let file = server.home.path().join("large.lua");
    std::fs::write(&file, "return {type='view',name='large',description='Large',run=function() return string.rep('x', 204800) end}").unwrap();
    server.ok(&["saved", "add", file.to_str().unwrap(), "--scope", "global"]);
    let mut args = json!({"view":"local.large","scopes":["global"]});
    let (_, body) = post(&http, &server.ui_url(), "query", args.clone()).await;
    assert_eq!(body["error"]["code"], "lua_limit", "{body}");
    assert!(
        body["error"]["message"]
            .as_str()
            .unwrap()
            .contains("limit is 131072."),
        "{body}"
    );
    args["max_answer_bytes"] = json!(1048576);
    let (status, body) = post(&http, &server.ui_url(), "query", args).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["value"], "x".repeat(204800));
}

#[tokio::test]
async fn ui_honors_the_existing_scope_policy() {
    let (home, _endpoint, http) = fixture("");
    let seed = TestServer::start(home.clone(), &[], &[]);
    let hidden = seed.ok(&["write", "private information"]);
    seed.ok(&["write", "work information", "--scope", "work:alpha"]);
    let commitments = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/docs/packages/commitments.toml"
    );
    seed.ok(&["package", "apply", "--in", commitments]);
    seed.ok(&["package", "bind", "commitments", "global"]);
    seed.ok(&["package", "bind", "commitments", "work:alpha"]);
    for (scope, name) in [("global", "hidden-plan"), ("work:alpha", "shared-plan")] {
        let file = seed.home.path().join(format!("{name}.json"));
        std::fs::write(
            &file,
            json!({"name":name,"description":format!("{name} wording"),"query":{"type":"commitment"}})
                .to_string(),
        )
        .unwrap();
        seed.ok(&["saved", "add", file.to_str().unwrap(), "--scope", scope]);
    }
    drop(seed);
    let server = TestServer::start(home, &["--ui", "--allow-scope", "work:*"], &[]);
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
    assert!(
        catalog.to_string().contains("commitments.by-person"),
        "{catalog}"
    );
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
async fn web_scope_hints_attenuate_broad_reads_and_restored_pins() {
    let (home, _endpoint, http) = fixture("");
    let seed = TestServer::start(home.clone(), &[], &[]);
    let mut ids = Vec::new();
    for (scope, note) in [
        ("work:a", "Excluded amber tile"),
        ("work:b", "Visible copper tile"),
        ("work:c", "Confidential violet tile"),
        ("denied", "Denied silver tile"),
    ] {
        let written = seed.ok(&["write", note, "--scope", scope, "--entity", "person:tiler"]);
        ids.push(written["memory"]["id"].clone());
    }
    seed.ok(&[
        "maintenance",
        "describe-scope",
        "work:c",
        "--privacy",
        "confidential",
    ]);
    for scope in ["work:c", "denied"] {
        let file = seed.home.path().join("preview.json");
        std::fs::write(
            &file,
            r#"{"name":"tiles","description":"Invented tiles","query":{}}"#,
        )
        .unwrap();
        seed.ok(&["saved", "add", file.to_str().unwrap(), "--scope", scope]);
    }
    drop(seed);
    let server = TestServer::start(home, &["--ui", "--allow-scope", "work:*"], &[]);
    let url = server.ui_url();
    for scopes in [json!(["*"]), json!(["work:*"])] {
        let args = json!({"scopes":scopes,"exclude_scopes":["work:a"],"privacy":"normal"});
        let (status, page) = post(&http, &url, "records", args.clone()).await;
        assert_eq!(status, StatusCode::OK, "{page}");
        assert_eq!(page["searched_scopes"], json!(["work:b"]));
        assert_eq!(page["warnings"][0]["counts"], json!({"confidential":1}));
        let (status, tally) = post(&http, &url, "tally", args.clone()).await;
        assert_eq!(status, StatusCode::OK, "{tally}");
        assert_eq!(tally["records"], 1);
        let mut detail = args;
        detail["ids"] = json!([ids[0], ids[1], ids[2]]);
        let (status, detail) = post(&http, &url, "get", detail).await;
        assert_eq!(status, StatusCode::OK, "{detail}");
        assert_eq!(detail["memories"].as_array().unwrap().len(), 1);
        assert_eq!(detail["memories"][0]["id"], ids[1]);
    }
    let (status, exact) = post(
        &http,
        &url,
        "query",
        json!({"view":"local.tiles","scopes":["work:c"]}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{exact}");
    assert_eq!(exact["items"][0]["id"], ids[2]);
    let (status, pin) = post(
        &http,
        &url,
        "query",
        json!({"view":"local.tiles","scopes":["work:c"],"pin":true}),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{pin}");
    let (status, detail) = post(
        &http,
        &url,
        "get",
        json!({"ids":[ids[2]],"scopes":["work:c"]}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["memories"], json!([]));
    let (status, direct) = post(&http, &url, "get", json!({"ids":[ids[2]]})).await;
    assert_eq!(status, StatusCode::OK, "{direct}");
    assert_eq!(direct["memories"][0]["privacy"], "confidential");
    for (scopes, expected) in [(json!(["work:*"]), &ids[1]), (json!(["work:c"]), &ids[2])] {
        let (status, graph) = post(
            &http,
            &url,
            "graph",
            json!({"node":"person:tiler","scopes":scopes,"exclude_scopes":["work:a"]}),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{graph}");
        assert_eq!(graph["nodes"].as_array().unwrap().len(), 2);
        assert_eq!(graph["memories"].as_array().unwrap().len(), 1);
        assert_eq!(&graph["memories"][0]["id"], expected);
        assert!(!graph.to_string().contains("Denied silver tile"));
    }
    for (operation, args) in [
        (
            "query",
            json!({"view":"local.tiles","scopes":["denied"],"pin":true,"privacy":"confidential"}),
        ),
        (
            "get",
            json!({"ids":[ids[3]],"scopes":["*"],"privacy":"confidential"}),
        ),
    ] {
        let (status, answer) = post(&http, &url, operation, args).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{answer}");
        assert!(!answer.to_string().contains("Denied silver tile"));
    }
}

#[tokio::test]
async fn activity_privacy_filters_before_enriching_and_advances_the_cursor() {
    let (home, _endpoint, http) = fixture("");
    let server = TestServer::start(home, &["--ui"], &[]);
    let original = server.ok(&["write", "Fixture original"]);
    let old = original["memory"]["id"].as_str().unwrap();
    let replacement = server.ok(&[
        "write",
        "--supersede",
        old,
        "--scope",
        "fixture-a",
        "--entity",
        "person:excluded",
        "Excluded replacement",
    ]);
    let hidden = replacement["memory"]["id"].as_str().unwrap();
    server.ok(&[
        "maintenance",
        "describe-scope",
        "fixture-a",
        "--privacy",
        "private",
    ]);
    let (status, _) = post(
        &http,
        &server.ui_url(),
        "changes",
        json!({"entity":"person:excluded"}),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    server.ok(&["entity", "add", "person:fixture"]);
    let removed = server.ok(&["entity", "show", "person:fixture"])["id"]
        .as_str()
        .unwrap()
        .to_owned();
    server.ok(&["entity", "remove", "person:fixture"]);
    server.ok(&["wait", "--pending"]);
    let newest = server.ok(&["events"])["next_since"].to_string();
    let mut response = http
        .get(format!(
            "{}/ui/api/activity?privacy=normal&kind=memory.superseded&kind=entity.changed",
            server.ui_url()
        ))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let mut raw = String::new();
    while !raw.contains("\n\n") {
        raw.push_str(std::str::from_utf8(&response.chunk().await.unwrap().unwrap()).unwrap());
    }
    let recent = raw.split("\n\n").next().unwrap();
    assert!(recent.contains("event: recent"), "{recent}");
    assert!(recent.contains(&format!("id: {newest}\n")), "{recent}");
    assert!(
        !recent.contains(old) && !recent.contains(hidden) && !recent.contains(&removed),
        "{recent}"
    );
    let payload: Value = serde_json::from_str(
        recent
            .lines()
            .find_map(|line| line.strip_prefix("data: "))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(payload["events"], json!([]));
    assert_eq!(payload["warnings"][0]["counts"], json!({"private":1}));
    assert_eq!(payload["warnings"].as_array().unwrap().len(), 1);
    for invalid in ["1.25", "2e1", "unknown"] {
        let response = http
            .get(format!(
                "{}/ui/api/activity?privacy={invalid}",
                server.ui_url()
            ))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }
}

#[tokio::test]
async fn ui_serves_the_graph_read() {
    let (home, _endpoint, http) = fixture("");
    let server = TestServer::start(home, &["--ui"], &[("MEMI_TEST_SCALE", "0.01")]);
    let software = concat!(env!("CARGO_MANIFEST_DIR"), "/docs/packages/software.toml");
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
    let mut graph = graph;
    let memories = graph.as_object_mut().unwrap().remove("memories").unwrap();
    assert_eq!(memories.as_array().unwrap().len(), 1);
    assert_eq!(memories[0]["id"], id);
    assert_eq!(graph, cli);
    assert_eq!(graph["nodes"].as_array().unwrap().len(), 3, "{graph}");
    let changed = state();
    for (operation, args) in [
        (
            "package.bind",
            json!({"package":"software","pattern":"project:*"}),
        ),
        ("entity.set", json!({"entity":"person:alex","name":"Alex"})),
        (
            "entity.alias",
            json!({"entity":"person:alex","alias":"person:al"}),
        ),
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
    // The entity reads answer as the CLI does.
    for (operation, args, cli) in [
        ("entity.list", json!({}), vec!["entity", "list"]),
        (
            "entity.show",
            json!({"entity":"person:alex"}),
            vec!["entity", "show", "person:alex"],
        ),
    ] {
        let (status, body) = post(&http, &url, operation, args).await;
        assert_eq!(status, StatusCode::OK, "{operation}: {body}");
        let mut cli = server.ok(&cli);
        cli.as_object_mut().unwrap().remove("ok");
        assert_eq!(body, cli, "{operation}");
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
async fn ui_probes_leave_usage_unchanged() {
    let (home, _endpoint, http) = fixture("");
    let server = TestServer::start(home, &["--ui"], &[("MEMI_TEST_SCALE", "0.01")]);
    let record = server.ok(&["write", "aurora inspection", "--entity", "device:aurora"]);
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
        ("overview", json!({})),
        ("entities", json!({})),
        ("entity.list", json!({})),
        ("map", json!({})),
        (
            "search",
            json!({"query":"aurora","mode":"keyword","_meta":{"no_touch":false}}),
        ),
        ("records", json!({"_meta":{"no_touch":false}})),
        ("tally", json!({})),
        ("failed", json!({})),
        ("changes", json!({"entity":"device:aurora"})),
        ("relations", json!({"entity":"device:aurora"})),
    ] {
        let (status, result) = post(&http, &url, operation, args).await;
        assert_eq!(status, StatusCode::OK, "{operation}: {result}");
        if operation == "recall" {
            assert_eq!(result["results"][0]["id"], id);
            assert!(result["results"][0]["explain"].is_object());
        }
    }
    let mut activity = http
        .get(format!("{url}/ui/api/activity"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    assert!(activity.chunk().await.unwrap().is_some());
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
async fn outdated_reference_appears_in_read_only_preview() {
    let (home, _endpoint, http) = fixture("");
    let server = TestServer::start(home, &["--ui"], &[]);
    let id = support::server::stale_okf_reference(&server, "reading");
    let (status, preview) = post(
        &http,
        &server.ui_url(),
        "context",
        json!({"scopes":["reading"]}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{preview}");
    assert!(
        preview["text"]
            .as_str()
            .unwrap()
            .contains("Quarterly sales [outdated]")
    );
    assert_eq!(preview["items"][0]["id"], id);
}

#[tokio::test]
async fn context_preview_is_the_actual_briefing() {
    let (home, _endpoint, http) = fixture("");
    let server = TestServer::start(home, &["--ui"], &[("MEMI_TEST_SCALE", "0.01")]);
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
    let server = TestServer::start(home, &["--ui", "--allow-scope", "work:*"], &[]);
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
        &["--ui", "--allow-scope", "work:*"],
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

/// Seeds the starter `commitments` package on `promises:*` with five promises to `person:alex` and one local view.
fn commitments(server: &TestServer) {
    let package = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/docs/packages/commitments.toml"
    );
    server.ok(&["package", "apply", "--in", package]);
    server.ok(&["package", "bind", "commitments", "promises:*"]);
    for (day, status) in [
        (5, "open"),
        (3, "waiting"),
        (4, "open"),
        (1, "open"),
        (2, "open"),
    ] {
        let fields = json!({"responsible":"person:me","beneficiary":"person:alex","status":status,"due":format!("2027-03-0{day}")});
        server.ok(&[
            "write",
            "--scope",
            "promises:demo",
            "--type",
            "commitment",
            "--fields",
            &fields.to_string(),
            &format!("Promise {day}"),
        ]);
    }
    let file = server.home.path().join("waiting.json");
    std::fs::write(
        &file,
        json!({"name":"waiting","description":"Promises that wait",
            "query":{"type":"commitment","where":[{"field":"status","op":"eq","value":"waiting"}]}})
        .to_string(),
    )
    .unwrap();
    server.ok(&[
        "saved",
        "add",
        file.to_str().unwrap(),
        "--scope",
        "promises:demo",
    ]);
}

#[tokio::test]
async fn ui_discovery_lists_packages_kinds_types_and_local_views() {
    let (home, _endpoint, http) = fixture("");
    let server = TestServer::start(home, &["--ui"], &[]);
    // Only core: the reference type and its kind are visible, with no views.
    let (status, core) = post(&http, &server.ui_url(), "catalog", json!({"search":""})).await;
    assert_eq!(status, StatusCode::OK, "{core}");
    assert_eq!(core["packages"][0]["name"], "core");
    assert!(core.get("views").is_none(), "{core}");
    assert_eq!(core["types"].as_array().unwrap().len(), 1, "{core}");
    assert_eq!(core["types"][0]["name"], "reference", "{core}");
    assert!(
        core["kinds"]
            .as_array()
            .unwrap()
            .iter()
            .any(|kind| kind["name"] == "reference"),
        "{core}"
    );
    commitments(&server);
    let (_, catalog) = post(&http, &server.ui_url(), "catalog", json!({"search":""})).await;
    let names = |key: &str| -> Vec<String> {
        catalog[key]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["name"].as_str().unwrap().to_owned())
            .collect()
    };
    assert!(
        names("kinds").contains(&"commitment".to_owned()),
        "{catalog}"
    );
    assert_eq!(names("types"), ["reference", "commitment"], "{catalog}");
    assert_eq!(
        names("views"),
        [
            "commitments.by-person",
            "commitments.open-promises",
            "local.waiting"
        ],
        "{catalog}"
    );
    assert_eq!(catalog["views"][2]["scope"], "promises:demo");
    assert_eq!(
        catalog["views"][0]["parameters"]["person"]["type"],
        "entity"
    );
}

#[tokio::test]
async fn compare_a_view_with_an_agent() {
    let (home, _endpoint, http) = fixture("");
    let server = TestServer::start(home, &["--ui"], &[("MEMI_TEST_SCALE", "0.01")]);
    commitments(&server);
    let control = server.ok(&["write", "control record"]);
    let control = control["memory"]["id"].as_str().unwrap();
    let usage = |id| server.ok(&["get", "--no-touch", id])["memories"][0]["usage"].clone();
    let all = server.ok(&["query", "--scope", "promises:demo", "--type", "commitment"]);
    let tracked: Vec<String> = all["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"].as_str().unwrap().to_owned())
        .collect();
    let before: Vec<Value> = tracked.iter().map(|id| usage(id)).collect();
    let request = json!({
        "scopes":["promises:demo"],"view":"commitments.by-person","parameters":{"person":"person:alex"},"limit":2,
    });
    let mut cursor: Option<String> = None;
    let mut seen = Vec::new();
    let mut pages = 0;
    loop {
        // The UI page, and an agent sending the displayed request (plus the same cursor and limit).
        let mut ui = request.clone();
        let mut args = vec![
            "query".to_owned(),
            "--scope".into(),
            "promises:demo".into(),
            "--view".into(),
            "commitments.by-person".into(),
            "--parameters".into(),
            r#"{"person":"person:alex"}"#.into(),
            "--limit".into(),
            "2".into(),
        ];
        if let Some(cursor) = &cursor {
            ui["cursor"] = json!(cursor);
            args.extend(["--cursor".into(), cursor.clone()]);
        }
        let (status, page) = post(&http, &server.ui_url(), "query", ui).await;
        assert_eq!(status, StatusCode::OK, "{page}");
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let mut agent = server.ok(&args);
        agent.as_object_mut().unwrap().remove("ok");
        assert_eq!(page, agent);
        assert_eq!(page["view"]["name"], "commitments.by-person");
        assert_eq!(page["warnings"], json!([]));
        for item in page["items"].as_array().unwrap() {
            seen.push((
                item["id"].clone(),
                item["version"].clone(),
                item["fields"]["due"].clone(),
            ));
        }
        pages += 1;
        match page["next_cursor"].as_str() {
            Some(next) => cursor = Some(next.to_owned()),
            None => break,
        }
    }
    // Five open or waiting promises over three pages, due dates ascending with the waiting one in place.
    assert_eq!(pages, 3);
    let dues: Vec<&Value> = seen.iter().map(|item| &item.2).collect();
    assert_eq!(
        dues,
        [
            "2027-03-01",
            "2027-03-02",
            "2027-03-03",
            "2027-03-04",
            "2027-03-05"
        ]
    );
    server.ok(&["get", control]);
    tokio::time::timeout(Duration::from_secs(5), async {
        while usage(control)["access_count"] == 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    let after: Vec<Value> = tracked.iter().map(|id| usage(id)).collect();
    assert_eq!(after, before);
}

#[tokio::test]
async fn web_query_does_not_discover_ineligible_views() {
    let (home, _endpoint, http) = fixture("");
    let server = TestServer::start(home, &["--ui"], &[]);
    commitments(&server);
    let url = server.ui_url();
    server.ok(&[
        "maintenance",
        "describe-scope",
        "promises:demo",
        "--privacy",
        "confidential",
    ]);
    for (name, missing) in [
        ("commitments.by-person", "commitments.missing"),
        ("local.waiting", "local.missing"),
    ] {
        let (status, hidden) = post(
            &http,
            &url,
            "query",
            json!({"scopes":["absent*"],"view":name}),
        )
        .await;
        let (absent_status, absent) = post(
            &http,
            &url,
            "query",
            json!({"scopes":["absent*"],"view":missing}),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{hidden}");
        assert_eq!(status, absent_status, "{absent}");
        assert_eq!(
            hidden["error"].to_string().replace(name, missing),
            absent["error"].to_string()
        );
        let (status, pinned) = post(
            &http,
            &url,
            "query",
            json!({"scopes":["promises:demo"],"view":name,"pin":true}),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{pinned}");
        let mut exact = json!({"scopes":["promises:demo"],"view":name});
        if name.starts_with("commitments.") {
            exact["parameters"] = json!({"person":"person:alex"});
        }
        let (status, visible) = post(&http, &url, "query", exact).await;
        assert_eq!(status, StatusCode::OK, "{visible}");
        assert_eq!(visible["view"]["name"], name);
    }
}

#[tokio::test]
async fn a_view_changes_between_pages() {
    let (home, _endpoint, http) = fixture("");
    let server = TestServer::start(home, &["--ui"], &[]);
    commitments(&server);
    let url = server.ui_url();
    let by_person = json!({
        "scopes":["promises:demo"],"view":"commitments.by-person","parameters":{"person":"person:alex"},"limit":2,
    });
    let (_, first) = post(&http, &url, "query", by_person.clone()).await;
    let cursor = first["next_cursor"].as_str().unwrap().to_owned();
    let local = json!({"scopes":["promises:demo"],"view":"local.waiting","limit":1});
    let (status, waiting) = post(&http, &url, "query", local.clone()).await;
    assert_eq!(status, StatusCode::OK, "{waiting}");
    assert_eq!(waiting["items"].as_array().unwrap().len(), 1);
    // A new definition revision: the old cursor is refused, never answered with another list.
    let mut definition: Value = memi::package_file::load(std::path::Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/docs/packages/commitments.toml"
    )))
    .unwrap();
    definition["views"]["by-person"]["description"] = json!("Open promises, revised");
    let revised = server.home.path().join("revised.json");
    std::fs::write(&revised, definition.to_string()).unwrap();
    server.ok(&["package", "apply", "--in", revised.to_str().unwrap()]);
    let mut next = by_person.clone();
    next["cursor"] = json!(cursor);
    let (status, stale) = post(&http, &url, "query", next).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{stale}");
    assert_eq!(stale["error"]["code"], "invalid_argument");
    assert!(
        stale["error"]["message"]
            .as_str()
            .unwrap()
            .contains("cursor")
    );
    assert!(stale.get("items").is_none());
    // A fresh query without the cursor works and reports the new revision.
    let (status, fresh) = post(&http, &url, "query", by_person).await;
    assert_eq!(status, StatusCode::OK, "{fresh}");
    assert!(fresh["view"]["version"].as_i64() > first["view"]["version"].as_i64());
    // A local view that disappears is not found, not an unfiltered page.
    server.ok(&[
        "saved",
        "remove",
        "--scope",
        "promises:demo",
        "local.waiting",
        "--expected-version",
        "1",
    ]);
    let (status, gone) = post(&http, &url, "query", local).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{gone}");
    assert_eq!(gone["error"]["code"], "not_found");
    assert!(gone.get("items").is_none());
    // A rejected parameter names itself.
    let (status, rejected) = post(
        &http,
        &url,
        "query",
        json!({"scopes":["promises:demo"],"view":"commitments.by-person","parameters":{"person":"not an entity"}}),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{rejected}");
}

#[cfg(feature = "lua")]
#[tokio::test]
async fn a_saved_program_is_passive_ui_data() {
    let (home, _endpoint, http) = fixture("[lua]\nenabled = true\n");
    let server = TestServer::start(home, &["--ui"], &[]);
    let seed = server.ok(&["write", "--scope", "home", "A regular note"]);
    let id = seed["memory"]["id"].as_str().unwrap();
    let usage = || server.ok(&["get", "--no-touch", id])["memories"][0]["usage"].clone();
    let before = usage();
    let source = format!(
        "return {{type='view',name='answer',description='Compute the answer',run=function() return {{data={{false, 0, memi.get('{id}').expires_at}}, markup='<b>plain text</b>'}} end}}"
    );
    let path = server.home.path().join("view.lua");
    std::fs::write(&path, &source).unwrap();
    server.ok(&["saved", "add", path.to_str().unwrap(), "--scope", "home"]);
    let operation = "return {type='operation',name='change',description='Change records',run=function() return memi.write({text='must not run'}) end}";
    std::fs::write(&path, operation).unwrap();
    server.ok(&["saved", "add", path.to_str().unwrap(), "--scope", "home"]);
    let url = server.ui_url();
    let enabled = cfg!(feature = "lua");
    for (field, name, key, body) in [
        ("view", "local.answer", "views", source.as_str()),
        ("operation", "local.change", "operations", operation),
    ] {
        let (status, detail) =
            post(&http, &url, "catalog", json!({"scope":"home",(field):name})).await;
        assert_eq!(status, StatusCode::OK, "{detail}");
        assert_eq!(detail[key][0]["lua"], body);
        assert_eq!(detail[key][0]["available"], enabled);
    }
    let request = json!({"scopes":["home"],"view":"local.answer"});
    let (status, result) = post(&http, &url, "query", request).await;
    if enabled {
        assert_eq!(status, StatusCode::OK, "{result}");
        let mut agent = server.ok(&["query", "--scope", "home", "--view", "local.answer"]);
        agent.as_object_mut().unwrap().remove("ok");
        assert_eq!(result, agent);
        assert_eq!(
            result["value"],
            json!({"data":[false,0,null],"markup":"<b>plain text</b>"})
        );
        assert!(result.get("items").is_none());
        assert!(result.get("next_cursor").is_none());
    } else {
        assert_eq!(result["error"]["code"], "lua_unavailable");
    }
    let (status, _) = post(
        &http,
        &url,
        "write",
        json!({"scope":"home","operation":"local.change"}),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = post(
        &http,
        &url,
        "query",
        json!({"scopes":["home"],"view":"local.change"}),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(
        server.ok(&["query", "--scope", "home"])["items"][0]["id"],
        id
    );
    assert_eq!(usage(), before);
}
