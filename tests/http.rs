//! The one HTTP listener: `/mcp`, `/api` and the web UI on one port, each with its own switch
//! and token.

mod support;

use std::{process::Output, time::Duration};

use serde_json::{Value, json};
use support::server::{TestHome, TestServer, fault, ok};

fn http() -> reqwest::Client {
    reqwest::Client::builder()
        .tls_certs_only([]) // Plain HTTP; the Nix build sandbox has no CA certificates.
        .no_proxy()
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap()
}

fn base_url(server: &TestServer) -> String {
    let status = server.ok(&["server", "status"]);
    format!("http://{}", status["http"]["address"].as_str().unwrap())
}

/// The status of one request; `/api` without an upgrade answers 426, a missing path 404.
async fn status(method: reqwest::Method, url: &str, token: Option<&str>) -> u16 {
    let mut request = http().request(method, url);
    if let Some(token) = token {
        request = request.bearer_auth(token);
    }
    request.send().await.unwrap().status().as_u16()
}

async fn mcp_status(base: &str, token: Option<&str>) -> u16 {
    status(reqwest::Method::POST, &format!("{base}/mcp"), token).await
}

async fn api_status(base: &str, token: Option<&str>) -> u16 {
    status(reqwest::Method::GET, &format!("{base}/api"), token).await
}

/// A CLI command on a client home with its own (absent) socket, against `url`.
fn remote(client: &TestHome, url: &str, token: Option<&str>, args: &[&str]) -> Output {
    let mut all = vec!["--url", url];
    if let Some(token) = token {
        all.extend(["--token", token]);
    }
    all.extend(args);
    client.run(&all)
}

fn lines(output: &Output) -> Vec<Value> {
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

/// Write and recall, then one streaming command (an export).
fn round_trip(client: &TestHome, url: &str, token: Option<&str>) {
    let written = ok(&remote(
        client,
        url,
        token,
        &["write", "over the http upgrade"],
    ));
    let id = written["memory"]["id"].as_str().unwrap().to_owned();
    let recalled = ok(&remote(
        client,
        url,
        token,
        &["recall", "upgrade", "--mode", "keyword"],
    ));
    assert_eq!(recalled["results"][0]["id"], id);
    let export = remote(client, url, token, &["export"]);
    assert!(export.status.success(), "{export:?}");
    let exported = lines(&export);
    assert!(exported.iter().any(|line| line["id"] == id), "{exported:?}");
    let excluded_scope = "workbench";
    let excluded_text = "excluded from selection";
    ok(&remote(
        client,
        url,
        token,
        &["write", excluded_text, "--scope", excluded_scope],
    ));
    ok(&remote(
        client,
        url,
        token,
        &[
            "maintenance",
            "describe-scope",
            excluded_scope,
            "--privacy",
            "private",
        ],
    ));
    let selected = remote(client, url, token, &["export", "--privacy", "normal"]);
    assert!(selected.status.success(), "{selected:?}");
    let records = lines(&selected);
    assert_eq!(records[0]["partial"], true);
    assert_eq!(records[0]["included"], serde_json::json!({"normal":1}));
    assert_eq!(records[0]["omitted"], serde_json::json!({"private":1}));
    assert!(records.iter().any(|line| line["id"] == id));
    assert!(
        !records.iter().any(|line| line["scope"] == excluded_scope
            || line["name"] == excluded_scope
            || line["text"] == excluded_text),
        "selective export leaked excluded scope or text: {records:?}"
    );
}

#[cfg(feature = "ui")]
#[tokio::test]
async fn one_listener_serves_mcp_api_and_ui() {
    let server = TestServer::start(TestHome::new(), &["--ui"], &[]);
    let status_json = server.ok(&["server", "status"]);
    let base = base_url(&server);
    assert_eq!(status_json["http"]["mcp"], true);
    assert_eq!(status_json["http"]["api"], true);
    assert_eq!(status_json["http"]["ui"], true);
    assert_eq!(status_json["mcp"]["url"], format!("{base}/mcp"));
    assert_eq!(status_json["api"]["url"], format!("{base}/api"));
    assert_eq!(status_json["ui"]["url"], base);
    let page = http().get(format!("{base}/")).send().await.unwrap();
    assert_eq!(page.status(), 200);
    assert!(page.text().await.unwrap().contains("<html"));
    let stats = http()
        .post(format!("{base}/ui/api/stats"))
        .json(&json!({}))
        .send()
        .await
        .unwrap();
    assert_eq!(stats.status(), 200);
    // The UI's JSON routes moved under /ui/api: /api/<operation> is not the UI.
    assert_eq!(
        status(reqwest::Method::POST, &format!("{base}/api/stats"), None).await,
        404
    );
    assert_eq!(api_status(&base, None).await, 426);
    assert!(![401, 404].contains(&mcp_status(&base, None).await));
    round_trip(&TestHome::new().with_socket("missing.sock"), &base, None);
}

#[tokio::test]
async fn each_switch_off_is_404_on_its_path() {
    let server = TestServer::start(TestHome::new(), &["--mcp=false"], &[]);
    let base = base_url(&server);
    assert_eq!(mcp_status(&base, None).await, 404);
    assert_eq!(
        status(reqwest::Method::POST, &format!("{base}/mcp/admin"), None).await,
        404
    );
    assert_eq!(api_status(&base, None).await, 426);
    // The UI is off by default.
    assert_eq!(
        status(reqwest::Method::GET, &format!("{base}/"), None).await,
        404
    );
    assert_eq!(
        status(reqwest::Method::POST, &format!("{base}/ui/api/stats"), None).await,
        404
    );
    drop(server);
    let server = TestServer::start(TestHome::new(), &[], &[("MEMI_API", "false")]);
    let base = base_url(&server);
    assert_eq!(api_status(&base, None).await, 404);
    assert!(![401, 404].contains(&mcp_status(&base, None).await));
    let output = remote(&TestHome::new(), &base, None, &["stats"]);
    let error = fault(&output, 2, "daemon_unavailable");
    assert!(
        error["message"].as_str().unwrap().contains("API enabled"),
        "{error}"
    );
}

#[test]
fn http_off_binds_no_port_and_keeps_the_sockets() {
    let server = TestServer::start(TestHome::new(), &[], &[("MEMI_HTTP", "0")]);
    let status = server.ok(&["server", "status"]);
    assert_eq!(status["http"]["enabled"], false);
    assert!(status["http"]["address"].is_null());
    assert!(status["mcp"]["url"].is_null());
    assert_eq!(status["mcp"]["enabled"], true);
    assert!(status["mcp"]["socket"].is_string());
    server.ok(&["write", "socket only"]);
}

#[tokio::test]
async fn each_token_guards_only_its_own_path() {
    let server = TestServer::start(
        TestHome::new(),
        &[],
        &[
            ("MEMI_MCP_TOKEN", "mcp-secret"),
            ("MEMI_API_TOKEN", "api-secret"),
        ],
    );
    let base = base_url(&server);
    let status_json = server.ok(&["server", "status"]);
    assert_eq!(status_json["http"]["mcp_token"], true);
    assert_eq!(status_json["http"]["api_token"], true);
    assert!(!status_json.to_string().contains("secret\""));
    for token in [None, Some("api-secret"), Some("wrong")] {
        assert_eq!(mcp_status(&base, token).await, 401, "{token:?}");
    }
    assert_ne!(mcp_status(&base, Some("mcp-secret")).await, 401);
    for token in [None, Some("mcp-secret"), Some("wrong")] {
        assert_eq!(api_status(&base, token).await, 401, "{token:?}");
    }
    // The token is checked before the upgrade; with it, a plain GET asks for the upgrade.
    assert_eq!(api_status(&base, Some("api-secret")).await, 426);
    let client = TestHome::new().with_socket("missing.sock");
    round_trip(&client, &base, Some("api-secret"));
    for token in [None, Some("mcp-secret"), Some("wrong")] {
        let output = remote(&client, &base, token, &["stats"]);
        let error = fault(&output, 3, "unauthorized");
        assert_eq!(error["message"], "missing or invalid API token");
        assert!(!String::from_utf8_lossy(&output.stderr).contains("secret"));
    }
    // The Unix socket needs no token.
    server.ok(&["stats"]);
}

#[tokio::test]
async fn api_refuses_browser_origins() {
    let server = TestServer::new();
    let base = base_url(&server);
    let refused = http()
        .get(format!("{base}/api"))
        .header("Origin", "https://evil.example")
        .header("Connection", "upgrade")
        .header("Upgrade", "memi-control")
        .send()
        .await
        .unwrap();
    assert_eq!(refused.status(), 403);
    let local = http()
        .get(format!("{base}/api"))
        .header("Origin", "http://localhost:5173")
        .send()
        .await
        .unwrap();
    assert_eq!(local.status(), 426);
}

#[cfg(feature = "lua")]
#[test]
fn lua_over_api_respects_read_only_servers() {
    let home = TestHome::new();
    std::fs::write(home.path().join("config.toml"), "[lua]\nenabled = true\n").unwrap();
    let server = TestServer::start(home, &["--read-only"], &[]);
    let client = TestHome::new().with_socket("missing.sock");
    std::fs::write(client.path().join("test.lua"), "return false").unwrap();
    let base = base_url(&server);
    let args = ["lua", "eval", "--scope", "demo", "--in", "test.lua"];
    assert_eq!(
        ok(&remote(&client, &base, None, &args)),
        json!({"ok":true,"value":false})
    );
    for flag in ["--dry-run", "--write"] {
        let args = [&args[..], &[flag]].concat();
        fault(&remote(&client, &base, None, &args), 3, "read_only");
    }
    fault(
        &remote(
            &client,
            &base,
            None,
            &[
                "write",
                "--scope",
                "demo",
                "--operation",
                "local.adjust",
                "--dry-run",
            ],
        ),
        3,
        "read_only",
    );
}

#[path = "support/fake_embedder.rs"]
mod fake_embedder;

/// What a container sets: a wildcard host, tokens and an embedding endpoint, no config file.
#[tokio::test]
async fn container_environment_takes_effect() {
    let fake = fake_embedder::FakeEmbedder::start();
    let home = TestHome::new();
    let env = [
        ("MEMI_HTTP_HOST", "0.0.0.0"),
        ("MEMI_MCP_TOKEN", "mcp-secret"),
        ("MEMI_API_TOKEN", "api-secret"),
        ("MEMI_EMBEDDING_PRESET", "embeddinggemma-2"),
        ("MEMI_EMBEDDING_URL", fake.url.as_str()),
    ];
    let server = TestServer::start(home.clone(), &[], &env);
    let status = server.ok(&["server", "status"]);
    let address = status["http"]["address"].as_str().unwrap();
    assert!(address.starts_with("0.0.0.0:"), "{address}");
    assert_eq!(status["http"]["mcp_token"], true);
    assert_eq!(status["http"]["api_token"], true);
    let base = format!("http://{}", address.replacen("0.0.0.0", "127.0.0.1", 1));
    assert_eq!(api_status(&base, None).await, 401);
    let written = ok(&remote(
        &TestHome::new(),
        &base,
        Some("api-secret"),
        &["write", "embedded from env"],
    ));
    server.wait_embedding(written["memory"]["id"].as_str().unwrap(), "embedded");
    drop(server);
    // The environment wins over the file.
    home.embedding_config("http://127.0.0.1:9/unused", "");
    let server = TestServer::start(home, &[], &env);
    let embedding = server.ok(&["config", "show"])["server"]["embedding"].clone();
    assert_eq!(embedding["url"]["source"], "env");
    let id = server.ok(&["write", "env url wins"])["memory"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    server.wait_embedding(&id, "embedded");
}
