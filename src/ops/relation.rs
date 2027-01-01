//! Typed relations (design D2, D3, D12, D15, D16): `link add|remove` with memory and entity
//! ends, roles, validity and evidence, and the relation reads used by `get` and `graph`.

use chrono::{DateTime, NaiveDate, Utc};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::changes::{LinkRequest, LinkResult, validate_relation};
use crate::{
    error::{Error, Result},
    model,
    server::{ScopePolicy, Server},
    store::{entities, records},
    vocab::{MEMORY, Violation},
};

/// One resolved end of a relation.
#[derive(Debug, Clone)]
pub(crate) enum End {
    Memory {
        id: String,
        scope: String,
    },
    /// An entity; `row` is set when it exists.
    Entity {
        id: Option<String>,
        row: Option<i64>,
        canonical: String,
    },
    /// An entity string still to resolve in the relation's scope.
    Pending(String),
}

impl End {
    fn kind(&self) -> &'static str {
        match self {
            Self::Memory { .. } => "memory",
            _ => "entity",
        }
    }

    /// `memory` or the entity's type, as relation ends are declared (design D6).
    fn end_type(&self) -> &str {
        match self {
            Self::Memory { .. } => MEMORY,
            Self::Entity { canonical, .. } => canonical.split_once(':').map_or("", |(ty, _)| ty),
            Self::Pending(_) => "",
        }
    }

    fn scope(&self) -> Option<&str> {
        match self {
            Self::Memory { scope, .. } => Some(scope),
            _ => None,
        }
    }

    fn public_id(&self) -> &str {
        match self {
            Self::Memory { id, .. } => id,
            Self::Entity { id: Some(id), .. } => id,
            _ => "",
        }
    }
}

fn memory_not_found() -> Error {
    Error::new("not_found", "memory not found")
}

/// Classifies an end: a UUID is a memory, else a visible entity's ID; anything else is an
/// entity string, resolved once the relation's scope is known.
fn classify(conn: &Connection, value: &str, now: &str, policy: &ScopePolicy) -> Result<End> {
    let value = value.trim();
    if uuid::Uuid::parse_str(value).is_ok() {
        if let Some(stored) = records::by_id(conn, value, now)? {
            policy.check(&stored.memory.scope)?;
            return Ok(End::Memory {
                id: stored.memory.id,
                scope: stored.memory.scope,
            });
        }
        let entity = conn
            .query_row(
                "SELECT id,type,key,curated FROM entities WHERE public_id=?1",
                [value],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, bool>(3)?,
                    ))
                },
            )
            .optional()?;
        if let Some((row, ty, key, curated)) = entity
            && entities::visible(conn, row, value, curated, policy)?
        {
            return Ok(End::Entity {
                id: Some(value.to_owned()),
                row: Some(row),
                canonical: format!("{ty}:{key}"),
            });
        }
        return Err(memory_not_found());
    }
    if value.is_empty() {
        return Err(Error::usage(
            "a relation end must be a memory ID or an entity",
        ));
    }
    Ok(End::Pending(value.to_owned()))
}

/// Parses an RFC 3339 time or a `YYYY-MM-DD` date (design D12), as an instant for comparison.
pub(crate) fn validity(value: &str, field: &str) -> Result<DateTime<Utc>> {
    if let Ok(time) = DateTime::parse_from_rfc3339(value) {
        return Ok(time.with_timezone(&Utc));
    }
    if value.len() == 10
        && let Ok(date) = NaiveDate::parse_from_str(value, "%Y-%m-%d")
    {
        return Ok(date.and_hms_opt(0, 0, 0).expect("midnight").and_utc());
    }
    Err(Error::usage(format!(
        "{field} must be an RFC 3339 time or a YYYY-MM-DD date"
    )))
}

fn relation_error(scope: &str, relation: &str, request: &Ends<'_>, violation: &Violation) -> Error {
    let mut message = format!("relation `{relation}` breaks `{}`", violation.rule);
    if let Some(vocabulary) = &violation.package {
        message.push_str(&format!(" (vocabulary `{vocabulary}`)"));
    }
    message.push_str(&format!(
        "; see `memi catalog --scope {scope}` for the relations in effect"
    ));
    let mut item = crate::vocab::violation_json(violation);
    item["field"] = json!("relation");
    item["value"] = json!(relation);
    item["from"] = json!(request.from);
    item["to"] = json!(request.to);
    if !request.role.is_empty() {
        item["role"] = json!(request.role);
    }
    Error::usage(message)
        .with_details(json!({"violations": [item]}))
        .with_recovery(json!({"package": format!("memi catalog --scope {scope}")}))
}

/// The end kinds of a relation write, for the violation details.
struct Ends<'a> {
    from: &'a str,
    to: &'a str,
    role: &'a str,
}

/// The stored values of one relation.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Values {
    since: Option<String>,
    until: Option<String>,
    evidence: Option<String>,
}

fn scope_id(tx: &Transaction<'_>, scope: &str, now: &str) -> Result<i64> {
    // D3: a relation between two entities may create its scope row lazily, like a first write.
    Ok(tx.query_row(
        "INSERT INTO scopes (name,created_at,updated_at) VALUES (?1,?2,?2)
        ON CONFLICT(name) DO UPDATE SET updated_at=excluded.updated_at RETURNING id",
        params![scope, now],
        |row| row.get(0),
    )?)
}

/// Finds a stored entity for removal: needs no vocabulary (design D12).
fn find_for_removal(
    tx: &Transaction<'_>,
    scope: &str,
    value: &str,
) -> Result<Option<(i64, String)>> {
    let resolved = entities::with_resolver(tx, |resolver| resolver.resolve(scope, value))?;
    let mut candidates = Vec::new();
    if let Ok(canonical) = resolved {
        candidates.push(canonical);
    }
    if let Some(found) = super::entity::lookup(tx, value)? {
        return Ok(Some((found.id, found.public_id)));
    }
    for candidate in candidates {
        let (ty, key) = candidate.split_once(':').unwrap_or(("", &candidate));
        if let Some(row) = entities::find(tx, ty, key)? {
            let public: String =
                tx.query_row("SELECT public_id FROM entities WHERE id=?1", [row], |r| {
                    r.get(0)
                })?;
            return Ok(Some((row, public)));
        }
    }
    Ok(None)
}

pub(crate) async fn change(server: &Server, request: LinkRequest, add: bool) -> Result<LinkResult> {
    let role = validate_change(&request, add)?;
    let scoped = server.scoped(false, None, None);
    server
        .store
        .write(move |tx, outbox| change_in(tx, outbox, &scoped, request, &role, add))
        .await
}

pub(crate) fn validate_change(request: &LinkRequest, add: bool) -> Result<String> {
    // D12: supersede, consolidate and import write these; `mentions` and `near_duplicate`
    // are derived edges no vocabulary defines, so the rule check refuses them.
    if matches!(request.relation.as_str(), "derived_from" | "supersedes") {
        return Err(Error::usage("relation is reserved"));
    }
    validate_relation(&request.relation)?;
    let role = request.role.clone().unwrap_or_default();
    if !role.is_empty() {
        validate_relation(&role).map_err(|_| {
            Error::usage("role must be a lowercase snake_case token of at most 64 characters")
        })?;
    }
    if !add && (request.since.is_some() || request.until.is_some() || request.evidence.is_some()) {
        return Err(Error::usage(
            "since, until and evidence apply to link add only",
        ));
    }
    let since = request
        .since
        .as_deref()
        .map(|v| validity(v, "since"))
        .transpose()?;
    let until = request
        .until
        .as_deref()
        .map(|v| validity(v, "until"))
        .transpose()?;
    if let (Some(since), Some(until)) = (since, until)
        && since > until
    {
        return Err(Error::usage("since must not be after until"));
    }
    if let Some(scope) = &request.scope {
        model::validate_scope(scope)?;
    }
    Ok(role)
}

pub(crate) fn change_in(
    tx: &Transaction<'_>,
    outbox: &mut crate::store::events::Outbox,
    server: &Server,
    request: LinkRequest,
    role: &str,
    add: bool,
) -> Result<LinkResult> {
    let now = model::timestamp(model::now());
    let policy = &server.policy;
    let mut from = classify(tx, &request.from, &now, policy)?;
    let mut to = classify(tx, &request.to, &now, policy)?;
    // D3: the scope of the from memory, else of the to memory, else the request's.
    let scope = from
        .scope()
        .or(to.scope())
        .map(str::to_owned)
        .or(request.scope.clone())
        .unwrap_or_else(|| server.default_scope.clone());
    policy.check(&scope)?;
    for (end, field) in [(&mut from, "from"), (&mut to, "to")] {
        let End::Pending(value) = end else { continue };
        let value = value.clone();
        *end = if add {
            let canonical = entities::enforce(tx, policy, &scope, field, &[value])?
                .pop()
                .expect("one value");
            let (ty, key) = canonical.split_once(':').unwrap_or(("", &canonical));
            let row = entities::find(tx, ty, key)?;
            let id = match row {
                Some(row) => Some(tx.query_row(
                    "SELECT public_id FROM entities WHERE id=?1",
                    [row],
                    |r| r.get(0),
                )?),
                None => None,
            };
            End::Entity { id, row, canonical }
        } else {
            match find_for_removal(tx, &scope, &value)? {
                Some((row, id)) => End::Entity {
                    id: Some(id),
                    row: Some(row),
                    canonical: value,
                },
                None => return Ok(LinkResult { changed: false }),
            }
        };
    }
    if add {
        add_relation(tx, outbox, &now, server, &request, role, &scope, from, to)
    } else {
        remove_relation(tx, outbox, &now, &request.relation, role, &scope, from, to)
    }
}

#[allow(clippy::too_many_arguments)]
fn add_relation(
    tx: &Transaction<'_>,
    outbox: &mut crate::store::events::Outbox,
    now: &str,
    server: &Server,
    request: &LinkRequest,
    role: &str,
    scope: &str,
    mut from: End,
    mut to: End,
) -> Result<LinkResult> {
    let relation = request.relation.as_str();
    let rules = entities::with_resolver(tx, |resolver| resolver.rules(scope).cloned())?;
    if let Err(violation) = rules.check_relation(relation, from.end_type(), to.end_type(), role) {
        let ends = Ends {
            from: from.end_type(),
            to: to.end_type(),
            role,
        };
        return Err(relation_error(scope, relation, &ends, &violation));
    }
    let evidence = match &request.evidence {
        Some(id) => {
            let stored = records::by_id(tx, id.trim(), now)?
                .filter(|stored| stored.memory.state != "forgotten")
                .ok_or_else(|| Error::new("not_found", "evidence memory not found"))?;
            server.policy.check(&stored.memory.scope)?;
            Some(stored.memory.id)
        }
        None => None,
    };
    let values = Values {
        since: request.since.clone(),
        until: request.until.clone(),
        evidence,
    };
    // Entities are created by the write that first names them (design D12, D13).
    for end in [&mut from, &mut to] {
        if let End::Entity { id, row, canonical } = end
            && row.is_none()
        {
            let created = entities::ensure(tx, canonical, now)?;
            *id = Some(tx.query_row(
                "SELECT public_id FROM entities WHERE id=?1",
                [created],
                |r| r.get(0),
            )?);
            *row = Some(created);
        }
    }
    // D12: one relation per ends, relation, role and scope. The scope is part of the identity
    // so that the result never depends on a relation in a scope the session may not read
    // (D15): `scope` is allowed (checked by the caller), and a relation with a memory end
    // always has that memory's scope (D3).
    let stored = tx
        .query_row(
            "SELECT r.since,r.until,r.evidence_id FROM relations r JOIN scopes s ON s.id=r.scope_id
            WHERE r.from_kind=?1 AND r.from_id=?2 AND r.to_kind=?3 AND r.to_id=?4 AND r.relation=?5
            AND r.role=?6 AND s.name=?7",
            params![
                from.kind(),
                from.public_id(),
                to.kind(),
                to.public_id(),
                relation,
                role,
                scope
            ],
            |r| {
                Ok(Values {
                    since: r.get(0)?,
                    until: r.get(1)?,
                    evidence: r.get(2)?,
                })
            },
        )
        .optional()?;
    if let Some(stored) = stored {
        if stored == values {
            return Ok(LinkResult { changed: false });
        }
        // To change a relation, remove and add it. Evidence is shown only when visible (D15).
        let mut details = json!({"scope": scope, "since": stored.since, "until": stored.until});
        if let Some(evidence) = &stored.evidence {
            let selection = crate::retrieval::ScopeSelection::literal(server, scope)?;
            let (visible, _) = selection.neighbours(tx)?;
            if evidence_visible(tx, evidence, &visible)? {
                details["evidence"] = json!(evidence);
            }
        }
        return Err(Error::new(
            "conflict",
            "the relation exists with other values; remove it and add it again to change them",
        )
        .with_details(details));
    }
    let scope_id = scope_id(tx, scope, now)?;
    tx.execute(
        "INSERT INTO relations (from_kind,from_id,to_kind,to_id,relation,role,scope_id,since,until,
        evidence_id,created_at) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
        params![
            from.kind(),
            from.public_id(),
            to.kind(),
            to.public_id(),
            relation,
            role,
            scope_id,
            values.since,
            values.until,
            values.evidence,
            now
        ],
    )?;
    touch_scopes(tx, now, &from, &to)?;
    outbox.append(
        tx,
        now,
        "link.added",
        Some(scope_id),
        vec![from.public_id().to_owned(), to.public_id().to_owned()],
        event_data(relation, role),
    )?;
    Ok(LinkResult { changed: true })
}

#[allow(clippy::too_many_arguments)]
fn remove_relation(
    tx: &Transaction<'_>,
    outbox: &mut crate::store::events::Outbox,
    now: &str,
    relation: &str,
    role: &str,
    scope: &str,
    from: End,
    to: End,
) -> Result<LinkResult> {
    // Only the relation in the request's (allowed) scope is matched, so relations in other
    // scopes are never touched nor disclosed (D12, D15).
    let stored = tx
        .query_row(
            "SELECT r.id,r.scope_id FROM relations r JOIN scopes s ON s.id=r.scope_id
            WHERE r.from_kind=?1 AND r.from_id=?2 AND r.to_kind=?3 AND r.to_id=?4 AND r.relation=?5
            AND r.role=?6 AND s.name=?7",
            params![
                from.kind(),
                from.public_id(),
                to.kind(),
                to.public_id(),
                relation,
                role,
                scope
            ],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)),
        )
        .optional()?;
    let Some((id, scope_id)) = stored else {
        return Ok(LinkResult { changed: false });
    };
    tx.execute("DELETE FROM relations WHERE id=?1", [id])?;
    let rows = [&from, &to]
        .iter()
        .filter_map(|end| match end {
            End::Entity { row: Some(row), .. } => Some(*row),
            _ => None,
        })
        .collect::<Vec<_>>();
    entities::prune(tx, &rows)?;
    touch_scopes(tx, now, &from, &to)?;
    tx.execute(
        "UPDATE scopes SET updated_at=?2 WHERE id=?1",
        params![scope_id, now],
    )?;
    outbox.append(
        tx,
        now,
        "link.removed",
        Some(scope_id),
        vec![from.public_id().to_owned(), to.public_id().to_owned()],
        event_data(relation, role),
    )?;
    Ok(LinkResult { changed: true })
}

/// D16: events carry the relation and role only, never entity keys.
fn event_data(relation: &str, role: &str) -> Value {
    json!({"relation": relation, "role": (!role.is_empty()).then_some(role)})
}

fn touch_scopes(tx: &Transaction<'_>, now: &str, from: &End, to: &End) -> Result<()> {
    for scope in [from.scope(), to.scope()].into_iter().flatten() {
        tx.execute(
            "UPDATE scopes SET updated_at=?1 WHERE name=?2",
            params![now, scope],
        )?;
    }
    Ok(())
}

/// D15: evidence is returned only when the evidence memory's scope is allowed.
pub(crate) fn evidence_visible(conn: &Connection, id: &str, policy: &ScopePolicy) -> Result<bool> {
    let scope = conn
        .prepare_cached(
            "SELECT s.name FROM memories m JOIN scopes s ON s.id=m.scope_id WHERE m.public_id=?1",
        )?
        .query_row([id], |r| r.get::<_, String>(0))
        .optional()?;
    Ok(scope.is_some_and(|scope| policy.allows(&scope)))
}

// ─── Reads ───────────────────────────────────────────────────────────────────

/// The entity at the other end of a relation, as `get` returns it (design D14).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct EntityRef {
    pub id: String,
    pub key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// A relation between a memory and a thing, as `get` returns it.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ThingRelation {
    pub from: String,
    pub to: String,
    pub relation: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence: Option<String>,
    pub created_at: String,
    /// The entity at the other end.
    pub entity: EntityRef,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ThingRelations {
    pub outgoing: Vec<ThingRelation>,
    pub incoming: Vec<ThingRelation>,
}

impl ThingRelations {
    pub fn is_empty(&self) -> bool {
        self.outgoing.is_empty() && self.incoming.is_empty()
    }
}

/// The relations of memory `id` whose other end is an entity, visible under `policy`.
pub(crate) fn thing_relations(
    conn: &Connection,
    id: &str,
    scope: &str,
    policy: &ScopePolicy,
) -> Result<ThingRelations> {
    let mut statement = conn.prepare_cached(
        "SELECT r.from_id,r.to_id,r.relation,r.role,r.since,r.until,r.evidence_id,r.created_at,
            s.name,e.public_id,e.type||':'||e.key,e.name,r.from_kind='memory' AND r.from_id=?1
        FROM relations r JOIN scopes s ON s.id=r.scope_id
        JOIN entities e ON e.public_id=CASE WHEN r.from_kind='memory' AND r.from_id=?1
            THEN r.to_id ELSE r.from_id END
        WHERE (r.from_kind='memory' AND r.from_id=?1 AND r.to_kind='entity')
            OR (r.to_kind='memory' AND r.to_id=?1 AND r.from_kind='entity')
        ORDER BY r.relation,r.role,r.created_at,r.id",
    )?;
    let mut result = ThingRelations::default();
    if !policy.allows(scope) {
        return Ok(result);
    }
    let rows = statement
        .query_map([id], |r| {
            let role: String = r.get(3)?;
            Ok((
                ThingRelation {
                    from: r.get(0)?,
                    to: r.get(1)?,
                    relation: r.get(2)?,
                    role: (!role.is_empty()).then_some(role),
                    since: r.get(4)?,
                    until: r.get(5)?,
                    evidence: r.get(6)?,
                    created_at: r.get(7)?,
                    entity: EntityRef {
                        id: r.get(9)?,
                        key: r.get(10)?,
                        name: r.get(11)?,
                    },
                },
                r.get::<_, String>(8)?,
                r.get::<_, bool>(12)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (mut relation, relation_scope, outgoing) in rows {
        if !policy.allows(&relation_scope) {
            continue;
        }
        if let Some(evidence) = &relation.evidence
            && !evidence_visible(conn, evidence, policy)?
        {
            relation.evidence = None;
        }
        if outgoing {
            result.outgoing.push(relation);
        } else {
            result.incoming.push(relation);
        }
    }
    Ok(result)
}
