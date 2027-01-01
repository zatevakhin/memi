use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

use rusqlite::{Connection, Transaction, params};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::{
    Metadata, Operation, Toolset, changes::write_meta, read::read_meta, records::prepare_memory,
};
use crate::{
    error::{Error, Result},
    model::{self, Fields, Importance, Kind, Memory},
    server::Server,
    store::{events::Outbox, records},
};

pub(crate) mod okf;

#[derive(Clone, Copy, Serialize, Deserialize, JsonSchema, clap::ValueEnum)]
#[serde(rename_all = "snake_case")]
pub enum SyncFormat {
    Markdown,
    Okf,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct SyncRequest {
    /// Absolute path to a Markdown directory on the server host.
    pub path: String,
    /// Stable source name used to reconcile later syncs.
    pub source: String,
    /// Distinguish layers of the same source; defaults to workspace.
    pub layer: Option<String>,
    /// Destination scope; defaults to the session scope.
    pub scope: Option<String>,
    /// Defaults to markdown. Use okf to sync references without importing page bodies.
    pub format: Option<SyncFormat>,
    /// Absolute HTTP(S) base URL for OKF places; otherwise use server paths.
    pub base_url: Option<String>,
    /// Preview changes without writing them.
    #[serde(default)]
    pub dry_run: bool,
}

impl SyncRequest {
    fn is_okf(&self) -> bool {
        matches!(self.format, Some(SyncFormat::Okf))
    }
}

#[derive(Default, Serialize, Deserialize, JsonSchema)]
pub struct SyncResult {
    pub created: usize,
    pub updated: usize,
    pub unchanged: usize,
    pub reactivated: Vec<String>,
    pub deactivated: Vec<Deactivated>,
    pub skipped: usize,
    pub diagnostics: Vec<Diagnostic>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub missing_type: Option<usize>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub adopted: Vec<String>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct Deactivated {
    id: String,
    reason: String,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct Diagnostic {
    path: String,
    level: String,
    message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    code: Option<String>,
}

impl Operation for SyncRequest {
    type Output = SyncResult;
    const META: Metadata = Metadata {
        toolset: Toolset::Admin,
        ..write_meta("sources.sync", &["sources", "sync"], "memory_sources", true)
    };
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct SourcesListRequest {
    /// Scope to list; omit for all allowed scopes.
    pub scope: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct SourcesListResult {
    sources: Vec<Source>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    warnings: Vec<super::read::Warning>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
struct Source {
    name: String,
    layer: String,
    scope: String,
    counts: BTreeMap<String, usize>,
    last_synced_at: Option<String>,
}

impl Operation for SourcesListRequest {
    type Output = SourcesListResult;
    const META: Metadata = Metadata {
        toolset: Toolset::Admin,
        ..read_meta("sources.list", &["sources", "list"], "memory_sources")
    };
}

pub(crate) async fn list(
    server: &Server,
    request: SourcesListRequest,
) -> Result<SourcesListResult> {
    use crate::retrieval::ScopeSelection;
    let selection = match &request.scope {
        Some(scope) => ScopeSelection::literal(server, scope)?,
        None => ScopeSelection::broad(server),
    };
    server.store.read(move |conn| {
        let tx = conn.unchecked_transaction()?;
        let eligible = selection.eligible(&tx)?;
        let scope_json = serde_json::json!(eligible.names).to_string();
        let now = model::timestamp(model::now());
        let mut stmt = tx.prepare(
            "SELECT src.name,src.layer,s.name,src.last_synced_at,m.status,m.expires_at
             FROM sources src JOIN scopes s ON s.id=src.scope_id
             LEFT JOIN memories m ON m.scope_id=s.id AND m.managed_source=src.name AND m.managed_layer=src.layer
             WHERE s.name IN (SELECT value FROM json_each(?1)) ORDER BY s.name,src.name,src.layer",
        )?;
        let mut rows = stmt.query([scope_json])?;
        let mut sources = BTreeMap::new();
        while let Some(row) = rows.next()? {
            let scope: String = row.get(2)?;
            let name: String = row.get(0)?;
            let layer: String = row.get(1)?;
            let last_synced_at = row.get(3)?;
            let source = sources.entry((scope.clone(), name.clone(), layer.clone())).or_insert_with(|| Source {
                name, layer, scope, counts: BTreeMap::new(), last_synced_at,
            });
            if let Some(status) = row.get::<_, Option<String>>(4)? {
                let expires_at: Option<String> = row.get(5)?;
                *source.counts.entry(model::effective_state(&status, expires_at.as_deref(), &now)).or_default() += 1;
            }
        }
        Ok(SourcesListResult {
            sources: sources.into_values().collect(),
            warnings: eligible.warning().into_iter().collect(),
        })
    }).await
}

pub(crate) async fn sync(server: &Server, mut request: SyncRequest) -> Result<SyncResult> {
    if !Path::new(&request.path).is_absolute() {
        return Err(Error::usage("source directory path must be absolute"));
    }
    let scope = request
        .scope
        .take()
        .unwrap_or_else(|| server.default_scope.clone());
    model::validate_scope(&scope)?;
    server.policy.check(&scope)?;
    let layer = request.layer.take().unwrap_or_else(|| "workspace".into());
    if request.source.trim().is_empty() || layer.trim().is_empty() {
        return Err(Error::usage("source and layer must not be empty"));
    }
    let max_text = server.max_text_bytes;
    let dry_run = request.dry_run;
    let policy = server.policy.clone();
    let work = tokio::task::spawn_blocking(move || Scan::read(request, layer, scope, max_text))
        .await
        .map_err(|_| Error::new("internal_error", "source scan failed"))??;
    if dry_run {
        server
            .store
            .read(move |conn| work.reconcile(conn, None, None, &policy))
            .await
    } else {
        let embed = server.embed.clone();
        server
            .store
            .write(move |tx, outbox| {
                work.reconcile(tx, Some((tx, outbox)), embed.as_deref(), &policy)
            })
            .await
    }
}

#[derive(Default, Deserialize)]
struct Frontmatter {
    id: Option<String>,
    title: Option<String>,
    content: Option<String>,
    tags: Option<Vec<String>>,
    importance: Option<Value>,
    kind: Option<Kind>,
    entities: Option<Vec<String>>,
    pinned: Option<bool>,
    enabled: Option<bool>,
    #[serde(flatten)]
    metadata: BTreeMap<String, Value>,
}

struct Document {
    path: PathBuf,
    fingerprint: String,
    memory: Option<Memory>,
    summary_defaulted: bool,
    pinned: Option<bool>,
}

struct Scan {
    request: SyncRequest,
    layer: String,
    scope: String,
    now: chrono::DateTime<chrono::Utc>,
    documents: BTreeMap<String, Document>,
    seen: BTreeSet<String>,
    unidentified: bool,
    result: SyncResult,
}

impl Scan {
    fn read(request: SyncRequest, layer: String, scope: String, max_text: usize) -> Result<Self> {
        let root = PathBuf::from(&request.path);
        let base = match request.base_url.as_deref() {
            Some(url) if request.is_okf() => Some(okf::base_url(url)?),
            Some(_) => return Err(Error::usage("--base-url requires --format okf")),
            None => None,
        };
        let is_okf = request.is_okf();
        let mut scan = Self {
            request,
            layer,
            scope,
            now: model::now(),
            documents: BTreeMap::new(),
            seen: BTreeSet::new(),
            unidentified: false,
            result: SyncResult {
                missing_type: is_okf.then_some(0),
                ..SyncResult::default()
            },
        };
        okf::check_index(&mut scan, &root)?;
        // Ordinary Markdown follows symbolic links (dotfile managers link memories into place); each real
        // directory is walked once, so a link back up the tree cannot loop.
        let mut visited = BTreeSet::new();
        if let Ok(real) = fs::canonicalize(&root) {
            visited.insert(real);
        }
        let mut dirs = vec![root.clone()];
        while let Some(dir) = dirs.pop() {
            let entries = match fs::read_dir(&dir) {
                Ok(entries) => entries,
                Err(error) if dir == root => {
                    return Err(Error::new(
                        "source_unavailable",
                        format!("{}: {error}", dir.display()),
                    ));
                }
                Err(error) => {
                    scan.unknown(&dir, error.to_string());
                    continue;
                }
            };
            let mut paths = Vec::new();
            for entry in entries {
                match entry {
                    Ok(entry) if !entry.file_name().as_encoded_bytes().starts_with(b".") => {
                        paths.push(entry.path())
                    }
                    Ok(_) => {}
                    Err(error) => scan.unknown(&dir, error.to_string()),
                }
            }
            paths.sort();
            for path in paths {
                if is_okf
                    && (matches!(
                        path.file_name().and_then(|name| name.to_str()),
                        Some("index.md" | "log.md")
                    ) || path.is_symlink())
                {
                    continue;
                }
                let markdown = path.extension().is_some_and(|ext| ext == "md");
                match fs::metadata(&path) {
                    Ok(meta) if meta.is_dir() => match fs::canonicalize(&path) {
                        Ok(real) => {
                            if visited.insert(real) {
                                dirs.push(path);
                            }
                        }
                        Err(error) => scan.unknown(&path, error.to_string()),
                    },
                    Ok(meta) if meta.is_file() && markdown => {
                        if is_okf {
                            okf::document(&mut scan, &root, &path, base.as_ref(), max_text);
                        } else {
                            scan.document(&root, &path, max_text);
                        }
                    }
                    Ok(_) => {}
                    // A dangling link to something other than a document cannot hide one.
                    Err(_)
                        if !markdown
                            && fs::symlink_metadata(&path).is_ok_and(|m| m.is_symlink()) => {}
                    Err(error) => scan.unknown(&path, error.to_string()),
                }
            }
        }
        Ok(scan)
    }

    fn diagnostic(&mut self, path: &Path, level: &str, message: impl Into<String>) {
        self.result.skipped += usize::from(level == "error");
        self.result.diagnostics.push(Diagnostic {
            path: path.display().to_string(),
            level: level.into(),
            message: message.into(),
            code: None,
        });
    }

    fn conflict(&mut self, path: &Path, message: impl Into<String>) {
        self.diagnostic(path, "error", message);
        self.result
            .diagnostics
            .last_mut()
            .expect("added diagnostic")
            .code = Some("conflict".into());
    }

    fn unknown(&mut self, path: &Path, message: impl Into<String>) {
        self.unidentified = true;
        self.diagnostic(path, "error", message);
    }

    fn document(&mut self, root: &Path, path: &Path, max_text: usize) {
        let bytes = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) => {
                self.unknown(path, error.to_string());
                return;
            }
        };
        let (front, body) = match parse::<Frontmatter>(&bytes) {
            Ok(parsed) => parsed,
            Err(error) => {
                self.unknown(path, error);
                return;
            }
        };
        let fallback = path.strip_prefix(root).unwrap().with_extension("");
        let id = front
            .id
            .as_deref()
            .map(str::trim)
            .filter(|id| !id.is_empty());
        let fallback = fallback.to_string_lossy();
        let id = id.unwrap_or(fallback.trim()).to_lowercase();
        let key = format!("{}:{}:{id}", self.request.source, self.layer);
        if !self.seen.insert(key.clone()) {
            self.documents.remove(&key);
            self.diagnostic(path, "error", format!("duplicate source key {key}"));
            return;
        }
        let importance = front.importance.and_then(|value| {
            match serde_json::from_value::<Importance>(value.clone())
                .ok()
                .filter(|v| v.score().is_ok())
            {
                Some(importance) => Some(importance),
                None => {
                    self.diagnostic(path, "warning", format!("unsupported importance {value}"));
                    None
                }
            }
        });
        let fields = Fields {
            summary: front.title,
            source: Some(self.request.source.clone()),
            topics: front.tags,
            entities: front.entities,
            importance,
            kind: front.kind,
            pinned: front.pinned,
            metadata: Some(json!(front.metadata)),
            ..Fields::default()
        };
        let text = if body.trim().is_empty() {
            front.content.unwrap_or_default()
        } else {
            body.into()
        };
        let summary_defaulted = fields.summary.is_none();
        let summary = summary_defaulted.then(|| {
            let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
            let mut chars = collapsed.chars();
            let mut summary: String = chars.by_ref().take(120).collect();
            if chars.next().is_some() {
                summary.push('\u{2026}');
            }
            summary
        });
        let mut memory = match prepare_memory(
            text,
            &fields,
            self.scope.clone(),
            fields.kind.clone().unwrap_or(Kind::note()),
            self.now,
            max_text,
        ) {
            Ok(memory) => memory,
            Err(error) => {
                self.diagnostic(path, "error", error.message);
                return;
            }
        };
        if let Some(summary) = summary {
            memory.summary = summary;
        }
        self.documents.insert(
            key,
            Document {
                path: path.to_owned(),
                fingerprint: format!("{:x}", Sha256::digest(&bytes)),
                memory: (front.enabled != Some(false)).then_some(memory),
                summary_defaulted,
                pinned: fields.pinned,
            },
        );
    }

    fn reconcile(
        mut self,
        conn: &Connection,
        write: Option<(&Transaction<'_>, &mut Outbox)>,
        embed: Option<&crate::embed::EmbedClient>,
        policy: &crate::server::ScopePolicy,
    ) -> Result<SyncResult> {
        let now = model::timestamp(self.now);
        let mut changed = Vec::new();
        let tx = write.as_ref().map(|(tx, _)| *tx);
        if self.request.is_okf() {
            okf::reconcile(&mut self, conn, tx, embed, &mut changed)?;
        } else {
            self.reconcile_markdown(conn, tx, embed, policy, &mut changed)?;
        }
        if let Some((tx, outbox)) = write {
            let scope_id: i64 = tx.query_row(
                "INSERT INTO scopes (name,created_at,updated_at) VALUES (?1,?2,?2)
                 ON CONFLICT(name) DO UPDATE SET updated_at=CASE WHEN ?3 THEN excluded.updated_at ELSE scopes.updated_at END RETURNING id",
                params![self.scope, now, !changed.is_empty()], |row| row.get(0),
            )?;
            tx.execute("INSERT INTO sources(name,layer,scope_id,root,last_synced_at) VALUES (?1,?2,?3,?4,?5)
                ON CONFLICT(name,layer,scope_id) DO UPDATE SET root=excluded.root,last_synced_at=excluded.last_synced_at",
                params![self.request.source, self.layer, scope_id, self.request.path, now])?;
            if !changed.is_empty() {
                outbox.append(
                    tx,
                    &now,
                    "source.synced",
                    Some(scope_id),
                    changed,
                    json!({"source":self.request.source,"layer":self.layer}),
                )?;
            }
        }
        Ok(self.result)
    }

    fn reconcile_markdown(
        &mut self,
        conn: &Connection,
        tx: Option<&Transaction<'_>>,
        embed: Option<&crate::embed::EmbedClient>,
        policy: &crate::server::ScopePolicy,
        changed: &mut Vec<String>,
    ) -> Result<()> {
        let now = model::timestamp(self.now);
        let mut stmt = conn.prepare(
            "SELECT m.managed_key,m.managed_fingerprint,m.id,m.public_id,m.status,m.managed_source,m.managed_layer
             FROM memories m JOIN scopes s ON s.id=m.scope_id WHERE s.name=?1 AND m.managed_key IS NOT NULL ORDER BY m.managed_key",
        )?;
        let mut owned = BTreeMap::new();
        let mut other = BTreeSet::new();
        let mut rows = stmt.query([&self.scope])?;
        while let Some(row) = rows.next()? {
            let key: String = row.get(0)?;
            if okf::is_key(&key) {
                continue;
            }
            let source: Option<String> = row.get(5)?;
            let layer: Option<String> = row.get(6)?;
            if source.as_deref() == Some(&self.request.source)
                && layer.as_deref() == Some(&self.layer)
            {
                owned.insert(
                    key,
                    Existing {
                        fingerprint: row.get(1)?,
                        rowid: row.get(2)?,
                        id: row.get(3)?,
                        status: row.get(4)?,
                    },
                );
            } else {
                other.insert(key);
            }
        }
        drop(rows);
        drop(stmt);
        for (key, mut doc) in std::mem::take(&mut self.documents) {
            if other.contains(&key) {
                let path = PathBuf::from(&self.request.path);
                self.diagnostic(
                    &path,
                    "error",
                    format!("source key {key} belongs to another source or layer"),
                );
                continue;
            }
            let old = owned.remove(&key);
            // D8: frontmatter entities go through the resolver; a violating file is skipped with
            // an error diagnostic and its memory stays as it is.
            if let Some(memory) = doc.memory.as_mut()
                && !memory.entities.is_empty()
            {
                match crate::store::entities::enforce(
                    conn,
                    policy,
                    &self.scope,
                    "entities",
                    &memory.entities,
                ) {
                    Ok(canonical) => memory.entities = canonical,
                    Err(error) if error.code == "invalid_argument" => {
                        self.diagnostic(&doc.path, "error", error.message);
                        continue;
                    }
                    Err(error) => return Err(error),
                }
            }
            // Frontmatter kinds must be active in the scope, like any other write.
            if let Some(memory) = &doc.memory {
                match super::typed_write::check_kind(conn, &self.scope, memory.kind.as_str()) {
                    Ok(()) => {}
                    Err(error) if error.code == "invalid_argument" => {
                        self.diagnostic(&doc.path, "error", error.message);
                        continue;
                    }
                    Err(error) => return Err(error),
                }
            }
            if let Some(mut memory) = doc.memory.take() {
                match old {
                    None => {
                        self.result.created += 1;
                        if let Some(tx) = tx {
                            records::insert(tx, &mut memory, doc.summary_defaulted, None, embed)?;
                            tx.execute("UPDATE memories SET managed_source=?2,managed_layer=?3,managed_key=?4,managed_fingerprint=?5 WHERE public_id=?1",
                                params![memory.id, self.request.source, self.layer, key, doc.fingerprint])?;
                            changed.push(memory.id);
                        }
                    }
                    Some(old) => {
                        let edited = old.fingerprint.as_deref() != Some(&doc.fingerprint);
                        let inactive = old.status == "inactive";
                        if inactive {
                            self.result.reactivated.push(old.id.clone());
                        } else if edited {
                            self.result.updated += 1;
                        } else {
                            self.result.unchanged += 1;
                        }
                        if let Some(tx) = tx {
                            if edited {
                                replace_document(tx, &old, &doc, memory, &now, embed)?;
                            } else if inactive {
                                tx.execute("UPDATE memories SET status='live',status_reason=NULL,updated_at=?2 WHERE id=?1", params![old.rowid, now])?;
                                if let Some(embed) = embed {
                                    memory.id.clone_from(&old.id);
                                    crate::embed::queue::enqueue(
                                        tx,
                                        old.rowid,
                                        &mut memory,
                                        doc.summary_defaulted,
                                        &embed.settings,
                                    )?;
                                }
                            }
                            if edited || inactive {
                                changed.push(old.id);
                            }
                        }
                    }
                }
            } else if let Some(old) = old {
                deactivate(&mut self.result, tx, changed, old, "disabled", &now)?;
            }
        }
        // If a file's key could not be read, it may own any of the otherwise missing keys.
        if !self.unidentified {
            for (key, old) in owned {
                if !self.seen.contains(&key) {
                    deactivate(&mut self.result, tx, changed, old, "removed", &now)?;
                }
            }
        }
        Ok(())
    }
}

struct Existing {
    fingerprint: Option<String>,
    rowid: i64,
    id: String,
    status: String,
}

fn parse<T: serde::de::DeserializeOwned + Default>(
    bytes: &[u8],
) -> std::result::Result<(T, &str), String> {
    let text = std::str::from_utf8(bytes).map_err(|e| e.to_string())?;
    let mut lines = text.split_inclusive('\n');
    let first = lines.next().unwrap_or_default();
    if first.trim_end_matches(['\r', '\n']) != "---" {
        return Ok((T::default(), text));
    }
    let mut offset = first.len();
    for line in lines {
        if line.trim_end_matches(['\r', '\n']) == "---" {
            let yaml = &text[first.len()..offset];
            let fields = if yaml.trim().is_empty() {
                T::default()
            } else {
                yaml_serde::from_str(yaml).map_err(|e| format!("invalid frontmatter: {e}"))?
            };
            return Ok((fields, &text[offset + line.len()..]));
        }
        offset += line.len();
    }
    Err("unterminated frontmatter".into())
}

fn deactivate(
    result: &mut SyncResult,
    tx: Option<&Transaction<'_>>,
    changed: &mut Vec<String>,
    old: Existing,
    reason: &str,
    now: &str,
) -> Result<()> {
    if old.status != "inactive" {
        if let Some(tx) = tx {
            tx.execute(
                "UPDATE memories SET status='inactive',status_reason=?2,updated_at=?3,
                 status_before_forget=NULL,forgotten_at=NULL,invalidated_at=NULL WHERE id=?1",
                params![old.rowid, reason, now],
            )?;
            changed.push(old.id.clone());
        }
        result.deactivated.push(Deactivated {
            id: old.id,
            reason: reason.into(),
        });
    }
    Ok(())
}

fn replace_document(
    tx: &Transaction<'_>,
    old: &Existing,
    doc: &Document,
    mut memory: Memory,
    now: &str,
    embed: Option<&crate::embed::EmbedClient>,
) -> Result<()> {
    let previous = records::by_id(tx, &old.id, now)?
        .expect("owned memory in this transaction")
        .memory;
    memory.id.clone_from(&old.id);
    memory.version = previous.version + 1;
    memory.pinned = doc.pinned.unwrap_or(previous.pinned);
    tx.execute("INSERT INTO memory_versions(memory_id,version,snapshot_json,replaced_at) VALUES (?1,?2,?3,?4)",
        params![old.rowid, previous.version, json!(previous).to_string(), now])?;
    if !previous.references.is_empty() {
        let scope_id = tx.query_row(
            "SELECT scope_id FROM memories WHERE id=?1",
            [old.rowid],
            |r| r.get(0),
        )?;
        records::replace_references(tx, old.rowid, scope_id, &[])?;
    }
    tx.execute("UPDATE memories SET kind=?2,summary=?3,summary_defaulted=?4,text=?5,text_hash=?6,source=?7,
        entities_json=?8,topics_json=?9,connections_json=?10,metadata_json=?11,importance=?12,pinned=?13,status='live',
        status_reason=NULL,status_before_forget=NULL,version=?14,managed_fingerprint=?15,updated_at=?16,
        consolidated_at=NULL,expires_at=NULL,invalidated_at=NULL,forgotten_at=NULL,
        recorded_by=NULL,origin=NULL,observed_at=NULL WHERE id=?1",
        params![old.rowid, memory.kind.as_str(), memory.summary, doc.summary_defaulted, memory.text, model::text_hash(&memory.text), memory.source,
        json!(memory.entities).to_string(), json!(memory.topics).to_string(), json!(memory.connections).to_string(), memory.metadata.to_string(),
        memory.importance, memory.pinned, memory.version, doc.fingerprint, now])?;
    records::write_index(tx, old.rowid, &memory)?;
    reset_embedding(tx, old.rowid, &mut memory, doc.summary_defaulted, embed)
}

fn reset_embedding(
    tx: &Transaction<'_>,
    rowid: i64,
    memory: &mut Memory,
    summary_defaulted: bool,
    embed: Option<&crate::embed::EmbedClient>,
) -> Result<()> {
    tx.execute("DELETE FROM memory_embeddings WHERE memory_id=?1", [rowid])?;
    crate::embed::queue::delete_vectors(tx, rowid)?;
    tx.execute(
        "DELETE FROM near_duplicates WHERE a_id=?1 OR b_id=?1",
        [&memory.id],
    )?;
    if let Some(embed) = embed {
        crate::embed::queue::enqueue(tx, rowid, memory, summary_defaulted, &embed.settings)?;
    }
    Ok(())
}
