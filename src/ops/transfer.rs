pub mod import;

use std::collections::{BTreeMap, HashMap, HashSet};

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
    retrieval::Privacy,
    server::{ScopePolicy, Server},
    store::{
        SCHEMA,
        records::{SELECT_MEMORY, Stored},
    },
    vocab::{CORE, Catalog},
};

pub(crate) const INLINE_LIMIT: usize = 5 * 1024 * 1024;

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportRequest {
    /// One literal scope to export. Never interpreted as a pattern.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub scope: Option<String>,
    /// Highest level to export; omit for all allowed levels.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Privacy")]
    pub privacy: Option<Privacy>,
    /// Include forgotten records, which are normally omitted.
    #[serde(default)]
    pub include_forgotten: bool,
    /// Include stored embedding vectors in the export.
    #[serde(default)]
    pub include_vectors: bool,
}

fn present<'de, T: Deserialize<'de>, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

/// Check selector keys before transports reduce arguments to a map.
pub(crate) fn unique_selectors(raw: &serde_json::value::RawValue) -> Result<()> {
    #[derive(Deserialize)]
    struct Selectors {
        #[serde(default, rename = "scope")]
        _scope: Option<serde::de::IgnoredAny>,
        #[serde(default, rename = "privacy")]
        _privacy: Option<serde::de::IgnoredAny>,
    }
    serde_json::from_str::<Selectors>(raw.get())
        .map_err(|_| Error::usage("export accepts one literal scope and one privacy level"))?;
    Ok(())
}

impl ExportRequest {
    pub(crate) fn selected(&self) -> bool {
        self.scope.is_some() || self.privacy.is_some()
    }
}

#[derive(Default, Serialize, Deserialize, JsonSchema)]
struct Coverage {
    partial: bool,
    included: BTreeMap<Privacy, usize>,
    omitted: BTreeMap<Privacy, usize>,
}

#[derive(Default, Serialize, Deserialize, JsonSchema)]
pub struct ExportResult {
    #[serde(flatten)]
    coverage: Coverage,
    packages: usize,
    bindings: usize,
    scopes: usize,
    saved_views: usize,
    entities: usize,
    memories: usize,
    versions: usize,
    relations: usize,
    vectors: usize,
    dropped_derivatives: usize,
}

/// The export format version this memi writes and the only one it imports (design D18).
pub(crate) const FORMAT_VERSION: u32 = 4;

#[derive(Serialize, JsonSchema)]
pub(crate) struct InlineExport {
    jsonl: String,
    #[serde(flatten)]
    coverage: Coverage,
    dropped_derivatives: usize,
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

struct ExportPlan {
    scopes: HashMap<String, Privacy>,
    coverage: Coverage,
}

impl ExportPlan {
    fn resolve(tx: &Connection, request: &ExportRequest, policy: &ScopePolicy) -> Result<Self> {
        if let Some(scope) = &request.scope {
            model::validate_scope(scope)?;
            policy.check(scope)?;
        }
        let mut coverage = Coverage {
            partial: request.selected() || policy.restricted(),
            ..Coverage::default()
        };
        let mut scopes = HashMap::new();
        let mut stmt = tx.prepare(
            "SELECT s.name, p.privacy FROM scopes s LEFT JOIN scope_privacy p ON p.scope_id=s.id",
        )?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let scope: String = row.get(0)?;
            if !policy.allows(&scope) {
                continue;
            }
            let level = match row.get::<_, Option<String>>(1)? {
                None => Privacy::Normal,
                Some(level) => Privacy::parse(&level)
                    .ok_or_else(|| Error::new("internal_error", "invalid stored scope privacy"))?,
            };
            let matches_scope = request.scope.as_ref().is_none_or(|name| name == &scope);
            let matches_level = request.privacy.is_none_or(|limit| level <= limit);
            if let Some(limit) = request.privacy
                && request.scope.is_some()
                && matches_scope
                && !matches_level
            {
                return Err(Error::usage(format!(
                    "literal scope has privacy {}; requested limit is {}",
                    level.as_str(),
                    limit.as_str()
                ))
                .with_details(json!({"required_privacy":level})));
            }
            if matches_scope && matches_level {
                scopes.insert(scope, level);
                *coverage.included.entry(level).or_default() += 1;
            } else {
                *coverage.omitted.entry(level).or_default() += 1;
            }
        }
        if scopes.is_empty() && request.selected() {
            return Err(Error::usage(if request.scope.is_some() {
                "literal scope does not exist; export does not expand patterns"
            } else {
                "privacy selection includes no scopes"
            }));
        }
        Ok(Self { scopes, coverage })
    }
}

pub(crate) async fn export(
    server: &Server,
    request: ExportRequest,
    mut context: RequestContext,
) -> Result<ExportResult> {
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
    let policy = server.policy.clone();
    server
        .store
        .read(move |conn| {
            let mut jsonl = String::new();
            let result = write_export(conn, &request, &policy, |record| {
                let line = serde_json::to_string(&record)
                    .map_err(|_| Error::new("internal_error", "cannot encode export record"))?;
                if jsonl.len() + line.len() + 1 > INLINE_LIMIT {
                    return Err(inline_limit());
                }
                jsonl.push_str(&line);
                jsonl.push('\n');
                Ok(())
            })?;
            Ok(InlineExport {
                jsonl,
                coverage: result.coverage,
                dropped_derivatives: result.dropped_derivatives,
            })
        })
        .await
}

pub(crate) fn inline_limit() -> Error {
    Error::usage("inline JSONL is limited to 5 MiB; use the CLI for larger transfers")
}

/// One relation chosen for export, with its ends named portably (design D18).
/// Compute the greatest subset closed over required premises. Reverse edges let
/// each newly excluded record invalidate its dependents at most once.
fn close_records(
    tx: &Connection,
    include_forgotten: bool,
    visible: &dyn Fn(&str) -> bool,
) -> Result<(HashSet<String>, usize)> {
    let mut ids = HashSet::new();
    let mut stmt = tx.prepare(
        "SELECT m.public_id,s.name FROM memories m JOIN scopes s ON s.id=m.scope_id
         WHERE ?1 OR m.status<>'forgotten'",
    )?;
    let mut rows = stmt.query([include_forgotten])?;
    while let Some(row) = rows.next()? {
        if visible(
            row.get_ref(1)?
                .as_str()
                .map_err(|_| Error::new("store_unavailable", "invalid stored scope name"))?,
        ) {
            ids.insert(row.get::<_, String>(0)?);
        }
    }
    let mut stmt = tx.prepare(
        "SELECT r.from_id,r.to_id,s.name,r.to_kind,
                r.source_version IS NULL OR m.version=r.source_version OR v.version IS NOT NULL
         FROM relations r JOIN scopes s ON s.id=r.scope_id
         LEFT JOIN memories m ON m.public_id=r.to_id AND r.to_kind='memory'
         LEFT JOIN memory_versions v ON v.memory_id=m.id AND v.version=r.source_version
         WHERE r.relation='derived_from' AND r.from_kind='memory'",
    )?;
    let mut rows = stmt.query([])?;
    let mut remove = Vec::new();
    let mut dependents = HashMap::<String, Vec<String>>::new();
    while let Some(row) = rows.next()? {
        let dependent: String = row.get(0)?;
        if !ids.contains(&dependent) {
            continue;
        }
        let premise: String = row.get(1)?;
        if !ids.contains(&premise)
            || !visible(&row.get::<_, String>(2)?)
            || row.get::<_, String>(3)? != "memory"
            || !row.get::<_, Option<bool>>(4)?.unwrap_or(false)
        {
            remove.push(dependent);
        } else {
            dependents.entry(premise).or_default().push(dependent);
        }
    }
    let before = ids.len();
    while let Some(id) = remove.pop() {
        if ids.remove(&id)
            && let Some(more) = dependents.remove(&id)
        {
            remove.extend(more);
        }
    }
    let dropped = before - ids.len();
    Ok((ids, dropped))
}

struct ExportedRelation {
    record: Value,
    entities: Vec<String>,
}

fn exported_relations(
    tx: &Connection,
    request: &ExportRequest,
    members: Option<&HashSet<String>>,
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
    let shown = |id: &str, status: Option<String>, scope: Option<String>| {
        members.map_or_else(
            || {
                scope.is_some_and(|scope| visible(&scope))
                    && (request.include_forgotten || status.as_deref() != Some("forgotten"))
            },
            |ids| ids.contains(id),
        )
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
                    if !to || relation != "derived_from" || members.is_some() {
                        break;
                    }
                } else if !shown(&id, row.get(status)?, scope) {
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
            && shown(&evidence, row.get(17)?, row.get(18)?)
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
    members: Option<&HashSet<String>>,
    relations: &[ExportedRelation],
) -> Result<Vec<Value>> {
    let mut wanted = relations
        .iter()
        .flat_map(|r| r.entities.iter().cloned())
        .collect::<HashSet<_>>();
    let mut mentioned = tx.prepare(
        "SELECT e.public_id,m.public_id,m.status FROM (
            SELECT memory_id,entity_id FROM memory_entities
            UNION SELECT memory_id,from_entity FROM memory_projections
            UNION SELECT memory_id,to_entity FROM memory_projections
         ) owners JOIN entities e ON e.id=owners.entity_id
         JOIN memories m ON m.id=owners.memory_id",
    )?;
    let mut rows = mentioned.query([])?;
    while let Some(row) = rows.next()? {
        let included = if let Some(ids) = members {
            ids.contains(&row.get::<_, String>(1)?)
        } else {
            request.include_forgotten || row.get::<_, String>(2)? != "forgotten"
        };
        if included {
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
        if !(wanted.contains(&public_id) || (curated && members.is_none())) {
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

fn export_bindings(
    tx: &Connection,
    plan: &ExportPlan,
) -> Result<BTreeMap<(String, String), String>> {
    let mut bindings = BTreeMap::<_, String>::new();
    let mut stmt = tx.prepare("SELECT package,pattern,created_at FROM package_bindings")?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let (package, pattern, created_at): (String, String, String) =
            (row.get(0)?, row.get(1)?, row.get(2)?);
        if !plan.coverage.partial {
            bindings.insert((package, pattern), created_at);
            continue;
        }
        for scope in plan
            .scopes
            .keys()
            .filter(|s| model::scope_matches(&pattern, s))
        {
            if model::is_scope_pattern(scope) {
                return Err(Error::usage(
                    "a selected scope's package binding cannot be represented literally",
                ));
            }
            let date = bindings
                .entry((package.clone(), scope.clone()))
                .or_insert_with(|| created_at.clone());
            if created_at < *date {
                date.clone_from(&created_at);
            }
        }
    }
    Ok(bindings)
}

fn write_export(
    conn: &Connection,
    request: &ExportRequest,
    policy: &ScopePolicy,
    mut emit: impl FnMut(Value) -> Result<()>,
) -> Result<ExportResult> {
    let tx = conn.unchecked_transaction()?;
    let now = model::timestamp(model::now());
    let plan = ExportPlan::resolve(&tx, request, policy)?;
    let bindings = export_bindings(&tx, &plan)?;
    let packages = plan.coverage.partial.then(|| {
        bindings
            .keys()
            .map(|(package, _)| package.as_str())
            .collect()
    });
    let catalog = Catalog::load_packages(&tx, packages.as_ref())?;
    let visible = |scope: &str| plan.scopes.contains_key(scope);
    let (members, dropped_derivatives) = if plan.coverage.partial {
        let (ids, dropped) = close_records(&tx, request.include_forgotten, &visible)?;
        (Some(ids), dropped)
    } else {
        (None, 0)
    };
    let mut result = ExportResult {
        coverage: plan.coverage,
        dropped_derivatives,
        ..ExportResult::default()
    };
    emit(
        json!({"type":"header","format":"memi-export","version":FORMAT_VERSION,"schema":SCHEMA,
        "exported_at":now, "partial":result.coverage.partial, "included":result.coverage.included,
        "omitted":result.coverage.omitted}),
    )?;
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
    for ((package, pattern), created_at) in bindings {
        emit(
            json!({"type":"binding","package":package,"pattern":pattern,"created_at":created_at}),
        )?;
        result.bindings += 1;
    }
    let mut scopes =
        tx.prepare("SELECT name,created_at,updated_at,description FROM scopes ORDER BY name")?;
    let mut rows = scopes.query([])?;
    while let Some(row) = rows.next()? {
        let scope: String = row.get(0)?;
        if let Some(privacy) = plan.scopes.get(&scope) {
            let created_at: String = row.get(1)?;
            let updated_at: String = row.get(2)?;
            let description: Option<String> = row.get(3)?;
            emit(
                json!({"type":"scope","name":scope,"description":description,"privacy":privacy,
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
    let relations = exported_relations(&tx, request, members.as_ref(), &visible)?;
    for record in entity_records(&tx, request, members.as_ref(), &relations)? {
        emit(record)?;
        result.entities += 1;
    }
    let config = if request.include_vectors && queue::table_exists(&tx)? {
        identity(&tx)?
    } else {
        None
    };
    let catalog = crate::vocab::Catalog::load(&tx)?;
    let mut memories = tx.prepare(&format!("SELECT mem.*, raw.summary_defaulted,raw.status_before_forget,raw.managed_fingerprint,raw.idempotency_key,raw.explicit_entities_json,
        c.started_at AS cleanup_started_at, c.embedding_dropped AS cleanup_embedding_dropped
        FROM ({SELECT_MEMORY}) mem JOIN memories raw ON raw.id=mem.id
        LEFT JOIN memory_cleanup c ON c.memory_id=raw.id
        WHERE (?1 OR raw.status<>'forgotten') ORDER BY raw.public_id"))?;
    let mut versions = tx.prepare("SELECT version,snapshot_json,replaced_at FROM memory_versions WHERE memory_id=?1 ORDER BY version")?;
    let mut rows = memories.query([request.include_forgotten])?;
    while let Some(row) = rows.next()? {
        if let Some(ids) = &members
            && !ids.contains(&row.get::<_, String>(1)?)
        {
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
        if let Some(started) = row.get::<_, Option<String>>("cleanup_started_at")? {
            record["cleanup_started_at"] = json!(started);
            if let Some(timing) = memory
                .type_name
                .as_deref()
                .and_then(|name| catalog.memory_type(&memory.scope, name))
                .and_then(|(_, ty)| ty.forget.as_ref())
                .and_then(crate::vocab::TypeForget::timing)
            {
                record["cleanup_rule"] = json!(timing);
            }
        }
        if row.get::<_, Option<bool>>("cleanup_embedding_dropped")? == Some(true) {
            record["cleanup_embedding_dropped"] = json!(true);
        }
        if row.get::<_, bool>("identity_released")? {
            record["identity_released"] = json!(true);
        }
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
            if snapshot["id"] != memory.id || snapshot["scope"] != memory.scope {
                return Err(Error::new(
                    "store_unavailable",
                    "version snapshot owner does not match",
                ));
            }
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
                let (size, truncated): (Option<i64>, Option<bool>) = tx.query_row(
                    "SELECT chunk_chars,truncated FROM memory_embeddings WHERE memory_id=?1",
                    [rowid],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )?;
                emit(
                    json!({"type":"vectors","id":memory.id,"embedding":config,"chunks":chunks,
                    "chunk_chars":size,"truncated":truncated.unwrap_or_default()}),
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
