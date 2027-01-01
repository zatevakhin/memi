use super::typed_write;
use crate::store::events::Outbox;
use rusqlite::Transaction;
use rusqlite::{Connection, params};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::{Metadata, Operation, Toolset, read::read_meta};
use crate::{
    error::{Error, Result},
    model::{self, Fields, Kind, Memory},
    server::{ScopePolicy, Server},
    store::{entities, records},
};

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct UpdateRequest {
    /// ID of the memory to edit.
    pub id: String,
    /// Fail if the current version differs.
    pub expected_version: Option<i64>,
    /// Allow edits to a memory managed by a source.
    #[serde(default)]
    pub force: bool,
    /// Replacement text; omit to keep the current text.
    pub text: Option<String>,
    /// Give an untyped memory this type; a typed memory keeps its type.
    #[serde(rename = "type")]
    pub type_name: Option<String>,
    /// Typed field values merged by name; `null` clears a field.
    #[serde(rename = "fields")]
    pub typed_fields: Option<serde_json::Map<String, serde_json::Value>>,
    /// Live same-scope memory IDs to cite as evidence.
    #[serde(default)]
    pub evidence: Vec<String>,
    #[serde(flatten)]
    pub fields: Fields,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct MemoryResult {
    pub memory: Memory,
    /// Set when the patch gave an untyped record its type.
    #[serde(skip)]
    #[schemars(skip)]
    pub promoted: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<crate::typed::LengthDiagnostic>,
}

pub(crate) const fn write_meta(
    method: &'static str,
    cli_path: &'static [&'static str],
    tool: &'static str,
    idempotent: bool,
) -> Metadata {
    Metadata {
        method,
        cli_path,
        tool,
        toolset: Toolset::Admin,
        read_only: false,
        destructive: false,
        idempotent,
        streaming: false,
    }
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct DescribeScopeRequest {
    /// Existing literal scope name.
    pub name: String,
    /// Scope description. An empty string clears it; omitting it leaves it unchanged.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "super::read::present"
    )]
    pub description: Option<String>,
    /// Stored level. Set to normal to clear an override; omit to leave it unchanged.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "super::read::present"
    )]
    pub privacy: Option<crate::retrieval::Privacy>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct DescribeScopeResult {
    pub scope: String,
    pub description: Option<String>,
    pub privacy: crate::retrieval::Privacy,
    pub changed: bool,
}

impl Operation for DescribeScopeRequest {
    type Output = DescribeScopeResult;
    const META: Metadata = Metadata {
        toolset: Toolset::Admin,
        ..write_meta(
            "maintenance.describe_scope",
            &["maintenance", "describe-scope"],
            "memory_describe_scope",
            true,
        )
    };
}

pub(crate) async fn describe_scope(
    server: &Server,
    request: DescribeScopeRequest,
) -> Result<DescribeScopeResult> {
    use crate::retrieval::Privacy;
    use rusqlite::OptionalExtension;

    let scope = request.name;
    model::validate_scope(&scope)?;
    server.policy.check(&scope)?;
    if request.description.is_none() && request.privacy.is_none() {
        return Err(Error::usage("supply a description or privacy level"));
    }
    let now = model::timestamp(model::now());
    server
        .store
        .write(move |tx, outbox| {
            let (id, current, stored): (i64, Option<String>, Option<Privacy>) = tx
                .query_row(
                    "SELECT s.id,s.description,p.privacy FROM scopes s
                     LEFT JOIN scope_privacy p ON p.scope_id=s.id WHERE s.name=?1",
                    [&scope],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()?
                .ok_or_else(|| Error::new("not_found", "scope not found"))?;
            let stored = stored.unwrap_or_default();
            let privacy = request.privacy.unwrap_or(stored);
            let description = match request.description {
                Some(text) => (!text.is_empty()).then_some(text),
                None => current.clone(),
            };
            let description_changed = description != current;
            let changed = description_changed || privacy != stored;
            if privacy != stored {
                if privacy == Privacy::Normal {
                    tx.execute("DELETE FROM scope_privacy WHERE scope_id=?1", [id])?;
                } else {
                    tx.execute(
                        "INSERT INTO scope_privacy(scope_id,privacy) VALUES (?1,?2)
                         ON CONFLICT(scope_id) DO UPDATE SET privacy=excluded.privacy",
                        params![id, privacy.as_str()],
                    )?;
                }
            }
            if description_changed {
                tx.execute(
                    "UPDATE scopes SET description=?2, updated_at=?3 WHERE id=?1",
                    params![id, description, now],
                )?;
            } else if changed {
                tx.execute(
                    "UPDATE scopes SET updated_at=?2 WHERE id=?1",
                    params![id, now],
                )?;
            }
            if changed {
                outbox.append(tx, &now, "scope.updated", Some(id), vec![], json!({}))?;
            }
            Ok(DescribeScopeResult {
                scope,
                description,
                privacy,
                changed,
            })
        })
        .await
}

pub(crate) fn update_in(
    tx: &Transaction<'_>,
    outbox: &mut Outbox,
    policy: &ScopePolicy,
    embed: Option<&crate::embed::EmbedClient>,
    max_text: usize,
    mut request: UpdateRequest,
    instant: chrono::DateTime<chrono::Utc>,
) -> Result<MemoryResult> {
    request.fields.validate()?;
    let clear_expiry = request.fields.expires_at.as_deref() == Some("none");
    let expiry = if clear_expiry {
        None
    } else {
        request.fields.expiry(instant)?
    };
    let now = model::timestamp(instant);
    let mut memory = get_required(tx, &request.id, &now, policy)?;
    // D8: entities are checked when the call sets them (a full replace).
    if let Some(values) = &request.fields.entities {
        request.fields.entities = Some(entities::enforce(
            tx,
            policy,
            &memory.scope,
            "entities",
            values,
        )?);
    }
    let typed_request = request.type_name.is_some()
        || request.typed_fields.is_some()
        || !request.evidence.is_empty();
    let non_summary_patch = has_non_pin_fields(&request.fields) || typed_request;
    let review = request.text.is_some() && super::sources::okf::is_managed_reference(&memory);
    if non_summary_patch || (request.text.is_some() && !review) {
        check_managed(&memory, request.force)?;
    }
    if let Some(expected) = request.expected_version
        && expected != memory.version
    {
        return Err(Error::new("conflict", "memory version changed").with_details(json!({"expected_version":expected, "version":memory.version, "fields": memory.fields})));
    }
    if let Some(kind) = &request.fields.kind
        && (*kind == Kind::insight()) != (memory.kind == Kind::insight())
    {
        return Err(Error::usage("kind cannot become or stop being insight"));
    }
    let target = match (&memory.type_name, &request.type_name) {
        (Some(current), Some(requested)) if current != requested => {
            return Err(Error::usage(format!(
                "a `{current}` record cannot become `{requested}`; write a new record of that type"
            )));
        }
        (Some(name), _) | (None, Some(name)) => Some(typed_write::lookup(tx, &memory.scope, name)?),
        (None, None) => None,
    };
    if target.is_none() && request.typed_fields.is_some() {
        return Err(Error::usage("`fields` need a `type`; name one with `type`"));
    }
    if let Some(kind) = &request.fields.kind {
        if let Some(typed) = &target
            && kind.as_str() != typed.ty.kind
        {
            return Err(Error::usage(format!(
                "kind `{}` conflicts with type `{}`, whose kind is `{}`",
                kind.as_str(),
                typed.name,
                typed.ty.kind
            ))
            .with_details(json!({"field": "kind"})));
        }
        typed_write::check_kind(tx, &memory.scope, kind.as_str())?;
    }
    if let Some(text) = &request.text {
        if target.is_none() {
            model::validate_text(text, max_text)?;
        } else if text.len() > max_text {
            return Err(Error::usage(format!(
                "text must be at most {max_text} bytes"
            )));
        }
    }
    let warnings = if let Some(typed) = &target {
        crate::typed::check_lengths(&typed.ty, request.fields.summary.as_deref(), |name| {
            request.typed_fields.as_ref()?.get(name)
        })?
    } else {
        Vec::new()
    };
    let (rowid, scope_id, mut summary_defaulted): (i64, i64, bool) = tx.query_row(
        "SELECT id,scope_id,summary_defaulted FROM memories WHERE public_id=?1",
        [&memory.id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    let evidence = typed_write::resolve_evidence(
        tx,
        &memory.scope,
        &request.evidence,
        &Default::default(),
        &now,
    )?;
    if evidence.iter().any(|(id, _)| *id == memory.id) {
        return Err(Error::usage("a memory cannot be its own evidence"));
    }
    let mut snapshot = json!(memory);
    snapshot["snapshot_summary_defaulted"] = json!(summary_defaulted);
    tx.execute("INSERT INTO memory_versions (memory_id,version,snapshot_json,replaced_at) VALUES (?1,?2,?3,?4)",
        params![rowid, memory.version, snapshot.to_string(), now])?;
    let promote = target.is_some() && memory.type_name.is_none();
    let explicit = match (&target, request.fields.entities.clone()) {
        (_, Some(values)) => values,
        (Some(_), None) => typed_write::explicit_entities(tx, rowid, &memory)?,
        (None, None) => Vec::new(),
    };
    let old_rendered = memory.rendered_text.clone();
    let merged = match &target {
        Some(typed) => {
            let mut input = request.typed_fields.take().unwrap_or_default();
            if review {
                input.insert("outdated".into(), json!(false));
            }
            Some(typed_write::merge(
                tx,
                &memory.scope,
                typed,
                &memory.fields,
                &memory.validation.issues,
                &input,
                false,
            )?)
        }
        None => None,
    };
    let mut fields = request.fields;
    let check_inputs = request.text.is_some()
        || fields.summary.is_some()
        || memory.embedding.state == "disabled"
        || target.is_some();
    let text_changed = request
        .text
        .as_ref()
        .is_some_and(|text| text != &memory.text);
    let mut content_changed = text_changed
        || fields
            .summary
            .as_ref()
            .is_some_and(|summary| summary_defaulted || summary != &memory.summary);
    if let Some(text) = request.text {
        memory.text = text;
    }
    if let Some(summary) = fields.summary.take() {
        memory.summary = summary;
        summary_defaulted = false;
    } else if target.is_none() && summary_defaulted && text_changed {
        memory.summary = model::default_summary(&memory.text);
    }
    macro_rules! apply {
        ($field:ident) => {
            if let Some(value) = fields.$field {
                memory.$field = value;
            }
        };
    }
    apply!(source);
    apply!(kind);
    apply!(entities);
    apply!(topics);
    apply!(connections);
    apply!(pinned);
    apply!(metadata);
    memory.attribution.apply(fields.attribution);
    if let Some(references) = fields.references {
        records::replace_references(tx, rowid, scope_id, &references)?;
        memory.references = references;
    }
    if let Some(importance) = fields.importance {
        memory.importance = importance.score()?;
    }
    if expiry.is_some() || clear_expiry {
        memory.expires_at = expiry;
        memory.expires_at_source = Some(model::ExpirySource::Manual);
        if memory.state == "expired" {
            memory.state = "live".into();
        }
        memory.state = model::effective_state(&memory.state, memory.expires_at.as_deref(), &now);
    }
    let mut identity_key = None;
    if let (Some(typed), Some(merged)) = (&target, merged) {
        memory.type_name = Some(typed.name.clone());
        memory.definition_revision = Some(typed.revision);
        if promote {
            memory.kind = Kind::new(typed.ty.kind.clone());
        }
        memory.fields = merged.fields;
        memory.validation = model::Validation::of(merged.issues);
        let rendered = crate::typed::render(&memory.fields, &memory.text);
        if summary_defaulted && (!typed.core_reference || promote) {
            memory.summary = crate::typed::generated_summary(&typed.ty, &rendered);
        }
        content_changed |= old_rendered.as_deref() != Some(rendered.as_str());
        memory.rendered_text = Some(rendered);
        memory.entities = typed_write::mentions(&explicit, &typed.ty, &memory.fields);
        super::retention::apply_type_expiry(tx, &mut memory, Some(&typed.ty), instant, &now)?;
        identity_key = crate::typed::identity_key(&typed.ty, &memory.fields);
        if let Some(key) = &identity_key
            && memory.state == "live"
            && let Some(owner) = typed_write::find_owner(
                tx,
                &memory.scope,
                &typed.name,
                key,
                Some(&memory.id),
                &now,
            )?
        {
            return Err(typed_write::conflict(&owner));
        }
    }
    memory.updated_at = now.clone();
    memory.version += 1;
    tx.execute("UPDATE memories SET kind=?1,summary=?2,summary_defaulted=?3,text=?4,text_hash=?5,source=?6,
        entities_json=?7,topics_json=?8,connections_json=?9,metadata_json=?10,importance=?11,pinned=?12,
        updated_at=?13,expires_at=?14,version=?15,recorded_by=?17,origin=?18,observed_at=?19 WHERE id=?16",
        params![memory.kind.as_str(), memory.summary,
        summary_defaulted, memory.text, model::text_hash(&memory.text), memory.source, json!(memory.entities).to_string(),
        json!(memory.topics).to_string(), json!(memory.connections).to_string(), memory.metadata.to_string(),
        memory.importance, memory.pinned, now, memory.expires_at, memory.version, rowid,
        memory.attribution.recorded_by, memory.attribution.origin.map(model::Origin::as_str),
        memory.attribution.observed_at])?;
    records::save_expiry_source(tx, rowid, memory.expires_at_source)?;
    if let Some(typed) = &target {
        records::update_typed(tx, rowid, &memory)?;
        super::retention::reschedule(tx, rowid, typed.ty.forget.as_ref(), &now, false)?;
        if memory.state == "live" {
            tx.execute(
                "UPDATE memory_cleanup SET identity_released=0 WHERE memory_id=?1",
                [rowid],
            )?;
        }
        let owner = identity_key
            .as_deref()
            .filter(|_| memory.state != "expired");
        typed_write::save_state(tx, rowid, owner, &explicit)?;
        typed_write::project(tx, rowid, Some(&typed.ty), &memory.fields, &now)?;
    }
    typed_write::link_evidence(tx, &memory.id, scope_id, &evidence, &now)?;
    if crate::embed::queue::type_excluded(tx, rowid)? {
        crate::embed::queue::drop_work(tx, rowid, &memory.id)?;
        memory.embedding = model::Embedding {
            state: "disabled".into(),
            reason: Some("type".into()),
            ..Default::default()
        };
    } else if let Some(embed) = embed {
        if check_inputs {
            crate::embed::queue::enqueue(
                tx,
                rowid,
                &mut memory,
                summary_defaulted,
                &embed.settings,
            )?;
        }
    } else if content_changed
        && tx.execute("DELETE FROM memory_embeddings WHERE memory_id=?1", [rowid])? > 0
    {
        crate::embed::queue::delete_vectors(tx, rowid)?;
        tx.execute(
            "DELETE FROM near_duplicates WHERE a_id=?1 OR b_id=?1",
            [&memory.id],
        )?;
    }
    tx.execute(
        "UPDATE scopes SET updated_at=?2 WHERE id=?1",
        params![scope_id, now],
    )?;
    records::write_index(tx, rowid, &memory)?;
    outbox.append(
        tx,
        &now,
        "memory.updated",
        Some(scope_id),
        vec![memory.id.clone()],
        json!({"version":memory.version}),
    )?;
    Ok(MemoryResult {
        memory,
        promoted: promote,
        warnings,
    })
}

fn has_non_pin_fields(fields: &Fields) -> bool {
    let Fields {
        summary,
        source,
        attribution,
        references,
        kind,
        entities,
        topics,
        connections,
        importance,
        pinned: _,
        ttl,
        expires_at,
        metadata,
    } = fields;
    summary.is_some()
        || source.is_some()
        || !attribution.is_empty()
        || references.is_some()
        || kind.is_some()
        || entities.is_some()
        || topics.is_some()
        || connections.is_some()
        || importance.is_some()
        || ttl.is_some()
        || expires_at.is_some()
        || metadata.is_some()
}

pub(crate) fn check_managed(memory: &Memory, force: bool) -> Result<()> {
    if !force && let Some(managed) = &memory.managed {
        let key = managed.key.as_deref().unwrap_or(&managed.source);
        return Err(Error::new(
            "managed_by_source",
            format!("memory is managed by source key {key}"),
        )
        .with_details(json!({"key": key})));
    }
    Ok(())
}

pub(crate) fn get_required(
    conn: &Connection,
    id: &str,
    now: &str,
    policy: &ScopePolicy,
) -> Result<Memory> {
    let memory = records::by_id(conn, id, now)?
        .ok_or_else(|| Error::new("not_found", "memory not found"))?
        .memory;
    policy.check(&memory.scope)?;
    Ok(memory)
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct HistoryRequest {
    /// ID of the memory whose versions to read.
    pub id: String,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct HistoryResult {
    pub id: String,
    pub versions: Vec<PreviousVersion>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct PreviousVersion {
    pub version: i64,
    pub replaced_at: String,
    pub snapshot: Memory,
}

impl Operation for HistoryRequest {
    type Output = HistoryResult;
    const META: Metadata = Metadata {
        toolset: Toolset::Agent,
        ..read_meta("history", &["history"], "memory_history")
    };
}

pub(crate) async fn history(server: &Server, request: HistoryRequest) -> Result<HistoryResult> {
    let policy = server.policy.clone();
    server
        .store
        .read(move |conn| history_on(conn, &policy, request))
        .await
}

pub(crate) fn history_on(
    conn: &Connection,
    policy: &ScopePolicy,
    request: HistoryRequest,
) -> Result<HistoryResult> {
    get_required(conn, &request.id, &model::timestamp(model::now()), policy)?;
    let mut stmt = conn.prepare_cached(
        "SELECT v.version, v.replaced_at, v.snapshot_json FROM memory_versions v
            JOIN memories m ON m.id=v.memory_id WHERE m.public_id=?1 ORDER BY v.version DESC",
    )?;
    let mut versions = Vec::new();
    for row in stmt.query_map([&request.id], |r| {
        Ok((r.get(0)?, r.get(1)?, r.get::<_, String>(2)?))
    })? {
        let (version, replaced_at, data) = row?;
        let snapshot = Memory::from_snapshot(&data)
            .map_err(|_| Error::new("store_unavailable", "invalid version snapshot"))?;
        versions.push(PreviousVersion {
            version,
            replaced_at,
            snapshot,
        });
    }
    Ok(HistoryResult {
        id: request.id,
        versions,
    })
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct SupersedeRequest {
    /// ID of the live memory to replace.
    pub id: String,
    /// Fail with `conflict` if the current version of the replaced memory differs.
    pub expected_version: Option<i64>,
    /// Allow replacing a memory managed by a source.
    #[serde(default)]
    pub force: bool,
    /// Required full text of the replacement memory.
    pub text: Option<String>,
    /// Destination scope; defaults to the original memory's scope.
    pub scope: Option<String>,
    /// Why the original assertion was replaced.
    pub change_reason: Option<model::ChangeReason>,
    /// Make the replacement a typed record. A same-key replacement takes over the identity of
    /// the record it supersedes atomically.
    #[serde(rename = "type")]
    pub type_name: Option<String>,
    /// Typed field values of the replacement.
    #[serde(rename = "fields")]
    pub typed_fields: Option<serde_json::Map<String, serde_json::Value>>,
    /// Live same-scope memory IDs cited as evidence by a typed replacement.
    #[serde(default)]
    pub evidence: Vec<String>,
    #[serde(flatten)]
    pub fields: Fields,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct SupersedeResult {
    pub previous: Memory,
    pub memory: Memory,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<crate::typed::LengthDiagnostic>,
}

pub(crate) fn supersede_in(
    tx: &Transaction<'_>,
    outbox: &mut Outbox,
    request: SupersedeRequest,
    ctx: &super::records::Ctx<'_>,
) -> Result<SupersedeResult> {
    let &super::records::Ctx {
        policy,
        privacy,
        embed,
        max_text: max_text_bytes,
        instant,
    } = ctx;
    let now = model::timestamp(instant);
    let mut previous = get_required(tx, &request.id, &now, policy)?;
    check_managed(&previous, request.force)?;
    if let Some(expected) = request.expected_version
        && expected != previous.version
    {
        return Err(Error::new("conflict", "memory version changed").with_details(
                    json!({"expected_version": expected, "version": previous.version, "fields": previous.fields}),
                ));
    }
    if previous.state != "live" {
        let mut error = Error::new("invalid_state", "only a live memory can be superseded");
        if previous.state == "superseded" {
            let links = super::read::links(tx, &request.id, policy)?;
            for link in links
                .incoming
                .into_iter()
                .filter(|link| link.relation == "supersedes")
            {
                let Some(replacement) = records::by_id(tx, &link.from, &now)? else {
                    continue;
                };
                let scope = &replacement.memory.scope;
                if scope == &previous.scope
                    || request.scope.as_ref() == Some(scope)
                    || crate::retrieval::stored_privacy(tx, scope)? <= privacy
                {
                    error.message = format!("memory already superseded by {}", link.from);
                    error.details = Some(json!({"superseded_by":link.from}));
                    break;
                }
            }
        }
        return Err(error);
    }
    let text = request
        .text
        .ok_or_else(|| Error::usage("replacement text is required"))?;
    if request.fields.kind == Some(Kind::insight()) {
        return Err(Error::usage("kind insight is reserved for consolidation"));
    }
    let scope = request.scope.unwrap_or_else(|| previous.scope.clone());
    if request.type_name.is_some() || request.typed_fields.is_some() {
        // A typed replacement: the superseded record releases its identity first, so
        // a same-key replacement takes the key over in this one transaction. Any other
        // owner of the key still refuses with `conflict` and nothing changes.
        // As on an untyped replacement, unset legacy fields are inherited except kind
        // (the type supplies it), expiry and summary; inherited mentions are the
        // explicit ones, since field mentions follow the new fields.
        let mut fields = request.fields;
        fields.source.get_or_insert_with(|| previous.source.clone());
        if fields.entities.is_none() {
            let stored: Option<String> = tx.query_row(
                "SELECT explicit_entities_json FROM memories WHERE public_id=?1",
                [&previous.id],
                |r| r.get(0),
            )?;
            fields.entities = Some(
                stored
                    .and_then(|text| serde_json::from_str(&text).ok())
                    .unwrap_or_else(|| previous.entities.clone()),
            );
        }
        fields.topics.get_or_insert_with(|| previous.topics.clone());
        fields
            .connections
            .get_or_insert_with(|| previous.connections.clone());
        fields
            .importance
            .get_or_insert(model::Importance::Score(previous.importance));
        fields.pinned.get_or_insert(previous.pinned);
        fields
            .metadata
            .get_or_insert_with(|| previous.metadata.clone());
        let scope_id = set_state(tx, &previous.id, &now, "superseded", None, None)?;
        let item = super::records::WriteItem {
            text: Some(text),
            type_name: request.type_name,
            typed_fields: request.typed_fields,
            evidence: request.evidence,
            fields,
            ..Default::default()
        };
        let written = super::records::write_item(tx, outbox, ctx, &scope, item)?;
        if !written.created {
            return Err(
                Error::new("conflict", "another live record already owns this identity")
                    .with_details(json!({"id": written.memory.id})),
            );
        }
        let mut memory = written.memory;
        memory.change_reason = request.change_reason;
        if let Some(reason) = request.change_reason {
            tx.execute(
                "UPDATE memories SET change_reason=?2 WHERE public_id=?1",
                params![memory.id, reason.as_str()],
            )?;
        }
        let new_scope: i64 = tx.query_row(
            "SELECT scope_id FROM memories WHERE public_id=?1",
            [&memory.id],
            |r| r.get(0),
        )?;
        records::add_link(tx, &memory.id, &previous.id, "supersedes", new_scope, &now)?;
        outbox.append(
            tx,
            &now,
            "memory.superseded",
            Some(scope_id),
            vec![previous.id.clone(), memory.id.clone()],
            json!({}),
        )?;
        previous.state = "superseded".into();
        previous.updated_at = now;
        return Ok(SupersedeResult {
            previous,
            memory,
            warnings: written.warnings,
        });
    }
    let mut fields = request.fields;
    // D8: only entities the call sets are checked; inherited ones are not set by it.
    if let Some(values) = &fields.entities {
        fields.entities = Some(entities::enforce(tx, policy, &scope, "entities", values)?);
    }
    // Unset legacy fields are inherited except expiry and summary. Attribution belongs
    // to the replacement assertion and is never inherited.
    fields.source.get_or_insert_with(|| previous.source.clone());
    fields
        .entities
        .get_or_insert_with(|| previous.entities.clone());
    fields.topics.get_or_insert_with(|| previous.topics.clone());
    fields
        .connections
        .get_or_insert_with(|| previous.connections.clone());
    fields
        .importance
        .get_or_insert(model::Importance::Score(previous.importance));
    fields.pinned.get_or_insert(previous.pinned);
    fields
        .metadata
        .get_or_insert_with(|| previous.metadata.clone());
    let kind = fields.kind.get_or_insert(previous.kind.clone()).clone();
    typed_write::check_kind(tx, &scope, kind.as_str())?;
    let mut memory =
        super::records::prepare_memory(text, &fields, scope, kind, instant, max_text_bytes)?;
    memory.change_reason = request.change_reason;
    let new_scope = records::insert(tx, &mut memory, fields.summary.is_none(), None, embed)?;
    let scope_id = set_state(tx, &previous.id, &now, "superseded", None, None)?;
    records::add_link(tx, &memory.id, &previous.id, "supersedes", new_scope, &now)?;
    outbox.append(
        tx,
        &now,
        "memory.superseded",
        Some(scope_id),
        vec![previous.id.clone(), memory.id.clone()],
        json!({}),
    )?;
    previous.state = "superseded".into();
    previous.updated_at = now;
    Ok(SupersedeResult {
        previous,
        memory,
        warnings: Vec::new(),
    })
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct InvalidateRequest {
    /// IDs of memories to mark invalid.
    pub ids: Vec<String>,
    /// Why the facts are no longer valid.
    pub reason: Option<String>,
    /// Allow invalidating memories managed by a source.
    #[serde(default)]
    pub force: bool,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct RestoreRequest {
    /// IDs of forgotten or invalidated memories to restore.
    pub ids: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct MemoriesResult {
    pub memories: Vec<Memory>,
}

impl Operation for InvalidateRequest {
    type Output = MemoriesResult;
    const META: Metadata = Metadata {
        destructive: true,
        ..write_meta(
            "maintenance.invalidate",
            &["maintenance", "invalidate"],
            "memory_invalidate",
            false,
        )
    };
}

impl Operation for RestoreRequest {
    type Output = MemoriesResult;
    const META: Metadata = write_meta(
        "maintenance.restore",
        &["maintenance", "restore"],
        "memory_restore",
        true,
    );
}

pub(crate) async fn transition(
    server: &Server,
    ids: Vec<String>,
    invalidate: bool,
    reason: Option<String>,
    force: bool,
) -> Result<MemoriesResult> {
    super::read::validate_ids(&ids)?;
    let policy = server.policy.clone();
    let instant = model::now();
    let now = model::timestamp(instant);
    let embedding = server.embed.is_some();
    // A reset (D10) queues only live memories; queue a restored memory that has no queue row.
    let queue = move |tx: &rusqlite::Transaction<'_>, id: &str, now: &str| -> Result<()> {
        if embedding {
            tx.execute(
                concat!("INSERT OR IGNORE INTO memory_embeddings(memory_id,state,updated_at)
                SELECT m.id,'pending',?2 FROM memories m JOIN scopes s ON s.id=m.scope_id
                WHERE m.public_id=?1 AND m.status='live' AND (m.expires_at IS NULL OR m.expires_at>?2) AND NOT ",
                    crate::embed::queue::type_excluded_sql!()),
                params![id, now],
            )?;
        }
        Ok(())
    };
    server
        .store
        .write(move |tx, outbox| {
            let mut seen = std::collections::HashSet::new();
            let mut memories = Vec::new();
            for id in ids.into_iter().filter(|id| seen.insert(id.clone())) {
                let mut memory = get_required(tx, &id, &now, &policy)?;
                if invalidate {
                    check_managed(&memory, force)?;
                }
                if !invalidate && memory.state == "forgotten" {
                    let before: Option<String> = tx.query_row(
                        "SELECT status_before_forget FROM memories WHERE public_id=?1",
                        [&id],
                        |r| r.get(0),
                    )?;
                    if before.as_deref().is_none_or(|s| s == "live") {
                        let ty = memory.type_name.as_deref()
                            .map(|name| typed_write::lookup(tx, &memory.scope, name)).transpose()?;
                        if memory.forgotten_by == Some(model::ForgottenBy::Type) {
                            memory.expires_at_source = Some(model::ExpirySource::Manual);
                            memory.expires_at = None;
                        } else {
                            super::retention::apply_type_expiry(tx, &mut memory, ty.as_ref().map(|typed| &typed.ty), instant, &now)?;
                        }
                        if memory.expires_at.as_deref().is_none_or(|date| date > now.as_str()) {
                            typed_write::ensure_unowned(tx, &id, &now)?;
                        }
                    }
                    let (scope, rowid) = tx.query_row(
                        "UPDATE memories SET status=COALESCE(status_before_forget,'live'),
                        status_before_forget=NULL,forgotten_at=NULL,status_reason=NULL,updated_at=?2,expires_at=?3
                        WHERE public_id=?1 RETURNING scope_id,id",
                        params![id, now, memory.expires_at],
                        |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)),
                    )?;
                    records::save_expiry_source(tx, rowid, memory.expires_at_source)?;
                    tx.execute("UPDATE memory_cleanup SET forgotten_by_type=0,embedding_dropped=0,due_at=NULL WHERE memory_id=?1", [rowid])?;
                    let ty = memory.type_name.as_deref().map(|name| typed_write::lookup(tx, &memory.scope, name)).transpose()?;
                    super::retention::reschedule(tx, rowid, ty.as_ref().and_then(|typed| typed.ty.forget.as_ref()), &now, false)?;
                    tx.execute(
                        "UPDATE scopes SET updated_at=?2 WHERE id=?1",
                        params![scope, now],
                    )?;
                    queue(tx, &id, &now)?;
                    let restored = get_required(tx, &id, &now, &policy)?;
                    outbox.append(
                        tx,
                        &now,
                        "memory.restored",
                        Some(scope),
                        vec![id],
                        json!({"state":restored.state}),
                    )?;
                    memories.push(restored);
                    continue;
                }
                let (before, after, event, invalidated_at) = if invalidate {
                    (
                        "live",
                        "invalidated",
                        "memory.invalidated",
                        Some(now.as_str()),
                    )
                } else {
                    ("invalidated", "live", "memory.restored", None)
                };
                if memory.state != before {
                    return Err(Error::new(
                        "invalid_state",
                        format!("memory {id} must be {before}"),
                    )
                    .with_details(json!({"id":id,"state":memory.state})));
                }
                if !invalidate {
                    typed_write::ensure_unowned(tx, &id, &now)?;
                }
                let scope = set_state(tx, &id, &now, after, reason.as_deref(), invalidated_at)?;
                if !invalidate {
                    queue(tx, &id, &now)?;
                }
                outbox.append(
                    tx,
                    &now,
                    event,
                    Some(scope),
                    vec![id.clone()],
                    json!({"state":after}),
                )?;
                memories.push(get_required(tx, &id, &now, &policy)?);
            }
            Ok(MemoriesResult { memories })
        })
        .await
}

fn set_state(
    tx: &rusqlite::Transaction<'_>,
    id: &str,
    now: &str,
    state: &str,
    reason: Option<&str>,
    invalidated_at: Option<&str>,
) -> Result<i64> {
    let scope_id = tx.query_row("UPDATE memories SET status=?2,status_reason=?3,invalidated_at=?4,updated_at=?5 WHERE public_id=?1 RETURNING scope_id",
        params![id, state, reason, invalidated_at, now], |row| row.get::<_, i64>(0))?;
    tx.execute(
        "UPDATE scopes SET updated_at=?2 WHERE id=?1",
        params![scope_id, now],
    )?;
    Ok(scope_id)
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct LinkRequest {
    /// Start of the directed relation: a memory ID, or an entity as `type:key`, alias or ID.
    pub from: String,
    /// End of the directed relation: a memory ID, or an entity as `type:key`, alias or ID.
    pub to: String,
    /// Lowercase snake_case relation in effect for the relation's scope (`memi catalog`).
    pub relation: String,
    /// Role, one of the relation's declared roles.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    /// Start of validity: an RFC 3339 time or a `YYYY-MM-DD` date (add only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<String>,
    /// End of validity: an RFC 3339 time or a `YYYY-MM-DD` date (add only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<String>,
    /// ID of a memory that is evidence for the relation (add only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence: Option<String>,
    /// Scope of a relation between two entities; defaults like any write. Ignored when an end
    /// is a memory: the relation then lives in that memory's scope.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct LinkAddRequest {
    #[serde(flatten)]
    pub link: LinkRequest,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct LinkRemoveRequest {
    #[serde(flatten)]
    pub link: LinkRequest,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct LinkResult {
    pub changed: bool,
}

impl Operation for LinkAddRequest {
    type Output = LinkResult;
    const META: Metadata = write_meta("link.add", &["link", "add"], "memory_link", true);
}

impl Operation for LinkRemoveRequest {
    type Output = LinkResult;
    const META: Metadata = write_meta("link.remove", &["link", "remove"], "memory_link", true);
}

pub(crate) fn validate_relation(relation: &str) -> Result<()> {
    if relation.len() > 64
        || relation.split('_').any(|part| {
            part.is_empty()
                || !part
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        })
        || !relation
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_lowercase)
    {
        return Err(Error::usage(
            "relation must be a lowercase snake_case token of at most 64 characters",
        ));
    }
    Ok(())
}

pub(crate) async fn change_link(
    server: &Server,
    request: LinkRequest,
    add: bool,
) -> Result<LinkResult> {
    super::relation::change(server, request, add).await
}
