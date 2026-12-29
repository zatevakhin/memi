//! Hugging Face acquisition. Inference sees only the complete, published snapshot.

use std::path::{Path, PathBuf};

use reqwest::{Client, Url, header::HeaderValue};
use serde::Deserialize;
use tokio::{fs, io::AsyncWriteExt};

use super::{EmbedResult, EmbeddingConfig, WeightIndex, fingerprint, safe_asset_path, unavailable};

pub(super) fn slot(root: &Path, config: &EmbeddingConfig, model: &str) -> PathBuf {
    root.join(fingerprint(&[
        model.to_owned(),
        config.file.clone().unwrap_or_default(),
        config.tokenizer.as_deref().unwrap_or(model).to_owned(),
    ]))
}

/// The directory itself is the publication marker. Never fill in a published snapshot.
pub(super) async fn needs_download(root: &Path, slot: &Path) -> EmbedResult<bool> {
    for path in [root, slot] {
        match fs::symlink_metadata(path).await {
            Ok(meta) if meta.is_dir() => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(true),
            _ => return Err(unavailable("unsafe model cache directory")),
        }
    }
    Ok(false)
}

pub(super) async fn download(
    root: &Path,
    cfg: &EmbeddingConfig,
    model: &str,
) -> EmbedResult<tempfile::TempDir> {
    let cache_error = |_| unavailable("could not stage the model cache snapshot");
    fs::create_dir_all(root).await.map_err(cache_error)?;
    let staged = tempfile::Builder::new()
        .prefix(".partial-")
        .tempdir_in(root)
        .map_err(cache_error)?;
    let stage = staged.path();
    let hub = Hub::new()?;
    let checkpoint = hub.revision(model).await?;
    let tokenizer = cfg.tokenizer.as_deref().unwrap_or(model);
    let tokenizer_revision = if tokenizer == model {
        None
    } else {
        Some(hub.revision(tokenizer).await?)
    };
    hub.asset(
        stage,
        tokenizer,
        tokenizer_revision.as_ref().unwrap_or(&checkpoint),
        "tokenizer.json",
    )
    .await?;

    if let Some(name) = &cfg.file {
        hub.asset(stage, model, &checkpoint, name).await?;
    } else {
        let config_path = hub.asset(stage, model, &checkpoint, "config.json").await?;
        let parse_config = |_| unavailable("could not read downloaded config.json");
        let bytes = fs::read(config_path).await.map_err(parse_config)?;
        let cfg: serde_json::Value = serde_json::from_slice(&bytes)
            .map_err(|_| unavailable("invalid downloaded config.json"))?;
        match cfg["model_type"].as_str() {
            Some("bert" | "embedding_gemma2" | "qwen3") => {
                let name = "1_Pooling/config.json";
                if checkpoint.has(name) {
                    hub.asset(stage, model, &checkpoint, name).await?;
                } else if cfg["model_type"] == "bert" && model != "BAAI/bge-small-en-v1.5" {
                    return Err(unavailable(
                        "BERT pooling is ambiguous: missing 1_Pooling/config.json",
                    ));
                }
            }
            _ => {
                return Err(unavailable(
                    "unsupported architecture in embedding.model config.json",
                ));
            }
        }
        if checkpoint.has("model.safetensors") {
            hub.asset(stage, model, &checkpoint, "model.safetensors")
                .await?;
        } else {
            let index = hub
                .asset(stage, model, &checkpoint, "model.safetensors.index.json")
                .await?;
            let bytes = fs::read(index)
                .await
                .map_err(|_| unavailable("could not read downloaded weights index"))?;
            let index: WeightIndex =
                serde_json::from_slice(&bytes).map_err(|_| unavailable("invalid weights index"))?;
            for name in index.shards()? {
                hub.asset(stage, model, &checkpoint, name).await?;
            }
        }
    }
    Ok(staged)
}

struct Hub {
    client: Client,
    endpoint: Url,
    token: Option<HeaderValue>,
}

#[derive(Deserialize)]
struct Revision {
    sha: String,
    siblings: Vec<RemoteFile>,
}

#[derive(Deserialize)]
struct RemoteFile {
    rfilename: String,
}

impl Revision {
    fn has(&self, name: &str) -> bool {
        self.siblings.iter().any(|file| file.rfilename == name)
    }
}

impl Hub {
    fn new() -> EmbedResult<Self> {
        let endpoint = Url::parse("https://huggingface.co").expect("valid Hub URL");
        #[cfg(feature = "test-hooks")]
        let endpoint = std::env::var("MEMI_TEST_EMBEDDING_HUB")
            .ok()
            .and_then(|value| Url::parse(&value).ok())
            .filter(|url| url.scheme() == "http" && url.host_str() == Some("127.0.0.1"))
            .unwrap_or(endpoint);
        let token = std::env::var("HF_TOKEN")
            .ok()
            .filter(|v| !v.is_empty())
            .map(|value| {
                let mut auth = HeaderValue::from_str(&format!("Bearer {value}"))
                    .map_err(|_| unavailable("invalid Hub credentials"))?;
                auth.set_sensitive(true);
                Ok(auth)
            })
            .transpose()?;
        let mut builder = Client::builder()
            .connect_timeout(std::time::Duration::from_secs(10))
            .read_timeout(std::time::Duration::from_secs(30));
        if endpoint.scheme() == "https" {
            builder = builder.https_only(true);
        } else {
            builder = builder.tls_certs_only([]);
        }
        let client = builder
            .build()
            .map_err(|_| unavailable("could not initialize the model download client"))?;
        Ok(Self {
            client,
            endpoint,
            token,
        })
    }

    async fn get(&self, path: &str, description: &str) -> EmbedResult<reqwest::Response> {
        let mut url = self.endpoint.clone();
        url.set_path(path);
        let mut request = self.client.get(url);
        if let Some(auth) = &self.token {
            request = request.header(reqwest::header::AUTHORIZATION, auth.clone());
        }
        let response = request
            .send()
            .await
            .map_err(|_| unavailable(format!("could not download {description}")))?;
        if response.status() != reqwest::StatusCode::OK {
            return Err(unavailable(format!(
                "could not download {description} (HTTP {})",
                response.status().as_u16()
            )));
        }
        Ok(response)
    }

    async fn revision(&self, repo: &str) -> EmbedResult<Revision> {
        let path = format!("/api/models/{repo}/revision/main");
        let result: Revision = self
            .get(&path, "model repository metadata")
            .await?
            .json()
            .await
            .map_err(|_| unavailable("invalid model repository metadata"))?;
        if result.sha.len() != 40 || !result.sha.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(unavailable(
                "model repository metadata has no valid snapshot revision",
            ));
        }
        Ok(result)
    }

    async fn asset(
        &self,
        stage: &Path,
        repo: &str,
        revision: &Revision,
        name: &str,
    ) -> EmbedResult<PathBuf> {
        if !safe_asset_path(repo) || !safe_asset_path(name) {
            return Err(unavailable("unsafe repository asset path"));
        }
        if !revision.has(name) {
            let remedy = if name == "tokenizer.json" {
                "; set embedding.tokenizer to its repository"
            } else {
                ""
            };
            return Err(unavailable(format!(
                "repository snapshot lacks {name}{remedy}"
            )));
        }
        let path = stage.join(repo).join(name);
        let cache_error = |_| unavailable("could not write staged model asset");
        fs::create_dir_all(path.parent().expect("model asset has parent"))
            .await
            .map_err(cache_error)?;
        let mut file = fs::File::create(&path).await.map_err(cache_error)?;
        let mut response = self
            .get(&format!("/{repo}/resolve/{}/{name}", revision.sha), name)
            .await?;
        let expected = response.content_length();
        let mut written = 0;
        while let Some(bytes) = response
            .chunk()
            .await
            .map_err(|_| unavailable(format!("interrupted download of {name}")))?
        {
            written += bytes.len() as u64;
            file.write_all(&bytes).await.map_err(cache_error)?;
        }
        if written == 0 || expected.is_some_and(|len| len != written) {
            return Err(unavailable(format!("incomplete download of {name}")));
        }
        file.sync_all().await.map_err(cache_error)?;
        Ok(path)
    }
}
