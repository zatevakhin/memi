use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    sync::Arc,
};

use rusqlite::{Connection, OptionalExtension, Transaction, params};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{EmbeddingIdentity, FORMAT_VERSION, INLINE_LIMIT, identity, inline_limit};
use crate::{
    embed::{EmbedClient, queue, worker::vector_blob},
    error::{Error, Result},
    model::{self, Memory},
    ops::{Metadata, Operation, Toolset, changes::write_meta, typed_write},
    retrieval::Privacy,
    server::{ScopePolicy, Server},
    store::{SCHEMA, entities, events::Outbox, records},
    vocab::{CORE, CaseRule, Catalog, Definition, MEMORY, RESERVED_RELATIONS, Violation},
};

pub(crate) const BATCH_SIZE: usize = 1000;

#[derive(Clone, Copy, Default, PartialEq, Serialize, Deserialize, JsonSchema, clap::ValueEnum)]
#[serde(rename_all = "snake_case")]
pub enum Conflict {
    #[default]
    Skip,
    Replace,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct Header {
    #[serde(rename = "type")]
    kind: String,
    format: String,
    version: u32,
    schema: u32,
    exported_at: String,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    partial: Option<bool>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    included: Option<ScopeCounts>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    omitted: Option<ScopeCounts>,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ScopeCounts {
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    normal: Option<u64>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    private: Option<u64>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    confidential: Option<u64>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, JsonSchema)]
struct InputCoverage {
    partial: Option<bool>,
    included: Option<ScopeCounts>,
    omitted: Option<ScopeCounts>,
}

fn present<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    deserializer: D,
) -> std::result::Result<Option<T>, D::Error> {
    T::deserialize(deserializer).map(Some)
}

impl Header {
    pub(crate) fn parse(line: &str) -> Result<Self> {
        let header: Self = serde_json::from_str(line)
            .map_err(|_| Error::usage("expected a memi-export header"))?;
        header.check()?;
        Ok(header)
    }

    pub(crate) fn partial(&self) -> bool {
        self.partial == Some(true)
    }

    pub(crate) fn result(&self) -> ImportResult {
        ImportResult {
            input_coverage: InputCoverage {
                partial: self.partial,
                included: self.included.clone(),
                omitted: self.omitted.clone(),
            },
            ..ImportResult::default()
        }
    }

    fn check(&self) -> Result<()> {
        if self.kind != "header" || self.format != "memi-export" {
            return Err(Error::usage("expected a memi-export header"));
        }
        // D18, decision 5: only the current format imports; there is no older-format path.
        if self.version != FORMAT_VERSION || self.schema != SCHEMA {
            return Err(Error::usage(format!(
                "memi-export version {} with schema {} is not supported; this memi imports only version {FORMAT_VERSION} with schema {SCHEMA}",
                self.version, self.schema
            ))
            .with_details(json!({"version": self.version, "schema": self.schema,
                "supported": {"version": FORMAT_VERSION, "schema": SCHEMA}})));
        }
        model::parse_timestamp(&self.exported_at)?;
        Ok(())
    }
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ImportRequest {
    pub header: Header,
    pub records: Vec<Value>,
    #[serde(default)]
    pub on_conflict: Conflict,
    /// Memory IDs refused by earlier batches of the same import, so that the relations to
    /// them are refused with `end_rejected` (design D8).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rejected_memories: Vec<String>,
    /// Set on the last batch of an import: uncurated entities that nothing references are
    /// removed then (design D13), such as those of entity records whose memories were refused.
    /// Earlier batches keep them, since their memories may follow in a later batch.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub last: bool,
    /// A continued import uses only ownership recorded on this control connection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first: Option<bool>,
    /// Declared literal scopes for binding rows in this batch (bindings precede scope rows).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub binding_scopes: Vec<String>,
}

/// A record refused by the vocabularies (design D8, D18).
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct Rejected {
    /// Record type: `vocabulary`, `binding`, `entity`, `memory` or `relation`.
    pub record: String,
    /// The record's ID: the memory ID, the entity ID or key, the vocabulary name, or a
    /// relation's `from` end.
    pub id: String,
    /// The rule the record breaks, as `package check` names it.
    pub rule: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggestion: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct InlineImport {
    /// Contents of a memi JSONL export, up to 5 MiB.
    jsonl: String,
    /// Skip existing records by default, or replace them.
    #[serde(default)]
    on_conflict: Conflict,
}

#[derive(Default, Serialize, Deserialize, JsonSchema)]
pub struct ImportResult {
    pub imported: usize,
    pub skipped: usize,
    pub replaced: usize,
    /// Noncurrent memories inserted or replaced, excluding versions and relations.
    #[serde(default)]
    pub historical: usize,
    pub committed: usize,
    #[serde(default)]
    input_coverage: InputCoverage,
    /// Existing scope levels retained over a lower declaration in the file.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    retained_privacy: BTreeMap<String, Privacy>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skipped_ids: Vec<String>,
    /// Premise snapshots that collided with different local evidence; carried to later batches.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) conflicting_versions: Vec<(String, i64)>,
    /// Records refused by the vocabularies; the CLI exits 3 when this is not empty.
    #[serde(default)]
    pub rejected: Vec<Rejected>,
    /// Vocabularies that exist with another definition; they are left unchanged.
    #[serde(default)]
    pub packages_differ: Vec<String>,
}

impl ImportResult {
    pub(crate) fn add(&mut self, other: Self) {
        self.imported += other.imported;
        self.skipped += other.skipped;
        self.replaced += other.replaced;
        self.historical += other.historical;
        self.committed += other.committed;
        self.retained_privacy.extend(other.retained_privacy);
        self.ids.extend(other.ids);
        self.skipped_ids.extend(other.skipped_ids);
        self.conflicting_versions.extend(other.conflicting_versions);
        self.rejected.extend(other.rejected);
        for name in other.packages_differ {
            if !self.packages_differ.contains(&name) {
                self.packages_differ.push(name);
            }
        }
    }

    /// IDs of the memories refused so far, for the next batch's request.
    pub(crate) fn rejected_memories(&self) -> Vec<String> {
        self.rejected
            .iter()
            .filter(|r| r.record == "memory")
            .map(|r| r.id.clone())
            .collect()
    }

    /// Excludes dependent records and baselines that earlier import batches could not restore.
    pub(crate) fn exclude_skipped(&self, records: &mut Vec<Value>) {
        let rejected = self.rejected_memories();
        if self.skipped_ids.is_empty()
            && rejected.is_empty()
            && self.conflicting_versions.is_empty()
        {
            return;
        }
        let skipped = self
            .skipped_ids
            .iter()
            .chain(&rejected)
            .map(String::as_str)
            .collect::<HashSet<_>>();
        let conflicting = self
            .conflicting_versions
            .iter()
            .map(|(id, version)| (id.as_str(), *version))
            .collect::<HashSet<_>>();
        records.retain_mut(|record| {
            if record["relation"] == "derived_from"
                && record["to"]["memory"].as_str().is_some_and(|id| {
                    skipped.contains(id)
                        || record["source_version"]
                            .as_i64()
                            .is_some_and(|version| conflicting.contains(&(id, version)))
                })
                && let Some(record) = record.as_object_mut()
            {
                record.remove("source_version");
            }
            !matches!(record["type"].as_str(), Some("version" | "vectors"))
                || record["id"].as_str().is_none_or(|id| !skipped.contains(id))
        });
    }
}

impl Operation for ImportRequest {
    type Output = ImportResult;
    const META: Metadata = Metadata {
        toolset: Toolset::Admin,
        ..write_meta("import", &["import"], "memory_import", true)
    };
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Record {
    Scope {
        name: String,
        description: Option<String>,
        #[serde(default, deserialize_with = "present")]
        privacy: Option<Privacy>,
        created_at: String,
        updated_at: Option<String>,
    },
    Memory(Box<PortableMemory>),
    SavedView {
        scope: String,
        name: String,
        definition: Value,
        revision: i64,
        created_at: String,
        updated_at: String,
    },
    Package {
        definition: Box<Definition>,
        version: i64,
        created_at: Option<String>,
        updated_at: Option<String>,
    },
    Binding {
        package: String,
        pattern: String,
        created_at: Option<String>,
    },
    Entity(Box<PortableEntity>),
    Version {
        id: String,
        version: i64,
        snapshot: Box<Memory>,
        replaced_at: String,
    },
    Relation(Box<PortableRelation>),
    Vectors {
        id: String,
        embedding: EmbeddingIdentity,
        chunks: Vec<Vec<f32>>,
        chunk_chars: Option<usize>,
        #[serde(default)]
        truncated: bool,
    },
}

#[derive(Deserialize)]
struct PortableMemory {
    #[serde(flatten)]
    memory: Memory,
    #[serde(default)]
    summary_defaulted: bool,
    status_before_forget: Option<String>,
    cleanup_started_at: Option<String>,
    cleanup_rule: Option<(String, bool)>,
    #[serde(default)]
    cleanup_embedding_dropped: bool,
    #[serde(default)]
    identity_released: bool,
    managed_fingerprint: Option<String>,
    idempotency_key: Option<String>,
    /// Typed records: the mentions that are not derived from entity fields.
    explicit_entities: Option<Vec<String>>,
    /// The memory type (`type` names the record kind in the stream).
    memory_type: Option<String>,
}

#[derive(Deserialize)]
struct PortableEntity {
    id: Option<String>,
    key: String,
    #[serde(default = "curated_default")]
    curated: bool,
    name: Option<String>,
    #[serde(default)]
    aliases: Vec<String>,
    description: Option<String>,
    metadata: Option<Value>,
    created_at: Option<String>,
    updated_at: Option<String>,
}

fn curated_default() -> bool {
    true
}

/// A relation end: `{"memory": "<id>"}` or `{"entity": "<type:key>"}` (design D18).
#[derive(Deserialize, Clone)]
#[serde(rename_all = "snake_case")]
enum EndRef {
    Memory(String),
    Entity(String),
}

impl EndRef {
    fn label(&self) -> &str {
        match self {
            Self::Memory(value) | Self::Entity(value) => value,
        }
    }
}

#[derive(Deserialize)]
struct PortableRelation {
    from: EndRef,
    to: EndRef,
    relation: String,
    role: Option<String>,
    since: Option<String>,
    until: Option<String>,
    evidence: Option<String>,
    scope: Option<String>,
    created_at: String,
    source_version: Option<i64>,
}

fn decode_record(mut value: Value) -> Result<Record> {
    if value["type"] == "memory" {
        let object = value.as_object_mut().unwrap();
        for (key, default) in [
            ("kind", json!("note")),
            ("source", json!("import")),
            ("entities", json!([])),
            ("topics", json!([])),
            ("connections", json!([])),
            ("pinned", json!(false)),
            ("importance", json!(0.5)),
            ("metadata", json!({})),
            ("state", json!("live")),
            ("version", json!(1)),
            ("usage", json!(model::Usage::default())),
            ("embedding", json!({"state":"disabled"})),
        ] {
            object.entry(key).or_insert(default);
        }
        let created = object.get("created_at").cloned().unwrap_or(Value::Null);
        object.entry("updated_at").or_insert(created);
        if !object.contains_key("summary")
            && let Some(text) = object.get("text").and_then(Value::as_str)
        {
            let summary = model::default_summary(text);
            object.insert("summary".into(), json!(summary));
            object.insert("summary_defaulted".into(), json!(true));
        }
    }
    // Keep arbitrary metadata out of the tagged enum's Serde content buffer.
    let record_type = value["type"].as_str();
    let has_importance = matches!(record_type, Some("memory" | "version"));
    let data = match record_type {
        Some("memory" | "entity") => Some(&mut value),
        Some("version") => value.get_mut("snapshot"),
        Some("vectors") => {
            if let Some(chunks) = value.get_mut("chunks").and_then(Value::as_array_mut) {
                for coordinate in chunks.iter_mut().filter_map(Value::as_array_mut).flatten() {
                    crate::ops::normalize_buffered_float(coordinate);
                }
            }
            None
        }
        _ => None,
    };
    let metadata = data.and_then(|data| {
        if has_importance && let Some(importance) = data.get_mut("importance") {
            crate::ops::normalize_buffered_float(importance);
        }
        data.get_mut("metadata").map(Value::take)
    });
    let mut record: Record =
        serde_json::from_value(value).map_err(|_| Error::usage("invalid import record"))?;
    if let Some(metadata) = metadata {
        match &mut record {
            Record::Memory(portable) => portable.memory.metadata = metadata,
            Record::Version { snapshot, .. } => snapshot.metadata = metadata,
            Record::Entity(entity) if !metadata.is_null() => entity.metadata = Some(metadata),
            _ => {}
        }
    }
    Ok(record)
}

pub(crate) fn parse_record(line: &str) -> Result<Value> {
    let invalid = |_| Error::usage("invalid JSONL record");
    let value = serde_json::from_str::<crate::package_file::JsonValue>(line)
        .map_err(invalid)?
        .0;
    if value["type"] == "scope" {
        // The general JSON reader keeps the last duplicate key. Check the original
        // declaration so conflicting privacy fields cannot silently overwrite one another.
        serde_json::from_str::<Record>(line).map_err(invalid)?;
    }
    Ok(value)
}

pub(crate) struct ScopeDeclarations(Connection);

impl ScopeDeclarations {
    pub(crate) fn new() -> Result<Self> {
        let db = Connection::open("")?;
        db.execute_batch("PRAGMA temp_store=FILE; CREATE TABLE declarations(name TEXT PRIMARY KEY, privacy TEXT NOT NULL)")?;
        Ok(Self(db))
    }

    pub(crate) fn check(&self, value: &Value) -> Result<()> {
        if value["type"] != "scope" {
            return Ok(());
        }
        let Record::Scope {
            name,
            privacy,
            created_at,
            updated_at,
            ..
        } = decode_record(value.clone())?
        else {
            unreachable!("scope record")
        };
        model::validate_scope(&name)?;
        timestamps(&[Some(&created_at), updated_at.as_deref()])?;
        let level = privacy.map_or("", Privacy::as_str);
        if self.0.execute("INSERT INTO declarations VALUES (?1,?2) ON CONFLICT(name) DO UPDATE SET privacy=excluded.privacy WHERE privacy=excluded.privacy", params![name, level])? == 0 {
            return Err(Error::usage("conflicting scope privacy declarations in import"));
        }
        Ok(())
    }

    pub(crate) fn binding_scopes(&self, records: &[Value]) -> Result<Vec<String>> {
        let mut scopes = Vec::new();
        let mut exists = self
            .0
            .prepare_cached("SELECT 1 FROM declarations WHERE name=?1")?;
        for record in records.iter().filter(|row| row["type"] == "binding") {
            if let Some(pattern) = record["pattern"].as_str()
                && exists.exists([pattern])?
            {
                scopes.push(pattern.to_owned());
            }
        }
        Ok(scopes)
    }
}

fn unsafe_merge(message: &str) -> Error {
    Error::new("conflict", message)
}

// The journal lives only for the import, not in the destination or a protocol manifest.
// SQLite keeps its growing index on private temporary storage.
#[derive(Clone, Default)]
pub(crate) struct ImportSession(Arc<tokio::sync::Mutex<Option<Connection>>>);

fn owner_db() -> Result<Connection> {
    let db = Connection::open("")?;
    db.execute_batch(
        "PRAGMA temp_store=FILE;
         CREATE TABLE owners(id TEXT PRIMARY KEY, rowid_at_import INTEGER, fingerprint TEXT);
         CREATE TABLE entity_claims(id TEXT PRIMARY KEY, type TEXT, key TEXT)",
    )?;
    Ok(db)
}

fn owner_fingerprint(memory: &Memory, portable_fields: &Value) -> Result<String> {
    let mut value = crate::ops::encode(memory)?;
    if let Some(fields) = value.as_object_mut() {
        // Reads and embedding workers can change these without changing the owner.
        fields.remove("usage");
        fields.remove("embedding");
        // These are derived on reads or during restore.
        fields.remove("validation");
        fields.remove("rendered_text");
        if memory.state == "expired" {
            fields.insert("state".into(), json!("live"));
        }
    }
    Ok(model::text_hash(
        &json!([value, portable_fields]).to_string(),
    ))
}

fn owner_fields(tx: &Connection, rowid: i64) -> Result<Value> {
    Ok(tx.query_row(
        "SELECT summary_defaulted, status_before_forget, managed_fingerprint, idempotency_key, explicit_entities_json FROM memories WHERE id=?1",
        [rowid],
        |row| {
            let explicit: Option<String> = row.get(4)?;
            Ok(json!([
                row.get::<_, bool>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, Option<String>>(3)?,
                explicit.and_then(|text| serde_json::from_str::<Vec<String>>(&text).ok()),
            ]))
        },
    )?)
}

pub(crate) async fn inline(server: &Server, input: InlineImport) -> Result<ImportResult> {
    if input.jsonl.len() > INLINE_LIMIT {
        return Err(inline_limit());
    }
    let mut lines = input.jsonl.lines();
    let header = Header::parse(lines.next().unwrap_or_default())?;
    // Reject invalid JSON before starting, then use the same transaction batches as the CLI.
    let declarations = ScopeDeclarations::new()?;
    let mut records = Vec::new();
    let mut body = Vec::new();
    for line in lines.filter(|line| !line.trim().is_empty()) {
        let record = parse_record(line)?;
        if record["type"] == "scope" {
            declarations.check(&record)?;
            records.push(record);
        } else {
            body.push(record);
        }
    }
    records.extend(body);
    let session = ImportSession::default();
    let partial = header.partial() || server.policy.restricted();
    let mut total = header.result();
    let batches = records.len().div_ceil(BATCH_SIZE);
    for (index, batch) in records.chunks(BATCH_SIZE).enumerate() {
        let mut records = batch.to_vec();
        if !partial {
            total.exclude_skipped(&mut records);
        }
        let binding_scopes = declarations.binding_scopes(&records)?;
        let result = import(
            server,
            ImportRequest {
                header: header.clone(),
                records,
                on_conflict: input.on_conflict,
                rejected_memories: if partial {
                    vec![]
                } else {
                    total.rejected_memories()
                },
                last: index + 1 == batches,
                first: Some(index == 0),
                binding_scopes,
            },
            session.clone(),
        )
        .await
        .map_err(|error| error.with_recovery(json!({"committed":total.committed})))?;
        total.add(result);
    }
    total.ids.clear();
    total.skipped_ids.clear();
    total.conflicting_versions.clear();
    Ok(total)
}

pub(crate) async fn import(
    server: &Server,
    request: ImportRequest,
    session: ImportSession,
) -> Result<ImportResult> {
    request.header.check()?;
    if server.read_only {
        return Err(Error::new("read_only", "server is read-only"));
    }
    if request.records.len() > BATCH_SIZE {
        return Err(Error::usage("import batches are limited to 1000 records"));
    }
    let records = request
        .records
        .into_iter()
        .map(decode_record)
        .collect::<Result<Vec<_>>>()?;
    let policy = server.policy.clone();
    let partial = request.header.partial() || policy.restricted();
    let mut declarations = BTreeMap::new();
    for record in &records {
        if let Record::Scope { name, privacy, .. } = record {
            model::validate_scope(name)?;
            if matches!(declarations.insert(name.clone(), *privacy), Some(previous) if previous != *privacy)
            {
                return Err(Error::usage(
                    "conflicting scope privacy declarations in import",
                ));
            }
        }
    }
    if request.binding_scopes.len() > records.len() {
        return Err(Error::usage("too many import binding declarations"));
    }
    let embed = server.embed.clone();
    let max_text_bytes = server.max_text_bytes;
    let now = model::timestamp(model::now());
    let mut session = session.0.lock().await;
    // Publish the journal only after the destination commits. A cancelled or failed
    // write drops it, and one-off requests never inherit a previous import's proofs.
    let mut db = if partial {
        Some(match request.first {
            Some(false) => session
                .take()
                .ok_or_else(|| Error::usage("no partial import in progress"))?,
            Some(true) => {
                *session = None;
                owner_db()?
            }
            None => owner_db()?,
        })
    } else {
        None
    };
    let continue_import = request.first.is_some() && !request.last;
    let (result, db) = server
        .store
        .write(move |tx, outbox| {
            let mut journal = db.as_mut().map(Connection::transaction).transpose()?;
            let mut batch = Batch {
                tx,
                outbox,
                now: &now,
                policy: &policy,
                embed: embed.as_deref(),
                conflict: request.on_conflict,
                max_text_bytes,
                result: request.header.result(),
                partial,
                journal: journal.as_deref(),
                binding_scopes: declarations
                    .into_keys()
                    .chain(request.binding_scopes)
                    .collect(),
                changed: BTreeMap::new(),
                skipped: HashSet::new(),
                rejected: request.rejected_memories.into_iter().collect(),
                reindex: false,
            };
            for record in records {
                batch.apply(record)?;
            }
            batch.reindex()?;
            if request.last && !partial {
                // D13: an uncurated entity exists only while something references it.
                entities::prune_all(tx)?;
            }
            let Batch {
                changed,
                result,
                outbox,
                ..
            } = batch;
            for (scope, ids) in changed {
                outbox.append(tx, &now, "import.completed", Some(scope), ids, json!({}))?;
            }
            if let Some(journal) = journal.take() {
                journal.commit()?;
            }
            drop(journal);
            Ok((result, db))
        })
        .await?;
    if continue_import && db.is_some() {
        *session = db;
    }
    if server.embed.is_some() && !result.ids.is_empty() {
        server.embedding_worker.wake.notify_one();
    }
    Ok(result)
}

struct Batch<'a, 'tx> {
    tx: &'a Transaction<'tx>,
    outbox: &'a mut Outbox,
    now: &'a str,
    policy: &'a ScopePolicy,
    embed: Option<&'a EmbedClient>,
    conflict: Conflict,
    max_text_bytes: usize,
    result: ImportResult,
    partial: bool,
    journal: Option<&'a Connection>,
    binding_scopes: HashSet<String>,
    changed: BTreeMap<i64, Vec<String>>,
    skipped: HashSet<String>,
    /// Memories refused by the vocabularies in this import (design D8).
    rejected: HashSet<String>,
    /// Vocabularies, bindings or aliases changed: stored memories need re-resolving.
    reindex: bool,
}

impl Batch<'_, '_> {
    fn apply(&mut self, record: Record) -> Result<()> {
        let tx = self.tx;
        if matches!(record, Record::Memory(_) | Record::Relation(_)) {
            self.reindex()?;
        }
        match record {
            Record::Package {
                definition,
                version,
                created_at,
                updated_at,
            } => return self.vocabulary(*definition, version, created_at, updated_at),
            Record::Binding {
                package,
                pattern,
                created_at,
            } => return self.binding(package, pattern, created_at),
            Record::Entity(entity) => return self.entity(*entity),
            Record::Relation(relation) => return self.relation(*relation),
            Record::Scope {
                name,
                description,
                privacy,
                created_at,
                updated_at,
            } => self.scope(
                &name,
                description,
                privacy,
                &created_at,
                updated_at.as_deref(),
            )?,
            Record::Memory(portable) => {
                self.memory(*portable)?;
                return Ok(());
            }
            Record::SavedView {
                scope,
                name,
                definition,
                revision,
                created_at,
                updated_at,
            } => {
                model::validate_scope(&scope)?;
                self.policy.check(&scope)?;
                timestamps(&[Some(&created_at), Some(&updated_at)])?;
                if revision < 1 {
                    return Err(Error::usage("invalid saved view in import"));
                }
                crate::views::name(&name, "saved view")?;
                if crate::views::is_operation(&definition) || definition.get("lua").is_some() {
                    let raw = crate::views::untag_operation(definition.clone());
                    crate::views::validate_program(&format!("saved definition `{name}`"), &raw)?;
                } else {
                    serde_json::from_value::<crate::views::ViewDef>(definition.clone()).map_err(
                        |error| Error::usage(format!("invalid saved view `{name}`: {error}")),
                    )?;
                }
                tx.execute(
                    "INSERT INTO scopes(name,created_at,updated_at) VALUES (?1,?2,?2) ON CONFLICT(name) DO NOTHING",
                    params![scope, created_at],
                )?;
                let scope_id: i64 =
                    tx.query_row("SELECT id FROM scopes WHERE name=?1", [&scope], |r| {
                        r.get(0)
                    })?;
                let upsert = if self.conflict == Conflict::Replace {
                    "ON CONFLICT(scope_id,name) DO UPDATE SET definition_json=excluded.definition_json,
                     revision=excluded.revision,updated_at=excluded.updated_at"
                } else {
                    "ON CONFLICT(scope_id,name) DO NOTHING"
                };
                tx.execute(
                    &format!("INSERT INTO saved_views(scope_id,name,definition_json,revision,created_at,updated_at)
                    VALUES (?1,?2,?3,?4,?5,?6) {upsert}"),
                    params![scope_id, name, definition.to_string(), revision, created_at, updated_at],
                )?;
            }
            Record::Version {
                id,
                version,
                snapshot,
                replaced_at,
            } => {
                if (!self.partial && self.skipped.contains(&id)) || self.rejected.contains(&id) {
                    return Ok(());
                }
                let (rowid, scope_id) = self.require_id(&id)?;
                self.policy.check(&snapshot.scope)?;
                self.check_scope_identity(scope_id, &snapshot.scope)?;
                snapshot.attribution.validate()?;
                model::validate_references(&snapshot.references)?;
                if snapshot.id != id || snapshot.version != version || version < 1 {
                    return Err(Error::usage(
                        "version snapshot must match its memory ID and version",
                    ));
                }
                model::parse_timestamp(&replaced_at)?;
                let inserted = tx.execute("INSERT INTO memory_versions(memory_id,version,snapshot_json,replaced_at) VALUES (?1,?2,?3,?4)
                    ON CONFLICT(memory_id,version) DO NOTHING", params![rowid, version, json!(snapshot).to_string(), replaced_at])?;
                if inserted == 0 {
                    let local: String = tx.query_row(
                        "SELECT snapshot_json FROM memory_versions WHERE memory_id=?1 AND version=?2",
                        params![rowid, version],
                        |row| row.get(0),
                    )?;
                    if !Memory::from_snapshot(&local)
                        .is_ok_and(|prior| prior.same_evidence(&snapshot))
                    {
                        if self.partial {
                            return Err(unsafe_merge(
                                "partial import conflicts with local history",
                            ));
                        }
                        self.result.conflicting_versions.push((id, version));
                    }
                }
            }
            Record::Vectors {
                id,
                embedding,
                chunks,
                chunk_chars,
                truncated,
            } => {
                if (!self.partial && self.skipped.contains(&id)) || self.rejected.contains(&id) {
                    return Ok(());
                }
                let (rowid, scope_id) = self.require_id(&id)?;
                if queue::type_excluded(tx, rowid)? || tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM memory_cleanup WHERE memory_id=?1 AND embedding_dropped)", [rowid], |r| r.get::<_, bool>(0))? {
                    return Ok(());
                }
                if let Some(embed) = self.embed
                    && identity(tx)?.as_ref() == Some(&embedding)
                {
                    if chunks.is_empty()
                        || chunks.iter().any(|chunk| {
                            chunk.len() != embedding.dims || chunk.iter().any(|n| !n.is_finite())
                        })
                    {
                        return Err(Error::usage(
                            "vector chunks do not match the embedding dimension",
                        ));
                    }
                    let size = chunk_chars.unwrap_or(embed.settings.chunk_chars);
                    if size == 0 {
                        return Err(Error::usage("chunk_chars must be positive"));
                    }
                    let (text, title, updated_at): (String, Option<String>, String) = tx.query_row(
                        "SELECT COALESCE(rendered_text,text),CASE WHEN NOT summary_defaulted THEN summary END,updated_at FROM memories WHERE id=?1", [rowid],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
                    let input = queue::inputs(&embed.settings, &text, title.as_deref(), size);
                    let hash = crate::embed::fingerprint(&input.items);
                    // New and pending memories have no vectors. Looking up absent vectors by
                    // memory ID in vec0 requires a scan, which grows with every imported record.
                    let embedded: Option<Option<String>> = tx
                        .query_row(
                            "SELECT input_fingerprint FROM memory_embeddings WHERE memory_id=?1 AND state='embedded'",
                            [rowid],
                            |row| row.get(0),
                        )
                        .optional()?;
                    if embedded
                        .as_ref()
                        .is_some_and(|prior| prior.as_deref() == Some(&hash))
                    {
                        // Same input, same configuration: keep the stored vectors and their
                        // near-duplicate pairs (a rerun of an import, for example).
                        self.result.committed += 1;
                        return Ok(());
                    }
                    if embedded.is_some() {
                        if self.partial {
                            return Err(unsafe_merge(
                                "partial import conflicts with local vectors",
                            ));
                        }
                        queue::delete_vectors(tx, rowid)?;
                        tx.execute(
                            "DELETE FROM near_duplicates WHERE a_id=?1 OR b_id=?1",
                            [&id],
                        )?;
                    }
                    let mut insert = tx.prepare_cached("INSERT INTO memory_vectors(scope_id,embedding,memory_id,chunk) VALUES (?1,?2,?3,?4)")?;
                    for (chunk, vector) in chunks.iter().enumerate() {
                        insert.execute(params![
                            scope_id,
                            vector_blob(vector),
                            rowid,
                            chunk as i64
                        ])?;
                    }
                    tx.execute("INSERT OR REPLACE INTO memory_embeddings(memory_id,state,input_fingerprint,chunk_chars,chunks,truncated,updated_at)
                        VALUES (?1,'embedded',?2,?3,?4,?5,?6)", params![rowid, hash, size as i64, chunks.len() as i64, truncated, updated_at])?;
                }
            }
        }
        self.result.committed += 1;
        Ok(())
    }

    fn scope(
        &mut self,
        name: &str,
        description: Option<String>,
        privacy: Option<Privacy>,
        created_at: &str,
        updated_at: Option<&str>,
    ) -> Result<()> {
        self.policy.check(name)?;
        let updated_at = updated_at.unwrap_or(created_at);
        timestamps(&[Some(created_at), Some(updated_at)])?;
        let tx = self.tx;
        tx.execute("INSERT INTO scopes(name,created_at,updated_at,description) VALUES (?1,?2,?3,?4) ON CONFLICT(name) DO NOTHING", params![name, created_at, updated_at, description])?;
        let (id, current, stored): (i64, Option<String>, Option<Privacy>) = tx.query_row(
            "SELECT s.id,s.description,p.privacy FROM scopes s LEFT JOIN scope_privacy p ON p.scope_id=s.id WHERE s.name=?1",
            [name], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )?;
        let stored = stored.unwrap_or_default();
        let level = privacy.map_or(stored, |incoming| stored.max(incoming));
        if privacy.is_some_and(|incoming| incoming < stored) {
            self.result.retained_privacy.insert(name.to_owned(), stored);
        }
        let description_changed = self.conflict == Conflict::Replace && description != current;
        if description_changed {
            tx.execute(
                "UPDATE scopes SET description=?2 WHERE id=?1",
                params![id, description],
            )?;
        }
        if description_changed || level != stored {
            tx.execute(
                "UPDATE scopes SET updated_at=?2 WHERE id=?1",
                params![id, updated_at],
            )?;
        }
        if level != stored || description_changed {
            self.scope_updated(id, level)?;
        }
        Ok(())
    }

    fn scope_updated(&mut self, id: i64, privacy: Privacy) -> Result<()> {
        if privacy != Privacy::Normal {
            self.tx.execute("INSERT INTO scope_privacy(scope_id,privacy) VALUES (?1,?2) ON CONFLICT(scope_id) DO UPDATE SET privacy=excluded.privacy", params![id, privacy.as_str()])?;
        }
        self.outbox.append(
            self.tx,
            self.now,
            "scope.updated",
            Some(id),
            vec![],
            json!({}),
        )?;
        Ok(())
    }

    fn check_scope_identity(&self, scope_id: i64, expected: &str) -> Result<()> {
        let matches: bool = self.tx.query_row(
            "SELECT name=?2 FROM scopes WHERE id=?1",
            params![scope_id, expected],
            |row| row.get(0),
        )?;
        if !matches {
            return Err(unsafe_merge("import memory ID belongs to another scope"));
        }
        Ok(())
    }

    fn remember_owner(&self, id: &str, rowid: i64) -> Result<()> {
        if let Some(journal) = self.journal {
            let stored = records::by_id(self.tx, id, self.now)?
                .ok_or_else(|| Error::usage("imported owner is missing"))?;
            journal.execute(
                "INSERT OR REPLACE INTO owners VALUES (?1,?2,?3)",
                params![
                    id,
                    rowid,
                    owner_fingerprint(&stored.memory, &owner_fields(self.tx, rowid)?)?
                ],
            )?;
        }
        Ok(())
    }

    fn require_input_owner(&self, id: &str, local: Option<(i64, i64)>) -> Result<()> {
        if let Some(journal) = self.journal {
            let proof: Option<(i64, String)> = journal
                .query_row(
                    "SELECT rowid_at_import,fingerprint FROM owners WHERE id=?1",
                    [id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            if let (Some((expected_row, expected)), Some((rowid, _))) = (proof, local)
                && rowid == expected_row
                && let Some(stored) = records::by_id(self.tx, id, self.now)?
                && owner_fingerprint(&stored.memory, &owner_fields(self.tx, rowid)?)? == expected
            {
                return Ok(());
            }
            return Err(unsafe_merge(
                "partial import dependency has no matching memory in this import",
            ));
        }
        Ok(())
    }

    fn lookup_id(&self, id: &str) -> Result<Option<(i64, i64)>> {
        if uuid::Uuid::parse_str(id).is_err() {
            return Err(Error::usage("invalid public memory ID"));
        }
        let row: Option<(i64, i64, String)> = self.tx.query_row(
            "SELECT m.id,m.scope_id,s.name FROM memories m JOIN scopes s ON s.id=m.scope_id WHERE m.public_id=?1", [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional()?;
        if let Some((id, scope_id, scope)) = row {
            self.policy.check(&scope)?;
            Ok(Some((id, scope_id)))
        } else {
            Ok(None)
        }
    }

    fn require_id(&self, id: &str) -> Result<(i64, i64)> {
        let local = self.lookup_id(id)?;
        self.require_input_owner(id, local)?;
        local.ok_or_else(|| Error::usage("import record refers to a memory not in the store"))
    }

    fn protect_evidence(&self, rowid: i64, stored: &Memory, incoming: &Memory) -> Result<()> {
        let same = stored.same_evidence(incoming);
        let threatened: bool = self.tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM relations r WHERE
                 (r.evidence_id=?2 AND NOT ?5) OR
                 (r.to_kind='memory' AND r.to_id=?2 AND r.relation='derived_from'
                  AND NOT CASE
                    WHEN r.source_version IS NULL THEN ?5
                    WHEN r.source_version=?3 AND ?3=?4 THEN ?5
                    ELSE r.source_version < ?4 AND EXISTS(SELECT 1 FROM memory_versions v
                        WHERE v.memory_id=?1 AND v.version=r.source_version)
                  END))",
            params![rowid, incoming.id, stored.version, incoming.version, same],
            |r| r.get(0),
        )?;
        if threatened {
            return Err(unsafe_merge(
                "partial import replacement would affect local evidence",
            ));
        }
        Ok(())
    }

    fn memory(&mut self, mut portable: PortableMemory) -> Result<()> {
        let tx = self.tx;
        let incoming_fields = self.partial.then(|| {
            json!([
                portable.summary_defaulted,
                portable.status_before_forget,
                portable.managed_fingerprint,
                portable.idempotency_key,
                portable.explicit_entities,
            ])
        });
        let memory = &mut portable.memory;
        memory.type_name = portable.memory_type.take();
        if memory.expires_at_source.is_none() && memory.expires_at.is_some() {
            memory.expires_at_source = Some(model::ExpirySource::Manual);
        }
        model::validate_scope(&memory.scope)?;
        self.policy.check(&memory.scope)?;
        let existing = self.lookup_id(&memory.id)?;
        if let Some((_, scope_id)) = existing {
            self.check_scope_identity(scope_id, &memory.scope)?;
        }
        if let Some(journal) = self.journal {
            journal.execute("DELETE FROM owners WHERE id=?1", [&memory.id])?;
        }
        let identity_released = portable.identity_released
            && memory.state == "expired"
            && memory.expires_at.is_some()
            && memory.type_name.is_some();
        let incoming_historical = identity_released
            || is_historical(&memory.state, memory.expires_at.as_deref(), self.now);
        if incoming_historical {
            for key in memory
                .entities
                .iter()
                .chain(portable.explicit_entities.iter().flatten())
            {
                check_historical_entity(key)?;
            }
        } else {
            // D8: refuse a violating current memory whole, with its versions and vectors.
            let resolved = entities::with_resolver(tx, |resolver| {
                let mut canonical = Vec::with_capacity(memory.entities.len());
                for value in &memory.entities {
                    match resolver.resolve(&memory.scope, value)? {
                        Ok(form) => {
                            if !canonical.contains(&form) {
                                canonical.push(form);
                            }
                        }
                        Err(violation) => return Ok(Err((value.clone(), violation))),
                    }
                }
                Ok(Ok(canonical))
            })?;
            match resolved {
                Ok(canonical) => memory.entities = canonical,
                Err((value, violation)) => {
                    let id = memory.id.clone();
                    self.rejected.insert(id.clone());
                    self.reject("memory", id, &violation, Some(value));
                    return Ok(());
                }
            }
        }
        if let Some((rowid, _)) = existing.filter(|_| self.conflict == Conflict::Skip) {
            self.result.skipped += 1;
            // D11: a rerun after an interruption must restore what the interrupted run
            // left out. A memory committed unchanged by an earlier batch keeps its version
            // and vector records, which may follow in a later batch; both are idempotent.
            let stored = records::by_id(tx, &memory.id, self.now)?;
            let unchanged = if let Some(incoming_fields) = &incoming_fields {
                if portable.summary_defaulted
                    && let Some(name) = memory.type_name.as_deref()
                {
                    let summary = entities::with_resolver(tx, |resolver| {
                        Ok(resolver
                            .catalog
                            .memory_type(&memory.scope, name)
                            .and_then(|(_, ty)| normalized_generated_summary(memory, ty)))
                    })?;
                    if let Some(summary) = summary {
                        memory.summary = summary;
                    }
                }
                if let Some(stored) = stored {
                    owner_fingerprint(&stored.memory, &owner_fields(tx, rowid)?)?
                        == owner_fingerprint(memory, incoming_fields)?
                } else {
                    false
                }
            } else {
                stored.is_some_and(|stored| {
                    stored.memory.version == memory.version
                        && stored.memory.updated_at == memory.updated_at
                        && stored.memory.same_evidence(memory)
                })
            };
            if unchanged {
                self.remember_owner(&memory.id, rowid)?;
            } else if !self.partial {
                self.skipped.insert(memory.id.clone());
                self.result.skipped_ids.push(memory.id.clone());
            }
            return Ok(());
        }
        let incoming_expiry = memory.expires_at.clone();
        if memory.expires_at_source != Some(model::ExpirySource::Manual)
            && matches!(memory.state.as_str(), "live" | "expired")
            && let Some(name) = memory.type_name.as_deref()
        {
            let ty = entities::with_resolver(tx, |resolver| {
                Ok(resolver
                    .catalog
                    .memory_type(&memory.scope, name)
                    .map(|(_, ty)| ty.clone()))
            })?;
            if ty.as_ref().is_some_and(|ty| ty.expire.is_some())
                || memory.expires_at_source == Some(model::ExpirySource::Type)
            {
                let start = memory
                    .updated_at
                    .parse::<chrono::DateTime<chrono::Utc>>()
                    .map_err(|_| Error::usage("updated_at must be an RFC 3339 timestamp"))?;
                super::super::retention::apply_type_expiry(
                    tx,
                    memory,
                    ty.as_ref(),
                    start,
                    self.now,
                )?;
            }
        }
        let identity_released = identity_released && memory.expires_at.is_some();
        let effective_historical = identity_released
            || is_historical(&memory.state, memory.expires_at.as_deref(), self.now);
        // A newly imposed date cannot bypass validation of an incoming active record.
        let historical = incoming_historical && effective_historical;
        if memory.type_name.is_some() {
            // A typed record may hold only fields.
            if memory.text.len() > self.max_text_bytes {
                return Err(Error::usage("text is too long"));
            }
        } else {
            model::validate_text(&memory.text, self.max_text_bytes)?;
        }
        memory.attribution.validate()?;
        model::validate_references(&memory.references)?;
        if !memory.importance.is_finite()
            || !(0.0..=1.0).contains(&memory.importance)
            || !memory.metadata.is_object()
            || memory.version < 1
        {
            return Err(Error::usage("invalid memory fields in import"));
        }
        let status = match memory.state.as_str() {
            "expired" if memory.expires_at.is_some() => "live",
            status @ ("live" | "superseded" | "invalidated" | "inactive" | "forgotten") => status,
            _ => return Err(Error::usage("invalid memory state in import")),
        };
        if memory.forgotten_by == Some(model::ForgottenBy::Type)
            && (status != "forgotten"
                || portable.status_before_forget.as_deref() != Some("live")
                || !matches!((&memory.expires_at, &memory.forgotten_at), (Some(end), Some(forgotten)) if end <= forgotten))
        {
            return Err(Error::usage(
                "automatic forgetting needs a retained record with an end and a valid forgotten timestamp",
            ));
        }
        if portable
            .status_before_forget
            .as_deref()
            .is_some_and(|s| !matches!(s, "live" | "superseded" | "invalidated" | "inactive"))
        {
            return Err(Error::usage("invalid pre-forget state in import"));
        }
        for time in [
            Some(memory.created_at.as_str()),
            Some(&memory.updated_at),
            memory.consolidated_at.as_deref(),
            memory.expires_at.as_deref(),
            memory.invalidated_at.as_deref(),
            memory.forgotten_at.as_deref(),
            portable.cleanup_started_at.as_deref(),
            memory.usage.last_accessed_at.as_deref(),
            memory.usage.last_used_at.as_deref(),
            memory.usage.last_recalled_at.as_deref(),
        ]
        .into_iter()
        .flatten()
        {
            model::parse_timestamp(time)?;
        }
        // Typed records are checked against the definitions in effect, and a live current
        // record never takes a key another live ID holds, even when replacing by ID.
        let mut typed = None;
        if memory.type_name.is_none() && !memory.fields.is_empty() {
            return Err(Error::usage("import record has `fields` but no `type`"));
        }
        if historical {
            if let Some(name) = memory.type_name.as_deref() {
                // The active definition can supply a derived key for restore, but it does
                // not validate or rewrite the saved fields. Expired records own no key.
                let definition = entities::with_resolver(tx, |resolver| {
                    Ok(resolver
                        .catalog
                        .memory_type(&memory.scope, name)
                        .map(|(_, ty)| ty.clone()))
                })?;
                let key = definition
                    .as_ref()
                    .filter(|_| status != "live")
                    .and_then(|ty| crate::typed::identity_key(ty, &memory.fields));
                typed = Some((definition, key, portable.explicit_entities.take()));
            }
        } else if let Some(name) = memory.type_name.clone() {
            let id = memory.id.clone();
            let found = typed_write::lookup(tx, &memory.scope, &name);
            let Ok(found) = found else {
                self.rejected.insert(id.clone());
                self.refuse("memory", id, "type_unknown", Some(name));
                return Ok(());
            };
            if typed_write::check_kind(tx, &memory.scope, memory.kind.as_str()).is_err() {
                self.rejected.insert(id.clone());
                self.refuse(
                    "memory",
                    id,
                    "kind_unknown",
                    Some(memory.kind.as_str().into()),
                );
                return Ok(());
            }
            // Entity fields follow the rules and aliases of the scope, as on a write, and are
            // stored in canonical form so the identity key and mentions match.
            let scope = memory.scope.clone();
            let mut invalid = None;
            for (field, value) in memory.fields.iter_mut() {
                let Some(def) = found.ty.fields.get(field) else {
                    invalid = Some(field.clone());
                    break;
                };
                if crate::typed::check_value(def, value).is_err() {
                    invalid = Some(field.clone());
                    break;
                }
                if def.field_type == "entity" {
                    let text = value.as_str().unwrap_or_default().to_owned();
                    let resolved =
                        entities::with_resolver(tx, |resolver| resolver.resolve(&scope, &text))?;
                    match resolved {
                        Ok(canonical)
                            if def.accepts.iter().any(|accepted| {
                                canonical.split(':').next() == Some(accepted.as_str())
                            }) =>
                        {
                            *value = Value::String(canonical);
                        }
                        _ => {
                            invalid = Some(field.clone());
                            break;
                        }
                    }
                }
            }
            if let Some(field) = invalid {
                self.rejected.insert(id.clone());
                self.refuse("memory", id, "field_invalid", Some(field));
                return Ok(());
            }
            // Explicit mentions follow the same rules as `entities`; the stored mentions are
            // the explicit ones followed by the field mentions, as on a write.
            // Core references have no field-derived entities, so a missing explicit list
            // (as on a synced page) can be kept without losing the distinction from a list.
            let implicit = found.core_reference && portable.explicit_entities.is_none();
            let explicit = match portable.explicit_entities.take() {
                Some(values) => {
                    let resolved = entities::with_resolver(tx, |resolver| {
                        let mut canonical = Vec::with_capacity(values.len());
                        for value in &values {
                            match resolver.resolve(&scope, value)? {
                                Ok(form) => {
                                    if !canonical.contains(&form) {
                                        canonical.push(form);
                                    }
                                }
                                Err(violation) => return Ok(Err((value.clone(), violation))),
                            }
                        }
                        Ok(Ok(canonical))
                    })?;
                    match resolved {
                        Ok(canonical) => canonical,
                        Err((value, violation)) => {
                            self.rejected.insert(id.clone());
                            self.reject("memory", id, &violation, Some(value));
                            return Ok(());
                        }
                    }
                }
                None => {
                    let derived = crate::typed::field_mentions(&found.ty, &memory.fields);
                    memory
                        .entities
                        .iter()
                        .filter(|e| !derived.contains(e))
                        .cloned()
                        .collect()
                }
            };
            memory.entities = typed_write::mentions(&explicit, &found.ty, &memory.fields);
            let key = crate::typed::identity_key(&found.ty, &memory.fields);
            if status == "live"
                && let Some(key) = &key
                && let Some(owner) = typed_write::find_owner(
                    tx,
                    &memory.scope,
                    &name,
                    key,
                    Some(&memory.id),
                    self.now,
                )?
            {
                if self.partial {
                    return Err(unsafe_merge(
                        "partial import cannot reassign a local identity",
                    ));
                }
                self.rejected.insert(id.clone());
                self.refuse("memory", id, "conflict", Some(owner.id));
                return Ok(());
            }
            memory.rendered_text = Some(crate::typed::render(&memory.fields, &memory.text));
            memory.definition_revision.get_or_insert(found.revision);
            typed = Some((Some(found.ty), key, (!implicit).then_some(explicit)));
        } else {
            memory.rendered_text = None;
        }
        if portable.summary_defaulted
            && let Some((Some(ty), _, _)) = &typed
            && let Some(summary) = normalized_generated_summary(memory, ty)
        {
            memory.summary = summary;
        }
        let mut existing_start = None;
        if let Some((old, old_scope)) = existing {
            let stored = records::by_id(tx, &memory.id, self.now)?
                .ok_or_else(|| Error::new("store_unavailable", "missing import owner"))?
                .memory;
            if stored.version == memory.version
                && stored.updated_at == memory.updated_at
                && stored.expires_at == memory.expires_at
                && stored.expires_at_source == memory.expires_at_source
            {
                existing_start = tx
                    .query_row(
                        "SELECT started_at FROM memory_cleanup WHERE memory_id=?1",
                        [old],
                        |row| row.get::<_, Option<String>>(0),
                    )
                    .optional()?
                    .flatten();
            }
            if let Some(incoming_fields) = &incoming_fields {
                let (children, history_overlap): (bool, bool) = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM memory_versions WHERE memory_id=?1)
                         OR EXISTS(SELECT 1 FROM relations WHERE (from_kind='memory' AND from_id=?2)
                             OR (to_kind='memory' AND to_id=?2) OR evidence_id=?2),
                         EXISTS(SELECT 1 FROM memory_versions WHERE memory_id=?1 AND version>=?3)",
                    params![old, memory.id, memory.version],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )?;
                if children
                    && owner_fingerprint(&stored, &owner_fields(tx, old)?)?
                        == owner_fingerprint(memory, incoming_fields)?
                {
                    self.remember_owner(&memory.id, old)?;
                    self.result.skipped += 1;
                    return Ok(());
                }
                if history_overlap {
                    return Err(unsafe_merge(
                        "partial import replacement would affect local history",
                    ));
                }
                self.protect_evidence(old, &stored, memory)?;
                // Keep the row ID, immutable versions and public-ID relations. Only rebuild
                // the replaced record's own indexes, attachments and embedding work.
                tx.execute("DELETE FROM memory_embeddings WHERE memory_id=?1", [old])?;
                tx.execute("DELETE FROM memory_entities WHERE memory_id=?1", [old])?;
                tx.execute("DELETE FROM memory_projections WHERE memory_id=?1", [old])?;
            } else {
                let retained_version = (stored.version == memory.version
                    && stored.same_evidence(memory))
                .then_some(stored.version);
                tx.execute(
                    "UPDATE relations SET source_version=NULL WHERE to_kind='memory' AND to_id=?1
                     AND relation='derived_from' AND (?2 IS NULL OR source_version<>?2)",
                    params![memory.id, retained_version],
                )?;
            }
            queue::delete_vectors(tx, old)?;
            tx.execute(
                "DELETE FROM near_duplicates WHERE a_id=?1 OR b_id=?1",
                [&memory.id],
            )?;
            tx.execute("DELETE FROM memories_fts WHERE rowid=?1", [old])?;
            records::replace_references(tx, old, old_scope, &[])?;
            if !self.partial {
                tx.execute("DELETE FROM memories WHERE id=?1", [old])?;
            }
        }
        tx.execute("INSERT INTO scopes(name,created_at,updated_at) VALUES (?1,?2,?3) ON CONFLICT(name) DO NOTHING",
            params![memory.scope, memory.created_at, memory.updated_at])?;
        let scope_id: i64 = tx.query_row(
            "SELECT id FROM scopes WHERE name=?1",
            [&memory.scope],
            |r| r.get(0),
        )?;
        let (source, layer, key) = memory.managed.as_ref().map_or((None, None, None), |m| {
            (Some(&m.source), m.layer.as_ref(), m.key.as_ref())
        });
        if let (Some(source), Some(layer)) = (source, layer) {
            tx.execute(
                "INSERT INTO sources(name,layer,scope_id) VALUES (?1,?2,?3) ON CONFLICT DO NOTHING",
                params![source, layer, scope_id],
            )?;
        }
        let rowid = tx.query_row("INSERT INTO memories(public_id,scope_id,kind,summary,summary_defaulted,text,text_hash,source,
            entities_json,topics_json,connections_json,metadata_json,importance,pinned,status,status_reason,status_before_forget,version,
            idempotency_key,managed_source,managed_layer,managed_key,managed_fingerprint,created_at,updated_at,consolidated_at,expires_at,
            invalidated_at,forgotten_at,access_count,last_accessed_at,use_count,last_used_at,recall_count,last_recalled_at,
            recorded_by,origin,observed_at,change_reason)
            VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,?22,?23,?24,?25,?26,?27,?28,?29,?30,?31,?32,?33,?34,?35,?36,?37,?38,?39)
            ON CONFLICT(public_id) DO UPDATE SET
                (kind,summary,summary_defaulted,text,text_hash,source,entities_json,topics_json,connections_json,
                 metadata_json,importance,pinned,status,status_reason,status_before_forget,version,idempotency_key,
                 managed_source,managed_layer,managed_key,managed_fingerprint,created_at,updated_at,consolidated_at,expires_at,
                 invalidated_at,forgotten_at,access_count,last_accessed_at,use_count,last_used_at,recall_count,last_recalled_at,
                 recorded_by,origin,observed_at,change_reason,identity_key,explicit_entities_json) =
                (?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,?22,?23,?24,?25,?26,
                 ?27,?28,?29,?30,?31,?32,?33,?34,?35,?36,?37,?38,?39,NULL,NULL)
            WHERE id=?40 RETURNING id",
            params![memory.id, scope_id, memory.kind.as_str(), memory.summary, portable.summary_defaulted, memory.text, model::text_hash(&memory.text), memory.source,
            json!(memory.entities).to_string(),json!(memory.topics).to_string(),json!(memory.connections).to_string(),memory.metadata.to_string(),memory.importance,
            memory.pinned,status,memory.status_reason,portable.status_before_forget,memory.version,portable.idempotency_key,source,layer,key,portable.managed_fingerprint,
            memory.created_at,memory.updated_at,memory.consolidated_at,memory.expires_at,memory.invalidated_at,memory.forgotten_at,
            memory.usage.access_count,memory.usage.last_accessed_at,memory.usage.use_count,memory.usage.last_used_at,memory.usage.recall_count,memory.usage.last_recalled_at,
            memory.attribution.recorded_by, memory.attribution.origin.map(model::Origin::as_str), memory.attribution.observed_at,
            memory.change_reason.map(model::ChangeReason::as_str), existing.filter(|_| self.partial).map(|(rowid, _)| rowid)],
            |row| row.get::<_, i64>(0))?;
        records::insert_references(tx, rowid, scope_id, &memory.references)?;
        records::update_typed(tx, rowid, memory)?;
        if let Some((definition, key, explicit)) = &typed {
            if let Some(explicit) = explicit {
                typed_write::save_state(tx, rowid, key.as_deref(), explicit)?;
            } else if key.is_some() {
                tx.execute(
                    "UPDATE memories SET identity_key=?2 WHERE id=?1",
                    params![rowid, key],
                )?;
            }
            typed_write::project(tx, rowid, definition.as_ref(), &memory.fields, self.now)?;
        }
        records::save_expiry_source(tx, rowid, memory.expires_at_source)?;
        let ty = typed.as_ref().and_then(|(ty, _, _)| ty.as_ref());
        let rule = ty.and_then(|ty| ty.forget.as_ref());
        let forgotten = memory.state == "forgotten";
        let incoming_rule = portable
            .cleanup_rule
            .as_ref()
            .map(|(delay, linked)| (delay.as_str(), *linked));
        let destination_rule = rule.and_then(crate::vocab::TypeForget::timing);
        let start = if forgotten
            || (incoming_rule == destination_rule && incoming_expiry == memory.expires_at)
        {
            portable.cleanup_started_at.as_deref()
        } else {
            // A reimport must not restart a wait already created under destination rules.
            existing_start.as_deref()
        };
        let dropped = forgotten
            && (portable.cleanup_embedding_dropped || rule.is_some_and(|rule| rule.drop_embedding));
        tx.execute("DELETE FROM memory_cleanup WHERE memory_id=?1", [rowid])?;
        if start.is_some()
            || dropped
            || identity_released
            || forgotten && memory.forgotten_by == Some(model::ForgottenBy::Type)
        {
            tx.execute("INSERT INTO memory_cleanup(memory_id,started_at,forgotten_by_type,embedding_dropped,identity_released) VALUES (?1,?2,?3,?4,?5)",
                params![rowid,start, forgotten && memory.forgotten_by == Some(model::ForgottenBy::Type),dropped,identity_released])?;
        }
        if !forgotten {
            super::super::retention::reschedule(tx, rowid, rule, self.now, false)?;
        }
        if dropped {
            super::super::retention::drop_embedding(tx, rowid, &memory.id)?;
        }
        if effective_historical {
            records::write_text_index(tx, rowid, memory)?;
            entities::index_imported_history(tx, rowid, &memory.entities)?;
            self.result.historical += 1;
        } else {
            records::write_index(tx, rowid, memory)?;
            if let Some(embed) = self.embed {
                queue::enqueue(
                    tx,
                    rowid,
                    memory,
                    portable.summary_defaulted,
                    &embed.settings,
                )?;
            }
            self.result.ids.push(memory.id.clone());
        }
        self.remember_owner(&memory.id, rowid)?;
        self.changed
            .entry(scope_id)
            .or_default()
            .push(memory.id.clone());
        self.result.committed += 1;
        if existing.is_some() {
            self.result.replaced += 1;
        } else {
            self.result.imported += 1;
        }
        Ok(())
    }
}

// ─── Vocabulary, binding, entity and relation records (design D8, D18) ─────────

fn normalized_generated_summary(memory: &Memory, ty: &crate::vocab::MemoryType) -> Option<String> {
    ty.limits.as_ref()?.summary.as_ref()?;
    let rendered = crate::typed::render(&memory.fields, &memory.text);
    Some(crate::typed::generated_summary(ty, &rendered))
}

fn is_historical(state: &str, expires_at: Option<&str>, now: &str) -> bool {
    matches!(
        state,
        "forgotten" | "superseded" | "invalidated" | "inactive"
    ) || (matches!(state, "live" | "expired") && expires_at.is_some_and(|at| at <= now))
}

fn check_historical_entity(value: &str) -> Result<()> {
    let key = value.split_once(':').map_or(value, |(_, key)| key);
    if key.is_empty()
        || key.trim() != key
        || value.trim() != value
        || value.chars().any(char::is_control)
        // Export prefixes untyped names with a separator outside the legacy name limit.
        || value.strip_prefix(':').unwrap_or(value).chars().count() > 128
    {
        return Err(Error::usage("invalid historical entity key"));
    }
    Ok(())
}

fn check_stored_entity(value: &str) -> Result<()> {
    check_historical_entity(value)?;
    if let Some((ty, _)) = value.split_once(':')
        && !ty.is_empty()
    {
        crate::vocab::slug(ty, "entity type")?;
    }
    Ok(())
}

fn portable_alias(ty: &str, alias: &str, normalize: &impl Fn(&str) -> String) -> Option<String> {
    let (alias_type, key) = alias.split_once(':')?;
    let key = normalize(key);
    (alias_type.trim().to_lowercase() == ty
        && !key.is_empty()
        && key.trim() == key
        && !key.chars().any(char::is_control)
        && ty.chars().count() + 1 + key.chars().count() <= 128)
        .then_some(key)
}

fn check_partial_entity_names(
    tx: &Connection,
    ty: &str,
    key: &str,
    case: Option<CaseRule>,
    owner: Option<i64>,
    aliases: &BTreeSet<String>,
) -> Result<()> {
    let collision = || unsafe_merge("partial import conflicts with an existing entity name");
    let extension = || {
        unsafe_merge(
            "partial import cannot extend an existing entity's aliases; use `memi entity alias` before retrying",
        )
    };
    if aliases.contains(key) {
        return Err(if owner.is_some() {
            extension()
        } else {
            collision()
        });
    }
    let mut existing_aliases = BTreeSet::new();
    let mut check = |name: &str, id: i64, is_alias: bool| -> Result<()> {
        if name == key {
            if is_alias || Some(id) != owner {
                return Err(collision());
            }
        } else if aliases.contains(name) {
            if is_alias && Some(id) == owner {
                existing_aliases.insert(name.to_owned());
            } else {
                return Err(if owner.is_some() {
                    extension()
                } else {
                    collision()
                });
            }
        }
        Ok(())
    };
    if case == Some(CaseRule::Lower) {
        // Historical rows can retain a spelling from older case rules. SQLite's lower()
        // is ASCII-only, so compare those names with the same fold as the resolver.
        let mut stmt = tx.prepare_cached(
            "SELECT key,id,0 FROM entities WHERE type=?1
             UNION ALL SELECT alias,entity_id,1 FROM entity_aliases WHERE type=?1",
        )?;
        let mut rows = stmt.query([ty])?;
        while let Some(row) = rows.next()? {
            let name: String = row.get(0)?;
            check(&name.to_lowercase(), row.get(1)?, row.get(2)?)?;
        }
    } else {
        let mut alias_owner =
            tx.prepare_cached("SELECT entity_id FROM entity_aliases WHERE type=?1 AND alias=?2")?;
        for name in std::iter::once(key).chain(aliases.iter().map(String::as_str)) {
            if let Some(id) = alias_owner
                .query_row(params![ty, name], |r| r.get(0))
                .optional()?
            {
                check(name, id, true)?;
            }
            if let Some(id) = entities::find(tx, ty, name)? {
                check(name, id, false)?;
            }
        }
    }
    if owner.is_some() && existing_aliases != *aliases {
        return Err(extension());
    }
    Ok(())
}

fn timestamps(times: &[Option<&str>]) -> Result<()> {
    for time in times.iter().flatten() {
        model::parse_timestamp(time)?;
    }
    Ok(())
}

impl Batch<'_, '_> {
    /// Re-resolves stored memories after a vocabulary, binding or alias change, before the
    /// next memory or relation record and at the end of the batch. Entities nothing references
    /// yet are kept: their memories may follow in a later batch.
    fn reindex(&mut self) -> Result<()> {
        if std::mem::take(&mut self.reindex) && !self.partial {
            entities::reindex_with(self.tx, false)?;
        }
        Ok(())
    }

    fn reject(&mut self, record: &str, id: String, violation: &Violation, value: Option<String>) {
        self.result.rejected.push(Rejected {
            record: record.to_owned(),
            id,
            rule: violation.rule.to_owned(),
            value,
            suggestion: violation.suggestion.clone(),
        });
    }

    fn refuse(&mut self, record: &str, id: String, rule: &str, value: Option<String>) {
        self.result.rejected.push(Rejected {
            record: record.to_owned(),
            id,
            rule: rule.to_owned(),
            value,
            suggestion: None,
        });
    }

    fn vocabulary(
        &mut self,
        definition: Definition,
        version: i64,
        created_at: Option<String>,
        updated_at: Option<String>,
    ) -> Result<()> {
        let tx = self.tx;
        let definition = definition.normalized();
        let name = definition.name.clone();
        if version < 1 {
            return Err(Error::usage(
                "vocabulary version must be a positive integer",
            ));
        }
        timestamps(&[created_at.as_deref(), updated_at.as_deref()])?;
        if name == CORE {
            self.refuse("package", name.clone(), "vocabulary_core", Some(name));
            return Ok(());
        }
        // Reserved relations are written by memi itself or derived (design D12).
        if let Some(relation) = definition
            .relations
            .iter()
            .find(|r| RESERVED_RELATIONS.contains(&r.name.as_str()))
        {
            let value = relation.name.clone();
            self.refuse("package", name, "relation_reserved", Some(value));
            return Ok(());
        }
        let catalog = Catalog::load(tx)?;
        match catalog.get(&name) {
            Some(stored) if stored.definition == definition => {}
            Some(stored) => {
                if self.partial
                    && !self.policy.restricted()
                    && (stored.definition.clone().normalized().without_limits()
                        != definition.clone().without_limits()
                        || catalog.validate_install(&definition).is_err()
                        || catalog.validate_install(&stored.definition).is_err())
                {
                    return Err(unsafe_merge(
                        "partial import requires a compatible local package",
                    ));
                }
                if !self.result.packages_differ.contains(&name) {
                    self.result.packages_differ.push(name);
                }
            }
            None if self.policy.restricted() => {
                self.refuse("package", name, "permission_denied", None);
                return Ok(());
            }
            None => {
                if let Err(error) = catalog.validate_install(&definition) {
                    self.refuse("package", name, "vocabulary_invalid", Some(error.message));
                    return Ok(());
                }
                let created_at = created_at.unwrap_or_else(|| self.now.to_owned());
                let updated_at = updated_at.unwrap_or_else(|| created_at.clone());
                tx.execute(
                    "INSERT INTO packages (name,description,version,created_at,updated_at) VALUES (?1,?2,?3,?4,?5)",
                    params![name, definition.description, version, created_at, updated_at],
                )?;
                for ty in &definition.entities {
                    crate::ops::vocab::insert_type(tx, &name, ty, 1)?;
                }
                for relation in &definition.relations {
                    crate::ops::vocab::insert_relation(tx, &name, relation, 1)?;
                }
                crate::ops::vocab::replace_parts(tx, &name, &definition, 1)?;
                crate::ops::vocab::record(
                    tx,
                    self.outbox,
                    self.now,
                    &name,
                    version,
                    "import",
                    json!(definition),
                )?;
                entities::clear_cache();
                self.reindex = true;
            }
        }
        self.result.committed += 1;
        Ok(())
    }

    fn binding(
        &mut self,
        package: String,
        pattern: String,
        created_at: Option<String>,
    ) -> Result<()> {
        let tx = self.tx;
        model::validate_scope_pattern(&pattern)?;
        timestamps(&[created_at.as_deref()])?;
        let catalog = Catalog::load(tx)?;
        let Some(stored) = catalog.get(&package).filter(|_| package != CORE) else {
            self.refuse("binding", package, "vocabulary_not_found", Some(pattern));
            return Ok(());
        };
        let exists = stored.bindings.contains(&pattern);
        // D15: a restricted session gets the same answer for a binding it cannot see as for one
        // that does not exist.
        if self.policy.restricted() && !(exists && self.policy.may_match(&pattern)) {
            self.refuse("binding", package, "permission_denied", Some(pattern));
            return Ok(());
        }
        let mut reuse = exists;
        if !exists && self.partial {
            let cannot_expand =
                || unsafe_merge("partial import cannot expand local package bindings");
            if model::is_scope_pattern(&pattern) || !self.binding_scopes.contains(&pattern) {
                return Err(cannot_expand());
            }
            // A covered literal needs no new binding, even when the scope has local data.
            reuse = stored
                .bindings
                .iter()
                .any(|bound| model::scope_matches(bound, &pattern));
            if !reuse {
                let local_data: bool = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM scopes s WHERE s.name=?1 AND (
                        EXISTS(SELECT 1 FROM memories m WHERE m.scope_id=s.id)
                        OR EXISTS(SELECT 1 FROM saved_views v WHERE v.scope_id=s.id)
                        OR EXISTS(SELECT 1 FROM relations r WHERE r.scope_id=s.id)))",
                    [&pattern],
                    |row| row.get(0),
                )?;
                if local_data {
                    return Err(cannot_expand());
                }
            }
        }
        if !reuse {
            let version = stored.version;
            tx.execute(
                "INSERT INTO package_bindings (package,pattern,created_at) VALUES (?1,?2,?3)",
                params![package, pattern, created_at.as_deref().unwrap_or(self.now)],
            )?;
            crate::ops::vocab::record(
                tx,
                self.outbox,
                self.now,
                &package,
                version,
                "bind",
                json!({"pattern": pattern}),
            )?;
            entities::clear_cache();
            self.reindex = true;
        }
        self.result.committed += 1;
        Ok(())
    }

    fn entity(&mut self, entity: PortableEntity) -> Result<()> {
        let tx = self.tx;
        crate::ops::entity::validate_attributes(
            entity.name.as_deref(),
            entity.description.as_deref(),
            entity.metadata.as_ref(),
        )?;
        timestamps(&[entity.created_at.as_deref(), entity.updated_at.as_deref()])?;
        if let Some(id) = &entity.id
            && uuid::Uuid::parse_str(id).is_err()
        {
            return Err(Error::usage("invalid public entity ID"));
        }
        let label = entity.id.clone().unwrap_or_else(|| entity.key.clone());
        // Export puts entity rows ahead of their historical references. A complete row
        // carries its stored identity and key, even if the scope's rules have changed.
        let snapshot = entity.id.is_some()
            && entity.created_at.is_some()
            && entity.updated_at.is_some()
            && entity.key.contains(':');
        let canonical = if snapshot {
            check_stored_entity(&entity.key)?;
            entity.key.clone()
        } else {
            // D13: a new entity key follows its type in any vocabulary of the store.
            match entities::with_resolver(tx, |r| r.resolve_any(&entity.key))? {
                Ok(canonical) => canonical,
                Err(violation) => {
                    self.reject("entity", label, &violation, Some(entity.key));
                    return Ok(());
                }
            }
        };
        let (ty, resolved_key) = canonical.split_once(':').unwrap_or(("", &canonical));
        let case = if self.partial || !snapshot {
            entities::with_resolver(tx, |r| {
                Ok(r.store_types()?.types.get(ty).map(|rule| rule.def.case))
            })?
        } else {
            None
        };
        let normalize = |key: &str| case.map_or_else(|| key.to_owned(), |case| case.apply(key));
        // A portable key claims the name itself, not the owner an alias points to.
        let key = if self.partial {
            normalize(entity.key.split_once(':').map_or(resolved_key, |(_, k)| k))
        } else {
            resolved_key.to_owned()
        };
        // Names, descriptions, metadata and aliases are curated attributes (design D13).
        let curates = entity.curated
            || !entity.aliases.is_empty()
            || [&entity.name, &entity.description]
                .iter()
                .any(|text| text.as_deref().is_some_and(|t| !t.trim().is_empty()))
            || entity
                .metadata
                .as_ref()
                .is_some_and(|m| m.as_object().is_none_or(|o| !o.is_empty()));
        let owner = entities::find(tx, ty, &key)?;
        if curates && self.policy.restricted() {
            // D15: a restricted session cannot curate a new or invisible entity.
            let visible = if let Some(row) = owner {
                let (public_id, curated): (String, bool) = tx.query_row(
                    "SELECT public_id,curated FROM entities WHERE id=?1",
                    [row],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )?;
                entities::visible(tx, row, &public_id, curated, self.policy)?
            } else {
                false
            };
            if !visible {
                self.refuse("entity", label, "permission_denied", Some(canonical));
                return Ok(());
            }
        }
        let mut aliases = BTreeSet::new();
        if self.partial {
            if let Some(id) = &entity.id
                && tx
                    .query_row("SELECT id FROM entities WHERE public_id=?1", [id], |r| {
                        r.get::<_, i64>(0)
                    })
                    .optional()?
                    .is_some_and(|id_owner| Some(id_owner) != owner)
            {
                return Err(unsafe_merge(
                    "partial import cannot reassign a local entity ID",
                ));
            }
            // Reusing a local key does not install the incoming public ID. Keep its
            // claim across batches so another key cannot take it later in the file.
            if let (Some(journal), Some(id)) = (self.journal, &entity.id)
                && journal.execute(
                    "INSERT INTO entity_claims VALUES (?1,?2,?3)
                     ON CONFLICT(id) DO UPDATE SET key=excluded.key
                     WHERE type=excluded.type AND key=excluded.key",
                    params![id, ty, key],
                )? == 0
            {
                return Err(unsafe_merge(
                    "partial import cannot reassign a local entity ID",
                ));
            }
            for alias in &entity.aliases {
                aliases.insert(
                    portable_alias(ty, alias, &normalize)
                        .ok_or_else(|| Error::usage("invalid alias in partial import"))?,
                );
            }
            check_partial_entity_names(tx, ty, &key, case, owner, &aliases)?;
            if owner.is_none() && entities::mentions_changed_by_entity(tx, ty, &key, &aliases)? {
                return Err(unsafe_merge(
                    "partial import entity names would change stored mentions",
                ));
            }
        }
        if let Some(row) = owner {
            if self.partial && !self.policy.restricted() && curates {
                let (name, description, metadata): (Option<String>, Option<String>, String) = tx
                    .query_row(
                        "SELECT name,description,metadata_json FROM entities WHERE id=?1",
                        [row],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                    )?;
                if entity
                    .name
                    .is_some_and(|incoming| name.as_ref() != Some(&incoming))
                    || entity
                        .description
                        .is_some_and(|incoming| description.as_ref() != Some(&incoming))
                    || entity.metadata.is_some_and(|incoming| {
                        serde_json::from_str::<crate::package_file::JsonValue>(&metadata)
                            .ok()
                            .map(|value| value.0)
                            != Some(incoming)
                    })
                {
                    return Err(unsafe_merge(
                        "partial import requires a compatible local entity",
                    ));
                }
            }
            // An existing entity is left unchanged (design D18).
            self.result.committed += 1;
            return Ok(());
        }
        let public_id = match entity.id {
            Some(id) => {
                let taken = tx
                    .query_row("SELECT 1 FROM entities WHERE public_id=?1", [&id], |_| {
                        Ok(())
                    })
                    .optional()?
                    .is_some();
                if taken {
                    self.refuse("entity", label, "entity_id_conflict", Some(canonical));
                    return Ok(());
                }
                id
            }
            None => uuid::Uuid::now_v7().to_string(),
        };
        let empty = |text: Option<String>| text.filter(|t| !t.trim().is_empty());
        let created_at = entity.created_at.unwrap_or_else(|| self.now.to_owned());
        let updated_at = entity.updated_at.unwrap_or_else(|| created_at.clone());
        let metadata = entity.metadata.unwrap_or_else(|| json!({}));
        tx.execute(
            "INSERT INTO entities (public_id,type,key,name,description,metadata_json,curated,created_at,updated_at)
            VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
            params![public_id, ty, key, empty(entity.name), empty(entity.description), metadata.to_string(),
                curates, created_at, updated_at],
        )?;
        let row = tx.last_insert_rowid();
        let mut insert = tx.prepare_cached(
            "INSERT INTO entity_aliases (entity_id,type,alias) VALUES (?1,?2,?3)",
        )?;
        let mut aliased = !aliases.is_empty();
        for alias in aliases {
            insert.execute(params![row, ty, alias])?;
        }
        if !self.partial {
            for alias in entity.aliases {
                let Some(alias_key) = portable_alias(ty, &alias, &normalize) else {
                    self.refuse("entity", public_id.clone(), "alias_invalid", Some(alias));
                    continue;
                };
                if tx
                    .prepare_cached("SELECT 1 FROM entity_aliases WHERE type=?1 AND alias=?2")?
                    .exists(params![ty, alias_key])?
                    || entities::find(tx, ty, &alias_key)?.is_some()
                {
                    self.refuse("entity", public_id.clone(), "alias_conflict", Some(alias));
                    continue;
                }
                insert.execute(params![row, ty, alias_key])?;
                aliased = true;
            }
        }
        if aliased {
            entities::aliases_changed(tx)?;
            // Partial imports proved existing mentions don't need to be re-resolved.
            self.reindex |= !self.partial;
        }
        if curates {
            // D16: the event names the entity's ID only.
            crate::ops::entity::changed_event(tx, self.outbox, self.now, &public_id, "import")?;
        }
        self.result.committed += 1;
        Ok(())
    }

    /// The scope of a stored memory, checked against the policy.
    fn memory_end(&self, id: &str) -> Result<Option<(String, bool)>> {
        if uuid::Uuid::parse_str(id).is_err() {
            return Err(Error::usage("invalid public memory ID"));
        }
        let row: Option<(String, String, Option<String>)> = self
            .tx
            .query_row(
                "SELECT s.name,m.status,m.expires_at FROM memories m JOIN scopes s ON s.id=m.scope_id WHERE m.public_id=?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        row.map(|(scope, status, expires_at)| {
            self.policy.check(&scope)?;
            Ok((
                scope,
                is_historical(&status, expires_at.as_deref(), self.now),
            ))
        })
        .transpose()
    }

    fn relation(&mut self, relation: PortableRelation) -> Result<()> {
        let tx = self.tx;
        let PortableRelation {
            from,
            to,
            relation: name,
            role,
            since,
            until,
            evidence,
            scope,
            created_at,
            source_version,
        } = relation;
        if source_version.is_some_and(|version| version < 1 || name != "derived_from") {
            return Err(Error::usage(
                "source_version must be positive and belongs only to derived_from",
            ));
        }
        model::parse_timestamp(&created_at)?;
        crate::ops::changes::validate_relation(&name)?;
        let role = role.unwrap_or_default();
        if !role.is_empty() {
            crate::ops::changes::validate_relation(&role)
                .map_err(|_| Error::usage("role must be a lowercase snake_case token"))?;
        }
        let valid_since = since
            .as_deref()
            .map(|v| crate::ops::relation::validity(v, "since"))
            .transpose()?;
        let valid_until = until
            .as_deref()
            .map(|v| crate::ops::relation::validity(v, "until"))
            .transpose()?;
        if let (Some(since), Some(until)) = (valid_since, valid_until)
            && since > until
        {
            return Err(Error::usage("since must not be after until"));
        }
        // A retained local premise is not necessarily the revision the export cited.
        let source_version = source_version.filter(|version| {
            !self.skipped.contains(to.label())
                && !self
                    .result
                    .conflicting_versions
                    .iter()
                    .any(|(id, conflict)| id == to.label() && conflict == version)
        });
        let label = from.label().to_owned();
        // D12, DEV-19: `mentions` and `near_duplicate` are derived, never stored as records.
        if matches!(name.as_str(), "mentions" | "near_duplicate") {
            self.refuse("relation", label, "relation_reserved", Some(name));
            return Ok(());
        }
        // Memory ends: refused with their memory, or missing (a purged `derived_from` source
        // stays readable in an unrestricted store, design D17).
        let mut scopes = [None, None];
        let mut historical = false;
        for (index, end) in [&from, &to].into_iter().enumerate() {
            let EndRef::Memory(id) = end else { continue };
            if self.rejected.contains(id) {
                self.refuse("relation", label, "end_rejected", Some(id.clone()));
                return Ok(());
            }
            if self.partial {
                self.require_id(id)?;
            }
            if let Some((scope, noncurrent)) = self.memory_end(id)? {
                scopes[index] = Some(scope);
                historical |= noncurrent;
            } else if !(index == 1 && name == "derived_from" && !self.policy.restricted()) {
                self.refuse("relation", label, "end_not_found", Some(id.clone()));
                return Ok(());
            }
        }
        // D3: the scope of the from memory, else of the to memory, else the record's.
        let [from_scope, to_scope] = scopes;
        let Some(relation_scope) = from_scope.or(to_scope).or(scope.clone()) else {
            return Err(Error::usage(
                "a relation between two entities needs a scope",
            ));
        };
        model::validate_scope(&relation_scope)?;
        self.policy.check(&relation_scope)?;
        if scope.as_ref().is_some_and(|s| *s != relation_scope) {
            if self.partial {
                return Err(unsafe_merge(
                    "partial import relation belongs to another scope",
                ));
            }
            self.refuse("relation", label, "scope_mismatch", scope);
            return Ok(());
        }
        let reserved = matches!(name.as_str(), "supersedes" | "derived_from");
        let mut canonical = [None, None];
        for (index, end) in [&from, &to].into_iter().enumerate() {
            let EndRef::Entity(value) = end else { continue };
            if reserved {
                let violation = Violation {
                    rule: "relation_end_not_allowed",
                    type_name: None,
                    package: None,
                    pattern: None,
                    suggestion: None,
                };
                self.reject("relation", label, &violation, Some(value.clone()));
                return Ok(());
            }
            if historical {
                check_stored_entity(value)?;
                canonical[index] = Some(value.clone());
                continue;
            }
            match entities::with_resolver(tx, |r| r.resolve(&relation_scope, value))? {
                Ok(form) => canonical[index] = Some(form),
                Err(violation) => {
                    self.reject("relation", label, &violation, Some(value.clone()));
                    return Ok(());
                }
            }
        }
        if !reserved && !historical {
            let end_type = |index: usize| -> String {
                canonical[index].as_deref().map_or(MEMORY.to_owned(), |c| {
                    c.split_once(':').map_or("", |(ty, _)| ty).to_owned()
                })
            };
            let rules = entities::with_resolver(tx, |r| r.rules(&relation_scope).cloned())?;
            if let Err(violation) = rules.check_relation(&name, &end_type(0), &end_type(1), &role) {
                let value = if violation.rule == "relation_role_not_allowed" {
                    role
                } else {
                    name
                };
                self.reject("relation", label, &violation, Some(value));
                return Ok(());
            }
        }
        if let Some(evidence) = &evidence {
            if self.rejected.contains(evidence) {
                self.refuse(
                    "relation",
                    label,
                    "evidence_rejected",
                    Some(evidence.clone()),
                );
                return Ok(());
            }
            if self.partial {
                self.require_id(evidence)?;
            }
            if self.memory_end(evidence)?.is_none() {
                self.refuse(
                    "relation",
                    label,
                    "evidence_not_found",
                    Some(evidence.clone()),
                );
                return Ok(());
            }
        }
        let mut ends = Vec::with_capacity(2);
        for (index, end) in [&from, &to].into_iter().enumerate() {
            ends.push(match (end, &canonical[index]) {
                (EndRef::Entity(_), Some(form)) => {
                    let row = entities::ensure(tx, form, &created_at)?;
                    let id: String =
                        tx.query_row("SELECT public_id FROM entities WHERE id=?1", [row], |r| {
                            r.get(0)
                        })?;
                    ("entity", id)
                }
                _ => ("memory", end.label().to_owned()),
            });
        }
        tx.execute(
            "INSERT INTO scopes(name,created_at,updated_at) VALUES (?1,?2,?2) ON CONFLICT(name) DO NOTHING",
            params![relation_scope, created_at],
        )?;
        let scope_id: i64 = tx.query_row(
            "SELECT id FROM scopes WHERE name=?1",
            [&relation_scope],
            |r| r.get(0),
        )?;
        if self.partial && self.conflict == Conflict::Replace {
            let differs: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM relations WHERE from_kind=?1 AND from_id=?2
                    AND to_kind=?3 AND to_id=?4 AND relation=?5 AND role=?6 AND scope_id=?7
                    AND (since IS NOT ?8 OR until IS NOT ?9 OR evidence_id IS NOT ?10
                         OR created_at IS NOT ?11 OR source_version IS NOT ?12))",
                params![
                    ends[0].0,
                    ends[0].1,
                    ends[1].0,
                    ends[1].1,
                    name,
                    role,
                    scope_id,
                    since,
                    until,
                    evidence,
                    created_at,
                    source_version
                ],
                |r| r.get(0),
            )?;
            if differs {
                return Err(unsafe_merge(
                    "partial import cannot overwrite a different local relation",
                ));
            }
        }
        let verb = if self.conflict == Conflict::Replace && !self.partial {
            "INSERT OR REPLACE"
        } else {
            "INSERT OR IGNORE"
        };
        tx.execute(
            &format!(
                "{verb} INTO relations (from_kind,from_id,to_kind,to_id,relation,role,scope_id,since,until,
                evidence_id,created_at,source_version) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)"
            ),
            params![ends[0].0, ends[0].1, ends[1].0, ends[1].1, name, role, scope_id, since, until,
                evidence, created_at, source_version],
        )?;
        self.result.committed += 1;
        Ok(())
    }
}
