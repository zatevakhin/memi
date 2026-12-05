use std::{
    fs::{self, File, OpenOptions, Permissions},
    io,
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::Path,
    sync::Arc,
    time::Duration,
};

use fs2::FileExt;
use serde_json::{Value, json};
use tokio::{
    net::UnixListener,
    signal::unix::{SignalKind, signal},
    sync::{Semaphore, watch},
    task::JoinSet,
    time::timeout,
};

use crate::{
    config::Config,
    error::{Error, Result},
    paths::{Paths, create_private_dir, remove_socket},
    protocol::{self, RequestContext},
    store::{SCHEMA, Store},
    usage::{self, Accumulator},
};

pub const CONNECTION_LIMIT: usize = 256;

pub struct Server {
    pub store: Store,
    pub paths: Paths,
    pub options: Vec<String>,
    pub started_at: String,
    pub read_only: bool,
    pub(crate) max_text_bytes: usize,
    pub(crate) embed: Option<Arc<crate::embed::EmbedClient>>,
    pub(crate) embedding_worker: crate::embed::worker::Worker,
    pub(crate) query_cache: crate::retrieval::semantic::Cache,
    pub(crate) semantic_budget: Duration,
    pub(crate) near_duplicate_threshold: f64,
    pub default_scope: String,
    pub(crate) policy: ScopePolicy,
    pub(crate) usage: Accumulator,
    pub(crate) recall_counts_as_use: bool,
    pub(crate) retrieval_weights: crate::retrieval::Weights,
    pub settings: Value,
    pub stopping: watch::Sender<bool>,
}

#[derive(Clone)]
pub(crate) struct ScopePolicy(Option<Arc<[String]>>);

impl ScopePolicy {
    pub fn restricted(&self) -> bool {
        self.0
            .as_ref()
            .is_some_and(|patterns| !patterns.iter().any(|pattern| pattern == "*"))
    }

    pub fn allows(&self, scope: &str) -> bool {
        self.0.as_ref().is_none_or(|patterns| {
            patterns
                .iter()
                .any(|pattern| match pattern.strip_suffix('*') {
                    Some(prefix) => scope.starts_with(prefix),
                    None => scope == pattern,
                })
        })
    }

    pub fn check(&self, scope: &str) -> Result<()> {
        if self.allows(scope) {
            Ok(())
        } else {
            Err(Error::new(
                "permission_denied",
                "scope is outside the access policy",
            ))
        }
    }
}

impl Server {
    async fn status(&self) -> Result<Value> {
        use crate::ops::embeddings::{StatusRequest, status};
        let embedding = status(self, StatusRequest {}).await?;
        let error = embedding
            .last_error
            .as_ref()
            .filter(|_| embedding.consecutive_failures > 0);
        let subsystem = error.map_or(
            json!("ok"),
            |error| json!({"state":"degraded", "error":error}),
        );
        Ok(json!({
            "state": if error.is_some() { "degraded" } else { "running" }, "pid": std::process::id(), "version": crate::VERSION,
            "build": crate::BUILD, "protocol": protocol::VERSION, "started_at": self.started_at,
            "store": {"path": self.paths.db, "schema": SCHEMA, "size_bytes": fs::metadata(&self.paths.db).map_or(0, |m| m.len())},
            "socket": self.paths.socket, "mcp": {"enabled": false, "sessions": 0},
            "embedding": embedding,
            "subsystems": {"store": "ok", "embedding":subsystem, "mcp":"ok"},
            "options": self.options, "config": self.settings
        }))
    }

    async fn dispatch(
        &self,
        method: String,
        mut params: Value,
        context: RequestContext,
    ) -> Result<Value> {
        use crate::ops::wait;
        let until = if matches!(
            method.as_str(),
            "remember" | "update" | "supersede" | "consolidate"
        ) && let Some(bound) = params
            .as_object_mut()
            .and_then(|params| params.remove("wait_ms"))
        {
            let timeout = bound
                .as_u64()
                .filter(|ms| *ms != 0)
                .ok_or_else(|| Error::usage("wait_ms must be positive"))?;
            wait::deadline(Some(timeout))?
        } else {
            None
        };
        match method.as_str() {
            "server.status" => self.status().await,
            "server.stop" => {
                self.stopping.send_replace(true);
                Ok(json!({"outcome":"stopping"}))
            }
            _ => {
                let operation = crate::ops::dispatch(self, &method, params, context.clone());
                let result = if let Some(at) = until {
                    tokio::time::timeout_at(at, operation)
                        .await
                        .map_err(|_| crate::protocol::deadline_error().unknown_outcome())??
                } else {
                    operation.await?
                };
                if self.embed.is_some()
                    && matches!(
                        method.as_str(),
                        "remember" | "update" | "supersede" | "consolidate" | "restore"
                    )
                {
                    self.embedding_worker.wake.notify_one();
                }
                match until {
                    Some(until) => wait::after_write(self, result, context, until).await,
                    None => Ok(result),
                }
            }
        }
    }
}

pub async fn serve(config: Config, options: Vec<String>) -> Result<()> {
    let settings = config.show_server();
    let embed = config
        .embedding
        .as_ref()
        .map(|config| {
            crate::embed::EmbedClient::new(crate::embed::Settings::resolve(config)?).map(Arc::new)
        })
        .transpose()?;
    let paths = config.paths;
    let default_scope = config.default_scope.value;
    let read_only = config.read_only.value;
    let max_text_bytes = config.max_text_bytes.value;
    let recall_counts_as_use = config.recall_counts_as_use.value;
    let retrieval_weights = config.retrieval_weights.value;
    let event_retention = config.event_retention.value;
    let policy = ScopePolicy(config.allowed_scopes.value.map(Arc::from));
    paths.validate_socket()?;
    crate::model::validate_scope(&default_scope)
        .map_err(|error| Error::config(format!("default_scope: {}", error.message)))?;
    for path in [&paths.socket, &paths.db] {
        let parent = path
            .parent()
            .ok_or_else(|| Error::config("path must have a parent directory"))?;
        create_private_dir(parent).map_err(|e| {
            Error::config(format!("cannot create directory {}: {e}", parent.display()))
        })?;
    }
    let _store_lock = lock(&paths.store_lock(), &paths.pid_hint())?;
    let _socket_lock = lock(&paths.socket_lock(), &paths.pid_hint())?;
    let mut interrupt = signal(SignalKind::interrupt()).map_err(server_io)?;
    let mut terminate = signal(SignalKind::terminate()).map_err(server_io)?;
    let store = Store::open(&paths.db)?;
    crate::embed::worker::configure(&store, embed.clone()).await?;
    remove_socket(&paths.socket)
        .map_err(|e| Error::config(format!("cannot replace {}: {e}", paths.socket.display())))?;
    let listener = UnixListener::bind(&paths.socket).map_err(server_io)?;
    let cleanup = Cleanup {
        paths: paths.clone(),
    };
    fs::set_permissions(&paths.socket, Permissions::from_mode(0o600)).map_err(server_io)?;
    write_pid_hint(&paths.pid_hint()).map_err(server_io)?;
    let (stopping, mut stopped) = watch::channel(false);
    let started_at = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let server = Arc::new(Server {
        store,
        paths,
        read_only,
        max_text_bytes,
        embed,
        embedding_worker: Default::default(),
        query_cache: Default::default(),
        semantic_budget: Duration::from_millis(config.semantic_budget_ms.value),
        near_duplicate_threshold: config.near_duplicate_threshold.value,
        default_scope,
        policy,
        usage: Accumulator::default(),
        recall_counts_as_use,
        retrieval_weights,
        options,
        started_at,
        settings,
        stopping,
    });
    let embedding_task = server.embed.as_ref().map(|client| {
        let server = server.clone();
        let client = client.clone();
        let mut stop = server.stopping.subscribe();
        tokio::spawn(async move {
            tokio::select! {
                biased;
                _ = stop.wait_for(|stopping| *stopping) => {},
                _ = crate::embed::worker::run(&server, &client) => {},
            }
        })
    });
    let usage_server = server.clone();
    let mut usage_stop = server.stopping.subscribe();
    let usage_task = tokio::spawn(async move {
        let period = usage::interval();
        let mut clock = tokio::time::interval_at(tokio::time::Instant::now() + period, period);
        clock.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut maintenance = tokio::time::interval(period * 30);
        maintenance.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                biased;
                _ = usage_stop.changed() => break,
                _ = maintenance.tick() => {
                    if let Err(error) = crate::ops::feed::prune(&usage_server.store, event_retention).await {
                        tracing::warn!(code = error.code, "event pruning failed");
                    }
                }
                _ = clock.tick() => {
                    if let Err(error) = usage_server.usage.flush(&usage_server.store).await {
                        tracing::warn!(code = error.code, "usage flush failed");
                    }
                }
            }
        }
    });
    let slots = Arc::new(Semaphore::new(CONNECTION_LIMIT));
    let mut connections = JoinSet::new();
    tracing::info!(socket = %server.paths.socket.display(), pid = std::process::id(), "ready");
    loop {
        tokio::select! {
            _ = interrupt.recv() => break,
            _ = terminate.recv() => break,
            _ = stopped.wait_for(|v| *v) => break,
            _ = connections.join_next(), if !connections.is_empty() => {},
            accepted = listener.accept() => {
                let Ok((stream, _)) = accepted else {
                    tracing::warn!("control socket accept failed");
                    break;
                };
                let Ok(slot) = slots.clone().try_acquire_owned() else {
                    let mut stream = stream;
                    let fault = protocol::failure(Value::Null, -32000, Error::new("busy", "too many connections"));
                    let _ = timeout(Duration::from_millis(100), protocol::write_frame(&mut stream, &fault)).await;
                    continue;
                };
                let server = server.clone();
                let stopped = server.stopping.subscribe();
                connections.spawn(async move {
                    let _slot = slot;
                    protocol::serve_connection(stream, stopped, move |method, params, ctx| {
                        let server = server.clone();
                        async move { server.dispatch(method, params, ctx).await }
                    }).await;
                });
            }
        }
    }
    drop(listener);
    server.stopping.send_replace(true);
    if timeout(Duration::from_secs(5), async {
        while connections.join_next().await.is_some() {}
    })
    .await
    .is_err()
    {
        connections.shutdown().await;
    }
    usage_task
        .await
        .map_err(|_| Error::new("store_unavailable", "usage task failed"))?;
    if let Some(task) = embedding_task {
        task.await
            .map_err(|_| Error::new("store_unavailable", "embedding worker failed"))?;
    }
    let server = Arc::into_inner(server)
        .ok_or_else(|| Error::new("store_unavailable", "store still in use during shutdown"))?;
    let usage_flushed = server.usage.flush(&server.store).await;
    server.store.close().await?;
    usage_flushed?;
    drop(cleanup);
    tracing::info!("stopped");
    Ok(())
}

fn write_pid_hint(path: &Path) -> io::Result<()> {
    // Replace instead of following a stale symlink.
    match fs::remove_file(path) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    use io::Write as _;
    writeln!(
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)?,
        "{}",
        std::process::id()
    )
}

fn lock(path: &Path, pid: &Path) -> Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)
        .map_err(server_io)?;
    if let Err(error) = FileExt::try_lock_exclusive(&file) {
        if error.kind() == io::ErrorKind::WouldBlock {
            return Err(Error::new(
                "daemon_running",
                format!(
                    "lock {} is held (PID hint: {})",
                    path.display(),
                    pid.display()
                ),
            ));
        }
        return Err(server_io(error));
    }
    Ok(file)
}

fn server_io(error: io::Error) -> Error {
    Error::new("store_unavailable", format!("server I/O: {error}"))
}

struct Cleanup {
    paths: Paths,
}

impl Drop for Cleanup {
    fn drop(&mut self) {
        let _ = remove_socket(&self.paths.socket);
        let _ = fs::remove_file(self.paths.pid_hint());
    }
}
