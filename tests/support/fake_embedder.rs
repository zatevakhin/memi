#![allow(dead_code)] // Integration test targets use different subsets of the fixture.

use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

use axum::{
    Json, Router,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::post,
};
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};

#[derive(Clone, Debug, Deserialize)]
pub struct Request {
    pub model: String,
    pub input: Vec<String>,
    pub encoding_format: String,
    #[serde(skip)]
    pub authorization: Option<String>,
}

#[derive(Default)]
pub struct Behavior {
    pub latency: Duration,
    pub response_gate: Option<tokio_util::sync::CancellationToken>,
    pub errors: VecDeque<(u16, String)>,
    pub retry_after: Option<String>,
    pub dimensions: Option<usize>,
    pub reverse_indexes: bool,
    pub too_large: Option<usize>,
    pub vectors: std::collections::HashMap<String, Vec<f32>>,
}

#[derive(Default)]
struct Shared {
    requests: Vec<Request>,
    behavior: Behavior,
}

pub struct FakeEmbedder {
    pub url: String,
    shared: Arc<Mutex<Shared>>,
    stop: Option<tokio::sync::oneshot::Sender<()>>,
    thread: Option<thread::JoinHandle<()>>,
}

impl FakeEmbedder {
    pub fn start() -> Self {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let url = format!("http://{}/v1", listener.local_addr().unwrap());
        let shared = Arc::new(Mutex::new(Shared::default()));
        let app = Router::new()
            .route("/v1/embeddings", post(embeddings))
            .with_state(shared.clone());
        let (stop, stopped) = tokio::sync::oneshot::channel();
        let thread = thread::spawn(move || {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap()
                .block_on(async {
                    let listener = tokio::net::TcpListener::from_std(listener).unwrap();
                    tokio::select! {
                        result = axum::serve(listener, app) => result.unwrap(),
                        _ = stopped => {}
                    }
                });
        });
        Self {
            url,
            shared,
            stop: Some(stop),
            thread: Some(thread),
        }
    }

    pub fn configure(&self, update: impl FnOnce(&mut Behavior)) {
        update(&mut self.shared.lock().unwrap().behavior);
    }

    pub fn requests(&self) -> Vec<Request> {
        self.shared.lock().unwrap().requests.clone()
    }
}

impl Drop for FakeEmbedder {
    fn drop(&mut self) {
        let _ = self.stop.take().unwrap().send(());
        self.thread.take().unwrap().join().unwrap();
    }
}

async fn embeddings(
    State(shared): State<Arc<Mutex<Shared>>>,
    headers: HeaderMap,
    Json(mut request): Json<Request>,
) -> Response {
    request.authorization = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let (latency, response_gate, error, retry_after, dims, reverse, overrides) = {
        let mut shared = shared.lock().unwrap();
        shared.requests.push(request.clone());
        let b = &mut shared.behavior;
        let error = b.errors.pop_front().or_else(|| {
            b.too_large
                .filter(|&max| request.input.iter().any(|s| s.chars().count() > max))
                .map(|_| {
                    (
                        500,
                        "input is too large to process. increase the physical batch size".into(),
                    )
                })
        });
        (
            b.latency,
            b.response_gate.clone(),
            error,
            b.retry_after.clone(),
            b.dimensions.unwrap_or(768),
            b.reverse_indexes,
            request
                .input
                .iter()
                .map(|item| b.vectors.get(item).cloned())
                .collect::<Vec<_>>(),
        )
    };
    tokio::time::sleep(latency).await;
    if let Some(gate) = response_gate {
        gate.cancelled().await;
    }
    if let Some((status, message)) = error {
        let mut response = (
            StatusCode::from_u16(status).unwrap(),
            Json(json!({"error":{"message":message}})),
        )
            .into_response();
        if let Some(value) = retry_after {
            response
                .headers_mut()
                .insert("retry-after", value.parse().unwrap());
        }
        return response;
    }
    let mut data: Vec<_> = request
        .input
        .iter()
        .zip(overrides)
        .enumerate()
        .map(|(index, (text, override_vector))| json!({"index":index,"embedding":override_vector.unwrap_or_else(|| vector(text, dims))}))
        .collect();
    if reverse {
        data.reverse();
    }
    Json(json!({"data":data})).into_response()
}

pub fn vector(input: &str, dims: usize) -> Vec<f32> {
    let input = input
        .strip_prefix("task: search result | query: ")
        .or_else(|| input.strip_prefix("search_query: "))
        .or_else(|| input.strip_prefix("search_document: "))
        .or_else(|| {
            input.strip_prefix(
                "Instruct: Given a question, retrieve memories that answer it\nQuery: ",
            )
        })
        .unwrap_or(input);
    let input = if let Some((title, text)) = input
        .strip_prefix("title: ")
        .and_then(|s| s.split_once(" | text: "))
    {
        format!("{title} {text}")
    } else {
        input.into()
    };
    let input = input.to_lowercase();
    let mut tokens = input
        .split(|c: char| !c.is_alphanumeric())
        .filter_map(|word| {
            Some(match word {
                "" | "a" | "an" | "the" | "does" | "to" | "what" | "is" | "we" | "use"
                | "instead" | "of" | "not" | "none" => return None,
                "car" | "automobile" | "auto" | "wagen" => "automobile",
                "brief" | "concise" | "terse" | "short" => "concise",
                "postgres" | "postgresql" => "postgres",
                _ => word,
            })
        })
        .peekable();
    let mut vector = vec![0.0_f32; dims];
    if dims == 0 {
        return vector;
    }
    if tokens.peek().is_none() {
        vector[0] = 1.0;
        return vector;
    }
    for concept in tokens {
        // Repeat features across the leading bands so test truncation preserves a signal.
        for (band, bytes) in Sha256::digest(concept)
            .as_chunks::<4>()
            .0
            .iter()
            .enumerate()
        {
            let start = band * dims / 8;
            let end = (band + 1) * dims / 8;
            if end > start {
                let hash = u32::from_le_bytes(*bytes) as usize;
                vector[start + hash % (end - start)] += 1.0;
            }
        }
    }
    let norm = vector.iter().map(|x| x * x).sum::<f32>().sqrt();
    vector.iter_mut().for_each(|x| *x /= norm);
    vector
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fake_embedder_hashes_concepts_not_template_tokens() {
        let car = vector("task: search result | query: the car", 768);
        assert_eq!(car, vector("title: none | text: An automobile", 768));
        assert_ne!(car, vector("postgres", 768));
        let norm = car.iter().map(|x| x * x).sum::<f32>();
        assert!((norm - 1.0).abs() < 1e-6);
    }

    #[tokio::test]
    async fn fake_embedder_captures_requests_and_injects_faults() {
        let fake = FakeEmbedder::start();
        fake.configure(|b| {
            b.latency = Duration::from_millis(20);
            b.errors.push_back((503, "busy".into()));
            b.retry_after = Some("2".into());
            b.too_large = Some(8);
            b.dimensions = Some(9);
            b.reverse_indexes = true;
        });
        let client = reqwest::Client::builder()
            .tls_certs_only([]) // Plain HTTP; the Nix build sandbox has no CA certificates.
            .timeout(Duration::from_secs(2))
            .build()
            .unwrap();
        let send = |input: [&str; 2]| {
            client
                .post(format!("{}/embeddings", fake.url))
                .bearer_auth("example")
                .json(&json!({"model":"test", "input":input, "encoding_format":"float"}))
                .send()
        };
        let start = std::time::Instant::now();
        let response = send(["car", "terse"]).await.unwrap();
        assert_eq!(response.status(), 503);
        assert_eq!(response.headers()["retry-after"], "2");
        assert!(start.elapsed() >= Duration::from_millis(20));
        assert_eq!(send(["long input", "car"]).await.unwrap().status(), 500);
        let data: serde_json::Value = send(["car", "terse"]).await.unwrap().json().await.unwrap();
        assert_eq!(data["data"][0]["index"], 1);
        assert_eq!(data["data"][0]["embedding"].as_array().unwrap().len(), 9);
        let requests = fake.requests();
        assert_eq!(requests.len(), 3);
        assert_eq!(requests[0].authorization.as_deref(), Some("Bearer example"));
        assert_eq!(requests[1].input, ["long input", "car"]);
    }
}
