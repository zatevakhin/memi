use chrono::{DateTime, Utc};
use rusqlite::params;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{Metadata, Operation, Toolset};
use crate::{
    error::{Error, Result},
    model::{self, Embedding, Fields, Kind, Memory},
    server::Server,
    store::{entities, records},
};

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct RememberRequest {
    /// Full text to store and index.
    pub text: String,
    /// Destination scope; defaults to the session scope.
    pub scope: Option<String>,
    /// Reuse this key within the scope to retry without creating another memory.
    pub idempotency_key: Option<String>,
    /// Store a new record even if the scope already has identical text.
    #[serde(default)]
    pub allow_duplicate: bool,
    #[serde(flatten)]
    pub fields: Fields,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct RememberResult {
    pub created: bool,
    pub memory: Memory,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub differences: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content_matches: Option<bool>,
}

impl Operation for RememberRequest {
    type Output = RememberResult;
    const META: Metadata = Metadata {
        method: "remember",
        cli_path: &["remember"],
        tool: "memory_remember",
        toolset: Toolset::Agent,
        read_only: false,
        destructive: false,
        idempotent: false,
        streaming: false,
    };
}

pub(crate) fn prepare_memory(
    text: String,
    fields: &Fields,
    scope: String,
    kind: Kind,
    now: DateTime<Utc>,
    max_text_bytes: usize,
) -> Result<Memory> {
    model::validate_text(&text, max_text_bytes)?;
    model::validate_scope(&scope)?;
    fields.validate()?;
    let expires_at = fields.expiry(now)?;
    let now = model::timestamp(now);
    let summary = fields
        .summary
        .clone()
        .unwrap_or_else(|| model::default_summary(&text));
    let state = model::effective_state("live", expires_at.as_deref(), &now);
    Ok(Memory {
        id: uuid::Uuid::now_v7().to_string(),
        scope,
        kind,
        summary,
        text,
        source: fields.source.clone().unwrap_or_else(|| "cli".into()),
        attribution: fields.attribution.clone(),
        change_reason: None,
        references: fields.references.clone().unwrap_or_default(),
        entities: fields.entities.clone().unwrap_or_default(),
        topics: fields.topics.clone().unwrap_or_default(),
        connections: fields.connections.clone().unwrap_or_default(),
        importance: fields
            .importance
            .as_ref()
            .map(model::Importance::score)
            .transpose()?
            .unwrap_or(0.5),
        pinned: fields.pinned.unwrap_or_default(),
        state,
        status_reason: None,
        version: 1,
        metadata: fields.metadata.clone().unwrap_or_else(|| json!({})),
        managed: None,
        embedding: Embedding {
            state: "disabled".into(),
            ..Default::default()
        },
        usage: Default::default(),
        created_at: now.clone(),
        updated_at: now,
        consolidated_at: None,
        expires_at,
        invalidated_at: None,
        forgotten_at: None,
    })
}

pub(crate) async fn remember(server: &Server, request: RememberRequest) -> Result<RememberResult> {
    let scope = request
        .scope
        .unwrap_or_else(|| server.default_scope.clone());
    model::validate_scope(&scope)?;
    server.policy.check(&scope)?;
    let kind = request.fields.kind.unwrap_or(Kind::Note);
    if kind == Kind::Insight {
        return Err(Error::usage("kind insight is reserved for consolidation"));
    }
    let embed = server.embed.clone();
    let policy = server.policy.clone();
    let mut prepared = prepare_memory(
        request.text,
        &request.fields,
        scope,
        kind,
        model::now(),
        server.max_text_bytes,
    )?;
    server.store.write(move |tx, outbox| {
        let now = prepared.created_at.clone();
        // D8: entities are checked before the idempotency and duplicate lookups.
        prepared.entities = entities::enforce(tx, &policy, &prepared.scope, "entities", &prepared.entities)?;
        if let Some(key) = &request.idempotency_key
            && let Some(stored) = records::find(tx, &now, "WHERE s.name=?1 AND m.idempotency_key=?2", params![prepared.scope, key])?
        {
            return Ok(RememberResult { created: false, content_matches: Some(stored.memory.text == prepared.text), memory: stored.memory, reason: None, differences: None });
        }
        if !request.allow_duplicate
            && let Some(stored) = records::find(tx, &now,
                "WHERE s.name=?1 AND m.status='live' AND (m.expires_at IS NULL OR m.expires_at > ?2) AND m.text_hash=?3 ORDER BY m.id LIMIT 1",
                params![prepared.scope, now, model::text_hash(&prepared.text)])?
            && prepared.text.trim() == stored.memory.text.trim()
        {
            let differences = request.fields.differences(&prepared, &stored.memory);
            return Ok(RememberResult { created: false, memory: stored.memory, reason: Some("exact_duplicate".into()), differences: Some(differences), content_matches: None });
        }
        let scope_id = records::insert(tx, &mut prepared, request.fields.summary.is_none(), request.idempotency_key.as_deref(), embed.as_deref())?;
        outbox.append(tx, &now, "memory.created", Some(scope_id), vec![prepared.id.clone()], json!({}))?;
        Ok(RememberResult { created: true, memory: prepared, reason: None, differences: None, content_matches: None })
    }).await
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct ConsolidateRequest {
    /// IDs of live source memories from one scope.
    pub source_ids: Vec<String>,
    /// Destination scope; defaults to the sources' scope.
    pub scope: Option<String>,
    /// Reuse this key within the scope to retry without creating another insight.
    pub idempotency_key: Option<String>,
    /// Short display summary of the insight.
    pub summary: String,
    /// Full text of the synthesized insight.
    pub insight: String,
    #[serde(flatten)]
    pub attribution: model::Attribution,
    /// Ordered attachments to external resources.
    pub references: Option<Vec<model::Reference>>,
    /// Topic labels for filtering; up to 32 entries.
    #[serde(default)]
    pub topics: Vec<String>,
    /// Named entities for filtering; up to 32 entries.
    #[serde(default)]
    pub entities: Vec<String>,
    /// Free-form notes about related facts.
    #[serde(default)]
    pub connections: Vec<String>,
    /// Score from 0 to 1, or trivial, low, normal, high, or critical.
    pub importance: Option<model::Importance>,
    /// Prioritize the insight in context briefings.
    #[serde(default)]
    pub pinned: bool,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct ConsolidateResult {
    pub created: bool,
    pub memory: Memory,
}

impl Operation for ConsolidateRequest {
    type Output = ConsolidateResult;
    const META: Metadata =
        super::changes::write_meta("consolidate", &["consolidate"], "memory_consolidate", false);
}

pub(crate) async fn consolidate(
    server: &Server,
    request: ConsolidateRequest,
) -> Result<ConsolidateResult> {
    super::read::validate_ids(&request.source_ids)?;
    request.attribution.validate()?;
    if let Some(references) = &request.references {
        model::validate_references(references)?;
    }
    if let Some(scope) = &request.scope {
        model::validate_scope(scope)?;
        server.policy.check(scope)?;
    }
    let policy = server.policy.clone();
    let instant = model::now();
    let now = model::timestamp(instant);
    let default_scope = server.default_scope.clone();
    let max_text_bytes = server.max_text_bytes;
    let embed = server.embed.clone();
    server.store.write(move |tx, outbox| {
        let mut sources = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for id in request.source_ids.into_iter().filter(|id| seen.insert(id.clone())) {
            let memory = records::by_id(tx, &id, &now)?.map(|s| s.memory);
            if let Some(memory) = &memory { policy.check(&memory.scope)?; }
            sources.push((id, memory));
        }
        let scope = request.scope.or_else(|| sources.iter().find_map(|(_, m)| m.as_ref().map(|m| m.scope.clone()))).unwrap_or(default_scope);
        policy.check(&scope)?;
        let insight_entities = entities::enforce(tx, &policy, &scope, "entities", &request.entities)?;
        if let Some(key) = &request.idempotency_key
            && let Some(stored) = records::find(tx, &now, "WHERE s.name=?1 AND m.idempotency_key=?2", params![scope, key])?
        {
            if stored.memory.kind != Kind::Insight {
                return Err(Error::new("conflict", "idempotency key already belongs to a non-insight memory"));
            }
            return Ok(ConsolidateResult { created: false, memory: stored.memory });
        }
        let invalid = sources.iter().filter_map(|(id, memory)| {
            let code = match memory {
                None => "not_found",
                Some(m) if m.scope != scope => "scope_mismatch",
                Some(m) if m.state != "live" => "invalid_state",
                Some(_) => return None,
            };
            Some(json!({"id": id, "code": code}))
        }).collect::<Vec<_>>();
        if !invalid.is_empty() {
            return Err(Error::usage("consolidation has invalid sources").with_details(json!({"sources": invalid})));
        }
        let fields = Fields {
            summary: Some(request.summary), topics: Some(request.topics), entities: Some(insight_entities),
            connections: Some(request.connections), importance: request.importance, pinned: Some(request.pinned),
            attribution: request.attribution, references: request.references,
            ..Default::default()
        };
        let mut memory = prepare_memory(request.insight, &fields, scope, Kind::Insight, instant, max_text_bytes)?;
        let scope_id = records::insert(tx, &mut memory, false, request.idempotency_key.as_deref(), embed.as_deref())?;
        let mut ids = Vec::with_capacity(sources.len());
        for (id, source) in sources {
            let version = source.expect("validated live source").version;
            tx.execute("INSERT INTO relations(from_kind,from_id,to_kind,to_id,relation,scope_id,created_at,source_version)
                VALUES ('memory',?1,'memory',?2,'derived_from',?3,?4,?5)", params![memory.id, id, scope_id, now, version])?;
            tx.execute("UPDATE memories SET consolidated_at=?1 WHERE public_id=?2 AND consolidated_at IS NULL", params![now, id])?;
            ids.push(id);
        }
        outbox.append(tx, &now, "insight.created", Some(scope_id), vec![memory.id.clone()], json!({"derived_from": ids}))?;
        Ok(ConsolidateResult { created: true, memory })
    }).await
}
