use rusqlite::params;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    error::{Error, Result},
    model,
    server::Server,
};

use super::{Metadata, Operation, Toolset, read::validate_ids};

#[derive(Default, Deserialize, Serialize, JsonSchema)]
pub struct RetryRequest {
    /// Retry failed embeddings for these IDs; empty retries all allowed failures.
    #[serde(default)]
    pub ids: Vec<String>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
pub struct QueueResult {
    pub queued: usize,
}

impl Operation for RetryRequest {
    type Output = QueueResult;
    const META: Metadata = Metadata {
        method: "embeddings.retry",
        cli_path: &["embeddings", "retry"],
        tool: "memory_embeddings",
        toolset: Toolset::Admin,
        read_only: false,
        destructive: false,
        idempotent: true,
        streaming: false,
    };
}

#[derive(Deserialize, Serialize, JsonSchema)]
pub struct ReindexRequest {}

impl Operation for ReindexRequest {
    type Output = QueueResult;
    const META: Metadata = Metadata {
        method: "embeddings.reindex",
        cli_path: &["embeddings", "reindex"],
        destructive: true,
        idempotent: false,
        ..RetryRequest::META
    };
}

pub(crate) async fn reindex(server: &Server, _: ReindexRequest) -> Result<QueueResult> {
    if server.policy.restricted() {
        return Err(Error::new(
            "permission_denied",
            "reindex requires access to all scopes",
        ));
    }
    let embed = server.embed.as_ref().ok_or_else(|| {
        Error::new(
            "embedding_unavailable",
            "no embedding endpoint is configured",
        )
    })?;
    let dims = embed.settings.dims;
    let name = embed.settings.model.clone();
    let now = model::timestamp(model::now());
    let queued = server
        .store
        .write(move |tx, outbox| {
            if crate::embed::worker::replacing(tx)? {
                return Err(Error::new(
                    "embedding_unavailable",
                    "the replacement embedding model has not passed its probe",
                ));
            }
            let queued = crate::embed::worker::reset(tx, dims, &now)?;
            outbox.append(
                tx,
                &now,
                "embedding.reindexed",
                None,
                Vec::new(),
                serde_json::json!({"queued":queued,"model":name}),
            )?;
            Ok(queued)
        })
        .await?;
    server.query_cache.clear();
    server.embedding_worker.wake.notify_one();
    Ok(QueueResult { queued })
}

#[derive(Deserialize, Serialize, JsonSchema)]
pub struct StatusRequest {}

#[derive(Deserialize, Serialize, JsonSchema)]
pub struct StatusResult {
    pub provider: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub engine: Option<String>,
    pub model: Option<String>,
    pub dims: Option<usize>,
    pub endpoint: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model_state: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub requested_device: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub backend: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fallback_reason: Option<String>,
    pub worker: String,
    pub embedded: i64,
    pub pending: i64,
    pub failed: i64,
    pub reembedding: bool,
    pub last_success: Option<String>,
    pub last_error: Option<model::EmbeddingError>,
    pub consecutive_failures: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub circuit: Option<String>,
}

impl StatusResult {
    pub(crate) fn degraded(&self) -> bool {
        self.model_state.as_deref() == Some("failed")
            || (self.provider == "http" && self.consecutive_failures > 0)
    }

    pub(crate) fn readiness(&self) -> &'static str {
        if self.provider == "disabled" {
            "disabled"
        } else if self.degraded() {
            "degraded"
        } else if self.reembedding {
            "reembedding"
        } else {
            "ok"
        }
    }
}

impl Operation for StatusRequest {
    type Output = StatusResult;
    const META: Metadata = Metadata {
        method: "embeddings.status",
        cli_path: &["embeddings", "status"],
        read_only: true,
        ..RetryRequest::META
    };
}

pub(crate) async fn status(server: &Server, _: StatusRequest) -> Result<StatusResult> {
    use crate::embed::worker::{meta, replacing};
    if server.embed.is_none() {
        return Ok(status_snapshot(server, None, false, &Default::default()));
    }
    let policy = server.policy.clone();
    let local = super::read::local_embeddings(server);
    let (dims, rebuilding, preparing, counts) = server
        .store
        .read(move |conn| {
            let tx = conn.unchecked_transaction()?;
            let preparing = replacing(&tx)?;
            let dims = if preparing {
                None
            } else {
                meta(&tx, "embedding.dims")?.and_then(|d| d.parse().ok())
            };
            let rebuilding =
                !preparing && meta(&tx, "embedding.reembedding")?.as_deref() == Some("true");
            let counts = super::read::stats_on(&tx, &policy, None, local)?
                .counts
                .embedding;
            Ok((dims, rebuilding, preparing, counts))
        })
        .await?;
    let mut status = status_snapshot(server, dims, rebuilding, &counts);
    if preparing && status.model_state.as_deref() == Some("ready") {
        status.model_state = Some("loading".into());
    }
    Ok(status)
}

pub(super) fn status_snapshot(
    server: &Server,
    dims: Option<usize>,
    rebuilding: bool,
    counts: &std::collections::BTreeMap<String, i64>,
) -> StatusResult {
    let embed = server.embed.as_ref();
    let pending = counts.get("pending").copied().unwrap_or_default();
    let local = embed.and_then(|e| e.local_status());
    let health = embed.map(|e| e.health()).unwrap_or_default();
    let backend = local.as_ref().and_then(|state| state.backend);
    let provider = match (embed.is_some(), local.is_some()) {
        (false, _) => "disabled",
        (true, false) => "http",
        (true, true) => "local",
    };
    StatusResult {
        provider: provider.into(),
        engine: local.as_ref().map(|_| "llama.cpp".into()),
        model_state: local.as_ref().map(|state| state.state.into()),
        requested_device: local.as_ref().map(|state| state.requested_device.into()),
        device: backend.map(|backend| if backend == "cpu" { "cpu" } else { "gpu" }.into()),
        backend: backend.map(str::to_owned),
        device_name: local.as_ref().and_then(|state| state.device_name.clone()),
        fallback_reason: local
            .and_then(|state| state.fallback_reason)
            .map(str::to_owned),
        model: embed.map(|e| e.settings.model.clone()),
        dims: dims.or_else(|| embed.and_then(|e| e.settings.dims)),
        endpoint: embed
            .and_then(|e| e.settings.endpoint.as_ref())
            .map(|url| crate::config::redacted_url(url.as_str())),
        worker: embed
            .map_or("disabled", |_| server.embedding_worker.state())
            .into(),
        embedded: counts.get("embedded").copied().unwrap_or_default(),
        pending,
        failed: counts.get("failed").copied().unwrap_or_default(),
        reembedding: rebuilding && pending > 0,
        circuit: (provider == "http").then(|| {
            if health.circuit_open() {
                "open"
            } else {
                "closed"
            }
            .into()
        }),
        last_success: health.last_success,
        last_error: health.last_error.map(|e| model::EmbeddingError {
            code: e.code.into(),
            message: e.message,
        }),
        consecutive_failures: health.consecutive_failures,
    }
}

pub(crate) async fn retry(server: &Server, request: RetryRequest) -> Result<QueueResult> {
    if server.embed.is_none() {
        return Err(Error::new(
            "embedding_unavailable",
            "no embedding endpoint is configured",
        ));
    }
    let policy = server.policy.clone();
    if !request.ids.is_empty() {
        validate_ids(&request.ids)?;
    }
    let now = model::timestamp(model::now());
    let queued = server.store.write(move |tx, _| {
        if crate::embed::worker::replacing(tx)? {
            return Ok(0);
        }
        let mut queued = 0;
        let mut update = tx.prepare("UPDATE memory_embeddings SET state='pending',attempts=0,next_attempt_at=NULL,
            error_code=NULL,error_message=NULL,updated_at=?2 WHERE memory_id=?1 AND state='failed'")?;
        if request.ids.is_empty() {
            let mut query = tx.prepare("SELECT e.memory_id,s.name FROM memory_embeddings e
                JOIN memories m ON m.id=e.memory_id JOIN scopes s ON s.id=m.scope_id WHERE e.state='failed'")?;
            let candidates = query.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            for (id, scope) in candidates {
                if policy.allows(&scope) { queued += update.execute(params![id, now])?; }
            }
        } else {
            for id in request.ids {
                super::changes::get_required(tx, &id, &now, &policy)?;
                queued += update.execute(params![tx.query_row("SELECT id FROM memories WHERE public_id=?1", [&id], |r| r.get::<_, i64>(0))?, now])?;
            }
        }
        Ok(queued)
    }).await?;
    server.embedding_worker.wake.notify_one();
    Ok(QueueResult { queued })
}
