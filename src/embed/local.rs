//! Local inference consumes explicit file paths. No loader in this module can fetch assets.

mod cache;
pub(super) mod llama;

use std::{
    fs::{self, File},
    io::{self, BufReader},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::{Arc, Mutex as StatusLock},
    time::{Duration, Instant, SystemTime},
};

use sha2::{Digest, Sha256};
use tokio::sync::{Mutex, Notify};

use super::{EmbedResult, Failure, LocalExecution, Settings, fingerprint};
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
    metadata: Option<GgufMetadata>,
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
    loaded: Option<LocalExecution>,
    backend_identities: Vec<String>,
    active: Option<LocalExecution>,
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
            loaded: None,
            backend_identities: Vec::new(),
            active: None,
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
        self.loaded = None;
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
            device_name: runtime
                .backend
                .and_then(|_| runtime.loaded.as_ref()?.device_name.clone()),
            fallback_reason: runtime.fallback,
            error: runtime.error.clone(),
        }
    }

    pub fn execution(&self) -> Option<LocalExecution> {
        self.runtime
            .lock()
            .expect("model status poisoned")
            .loaded
            .clone()
    }

    pub fn comparison_chunker(&self, prior: &str) -> Option<Arc<DocumentChunker>> {
        let runtime = self.runtime.lock().expect("model status poisoned");
        if !runtime.backend_identities.iter().any(|id| id == prior) {
            return None;
        }
        runtime.loaded_chunker.clone()
    }

    pub fn needs_activation(&self) -> bool {
        let runtime = self.runtime.lock().expect("model status poisoned");
        runtime.loaded != runtime.active
    }

    pub fn activate(&self, execution: LocalExecution) {
        let mut runtime = self.runtime.lock().expect("model status poisoned");
        runtime.active_chunker = if runtime.loaded.as_ref() == Some(&execution) {
            runtime.loaded_chunker.clone()
        } else {
            None
        };
        runtime.active = Some(execution);
    }

    pub fn chunker(&self, identity: &str) -> Option<Arc<DocumentChunker>> {
        let runtime = self.runtime.lock().expect("model status poisoned");
        if runtime
            .active
            .as_ref()
            .is_some_and(|active| active.identity == identity)
        {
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
                let cached = slot.metadata.take();
                let prepared = Loaded::prepare(source, &config, &settings, &mut fallback, cached)
                    .and_then(|(loaded, mut metadata)| {
                        if let Some(dir) = staged {
                            let relative = metadata.path.strip_prefix(dir.path()).unwrap();
                            let published = root.join(relative);
                            fs::rename(dir.path(), &root).map_err(|_| {
                                unavailable("could not publish the model cache snapshot")
                            })?;
                            metadata.path = published;
                        }
                        slot.metadata = Some(metadata);
                        Ok(loaded)
                    });
                slot.model = Some(prepared);
            }
            let mut result = slot
                .model
                .as_ref()
                .unwrap()
                .as_ref()
                .map_err(Clone::clone)
                .and_then(|loaded| {
                    #[cfg(feature = "test-hooks")]
                    if loaded.backend == "vulkan"
                        && std::env::var_os("MEMI_TEST_EMBEDDING_DEVICE_FAILURE").as_deref()
                            == Some(std::ffi::OsStr::new("runtime"))
                        && inputs
                            .first()
                            .is_some_and(|input| input == "fallback invoice")
                    {
                        return Err(unavailable(INFERENCE_FAILED));
                    }
                    loaded.chunker.check_overheads(&overheads)?;
                    loaded.embed(&inputs)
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
                let cached = slot.metadata.take();
                let prepared = Loaded::prepare(&root, &config, &settings, &mut fallback, cached)
                    .map(|(loaded, metadata)| {
                        slot.metadata = Some(metadata);
                        loaded
                    });
                slot.model = Some(prepared);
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
                        if status.loaded.as_ref() != Some(&loaded.execution) {
                            status.loaded = Some(loaded.execution.clone());
                            status
                                .backend_identities
                                .clone_from(&loaded.backend_identities);
                            status.loaded_chunker = Some(loaded.chunker.clone());
                        }
                        if !probing && status.loaded != status.active {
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
    inference: llama::Inference,
    execution: LocalExecution,
    backend_identities: Vec<String>,
    backend: &'static str,
}

// Keep only the tokenizer and limit for cached recall after the model unloads.
pub(crate) struct DocumentChunker {
    tokenizer: llama::Model,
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

#[derive(Debug, PartialEq, Eq)]
struct FileStamp {
    size: u64,
    modified: SystemTime,
    device: u64,
    inode: u64,
}

impl FileStamp {
    fn new(metadata: fs::Metadata) -> EmbedResult<Self> {
        Ok(Self {
            size: metadata.len(),
            modified: metadata
                .modified()
                .map_err(|_| unavailable("could not stat cached GGUF"))?,
            device: metadata.dev(),
            inode: metadata.ino(),
        })
    }

    fn at(path: &Path) -> EmbedResult<Self> {
        let metadata =
            fs::symlink_metadata(path).map_err(|_| unavailable("could not stat cached GGUF"))?;
        if !metadata.is_file() {
            return Err(unavailable("unsafe cached GGUF"));
        }
        Self::new(metadata)
    }
}

struct GgufMetadata {
    path: PathBuf,
    stamp: FileStamp,
    digest: String,
    chunker: Arc<DocumentChunker>,
}

impl GgufMetadata {
    fn read(
        path: PathBuf,
        stamp: FileStamp,
        cpu: &llama::Device,
        config: &EmbeddingConfig,
    ) -> EmbedResult<Self> {
        tracing::debug!("reading GGUF metadata and digest");
        let file = File::open(&path).map_err(|_| unavailable("could not read cached GGUF"))?;
        if FileStamp::new(
            file.metadata()
                .map_err(|_| unavailable("could not stat cached GGUF"))?,
        )? != stamp
        {
            return Err(unavailable("cached GGUF changed during preparation"));
        }
        let mut reader = BufReader::new(file);
        let mut hash = Sha256::new();
        io::copy(&mut reader, &mut hash).map_err(|_| unavailable("could not read cached GGUF"))?;
        let digest = format!("{:x}", hash.finalize());
        llama::Model::check_file(&path).map_err(unavailable)?;
        // A vocabulary-only handle holds no weights and can outlive idle unload.
        let tokenizer = llama::Model::load(&path, cpu, true).map_err(unavailable)?;
        let capacity = tokenizer.capacity();
        let cap = config.max_tokens.unwrap_or(capacity);
        if cap == 0 || cap > capacity {
            return Err(unavailable(format!(
                "embedding.max_tokens must be within the model capacity of {capacity}"
            )));
        }
        let chunker = Arc::new(DocumentChunker { tokenizer, cap });
        Ok(Self {
            path,
            stamp,
            digest,
            chunker,
        })
    }
}

impl Loaded {
    fn prepare(
        root: &Path,
        config: &EmbeddingConfig,
        settings: &Settings,
        fallback: &mut Option<&'static str>,
        cached: Option<GgufMetadata>,
    ) -> EmbedResult<(Self, GgufMetadata)> {
        #[cfg(feature = "test-hooks")]
        tracing::info!("test local model preparation started");
        #[cfg(feature = "test-hooks")]
        if *fallback == Some("accelerator inference failed")
            && std::env::var_os("MEMI_TEST_EMBEDDING_CPU_FAILURE").is_some()
        {
            return Err(unavailable("CPU could not load or probe this model"));
        }
        let path = asset(root, &settings.model, config.file_name())?;
        let stamp = FileStamp::at(&path)?;
        let cpu = llama::Device::select(false)
            .map_err(unavailable)?
            .ok_or_else(|| unavailable("no llama.cpp CPU device"))?;
        let metadata = match cached {
            Some(metadata) if metadata.path == path && metadata.stamp == stamp => metadata,
            _ => GgufMetadata::read(path, stamp, &cpu, config)?,
        };
        let loaded = Self::load(&metadata, &cpu, config, settings, fallback)?;
        if FileStamp::at(&metadata.path)? != metadata.stamp {
            return Err(unavailable("cached GGUF changed during preparation"));
        }
        Ok((loaded, metadata))
    }

    fn load(
        metadata: &GgufMetadata,
        cpu: &llama::Device,
        config: &EmbeddingConfig,
        settings: &Settings,
        fallback: &mut Option<&'static str>,
    ) -> EmbedResult<Self> {
        #[cfg(feature = "test-hooks")]
        let fault = std::env::var("MEMI_TEST_EMBEDDING_DEVICE_FAILURE").ok();
        #[cfg(not(feature = "test-hooks"))]
        let fault: Option<String> = None;
        let threads = config.cpu_threads.unwrap_or_else(|| {
            std::thread::available_parallelism().map_or(1, |count| count.get().min(2))
        });
        let threads = i32::try_from(threads)
            .map_err(|_| unavailable("embedding.cpu_threads exceeds llama.cpp's thread range"))?;
        let prepare = |device: &llama::Device, backend: &'static str| {
            let diagnostic = |stage, error: Failure| {
                if backend != "cpu" {
                    tracing::debug!(backend, stage, reason = %error.message, "local embedding accelerator engine error");
                }
                error
            };
            let model = if backend != "cpu" && fault.as_deref() == Some("load") {
                Err(unavailable("accelerator could not load this model"))
            } else {
                llama::Model::load(&metadata.path, device, false).map_err(unavailable)
            }
            .map_err(|error| diagnostic("load", error))?;
            let identity_for = |backend: &str| {
                fingerprint(&[
                    "llama.cpp/6edb00f/local-v1".into(),
                    backend.into(),
                    settings.model.clone(),
                    config.file_name().into(),
                    metadata.digest.clone(),
                    model.pooling().into(),
                    settings.dims.map(|d| d.to_string()).unwrap_or_default(),
                    settings.query_template.clone(),
                    settings.document_template.clone(),
                    settings.chunk_chars.to_string(),
                    metadata.chunker.cap.to_string(),
                    "l2".into(),
                ])
            };
            let device_name = (backend != "cpu").then(|| device.description().to_owned());
            #[cfg(feature = "test-hooks")]
            let device_name = if backend == "vulkan" && fault.as_deref() == Some("runtime") {
                Some(
                    std::env::var("MEMI_TEST_EMBEDDING_DEVICE_NAME")
                        .unwrap_or_else(|_| "Test Vulkan device".into()),
                )
            } else {
                device_name
            };
            let execution = LocalExecution {
                identity: identity_for(backend),
                device_name: device_name.filter(|name| !name.is_empty()),
            };
            let backend_identities = ["cpu", "vulkan", "metal"]
                .into_iter()
                .map(identity_for)
                .collect();
            let loaded = Self {
                chunker: metadata.chunker.clone(),
                inference: llama::Inference::start(model, threads).map_err(unavailable)?,
                execution,
                backend_identities,
                backend,
            };
            if backend != "cpu" && fault.as_deref() == Some("probe") {
                return Err(diagnostic(
                    "probe",
                    unavailable("accelerator could not probe this model"),
                ));
            }
            let batch_size = if settings.adaptive_batch {
                if backend == "cpu" { 4 } else { 8 }
            } else {
                settings.batch_size
            };
            let probe_error = |error| diagnostic("probe", error);
            let search = loaded
                .embed(&[settings.local_probe()])
                .map_err(probe_error)?;
            let batch = loaded
                .embed(&vec![settings.document(None, "a"); batch_size])
                .map_err(probe_error)?;
            let dims = settings.dims.unwrap_or(search[0].len());
            for vector in search.into_iter().chain(batch) {
                settings
                    .normalize(vector, dims)
                    .map_err(|error| probe_error(unavailable(error.message)))?;
            }
            Ok(loaded)
        };
        if fallback.is_none() && config.device.as_deref() != Some("cpu") {
            if fault.as_deref() == Some("runtime") {
                return prepare(cpu, "vulkan");
            }
            if matches!(fault.as_deref(), Some("load" | "probe")) {
                return prepare(cpu, "vulkan").or_else(|_| {
                    *fallback = Some("accelerator could not load or probe this model");
                    prepare(cpu, "cpu")
                });
            }
            let selected = match fault.as_deref() {
                Some("init") => Err("accelerator initialization failed"),
                Some("unavailable") => Ok(None),
                _ => llama::Device::select(true),
            };
            match selected {
                Ok(Some(device)) => match prepare(&device, device.name) {
                    Ok(loaded) => return Ok(loaded),
                    Err(_) => {
                        *fallback = Some("accelerator could not load or probe this model");
                    }
                },
                Ok(None)
                    if llama::ACCELERATOR.is_some() || fault.as_deref() == Some("unavailable") =>
                {
                    *fallback = Some("accelerator backend is unavailable on this platform");
                }
                Ok(None) => {}
                Err(reason) => *fallback = Some(reason),
            }
        }
        prepare(cpu, "cpu")
    }

    fn embed(&self, inputs: &[String]) -> EmbedResult<Vec<Vec<f32>>> {
        let sequences = self.chunker.encode(inputs)?;
        if sequences.iter().any(|tokens| !self.chunker.fits(tokens)) {
            return Err(oversized_input());
        }
        self.inference.embed(sequences).map_err(|reason| {
            tracing::debug!(
                backend = self.backend,
                reason,
                "local embedding inference failed"
            );
            unavailable(INFERENCE_FAILED)
        })
    }
}

impl DocumentChunker {
    // A body adjacent to the title can merge into its final token.
    fn check_overheads(&self, overheads: &[String]) -> EmbedResult<()> {
        if !overheads.is_empty() && self.encode(overheads)?.iter().any(|e| e.len() >= self.cap) {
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

    fn fits(&self, input: &llama::Tokens) -> bool {
        (1..=self.cap).contains(&input.len())
    }

    fn encode(&self, inputs: &[String]) -> EmbedResult<Vec<llama::Tokens>> {
        inputs
            .iter()
            .map(|input| self.tokenizer.tokenize(input).map_err(unavailable))
            .collect()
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

fn oversized_input() -> Failure {
    Failure::new(
        "input_too_large",
        "formatted input does not fit the local model",
        false,
    )
}

fn unavailable(message: impl Into<String>) -> Failure {
    Failure::new("model_unavailable", message, true)
}
