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
    let probe = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = probe.local_addr().unwrap().port().to_string();
    let server = TestServer::start(home, &[], &[("MEMI_UI_PORT", &port)]);
    assert_eq!(
        server.ok(&["server", "status"])["ui"],
        json!({"enabled":false,"url":null})
    );
    assert_eq!(
        server.ok(&["config", "show"])["server"]["ui_port"],
        json!({"value":port.parse::<u16>().unwrap(),"source":"env"})
    );
}

#[tokio::test]
async fn ui_binds_to_loopback_by_default() {
    let (home, _endpoint) = fixture("");
    let disabled = TestServer::start(home.clone(), &[], &[]);
    let settings = disabled.ok(&["config", "show"]);
    assert_eq!(
        settings["server"]["ui_port"],
        json!({"value":3041,"source":"default"})
    );
    drop(disabled);
    let server = TestServer::start(home, &["--ui", "--ui-port", "0"], &[]);
    let status = server.ok(&["server", "status"]);
    assert_eq!(address(&status).host_str(), Some("127.0.0.1"));
    reachable(&status).await;
}

#[test]
fn ui_host_and_port_follow_precedence() {
    let (home, _endpoint) = fixture("[server]\nui = true\nui_host = '0.0.0.0'\nui_port = 0");
    let env = [("MEMI_UI_HOST", "127.0.0.1"), ("MEMI_UI_PORT", "0")];
    for (args, env, host, source) in [
        (&[][..], &[][..], "0.0.0.0", "file"),
        (&[][..], &env[..], "127.0.0.1", "env"),
        (
            &["--ui-host", "0.0.0.0", "--ui-port", "0"][..],
            &env[..],
            "0.0.0.0",
            "flag",
        ),
    ] {
        let server = TestServer::start(home.clone(), args, env);
        assert_eq!(
            address(&server.ok(&["server", "status"])).host_str(),
            Some(host)
        );
        let settings = server.ok(&["config", "show"]);
        assert_eq!(
            settings["server"]["ui_host"],
            json!({"value":host,"source":source})
        );
        assert_eq!(
            settings["server"]["ui_port"],
            json!({"value":0,"source":source})
        );
    }
}

#[tokio::test]
async fn start_and_restart_keep_the_web_ui_available() {
    let (home, _endpoint) = fixture("");
    let start = ok(&home.run(&[
        "server",
        "start",
        "--ui",
        "--ui-host",
        "127.0.0.1",
        "--ui-port",
        "0",
    ]));
    reachable(&start["status"]).await;
    let restart = ok(&home.run(&["server", "restart"]));
    reachable(&restart["status"]).await;
    assert_ne!(start["status"]["pid"], restart["status"]["pid"]);
    assert_eq!(
        restart["status"]["config"]["ui_host"],
        json!({"value":"127.0.0.1","source":"flag"})
    );
    assert_eq!(
        restart["status"]["config"]["ui_port"],
        json!({"value":0,"source":"flag"})
    );
}

#[tokio::test]
async fn restart_can_enable_or_move_the_ui() {
    let (home, _endpoint) = fixture("");
    let server = TestServer::start(home, &[], &[]);
    assert_eq!(server.ok(&["server", "status"])["ui"]["enabled"], false);
    let restart = server.ok(&["server", "restart", "--ui", "--ui-port", "0"]);
    assert_ne!(restart["status"]["pid"], server.pid());
    reachable(&restart["status"]).await;
}

#[test]
fn ui_bind_failure_prevents_readiness() {
    let (home, _endpoint) = fixture("");
    let probe = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = probe.local_addr().unwrap();
    fault(
        &home.run(&[
            "server",
            "start",
            "--ui",
            "--ui-port",
            &addr.port().to_string(),
        ]),
        1,
        "invalid_config",
    );
    assert!(!home.socket().exists());
    let log = fs::read_to_string(home.path().join("state/server.log")).unwrap();
    assert!(
        log.contains(&format!("cannot bind UI listener at {addr}")),
        "{log}"
    );
}

#[tokio::test]
async fn status_reports_the_live_ui_url() {
    let (home, _endpoint) = fixture("");
    let server = TestServer::start(home.clone(), &["--ui", "--ui-port", "0"], &[]);
    reachable(&server.ok(&["server", "status"])).await;
    drop(server);
    let server = TestServer::start(home, &[], &[]);
    assert_eq!(
        server.ok(&["server", "status"])["ui"],
        json!({"enabled":false,"url":null})
    );
}

#[tokio::test]
async fn stopping_the_server_closes_the_ui() {
    #[path = "support/sse.rs"]
    mod sse;
    let (home, _endpoint) = fixture("");
    let mut server = TestServer::start(home, &["--ui", "--ui-port", "0"], &[]);
    let url = server.ui_url();
    let mut stream = sse::TestSse::connect(&url, None).await;
    assert_eq!(stream.recv().await.unwrap().name, "ready");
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
fn server_ui_settings_are_shown() {
    let (home, _endpoint) = fixture("");
    ok(&home.run(&["server", "start", "--ui", "--ui-port", "0"]));
    let config = ok(&home.run(&["config", "show"]));
    assert_eq!(
        config["server"]["ui"],
        json!({"value":true,"source":"flag"})
    );
    assert_eq!(
        config["server"]["ui_host"],
        json!({"value":"127.0.0.1","source":"default"})
    );
    assert_eq!(
        config["server"]["ui_port"],
        json!({"value":0,"source":"flag"})
    );
}
