#[path = "support/fake_embedder.rs"]
mod fake_embedder;
mod support;

use fake_embedder::FakeEmbedder;
use support::server::{TestHome, TestServer};

/// The stylesheet of every page, below `/assets/`. SvelteKit names it after the layout's number.
#[cfg(feature = "ui")]
fn stylesheet(html: &str) -> &str {
    html.split("href=\"/assets/")
        .filter_map(|rest| Some(rest.split_once('"')?.0))
        .find(|asset| asset.contains("/0.") && asset.ends_with(".css"))
        .unwrap()
}

#[cfg(feature = "ui")]
#[tokio::test]
async fn embedded_assets_need_no_runtime_frontend() {
    let home = TestHome::new();
    let endpoint = FakeEmbedder::start();
    home.embedding_config(&endpoint.url, "");
    // TestHome sets cwd to the empty temporary home and clears the child's PATH.
    let server = TestServer::start(home, &["--ui"], &[("PATH", "")]);
    let status = server.ok(&["server", "status"]);
    let url = status["ui"]["url"].as_str().unwrap();
    let http = reqwest::Client::builder()
        .tls_certs_only([]) // Plain HTTP; the Nix build sandbox has no CA certificates.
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
    let asset = stylesheet(&html);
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
    let error = fault(&home.run(&["serve", "--ui"]), 1, "invalid_config");
    assert!(error["message"].as_str().unwrap().contains("feature `ui`"));
    home.embedding_config(&endpoint.url, "[server]\nui = true");
    let error = fault(&home.run(&["server", "start"]), 1, "invalid_config");
    assert!(
        error["details"]["last_lines"]
            .to_string()
            .contains("feature `ui`")
    );
    assert!(!home.socket().exists());
}

#[cfg(feature = "ui")]
#[tokio::test]
async fn assets_are_served_compressed() {
    use std::io::Read;

    let home = TestHome::new();
    let endpoint = FakeEmbedder::start();
    home.embedding_config(&endpoint.url, "");
    let server = TestServer::start(home, &["--ui"], &[]);
    let url = server.ui_url();
    // No automatic decompression: the test sets and inspects `Accept-Encoding` itself.
    let http = reqwest::Client::builder()
        .tls_certs_only([]) // Plain HTTP; the Nix build sandbox has no CA certificates.
        .no_proxy()
        .timeout(std::time::Duration::from_secs(3))
        .build()
        .unwrap();
    let html = http.get(&url).send().await.unwrap().text().await.unwrap();
    let asset = stylesheet(&html);
    let asset_url = format!("{url}/assets/{asset}");
    let fetch = |encoding: Option<&'static str>, etag: Option<String>| {
        let mut request = http.get(&asset_url);
        if let Some(encoding) = encoding {
            request = request.header("accept-encoding", encoding);
        }
        if let Some(etag) = etag {
            request = request.header("if-none-match", etag);
        }
        request.send()
    };

    let packed = fetch(Some("br, gzip;q=0.8"), None).await.unwrap();
    assert_eq!(packed.status(), 200);
    assert_eq!(packed.headers()["content-encoding"], "gzip");
    assert_eq!(packed.headers()["vary"], "accept-encoding");
    assert_eq!(packed.headers()["cache-control"], "no-cache");
    assert!(
        packed.headers()["content-type"]
            .to_str()
            .unwrap()
            .starts_with("text/css")
    );
    let gzip_etag = packed.headers()["etag"].to_str().unwrap().to_owned();
    let packed = packed.bytes().await.unwrap();
    let mut unpacked = Vec::new();
    flate2::read::GzDecoder::new(&packed[..])
        .read_to_end(&mut unpacked)
        .unwrap();

    for refusal in [None, Some("identity"), Some("gzip;q=0"), Some("*;q=0")] {
        let plain = fetch(refusal, None).await.unwrap();
        assert_eq!(plain.status(), 200, "{refusal:?}");
        assert!(plain.headers().get("content-encoding").is_none());
        assert_eq!(plain.headers()["vary"], "accept-encoding");
        let identity_etag = plain.headers()["etag"].to_str().unwrap().to_owned();
        assert_ne!(identity_etag, gzip_etag);
        assert_eq!(plain.bytes().await.unwrap().as_ref(), &unpacked[..]);
    }
    let wildcard = fetch(Some("*"), None).await.unwrap();
    assert_eq!(wildcard.headers()["content-encoding"], "gzip");

    let unchanged = fetch(Some("gzip"), Some(gzip_etag.clone())).await.unwrap();
    assert_eq!(unchanged.status(), 304);
    assert!(unchanged.bytes().await.unwrap().is_empty());
    // A tag for the other encoding does not match.
    let other = fetch(None, Some(gzip_etag)).await.unwrap();
    assert_eq!(other.status(), 200);
    // The stored variant is not addressable.
    let stored = http.get(format!("{asset_url}.gz")).send().await.unwrap();
    assert_eq!(stored.status(), 404);
}
