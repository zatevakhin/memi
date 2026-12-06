#[path = "support/fake_embedder.rs"]
mod fake_embedder;
mod support;

use fake_embedder::FakeEmbedder;
use support::server::{TestHome, TestServer};

#[cfg(feature = "ui")]
#[tokio::test]
async fn embedded_assets_need_no_runtime_frontend() {
    let home = TestHome::new();
    let endpoint = FakeEmbedder::start();
    home.embedding_config(&endpoint.url, "");
    // TestHome sets cwd to the empty temporary home and clears the child's PATH.
    let server = TestServer::start(home, &["--ui", "--ui-port", "0"], &[("PATH", "")]);
    let status = server.ok(&["server", "status"]);
    let url = status["ui"]["url"].as_str().unwrap();
    let http = reqwest::Client::builder()
        .no_proxy()
        .timeout(std::time::Duration::from_secs(3))
        .build()
        .unwrap();
    let page = http
        .get(url)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    assert!(
        page.headers()["content-type"]
            .to_str()
            .unwrap()
            .starts_with("text/html")
    );
    let html = page.text().await.unwrap();
    assert!(html.contains("<title>memi</title>"));
    let asset = html
        .split_once("href=\"/assets/")
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0;
    let css = http
        .get(format!("{url}/assets/{asset}"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    assert!(
        css.headers()["content-type"]
            .to_str()
            .unwrap()
            .starts_with("text/css")
    );
    assert!(css.text().await.unwrap().contains("color-scheme"));
}

#[cfg(not(feature = "ui"))]
#[test]
fn featureless_build_rejects_ui_enablement() {
    use support::server::fault;
    let home = TestHome::new();
    let endpoint = FakeEmbedder::start();
    home.embedding_config(&endpoint.url, "");
    let server = TestServer::start(home.clone(), &[], &[]);
    assert_eq!(server.ok(&["server", "status"])["ui"]["enabled"], false);
    server.ok(&["stats"]);
    drop(server);
    let error = fault(
        &home.run(&["serve", "--ui", "--ui-port", "0"]),
        1,
        "invalid_config",
    );
    assert!(error["message"].as_str().unwrap().contains("feature `ui`"));
    home.embedding_config(&endpoint.url, "[server]\nui = true\nui_port = 0");
    let error = fault(&home.run(&["server", "start"]), 1, "invalid_config");
    assert!(
        error["details"]["last_lines"]
            .to_string()
            .contains("feature `ui`")
    );
    assert!(!home.socket().exists());
}
