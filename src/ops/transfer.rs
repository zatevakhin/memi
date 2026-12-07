pub mod import;

use rusqlite::Connection;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{Metadata, Operation, Toolset, read::read_meta};
use crate::{
    embed::{queue, worker::meta},
    error::{Error, Result},
    model,
    protocol::RequestContext,
    server::{ScopePolicy, Server},
    store::{
        SCHEMA,
        records::{SELECT_MEMORY, Stored},
    },
};

pub(crate) const INLINE_LIMIT: usize = 5 * 1024 * 1024;

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct ExportRequest {
    /// Scope to export; omit for all allowed scopes.
    pub scope: Option<String>,
    /// Include forgotten records, which are normally omitted.
    #[serde(default)]
    pub include_forgotten: bool,
    /// Include stored embedding vectors in the export.
    #[serde(default)]
    pub include_vectors: bool,
}

#[derive(Default, Serialize, Deserialize, JsonSchema)]
pub struct ExportResult {
    scopes: usize,
    memories: usize,
    versions: usize,
    links: usize,
    vectors: usize,
}

#[derive(Serialize, JsonSchema)]
pub(crate) struct InlineExport {
    jsonl: String,
}

impl Operation for ExportRequest {
    type Output = ExportResult;
    const META: Metadata = Metadata {
        streaming: true,
        toolset: Toolset::Admin,
        ..read_meta("export", &["export"], "memory_export")
    };
}

#[derive(Serialize, Deserialize, JsonSchema, PartialEq)]
struct EmbeddingIdentity {
    model: String,
    dims: usize,
    fingerprint: String,
}

fn identity(conn: &Connection) -> Result<Option<EmbeddingIdentity>> {
    let model = meta(conn, "embedding.model")?;
    let dims = meta(conn, "embedding.dims")?.and_then(|value| value.parse().ok());
    let fingerprint = meta(conn, "embedding.fingerprint")?;
    Ok(match (model, dims, fingerprint) {
        (Some(model), Some(dims), Some(fingerprint)) => Some(EmbeddingIdentity {
            model,
            dims,
            fingerprint,
        }),
        _ => None,
    })
}

fn check_scope(server: &Server, req: &ExportRequest) -> Result<()> {
    if let Some(scope) = &req.scope {
        model::validate_scope(scope)?;
        server.policy.check(scope)?;
    }
    Ok(())
}

pub(crate) async fn export(
    server: &Server,
    request: ExportRequest,
    mut context: RequestContext,
) -> Result<ExportResult> {
    check_scope(server, &request)?;
    let policy = server.policy.clone();
    let (sender, mut receiver) = tokio::sync::mpsc::channel(4);
    let read = server.store.read(move |conn| {
        write_export(conn, &request, &policy, |record| {
            sender
                .blocking_send(record)
                .map_err(|_| Error::new("interrupted", "export cancelled"))
        })
    });
    let send = async {
        while let Some(record) = receiver.recv().await {
            context.stream(record).await?;
        }
        Ok::<(), Error>(())
    };
    let (result, ()) = tokio::try_join!(read, send)?;
    Ok(result)
}

pub(crate) async fn inline_export(server: &Server, request: ExportRequest) -> Result<InlineExport> {
    check_scope(server, &request)?;
    let policy = server.policy.clone();
    server
        .store
        .read(move |conn| {
            let mut jsonl = String::new();
            write_export(conn, &request, &policy, |record| {
                let line = serde_json::to_string(&record)
                    .map_err(|_| Error::new("internal_error", "cannot encode export record"))?;
                if jsonl.len() + line.len() + 1 > INLINE_LIMIT {
                    return Err(inline_limit());
                }
                jsonl.push_str(&line);
                jsonl.push('\n');
                Ok(())
            })?;
            Ok(InlineExport { jsonl })
        })
        .await
}

pub(crate) fn inline_limit() -> Error {
    Error::usage("inline JSONL is limited to 5 MiB; use the CLI for larger transfers")
}

fn write_export(
    conn: &Connection,
    request: &ExportRequest,
    policy: &ScopePolicy,
    mut emit: impl FnMut(Value) -> Result<()>,
) -> Result<ExportResult> {
    let tx = conn.unchecked_transaction()?;
    let now = model::timestamp(model::now());
    let mut result = ExportResult::default();
    emit(
        json!({"type":"header","format":"memi-export","version":1,"schema":SCHEMA,"exported_at":now}),
    )?;
    let visible = |scope: &str| {
        request
            .scope
            .as_deref()
            .is_none_or(|selected| selected == scope)
            && policy.allows(scope)
    };
    let mut scopes = tx.prepare("SELECT name,created_at,updated_at FROM scopes ORDER BY name")?;
    let mut rows = scopes.query([])?;
    while let Some(row) = rows.next()? {
        let scope: String = row.get(0)?;
        if visible(&scope) {
            let created_at: String = row.get(1)?;
            let updated_at: String = row.get(2)?;
            emit(
                json!({"type":"scope","name":scope,"created_at":created_at,"updated_at":updated_at}),
            )?;
            result.scopes += 1;
        }
    }
    let config = if request.include_vectors && queue::table_exists(&tx)? {
        identity(&tx)?
    } else {
        None
    };
    let mut memories = tx.prepare(&format!("SELECT mem.*, raw.summary_defaulted,raw.status_before_forget,raw.managed_fingerprint,raw.idempotency_key
        FROM ({SELECT_MEMORY}) mem JOIN memories raw ON raw.id=mem.id
        WHERE (?1 OR raw.status<>'forgotten') ORDER BY raw.public_id"))?;
    let mut versions = tx.prepare("SELECT version,snapshot_json,replaced_at FROM memory_versions WHERE memory_id=?1 ORDER BY version")?;
    let mut rows = memories.query([request.include_forgotten])?;
    while let Some(row) = rows.next()? {
        if !visible(&row.get::<_, String>(2)?) {
            continue;
        }
        let memory = Stored::from_row(row, &now)?.memory;
        let rowid: i64 = row.get(0)?;
        let mut record = super::encode(&memory)?;
        record.as_object_mut().unwrap().remove("embedding");
        record["type"] = json!("memory");
        record["summary_defaulted"] = json!(row.get::<_, bool>(37)?);
        record["status_before_forget"] = json!(row.get::<_, Option<String>>(38)?);
        record["managed_fingerprint"] = json!(row.get::<_, Option<String>>(39)?);
        record["idempotency_key"] = json!(row.get::<_, Option<String>>(40)?);
        emit(record)?;
        result.memories += 1;
        let mut prior = versions.query([rowid])?;
        while let Some(version) = prior.next()? {
            let snapshot: Value = serde_json::from_str(&version.get::<_, String>(1)?)
                .map_err(|_| Error::new("store_unavailable", "invalid version snapshot"))?;
            emit(
                json!({"type":"version","id":memory.id,"version":version.get::<_, i64>(0)?,
                "snapshot":snapshot,"replaced_at":version.get::<_, String>(2)?}),
            )?;
            result.versions += 1;
        }
        if let Some(config) = &config {
            let mut query = tx.prepare_cached(
                "SELECT embedding FROM memory_vectors WHERE memory_id=?1 ORDER BY chunk",
            )?;
            let chunks = query
                .query_map([rowid], |r| {
                    Ok(r.get_ref(0)?
                        .as_blob()?
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .map(|b| f32::from_ne_bytes(*b))
                        .collect::<Vec<_>>())
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            if !chunks.is_empty() {
                let size: Option<i64> = tx.query_row(
                    "SELECT chunk_chars FROM memory_embeddings WHERE memory_id=?1",
                    [rowid],
                    |r| r.get(0),
                )?;
                emit(
                    json!({"type":"vectors","id":memory.id,"embedding":config,"chunks":chunks,
                    "chunk_chars":size,"truncated":memory.embedding.truncated.unwrap_or_default()}),
                )?;
                result.vectors += 1;
            }
        }
    }
    let mut links = tx.prepare(
        "SELECT l.from_id,l.to_id,l.relation,l.created_at,sa.name,a.status,sb.name,b.status
        FROM relations l JOIN memories a ON a.public_id=l.from_id JOIN scopes sa ON sa.id=a.scope_id
        LEFT JOIN memories b ON b.public_id=l.to_id LEFT JOIN scopes sb ON sb.id=b.scope_id
        WHERE l.from_kind='memory' AND l.to_kind='memory'
        ORDER BY l.from_id,l.to_id,l.relation",
    )?;
    let mut rows = links.query([])?;
    while let Some(row) = rows.next()? {
        let relation: String = row.get(2)?;
        let target: Option<String> = row.get(6)?;
        if !visible(&row.get::<_, String>(4)?)
            || (!request.include_forgotten && row.get::<_, String>(5)? == "forgotten")
        {
            continue;
        }
        if let Some(target) = target {
            if !visible(&target)
                || (!request.include_forgotten && row.get::<_, String>(7)? == "forgotten")
            {
                continue;
            }
        } else if relation != "derived_from" || policy.restricted() {
            continue;
        }
        emit(
            json!({"type":"link","from":row.get::<_, String>(0)?,"to":row.get::<_, String>(1)?,
            "relation":relation,"created_at":row.get::<_, String>(3)?}),
        )?;
        result.links += 1;
    }
    Ok(result)
}
