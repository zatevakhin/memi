//! The llama.cpp boundary. Models own their weights; inference contexts borrow them.

use std::{
    num::NonZeroU32,
    path::Path,
    sync::{
        OnceLock,
        atomic::{AtomicU8, Ordering::Relaxed},
        mpsc,
    },
    thread::{self, JoinHandle},
};

use llama_cpp_2::{
    LlamaBackendDevice, LlamaBackendDeviceType as DeviceType,
    context::{
        LlamaContext,
        params::{LlamaContextParams, LlamaPoolingType},
    },
    list_llama_ggml_backend_devices,
    llama_backend::LlamaBackend,
    llama_batch::LlamaBatch,
    model::{LlamaModel, params::LlamaModelParams},
    token::LlamaToken,
};

use tracing::{Event, Level, Metadata, Subscriber, callsite::Callsite, field::Visit};
use tracing_subscriber::{EnvFilter, Layer, Registry, filter::filter_fn, layer, prelude::*};

pub(super) type Result<T> = std::result::Result<T, &'static str>;

// The pinned binding sends native logs to tracing but does not let callers
// change its level mapping. Match only its warning events, not memi warnings.
fn native_warning(meta: &Metadata<'_>) -> bool {
    *meta.level() == Level::WARN
        && meta.name() == "llama.cpp log event"
        && matches!(meta.target(), "llama.cpp" | "ggml")
}

pub(crate) fn log_subscriber(
    logger: impl Layer<Registry> + Send + Sync + 'static,
    filter: EnvFilter,
) -> impl Subscriber + Send + Sync {
    Registry::default()
        .with(
            logger
                .with_filter(filter_fn(|meta| !native_warning(meta)))
                .with_filter(filter),
        )
        .with(DemoteNativeWarnings.with_filter(filter_fn(native_warning)))
}

struct DemoteNativeWarnings;

impl<S: Subscriber> Layer<S> for DemoteNativeWarnings {
    fn on_event(&self, event: &Event<'_>, ctx: layer::Context<'_, S>) {
        let meta = match event.metadata().target() {
            "llama.cpp" => tracing::callsite! {
                name: "llama.cpp log event", kind: tracing::metadata::Kind::EVENT,
                target: "llama.cpp", level: Level::DEBUG, fields: message
            },
            "ggml" => tracing::callsite! {
                name: "llama.cpp log event", kind: tracing::metadata::Kind::EVENT,
                target: "ggml", level: Level::DEBUG, fields: message
            },
            _ => return,
        }
        .metadata();
        if !ctx.enabled(meta) {
            return;
        }
        struct Message(String);
        impl Visit for Message {
            fn record_debug(&mut self, _: &tracing::field::Field, value: &dyn std::fmt::Debug) {
                self.0 = format!("{value:?}");
            }
        }
        let mut message = Message(String::new());
        event.record(&mut message);
        let field = meta.fields().field("message").unwrap();
        let value = tracing::field::display(message.0);
        let fields = [(&field, Some(&value as &dyn tracing::field::Value))];
        ctx.event(&Event::new(meta, &meta.fields().value_set(&fields)));
    }
}

pub(super) const ACCELERATOR: Option<&str> = if cfg!(all(feature = "vulkan", target_os = "linux")) {
    Some("vulkan")
} else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
    Some("metal")
} else {
    None
};

#[test]
fn native_warnings_follow_debug_filter_without_changing_errors() {
    for (directive, expected) in [("info", false), ("info,llama.cpp=debug,ggml=debug", true)] {
        let output = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let writer = output.clone();
        let logger = tracing_subscriber::fmt::layer()
            .json()
            .with_writer(move || TestLog(writer.clone()));
        tracing::subscriber::with_default(
            log_subscriber(logger, EnvFilter::new(directive)),
            || {
                tracing::warn!(name: "llama.cpp log event", target: "llama.cpp", "native warning");
                tracing::warn!(name: "llama.cpp log event", target: "ggml", "ggml warning");
                tracing::error!(name: "llama.cpp log event", target: "llama.cpp", "native error");
                tracing::warn!("application warning");
            },
        );
        let output = output.lock().unwrap();
        let events: Vec<serde_json::Value> = std::str::from_utf8(&output)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        let emitted = |message, level| {
            events
                .iter()
                .any(|e| e["fields"]["message"] == message && e["level"] == level)
        };
        assert_eq!(events.len(), if expected { 4 } else { 2 }, "{events:?}");
        assert_eq!(emitted("native warning", "DEBUG"), expected);
        assert_eq!(emitted("ggml warning", "DEBUG"), expected);
        assert!(emitted("native error", "ERROR"));
        assert!(emitted("application warning", "WARN"));
    }

    struct TestLog(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);
    impl std::io::Write for TestLog {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
}

const NOT_STARTED: u8 = 0;
const STARTED: u8 = 1;
const CLOSED: u8 = 2;
static NATIVE: AtomicU8 = AtomicU8::new(NOT_STARTED);

pub(crate) fn native_started_at_shutdown() -> bool {
    // Close the first-entry gate atomically with the exit decision: detached
    // preparation may still be reading files and have yet to enter native code.
    NATIVE.compare_exchange(NOT_STARTED, CLOSED, Relaxed, Relaxed) == Err(STARTED)
}

fn start_native() -> Result<()> {
    if NATIVE.compare_exchange(NOT_STARTED, STARTED, Relaxed, Relaxed) == Err(CLOSED) {
        return Err("local embedding engine is shutting down");
    }
    Ok(())
}

#[cfg(feature = "test-hooks")]
fn hold_native_load() {
    extern "C" fn check_exit() {
        // Distinguish ordinary process teardown from bounded native-server exit.
        unsafe { libc::_exit(99) }
    }
    // SAFETY: this test daemon owns the callback for its entire lifetime.
    assert_eq!(unsafe { libc::atexit(check_exit) }, 0);
    tracing::info!("test native model load held");
    loop {
        std::thread::park();
    }
}

/// Must be called only at single-threaded process startup, before any ggml API.
pub(crate) unsafe fn configure_backend(cpu_only: bool) {
    // The static backend registry probes devices even with CPU-only model parameters.
    // SAFETY: the caller guarantees there are no other threads accessing the environment.
    if cpu_only {
        unsafe {
            match ACCELERATOR {
                Some("vulkan") => std::env::set_var("GGML_DISABLE_VULKAN", "1"),
                Some("metal") => std::env::set_var("GGML_METAL_DEVICES", "0"),
                _ => {}
            }
        }
    }
    // Metal registration itself calls setenv, even with zero devices. Run it
    // before starting threads; the cached Result is checked on model load.
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    let _ = backend();
}

fn backend() -> Result<&'static LlamaBackend> {
    start_native()?;
    static BACKEND: OnceLock<Result<LlamaBackend>> = OnceLock::new();
    BACKEND
        // This revision installs the tracing callback before initializing llama.cpp.
        .get_or_init(|| LlamaBackend::init().map_err(|_| "llama.cpp backend initialization failed"))
        .as_ref()
        .map_err(|&error| error)
}

pub(super) struct Device {
    inner: LlamaBackendDevice,
    pub name: &'static str,
}

impl Device {
    pub fn select(accelerator: bool) -> Result<Option<Self>> {
        let Some(name) = (if accelerator {
            ACCELERATOR
        } else {
            Some("cpu")
        }) else {
            return Ok(None);
        };
        let devices = list_llama_ggml_backend_devices(backend()?);
        Ok(Self::choose(&devices, name))
    }

    pub fn description(&self) -> &str {
        &self.inner.description
    }

    fn choose(devices: &[LlamaBackendDevice], name: &'static str) -> Option<Self> {
        let device = if name != "cpu" {
            // ggml_backend_metal_reg_get_name returns MTL in the pinned revision.
            let registry = if name == "metal" { "MTL" } else { name };
            [DeviceType::Gpu, DeviceType::IntegratedGpu]
                .into_iter()
                .find_map(|kind| {
                    devices
                        .iter()
                        .find(|d| d.device_type == kind && d.backend.eq_ignore_ascii_case(registry))
                })
        } else {
            devices.iter().find(|d| d.device_type == DeviceType::Cpu)
        };
        device.cloned().map(|inner| Self { inner, name })
    }
}

#[test]
fn selects_native_metal_and_prefers_discrete_vulkan() {
    let device = |index, backend: &str, device_type| LlamaBackendDevice {
        index,
        backend: backend.into(),
        device_type,
        name: String::new(),
        description: String::new(),
        memory_total: 0,
        memory_free: 0,
    };
    let devices = [
        device(0, "CPU", DeviceType::Cpu),
        device(1, "Vulkan", DeviceType::IntegratedGpu),
        device(2, "MTL", DeviceType::Gpu),
        device(3, "Vulkan", DeviceType::Gpu),
    ];
    let selected =
        |devices: &[_], name| Device::choose(devices, name).map(|d| (d.inner.index, d.name));
    assert_eq!(selected(&devices, "cpu"), Some((0, "cpu")));
    assert_eq!(selected(&devices, "vulkan"), Some((3, "vulkan")));
    assert_eq!(selected(&devices[..3], "vulkan"), Some((1, "vulkan")));
    assert_eq!(selected(&devices, "metal"), Some((2, "metal")));
}

pub(super) struct Model {
    inner: LlamaModel,
    pooling: LlamaPoolingType,
    capacity: usize,
    accelerator: bool,
    encoder: bool,
}

pub(super) struct Tokens(Vec<LlamaToken>);

struct Request {
    sequences: Vec<Tokens>,
    reply: mpsc::Sender<Result<Vec<Vec<f32>>>>,
}

pub(super) struct Inference {
    sender: Option<mpsc::SyncSender<Request>>,
    worker: Option<JoinHandle<()>>,
}

impl Inference {
    pub fn start(model: Model, threads: i32) -> Result<Self> {
        let (sender, receiver) = mpsc::sync_channel::<Request>(0);
        let worker = thread::Builder::new()
            .name("memi-llama".into())
            .spawn(move || {
                // The contexts borrow this thread's local model, and are destroyed first.
                let mut single = None;
                let mut batch = None;
                for request in receiver {
                    let cache = if request.sequences.len() == 1 {
                        &mut single
                    } else {
                        &mut batch
                    };
                    let _ = request
                        .reply
                        .send(model.embed(&request.sequences, threads, cache));
                }
            })
            .map_err(|_| "could not start llama.cpp embedding thread")?;
        Ok(Self {
            sender: Some(sender),
            worker: Some(worker),
        })
    }

    pub fn embed(&self, sequences: Vec<Tokens>) -> Result<Vec<Vec<f32>>> {
        let (reply, result) = mpsc::channel();
        self.sender
            .as_ref()
            .expect("inference sender lives until drop")
            .send(Request { sequences, reply })
            .map_err(|_| "llama.cpp embedding thread stopped")?;
        result
            .recv()
            .map_err(|_| "llama.cpp embedding thread stopped")?
    }
}

impl Drop for Inference {
    fn drop(&mut self) {
        drop(self.sender.take());
        if let Some(worker) = self.worker.take() {
            // Callers hold the resident permit until inference returns. There is no
            // queued or active work to drain when this handle is dropped.
            let _ = worker.join();
        }
    }
}

struct Context<'model> {
    inner: LlamaContext<'model>,
    tokens: u32,
    sequences: u32,
}

impl Tokens {
    pub fn len(&self) -> usize {
        self.0.len()
    }
}

impl Model {
    pub fn check_file(path: &Path) -> Result<()> {
        start_native()?;
        // llama.cpp can open sibling shards even for vocab-only loads. Only the
        // configured file is authenticated by the embedding identity.
        let metadata = llama_cpp_2::gguf::GgufContext::from_file(path)
            .ok_or("llama.cpp could not load embedding.file")?;
        if ["split.count", "split.no", "split.tensors.count"]
            .iter()
            .any(|key| metadata.find_key(key) >= 0)
        {
            return Err(
                "embedding.file must be a single GGUF file; split GGUF models are not supported",
            );
        }
        Ok(())
    }

    pub fn load(path: &Path, device: &Device, vocab_only: bool) -> Result<Self> {
        let accelerator = device.name != "cpu" && !vocab_only;
        let backend = backend()?;
        let params = LlamaModelParams::default()
            .with_devices(backend, &[device.inner.index])
            .map_err(|_| "could not select llama.cpp model device")?
            .with_n_gpu_layers(if accelerator { u32::MAX } else { 0 })
            .with_vocab_only(vocab_only)
            .with_progress_callback(move |_| {
                #[cfg(feature = "test-hooks")]
                if !vocab_only && std::env::var_os("MEMI_TEST_NATIVE_LOAD_STOP").is_some() {
                    hold_native_load();
                }
                true
            });
        if !vocab_only {
            tracing::info!(backend = device.name, device = %device.inner.description, "selected local embedding device");
        }
        let inner = LlamaModel::load_from_file(backend, path, &params)
            .map_err(|_| "llama.cpp could not load embedding.file")?;
        let architecture = inner
            .meta_val_str("general.architecture")
            .map_err(|_| "GGUF has no model architecture")?;
        let pooling = match inner
            .meta_val_str(&format!("{architecture}.pooling_type"))
            .as_deref()
        {
            Ok("1") => LlamaPoolingType::Mean,
            Ok("2") => LlamaPoolingType::Cls,
            Ok("3") => LlamaPoolingType::Last,
            _ => {
                return Err(
                    "GGUF is missing a supported embedding pooling type (mean, CLS or last)",
                );
            }
        };
        // Vocab-only loading does not populate llama.cpp's model hyperparameters.
        let capacity = inner
            .meta_val_str(&format!("{architecture}.context_length"))
            .ok()
            .and_then(|value| value.parse::<NonZeroU32>().ok())
            .ok_or("GGUF has no valid embedding context length")?
            .get() as usize;
        Ok(Self {
            inner,
            pooling,
            capacity,
            accelerator,
            // llama-cpp-2 does not expose llama_model_has_encoder. Of the architectures
            // using that entry point, only the T5 variants provide text embeddings.
            encoder: matches!(architecture.as_str(), "t5" | "t5encoder"),
        })
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn pooling(&self) -> &'static str {
        match self.pooling {
            LlamaPoolingType::Mean => "mean",
            LlamaPoolingType::Cls => "cls",
            LlamaPoolingType::Last => "last",
            _ => unreachable!("pooling is validated at load"),
        }
    }

    pub fn tokenize(&self, input: &str) -> Result<Tokens> {
        i32::try_from(input.len()).map_err(|_| "local tokenizer input is too large")?;
        // Add the file's special tokens, including EOS/SEP without BOS. Treat
        // special-token spellings in user input as text and suppress tokenizer logs.
        Ok(tracing::subscriber::with_default(
            tracing::subscriber::NoSubscriber::default(),
            || Tokens(self.inner.vocab().tokenize(input.as_bytes(), true, false)),
        ))
    }

    fn embed<'model>(
        &'model self,
        sequences: &[Tokens],
        threads: i32,
        cache: &mut Option<Context<'model>>,
    ) -> Result<Vec<Vec<f32>>> {
        if sequences.is_empty() {
            return Ok(Vec::new());
        }
        if sequences
            .iter()
            .any(|tokens| tokens.len() == 0 || tokens.len() > self.capacity)
        {
            return Err("invalid local embedding sequence length");
        }
        let total = sequences
            .iter()
            .try_fold(0u32, |sum, tokens| {
                sum.checked_add(u32::try_from(tokens.len()).ok()?)
            })
            .ok_or("local embedding batch is too large")?;
        let count =
            u32::try_from(sequences.len()).map_err(|_| "local embedding batch is too large")?;
        if cache
            .as_ref()
            .is_none_or(|ctx| total > ctx.tokens || count > ctx.sequences)
        {
            // Reserve uniformly sized sequences. Both capacities grow geometrically,
            // so token capacity remains a multiple of sequence capacity.
            let count = count
                .max(cache.as_ref().map_or(0, |ctx| ctx.sequences))
                .checked_next_power_of_two()
                .ok_or("local embedding batch is too large")?;
            let capacity = total
                .max(count)
                .max(cache.as_ref().map_or(0, |ctx| ctx.tokens))
                .checked_next_power_of_two()
                // LlamaBatch::new takes usize but converts to int32_t internally.
                .filter(|&n| i32::try_from(n).is_ok())
                .ok_or("local embedding batch is too large")?;
            // Drop old buffers before growing, rather than holding both allocations.
            *cache = None;
            *cache = Some(Context {
                inner: self.new_context(threads, capacity, count)?,
                tokens: capacity,
                sequences: count,
            });
        }
        let context = &mut cache.as_mut().expect("context reserved above").inner;
        // Remove all previous sequence positions without zeroing the whole KV buffer.
        if !context
            .clear_kv_cache_seq(None, None, None)
            .unwrap_or(false)
        {
            return Err("llama.cpp could not clear the embedding context");
        }
        let mut batch = LlamaBatch::new(total as usize, 1);
        for (index, tokens) in (0..).zip(sequences) {
            batch
                .add_sequence(&tokens.0, index, true)
                .map_err(|_| "llama.cpp rejected the embedding batch")?;
        }
        if self.encoder {
            context
                .encode(&mut batch)
                .map_err(|_| "llama.cpp encoder inference failed")?;
        } else {
            context
                .decode(&mut batch)
                .map_err(|_| "llama.cpp decoder inference failed")?;
        }
        (0..)
            .zip(sequences)
            .map(|(index, _)| {
                context
                    .embeddings_seq_ith(index)
                    .map(<[f32]>::to_vec)
                    .map_err(|_| "llama.cpp did not return a pooled embedding")
            })
            .collect()
    }

    fn new_context(&self, threads: i32, capacity: u32, count: u32) -> Result<LlamaContext<'_>> {
        let params = LlamaContextParams::default()
            .with_embeddings(true)
            .with_pooling_type(self.pooling)
            .with_n_ctx(NonZeroU32::new(capacity))
            .with_n_seq_max(count)
            .with_kv_unified(true)
            .with_n_batch(capacity)
            .with_n_ubatch(capacity)
            .with_offload_kqv(self.accelerator)
            .with_op_offload(self.accelerator)
            .with_n_threads(threads)
            .with_n_threads_batch(threads);
        #[cfg(feature = "test-hooks")]
        if let Ok(expected) = std::env::var("MEMI_TEST_EMBEDDING_EXPECT_CPU_THREADS") {
            let expected: i32 = expected.parse().expect("test CPU thread count");
            assert_eq!(params.n_threads(), expected);
            assert_eq!(params.n_threads_batch(), expected);
        }
        let context = self
            .inner
            .new_context(backend()?, params)
            .map_err(|_| "llama.cpp could not create an embedding context")?;
        tracing::debug!(capacity, count, "created local embedding context");
        Ok(context)
    }
}
