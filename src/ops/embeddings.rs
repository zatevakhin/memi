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
    pub model: Option<String>,
    pub dims: Option<usize>,
    pub endpoint: Option<String>,
    pub worker: String,
    pub embedded: i64,
    pub excluded: i64,
    pub eligible: i64,
    pub pending: i64,
    pub failed: i64,
    pub reembedding: bool,
    pub last_success: Option<String>,
    pub last_error: Option<model::EmbeddingError>,
    pub consecutive_failures: u32,
    pub circuit: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<super::read::Warning>,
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
    use crate::embed::worker::meta;
    let embed = server.embed.as_ref();
    let health = embed.map(|e| e.health()).unwrap_or_default();
    let configured = embed.is_some();
    let policy = server.policy.clone();
    let selection = crate::retrieval::ScopeSelection::broad(server);
    let last_error = health.last_error.clone();
    let (dims, rebuilding, stats, error_visible) = server
        .store
        .read(move |conn| {
            let tx = conn.unchecked_transaction()?;
            let (dims, rebuilding) = if configured {
                (
                    meta(&tx, "embedding.dims")?.and_then(|d| d.parse().ok()),
                    meta(&tx, "embedding.reembedding")?.as_deref() == Some("true"),
                )
            } else {
                (None, false)
            };
            let stats = super::read::stats_on(&tx, &policy, Some(selection))?;
            let mut error_visible = true;
            if let Some(error) = last_error
                && (policy.restricted() || !stats.warnings.is_empty())
            {
                let scopes = serde_json::json!(stats.scopes.keys().collect::<Vec<_>>()).to_string();
                error_visible = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM memory_embeddings e JOIN memories m ON m.id=e.memory_id
                 JOIN scopes s ON s.id=m.scope_id WHERE e.error_code=?1 AND e.error_message=?2
                 AND s.name IN (SELECT value FROM json_each(?3)))",
                rusqlite::params![error.code, error.message, scopes], |r| r.get(0),
            )?;
            }
            Ok((dims, rebuilding, stats, error_visible))
        })
        .await?;
    let counts = stats.counts.embedding;
    let mut warnings = stats.warnings;
    if stats.counts.embedding_eligible == 0 && stats.counts.embedding_excluded > 0 {
        warnings.push(super::read::Warning {
            code: "embedding_excluded".into(),
            message: "All visible live records are excluded by type.".into(),
            qualification: None,
            counts: Default::default(),
        });
    }
    let pending = counts.get("pending").copied().unwrap_or_default();
    Ok(StatusResult {
        model: embed.map(|e| e.settings.model.clone()),
        dims,
        endpoint: embed.map(|e| crate::config::redacted_url(e.settings.endpoint.as_str())),
        worker: embed
            .map_or("disabled", |_| server.embedding_worker.state())
            .into(),
        embedded: counts.get("embedded").copied().unwrap_or_default(),
        excluded: stats.counts.embedding_excluded,
        eligible: stats.counts.embedding_eligible,
        pending,
        failed: counts.get("failed").copied().unwrap_or_default(),
        reembedding: rebuilding && pending > 0,
        circuit: if health.circuit_open() {
            "open"
        } else {
            "closed"
        }
        .into(),
        last_success: health.last_success,
        last_error: health
            .last_error
            .filter(|_| error_visible)
            .map(|e| model::EmbeddingError {
                code: e.code.into(),
                message: e.message,
            }),
        consecutive_failures: health.consecutive_failures,
        warnings,
    })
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
        let mut queued = 0;
        let mut update = tx.prepare("UPDATE memory_embeddings SET state='pending',attempts=0,next_attempt_at=NULL,
            error_code=NULL,error_message=NULL,updated_at=?2 WHERE memory_id=?1 AND state='failed'")?;
        if request.ids.is_empty() {
            let mut query = tx.prepare("SELECT e.memory_id,s.name FROM memory_embeddings e
                JOIN memories m ON m.id=e.memory_id JOIN scopes s ON s.id=m.scope_id WHERE e.state='failed'")?;
            let candidates = query.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            for (id, scope) in candidates {
                if policy.allows(&scope) && !crate::embed::queue::type_excluded(tx, id)? {
                    queued += update.execute(params![id, now])?;
                }
            }
        } else {
            for id in request.ids {
                let memory = super::changes::get_required(tx, &id, &now, &policy)?;
                if memory.embedding.reason.as_deref() == Some("type") { continue; }
                queued += update.execute(params![tx.query_row("SELECT id FROM memories WHERE public_id=?1", [&id], |r| r.get::<_, i64>(0))?, now])?;
            }
        }
        Ok(queued)
    }).await?;
    server.embedding_worker.wake.notify_one();
    Ok(QueueResult { queued })
}
