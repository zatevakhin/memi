//! Local inference consumes explicit file paths. No loader in this module can fetch assets.

mod bert;
mod cache;
mod gemma;

use std::{
    fs::{self, File},
    io::{self, BufReader},
    path::{Path, PathBuf},
    sync::{Arc, Mutex as StatusLock},
    time::{Duration, Instant},
};

use candle_core::{DType, Device, quantized::gguf_file};
use candle_nn::VarBuilder;
use fastembed::{EmbeddingGemma2Config, Qwen3Config, Qwen3Model, Qwen3TextEmbedding};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tokenizers::{EncodeOptions, Override, Tokenizer};
use tokio::sync::{Mutex, Notify};

use super::{EmbedResult, Failure, Settings, fingerprint};
use crate::config::{EmbeddingConfig, safe_asset_path};

pub(super) struct Engine {
    root: PathBuf,
    config: EmbeddingConfig,
    model: Arc<Mutex<Resident>>,
    runtime: Arc<StatusLock<Runtime>>,
    idle_timeout: Duration,
    clock: IdleClock,
    activity: Arc<Notify>,
    interactive: std::sync::atomic::AtomicUsize,
    admitted: Notify,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Demand {
    Probe,
    Interactive,
    Background,
}

struct InteractiveWaiter<'a>(&'a Engine);

impl Drop for InteractiveWaiter<'_> {
    fn drop(&mut self) {
        self.0
            .interactive
            .fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
        self.0.admitted.notify_waiters();
    }
}

#[derive(Default)]
struct Resident {
    model: Option<EmbedResult<Loaded>>,
    last_used: Option<Duration>,
}

#[derive(Clone, Copy)]
struct IdleClock(Instant);

impl IdleClock {
    fn now(self) -> Duration {
        #[cfg(feature = "test-hooks")]
        if let Some(path) = std::env::var_os("MEMI_TEST_EMBEDDING_CLOCK") {
            let value = fs::read_to_string(path).expect("test idle clock file");
            return Duration::from_millis(value.parse().expect("test idle clock milliseconds"));
        }
        self.0.elapsed()
    }
}

struct Runtime {
    state: &'static str,
    backend: Option<&'static str>,
    fallback: Option<&'static str>,
    error: Option<Failure>,
    loaded_identity: Option<String>,
    backend_identities: Vec<String>,
    active_identity: Option<String>,
    loaded_chunker: Option<Arc<DocumentChunker>>,
    active_chunker: Option<Arc<DocumentChunker>>,
}

impl Default for Runtime {
    fn default() -> Self {
        Self {
            state: "loading",
            backend: None,
            fallback: None,
            error: None,
            loaded_identity: None,
            backend_identities: Vec::new(),
            active_identity: None,
            loaded_chunker: None,
            active_chunker: None,
        }
    }
}

impl Runtime {
    fn failed(&mut self, error: &Failure) {
        self.state = "failed";
        self.backend = None;
        self.error = Some(error.clone());
        self.loaded_identity = None;
        self.loaded_chunker = None;
    }
}

impl Engine {
    pub fn new(root: PathBuf, config: EmbeddingConfig) -> Self {
        let idle_timeout = config
            .idle_timeout
            .as_deref()
            .map_or(Duration::from_secs(600), |raw| {
                if raw == "0" {
                    Duration::ZERO
                } else {
                    humantime::parse_duration(raw).expect("validated idle timeout")
                }
            });
        Self {
            root,
            config,
            idle_timeout,
            clock: IdleClock(Instant::now()),
            model: Default::default(),
            runtime: Default::default(),
            activity: Default::default(),
            interactive: Default::default(),
            admitted: Default::default(),
        }
    }

    pub fn status(&self) -> super::LocalStatus {
        let runtime = self.runtime.lock().expect("model status poisoned");
        super::LocalStatus {
            state: runtime.state,
            requested_device: if self.config.device.as_deref() == Some("cpu") {
                "cpu"
            } else {
                "auto"
            },
            backend: runtime.backend,
            fallback_reason: runtime.fallback,
            error: runtime.error.clone(),
        }
    }

    pub fn identity(&self) -> Option<String> {
        self.runtime
            .lock()
            .expect("model status poisoned")
            .loaded_identity
            .clone()
    }

    pub fn comparison_chunker(&self, prior: &str) -> Option<Arc<DocumentChunker>> {
        let runtime = self.runtime.lock().expect("model status poisoned");
        if runtime.loaded_identity.as_deref()? == prior
            || !runtime.backend_identities.iter().any(|id| id == prior)
        {
            return None;
        }
        runtime.loaded_chunker.clone()
    }

    pub fn needs_activation(&self) -> bool {
        let runtime = self.runtime.lock().expect("model status poisoned");
        runtime.loaded_identity != runtime.active_identity
    }

    pub fn activate(&self, identity: String) {
        let mut runtime = self.runtime.lock().expect("model status poisoned");
        runtime.active_chunker = if runtime.loaded_identity.as_ref() == Some(&identity) {
            runtime.loaded_chunker.clone()
        } else {
            None
        };
        runtime.active_identity = Some(identity);
    }

    pub fn chunker(&self, identity: &str) -> Option<Arc<DocumentChunker>> {
        let runtime = self.runtime.lock().expect("model status poisoned");
        if runtime.active_identity.as_deref() == Some(identity) {
            runtime.active_chunker.clone()
        } else {
            None
        }
    }

    pub async fn activity(&self) {
        self.activity.notified().await;
    }

    pub fn unload_idle(&self) -> Option<Duration> {
        if self.idle_timeout.is_zero() {
            return None;
        }
        // The fair model mutex stays owned by native work even if its caller times out.
        // A waiter receives the permit before an idle check can take it.
        let Ok(mut slot) = self.model.try_lock() else {
            #[cfg(feature = "test-hooks")]
            if std::env::var_os("MEMI_TEST_EMBEDDING_CLOCK").is_some() {
                tracing::info!(
                    "test idle check: busy at {}ms",
                    self.clock.now().as_millis()
                );
            }
            return None;
        };
        if !matches!(slot.model, Some(Ok(_))) {
            return None;
        }
        let elapsed = self.clock.now().saturating_sub(slot.last_used?);
        if elapsed < self.idle_timeout {
            return Some(self.idle_timeout - elapsed);
        }
        slot.model = None;
        let mut runtime = self.runtime.lock().expect("model status poisoned");
        runtime.state = "unloaded";
        runtime.backend = None;
        None
    }

    pub async fn split_document(
        &self,
        settings: &Settings,
        text: &str,
        title: Option<&str>,
        size: usize,
    ) -> EmbedResult<super::queue::Inputs> {
        let slot = self.lock(Demand::Background).await;
        let settings = settings.clone();
        let text = text.to_owned();
        let title = title.map(str::to_owned);
        tokio::task::spawn_blocking(move || {
            let loaded = slot
                .model
                .as_ref()
                .ok_or_else(|| unavailable("local model was unloaded while indexing"))?
                .as_ref()
                .map_err(Clone::clone)?;
            let chunks =
                loaded
                    .chunker
                    .document_chunks(&settings, &text, title.as_deref(), size)?;
            Ok(super::queue::Inputs {
                items: chunks
                    .parts
                    .into_iter()
                    .map(|body| settings.document(title.as_deref(), body))
                    .collect(),
                truncated: chunks.truncated,
            })
        })
        .await
        .map_err(|_| unavailable("local tokenizer worker failed"))?
    }

    async fn lock(&self, demand: Demand) -> tokio::sync::OwnedMutexGuard<Resident> {
        use std::sync::atomic::Ordering::SeqCst;
        let waiter = (demand == Demand::Interactive).then(|| {
            self.interactive.fetch_add(1, SeqCst);
            InteractiveWaiter(self)
        });
        let slot = match self.model.clone().try_lock_owned() {
            Ok(slot) => slot,
            Err(_) => {
                #[cfg(feature = "test-hooks")]
                if std::env::var_os("MEMI_TEST_EMBEDDING_CLOCK").is_some() {
                    tracing::info!("test local inference queued");
                }
                self.model.clone().lock_owned().await
            }
        };
        drop(waiter);
        let admitted = self.admitted.notified();
        if demand != Demand::Background || self.interactive.load(SeqCst) == 0 {
            return slot;
        }
        // Yield once to waiting queries. Then rejoin the FIFO so newly arriving
        // queries cannot indefinitely postpone this background batch.
        drop(slot);
        admitted.await;
        self.model.clone().lock_owned().await
    }

    pub async fn request(
        &self,
        settings: &Settings,
        inputs: &[String],
        demand: Demand,
        overheads: &[String],
    ) -> EmbedResult<Vec<Vec<f32>>> {
        let mut slot = self.lock(demand).await;
        let probing = demand == Demand::Probe;
        let root = cache::slot(&self.root, &self.config, &settings.model);
        let mut staged = None;
        if slot.model.is_none() {
            let set_state =
                |state| self.runtime.lock().expect("model status poisoned").state = state;
            set_state("loading");
            let prepare = async {
                if cache::needs_download(&self.root, &root).await?
                    && self.config.auto_download.unwrap_or(true)
                {
                    set_state("downloading");
                    staged =
                        Some(cache::download(&self.root, &self.config, &settings.model).await?);
                    set_state("loading");
                }
                Ok(())
            };
            if let Err(error) = prepare.await {
                self.runtime
                    .lock()
                    .expect("model status poisoned")
                    .failed(&error);
                slot.model = Some(Err(error));
            }
        }
        if let Some(Err(error)) = &slot.model {
            return Err(error.clone());
        }
        let config = self.config.clone();
        let settings = settings.clone();
        let runtime = self.runtime.clone();
        let inputs = inputs.to_vec();
        let overheads = overheads.to_vec();
        let clock = self.clock;
        let activity = self.activity.clone();
        tokio::task::spawn_blocking(move || {
            #[cfg(feature = "test-hooks")]
            if !probing && std::env::var_os("MEMI_TEST_EMBEDDING_BATCH_TRACE").is_some() {
                tracing::info!("test local batch inputs: {}", inputs.len());
            }
            #[cfg(feature = "test-hooks")]
            if inputs.first().is_some_and(|input| input == "hold invoice")
                && let Ok(milliseconds) = std::env::var("MEMI_TEST_EMBEDDING_HOLD_MS")
            {
                tracing::info!("test local inference held");
                std::thread::sleep(Duration::from_millis(milliseconds.parse().unwrap()));
            }
            let mut fallback = runtime.lock().expect("model status poisoned").fallback;
            if slot.model.is_none() {
                // A complete transfer is not necessarily a usable checkpoint. Publish only
                // after the same load and normalized probe used for offline snapshots.
                let source = staged.as_ref().map_or(root.as_path(), |dir| dir.path());
                slot.model = Some(
                    Loaded::prepare(source, &config, &settings, &mut fallback).and_then(|loaded| {
                        if let Some(dir) = staged {
                            fs::rename(dir.path(), &root).map_err(|_| {
                                unavailable("could not publish the model cache snapshot")
                            })?;
                        }
                        Ok(loaded)
                    }),
                );
            }
            let mut result = slot
                .model
                .as_ref()
                .unwrap()
                .as_ref()
                .map_err(Clone::clone)
                .and_then(|loaded| {
                    #[cfg(feature = "test-hooks")]
                    if loaded.backend == "cuda"
                        && std::env::var_os("MEMI_TEST_EMBEDDING_DEVICE_FAILURE").as_deref()
                            == Some(std::ffi::OsStr::new("runtime"))
                        && inputs
                            .first()
                            .is_some_and(|input| input == "fallback invoice")
                    {
                        return Err(unavailable(INFERENCE_FAILED));
                    }
                    loaded.chunker.check_overheads(&overheads)?;
                    loaded.embed(&inputs, None)
                });
            if matches!(slot.model, Some(Ok(ref model)) if model.backend != "cpu")
                && result
                    .as_ref()
                    .is_err_and(|e| e.message == INFERENCE_FAILED)
            {
                // Release accelerator resources before preparing CPU. Never return CPU vectors
                // for a query or batch that was started in the accelerator generation.
                slot.model = None;
                {
                    let mut status = runtime.lock().expect("model status poisoned");
                    status.backend = None;
                    status.state = "loading";
                }
                fallback = Some("accelerator inference failed");
                slot.model = Some(Loaded::prepare(&root, &config, &settings, &mut fallback));
                result = match slot.model.as_ref().unwrap() {
                    // Preparation probes CPU without replaying the triggering query or batch.
                    // The worker must activate the new identity before accepting CPU vectors.
                    Ok(_) => Err(awaiting_activation()),
                    Err(error) => Err(error.clone()),
                };
            }
            if let Err(error) = &result
                && error.message == INFERENCE_FAILED
            {
                slot.model = Some(Err(error.clone()));
            }
            {
                let mut status = runtime.lock().expect("model status poisoned");
                if status.fallback.is_none()
                    && let Some(reason) = fallback
                {
                    tracing::warn!(reason, "local embedding is falling back to CPU");
                }
                status.fallback = fallback;
                match slot.model.as_ref().unwrap() {
                    Ok(loaded) => {
                        status.state = "ready";
                        status.backend = Some(loaded.backend);
                        status.error = None;
                        if status.loaded_identity.as_ref() != Some(&loaded.identity) {
                            status.loaded_identity = Some(loaded.identity.clone());
                            status
                                .backend_identities
                                .clone_from(&loaded.backend_identities);
                            status.loaded_chunker = Some(loaded.chunker.clone());
                        }
                        if !probing && status.loaded_identity != status.active_identity {
                            result = Err(awaiting_activation());
                        }
                    }
                    Err(error) => status.failed(error),
                }
            }
            slot.last_used = Some(clock.now());
            drop(slot);
            activity.notify_one();
            result
        })
        .await
        .map_err(|_| unavailable("local model worker failed"))?
    }
}

struct Loaded {
    chunker: Arc<DocumentChunker>,
    model: Model,
    identity: String,
    backend_identities: Vec<String>,
    backend: &'static str,
}

// Keep only the tokenizer and limit for cached recall after the model unloads.
pub(crate) struct DocumentChunker {
    tokenizer: Tokenizer,
    cap: usize,
}

const INFERENCE_FAILED: &str = "local model inference failed";

fn awaiting_activation() -> Failure {
    Failure::new(
        "reembedding",
        "waiting for the local model generation to activate",
        true,
    )
}

pub(crate) unsafe fn configure_cpu_threads(configured: Option<usize>) {
    let threads = configured.unwrap_or_else(|| {
        std::thread::available_parallelism().map_or(1, |count| count.get().min(2))
    });
    // FastEmbed enables the tokenizer's separate pool, which does not read Rayon settings.
    tokenizers::parallelism::set_max_threads(threads);
    let threads = threads.to_string();
    // SAFETY: the caller configures the CLI before starting the runtime or native pools.
    unsafe {
        std::env::set_var("RAYON_NUM_THREADS", &threads);
        std::env::set_var("CANDLE_NUM_THREADS", &threads);
    }
}

enum Model {
    Bert(Box<bert::Model>),
    Gemma(Box<gemma::Model>),
    Qwen(Box<Qwen3TextEmbedding>),
}

impl Loaded {
    fn prepare(
        root: &Path,
        config: &EmbeddingConfig,
        settings: &Settings,
        fallback: &mut Option<&'static str>,
    ) -> EmbedResult<Self> {
        #[cfg(feature = "test-hooks")]
        {
            tracing::info!("test local model preparation started");
            if *fallback == Some("accelerator inference failed")
                && std::env::var_os("MEMI_TEST_EMBEDDING_CPU_FAILURE").is_some()
            {
                return Err(unavailable("CPU could not load or probe this model"));
            }
            if let Ok(expected) = std::env::var("MEMI_TEST_EMBEDDING_EXPECT_CPU_THREADS") {
                let expected: usize = expected.parse().expect("test thread count");
                let lanes = std::sync::atomic::AtomicUsize::new(0);
                candle_core::utils::barrier_pool().execute(|_| {
                    lanes.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                });
                if candle_core::utils::get_num_threads() != expected
                    || lanes.into_inner() != expected
                    || tokenizers::parallelism::max_threads() != expected
                {
                    return Err(unavailable("incorrect native CPU thread limit"));
                }
            }
        }
        let assets = Assets::open(root, config, &settings.model)?;
        let bad_tokenizer = "invalid tokenizer.json; check embedding.tokenizer";
        let mut definition: serde_json::Map<String, serde_json::Value> =
            read_json(&assets.tokenizer, bad_tokenizer)?;
        definition.insert("padding".into(), serde_json::Value::Null);
        definition.insert("truncation".into(), serde_json::Value::Null);
        let bytes = serde_json::to_vec(&definition).map_err(|_| unavailable(bad_tokenizer))?;
        let tokenizer = tokenizers::from_bytes(bytes).map_err(|_| unavailable(bad_tokenizer))?;
        let digest = assets.digest()?;
        let prepare = |device: &Device, accelerator| {
            let loaded = Self::load(
                &assets,
                &tokenizer,
                &digest,
                device,
                config,
                settings,
                accelerator,
            )?;
            let probe = loaded
                .embed(&[settings.local_probe()], accelerator)?
                .pop()
                .ok_or_else(|| unavailable("local model probe returned no vector"))?;
            let dims = settings.dims.unwrap_or(probe.len());
            settings.normalize(probe, dims).map_err(|error| {
                if error.code == "dimension_mismatch" {
                    unavailable(error.message)
                } else {
                    unavailable("local model probe returned an invalid vector")
                }
            })?;
            Ok(loaded)
        };
        if fallback.is_none() && config.device.as_deref() != Some("cpu") {
            #[cfg(feature = "test-hooks")]
            if std::env::var_os("MEMI_TEST_EMBEDDING_DEVICE_FAILURE").as_deref()
                == Some(std::ffi::OsStr::new("runtime"))
            {
                // Exercise accelerator state transitions without an accelerator in offline tests.
                let mut loaded = prepare(&Device::Cpu, None)?;
                loaded.backend = "cuda";
                loaded.identity = fingerprint(&["test accelerator".into(), loaded.identity]);
                return Ok(loaded);
            }
            #[cfg(feature = "test-hooks")]
            let simulate_metal = matches!(
                std::env::var("MEMI_TEST_EMBEDDING_DEVICE_FAILURE").as_deref(),
                Ok("load" | "probe")
            );
            #[cfg(not(feature = "test-hooks"))]
            let simulate_metal = false;
            let device = if simulate_metal {
                Ok(Some(Device::Cpu))
            } else {
                gpu()
            };
            let accelerator_expected = cfg!(any(feature = "cuda", feature = "metal"));
            #[cfg(feature = "test-hooks")]
            let accelerator_expected = accelerator_expected
                || std::env::var_os("MEMI_TEST_EMBEDDING_DEVICE_FAILURE")
                    .is_some_and(|failure| failure == "unavailable");
            match device {
                Ok(Some(device)) => {
                    let backend = if device.is_cuda() { "cuda" } else { "metal" };
                    if let Ok(loaded) = prepare(&device, Some(backend)) {
                        return Ok(loaded);
                    }
                    *fallback = Some("accelerator could not load or probe this model");
                }
                Ok(None) if accelerator_expected => {
                    *fallback = Some("accelerator backend is unavailable on this platform")
                }
                Err(reason) => *fallback = Some(reason),
                Ok(None) => {}
            }
        }
        prepare(&Device::Cpu, None)
    }

    fn load(
        assets: &Assets,
        tokenizer: &Tokenizer,
        digest: &str,
        device: &Device,
        config: &EmbeddingConfig,
        settings: &Settings,
        accelerator: Option<&'static str>,
    ) -> EmbedResult<Self> {
        let backend = if device.is_cuda() {
            "cuda"
        } else if device.is_metal() {
            "metal"
        } else {
            "cpu"
        };
        let (model, capacity) = assets.load(tokenizer, device, accelerator)?;
        let cap = config.max_tokens.unwrap_or(capacity);
        if cap == 0 || cap > capacity {
            return Err(unavailable(format!(
                "embedding.max_tokens must be within the model capacity of {capacity}"
            )));
        }
        // v5 makes the boundaries independent of other records in the batch.
        let identity_for = |backend: &str| {
            let version = if backend == "cuda" && matches!(&model, Model::Bert(_) | Model::Gemma(_))
            {
                "fastembed-candle-0.11.0/local-v6"
            } else {
                "fastembed-candle-0.11.0/local-v5"
            };
            fingerprint(&[
                version.into(),
                backend.into(),
                settings.model.clone(),
                config.file.clone().unwrap_or_default(),
                config.tokenizer.as_ref().unwrap_or(&settings.model).clone(),
                digest.into(),
                settings.dims.map(|d| d.to_string()).unwrap_or_default(),
                settings.query_template.clone(),
                settings.document_template.clone(),
                settings.chunk_chars.to_string(),
                cap.to_string(),
                "l2".into(),
            ])
        };
        let identity = identity_for(backend);
        let backend_identities: Vec<_> = ["cpu", "cuda", "metal"]
            .into_iter()
            .map(identity_for)
            .collect();
        #[cfg(feature = "test-hooks")]
        let backend_identities = if std::env::var_os("MEMI_TEST_EMBEDDING_DEVICE_FAILURE")
            .as_deref()
            == Some(std::ffi::OsStr::new("runtime"))
        {
            let mut ids = backend_identities;
            ids.push(fingerprint(&[
                "test accelerator".into(),
                identity_for("cpu"),
            ]));
            ids
        } else {
            backend_identities
        };
        Ok(Self {
            chunker: Arc::new(DocumentChunker {
                tokenizer: tokenizer.clone(),
                cap,
            }),
            model,
            identity,
            backend_identities,
            backend,
        })
    }

    fn embed(
        &self,
        inputs: &[String],
        accelerator_probe: Option<&'static str>,
    ) -> EmbedResult<Vec<Vec<f32>>> {
        let encodings = self.chunker.encode(inputs)?;
        for input in &encodings {
            if !self.chunker.fits(input) {
                return Err(oversized_input());
            }
        }
        let run = || match &self.model {
            Model::Bert(model) => encodings
                .iter()
                .map(|input| model.embed(input.ids()))
                .collect(),
            Model::Gemma(model) => encodings
                .iter()
                .map(|input| model.embed(input.ids()))
                .collect(),
            Model::Qwen(model) => model.embed(inputs),
        };
        let result = || {
            #[cfg(feature = "test-hooks")]
            test_accelerator_error(accelerator_probe, "probe")?;
            run()
        };
        result().map_err(|error| {
            log_accelerator_error(accelerator_probe, "probe", &error);
            unavailable(INFERENCE_FAILED)
        })
    }
}

impl DocumentChunker {
    // A body adjacent to the title can merge into its final token.
    fn check_overheads(&self, overheads: &[String]) -> EmbedResult<()> {
        if !overheads.is_empty()
            && self
                .encode(overheads)?
                .iter()
                .any(|e| e.ids().len() >= self.cap)
        {
            return Err(oversized_input());
        }
        Ok(())
    }

    pub(crate) fn document_chunks<'a>(
        &self,
        settings: &Settings,
        text: &'a str,
        title: Option<&str>,
        size: usize,
    ) -> EmbedResult<super::Chunks<'a>> {
        let original = super::chunk(text, size);
        let render = |body| settings.document(title, body);
        self.check_overheads(&[render("")])?;
        // Another record in an indexing batch can trigger the resize path. Keep the
        // original boundaries whenever this record's inputs all fit on their own.
        let rendered: Vec<_> = original.parts.iter().map(|part| render(part)).collect();
        if self.encode(&rendered)?.iter().all(|input| self.fits(input)) {
            return Ok(original);
        }
        let text = if let Some(last) = original.parts.last().filter(|_| original.truncated) {
            // Do not consider text beyond the character chunker's hashed input.
            let end = last.as_ptr() as usize - text.as_ptr() as usize + last.len();
            &text[..end]
        } else {
            text
        };
        let mut chunks = super::chunk_with_limit(text, size, |offsets, start, end| {
            let fits = |end: usize| {
                let encoded = self.encode(&[render(&text[offsets[start]..offsets[end]])])?;
                Ok(self.fits(&encoded[0]))
            };
            if fits(end)? {
                return Ok(end);
            }
            // Only choose ends that have actually been tokenized and fit. An offset is a
            // Unicode character boundary, including when a single word spans multiple chunks.
            let mut good = start;
            let mut bad = end;
            while bad - good > 1 {
                let mid = good + (bad - good) / 2;
                if fits(mid)? {
                    good = mid;
                } else {
                    bad = mid;
                }
            }
            if good == start {
                Err(oversized_input())
            } else {
                Ok(good)
            }
        })?;
        chunks.truncated |= original.truncated;
        Ok(chunks)
    }

    fn fits(&self, input: &tokenizers::Encoding) -> bool {
        (1..=self.cap).contains(&input.ids().len())
    }

    fn encode(&self, inputs: &[String]) -> EmbedResult<Vec<tokenizers::Encoding>> {
        let mut options = EncodeOptions::default();
        options.padding = Override::Off;
        options.truncation = Override::Off;
        self.tokenizer
            .encode(
                inputs.iter().map(String::as_str).collect::<Vec<_>>(),
                &options,
            )
            .wait()
            .map_err(|_| unavailable("local tokenizer rejected an input"))
    }
}

fn gpu() -> std::result::Result<Option<Device>, &'static str> {
    #[cfg(feature = "test-hooks")]
    if let Some(failure) = std::env::var_os("MEMI_TEST_EMBEDDING_DEVICE_FAILURE") {
        if failure == "unavailable" {
            return Ok(None);
        }
        return Err("accelerator initialization failed");
    }
    #[cfg(all(feature = "cuda", target_os = "linux", target_arch = "x86_64"))]
    // A resident model moves between blocking workers; use a stream that is not
    // implicitly selected by the calling thread, including when freeing tensors.
    return Device::new_cuda_with_stream(0)
        .map(Some)
        .map_err(|_| "CUDA initialization failed");
    #[cfg(all(feature = "metal", target_os = "macos", target_arch = "aarch64"))]
    return Device::new_metal(0)
        .map(Some)
        .map_err(|_| "Metal initialization failed");
    #[cfg(not(any(
        all(feature = "cuda", target_os = "linux", target_arch = "x86_64"),
        all(feature = "metal", target_os = "macos", target_arch = "aarch64"),
    )))]
    Ok(None)
}

struct Assets {
    tokenizer: PathBuf,
    weights: Vec<PathBuf>,
    config: Option<PathBuf>,
    index: Option<PathBuf>,
    pooling: Option<PathBuf>,
    selection: Selection,
}

enum Selection {
    Bert(bert::Config),
    Gemma(Box<EmbeddingGemma2Config>),
    Qwen(Box<Qwen3Config>),
    Gguf(String),
}

#[derive(Deserialize)]
struct WeightIndex {
    weight_map: std::collections::BTreeMap<String, String>,
}

impl WeightIndex {
    fn shards(&self) -> EmbedResult<std::collections::BTreeSet<&str>> {
        let names = self
            .weight_map
            .values()
            .map(String::as_str)
            .collect::<std::collections::BTreeSet<_>>();
        if names.is_empty()
            || names
                .iter()
                .any(|name| !safe_asset_path(name) || !name.ends_with(".safetensors"))
        {
            return Err(unavailable(
                "invalid shards in model.safetensors.index.json",
            ));
        }
        Ok(names)
    }
}

impl Assets {
    fn open(root: &Path, config: &EmbeddingConfig, model: &str) -> EmbedResult<Self> {
        let tokenizer = asset(root, config.tokenizer.as_deref().unwrap_or(model), "tokenizer.json")
            .map_err(|_| unavailable("tokenizer.json is missing or unsafe; prepare the cache or set embedding.tokenizer to its repository"))?;
        if let Some(file) = &config.file {
            return Ok(Self {
                tokenizer,
                weights: vec![asset(root, model, file)?],
                config: None,
                index: None,
                pooling: None,
                selection: Selection::Gguf(file.clone()),
            });
        }
        let cfg = asset(root, model, "config.json")?;
        let bytes = fs::read(&cfg).map_err(|_| unavailable("could not read cached config.json"))?;
        let parsed: serde_json::Value = serde_json::from_slice(&bytes)
            .map_err(|_| unavailable("invalid cached config.json"))?;
        let pooling = match root.join(model).join("1_Pooling").symlink_metadata() {
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            _ => Some(asset(root, model, "1_Pooling/config.json")?),
        };
        let selection = match parsed["model_type"].as_str() {
            Some("bert") => {
                if let Some(path) = &pooling {
                    check_pooling(path, "pooling_mode_cls_token")?;
                } else if model != "BAAI/bge-small-en-v1.5" {
                    return Err(unavailable(
                        "BERT pooling is ambiguous: missing 1_Pooling/config.json",
                    ));
                }
                let cfg = serde_json::from_value(parsed)
                    .map_err(|_| unavailable("invalid BERT config.json"))?;
                Selection::Bert(cfg)
            }
            Some("embedding_gemma2") => {
                let cfg = serde_json::from_value(parsed)
                    .map_err(|_| unavailable("invalid EmbeddingGemma 2 config.json"))?;
                if let Some(path) = &pooling {
                    check_pooling(path, "pooling_mode_mean_tokens")?;
                }
                Selection::Gemma(Box::new(cfg))
            }
            Some("qwen3") => {
                let cfg = serde_json::from_value(parsed)
                    .map_err(|_| unavailable("invalid Qwen3 config.json"))?;
                if let Some(path) = &pooling {
                    check_pooling(path, "pooling_mode_lasttoken")?;
                }
                Selection::Qwen(Box::new(cfg))
            }
            _ => {
                return Err(unavailable(
                    "unsupported architecture in embedding.model config.json",
                ));
            }
        };
        let single = "model.safetensors";
        let (weights, index) = if let Ok(path) = asset(root, model, single) {
            (vec![path], None)
        } else {
            let index = asset(root, model, "model.safetensors.index.json")
                .map_err(|_| unavailable("missing or unsafe model.safetensors and model.safetensors.index.json; prepare the model cache"))?;
            let manifest: WeightIndex = read_json(&index, "invalid model.safetensors.index.json")?;
            let weights = manifest
                .shards()?
                .into_iter()
                .map(|name| asset(root, model, name))
                .collect::<EmbedResult<_>>()?;
            (weights, Some(index))
        };
        Ok(Self {
            tokenizer,
            weights,
            config: Some(cfg),
            index,
            pooling,
            selection,
        })
    }

    fn load(
        &self,
        tokenizer: &Tokenizer,
        device: &Device,
        accelerator: Option<&'static str>,
    ) -> EmbedResult<(Model, usize)> {
        let failed = |error, message| {
            log_accelerator_error(accelerator, "load", &error);
            unavailable(message)
        };
        let vb = || {
            let weights = || {
                #[cfg(feature = "test-hooks")]
                test_accelerator_error(accelerator, "load")?;
                // Candle maps these read-only files. Published files must not be modified in place.
                unsafe { VarBuilder::from_mmaped_safetensors(&self.weights, DType::F32, device) }
            };
            weights()
                .map_err(|error| failed(error, "invalid cached safetensors for embedding.model"))
        };
        match &self.selection {
            Selection::Bert(config) => {
                let capacity = config.max_position_embeddings;
                let model = bert::Model::load(config.clone(), vb()?).map_err(|error| {
                    failed(
                        error,
                        "unsupported BERT checkpoint or incompatible cached weights",
                    )
                })?;
                Ok((Model::Bert(Box::new(model)), capacity))
            }
            Selection::Gemma(config) => {
                let capacity = config.text().max_position_embeddings.min(8192);
                let model = gemma::Model::load(config, vb()?).map_err(|error| {
                    failed(
                        error,
                        "unsupported EmbeddingGemma 2 checkpoint or incompatible cached weights",
                    )
                })?;
                Ok((Model::Gemma(Box::new(model)), capacity))
            }
            Selection::Qwen(config) => {
                let capacity = config.max_position_embeddings;
                let vb = vb()?;
                let vb = if vb.contains_tensor("model.embed_tokens.weight") {
                    vb.pp("model")
                } else {
                    vb
                };
                let model = Qwen3Model::new(*config.clone(), vb).map_err(|error| {
                    failed(
                        error,
                        "unsupported Qwen3 checkpoint or incompatible cached weights",
                    )
                })?;
                Ok((
                    Model::Qwen(Box::new(Qwen3TextEmbedding::new(model, tokenizer.clone()))),
                    capacity,
                ))
            }
            Selection::Gguf(name) => {
                let bad = |error| {
                    log_accelerator_error(accelerator, "load", &error);
                    unavailable(format!(
                        "unsupported Qwen3 checkpoint in embedding.file {name}"
                    ))
                };
                let mut file = File::open(&self.weights[0])
                    .map_err(|_| unavailable("could not open embedding.file"))?;
                let content = gguf_file::Content::read(&mut file).map_err(bad)?;
                let model = Qwen3Model::from_gguf(&content, &mut file, device).map_err(bad)?;
                let capacity = model.config().max_position_embeddings;
                Ok((
                    Model::Qwen(Box::new(Qwen3TextEmbedding::new(model, tokenizer.clone()))),
                    capacity,
                ))
            }
        }
    }

    fn digest(&self) -> EmbedResult<String> {
        let mut digests = Vec::new();
        for path in [&self.tokenizer]
            .into_iter()
            .chain(self.config.iter())
            .chain(self.pooling.iter())
            .chain(self.index.iter())
            .chain(&self.weights)
        {
            let read_failed = |_| unavailable("could not read cached model assets");
            let mut reader = BufReader::new(File::open(path).map_err(read_failed)?);
            let mut hash = Sha256::new();
            io::copy(&mut reader, &mut hash).map_err(read_failed)?;
            digests.push(format!("{:x}", hash.finalize()));
        }
        Ok(fingerprint(&digests))
    }
}

fn asset(root: &Path, repo: &str, name: &str) -> EmbedResult<PathBuf> {
    if !safe_asset_path(repo) || !safe_asset_path(name) {
        return Err(unavailable("unsafe repository asset path"));
    }
    let mut path = root.to_path_buf();
    for component in std::iter::once("")
        .chain(repo.split('/'))
        .chain(name.split('/'))
    {
        if !component.is_empty() {
            path.push(component);
        }
        let meta = fs::symlink_metadata(&path).map_err(|_| {
            unavailable(format!(
                "missing cached asset {name}; prepare the model cache"
            ))
        })?;
        if meta.is_symlink() || !(meta.is_dir() || meta.is_file()) {
            return Err(unavailable(format!("unsafe cached asset {name}")));
        }
    }
    if !path.is_file() {
        return Err(unavailable(format!(
            "missing cached asset {name}; prepare the model cache"
        )));
    }
    Ok(path)
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path, message: &'static str) -> EmbedResult<T> {
    let mut file = BufReader::new(File::open(path).map_err(|_| unavailable(message))?);
    serde_json::from_reader(&mut file).map_err(|_| unavailable(message))
}

fn check_pooling(path: &Path, expected: &str) -> EmbedResult<()> {
    let settings: serde_json::Map<String, serde_json::Value> =
        read_json(path, "invalid embedding.model pooling metadata")?;
    let named = match expected {
        "pooling_mode_cls_token" => "cls",
        "pooling_mode_mean_tokens" => "mean",
        "pooling_mode_lasttoken" => "lasttoken",
        _ => unreachable!("known pooling mode"),
    };
    let mode_matches = match settings.get("pooling_mode") {
        Some(mode) => {
            mode.as_str() == Some(named) && settings.get(expected).is_none_or(|value| value == true)
        }
        None => settings.get(expected).is_some_and(|value| value == true),
    };
    if !mode_matches
        || settings.iter().any(|(key, value)| {
            key.starts_with("pooling_mode_") && key != expected && value != false
        })
    {
        return Err(unavailable(format!(
            "unsupported embedding.model pooling: expected {expected}"
        )));
    }
    Ok(())
}

fn oversized_input() -> Failure {
    Failure::new(
        "input_too_large",
        "formatted input does not fit the local model",
        false,
    )
}

fn log_accelerator_error(backend: Option<&str>, stage: &str, error: &candle_core::Error) {
    let Some(backend) = backend else { return };
    use candle_core::Error;
    // Never format an engine error. Paths, tensor names and free-form messages can
    // contain private data. Strip context wrappers and emit only fixed descriptions.
    let mut cause = error;
    let detail = loop {
        break match cause {
            Error::WithPath { inner, .. }
            | Error::WithBacktrace { inner, .. }
            | Error::Context { inner, .. } => {
                cause = inner;
                continue;
            }
            // Candle's default custom-op implementation returns MetalError::Message.
            Error::Metal(candle_core::MetalError::Message(message)) | Error::Msg(message)
                if message == "no metal implementation for qk-norm-rope" =>
            {
                "no metal implementation for qk-norm-rope"
            }
            Error::CannotFindTensor { .. } => "checkpoint tensor not found",
            Error::SafeTensor(_) => "safetensors error",
            Error::Io(_) => "engine I/O error",
            Error::Cuda(_) => "CUDA driver or kernel error",
            Error::Metal(_) => "Metal driver or kernel error",
            Error::NotCompiledWithCudaSupport => "Candle built without CUDA support",
            Error::NotCompiledWithMetalSupport => "Candle built without Metal support",
            Error::UnexpectedShape { .. }
            | Error::UnexpectedNumberOfDims { .. }
            | Error::ShapeMismatch { .. }
            | Error::ShapeMismatchBinaryOp { .. } => "tensor shape mismatch",
            Error::UnexpectedDType { .. }
            | Error::UnsupportedDTypeForOp(..)
            | Error::DTypeMismatchBinaryOp { .. } => "unsupported or incompatible tensor dtype",
            _ => "unclassified Candle error (details withheld)",
        };
    };
    tracing::warn!(
        backend,
        stage,
        detail,
        "local embedding accelerator engine error"
    );
}

#[cfg(feature = "test-hooks")]
fn test_accelerator_error(backend: Option<&str>, stage: &str) -> candle_core::Result<()> {
    if backend != Some("metal")
        || std::env::var("MEMI_TEST_EMBEDDING_DEVICE_FAILURE").as_deref() != Ok(stage)
    {
        return Ok(());
    }
    let payload = std::env::var("MEMI_TEST_EMBEDDING_ENGINE_PAYLOAD").unwrap_or_default();
    if stage == "load" {
        Err(candle_core::Error::CannotFindTensor { path: payload })
    } else {
        Err(
            candle_core::Error::Metal("no metal implementation for qk-norm-rope".to_owned().into())
                .context(payload),
        )
    }
}

fn unavailable(message: impl Into<String>) -> Failure {
    Failure::new("model_unavailable", message, true)
}
