pub mod import;

use std::collections::HashSet;

use rusqlite::{Connection, OptionalExtension};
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
    vocab::{CORE, Catalog},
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
    packages: usize,
    bindings: usize,
    scopes: usize,
    saved_views: usize,
    entities: usize,
    memories: usize,
    versions: usize,
    relations: usize,
    vectors: usize,
}

/// The export format version this memi writes and the only one it imports (design D18).
pub(crate) const FORMAT_VERSION: u32 = 4;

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

struct EmbeddingIdentity {
    model: String,
    dims: usize,
    fingerprint: String,
}

impl EmbeddingIdentity {
    fn vector_fingerprint(&self, input: &str) -> String {
        // Keep the portable proof distinct from both the DB space identity and input hash.
        crate::embed::fingerprint(&[
            "memi-export/vector-input/v1".into(),
            self.fingerprint.clone(),
            self.dims.to_string(),
            input.into(),
        ])
    }
}

fn identity(conn: &Connection) -> Result<Option<EmbeddingIdentity>> {
    if crate::embed::worker::replacing(conn)? {
        return Ok(None);
    }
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

/// One relation chosen for export, with its ends named portably (design D18).
struct ExportedRelation {
    record: Value,
    entities: Vec<String>,
}

fn exported_relations(
    tx: &Connection,
    request: &ExportRequest,
    policy: &ScopePolicy,
    visible: &dyn Fn(&str) -> bool,
) -> Result<Vec<ExportedRelation>> {
    let mut statement = tx.prepare(
        "SELECT r.from_kind,r.from_id,r.to_kind,r.to_id,r.relation,r.role,s.name,r.since,r.until,
            r.evidence_id,r.created_at,fm.status,fs.name,tm.status,ts.name,
            fe.type||':'||fe.key,te.type||':'||te.key,ev.status,es.name,r.source_version
        FROM relations r JOIN scopes s ON s.id=r.scope_id
        LEFT JOIN memories fm ON r.from_kind='memory' AND fm.public_id=r.from_id
        LEFT JOIN scopes fs ON fs.id=fm.scope_id
        LEFT JOIN memories tm ON r.to_kind='memory' AND tm.public_id=r.to_id
        LEFT JOIN scopes ts ON ts.id=tm.scope_id
        LEFT JOIN entities fe ON r.from_kind='entity' AND fe.public_id=r.from_id
        LEFT JOIN entities te ON r.to_kind='entity' AND te.public_id=r.to_id
        LEFT JOIN memories ev ON ev.public_id=r.evidence_id
        LEFT JOIN scopes es ON es.id=ev.scope_id
        ORDER BY r.from_kind,r.from_id,r.to_kind,r.to_id,r.relation,r.role,s.name",
    )?;
    let shown = |status: Option<String>, scope: Option<String>| {
        scope.is_some_and(|scope| visible(&scope))
            && (request.include_forgotten || status.as_deref() != Some("forgotten"))
    };
    let mut kept = Vec::new();
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let relation: String = row.get(4)?;
        let scope: String = row.get(6)?;
        if !visible(&scope) {
            continue;
        }
        let mut entities = Vec::new();
        let mut ends = Vec::with_capacity(2);
        for (kind, id, status, memory_scope, entity, to) in
            [(0, 1, 11, 12, 15, false), (2, 3, 13, 14, 16, true)]
        {
            let end = if row.get::<_, String>(kind)? == "memory" {
                let id: String = row.get(id)?;
                let scope: Option<String> = row.get(memory_scope)?;
                if scope.is_none() {
                    // A purged source of `derived_from` stays readable (design D17).
                    if !to || relation != "derived_from" || policy.restricted() {
                        break;
                    }
                } else if !shown(row.get(status)?, scope) {
                    break;
                }
                json!({"memory": id})
            } else {
                let Some(key) = row.get::<_, Option<String>>(entity)? else {
                    break;
                };
                entities.push(row.get::<_, String>(id)?);
                json!({"entity": key})
            };
            ends.push(end);
        }
        if ends.len() != 2 {
            continue;
        }
        let mut record = json!({"type":"relation","from":ends[0],"to":ends[1],"relation":relation,
            "scope":scope,"created_at":row.get::<_, String>(10)?});
        if let Some(version) = row.get::<_, Option<i64>>(19)? {
            record["source_version"] = json!(version);
        }
        let role: String = row.get(5)?;
        if !role.is_empty() {
            record["role"] = json!(role);
        }
        for (field, index) in [("since", 7), ("until", 8)] {
            if let Some(value) = row.get::<_, Option<String>>(index)? {
                record[field] = json!(value);
            }
        }
        // Evidence is kept when its memory is exported too, so the file stays self-contained.
        if let Some(evidence) = row.get::<_, Option<String>>(9)?
            && shown(row.get(17)?, row.get(18)?)
        {
            record["evidence"] = json!(evidence);
        }
        kept.push(ExportedRelation { record, entities });
    }
    Ok(kept)
}

/// Entity records: every entity the exported memories and relations reference, and every
/// curated entity when no scope is selected (design D18, DEV-20).
fn entity_records(
    tx: &Connection,
    request: &ExportRequest,
    visible: &dyn Fn(&str) -> bool,
    relations: &[ExportedRelation],
) -> Result<Vec<Value>> {
    let mut wanted = relations
        .iter()
        .flat_map(|r| r.entities.iter().cloned())
        .collect::<HashSet<_>>();
    let mut mentioned = tx.prepare(
        "SELECT e.public_id,s.name,m.status FROM memory_entities me JOIN entities e ON e.id=me.entity_id
        JOIN memories m ON m.id=me.memory_id JOIN scopes s ON s.id=m.scope_id",
    )?;
    let mut rows = mentioned.query([])?;
    while let Some(row) = rows.next()? {
        if visible(&row.get::<_, String>(1)?)
            && (request.include_forgotten || row.get::<_, String>(2)? != "forgotten")
        {
            wanted.insert(row.get(0)?);
        }
    }
    let mut aliases = tx.prepare_cached(
        "SELECT type||':'||alias FROM entity_aliases WHERE entity_id=?1 ORDER BY alias",
    )?;
    let mut statement = tx.prepare(
        "SELECT id,public_id,type||':'||key,curated,name,description,metadata_json,created_at,updated_at
        FROM entities ORDER BY type,key",
    )?;
    let mut records = Vec::new();
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let public_id: String = row.get(1)?;
        let curated: bool = row.get(3)?;
        if !(wanted.contains(&public_id) || (curated && request.scope.is_none())) {
            continue;
        }
        let alias_list = aliases
            .query_map([row.get::<_, i64>(0)?], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let metadata: Value =
            serde_json::from_str(&row.get::<_, String>(6)?).unwrap_or_else(|_| json!({}));
        records.push(
            json!({"type":"entity","id":public_id,"key":row.get::<_, String>(2)?,
            "curated":curated,"name":row.get::<_, Option<String>>(4)?,"aliases":alias_list,
            "description":row.get::<_, Option<String>>(5)?,"metadata":metadata,
            "created_at":row.get::<_, String>(7)?,"updated_at":row.get::<_, String>(8)?}),
        );
    }
    Ok(records)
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
        json!({"type":"header","format":"memi-export","version":FORMAT_VERSION,"schema":SCHEMA,"exported_at":now}),
    )?;
    let visible = |scope: &str| {
        request
            .scope
            .as_deref()
            .is_none_or(|selected| selected == scope)
            && policy.allows(scope)
    };
    // Export every discoverable package except core. Filtering only the bindings
    // would still disclose definitions and source from disallowed scopes.
    let catalog = Catalog::load(&tx)?.discoverable(policy);
    for stored in catalog
        .vocabularies
        .iter()
        .filter(|v| v.definition.name != CORE)
    {
        emit(
            json!({"type":"package","definition":stored.definition,"version":stored.version,
            "created_at":stored.created_at,"updated_at":stored.updated_at}),
        )?;
        result.packages += 1;
    }
    let mut bindings = tx.prepare(
        "SELECT package,pattern,created_at FROM package_bindings ORDER BY package,pattern",
    )?;
    let mut rows = bindings.query([])?;
    while let Some(row) = rows.next()? {
        let pattern: String = row.get(1)?;
        let selected = request
            .scope
            .as_deref()
            .is_none_or(|scope| model::scope_matches(&pattern, scope));
        if selected && policy.may_match(&pattern) {
            emit(
                json!({"type":"binding","package":row.get::<_, String>(0)?,"pattern":pattern,
                "created_at":row.get::<_, String>(2)?}),
            )?;
            result.bindings += 1;
        }
    }
    let mut scopes =
        tx.prepare("SELECT name,created_at,updated_at,description FROM scopes ORDER BY name")?;
    let mut rows = scopes.query([])?;
    while let Some(row) = rows.next()? {
        let scope: String = row.get(0)?;
        if visible(&scope) {
            let created_at: String = row.get(1)?;
            let updated_at: String = row.get(2)?;
            let description: Option<String> = row.get(3)?;
            emit(
                json!({"type":"scope","name":scope,"description":description,
                "created_at":created_at,"updated_at":updated_at}),
            )?;
            result.scopes += 1;
        }
    }
    let mut views = tx.prepare(
        "SELECT s.name,v.name,v.definition_json,v.revision,v.created_at,v.updated_at
        FROM saved_views v JOIN scopes s ON s.id=v.scope_id ORDER BY s.name,v.name",
    )?;
    let mut rows = views.query([])?;
    while let Some(row) = rows.next()? {
        let scope: String = row.get(0)?;
        if visible(&scope) {
            let definition =
                serde_json::from_str::<crate::package_file::JsonValue>(&row.get::<_, String>(2)?)
                    .map_err(|_| Error::new("store_unavailable", "invalid saved view"))?
                    .0;
            emit(
                json!({"type":"saved_view","scope":scope,"name":row.get::<_, String>(1)?,
                "definition":definition,"revision":row.get::<_, i64>(3)?,
                "created_at":row.get::<_, String>(4)?,"updated_at":row.get::<_, String>(5)?}),
            )?;
            result.saved_views += 1;
        }
    }
    let relations = exported_relations(&tx, request, policy, &visible)?;
    for record in entity_records(&tx, request, &visible, &relations)? {
        emit(record)?;
        result.entities += 1;
    }
    let config = if request.include_vectors && queue::table_exists(&tx)? {
        identity(&tx)?
    } else {
        None
    };
    let mut memories = tx.prepare(&format!("SELECT mem.*, raw.summary_defaulted,raw.status_before_forget,raw.managed_fingerprint,raw.idempotency_key,raw.explicit_entities_json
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
        // `type` names the record kind in the stream; the memory's own type moves aside.
        record["memory_type"] = json!(memory.type_name);
        record["type"] = json!("memory");
        record["summary_defaulted"] = json!(row.get::<_, bool>("summary_defaulted")?);
        record["status_before_forget"] =
            json!(row.get::<_, Option<String>>("status_before_forget")?);
        record["managed_fingerprint"] = json!(row.get::<_, Option<String>>("managed_fingerprint")?);
        record["idempotency_key"] = json!(row.get::<_, Option<String>>("idempotency_key")?);
        if memory.type_name.is_some() {
            let explicit: Option<String> = row.get("explicit_entities_json")?;
            record["explicit_entities"] = explicit
                .and_then(|text| serde_json::from_str(&text).ok())
                .unwrap_or(Value::Null);
        }
        emit(record)?;
        result.memories += 1;
        let mut prior = versions.query([rowid])?;
        while let Some(version) = prior.next()? {
            let crate::package_file::JsonValue::<false>(snapshot) =
                serde_json::from_str(&version.get::<_, String>(1)?)
                    .map_err(|_| Error::new("store_unavailable", "invalid version snapshot"))?;
            emit(
                json!({"type":"version","id":memory.id,"version":version.get::<_, i64>(0)?,
                "snapshot":snapshot,"replaced_at":version.get::<_, String>(2)?}),
            )?;
            result.versions += 1;
        }
        if let Some(config) = &config {
            let metadata: Option<(Option<i64>, bool, String)> = tx
                .prepare_cached(
                    "SELECT chunk_chars,truncated,input_fingerprint FROM memory_embeddings
                     WHERE memory_id=?1 AND state='embedded' AND input_fingerprint IS NOT NULL",
                )?
                .query_row([rowid], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                .optional()?;
            let Some((size, truncated, input_fingerprint)) = metadata else {
                continue;
            };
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
                let embedding = json!({"model":config.model,"dims":config.dims,
                    "fingerprint":config.vector_fingerprint(&input_fingerprint)});
                emit(
                    json!({"type":"vectors","id":memory.id,"embedding":embedding,"chunks":chunks,
                    "chunk_chars":size,"truncated":truncated}),
                )?;
                result.vectors += 1;
            }
        }
    }
    // Relations come after every memory, so their memory ends and evidence exist on import.
    for relation in relations {
        emit(relation.record)?;
        result.relations += 1;
    }
    Ok(result)
}
