#![cfg(feature = "ui")]

#[path = "support/fake_embedder.rs"]
mod fake_embedder;
mod support;

use std::{fs, net::TcpListener, time::Duration};

use fake_embedder::FakeEmbedder;
use serde_json::{Value, json};
use support::server::{TestHome, TestServer, fault, ok};

fn fixture(extra: &str) -> (TestHome, FakeEmbedder) {
    let home = TestHome::new();
    let endpoint = FakeEmbedder::start();
    home.embedding_config(&endpoint.url, extra);
    (home, endpoint)
}

fn address(status: &Value) -> reqwest::Url {
    assert_eq!(status["ui"]["enabled"], true);
    let url = reqwest::Url::parse(status["ui"]["url"].as_str().unwrap()).unwrap();
    assert_eq!(url.scheme(), "http");
    assert_ne!(url.port(), Some(0));
    url
}

async fn reachable(status: &Value) {
    let response = reqwest::Client::builder()
        .tls_certs_only([]) // Plain HTTP; the Nix build sandbox has no CA certificates.
        .no_proxy()
        .timeout(Duration::from_secs(2))
        .build()
        .unwrap()
        .get(address(status))
        .send()
        .await
        .unwrap();
    assert!(response.status().is_success());
}

#[test]
fn ui_is_off_by_default() {
    let (home, _endpoint) = fixture("");
    let server = TestServer::start(home, &[], &[]);
    let status = server.ok(&["server", "status"]);
    assert_eq!(status["ui"], json!({"enabled":false,"url":null}));
    assert_eq!(status["http"]["ui"], false);
    assert_eq!(
        server.ok(&["config", "show"])["server"]["ui"],
        json!({"value":false,"source":"default"})
    );
}

#[tokio::test]
async fn ui_shares_the_http_listener_on_loopback() {
    let (home, _endpoint) = fixture("");
    let server = TestServer::start(home, &["--ui"], &[]);
    let status = server.ok(&["server", "status"]);
    assert_eq!(address(&status).host_str(), Some("127.0.0.1"));
    assert_eq!(
        status["ui"]["url"],
        format!("http://{}", status["http"]["address"].as_str().unwrap())
    );
    reachable(&status).await;
}

#[tokio::test]
async fn start_and_restart_keep_the_web_ui_available() {
    let (home, _endpoint) = fixture("");
    let start = ok(&home.run(&["server", "start", "--ui", "--http-host", "127.0.0.1"]));
    reachable(&start["status"]).await;
    let restart = ok(&home.run(&["server", "restart"]));
    reachable(&restart["status"]).await;
    assert_ne!(start["status"]["pid"], restart["status"]["pid"]);
    assert_eq!(
        restart["status"]["config"]["http_host"],
        json!({"value":"127.0.0.1","source":"flag"})
    );
    assert_eq!(
        restart["status"]["config"]["ui"],
        json!({"value":true,"source":"flag"})
    );
}

#[tokio::test]
async fn restart_can_enable_the_ui() {
    let (home, _endpoint) = fixture("");
    let server = TestServer::start(home, &[], &[]);
    assert_eq!(server.ok(&["server", "status"])["ui"]["enabled"], false);
    let restart = server.ok(&["server", "restart", "--ui"]);
    assert_ne!(restart["status"]["pid"], server.pid());
    reachable(&restart["status"]).await;
}

#[test]
fn bind_failure_prevents_readiness() {
    let (home, _endpoint) = fixture("");
    let probe = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = probe.local_addr().unwrap();
    fault(
        &home.run(&[
            "server",
            "start",
            "--ui",
            "--http-port",
            &addr.port().to_string(),
        ]),
        1,
        "invalid_config",
    );
    assert!(!home.socket().exists());
    let log = fs::read_to_string(home.path().join("state/server.log")).unwrap();
    assert!(
        log.contains(&format!("cannot bind the HTTP listener at {addr}"))
            && log.contains("http_port"),
        "{log}"
    );
}

#[tokio::test]
async fn stopping_the_server_closes_the_ui() {
    #[path = "support/sse.rs"]
    mod sse;
    let (home, _endpoint) = fixture("");
    let mut server = TestServer::start(home, &["--ui"], &[]);
    let url = server.ui_url();
    let mut stream = sse::TestSse::open(&format!("{url}/ui/api/activity"), None).await;
    assert_eq!(stream.recv().await.unwrap().name, "recent");
    let stopped = tokio::task::spawn_blocking(move || server.stop());
    let done = stream.recv().await.unwrap();
    assert_eq!(done.name, "done");
    assert_eq!(done.data["reason"], "server_stopping");
    assert!(stream.recv().await.is_none());
    assert!(stopped.await.unwrap().success());
    let address = reqwest::Url::parse(&url).unwrap();
    let address = std::net::SocketAddr::new(
        address.host_str().unwrap().parse().unwrap(),
        address.port().unwrap(),
    );
    let error = std::net::TcpStream::connect_timeout(&address, Duration::from_secs(2)).unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::ConnectionRefused);
}

#[test]
fn ui_hosts_reject_invalid_settings() {
    for host in [
        "https://memi.example.org",
        "memi.example.org:80",
        "memi.example.org/path",
        "memi host",
        "*.example.org",
        "",
    ] {
        let (home, _endpoint) = fixture(&format!("[server]\nui_hosts = [{host:?}]\n"));
        let error = fault(&home.run(&["config", "show"]), 1, "invalid_config");
        assert!(
            error["message"]
                .as_str()
                .unwrap()
                .contains("server.ui_hosts"),
            "{error}"
        );
    }
}

#[test]
fn server_ui_settings_are_shown() {
    let (home, _endpoint) = fixture("");
    ok(&home.run(&["server", "start", "--ui"]));
    let config = ok(&home.run(&["config", "show"]));
    assert_eq!(
        config["server"]["ui"],
        json!({"value":true,"source":"flag"})
    );
    assert_eq!(
        config["server"]["http_host"],
        json!({"value":"127.0.0.1","source":"default"})
    );
    assert_eq!(
        config["server"]["http_port"],
        json!({"value":0,"source":"env"})
    );
}
