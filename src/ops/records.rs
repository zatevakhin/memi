use chrono::{DateTime, Utc};
use rusqlite::params;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use std::collections::HashMap;

use super::{Metadata, Operation, Toolset, typed_write};
use crate::{
    error::{Error, Result},
    model::{self, Embedding, Fields, Kind, Memory},
    server::Server,
    store::{entities, records},
};

/// One memory to write: plain text, or a typed record with fields and evidence.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct WriteItem {
    /// Full text to store and index. Optional for a typed record that has field data.
    pub text: Option<String>,
    /// Reuse this key within the scope to retry without creating another memory.
    pub idempotency_key: Option<String>,
    /// Store a new record even if the scope already has identical text (untyped only).
    #[serde(default)]
    pub allow_duplicate: bool,
    /// A memory type active in the scope; it supplies the kind, behavior and field rules.
    #[serde(rename = "type")]
    pub type_name: Option<String>,
    /// Typed field values by declared name.
    #[serde(rename = "fields")]
    pub typed_fields: Option<serde_json::Map<String, Value>>,
    /// Live same-scope memory IDs (or `$label` of an earlier item in `writes`) cited as evidence.
    #[serde(default)]
    pub evidence: Vec<String>,
    /// `local` (default) or `external`; external needs `authority_locator`.
    pub authority: Option<String>,
    /// The locator, among `references`, that holds the external authority.
    pub authority_locator: Option<String>,
    /// In `writes`: a local label that later items can cite as `$label` in `evidence`.
    #[serde(rename = "as")]
    pub label: Option<String>,
    /// Refused inside `writes`: a batch holds creations only, never another batch or a target.
    /// Kept as sent, not dropped, so a client that forwards a parsed request still gets the
    /// refusal from the server.
    #[serde(
        default,
        rename = "writes",
        skip_serializing_if = "Option::is_none",
        deserialize_with = "super::read::present"
    )]
    #[schemars(skip)]
    pub nested_writes: Option<Value>,
    #[serde(
        default,
        rename = "id",
        skip_serializing_if = "Option::is_none",
        deserialize_with = "super::read::present"
    )]
    #[schemars(skip)]
    pub target_id: Option<Value>,
    #[serde(
        default,
        rename = "supersede",
        skip_serializing_if = "Option::is_none",
        deserialize_with = "super::read::present"
    )]
    #[schemars(skip)]
    pub target_supersede: Option<Value>,
    #[serde(
        default,
        rename = "operation",
        skip_serializing_if = "Option::is_none",
        deserialize_with = "super::read::present"
    )]
    #[schemars(skip)]
    pub target_operation: Option<Box<Value>>,
    #[serde(flatten)]
    pub fields: Fields,
}

/// One write: no target creates, `id` patches and `supersede` replaces. `writes` commits
/// several creations in one literal scope, all or none.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct WriteRequest {
    /// Destination scope of a creation (default: the session scope) or of a replacement
    /// (default: the replaced memory's scope).
    pub scope: Option<String>,
    /// Several creations committed together in one literal scope: all or none.
    pub writes: Option<Vec<WriteItem>>,
    /// Patch this memory in place: only supplied properties change and the scope never does.
    pub id: Option<String>,
    /// Replace this live memory with a new one linked by `supersedes`.
    pub supersede: Option<String>,
    /// With `id` or `supersede`: fail with `conflict` if the current version differs.
    pub expected_version: Option<i64>,
    /// With `id` or `supersede`: allow changing a memory managed by a source.
    #[serde(default)]
    pub force: bool,
    /// With `supersede`: why the original assertion was replaced.
    pub change_reason: Option<model::ChangeReason>,
    #[serde(flatten)]
    pub item: WriteItem,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct NamedWriteRequest {
    pub scope: String,
    /// Run this saved operation instead of writing a record directly. Requires one literal scope.
    pub operation: String,
    /// Typed arguments for the selected operation, as listed by memory_catalog.
    #[serde(
        default,
        deserialize_with = "NamedWriteRequest::deserialize_parameters"
    )]
    pub parameters: serde_json::Map<String, Value>,
    /// Preview the named transaction without committing.
    #[serde(default)]
    pub dry_run: bool,
    /// Read level for the program; does not change write authority.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub privacy: Option<crate::retrieval::Privacy>,
    /// Maximum JSON bytes in a Lua answer, from 1 to 1048576.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_answer_bytes: Option<u32>,
}

impl NamedWriteRequest {
    fn deserialize_parameters<'de, D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<serde_json::Map<String, Value>, D::Error> {
        match crate::package_file::JsonValue::<false>::deserialize(deserializer)?.0 {
            Value::Object(parameters) => Ok(parameters),
            _ => Err(serde::de::Error::custom("parameters must be an object")),
        }
    }

    pub(crate) fn parse(text: &str) -> Result<Self> {
        serde_json::from_str(text)
            .map_err(|error| Error::usage(format!("invalid named operation request: {error}")))
    }

    pub(crate) fn validate_scope(&self) -> Result<()> {
        if model::is_scope_pattern(&self.scope) {
            return Err(Error::usage("a named operation requires one literal scope"));
        }
        model::validate_scope(&self.scope)
    }
}

impl Operation for NamedWriteRequest {
    type Output = super::lua::NamedWriteResult;
    const META: Metadata = WriteRequest::META;
}

impl WriteRequest {
    pub(crate) fn parse_json(text: &str) -> serde_json::Result<Self> {
        let protected = crate::mcp::protect_keys(text.as_bytes());
        let mut request: Self =
            serde_json::from_slice(protected.as_deref().unwrap_or(text.as_bytes()))?;
        if protected.is_some() {
            for item in
                std::iter::once(&mut request.item).chain(request.writes.iter_mut().flatten())
            {
                if let Some(Value::Object(map)) = &mut item.fields.metadata {
                    *map = crate::mcp::restore_keys(std::mem::take(map));
                }
                item.typed_fields = item.typed_fields.take().map(crate::mcp::restore_keys);
            }
        }
        Ok(request)
    }
}

pub(crate) fn decode_write(mut params: Value) -> Result<WriteRequest> {
    if params.get("max_answer_bytes").is_some() {
        return Err(Error::usage("max_answer_bytes requires a named operation"));
    }
    if params.get("operation").is_some() {
        return Err(Error::usage(
            "a record write cannot invoke a named operation",
        ));
    }
    // Flatten buffers JSON values through Serde's generic representation. Move
    // the already decoded data fields out and back without interpreting them again.
    fn take_fields(params: &mut Value) -> (Option<Value>, Option<serde_json::Map<String, Value>>) {
        let Some(params) = params.as_object_mut() else {
            return (None, None);
        };
        let metadata = params.remove("metadata").filter(|value| !value.is_null());
        let fields = match params.get_mut("fields") {
            Some(Value::Object(fields)) => Some(std::mem::take(fields)),
            _ => None,
        };
        (metadata, fields)
    }

    let (metadata, fields) = take_fields(&mut params);
    let batch = params
        .get_mut("writes")
        .and_then(Value::as_array_mut)
        .map(|writes| writes.iter_mut().map(take_fields).collect::<Vec<_>>());
    let mut request = WriteRequest::parse_json(&params.to_string())
        .map_err(|_| super::invalid_parameters::<WriteRequest>())?;
    request.item.fields.metadata = metadata;
    request.item.typed_fields = fields;
    if let (Some(items), Some(batch)) = (&mut request.writes, batch) {
        for (item, (metadata, fields)) in items.iter_mut().zip(batch) {
            item.fields.metadata = metadata;
            item.typed_fields = fields;
        }
    }
    Ok(request)
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct WriteResult {
    /// `created`, `updated`, `formalized`, `superseded`, `reused` or `unchanged`.
    pub result: String,
    pub created: bool,
    pub memory: Memory,
    /// With `supersede`: the replaced memory.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous: Option<Memory>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub differences: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_matches: Option<bool>,
    /// For `writes`: the ordered results; `memory` is the first item's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub items: Option<Vec<WriteResult>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<crate::typed::LengthDiagnostic>,
}

impl WriteResult {
    fn new(result: &str, created: bool, memory: Memory) -> Self {
        Self {
            result: result.into(),
            created,
            memory,
            previous: None,
            reason: None,
            differences: None,
            content_matches: None,
            items: None,
            warnings: Vec::new(),
        }
    }
}

impl Operation for WriteRequest {
    type Output = WriteResult;
    const META: Metadata = Metadata {
        method: "write",
        cli_path: &["write"],
        tool: "memory_write",
        toolset: Toolset::Agent,
        read_only: false,
        destructive: true,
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
    prepare_memory_with(text, fields, scope, kind, now, max_text_bytes, false)
}

pub(crate) fn prepare_memory_with(
    text: String,
    fields: &Fields,
    scope: String,
    kind: Kind,
    now: DateTime<Utc>,
    max_text_bytes: usize,
    typed: bool,
) -> Result<Memory> {
    if typed {
        if text.len() > max_text_bytes {
            return Err(Error::usage(format!(
                "text must be at most {max_text_bytes} bytes"
            )));
        }
    } else {
        model::validate_text(&text, max_text_bytes)?;
    }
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
        expires_at_source: (fields.ttl.is_some() || fields.expires_at.is_some())
            .then_some(model::ExpirySource::Manual),
        snapshot_summary_defaulted: None,
        invalidated_at: None,
        forgotten_at: None,
        forgotten_by: None,
        forget_wait: None,
        forget_wait_detail: None,
        type_name: None,
        fields: Default::default(),
        validation: model::Validation::untyped(),
        rendered_text: None,
        definition_revision: None,
        authority: "local".into(),
        authority_locator: None,
    })
}

/// One write: a creation, a patch by `id` or a replacement by `supersede`.
pub(crate) async fn write(server: &Server, request: WriteRequest) -> Result<WriteResult> {
    let prepared = prepare_write(&server.policy, &server.default_scope, request)?;
    let scoped = server.scoped(false, None, None);
    let instant = model::now();
    if let PreparedWrite::Unchanged(id, version) = prepared {
        return server
            .store
            .read(move |conn| unchanged_on(conn, &scoped.policy, &id, version, instant))
            .await;
    }
    server
        .store
        .write(move |tx, outbox| prepared.run(tx, outbox, &Ctx::new(&scoped, instant), || Ok(())))
        .await
}

pub(crate) enum PreparedWrite {
    Create {
        scope: String,
        writes: Option<Vec<WriteItem>>,
        single: WriteItem,
    },
    Unchanged(String, Option<i64>),
    Patch(super::changes::UpdateRequest),
    Replace(super::changes::SupersedeRequest),
}

pub(crate) fn prepare_write(
    policy: &crate::server::ScopePolicy,
    default_scope: &str,
    request: WriteRequest,
) -> Result<PreparedWrite> {
    let WriteRequest {
        scope,
        writes,
        id,
        supersede,
        expected_version,
        force,
        change_reason,
        item,
    } = request;
    if id.is_some() && supersede.is_some() {
        return Err(Error::usage(
            "`id` patches and `supersede` replaces: give one of them, not both",
        ));
    }
    let single = item.text.is_some()
        || item.type_name.is_some()
        || item.typed_fields.is_some()
        || !item.evidence.is_empty();
    if writes.is_some() && (id.is_some() || supersede.is_some() || single) {
        return Err(Error::usage(
            "`writes` cannot be combined with `id`, `supersede` or single-item fields such as `text` or `type`",
        ));
    }
    if (id.is_some() || supersede.is_some())
        && (item.idempotency_key.is_some()
            || item.allow_duplicate
            || item.label.is_some()
            || item.authority.is_some()
            || item.authority_locator.is_some())
    {
        return Err(Error::usage(
            "`idempotency_key`, `allow_duplicate`, `as` and `authority` apply only when creating",
        ));
    }
    if id.is_none() && supersede.is_none() {
        if expected_version.is_some() || force || change_reason.is_some() {
            return Err(Error::usage(
                "`expected_version`, `force` and `change_reason` need a target: `id` or `supersede`",
            ));
        }
        let scope = scope.unwrap_or_else(|| default_scope.to_owned());
        model::validate_scope(&scope)?;
        policy.check(&scope)?;
        validate_batch(writes.as_deref())?;
        return Ok(PreparedWrite::Create {
            scope,
            writes,
            single: item,
        });
    }
    if let Some(id) = id {
        if scope.is_some() {
            return Err(Error::usage(
                "a patch cannot change the scope; supersede the memory into another scope instead",
            ));
        }
        if change_reason.is_some() {
            return Err(Error::usage("`change_reason` applies to `supersede`"));
        }
        let idle = !single
            && serde_json::to_value(&item.fields)
                .ok()
                .and_then(|value| value.as_object().cloned())
                .is_some_and(|map| map.values().all(Value::is_null));
        if idle {
            return Ok(PreparedWrite::Unchanged(id, expected_version));
        }
        return Ok(PreparedWrite::Patch(super::changes::UpdateRequest {
            id,
            expected_version,
            force,
            text: item.text,
            type_name: item.type_name,
            typed_fields: item.typed_fields,
            evidence: item.evidence,
            fields: item.fields,
        }));
    }
    if let Some(scope) = &scope {
        model::validate_scope(scope)?;
        policy.check(scope)?;
    }
    Ok(PreparedWrite::Replace(super::changes::SupersedeRequest {
        id: supersede.expect("checked above"),
        expected_version,
        force,
        text: item.text,
        scope,
        change_reason,
        type_name: item.type_name,
        typed_fields: item.typed_fields,
        evidence: item.evidence,
        fields: item.fields,
    }))
}

impl PreparedWrite {
    pub(crate) fn run(
        self,
        tx: &rusqlite::Transaction<'_>,
        outbox: &mut crate::store::events::Outbox,
        ctx: &Ctx<'_>,
        mut charge: impl FnMut() -> Result<()>,
    ) -> Result<WriteResult> {
        match self {
            Self::Create {
                scope,
                writes,
                single,
            } => create_in(tx, outbox, ctx, &scope, writes, single, charge),
            Self::Unchanged(id, version) => {
                charge()?;
                unchanged_on(tx, ctx.policy, &id, version, ctx.instant)
            }
            Self::Patch(request) => {
                charge()?;
                let updated = super::changes::update_in(
                    tx,
                    outbox,
                    ctx.policy,
                    ctx.embed,
                    ctx.max_text,
                    request,
                    ctx.instant,
                )?;
                let result = if updated.promoted {
                    "formalized"
                } else {
                    "updated"
                };
                Ok(WriteResult {
                    warnings: updated.warnings,
                    ..WriteResult::new(result, false, updated.memory)
                })
            }
            Self::Replace(request) => {
                charge()?;
                let replaced = super::changes::supersede_in(tx, outbox, request, ctx)?;
                Ok(WriteResult {
                    previous: Some(replaced.previous),
                    warnings: replaced.warnings,
                    ..WriteResult::new("superseded", true, replaced.memory)
                })
            }
        }
    }
}

/// A patch that supplies nothing changes nothing: no new version, no history entry.
fn unchanged_on(
    conn: &rusqlite::Connection,
    policy: &crate::server::ScopePolicy,
    id: &str,
    expected: Option<i64>,
    instant: DateTime<Utc>,
) -> Result<WriteResult> {
    let now = model::timestamp(instant);
    let memory = super::changes::get_required(conn, id, &now, policy)?;
    if let Some(expected) = expected
        && expected != memory.version
    {
        return Err(Error::new("conflict", "memory version changed").with_details(
            json!({"expected_version": expected, "version": memory.version, "fields": memory.fields}),
        ));
    }
    Ok(WriteResult::new("unchanged", false, memory))
}

fn validate_batch(writes: Option<&[WriteItem]>) -> Result<()> {
    for (index, item) in writes.into_iter().flatten().enumerate() {
        for (key, present) in [
            ("writes", item.nested_writes.is_some()),
            ("id", item.target_id.is_some()),
            ("supersede", item.target_supersede.is_some()),
            ("operation", item.target_operation.is_some()),
        ] {
            if present {
                return Err(indexed(
                    index,
                    Error::usage(format!(
                        "`{key}` is not allowed inside `writes`: a batch holds creations only"
                    )),
                ));
            }
        }
    }
    Ok(())
}

fn create_in(
    tx: &rusqlite::Transaction<'_>,
    outbox: &mut crate::store::events::Outbox,
    ctx: &Ctx<'_>,
    scope: &str,
    writes: Option<Vec<WriteItem>>,
    single: WriteItem,
    mut charge: impl FnMut() -> Result<()>,
) -> Result<WriteResult> {
    let Some(items) = writes else {
        charge()?;
        return write_one(tx, outbox, ctx, scope, single, &HashMap::new());
    };
    if items.is_empty() {
        return Err(Error::usage("`writes` needs at least one item"));
    }
    let mut labels = HashMap::new();
    let mut results = Vec::new();
    for (index, item) in items.into_iter().enumerate() {
        charge()?;
        let label = item.label.clone();
        if let Some(label) = &label
            && (label.is_empty() || labels.contains_key(label))
        {
            return Err(indexed(
                index,
                Error::usage(format!("label `{label}` is empty or reused")),
            ));
        }
        let result = write_one(tx, outbox, ctx, scope, item, &labels)
            .map_err(|error| indexed(index, error))?;
        if let Some(label) = label {
            labels.insert(label, result.memory.id.clone());
        }
        results.push(result);
    }
    let created = results.iter().any(|r| r.created);
    let first = results[0].memory.clone();
    Ok(WriteResult {
        items: Some(results),
        ..WriteResult::new(if created { "created" } else { "reused" }, created, first)
    })
}

impl<'a> Ctx<'a> {
    pub(crate) fn new(server: &'a Server, instant: DateTime<Utc>) -> Self {
        Self {
            policy: &server.policy,
            privacy: server.default_privacy,
            embed: server.embed.as_deref(),
            max_text: server.max_text_bytes,
            instant,
        }
    }
}

fn indexed(index: usize, mut error: Error) -> Error {
    error.message = format!("writes[{index}]: {}", error.message);
    let mut details = match error.details.take() {
        Some(Value::Object(map)) => map,
        Some(other) => serde_json::Map::from_iter([("details".to_owned(), other)]),
        None => serde_json::Map::new(),
    };
    details.insert("index".into(), json!(index));
    error.with_details(Value::Object(details))
}

pub(crate) struct Ctx<'a> {
    pub(crate) policy: &'a crate::server::ScopePolicy,
    pub(crate) privacy: crate::retrieval::Privacy,
    pub(crate) embed: Option<&'a crate::embed::EmbedClient>,
    pub(crate) max_text: usize,
    pub(crate) instant: DateTime<Utc>,
}

/// Writes one item for another operation (a typed replacement in `supersede`).
pub(crate) fn write_item(
    tx: &rusqlite::Transaction<'_>,
    outbox: &mut crate::store::events::Outbox,
    ctx: &Ctx<'_>,
    scope: &str,
    item: WriteItem,
) -> Result<WriteResult> {
    write_one(tx, outbox, ctx, scope, item, &HashMap::new())
}

fn write_one(
    tx: &rusqlite::Transaction<'_>,
    outbox: &mut crate::store::events::Outbox,
    ctx: &Ctx<'_>,
    scope: &str,
    item: WriteItem,
    labels: &HashMap<String, String>,
) -> Result<WriteResult> {
    let WriteItem {
        text,
        idempotency_key,
        allow_duplicate,
        type_name,
        typed_fields,
        evidence,
        authority,
        authority_locator,
        label: _,
        nested_writes: _,
        target_id: _,
        target_supersede: _,
        target_operation: _,
        mut fields,
    } = item;
    let now = model::timestamp(ctx.instant);
    let typed = type_name
        .as_deref()
        .map(|name| typed_write::lookup(tx, scope, name))
        .transpose()?;
    if typed.is_none() && typed_fields.is_some() {
        return Err(Error::usage("`fields` need a `type`; name one with `type`"));
    }
    let kind = match (&typed, fields.kind.take()) {
        (Some(typed), Some(kind)) if kind.as_str() != typed.ty.kind => {
            return Err(Error::usage(format!(
                "kind `{}` conflicts with type `{}`, whose kind is `{}`",
                kind.as_str(),
                typed.name,
                typed.ty.kind
            ))
            .with_details(json!({"field": "kind"})));
        }
        (Some(typed), _) => Kind::new(typed.ty.kind.clone()),
        (None, Some(kind)) => kind,
        (None, None) => Kind::note(),
    };
    if kind == Kind::insight() {
        return Err(Error::usage("kind insight is reserved for consolidation"));
    }
    typed_write::check_kind(tx, scope, kind.as_str())?;
    let supplied = typed_fields.as_ref().is_some_and(|map| !map.is_empty());
    let supplied_fields = typed_fields.clone();
    let warnings = if let Some(typed) = &typed {
        crate::typed::check_lengths(&typed.ty, fields.summary.as_deref(), |name| {
            supplied_fields.as_ref()?.get(name)
        })?
    } else {
        Vec::new()
    };
    let text = text.unwrap_or_default();
    let has_text = !text.trim().is_empty();
    if typed.is_some() && !has_text && !supplied {
        return Err(Error::usage(
            "a typed capture needs authored `text` or some `fields`",
        ));
    }
    match authority.as_deref() {
        None | Some("local") if authority_locator.is_none() => {}
        Some("external") => {
            let locator = authority_locator.as_deref().unwrap_or_default();
            if !fields
                .references
                .iter()
                .flatten()
                .any(|r| r.locator == locator)
            {
                return Err(Error::usage(
                    "an external authority needs `authority_locator` naming one of the `references`",
                ));
            }
        }
        _ => {
            return Err(Error::usage(
                "authority is `local` or `external` (with `authority_locator`)",
            ));
        }
    }
    let mut prepared = prepare_memory_with(
        text,
        &fields,
        scope.to_owned(),
        kind,
        ctx.instant,
        ctx.max_text,
        typed.is_some(),
    )?;
    if authority.as_deref() == Some("external") {
        prepared.authority = "external".into();
        prepared.authority_locator = authority_locator;
    }
    // D8: entities are checked before the idempotency and duplicate lookups.
    let explicit = entities::enforce(tx, ctx.policy, scope, "entities", &prepared.entities)?;
    let mut key = None;
    if let Some(typed) = &typed {
        let merged = typed_write::merge(
            tx,
            scope,
            typed,
            &Default::default(),
            &[],
            &typed_fields.unwrap_or_default(),
            true,
        )?;
        prepared.type_name = Some(typed.name.clone());
        prepared.definition_revision = Some(typed.revision);
        let rendered = crate::typed::render(&merged.fields, &prepared.text);
        if fields.summary.is_none() {
            prepared.summary = crate::typed::generated_summary(&typed.ty, &rendered);
        }
        prepared.fields = merged.fields;
        prepared.validation = model::Validation::of(merged.issues);
        prepared.rendered_text = Some(rendered);
        super::retention::apply_type_expiry(tx, &mut prepared, Some(&typed.ty), ctx.instant, &now)?;
        if prepared.state == "live" {
            key = crate::typed::identity_key(&typed.ty, &prepared.fields);
        }
    }
    prepared.entities = match &typed {
        Some(typed) => typed_write::mentions(&explicit, &typed.ty, &prepared.fields),
        None => explicit.clone(),
    };
    if let Some(idem) = &idempotency_key
        && let Some(stored) = records::find(
            tx,
            &now,
            "WHERE s.name=?1 AND m.idempotency_key=?2",
            params![scope, idem],
        )?
    {
        let same = stored.memory.text == prepared.text
            && stored.memory.type_name == prepared.type_name
            && stored.memory.fields == prepared.fields;
        return Ok(WriteResult {
            content_matches: Some(same),
            ..WriteResult::new("reused", false, stored.memory)
        });
    }
    if typed.is_none()
        && !allow_duplicate
        && let Some(stored) = records::find(
            tx,
            &now,
            "WHERE s.name=?1 AND m.status='live' AND m.type IS NULL AND (m.expires_at IS NULL OR m.expires_at > ?2) AND m.text_hash=?3 ORDER BY m.id LIMIT 1",
            params![scope, now, model::text_hash(&prepared.text)],
        )?
        && prepared.text.trim() == stored.memory.text.trim()
    {
        let differences = fields.differences(&prepared, &stored.memory);
        return Ok(WriteResult {
            reason: Some("exact_duplicate".into()),
            differences: Some(differences),
            ..WriteResult::new("reused", false, stored.memory)
        });
    }
    let linked = typed_write::resolve_evidence(tx, scope, &evidence, labels, &now)?;
    if let (Some(typed), Some(key)) = (&typed, &key)
        && let Some(owner) = typed_write::find_owner(tx, scope, &typed.name, key, None, &now)?
    {
        if typed.ty.on_match.as_deref() != Some("patch") {
            return Err(typed_write::conflict(&owner));
        }
        // Matching patch: the last committed supplied values win.
        let request = super::changes::UpdateRequest {
            id: owner.id,
            expected_version: None,
            force: false,
            text: has_text.then(|| prepared.text.clone()),
            fields: fields.clone(),
            type_name: None,
            typed_fields: supplied_fields,
            evidence: linked.iter().map(|(id, _)| id.clone()).collect(),
        };
        let updated = super::changes::update_in(
            tx,
            outbox,
            ctx.policy,
            ctx.embed,
            ctx.max_text,
            request,
            ctx.instant,
        )?;
        return Ok(WriteResult {
            reason: Some("current_patched".into()),
            warnings: updated.warnings,
            ..WriteResult::new("updated", false, updated.memory)
        });
    }
    let scope_id = records::insert(
        tx,
        &mut prepared,
        fields.summary.is_none(),
        idempotency_key.as_deref(),
        ctx.embed,
    )?;
    let rowid: i64 = tx.query_row(
        "SELECT id FROM memories WHERE public_id=?1",
        [&prepared.id],
        |r| r.get(0),
    )?;
    if let Some(typed) = &typed {
        super::retention::reschedule(tx, rowid, typed.ty.forget.as_ref(), &now, false)?;
        typed_write::save_state(tx, rowid, key.as_deref(), &explicit)?;
        typed_write::project(tx, rowid, Some(&typed.ty), &prepared.fields, &now)?;
    }
    typed_write::link_evidence(tx, &prepared.id, scope_id, &linked, &now)?;
    outbox.append(
        tx,
        &now,
        "memory.created",
        Some(scope_id),
        vec![prepared.id.clone()],
        json!({}),
    )?;
    Ok(WriteResult {
        warnings,
        ..WriteResult::new("created", true, prepared)
    })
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
    const META: Metadata = super::changes::write_meta(
        "maintenance.consolidate",
        &["maintenance", "consolidate"],
        "memory_consolidate",
        false,
    );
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
            if stored.memory.kind != Kind::insight() {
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
        let mut memory = prepare_memory(request.insight, &fields, scope, Kind::insight(), instant, max_text_bytes)?;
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
