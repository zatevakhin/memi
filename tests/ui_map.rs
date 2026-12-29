#![cfg(feature = "ui")]

#[path = "support/fake_embedder.rs"]
mod fake_embedder;
mod support;

use std::time::{Duration, Instant};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use fake_embedder::FakeEmbedder;
use serde_json::{Value, json};
use support::server::{TestHome, TestServer};

const CHUNK_CHARS: usize = 32;
const X: [f32; 3] = [1.0, 0.0, 0.0];
const Y: [f32; 3] = [0.0, 1.0, 0.0];
const Z: [f32; 3] = [0.0, 0.0, 1.0];
const MINUS_X: [f32; 3] = [-1.0, 0.0, 0.0];

fn fixture() -> (TestHome, FakeEmbedder) {
    let home = TestHome::new();
    let endpoint = FakeEmbedder::start();
    endpoint.configure(|behavior| behavior.dimensions = Some(3));
    home.embedding_config(&endpoint.url, &format!("dims = 3\nchunk_chars = {CHUNK_CHARS}\ndocument_template = '{{text}}'\nquery_template = 'map-query: {{text}}'\n[retrieval]\nsemantic_budget_ms = 80"));
    (home, endpoint)
}

fn set_vector(endpoint: &FakeEmbedder, text: &str, vector: [f32; 3]) {
    endpoint.configure(|behavior| {
        behavior.vectors.insert(text.into(), vector.to_vec());
    });
}

fn remember(server: &TestServer, text: &str, scope: &str) -> String {
    server.ok(&["write", text, "--scope", scope])["memory"]["id"]
        .as_str()
        .unwrap()
        .into()
}

fn seed_axes(server: &TestServer, endpoint: &FakeEmbedder) -> [String; 3] {
    [
        ("positive axis", X),
        ("negative axis", MINUS_X),
        ("vertical axis", Z),
    ]
    .map(|(text, vector)| {
        set_vector(endpoint, text, vector);
        let id = remember(server, text, "work:test");
        server.wait_embedding(&id, "embedded");
        id
    })
}

async fn project(server: &TestServer, query: Option<&str>) -> Value {
    let body = query.map_or_else(|| json!({}), |query| json!({"query":query}));
    let response = reqwest::Client::builder()
        .tls_certs_only([]) // Plain HTTP; the Nix build sandbox has no CA certificates.
        .no_proxy()
        .timeout(Duration::from_secs(3))
        .build()
        .unwrap()
        .post(format!("{}/ui/api/map", server.ui_url()))
        .json(&body)
        .send()
        .await
        .unwrap();
    let status = response.status();
    let parsed = response.json().await.unwrap();
    assert!(status.is_success(), "{status}: {parsed}");
    parsed
}

fn floats(value: &Value) -> Vec<f32> {
    let bytes = STANDARD.decode(value.as_str().unwrap()).unwrap();
    let (words, tail) = bytes.as_chunks::<4>();
    assert!(tail.is_empty());
    let numbers: Vec<_> = words.iter().copied().map(f32::from_le_bytes).collect();
    assert!(numbers.iter().all(|n| n.is_finite()));
    numbers
}

fn close(actual: &[f32], expected: &[f32]) {
    assert_eq!(actual.len(), expected.len());
    for (&a, &b) in actual.iter().zip(expected) {
        assert!((a - b).abs() < 1e-5, "{actual:?} != {expected:?}");
    }
}

#[tokio::test]
async fn projection_leaves_out_forgotten_memories() {
    let (home, endpoint) = fixture();
    let server = TestServer::start(home, &["--ui"], &[]);
    let [forgotten, invalidated, live] = seed_axes(&server, &endpoint);
    server.ok(&["maintenance", "invalidate", &invalidated]);
    server.ok(&["maintenance", "forget", &forgotten]);
    let response = project(&server, None).await;
    let rows: Vec<_> = response["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| (row["id"].as_str().unwrap(), row["state"].as_str().unwrap()))
        .collect();
    assert_eq!(rows, [(&*invalidated, "invalidated"), (&*live, "live")]);
    assert!(!response.to_string().contains("positive axis"));
    server.ok(&["maintenance", "restore", &forgotten]);
    assert_eq!(
        project(&server, None).await["rows"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
}

#[tokio::test]
async fn projection_is_deterministic_and_policy_filtered() {
    let (home, endpoint) = fixture();
    let seed = TestServer::start(home.clone(), &[], &[]);
    let text = "abcdefghijklmnopqrstuvwxyz123456789abcde";
    let chunks = memi::embed::chunk(text, CHUNK_CHARS).parts;
    assert_eq!(chunks.len(), 2);
    set_vector(&endpoint, chunks[0], X);
    set_vector(&endpoint, chunks[1], Y);
    let a = remember(&seed, text, "work:test");
    assert_eq!(seed.wait_embedding(&a, "embedded")["chunks"], 2);
    let u = (0.5_f32).sqrt();
    set_vector(&endpoint, "negative diagonal", [-u, -u, 0.0]);
    let b = remember(&seed, "negative diagonal", "work:test");
    seed.wait_embedding(&b, "embedded");
    seed.ok(&["maintenance", "invalidate", &b]);
    set_vector(&endpoint, "outlying axis", Z);
    let c = remember(&seed, "outlying axis", "work:test");
    seed.wait_embedding(&c, "embedded");
    set_vector(&endpoint, "unavailable scope", X);
    let hidden = remember(&seed, "unavailable scope", "global");
    seed.wait_embedding(&hidden, "embedded");
    drop(seed);
    endpoint.configure(|b| b.latency = Duration::from_secs(2));
    let server = TestServer::start(home, &["--ui", "--allow-scope", "work:*"], &[]);
    let pending = remember(&server, "still pending", "work:test");
    server.wait_embedding(&pending, "pending");
    let response = project(&server, None).await;
    assert_eq!(project(&server, None).await, response);
    assert_eq!(response["component_dim"], 3);
    let rows = response["rows"].as_array().unwrap();
    assert_eq!(
        rows.iter()
            .map(|r| r["id"].as_str().unwrap())
            .collect::<Vec<_>>(),
        [&a, &b, &c]
    );
    assert_eq!(rows[1]["state"], "invalidated");
    for row in rows {
        assert_eq!(
            row.as_object()
                .unwrap()
                .keys()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            ["id", "kind", "scope", "state", "summary", "type"]
        );
    }
    let third = 1.0 / 3.0;
    close(
        &floats(&response["xy_f32le"]),
        &[1.0, -third, -1.0, -third, 0.0, 2.0 * third],
    );
    close(
        &floats(&response["components_f32le"]),
        &[1.0, -third, 0.0, -1.0, -third, 0.0, 0.0, 2.0 * third, 0.0],
    );
}

#[tokio::test]
async fn projection_follows_changed_embeddings() {
    let (home, endpoint) = fixture();
    let server = TestServer::start(home, &["--ui"], &[]);
    let ids = seed_axes(&server, &endpoint);
    let before = project(&server, None).await;
    assert_eq!(before["rows"].as_array().unwrap().len(), 3);
    set_vector(&endpoint, "replacement axis", Y);
    server.ok(&["write", "--id", &ids[0], "replacement axis"]);
    server.wait_embedding(&ids[0], "embedded");
    let changed = project(&server, None).await;
    assert_eq!(changed["rows"][0]["id"], before["rows"][0]["id"]);
    assert_ne!(before["xy_f32le"], changed["xy_f32le"]);
    endpoint.configure(|b| b.latency = Duration::from_millis(750));
    server.ok(&["embeddings", "reindex"]);
    let reset = project(&server, None).await;
    assert_eq!(reset["rows"], json!([]));
    for id in &ids {
        server.wait_embedding(id, "embedded");
    }
    assert_eq!(changed, project(&server, None).await);
}

#[tokio::test]
async fn projection_excludes_the_previous_model_during_replacement() {
    let (home, endpoint) = fixture();
    let mut server = TestServer::start(home.clone(), &["--ui"], &[]);
    let ids = seed_axes(&server, &endpoint);
    let before = project(&server, None).await;
    assert_eq!(before["rows"].as_array().unwrap().len(), 3);
    assert!(server.stop().success());

    let replacement = FakeEmbedder::start();
    replacement.configure(|b| {
        b.dimensions = Some(3);
        b.latency = Duration::from_millis(750);
        b.vectors.insert("positive axis".into(), Y.to_vec());
        b.vectors.insert("negative axis".into(), MINUS_X.to_vec());
        b.vectors.insert("vertical axis".into(), Z.to_vec());
    });
    home.embedding_config(&replacement.url, "dims = 3");
    let server = TestServer::start(home, &["--ui"], &[]);
    assert_eq!(project(&server, None).await["rows"], json!([]));
    for id in &ids {
        server.wait_embedding(id, "embedded");
    }
    let after = project(&server, None).await;
    assert_eq!(after["rows"], before["rows"]);
    assert_ne!(after["xy_f32le"], before["xy_f32le"]);
}

#[tokio::test]
async fn empty_or_degenerate_projection_is_finite() {
    let (home, endpoint) = fixture();
    let server = TestServer::start(home, &["--ui"], &[]);
    let empty = project(&server, Some("no basis yet")).await;
    assert_eq!(empty["rows"], json!([]));
    assert_eq!(empty["component_dim"], 0);
    assert!(floats(&empty["xy_f32le"]).is_empty());
    assert!(floats(&empty["components_f32le"]).is_empty());
    assert_eq!(empty["query_unavailable"], "no_basis");
    set_vector(&endpoint, "one eligible point", X);
    let id = remember(&server, "one eligible point", "work:test");
    server.wait_embedding(&id, "embedded");
    let single = project(&server, None).await;
    assert_eq!(single["rows"].as_array().unwrap().len(), 1);
    assert_eq!(floats(&single["xy_f32le"]), [0.0, 0.0]);
    assert_eq!(floats(&single["components_f32le"]), [0.0]);
    set_vector(&endpoint, "identical vector", X);
    let id = remember(&server, "identical vector", "work:test");
    server.wait_embedding(&id, "embedded");
    let identical = project(&server, Some("no basis from coincident points")).await;
    assert_eq!(floats(&identical["xy_f32le"]), [0.0; 4]);
    assert_eq!(identical["query_unavailable"], "no_basis");
}

#[tokio::test]
async fn query_projection_shares_the_displayed_basis() {
    let (home, endpoint) = fixture();
    let server = TestServer::start(home, &["--ui"], &[]);
    seed_axes(&server, &endpoint);
    set_vector(&endpoint, "map-query: beneath", [0.0, 0.0, -2.0]);
    let events = server.ok(&["events"])["events"].clone();
    // A write and an embedding completion for each of the three records.
    assert_eq!(events.as_array().unwrap().len(), 6);
    project(&server, None).await;
    let response = project(&server, Some("beneath")).await;
    assert_eq!(server.ok(&["events"])["events"], events);
    assert!(response.get("query_unavailable").is_none());
    let third = 1.0 / 3.0;
    close(
        &floats(&response["xy_f32le"]),
        &[1.0, -third, -1.0, -third, 0.0, 2.0 * third],
    );
    close(&floats(&response["query_xy_f32le"]), &[0.0, -4.0 * third]);
    assert!(
        endpoint
            .requests()
            .iter()
            .any(|request| request.input == ["map-query: beneath"])
    );
}

#[tokio::test]
async fn query_projection_respects_the_semantic_budget() {
    let (home, endpoint) = fixture();
    let server = TestServer::start(home, &["--ui"], &[]);
    seed_axes(&server, &endpoint);
    let before = project(&server, None).await;
    endpoint.configure(|b| b.latency = Duration::from_secs(2));
    let start = Instant::now();
    let response = project(&server, Some("slow query")).await;
    assert!(start.elapsed() < Duration::from_secs(1));
    assert_eq!(response["query_unavailable"], "endpoint_timeout");
    assert!(response.get("query_xy_f32le").is_none());
    for field in ["rows", "xy_f32le", "components_f32le"] {
        assert_eq!(response[field], before[field]);
    }
}

fn u32s(value: &Value) -> Vec<u32> {
    let bytes = STANDARD.decode(value.as_str().unwrap()).unwrap();
    let (words, tail) = bytes.as_chunks::<4>();
    assert!(tail.is_empty());
    words.iter().copied().map(u32::from_le_bytes).collect()
}

fn word_list(response: &Value) -> Vec<&str> {
    response["terms"]
        .as_array()
        .unwrap()
        .iter()
        .map(|term| term.as_str().unwrap())
        .collect()
}

/// The distinct words of each row, in row order.
fn row_words(response: &Value) -> Vec<Vec<&str>> {
    let ids = u32s(&response["row_terms_u32le"]);
    let starts = u32s(&response["row_term_starts_u32le"]);
    let terms = word_list(response);
    assert_eq!(starts.len(), response["rows"].as_array().unwrap().len() + 1);
    assert_eq!(*starts.last().unwrap() as usize, ids.len());
    starts
        .windows(2)
        .map(|pair| {
            let mut words: Vec<_> = ids[pair[0] as usize..pair[1] as usize]
                .iter()
                .map(|&id| terms[id as usize])
                .collect();
            words.sort_unstable();
            words.dedup();
            words
        })
        .collect()
}

/// Remembers `text` with its own vector, so no two fixture memories coincide.
fn remember_with(
    server: &TestServer,
    endpoint: &FakeEmbedder,
    text: &str,
    scope: &str,
    extra: &[&str],
    seed: usize,
) -> String {
    let n = seed as f32;
    set_vector(endpoint, text, [1.0, 0.25 * n, (0.5 * n).sin()]);
    let mut args = vec!["write", text, "--scope", scope];
    args.extend(extra);
    let id = server.ok(&args)["memory"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    server.wait_embedding(&id, "embedded");
    id
}

#[tokio::test]
async fn label_terms_are_deterministic_and_policy_filtered() {
    let (home, endpoint) = fixture();
    let seed = TestServer::start(home.clone(), &[], &[]);
    let args = ["--topic", "scheduling", "--entity", "host:node1"];
    remember_with(
        &seed,
        &endpoint,
        "deployments overnight",
        "work:test",
        &args,
        1,
    );
    remember_with(
        &seed,
        &endpoint,
        "deployments weekend",
        "work:test",
        &args,
        2,
    );
    remember_with(&seed, &endpoint, "zeppelin hangar", "global", &[], 3);
    remember_with(&seed, &endpoint, "zeppelin runway", "global", &[], 4);
    // The name of an entity is a term, its key is not.
    seed.ok(&["entity", "set", "host:node1", "--name", "Big Node"]);
    drop(seed);
    let server = TestServer::start(home, &["--ui", "--allow-scope", "work:*"], &[]);
    let response = project(&server, None).await;
    assert_eq!(project(&server, None).await, response);
    assert_eq!(response["rows"].as_array().unwrap().len(), 2);
    assert_eq!(
        word_list(&response),
        ["Big Node", "deployments", "scheduling"]
    );
    for words in row_words(&response) {
        assert_eq!(words, ["Big Node", "deployments", "scheduling"]);
    }
}

#[tokio::test]
async fn label_terms_follow_each_rows_language() {
    let (home, endpoint) = fixture();
    let server = TestServer::start(home, &["--ui"], &[]);
    let texts = [
        "the team reviewed the deployments of the new cluster in the morning",
        "there were many deployments to the old cluster at the end of the week",
        "Der schnelle Fuchs springt über den faulen Hund im Garten von Anna",
        "Der braune Fuchs läuft über den kleinen Zaun und durch den Wald",
        "Le renard brun rapide saute par-dessus le chien paresseux dans la forêt",
        "Le renard gris dort avec le chien sous les arbres de la maison",
    ];
    for (seed, text) in texts.iter().enumerate() {
        remember_with(&server, &endpoint, text, "work:test", &[], seed + 1);
    }
    let response = project(&server, None).await;
    let words = word_list(&response);
    for stopword in [
        "the", "of", "to", "were", "der", "über", "den", "und", "von", "le", "dans", "la", "avec",
        "les", "par",
    ] {
        assert!(!words.contains(&stopword), "{stopword} in {words:?}");
    }
    for shared in ["deployments", "fuchs", "renard", "chien"] {
        assert!(words.contains(&shared), "{shared} missing in {words:?}");
    }
    assert!(
        !words.contains(&"deploy"),
        "terms are shown unstemmed: {words:?}"
    );
}

#[tokio::test]
async fn label_terms_skip_rare_words_and_numbers() {
    let (home, endpoint) = fixture();
    let server = TestServer::start(home, &["--ui"], &[]);
    let long = "k".repeat(40);
    remember_with(
        &server,
        &endpoint,
        &format!("gateway rarity 2024 ab {long}"),
        "work:test",
        &[],
        1,
    );
    remember_with(
        &server,
        &endpoint,
        &format!("gateway 2024 ab {long}"),
        "work:test",
        &[],
        2,
    );
    let response = project(&server, None).await;
    assert_eq!(word_list(&response), ["gateway"]);
    for words in row_words(&response) {
        assert_eq!(words, ["gateway"]);
    }
}

#[tokio::test]
async fn label_terms_of_an_empty_map_are_empty() {
    let (home, endpoint) = fixture();
    let server = TestServer::start(home, &["--ui"], &[]);
    let empty = project(&server, None).await;
    assert_eq!(empty["terms"], json!([]));
    assert!(u32s(&empty["row_terms_u32le"]).is_empty());
    assert!(u32s(&empty["row_term_starts_u32le"]).is_empty());
    remember_with(
        &server,
        &endpoint,
        "scheduling notes",
        "work:test",
        &["--topic", "scheduling"],
        1,
    );
    let single = project(&server, None).await;
    assert_eq!(single["terms"], json!([]));
    assert!(u32s(&single["row_terms_u32le"]).is_empty());
}
