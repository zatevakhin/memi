//! Embedding providers and shared input preparation.

use std::time::{Duration, SystemTime};

use reqwest::{Client, Url, header::HeaderValue};
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::{
    config::EmbeddingConfig,
    error::{Error, Result},
};

#[cfg(feature = "llama")]
mod local;
pub(crate) mod queue;
pub(crate) mod worker;

#[cfg(feature = "llama")]
pub(crate) use local::llama::{configure_backend, log_subscriber, native_started_at_shutdown};

pub const MAX_BATCH: usize = 16;
const MAX_CHUNKS: usize = 16;
const OVERLAP: usize = 150;

#[derive(Clone)]
struct ModelProfile {
    pub dims: Option<u32>,
    mrl: &'static [usize],
    query: &'static str,
    document: &'static str,
    chunk_chars: usize,
}

impl ModelProfile {
    fn for_name(name: &str) -> Self {
        let name = name.to_ascii_lowercase();
        let plain = Self {
            dims: None,
            mrl: &[],
            query: "{text}",
            document: "{text}",
            chunk_chars: 1500,
        };
        match name.as_str() {
            "embeddinggemma-2"
            | "embeddinggemma"
            | "google/embeddinggemma-2"
            | "ggml-org/embeddinggemma-2-gguf" => Self {
                dims: Some(768),
                mrl: &[512, 256, 128],
                query: "task: search result | query: {text}",
                document: "title: {title} | text: {text}",
                ..plain
            },
            "nomic-embed-text" => Self {
                dims: Some(768),
                mrl: &[512, 256, 128, 64],
                query: "search_query: {text}",
                document: "search_document: {text}",
                ..plain
            },
            "baai/bge-small-en-v1.5" | "compendiumlabs/bge-small-en-v1.5-gguf" => Self {
                dims: Some(384),
                query: "Represent this sentence for searching relevant passages: {text}",
                ..plain
            },
            name if name == "qwen3-embedding" || name.starts_with("qwen/qwen3-embedding-") => {
                Self {
                    query: "Instruct: Given a question, retrieve memories that answer it\nQuery: {text}",
                    chunk_chars: 2000,
                    ..plain
                }
            }
            _ => plain,
        }
    }
}

#[derive(Clone)]
pub struct Settings {
    pub model: String,
    pub(crate) local_file: Option<String>,
    pub dims: Option<usize>,
    pub query_template: String,
    pub document_template: String,
    pub chunk_chars: usize,
    pub batch_size: usize,
    adaptive_batch: bool,
    pub endpoint: Option<Url>,
    pub max_attempts: u32,
    pub circuit_failures: u32,
    pub circuit_cooldown: Duration,
    api_key_env: Option<String>,
    profile: ModelProfile,
}

impl Settings {
    pub fn resolve(config: &EmbeddingConfig) -> Result<Self> {
        let model = config.model_name().filter(|name| !name.trim().is_empty());
        let profile = ModelProfile::for_name(model.unwrap_or_default());
        let template = |field, value: &Option<String>, default: &str| {
            let value = value.as_deref().unwrap_or(default);
            if value.contains("{text}") {
                Ok(value.to_owned())
            } else {
                Err(Error::config(format!(
                    "embedding.{field} must contain {{text}}"
                )))
            }
        };
        let query_template = template("query_template", &config.query_template, profile.query)?;
        let document_template = template(
            "document_template",
            &config.document_template,
            profile.document,
        )?;
        let model = model
            .ok_or_else(|| Error::config("embedding.model must not be empty"))?
            .to_owned();
        let endpoint = if config.is_local() {
            None
        } else {
            let mut endpoint = config
                .url
                .as_deref()
                .and_then(|raw| Url::parse(raw).ok())
                .filter(|url| matches!(url.scheme(), "http" | "https") && url.host().is_some())
                .ok_or_else(|| Error::config("embedding.url must be an HTTP(S) URL"))?;
            let path = endpoint.path().trim_end_matches('/').to_owned();
            endpoint.set_path(&format!("{path}/embeddings"));
            endpoint.set_fragment(None);
            Some(endpoint)
        };
        let dims = config.dims.or(profile.dims).map(|d| d as usize);
        let chunk_chars = config.chunk_chars.unwrap_or(profile.chunk_chars);
        let batch_size = config.batch_size.unwrap_or(MAX_BATCH);
        if dims == Some(0) || chunk_chars == 0 || !(1..=MAX_BATCH).contains(&batch_size) {
            return Err(Error::config(
                "embedding.dims and embedding.chunk_chars must be positive; embedding.batch_size must be 1 to 16",
            ));
        }
        // Retry and breaker limits (embedding-pipeline; D10 gives the defaults).
        let max_attempts = config.max_attempts.unwrap_or(8);
        let circuit_failures = config.circuit_failures.unwrap_or(3);
        let circuit_cooldown_secs = config.circuit_cooldown_secs.unwrap_or(30);
        if max_attempts == 0 || circuit_failures == 0 || circuit_cooldown_secs == 0 {
            return Err(Error::config(
                "embedding.max_attempts, embedding.circuit_failures and embedding.circuit_cooldown_secs must be positive",
            ));
        }
        Ok(Self {
            model,
            local_file: config.is_local().then(|| config.file_name().to_owned()),
            dims,
            chunk_chars,
            batch_size,
            adaptive_batch: config.is_local() && config.batch_size.is_none(),
            endpoint,
            max_attempts,
            circuit_failures,
            circuit_cooldown: Duration::from_secs(circuit_cooldown_secs),
            query_template,
            document_template,
            api_key_env: config.api_key_env.clone(),
            profile,
        })
    }

    pub fn query(&self, text: &str) -> String {
        render(&self.query_template, "none", text)
    }

    #[cfg(feature = "llama")]
    fn local_probe(&self) -> String {
        // A short context may leave room for only one token after formatting.
        self.query("a")
    }

    pub fn document(&self, title: Option<&str>, text: &str) -> String {
        render(&self.document_template, title.unwrap_or("none"), text)
    }

    pub fn check_dimension(&self, expected: usize, received: usize) -> EmbedResult<()> {
        if received == expected
            || (self.profile.dims == Some(received as u32) && self.profile.mrl.contains(&expected))
        {
            Ok(())
        } else {
            Err(Failure::new(
                "dimension_mismatch",
                format!("expected {expected} dimensions, received {received}"),
                false,
            ))
        }
    }

    pub fn normalize(&self, mut vector: Vec<f32>, dims: usize) -> EmbedResult<Vec<f32>> {
        self.check_dimension(dims, vector.len())?;
        if vector.iter().any(|value| !value.is_finite()) {
            return Err(Failure::malformed());
        }
        vector.truncate(dims);
        let norm = vector
            .iter()
            .map(|&x| f64::from(x).powi(2))
            .sum::<f64>()
            .sqrt();
        if !norm.is_finite() || norm == 0.0 {
            return Err(Failure::malformed());
        }
        vector
            .iter_mut()
            .for_each(|x| *x = (f64::from(*x) / norm) as f32);
        Ok(vector)
    }
}

fn render(mut template: &str, title: &str, text: &str) -> String {
    let mut output = String::new();
    while let Some((offset, placeholder, replacement)) = [("{title}", title), ("{text}", text)]
        .into_iter()
        .filter_map(|(p, value)| template.find(p).map(|i| (i, p, value)))
        .min_by_key(|&(i, _, _)| i)
    {
        output.push_str(&template[..offset]);
        output.push_str(replacement);
        template = &template[offset + placeholder.len()..];
    }
    output.push_str(template);
    output
}

pub type EmbedResult<T> = std::result::Result<T, Failure>;

#[derive(Clone, Debug)]
pub struct Failure {
    pub code: &'static str,
    pub message: String,
    pub transient: bool,
    pub retry_after: Option<Duration>,
}

impl Failure {
    pub fn new(code: &'static str, message: impl Into<String>, transient: bool) -> Self {
        Self {
            code,
            message: message.into(),
            transient,
            retry_after: None,
        }
    }

    fn malformed() -> Self {
        Self::new(
            "invalid_embedding_response",
            "embedding endpoint returned an invalid response",
            false,
        )
    }

    fn transport(error: reqwest::Error) -> Self {
        if error.is_timeout() {
            Self::new("endpoint_timeout", "embedding endpoint timed out", true)
        } else {
            Self::new(
                "endpoint_unavailable",
                "could not reach the embedding endpoint",
                true,
            )
        }
    }
}

pub struct EmbedClient {
    pub settings: Settings,
    backend: Backend,
    health: std::sync::Mutex<Health>,
}

enum Backend {
    Http {
        client: Client,
        authorization: Option<HeaderValue>,
    },
    #[cfg(feature = "llama")]
    Local(Box<local::Engine>),
}

pub(crate) struct LocalStatus {
    pub state: &'static str,
    pub requested_device: &'static str,
    pub backend: Option<&'static str>,
    pub device_name: Option<String>,
    pub fallback_reason: Option<&'static str>,
    #[cfg(feature = "llama")]
    error: Option<Failure>,
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct LocalExecution {
    pub identity: String,
    pub device_name: Option<String>,
}

#[derive(Clone, Default)]
pub(crate) struct Health {
    pub consecutive_failures: u32,
    pub last_error: Option<Failure>,
    pub last_success: Option<String>,
    open_until: Option<std::time::Instant>,
}

impl Health {
    pub fn circuit_open(&self) -> bool {
        self.circuit_remaining().is_some()
    }

    pub(crate) fn circuit_remaining(&self) -> Option<Duration> {
        self.open_until
            .and_then(|until| until.checked_duration_since(std::time::Instant::now()))
            .filter(|remaining| !remaining.is_zero())
    }
}

impl EmbedClient {
    pub fn new(settings: Settings) -> Result<Self> {
        let authorization = if let Some(name) = &settings.api_key_env {
            let key = std::env::var(name)
                .map_err(|_| Error::config("embedding API key environment variable is not set"))?;
            Some(bearer_header(&key)?)
        } else {
            None
        };
        let mut builder = Client::builder()
            .connect_timeout(Duration::from_secs(2))
            .timeout(Duration::from_secs(30))
            .redirect(reqwest::redirect::Policy::none());
        let endpoint = settings.endpoint.as_ref().ok_or_else(|| {
            Error::config("local embedding requires the Cargo feature `llama` and a server cache")
        })?;
        if endpoint.scheme() == "http" {
            // Plain HTTP uses no TLS: do not require system CA certificates, which minimal
            // containers and build sandboxes lack, or the server could not start.
            builder = builder.tls_certs_only([]);
        }
        let client = builder
            .build()
            .map_err(|_| Error::config("could not initialize the embedding HTTP client"))?;
        Ok(Self {
            settings,
            backend: Backend::Http {
                client,
                authorization,
            },
            health: Default::default(),
        })
    }

    pub(crate) fn for_server(config: &EmbeddingConfig, _cache: std::path::PathBuf) -> Result<Self> {
        let settings = Settings::resolve(config)?;
        #[cfg(feature = "llama")]
        if config.is_local() {
            return Ok(Self {
                settings,
                backend: Backend::Local(Box::new(local::Engine::new(_cache, config.clone()))),
                health: Default::default(),
            });
        }
        Self::new(settings)
    }

    #[cfg(feature = "llama")]
    pub(crate) fn local_chunker(
        &self,
        identity: &str,
    ) -> Option<std::sync::Arc<local::DocumentChunker>> {
        match &self.backend {
            Backend::Local(engine) => engine.chunker(identity),
            Backend::Http { .. } => None,
        }
    }

    pub(super) fn background_batch_size(&self) -> usize {
        if self.settings.adaptive_batch {
            match self.local_status().and_then(|status| status.backend) {
                Some("vulkan" | "metal") => 8,
                _ => 4,
            }
        } else {
            self.settings.batch_size
        }
    }

    pub(crate) fn local_status(&self) -> Option<LocalStatus> {
        match &self.backend {
            Backend::Http { .. } => None,
            #[cfg(feature = "llama")]
            Backend::Local(engine) => Some(engine.status()),
        }
    }

    pub(super) fn unload_idle(&self) -> Option<Duration> {
        match &self.backend {
            Backend::Http { .. } => None,
            #[cfg(feature = "llama")]
            Backend::Local(engine) => engine.unload_idle(),
        }
    }

    pub(super) async fn model_activity(&self) {
        match &self.backend {
            Backend::Http { .. } => std::future::pending().await,
            #[cfg(feature = "llama")]
            Backend::Local(engine) => engine.activity().await,
        }
    }

    pub(crate) fn local_identity(&self) -> Option<String> {
        self.local_execution().map(|execution| execution.identity)
    }

    pub(super) fn local_execution(&self) -> Option<LocalExecution> {
        match &self.backend {
            Backend::Http { .. } => None,
            #[cfg(feature = "llama")]
            Backend::Local(engine) => engine.execution(),
        }
    }

    pub(super) fn local_needs_activation(&self) -> bool {
        match &self.backend {
            Backend::Http { .. } => false,
            #[cfg(feature = "llama")]
            Backend::Local(engine) => engine.needs_activation(),
        }
    }

    pub(super) fn activate_local(&self, _execution: LocalExecution) {
        #[cfg(feature = "llama")]
        if let Backend::Local(engine) = &self.backend {
            engine.activate(_execution);
        }
    }

    pub(crate) fn health(&self) -> Health {
        let health = self
            .health
            .lock()
            .expect("embedding health poisoned")
            .clone();
        #[cfg(feature = "llama")]
        if let Some(local) = self.local_status() {
            return Health {
                last_error: local.error,
                ..health
            };
        }
        health
    }

    pub(crate) fn record<T>(&self, result: &EmbedResult<T>) {
        let mut health = self.health.lock().expect("embedding health poisoned");
        match result {
            Ok(_) => {
                health.consecutive_failures = 0;
                health.last_success = Some(crate::model::timestamp(chrono::Utc::now()));
                health.open_until = None;
            }
            Err(_) if self.settings.endpoint.is_none() => {}
            Err(error) => {
                health.last_error = Some(error.clone());
                health.consecutive_failures = health.consecutive_failures.saturating_add(1);
                if health.consecutive_failures >= self.settings.circuit_failures {
                    health.open_until = Some(
                        std::time::Instant::now()
                            + crate::usage::scaled(self.settings.circuit_cooldown),
                    );
                }
            }
        }
    }

    pub(crate) async fn vectors(
        &self,
        inputs: &[String],
        dims: usize,
        overheads: &[String],
    ) -> EmbedResult<Vec<Vec<f32>>> {
        let result = self
            .request_with_overheads(inputs, overheads, false)
            .await
            .and_then(|vectors| {
                vectors
                    .into_iter()
                    .map(|vector| self.settings.normalize(vector, dims))
                    .collect()
            });
        self.record(&result);
        result
    }

    pub async fn probe(&self) -> EmbedResult<usize> {
        let result = self.probe_dimension(self.settings.dims).await;
        self.record(&result);
        result
    }

    pub(crate) async fn probe_dimension(&self, expected: Option<usize>) -> EmbedResult<usize> {
        let mut vectors = match &self.backend {
            Backend::Http { .. } => {
                self.request(&[self.settings.query("embedding dimension probe")])
                    .await?
            }
            #[cfg(feature = "llama")]
            Backend::Local(engine) => {
                engine
                    .request(
                        &self.settings,
                        &[self.settings.local_probe()],
                        local::Demand::Probe,
                        &[],
                    )
                    .await?
            }
        };
        let vector = vectors.pop().expect("one input has one result");
        let received = vector.len();
        self.settings
            .normalize(vector, expected.unwrap_or(received))?;
        Ok(received)
    }

    pub async fn request(&self, inputs: &[String]) -> EmbedResult<Vec<Vec<f32>>> {
        self.request_with_overheads(inputs, &[], true).await
    }

    async fn request_with_overheads(
        &self,
        inputs: &[String],
        _overheads: &[String],
        _interactive: bool,
    ) -> EmbedResult<Vec<Vec<f32>>> {
        if inputs.is_empty() || inputs.len() > self.settings.batch_size {
            return Err(Failure::new(
                "invalid_embedding_batch",
                "invalid embedding batch size",
                false,
            ));
        }
        let (client, authorization) = match &self.backend {
            Backend::Http {
                client,
                authorization,
            } => (client, authorization),
            #[cfg(feature = "llama")]
            Backend::Local(engine) => {
                return engine
                    .request(
                        &self.settings,
                        inputs,
                        if _interactive {
                            local::Demand::Interactive
                        } else {
                            local::Demand::Background
                        },
                        _overheads,
                    )
                    .await;
            }
        };
        let mut request = client
            .post(
                self.settings
                    .endpoint
                    .clone()
                    .expect("HTTP embedding endpoint"),
            )
            .json(&json!({
                "model": self.settings.model, "input": inputs, "encoding_format": "float"
            }));
        if let Some(key) = authorization {
            request = request.header(reqwest::header::AUTHORIZATION, key.clone());
        }
        let response = request.send().await.map_err(Failure::transport)?;
        let status = response.status();
        if !status.is_success() {
            let retry_after = response
                .headers()
                .get(reqwest::header::RETRY_AFTER)
                .and_then(|value| value.to_str().ok())
                .and_then(retry_delay);
            let message = response
                .json::<serde_json::Value>()
                .await
                .ok()
                .and_then(|value| {
                    value
                        .pointer("/error/message")
                        .or_else(|| value.get("message"))?
                        .as_str()
                        .map(str::to_owned)
                });
            let too_large =
                status.as_u16() == 413 || message.as_deref().is_some_and(input_too_large);
            let message = self.redact(
                message.unwrap_or_else(|| format!("embedding endpoint returned HTTP {status}")),
            );
            let transient = matches!(status.as_u16(), 408 | 429) || status.is_server_error();
            let mut failure = if too_large {
                Failure::new("input_too_large", message, false)
            } else {
                Failure::new("endpoint_unavailable", message, transient)
            };
            failure.retry_after = retry_after;
            return Err(failure);
        }
        let bytes = response.bytes().await.map_err(Failure::transport)?;
        let parsed: Response = serde_json::from_slice(&bytes).map_err(|_| Failure::malformed())?;
        let mut ordered = vec![None; inputs.len()];
        for entry in parsed.data {
            let slot = ordered
                .get_mut(entry.index)
                .ok_or_else(Failure::malformed)?;
            if entry.embedding.is_empty() || slot.replace(entry.embedding).is_some() {
                return Err(Failure::malformed());
            }
        }
        ordered
            .into_iter()
            .map(|vector| vector.ok_or_else(Failure::malformed))
            .collect()
    }

    fn redact(&self, message: String) -> String {
        // A service may echo credentials from the URL in decoded or encoded form.
        if self.settings.endpoint.as_ref().is_some_and(|url| {
            !url.username().is_empty() || url.password().is_some() || url.query().is_some()
        }) {
            return "[redacted]".into();
        }
        let authorization = match &self.backend {
            Backend::Http { authorization, .. } => authorization.as_ref(),
            #[cfg(feature = "llama")]
            Backend::Local(_) => None,
        };
        let secret = authorization
            .and_then(|auth| auth.to_str().ok())
            .and_then(|auth| auth.strip_prefix("Bearer "));
        match secret {
            Some(secret) => message.replace(secret, "[redacted]"),
            None => message,
        }
    }
}

fn bearer_header(key: &str) -> Result<HeaderValue> {
    let mut header = HeaderValue::from_str(&format!("Bearer {key}"))
        .ok()
        .filter(|_| !key.is_empty())
        .ok_or_else(|| Error::config("embedding API key cannot be sent as a bearer token"))?;
    header.set_sensitive(true);
    Ok(header)
}

fn retry_delay(value: &str) -> Option<Duration> {
    if let Ok(seconds) = value.trim().parse::<u64>() {
        return Some(Duration::from_secs(seconds));
    }
    let time = chrono::DateTime::parse_from_rfc2822(value).ok()?;
    Some(
        SystemTime::from(time)
            .duration_since(SystemTime::now())
            .unwrap_or_default(),
    )
}

fn input_too_large(message: &str) -> bool {
    let message = message.to_ascii_lowercase();
    (message.contains("too large") && message.contains("input"))
        || message.contains("increase the physical batch size")
        || ((message.contains("exceed") || message.contains("too long"))
            && (message.contains("context") || message.contains("batch size")))
}

#[derive(Deserialize)]
struct Response {
    data: Vec<Entry>,
}
#[derive(Deserialize)]
struct Entry {
    index: usize,
    embedding: Vec<f32>,
}

pub struct Chunks<'a> {
    pub parts: Vec<&'a str>,
    pub truncated: bool,
}

pub fn chunk(text: &str, size: usize) -> Chunks<'_> {
    chunk_with_limit(text, size, |_, _, end| Ok(end)).expect("character-only chunking")
}

fn chunk_with_limit(
    text: &str,
    size: usize,
    mut limit: impl FnMut(&[usize], usize, usize) -> EmbedResult<usize>,
) -> EmbedResult<Chunks<'_>> {
    assert!(size > 0);
    let overlap = OVERLAP.min(size / 2);
    let offsets: Vec<_> = text
        .char_indices()
        .map(|(i, _)| i)
        .chain([text.len()])
        .collect();
    let chars = offsets.len() - 1;
    let mut parts = Vec::new();
    let mut start = 0;
    let mut covered = 0;
    while start < chars && parts.len() < MAX_CHUNKS {
        let max = start.saturating_add(size).min(chars);
        let end = if max == chars {
            max
        } else {
            // A boundary too close to the start would waste capacity and undermine overlap.
            let min = start + (size / 2).max(overlap + 1).min(size);
            let mut best = (0, max);
            for i in min..=max {
                let before = &text[offsets[start]..offsets[i]];
                let after = &text[offsets[i]..];
                let rank = if before.ends_with("\n\n") || before.ends_with("\r\n\r\n") {
                    3
                } else if before.ends_with(['.', '!', '?'])
                    && after.starts_with(char::is_whitespace)
                {
                    2
                } else if before.ends_with(char::is_whitespace) {
                    1
                } else {
                    0
                };
                if rank > 0 && rank >= best.0 {
                    best = (rank, i);
                }
            }
            best.1
        };
        let boundary = end;
        let end = limit(&offsets, start, boundary)?;
        // If overlap alone fills the token budget, retry from the first unseen character.
        if end <= covered {
            start = covered;
            continue;
        }
        covered = end;
        parts.push(&text[offsets[start]..offsets[end]]);
        if end == chars {
            return Ok(Chunks {
                parts,
                truncated: false,
            });
        }
        start = if end == boundary {
            end - overlap
        } else {
            end - overlap.min((end - start) / 2)
        };
    }
    Ok(Chunks {
        parts,
        truncated: start < chars,
    })
}

pub fn fingerprint(inputs: &[String]) -> String {
    let mut sha = Sha256::new();
    for input in inputs {
        sha.update((input.len() as u64).to_le_bytes());
        sha.update(input.as_bytes());
    }
    format!("{:x}", sha.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunker_prefers_paragraph_then_sentence_then_whitespace() {
        assert_eq!(
            chunk("aaaaaaaaaaaa\n\nbbbbbb. ccccc ddddd", 23).parts[0],
            "aaaaaaaaaaaa\n\n"
        );
        assert_eq!(
            chunk("aaaaaaaaaaaa. bbbbbb ccccc ddddd", 23).parts[0],
            "aaaaaaaaaaaa."
        );
        assert_eq!(
            chunk("aaaaaaaaaaaa bbbbbb ccccc ddddd", 23).parts[0],
            "aaaaaaaaaaaa bbbbbb "
        );
    }

    #[test]
    fn chunker_overlaps_unicode_and_caps() {
        let input = format!("{}{}", "\u{e9}".repeat(1500), "\u{1f642}".repeat(1500));
        let parts = chunk(&input, 1500);
        assert_eq!(parts.parts.len(), 3);
        assert!(parts.parts[1].starts_with(&"\u{e9}".repeat(150)));
        assert!(parts.parts.iter().all(|p| p.chars().count() <= 1500));
        assert!(!parts.truncated);
        assert!(chunk(&"x".repeat(30_000), 1500).truncated);
        assert_eq!(chunk(&"x".repeat(30_000), 1500).parts.len(), 16);
        assert_eq!(chunk("xy", 1).parts, ["x", "y"]);
        assert_eq!(chunk("abcd efgh", 8).parts, ["abcd ", "bcd efgh"]);
    }

    #[test]
    fn retry_and_circuit_limits_are_configurable() {
        let mut config = EmbeddingConfig {
            url: Some("http://127.0.0.1:9/v1".into()),
            model: Some("m".into()),
            ..Default::default()
        };
        let defaults = Settings::resolve(&config).unwrap();
        assert_eq!((defaults.max_attempts, defaults.circuit_failures), (8, 3));
        assert_eq!(defaults.circuit_cooldown, Duration::from_secs(30));
        config.max_attempts = Some(2);
        config.circuit_failures = Some(1);
        config.circuit_cooldown_secs = Some(60);
        // A plain-HTTP client needs no CA certificates (the Nix build sandbox has none).
        let client = EmbedClient::new(Settings::resolve(&config).unwrap()).unwrap();
        let settings = &client.settings;
        assert_eq!((settings.max_attempts, settings.circuit_failures), (2, 1));
        assert_eq!(settings.circuit_cooldown, Duration::from_secs(60));
        client.record::<()>(&Err(Failure::new("endpoint_unavailable", "down", true)));
        assert!(client.health().circuit_open());
        config.circuit_failures = Some(0);
        assert!(Settings::resolve(&config).is_err());
    }

    #[test]
    fn chunker_fingerprints_exact_ordered_inputs() {
        let hash =
            |inputs: &[&str]| fingerprint(&inputs.iter().map(|s| (*s).into()).collect::<Vec<_>>());
        assert_ne!(hash(&["ab", "c"]), hash(&["a", "bc"]));
        assert_ne!(hash(&["ab", "c"]), hash(&["c", "ab"]));
        assert_ne!(
            hash(&["title: none | text: hi"]),
            hash(&["title: hi | text: hi"])
        );
        assert_eq!(hash(&["same"]), hash(&["same"]));
    }
}
