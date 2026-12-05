use std::collections::{BTreeMap, HashSet};

use rusqlite::{OptionalExtension, Transaction, params};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{EmbeddingIdentity, INLINE_LIMIT, identity, inline_limit};
use crate::{
    embed::{EmbedClient, queue, worker::vector_blob},
    error::{Error, Result},
    model::{self, Memory},
    ops::{Metadata, Operation, Toolset, changes::write_meta},
    server::{ScopePolicy, Server},
    store::{SCHEMA, records},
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
}

impl Header {
    pub(crate) fn parse(line: &str) -> Result<Self> {
        let header: Self = serde_json::from_str(line)
            .map_err(|_| Error::usage("expected a memi-export header"))?;
        header.check()?;
        Ok(header)
    }

    fn check(&self) -> Result<()> {
        if self.kind != "header"
            || self.format != "memi-export"
            || self.version != 1
            || self.schema != SCHEMA
        {
            return Err(Error::usage(
                "unsupported memi-export format, version or schema",
            ));
        }
        model::parse_timestamp(&self.exported_at)?;
        Ok(())
    }
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct ImportRequest {
    pub header: Header,
    pub records: Vec<Value>,
    #[serde(default)]
    pub on_conflict: Conflict,
}

#[derive(Deserialize, JsonSchema)]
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
    pub committed: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skipped_ids: Vec<String>,
}

impl ImportResult {
    pub(crate) fn add(&mut self, other: Self) {
        self.imported += other.imported;
        self.skipped += other.skipped;
        self.replaced += other.replaced;
        self.committed += other.committed;
        self.ids.extend(other.ids);
        self.skipped_ids.extend(other.skipped_ids);
    }

    pub(crate) fn exclude_skipped(&self, records: &mut Vec<Value>) {
        if self.skipped_ids.is_empty() {
            return;
        }
        let skipped = self
            .skipped_ids
            .iter()
            .map(String::as_str)
            .collect::<HashSet<_>>();
        records.retain(|record| {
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
        created_at: String,
        updated_at: Option<String>,
    },
    Memory(Box<PortableMemory>),
    Version {
        id: String,
        version: i64,
        snapshot: Box<Memory>,
        replaced_at: String,
    },
    Link {
        from: String,
        to: String,
        relation: String,
        created_at: String,
    },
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
    managed_fingerprint: Option<String>,
    idempotency_key: Option<String>,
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
    serde_json::from_value(value).map_err(|_| Error::usage("invalid import record"))
}

pub(crate) fn parse_record(line: &str) -> Result<Value> {
    serde_json::from_str(line).map_err(|_| Error::usage("invalid JSONL record"))
}

pub(crate) async fn inline(server: &Server, input: InlineImport) -> Result<ImportResult> {
    if input.jsonl.len() > INLINE_LIMIT {
        return Err(inline_limit());
    }
    let mut lines = input.jsonl.lines();
    let header = Header::parse(lines.next().unwrap_or_default())?;
    // Reject invalid JSON before starting, then use the same transaction batches as the CLI.
    let records = lines
        .filter(|line| !line.trim().is_empty())
        .map(parse_record)
        .collect::<Result<Vec<_>>>()?;
    let mut total = ImportResult::default();
    for batch in records.chunks(BATCH_SIZE) {
        let mut records = batch.to_vec();
        total.exclude_skipped(&mut records);
        let result = import(
            server,
            ImportRequest {
                header: header.clone(),
                records,
                on_conflict: input.on_conflict,
            },
        )
        .await
        .map_err(|error| error.with_recovery(json!({"committed":total.committed})))?;
        total.add(result);
    }
    total.ids.clear();
    total.skipped_ids.clear();
    Ok(total)
}

pub(crate) async fn import(server: &Server, request: ImportRequest) -> Result<ImportResult> {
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
    let embed = server.embed.clone();
    let max_text_bytes = server.max_text_bytes;
    let now = model::timestamp(model::now());
    let result = server
        .store
        .write(move |tx, outbox| {
            let mut batch = Batch {
                tx,
                policy: &policy,
                embed: embed.as_deref(),
                conflict: request.on_conflict,
                max_text_bytes,
                result: ImportResult::default(),
                changed: BTreeMap::new(),
                skipped: HashSet::new(),
            };
            for record in records {
                batch.apply(record)?;
            }
            for (scope, ids) in batch.changed {
                outbox.append(tx, &now, "import.completed", Some(scope), ids, json!({}))?;
            }
            Ok(batch.result)
        })
        .await?;
    if server.embed.is_some() && !result.ids.is_empty() {
        server.embedding_worker.wake.notify_one();
    }
    Ok(result)
}

struct Batch<'a, 'tx> {
    tx: &'a Transaction<'tx>,
    policy: &'a ScopePolicy,
    embed: Option<&'a EmbedClient>,
    conflict: Conflict,
    max_text_bytes: usize,
    result: ImportResult,
    changed: BTreeMap<i64, Vec<String>>,
    skipped: HashSet<String>,
}

impl Batch<'_, '_> {
    fn apply(&mut self, record: Record) -> Result<()> {
        let tx = self.tx;
        match record {
            Record::Scope {
                name,
                created_at,
                updated_at,
            } => {
                model::validate_scope(&name)?;
                self.policy.check(&name)?;
                let updated_at = updated_at.as_deref().unwrap_or(&created_at);
                model::parse_timestamp(&created_at)?;
                model::parse_timestamp(updated_at)?;
                tx.execute("INSERT INTO scopes(name,created_at,updated_at) VALUES (?1,?2,?3) ON CONFLICT(name) DO NOTHING", params![name, created_at, updated_at])?;
            }
            Record::Memory(portable) => {
                self.memory(*portable)?;
                return Ok(());
            }
            Record::Version {
                id,
                version,
                snapshot,
                replaced_at,
            } => {
                if self.skipped.contains(&id) {
                    return Ok(());
                }
                let (rowid, _) = self.require_id(&id)?;
                self.policy.check(&snapshot.scope)?;
                if snapshot.id != id || snapshot.version != version || version < 1 {
                    return Err(Error::usage(
                        "version snapshot must match its memory ID and version",
                    ));
                }
                model::parse_timestamp(&replaced_at)?;
                tx.execute("INSERT INTO memory_versions(memory_id,version,snapshot_json,replaced_at) VALUES (?1,?2,?3,?4)
                    ON CONFLICT(memory_id,version) DO NOTHING", params![rowid, version, json!(snapshot).to_string(), replaced_at])?;
            }
            Record::Link {
                from,
                to,
                relation,
                created_at,
            } => {
                self.require_id(&from)?;
                if self.lookup_id(&to)?.is_none()
                    && (relation != "derived_from" || self.policy.restricted())
                {
                    return Err(Error::usage("link target is not in the store"));
                }
                model::parse_timestamp(&created_at)?;
                super::super::changes::validate_relation(&relation)?;
                tx.execute("INSERT INTO links(from_id,to_id,relation,created_at) VALUES (?1,?2,?3,?4) ON CONFLICT DO NOTHING",
                    params![from, to, relation, created_at])?;
            }
            Record::Vectors {
                id,
                embedding,
                chunks,
                chunk_chars,
                truncated,
            } => {
                if self.skipped.contains(&id) {
                    return Ok(());
                }
                let (rowid, scope_id) = self.require_id(&id)?;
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
                        "SELECT text,CASE WHEN NOT summary_defaulted THEN summary END,updated_at FROM memories WHERE id=?1", [rowid],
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
        self.lookup_id(id)?
            .ok_or_else(|| Error::usage("import record refers to a memory not in the store"))
    }

    fn memory(&mut self, mut portable: PortableMemory) -> Result<()> {
        let tx = self.tx;
        let memory = &mut portable.memory;
        model::validate_scope(&memory.scope)?;
        self.policy.check(&memory.scope)?;
        let existing = self.lookup_id(&memory.id)?;
        if let Some((rowid, _)) = existing
            && self.conflict == Conflict::Skip
        {
            self.result.skipped += 1;
            // D11: a rerun after an interruption must restore what the interrupted run
            // left out. A memory committed unchanged by an earlier batch keeps its version
            // and vector records, which may follow in a later batch; both are idempotent.
            let unchanged: bool = tx.query_row(
                "SELECT version=?2 AND updated_at=?3 AND text_hash=?4 FROM memories WHERE id=?1",
                params![
                    rowid,
                    memory.version,
                    memory.updated_at,
                    model::text_hash(&memory.text)
                ],
                |row| row.get(0),
            )?;
            if !unchanged {
                self.skipped.insert(memory.id.clone());
                self.result.skipped_ids.push(memory.id.clone());
            }
            return Ok(());
        }
        model::validate_text(&memory.text, self.max_text_bytes)?;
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
            memory.usage.last_accessed_at.as_deref(),
            memory.usage.last_used_at.as_deref(),
            memory.usage.last_recalled_at.as_deref(),
        ]
        .into_iter()
        .flatten()
        {
            model::parse_timestamp(time)?;
        }
        if let Some((old, _)) = existing {
            queue::delete_vectors(tx, old)?;
            tx.execute(
                "DELETE FROM near_duplicates WHERE a_id=?1 OR b_id=?1",
                [&memory.id],
            )?;
            tx.execute("DELETE FROM memories_fts WHERE rowid=?1", [old])?;
            tx.execute("DELETE FROM memories WHERE id=?1", [old])?;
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
        tx.execute("INSERT INTO memories(public_id,scope_id,kind,summary,summary_defaulted,text,text_hash,source,
            entities_json,topics_json,connections_json,metadata_json,importance,pinned,status,status_reason,status_before_forget,version,
            idempotency_key,managed_source,managed_layer,managed_key,managed_fingerprint,created_at,updated_at,consolidated_at,expires_at,
            invalidated_at,forgotten_at,access_count,last_accessed_at,use_count,last_used_at,recall_count,last_recalled_at)
            VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,?22,?23,?24,?25,?26,?27,?28,?29,?30,?31,?32,?33,?34,?35)",
            params![memory.id, scope_id, memory.kind.as_str(), memory.summary, portable.summary_defaulted, memory.text, model::text_hash(&memory.text), memory.source,
            json!(memory.entities).to_string(),json!(memory.topics).to_string(),json!(memory.connections).to_string(),memory.metadata.to_string(),memory.importance,
            memory.pinned,status,memory.status_reason,portable.status_before_forget,memory.version,portable.idempotency_key,source,layer,key,portable.managed_fingerprint,
            memory.created_at,memory.updated_at,memory.consolidated_at,memory.expires_at,memory.invalidated_at,memory.forgotten_at,
            memory.usage.access_count,memory.usage.last_accessed_at,memory.usage.use_count,memory.usage.last_used_at,memory.usage.recall_count,memory.usage.last_recalled_at])?;
        let rowid = tx.last_insert_rowid();
        records::write_index(tx, rowid, memory)?;
        if memory.state == "live" {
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
