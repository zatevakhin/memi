//! Entity operations (design D13, D14): the Admin tool `memory_entity` with the reads
//! `entity.list|show` and the curation changes `entity.add|set|alias|unalias|remove`.

use rusqlite::{Connection, OptionalExtension, Transaction, params};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{Metadata, Operation, Toolset};
use crate::vocab::CaseRule;
use crate::{
    error::{Error, Result},
    model,
    server::{ScopePolicy, Server},
    store::{entities, events::Outbox},
};

const fn entity_meta(
    method: &'static str,
    cli_path: &'static [&'static str],
    read_only: bool,
    destructive: bool,
) -> Metadata {
    Metadata {
        method,
        cli_path,
        tool: "memory_entity",
        toolset: Toolset::Admin,
        read_only,
        destructive,
        idempotent: true,
        streaming: false,
    }
}

const MAX_NAME: usize = 200;
const MAX_DESCRIPTION: usize = 2000;

// ─── Results ─────────────────────────────────────────────────────────────────

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct EntityView {
    /// Public UUIDv7 of the entity.
    pub id: String,
    /// Canonical `type:key`.
    pub key: String,
    #[serde(rename = "type")]
    pub type_name: String,
    pub name: Option<String>,
    /// Aliases as `type:alias`.
    pub aliases: Vec<String>,
    /// Whether an admin set a name, description, metadata or alias.
    pub curated: bool,
    /// Memories that are not forgotten mentioning it, in allowed (and selected) scopes.
    pub memories: usize,
    /// Visible relations with the entity at an end.
    pub relations: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<Value>,
    /// The definition of the entity's type, on `show`.
    #[serde(
        default,
        rename = "type_definition",
        skip_serializing_if = "Option::is_none"
    )]
    pub type_definition: Option<TypeView>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<super::read::Warning>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct EntityListResult {
    pub entities: Vec<EntityView>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<super::read::Warning>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct EntityChangeResult {
    pub entity: EntityView,
    pub changed: bool,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct EntityRemoveResult {
    /// The entity's public ID.
    pub id: String,
    pub key: String,
    pub changed: bool,
    /// Whether the entity row was deleted (nothing references it any more).
    pub deleted: bool,
}

// ─── Requests ────────────────────────────────────────────────────────────────

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct EntityListRequest {
    /// Keep entities of these types.
    #[serde(default, rename = "type", skip_serializing_if = "Vec::is_empty")]
    pub types: Vec<String>,
    /// Case-insensitive substring of the key, an alias or the name.
    #[serde(default, rename = "match", skip_serializing_if = "Option::is_none")]
    pub match_text: Option<String>,
    /// Scope patterns (`*`, `prefix*`) whose memories and relations are counted; entities
    /// without any there are left out.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scopes: Vec<String>,
    /// 1 to 100, default 50.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
    /// `next_cursor` of the previous page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct EntityShowRequest {
    /// Canonical `type:key`, an alias, or the entity's ID.
    pub entity: String,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct EntityAddRequest {
    /// `type:key`; the key must pass its type's rules in some vocabulary.
    pub entity: String,
    /// Display name, at most 200 characters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Description, at most 2000 characters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// JSON object of at most 16 KiB.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<Value>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct EntitySetRequest {
    /// Canonical `type:key`, an alias, or the entity's ID.
    pub entity: String,
    /// Display name, at most 200 characters; empty clears it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Description, at most 2000 characters; empty clears it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// JSON object of at most 16 KiB; replaces the stored metadata.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<Value>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct EntityAliasRequest {
    /// Canonical `type:key`, an alias, or the entity's ID.
    pub entity: String,
    /// `type:alias` of the same type, cased by its rule; not checked against the pattern.
    pub alias: String,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct EntityUnaliasRequest {
    /// Canonical `type:key`, an alias, or the entity's ID.
    pub entity: String,
    /// The `type:alias` to remove.
    pub alias: String,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct EntityRemoveRequest {
    /// Canonical `type:key`, an alias, or the entity's ID.
    pub entity: String,
}

impl Operation for EntityListRequest {
    type Output = EntityListResult;
    const META: Metadata = entity_meta("entity.list", &["entity", "list"], true, false);
}
impl Operation for EntityShowRequest {
    type Output = EntityView;
    const META: Metadata = entity_meta("entity.show", &["entity", "show"], true, false);
}
impl Operation for EntityAddRequest {
    type Output = EntityChangeResult;
    const META: Metadata = entity_meta("entity.add", &["entity", "add"], false, false);
}
impl Operation for EntitySetRequest {
    type Output = EntityChangeResult;
    const META: Metadata = entity_meta("entity.set", &["entity", "set"], false, false);
}
impl Operation for EntityAliasRequest {
    type Output = EntityChangeResult;
    const META: Metadata = entity_meta("entity.alias", &["entity", "alias"], false, false);
}
impl Operation for EntityUnaliasRequest {
    type Output = EntityChangeResult;
    const META: Metadata = entity_meta("entity.unalias", &["entity", "unalias"], false, true);
}
impl Operation for EntityRemoveRequest {
    type Output = EntityRemoveResult;
    const META: Metadata = entity_meta("entity.remove", &["entity", "remove"], false, true);
}

// ─── Lookup ──────────────────────────────────────────────────────────────────

pub(crate) struct Row {
    pub(crate) id: i64,
    pub(crate) public_id: String,
    pub(crate) type_name: String,
    pub(crate) key: String,
    pub(crate) name: Option<String>,
    pub(crate) description: Option<String>,
    pub(crate) metadata: String,
    pub(crate) curated: bool,
}

const SELECT: &str =
    "SELECT id,public_id,type,key,name,description,metadata_json,curated FROM entities";

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Row> {
    Ok(Row {
        id: r.get(0)?,
        public_id: r.get(1)?,
        type_name: r.get(2)?,
        key: r.get(3)?,
        name: r.get(4)?,
        description: r.get(5)?,
        metadata: r.get(6)?,
        curated: r.get(7)?,
    })
}

fn not_found(value: &str) -> Error {
    Error::new("not_found", format!("entity `{value}` not found"))
}

/// Finds an entity by ID, canonical key or alias (resolved with every type of the store).
pub(crate) fn lookup(conn: &Connection, value: &str) -> Result<Option<Row>> {
    let value = value.trim();
    if uuid::Uuid::parse_str(value).is_ok() {
        return Ok(conn
            .query_row(&format!("{SELECT} WHERE public_id=?1"), [value], row)
            .optional()?);
    }
    let mut resolver = entities::Resolver::load(conn)?;
    let mut candidates = Vec::new();
    if let Ok(canonical) = resolver.resolve_any(value)? {
        candidates.push(canonical);
    }
    // A type no vocabulary defines any more, or a key its pattern no longer accepts: try the
    // string as written, with the type lowercased, and lowercased.
    if let Some((ty, key)) = value.split_once(':') {
        let ty = ty.trim().to_lowercase();
        candidates.push(format!("{ty}:{key}"));
        candidates.push(format!("{ty}:{}", key.to_lowercase()));
    }
    for candidate in candidates {
        let (ty, key) = candidate.split_once(':').unwrap_or(("", &candidate));
        if let Some(found) = conn
            .query_row(
                &format!("{SELECT} WHERE type=?1 AND key=?2"),
                params![ty, key],
                row,
            )
            .optional()?
        {
            return Ok(Some(found));
        }
        if let Some(found) = conn
            .query_row(
                &format!(
                    "{SELECT} WHERE id=(SELECT entity_id FROM entity_aliases WHERE type=?1 AND alias=?2)"
                ),
                params![ty, key],
                row,
            )
            .optional()?
        {
            return Ok(Some(found));
        }
    }
    Ok(None)
}

fn aliases_of(conn: &Connection, id: i64) -> Result<Vec<String>> {
    let mut statement = conn.prepare_cached(
        "SELECT type,alias FROM entity_aliases WHERE entity_id=?1 ORDER BY alias",
    )?;
    Ok(statement
        .query_map([id], |r| {
            Ok(format!(
                "{}:{}",
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?
            ))
        })?
        .collect::<rusqlite::Result<_>>()?)
}

pub(crate) fn view(
    conn: &Connection,
    row: &Row,
    policy: &ScopePolicy,
    scopes: &[String],
    detail: bool,
) -> Result<EntityView> {
    let counts = entities::counts(conn, row.id, &row.public_id, policy, scopes)?;
    let mut view = EntityView {
        id: row.public_id.clone(),
        key: format!("{}:{}", row.type_name, row.key),
        type_name: row.type_name.clone(),
        name: row.name.clone(),
        aliases: aliases_of(conn, row.id)?,
        curated: row.curated,
        memories: counts.memories,
        relations: counts.relations,
        description: None,
        metadata: None,
        type_definition: None,
        warnings: Vec::new(),
    };
    if detail {
        view.description = row.description.clone();
        view.metadata = Some(serde_json::from_str(&row.metadata).unwrap_or_else(|_| json!({})));
        let catalog = crate::vocab::Catalog::load(conn)?;
        view.type_definition = catalog.vocabularies.iter().find_map(|v| {
            v.definition
                .entities
                .iter()
                .find(|t| t.name == row.type_name)
                .map(|t| TypeView {
                    name: t.name.clone(),
                    package: Some(v.definition.name.clone()),
                    pattern: t.pattern.clone(),
                    case: t.case,
                    description: t.description.clone(),
                    examples: t.examples.clone(),
                })
        });
    }
    Ok(view)
}

// ─── Reads ───────────────────────────────────────────────────────────────────

pub(crate) async fn list(server: &Server, request: EntityListRequest) -> Result<EntityListResult> {
    let limit = request.limit.unwrap_or(50) as usize;
    if !(1..=100).contains(&limit) {
        return Err(Error::usage("limit must be from 1 to 100"));
    }
    use crate::retrieval::ScopeSelection;
    let selection = if request.scopes.is_empty() {
        ScopeSelection::broad(server)
    } else {
        ScopeSelection::new(server, &request.scopes, None, false)?
    };
    let policy = server.policy.clone();
    let privacy = server.default_privacy;
    server
        .store
        .read(move |conn| {
            let tx = conn.unchecked_transaction()?;
            let conn = &tx;
            let eligible = selection.eligible(conn)?;
            let binding = super::query::cursor_binding(json!({
                "privacy": privacy, "scopes": eligible.names, "policy": policy.fingerprint(),
                "selectors": request.scopes, "types": request.types, "match": request.match_text,
            }));
            let after = request
                .cursor
                .as_deref()
                .map(|cursor| super::query::cursor_position(cursor, &binding))
                .transpose()?;
            let policy = policy.intersect_literals(&eligible.names);
            let rows = {
                let mut statement = conn.prepare(&format!("{SELECT} ORDER BY type||':'||key"))?;
                statement
                    .query_map([], row)?
                    .collect::<rusqlite::Result<Vec<_>>>()?
            };
            let needle = request.match_text.as_deref().map(str::to_lowercase);
            let types = request
                .types
                .iter()
                .map(|t| t.to_lowercase())
                .collect::<Vec<_>>();
            let mut entities = Vec::new();
            let mut next_cursor = None;
            for row in rows {
                let key = format!("{}:{}", row.type_name, row.key);
                if after.is_some_and(|cursor| key.as_str() <= cursor)
                    || (!types.is_empty() && !types.contains(&row.type_name))
                {
                    continue;
                }
                let view = view(conn, &row, &policy, &request.scopes, false)?;
                // D13: an entity seen only in disallowed scopes behaves as if it did not
                // exist; the counts already honour the policy.
                let used = view.memories > 0 || view.relations > 0;
                let broad =
                    request.scopes.is_empty() || request.scopes.iter().any(|scope| scope == "*");
                if !(used || (row.curated && broad)) {
                    continue;
                }
                if let Some(needle) = &needle {
                    let found = view.key.to_lowercase().contains(needle)
                        || view
                            .aliases
                            .iter()
                            .any(|a| a.to_lowercase().contains(needle))
                        || view
                            .name
                            .as_ref()
                            .is_some_and(|n| n.to_lowercase().contains(needle));
                    if !found {
                        continue;
                    }
                }
                if entities.len() == limit {
                    next_cursor = entities
                        .last()
                        .map(|e: &EntityView| format!("{binding}.{}", e.key));
                    break;
                }
                entities.push(view);
            }
            Ok(EntityListResult {
                entities,
                next_cursor,
                warnings: eligible.warning().into_iter().collect(),
            })
        })
        .await
}

pub(crate) async fn show(server: &Server, request: EntityShowRequest) -> Result<EntityView> {
    let selection = crate::retrieval::ScopeSelection::broad(server);
    let policy = server.policy.clone();
    server
        .store
        .read(move |conn| {
            let tx = conn.unchecked_transaction()?;
            let conn = &tx;
            let eligible = selection.eligible(conn)?;
            let policy = policy.intersect_literals(&eligible.names);
            let row = lookup(conn, &request.entity)?
                .filter(|row| {
                    entities::visible(conn, row.id, &row.public_id, row.curated, &policy)
                        .unwrap_or(false)
                })
                .ok_or_else(|| not_found(&request.entity))?;
            let mut found = view(conn, &row, &policy, &[], true)?;
            found.warnings.extend(eligible.warning());
            Ok(found)
        })
        .await
}

// ─── Changes ─────────────────────────────────────────────────────────────────

/// Design D10, D13: curated attributes are store-level data, changed only by an unrestricted
/// session.
fn unrestricted(server: &Server) -> Result<()> {
    if server.policy.restricted() {
        return Err(Error::new(
            "permission_denied",
            "entity changes need a session whose scope policy allows every scope",
        ));
    }
    Ok(())
}

pub(crate) fn validate_attributes(
    name: Option<&str>,
    description: Option<&str>,
    metadata: Option<&Value>,
) -> Result<()> {
    if let Some(name) = name
        && (name.chars().count() > MAX_NAME || name.chars().any(char::is_control))
    {
        return Err(Error::usage(format!(
            "name must be at most {MAX_NAME} characters without control characters"
        )));
    }
    if description.is_some_and(|d| d.chars().count() > MAX_DESCRIPTION) {
        return Err(Error::usage(format!(
            "description must be at most {MAX_DESCRIPTION} characters"
        )));
    }
    if metadata.is_some_and(|m| !m.is_object() || m.to_string().len() > 16 * 1024) {
        return Err(Error::usage(
            "metadata must be a JSON object of at most 16 KiB",
        ));
    }
    Ok(())
}

pub(crate) fn changed_event(
    tx: &Transaction<'_>,
    outbox: &mut Outbox,
    now: &str,
    public_id: &str,
    action: &str,
) -> Result<()> {
    // D16: no scope, no key, name or alias: only the entity's ID and the action.
    outbox.append(
        tx,
        now,
        "entity.changed",
        None,
        vec![public_id.to_owned()],
        json!({"action": action}),
    )
}

fn required(tx: &Transaction<'_>, value: &str) -> Result<Row> {
    lookup(tx, value)?.ok_or_else(|| not_found(value))
}

fn reread(tx: &Transaction<'_>, id: i64) -> Result<Row> {
    Ok(tx.query_row(&format!("{SELECT} WHERE id=?1"), [id], row)?)
}

/// Writes the attributes the call sets; returns whether anything changed.
fn set_attributes(
    tx: &Transaction<'_>,
    row: &Row,
    name: Option<String>,
    description: Option<String>,
    metadata: Option<Value>,
    now: &str,
) -> Result<bool> {
    let empty = |text: String| (!text.trim().is_empty()).then_some(text);
    let name = name.map_or(row.name.clone(), empty);
    let description = description.map_or(row.description.clone(), empty);
    let metadata = metadata.map_or(row.metadata.clone(), |m| m.to_string());
    if row.curated && name == row.name && description == row.description && metadata == row.metadata
    {
        return Ok(false);
    }
    tx.execute(
        "UPDATE entities SET name=?2,description=?3,metadata_json=?4,curated=1,updated_at=?5 WHERE id=?1",
        params![row.id, name, description, metadata, now],
    )?;
    Ok(true)
}

pub(crate) async fn add(server: &Server, request: EntityAddRequest) -> Result<EntityChangeResult> {
    unrestricted(server)?;
    validate_attributes(
        request.name.as_deref(),
        request.description.as_deref(),
        request.metadata.as_ref(),
    )?;
    let now = model::timestamp(model::now());
    let selection = crate::retrieval::ScopeSelection::broad(server);
    server
        .store
        .write(move |tx, outbox| {
            entities::clear_cache();
            // D13: `entity add` validates the key against its type in any vocabulary.
            let canonical = entities::Resolver::load(tx)?
                .resolve_any(&request.entity)?
                .map_err(|violation| {
                    Error::usage(format!(
                        "entity `{}` breaks `{}`",
                        request.entity, violation.rule
                    ))
                    .with_details(json!({"violations": [crate::vocab::violation_json(&violation)]}))
                })?;
            let id = entities::ensure(tx, &canonical, &now)?;
            let row = reread(tx, id)?;
            let changed = set_attributes(
                tx,
                &row,
                request.name,
                request.description,
                request.metadata,
                &now,
            )?;
            if changed {
                changed_event(tx, outbox, &now, &row.public_id, "add")?;
            }
            let row = reread(tx, id)?;
            let (visible, _) = selection.neighbours(tx)?;
            Ok(EntityChangeResult {
                entity: view(tx, &row, &visible, &[], true)?,
                changed,
            })
        })
        .await
}

pub(crate) async fn set(server: &Server, request: EntitySetRequest) -> Result<EntityChangeResult> {
    unrestricted(server)?;
    validate_attributes(
        request.name.as_deref(),
        request.description.as_deref(),
        request.metadata.as_ref(),
    )?;
    let now = model::timestamp(model::now());
    let selection = crate::retrieval::ScopeSelection::broad(server);
    server
        .store
        .write(move |tx, outbox| {
            let row = required(tx, &request.entity)?;
            let changed = set_attributes(
                tx,
                &row,
                request.name,
                request.description,
                request.metadata,
                &now,
            )?;
            if changed {
                changed_event(tx, outbox, &now, &row.public_id, "set")?;
            }
            let row = reread(tx, row.id)?;
            let (visible, _) = selection.neighbours(tx)?;
            Ok(EntityChangeResult {
                entity: view(tx, &row, &visible, &[], true)?,
                changed,
            })
        })
        .await
}

/// Splits `type:alias` of the entity's type and applies the type's case rule.
fn alias_key(tx: &Transaction<'_>, row: &Row, alias: &str) -> Result<String> {
    let (ty, key) = alias
        .split_once(':')
        .ok_or_else(|| Error::usage(format!("alias `{alias}` must be written as `type:alias`")))?;
    if ty.trim().to_lowercase() != row.type_name {
        return Err(Error::usage(format!(
            "alias `{alias}` must have the entity's type `{}`",
            row.type_name
        )));
    }
    if key.is_empty()
        || key.trim() != key
        || key.chars().any(char::is_control)
        || row.type_name.chars().count() + 1 + key.chars().count() > 128
    {
        return Err(Error::usage(format!(
            "alias `{alias}` needs a non-empty key without control characters or surrounding whitespace, at most 128 characters in all"
        )));
    }
    let mut resolver = entities::Resolver::load(tx)?;
    let rules = resolver.store_types()?;
    Ok(match rules.types.get(&row.type_name) {
        Some(rule) => rule.def.case.apply(key),
        None => key.to_owned(),
    })
}

pub(crate) async fn alias(
    server: &Server,
    request: EntityAliasRequest,
    add: bool,
) -> Result<EntityChangeResult> {
    unrestricted(server)?;
    let now = model::timestamp(model::now());
    let selection = crate::retrieval::ScopeSelection::broad(server);
    server
        .store
        .write(move |tx, outbox| {
            entities::clear_cache();
            let row = required(tx, &request.entity)?;
            let key = alias_key(tx, &row, &request.alias)?;
            let shown = format!("{}:{key}", row.type_name);
            let changed = if add {
                let owner: Option<i64> = tx
                    .query_row(
                        "SELECT entity_id FROM entity_aliases WHERE type=?1 AND alias=?2",
                        params![row.type_name, key],
                        |r| r.get(0),
                    )
                    .optional()?;
                match owner {
                    Some(owner) if owner == row.id => false,
                    Some(_) => {
                        return Err(Error::usage(format!(
                            "alias `{shown}` is already an alias of another entity"
                        ))
                        .with_details(json!({"alias": shown})));
                    }
                    None => {
                        if entities::find(tx, &row.type_name, &key)?.is_some() {
                            return Err(Error::usage(format!(
                                "alias `{shown}` is the key of an existing entity"
                            ))
                            .with_details(json!({"alias": shown})));
                        }
                        tx.execute(
                            "INSERT INTO entity_aliases (entity_id,type,alias) VALUES (?1,?2,?3)",
                            params![row.id, row.type_name, key],
                        )?;
                        tx.execute(
                            "UPDATE entities SET curated=1,updated_at=?2 WHERE id=?1",
                            params![row.id, now],
                        )?;
                        true
                    }
                }
            } else {
                tx.execute(
                    "DELETE FROM entity_aliases WHERE entity_id=?1 AND type=?2 AND alias=?3",
                    params![row.id, row.type_name, key],
                )? > 0
            };
            if changed {
                // D13: re-resolve the stored strings; memories are not rewritten.
                entities::aliases_changed(tx)?;
                entities::reindex(tx)?;
                changed_event(
                    tx,
                    outbox,
                    &now,
                    &row.public_id,
                    if add { "alias" } else { "unalias" },
                )?;
            }
            let row = reread(tx, row.id)?;
            let (visible, _) = selection.neighbours(tx)?;
            Ok(EntityChangeResult {
                entity: view(tx, &row, &visible, &[], true)?,
                changed,
            })
        })
        .await
}

pub(crate) async fn remove(
    server: &Server,
    request: EntityRemoveRequest,
) -> Result<EntityRemoveResult> {
    unrestricted(server)?;
    let now = model::timestamp(model::now());
    server
        .store
        .write(move |tx, outbox| {
            entities::clear_cache();
            let row = required(tx, &request.entity)?;
            let key = format!("{}:{}", row.type_name, row.key);
            if !row.curated {
                return Ok(EntityRemoveResult {
                    id: row.public_id,
                    key,
                    changed: false,
                    deleted: false,
                });
            }
            let had_aliases =
                tx.execute("DELETE FROM entity_aliases WHERE entity_id=?1", [row.id])? > 0;
            tx.execute(
                "UPDATE entities SET name=NULL,description=NULL,metadata_json='{}',curated=0,updated_at=?2 WHERE id=?1",
                params![row.id, now],
            )?;
            if had_aliases {
                entities::aliases_changed(tx)?;
                entities::reindex(tx)?;
            }
            // The re-resolution above may already have pruned the entity, so ask the table.
            entities::prune(tx, &[row.id])?;
            let deleted = tx
                .query_row("SELECT 1 FROM entities WHERE id=?1", [row.id], |_| Ok(()))
                .optional()?
                .is_none();
            changed_event(tx, outbox, &now, &row.public_id, "remove")?;
            Ok(EntityRemoveResult {
                id: row.public_id,
                key,
                changed: true,
                deleted,
            })
        })
        .await
}

/// An entity type's definition as `entity show` reports it.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct TypeView {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern: Option<String>,
    pub case: CaseRule,
    pub description: String,
    pub examples: Vec<String>,
}
