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
    io::{AsyncRead, AsyncWrite},
    net::UnixListener,
    signal::unix::{SignalKind, signal},
    sync::{Semaphore, mpsc, watch},
    task::JoinSet,
    time::timeout,
};

use crate::{
    config::Config,
    error::{Error, Result},
    paths::{Paths, create_private_dir, remove_socket},
    protocol::{self, ControlTransport, RequestContext},
    store::{SCHEMA, Store},
    usage::{self, Accumulator},
};

pub const CONNECTION_LIMIT: usize = 256;

pub struct Server {
    pub read_only: bool,
    pub default_scope: String,
    pub(crate) default_scope_supplied: bool,
    pub(crate) default_privacy: crate::retrieval::Privacy,
    pub(crate) policy: ScopePolicy,
    shared: Arc<Shared>,
}

pub struct Shared {
    pub store: Store,
    pub paths: Paths,
    pub options: Vec<String>,
    pub started_at: String,
    pub(crate) started: std::time::Instant,
    pub(crate) max_text_bytes: usize,
    pub(crate) embed: Option<Arc<crate::embed::EmbedClient>>,
    pub(crate) embedding_worker: crate::embed::worker::Worker,
    pub(crate) query_cache: crate::retrieval::semantic::Cache,
    pub(crate) semantic_budget: Duration,
    pub(crate) near_duplicate_threshold: f64,
    pub(crate) mcp: Option<crate::mcp::Engine>,
    pub(crate) lua_enabled: bool,
    #[cfg(feature = "lua")]
    pub(crate) lua_max_rows: u32,
    #[cfg(feature = "lua")]
    pub(crate) lua_max_answer_bytes: u32,
    http: crate::http::Status,
    pub(crate) usage: Accumulator,
    pub(crate) recall_counts_as_use: bool,
    pub(crate) retrieval_weights: crate::retrieval::Weights,
    pub settings: Value,
    pub stopping: watch::Sender<bool>,
}

impl std::ops::Deref for Server {
    type Target = Shared;

    fn deref(&self) -> &Shared {
        &self.shared
    }
}

#[derive(Clone)]
pub(crate) struct ScopePolicy {
    names: Option<Arc<[String]>>,
    literal: bool,
}

impl ScopePolicy {
    /// A policy that allows every scope.
    pub(crate) fn unrestricted() -> Self {
        Self::patterns_policy(None)
    }

    fn patterns_policy(names: Option<Arc<[String]>>) -> Self {
        Self {
            names,
            literal: false,
        }
    }

    pub(crate) fn intersect_literals(&self, scopes: &[String]) -> Self {
        let names: Vec<_> = scopes.iter().filter(|s| self.allows(s)).cloned().collect();
        Self {
            names: Some(names.into()),
            literal: true,
        }
    }

    pub(crate) fn narrow(&self, scopes: Option<&[String]>) -> Self {
        let Some(scopes) = scopes else {
            return self.clone();
        };
        let Some(server) = self.names.as_ref() else {
            return Self::patterns_policy(Some(Arc::from(scopes)));
        };
        if self.literal {
            let filter = Self::patterns_policy(Some(Arc::from(scopes)));
            return filter.intersect_literals(server);
        }
        let mut common = std::collections::BTreeSet::new();
        for left in server.iter() {
            for right in scopes {
                if left == right
                    || left
                        .strip_suffix('*')
                        .is_some_and(|prefix| right.starts_with(prefix))
                {
                    common.insert(right.clone());
                } else if right
                    .strip_suffix('*')
                    .is_some_and(|prefix| left.starts_with(prefix))
                {
                    common.insert(left.clone());
                }
            }
        }
        Self::patterns_policy(Some(common.into_iter().collect::<Vec<_>>().into()))
    }

    /// A stable text for the patterns this policy allows; cursors are bound to it.
    pub(crate) fn fingerprint(&self) -> String {
        if self.literal {
            return format!("literal:{:?}", self.names);
        }
        format!("{:?}", self.names)
    }

    pub(crate) fn patterns(&self) -> &[String] {
        self.names.as_deref().unwrap_or_default()
    }

    pub fn restricted(&self) -> bool {
        self.literal
            || self
                .names
                .as_ref()
                .is_some_and(|patterns| !patterns.iter().any(|pattern| pattern == "*"))
    }

    pub fn allows(&self, scope: &str) -> bool {
        self.names.as_ref().is_none_or(|patterns| {
            patterns.iter().any(|pattern| {
                pattern == scope || (!self.literal && crate::model::scope_matches(pattern, scope))
            })
        })
    }

    /// Whether some scope the policy allows can match `pattern` (an exact scope, `*` or
    /// `prefix*`), so that showing the pattern discloses nothing about disallowed scopes.
    pub(crate) fn may_match(&self, pattern: &str) -> bool {
        self.names.as_ref().is_none_or(|patterns| {
            patterns.iter().any(|allowed| {
                if self.literal {
                    return crate::model::scope_matches(pattern, allowed);
                }
                match (allowed.strip_suffix('*'), pattern.strip_suffix('*')) {
                    (Some(a), Some(p)) => a.starts_with(p) || p.starts_with(a),
                    (Some(a), None) => pattern.starts_with(a),
                    (None, Some(p)) => allowed.starts_with(p),
                    (None, None) => allowed == pattern,
                }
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
    // A resolved name ending in '*' is data, not a fresh scope selector.
    #[cfg(feature = "lua")]
    pub(crate) fn view_reader(&self, scopes: &[String], default_scope: Option<&str>) -> Self {
        let mut reader = self.scoped(true, None, default_scope);
        reader.policy = self.policy.intersect_literals(scopes);
        reader
    }

    pub(crate) fn scoped(
        &self,
        read_only: bool,
        scopes: Option<&[String]>,
        default_scope: Option<&str>,
    ) -> Self {
        Self {
            read_only: self.read_only || read_only,
            default_scope: default_scope.unwrap_or(&self.default_scope).to_owned(),
            default_scope_supplied: default_scope.is_some() || self.default_scope_supplied,
            default_privacy: self.default_privacy,
            policy: self.policy.narrow(scopes),
            shared: self.shared.clone(),
        }
    }

    pub(crate) async fn status(&self) -> Result<Value> {
        use crate::ops::embeddings::{StatusRequest, status};
        let mut embedding = status(self, StatusRequest {}).await?;
        let warnings = std::mem::take(&mut embedding.warnings);
        let error = embedding
            .last_error
            .as_ref()
            .filter(|_| embedding.consecutive_failures > 0);
        let subsystem = error.map_or(
            json!("ok"),
            |error| json!({"state":"degraded", "error":error}),
        );
        let mut mcp = self.mcp.as_ref().map_or_else(
            || json!({"enabled": false, "sessions": 0}),
            crate::mcp::Engine::status,
        );
        mcp["url"] = json!(self.http.mcp_url());
        mcp["token"] = json!(self.http.mcp_token);
        let mut result = json!({
            "state": if embedding.consecutive_failures > 0 { "degraded" } else { "running" }, "pid": std::process::id(), "version": crate::VERSION,
            "build": crate::BUILD, "protocol": protocol::VERSION, "started_at": self.started_at,
            "store": {"path": self.paths.db, "schema": SCHEMA, "size_bytes": fs::metadata(&self.paths.db).map_or(0, |m| m.len())},
            "socket": self.paths.socket, "http": self.http.to_json(), "mcp": mcp,
            "api": self.http.api_json(),
            "embedding": embedding,
            "ui": {"enabled": self.http.ui, "url": self.http.ui_url()},
            "lua": {"compiled": cfg!(feature = "lua"), "enabled": self.lua_enabled},
            "subsystems": {"store": "ok", "embedding":subsystem, "mcp":"ok"},
            "options": self.options, "config": self.settings
        });
        if !warnings.is_empty() {
            result["warnings"] = json!(warnings);
        }
        Ok(result)
    }

    pub(crate) async fn dispatch(
        &self,
        method: String,
        mut params: Value,
        context: RequestContext,
    ) -> Result<Value> {
        use crate::ops::wait;
        let named_write = method == "write" && params.get("operation").is_some();
        let until = if !named_write
            && matches!(
                method.as_str(),
                "write" | "maintenance.consolidate" | "import"
            )
            && let Some(bound) = params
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
            "server.status" => {
                let scoped = crate::ops::read_scope_override(self, &params)?;
                scoped.as_ref().unwrap_or(self).status().await
            }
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
                if !named_write
                    && self.embed.is_some()
                    && matches!(
                        method.as_str(),
                        "write"
                            | "maintenance.consolidate"
                            | "maintenance.restore"
                            | "sources.sync"
                    )
                {
                    self.embedding_worker.wake.notify_one();
                }
                match until {
                    Some(until) if method == "import" => {
                        wait::after_import(self, result, context, until).await
                    }
                    Some(until) => wait::after_write(self, result, context, until).await,
                    None => Ok(result),
                }
            }
        }
    }
}

pub async fn serve(mut config: Config, options: Vec<String>) -> Result<()> {
    #[cfg(not(feature = "ui"))]
    if config.ui.value {
        return Err(Error::config(
            "UI enablement requires the Cargo feature `ui`",
        ));
    }
    let settings = config.show_server();
    let embed = config
        .embedding
        .as_ref()
        .map(|config| {
            crate::embed::EmbedClient::new(crate::embed::Settings::resolve(config)?).map(Arc::new)
        })
        .transpose()?;
    let paths = config.paths.clone();
    let default_scope = config.default_scope.value.clone();
    let default_scope_supplied = config.default_scope.source != "default";
    let read_only = config.read_only.value;
    let max_text_bytes = config.max_text_bytes.value;
    let recall_counts_as_use = config.recall_counts_as_use.value;
    let retrieval_weights = config.retrieval_weights.value;
    let event_retention = config.event_retention.value;
    let policy = ScopePolicy::patterns_policy(config.allowed_scopes.value.clone().map(Arc::from));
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
    let http_listener = crate::http::bind(&config).await?;
    let http_address = http_listener
        .as_ref()
        .map(tokio::net::TcpListener::local_addr)
        .transpose()
        .map_err(server_io)?;
    let http = crate::http::Status::new(&config, http_address);
    let store = Store::open(&paths.db)?;
    store.read(|conn| {
        let catalog = crate::vocab::Catalog::load(conn)?;
        for package in catalog.reference_owners() {
            tracing::warn!(package, "legacy package owns `reference`; the core reference kind and type are disabled until the collision is resolved");
        }
        Ok(())
    }).await?;
    crate::embed::worker::configure(&store, embed.clone()).await?;
    remove_socket(&paths.socket)
        .map_err(|e| Error::config(format!("cannot replace {}: {e}", paths.socket.display())))?;
    let listener = UnixListener::bind(&paths.socket).map_err(server_io)?;
    let cleanup = Cleanup {
        paths: paths.clone(),
    };
    fs::set_permissions(&paths.socket, Permissions::from_mode(0o600)).map_err(server_io)?;
    let (mcp, listeners) = if config.mcp.value {
        let profiles = std::mem::take(&mut config.mcp_profiles).resolve()?;
        let (engine, listeners) = crate::mcp::Engine::bind(&config, profiles)?;
        (Some(engine), Some(listeners))
    } else {
        (None, None)
    };
    write_pid_hint(&paths.pid_hint()).map_err(server_io)?;
    let (stopping, mut stopped) = watch::channel(false);
    let started_at = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let server = Arc::new(Server {
        read_only,
        default_scope,
        default_scope_supplied,
        default_privacy: Default::default(),
        policy,
        shared: Arc::new(Shared {
            store,
            paths,
            mcp,
            lua_enabled: cfg!(feature = "lua") && config.lua_enabled.value,
            #[cfg(feature = "lua")]
            lua_max_rows: config.lua_max_rows.value,
            #[cfg(feature = "lua")]
            lua_max_answer_bytes: config.lua_max_answer_bytes.value,
            http,
            max_text_bytes,
            embed,
            embedding_worker: Default::default(),
            query_cache: Default::default(),
            semantic_budget: Duration::from_millis(config.semantic_budget_ms.value),
            near_duplicate_threshold: config.near_duplicate_threshold.value,
            usage: Accumulator::default(),
            recall_counts_as_use,
            retrieval_weights,
            options,
            started_at,
            started: std::time::Instant::now(),
            settings,
            stopping,
        }),
    });
    let mut listener_tasks = match (server.mcp.as_ref(), listeners) {
        (Some(engine), Some(listeners)) => engine.start(&server, listeners),
        _ => JoinSet::new(),
    };
    let (upgrades, mut upgraded) = mpsc::channel(16);
    if let Some(listener) = http_listener {
        let router = crate::http::router(&server, &config, upgrades);
        let mut stopping = server.stopping.subscribe();
        listener_tasks.spawn(async move {
            axum::serve(listener, router)
                .with_graceful_shutdown(async move {
                    let _ = stopping.wait_for(|stopping| *stopping).await;
                })
                .await
        });
    } else {
        drop(upgrades);
    }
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
    let cleanup_server = server.clone();
    let mut cleanup_stop = server.stopping.subscribe();
    let cleanup_task = tokio::spawn(async move {
        if cleanup_server.read_only {
            return;
        }
        let mut clock = tokio::time::interval(usage::scaled(Duration::from_secs(60)));
        clock.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                biased;
                _ = cleanup_stop.changed() => break,
                _ = clock.tick() => {
                    if let Err(error) = crate::ops::retention::cleanup(&cleanup_server).await {
                        tracing::warn!(code = error.code, "type cleanup failed");
                    }
                }
            }
        }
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
    tracing::info!(socket = %server.paths.socket.display(), http = ?http_address, mcp = http.mcp, api = http.api, ui = http.ui, pid = std::process::id(), "ready");
    loop {
        tokio::select! {
            _ = interrupt.recv() => break,
            _ = terminate.recv() => break,
            _ = stopped.wait_for(|v| *v) => break,
            _ = connections.join_next(), if !connections.is_empty() => {},
            _ = listener_tasks.join_next(), if !listener_tasks.is_empty() => {
                tracing::warn!("HTTP listener stopped unexpectedly");
                break;
            },
            accepted = listener.accept() => {
                let Ok((stream, _)) = accepted else {
                    tracing::warn!("control socket accept failed");
                    break;
                };
                accept_control(stream.into_split(), &server, &slots, &mut connections, ControlTransport::Unix).await;
            }
            Some(stream) = upgraded.recv() => {
                accept_control(tokio::io::split(stream), &server, &slots, &mut connections, ControlTransport::Http).await;
            }
        }
    }
    drop(listener);
    upgraded.close();
    server.stopping.send_replace(true);
    if let Some(engine) = &server.mcp {
        engine.stop();
    }
    if timeout(Duration::from_secs(5), async {
        while connections.join_next().await.is_some() {}
    })
    .await
    .is_err()
    {
        connections.shutdown().await;
    }
    if timeout(Duration::from_secs(2), async {
        while listener_tasks.join_next().await.is_some() {}
    })
    .await
    .is_err()
    {
        listener_tasks.shutdown().await;
    }
    cleanup_task
        .await
        .map_err(|_| Error::new("store_unavailable", "cleanup task failed"))?;
    usage_task
        .await
        .map_err(|_| Error::new("store_unavailable", "usage task failed"))?;
    if let Some(task) = embedding_task {
        task.await
            .map_err(|_| Error::new("store_unavailable", "embedding worker failed"))?;
    }
    let server = Arc::into_inner(server)
        .and_then(|server| Arc::into_inner(server.shared))
        .ok_or_else(|| Error::new("store_unavailable", "store still in use during shutdown"))?;
    let usage_flushed = server.usage.flush(&server.store).await;
    server.store.close().await?;
    usage_flushed?;
    drop(cleanup);
    tracing::info!("stopped");
    Ok(())
}

async fn accept_control(
    (read, mut write): (
        impl AsyncRead + Send + Unpin + 'static,
        impl AsyncWrite + Send + Unpin + 'static,
    ),
    server: &Arc<Server>,
    slots: &Arc<Semaphore>,
    connections: &mut JoinSet<()>,
    transport: ControlTransport,
) {
    let Ok(slot) = slots.clone().try_acquire_owned() else {
        let fault = protocol::failure(
            Value::Null,
            -32000,
            Error::new("busy", "too many connections"),
        );
        let _ = timeout(
            Duration::from_millis(100),
            protocol::write_frame(&mut write, &fault),
        )
        .await;
        return;
    };
    let server = server.clone();
    connections.spawn(async move {
        let _slot = slot;
        protocol::serve_connection(read, write, server, transport).await;
    });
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
