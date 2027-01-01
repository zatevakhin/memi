use std::{future, time::Duration};

use rusqlite::params;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::time::Instant;

use crate::{
    error::{Error, Result},
    model::{self, Embedding},
    protocol::{RequestContext, deadline_error},
    server::Server,
};

use super::{Metadata, Operation, Toolset, changes::get_required, read::read_meta};

#[derive(Clone, Deserialize, Serialize, JsonSchema)]
pub struct WaitRequest {
    /// Memory IDs to wait for; use instead of pending.
    #[serde(default)]
    pub ids: Vec<String>,
    /// Wait for pending jobs rather than specific IDs.
    #[serde(default)]
    pub pending: bool,
    /// In pending mode, restrict jobs to these scopes; empty means all allowed scopes.
    #[serde(default)]
    pub scopes: Vec<String>,
    pub timeout_ms: Option<u64>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
pub struct WaitResult {
    pub embedded: i64,
    pub failed: i64,
    pub pending: i64,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub memories: Vec<Observed>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<super::read::Warning>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
pub struct Observed {
    pub id: String,
    pub embedding: Embedding,
}

impl Operation for WaitRequest {
    type Output = WaitResult;
    const META: Metadata = Metadata {
        toolset: Toolset::Admin,
        ..read_meta("wait", &["wait"], "memory_wait")
    };
}

pub(crate) fn default_timeout() -> Duration {
    crate::usage::scaled(Duration::from_secs(120))
}

pub(crate) fn deadline(timeout: Option<u64>) -> Result<Option<Instant>> {
    if timeout == Some(0) {
        return Ok(None);
    }
    let bound = timeout.map_or_else(default_timeout, Duration::from_millis);
    Instant::now()
        .checked_add(bound)
        .map(Some)
        .ok_or_else(|| Error::usage("wait timeout is out of range"))
}

pub(crate) async fn wait(
    server: &Server,
    request: WaitRequest,
    context: RequestContext,
) -> Result<WaitResult> {
    if request.pending != request.ids.is_empty() {
        return Err(Error::usage("specify either ids or pending"));
    }
    if !request.pending {
        super::read::validate_ids(&request.ids)?;
    }
    for scope in &request.scopes {
        model::validate_scope(scope)?;
        server.policy.check(scope)?;
    }
    let until = deadline(request.timeout_ms)?;
    observe(server, request, context, until).await
}

pub(crate) async fn after_write(
    server: &Server,
    mut result: Value,
    context: RequestContext,
    until: Instant,
) -> Result<Value> {
    // A batch commits several memories together: wait for every one of them.
    let mut ids: Vec<String> = result["items"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item["memory"]["id"].as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    if ids.is_empty() {
        ids.push(
            result["memory"]["id"]
                .as_str()
                .expect("write returns a memory")
                .to_owned(),
        );
    }
    let recovery = json!({"ids":ids,"memory":result["memory"]});
    context.committed(recovery.clone());
    let request = WaitRequest {
        ids: ids.clone(),
        pending: false,
        scopes: Vec::new(),
        timeout_ms: None,
    };
    let observed = observe(server, request, context, Some(until))
        .await
        .map_err(|mut error| {
            error.recovery = Some(recovery.clone());
            error
        })?;
    let mut failed = None;
    for memory in observed.memories {
        let embedding = super::encode(&memory.embedding)?;
        if memory.embedding.state == "failed" && failed.is_none() {
            failed = Some(embedding.clone());
        }
        if result["memory"]["id"] == json!(memory.id) {
            result["memory"]["embedding"] = embedding.clone();
        }
        if let Some(items) = result["items"].as_array_mut() {
            for item in items {
                if item["memory"]["id"] == json!(memory.id) {
                    item["memory"]["embedding"] = embedding.clone();
                }
            }
        }
    }
    if let Some(details) = failed {
        return Err(Error::new(
            "embedding_failed",
            "memory was committed but its embedding failed",
        )
        .with_details(details)
        .with_recovery(json!({"ids": recovery["ids"], "memory": result["memory"]})));
    }
    Ok(result)
}

pub(crate) async fn after_import(
    server: &Server,
    mut result: Value,
    context: RequestContext,
    until: Instant,
) -> Result<Value> {
    let mut ids = Vec::new();
    if let Some(items) = result["ids"].as_array() {
        ids.extend(items.iter().filter_map(Value::as_str).map(str::to_owned));
    }
    if ids.is_empty() {
        return Ok(result);
    }
    let recovery = json!({"ids":ids,"committed":result["committed"]});
    context.committed(recovery.clone());
    let request = WaitRequest {
        ids,
        pending: false,
        scopes: Vec::new(),
        timeout_ms: None,
    };
    let observed = observe(server, request, context, Some(until))
        .await
        .map_err(|error| error.with_recovery(recovery.clone()))?;
    if observed.failed != 0 {
        let mut recovery = recovery;
        let now = crate::model::timestamp(crate::model::now());
        let policy = server.policy.clone();
        let failed = observed
            .memories
            .iter()
            .filter(|m| m.embedding.state == "failed")
            .map(|m| m.id.clone())
            .collect::<Vec<_>>();
        let memories = server
            .store
            .read(move |conn| {
                failed
                    .iter()
                    .map(|id| get_required(conn, id, &now, &policy))
                    .collect::<Result<Vec<_>>>()
            })
            .await?;
        recovery["memories"] = super::encode(memories)?;
        return Err(Error::new(
            "embedding_failed",
            "import was committed but embeddings failed",
        )
        .with_recovery(recovery));
    }
    result["embeddings"] = super::encode(observed)?;
    Ok(result)
}

async fn observe(
    server: &Server,
    request: WaitRequest,
    mut context: RequestContext,
    until: Option<Instant>,
) -> Result<WaitResult> {
    // Subscribe before reading so a commit cannot fall between the snapshot and the wake-up.
    let mut changes = server.store.subscribe();
    let mut last = None;
    let waiting = async {
        'waiting: loop {
            let pending = request.pending;
            let request = request.clone();
            let policy = server.policy.clone();
            let enabled = server.embed.is_some();
            let selection = crate::retrieval::ScopeSelection::broad(server);
            let (result, complete) = server
                .store
                .read(move |conn| {
                    let mut result = WaitResult {
                        embedded: 0,
                        failed: 0,
                        pending: 0,
                        memories: Vec::new(),
                        warnings: Vec::new(),
                    };
                    let tx = conn.unchecked_transaction()?;
                    let now = model::timestamp(model::now());
                    if request.pending {
                        let names = if request.scopes.is_empty() {
                            let eligible = selection.eligible(&tx)?;
                            result.warnings.extend(eligible.warning());
                            eligible.names
                        } else {
                            request.scopes
                        };
                        if enabled {
                            let mut stmt = tx.prepare_cached(concat!(
                                "SELECT s.name,e.state,count(*) FROM memory_embeddings e
                            JOIN memories m ON m.id=e.memory_id JOIN scopes s ON s.id=m.scope_id
                            WHERE ",
                                crate::store::records::live_at_sql!("m", "?1"),
                                " AND s.name IN (SELECT value FROM json_each(?2))
                             GROUP BY s.name,e.state"
                            ))?;
                            for row in stmt.query_map(
                                params![now, serde_json::json!(names).to_string()],
                                |r| {
                                    Ok((
                                        r.get::<_, String>(0)?,
                                        r.get::<_, String>(1)?,
                                        r.get::<_, i64>(2)?,
                                    ))
                                },
                            )? {
                                let (scope, state, count) = row?;
                                if policy.allows(&scope) {
                                    result.count(&state, count);
                                }
                            }
                        }
                        let complete = result.pending == 0;
                        return Ok((result, complete));
                    }
                    for id in request.ids {
                        let embedding = get_required(&tx, &id, &now, &policy)?.embedding;
                        result.count(&embedding.state, 1);
                        result.memories.push(Observed { id, embedding });
                    }
                    let complete = result.pending == 0;
                    Ok((result, complete))
                })
                .await?;
            if complete {
                return Ok(result);
            }
            // Errors expose the last committed snapshot without reporting success.
            last = Some(super::encode(&result)?);
            // Expiry can remove pending work without an event; only scope waits count live rows.
            let expiry_check = tokio::time::sleep(Duration::from_secs(1));
            tokio::pin!(expiry_check);
            loop {
                let change = tokio::select! {
                    _ = &mut expiry_check, if pending => continue 'waiting,
                    change = changes.recv() => change,
                };
                match change {
                    Ok(event)
                        if event.kind.starts_with("memory.")
                            || event.kind.starts_with("embedding.")
                            || event.kind == "scope.updated" =>
                    {
                        continue 'waiting;
                    }
                    Ok(_) => {}
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue 'waiting,
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => return Err(stopping()),
                }
            }
        }
    };
    tokio::select! {
        biased;
        _ = context.stopping.wait_for(|v| *v) => Err(stopping()),
        _ = async { match until { Some(at) => tokio::time::sleep_until(at).await, None => future::pending().await } } => {
            let mut error = deadline_error();
            error.details = last;
            Err(error)
        },
        result = waiting => result,
    }
}

impl WaitResult {
    fn count(&mut self, state: &str, count: i64) {
        match state {
            "embedded" => self.embedded += count,
            "failed" => self.failed += count,
            "pending" => self.pending += count,
            _ => {}
        }
    }
}

fn stopping() -> Error {
    Error::new("server_stopping", "server stopped waiting for embeddings")
}
