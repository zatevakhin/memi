//! The graph read (design D14, D15): a capped, breadth-first neighbourhood of a memory or an
//! entity, with typed relations, `mentions` and `near_duplicate` edges. Records no usage.

use std::collections::{HashMap, HashSet};

use rusqlite::{Connection, OptionalExtension};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{Metadata, Operation, entity, read::read_meta, relation::evidence_visible};
use crate::{
    error::{Error, Result},
    model,
    server::{ScopePolicy, Server},
    store::entities,
};

/// The most nodes a graph returns (like the UI's 40, a constant).
pub const MAX_NODES: usize = 100;
/// Derived edge: a memory mentions an entity.
pub const MENTIONS: &str = "mentions";
/// Derived edge: two memories are near-duplicates.
pub const NEAR_DUPLICATE: &str = "near_duplicate";

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct GraphRequest {
    /// Start node: a memory ID, an entity ID, a canonical `type:key` or an alias.
    pub node: String,
    /// Hops from the start node, 1 to 3 (default 1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depth: Option<u8>,
    /// Keep only these relations; `mentions` and `near_duplicate` name the derived edges.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub relations: Vec<String>,
    /// Scopes or patterns (`*`, `prefix*`) restricting memory nodes and relation scopes;
    /// omit for every allowed scope.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scopes: Vec<String>,
    /// Include forgotten memories.
    #[serde(default)]
    pub include_forgotten: bool,
}

/// A node: a memory or an entity. The start entity also carries its curated attributes and
/// counts, like `entity show`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct GraphNode {
    /// `memory` or `entity`.
    pub kind: String,
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aliases: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memories: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relations: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
}

/// A directed edge; unset fields are omitted.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct GraphEdge {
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub similarity: Option<f64>,
    /// The scope of a typed relation (part of its identity, design D12); unset on derived edges.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    /// A relation derived from typed records: the live, visible records that support it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub supported_by: Vec<String>,
}

/// A relation projected from the entity fields of typed records, with its supporting records.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DerivedRelation {
    pub relation: String,
    /// Entity keys (`type:key`).
    pub from: String,
    pub to: String,
    pub scope: String,
    pub supported_by: Vec<String>,
}

/// The derived relations supported by memory `id` (all its visible co-supporters included).
pub(crate) fn derived_relations(
    conn: &Connection,
    id: &str,
    now: &str,
    policy: &ScopePolicy,
    support_reader: &mut crate::retrieval::SupportReader<'_>,
) -> Result<Vec<DerivedRelation>> {
    if support_reader.affected(id)? {
        return Ok(Vec::new());
    }
    let mut statement = conn.prepare_cached(concat!(
        "SELECT p.relation,e1.type||':'||e1.key,e2.type||':'||e2.key,s.name,m2.public_id
        FROM memories m JOIN memory_projections p ON p.memory_id=m.id
        JOIN entities e1 ON e1.id=p.from_entity JOIN entities e2 ON e2.id=p.to_entity
        JOIN memory_projections q ON q.relation=p.relation AND q.from_entity=p.from_entity
            AND q.to_entity=p.to_entity
        JOIN memories m2 ON m2.id=q.memory_id AND m2.scope_id=m.scope_id
        JOIN scopes s ON s.id=m.scope_id
        WHERE m.public_id=?1 AND ",
        crate::store::records::live_at_sql!("m", "?2"),
        " AND ",
        crate::store::records::live_at_sql!("m2", "?2"),
        " ORDER BY p.relation,e1.key,e2.key,m2.public_id"
    ))?;
    let rows = statement
        .query_map([id, now], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut out: Vec<DerivedRelation> = Vec::new();
    for (relation, from, to, scope, support) in rows {
        if !policy.allows(&scope) || support_reader.affected(&support)? {
            continue;
        }
        match out
            .iter_mut()
            .find(|d| d.relation == relation && d.from == from && d.to == to)
        {
            Some(found) => found.supported_by.push(support),
            None => out.push(DerivedRelation {
                relation,
                from,
                to,
                scope,
                supported_by: vec![support],
            }),
        }
    }
    Ok(out)
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct GraphResult {
    /// The start node first, then in the order reached.
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<GraphEdge>,
    /// True when more nodes were reachable than the cap of 100.
    pub truncated: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<super::read::Warning>,
}

impl Operation for GraphRequest {
    type Output = GraphResult;
    const META: Metadata = read_meta("graph", &["graph"], "memory_graph");
}

/// A node key: kind and public ID.
type Key = (&'static str, String);

struct Walk<'a> {
    conn: &'a Connection,
    policy: &'a ScopePolicy,
    scopes: &'a [String],
    include_forgotten: bool,
    now: String,
    /// Memory nodes already looked up: `None` when not selectable.
    memories: HashMap<String, Option<GraphNode>>,
}

impl Walk<'_> {
    fn selected_scope(&self, scope: &str) -> bool {
        self.policy.allows(scope)
            && (self.scopes.is_empty()
                || self.scopes.iter().any(|p| model::scope_matches(p, scope)))
    }

    /// The memory node, when it exists, is in a selected scope and is not forgotten (unless
    /// asked for).
    fn memory(&mut self, id: &str) -> Result<Option<GraphNode>> {
        if let Some(found) = self.memories.get(id) {
            return Ok(found.clone());
        }
        let row = self
            .conn
            .prepare_cached(concat!(
                "SELECT m.public_id,s.name,m.kind,m.status,m.summary,m.expires_at,",
                crate::store::records::identity_released_sql!(),
                " FROM memories m
                JOIN scopes s ON s.id=m.scope_id WHERE m.public_id=?1"
            ))?
            .query_row([id], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, Option<String>>(5)?,
                    r.get::<_, bool>(6)?,
                ))
            })
            .optional()?;
        let node = row.and_then(|(id, scope, kind, status, summary, expires_at, released)| {
            let state = crate::store::records::record_state(
                &status,
                expires_at.as_deref(),
                &self.now,
                released,
            );
            (self.selected_scope(&scope) && (self.include_forgotten || state != "forgotten")).then(
                || GraphNode {
                    kind: "memory".into(),
                    id,
                    scope: Some(scope),
                    memory_kind: Some(kind),
                    state: Some(state),
                    summary: Some(summary),
                    ..GraphNode::default()
                },
            )
        });
        self.memories.insert(id.to_owned(), node.clone());
        Ok(node)
    }

    fn entity(&self, id: &str) -> Result<Option<GraphNode>> {
        Ok(self
            .conn
            .prepare_cached(
                "SELECT public_id,type||':'||key,name FROM entities WHERE public_id=?1",
            )?
            .query_row([id], |r| {
                Ok(GraphNode {
                    kind: "entity".into(),
                    id: r.get(0)?,
                    key: Some(r.get(1)?),
                    name: r.get(2)?,
                    ..GraphNode::default()
                })
            })
            .optional()?)
    }

    fn node(&mut self, kind: &str, id: &str) -> Result<Option<GraphNode>> {
        if kind == "memory" {
            self.memory(id)
        } else {
            self.entity(id)
        }
    }

    /// The candidate edges of one node, each with its order (category, time) and other end.
    fn edges(&mut self, (kind, id): &Key) -> Result<Vec<Candidate>> {
        let mut found = Vec::new();
        let rows = {
            let mut statement = self.conn.prepare_cached(
                "SELECT r.from_kind,r.from_id,r.to_kind,r.to_id,r.relation,r.role,r.since,r.until,
                    r.evidence_id,r.created_at,s.name FROM relations r JOIN scopes s ON s.id=r.scope_id
                WHERE (r.from_kind=?1 AND r.from_id=?2) OR (r.to_kind=?1 AND r.to_id=?2)",
            )?;
            statement
                .query_map(rusqlite::params![kind, id], |r| {
                    let role: String = r.get(5)?;
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(2)?,
                        GraphEdge {
                            from: r.get(1)?,
                            to: r.get(3)?,
                            relation: r.get(4)?,
                            role: (!role.is_empty()).then_some(role),
                            since: r.get(6)?,
                            until: r.get(7)?,
                            evidence: r.get(8)?,
                            similarity: None,
                            scope: None,
                            supported_by: Vec::new(),
                        },
                        r.get::<_, String>(9)?,
                        r.get::<_, String>(10)?,
                    ))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?
        };
        for (from_kind, to_kind, mut edge, created_at, scope) in rows {
            // D15: the relation's scope and every memory end must be visible (and selected).
            if !self.selected_scope(&scope) {
                continue;
            }
            let from = self.node(&from_kind, &edge.from)?;
            let to = self.node(&to_kind, &edge.to)?;
            let (Some(from), Some(to)) = (from, to) else {
                continue;
            };
            if let Some(evidence) = &edge.evidence
                && !evidence_visible(self.conn, evidence, self.policy)?
            {
                edge.evidence = None;
            }
            edge.scope = Some(scope);
            let other = if from.id == *id && from.kind == *kind {
                to
            } else {
                from
            };
            found.push(Candidate {
                category: 0,
                time: created_at,
                edge,
                other,
            });
        }
        if *kind != "memory" {
            self.derived_edges(id, &mut found)?;
        }
        if *kind == "memory" {
            let rows = {
                let mut statement = self.conn.prepare_cached(
                    "SELECT e.public_id,m.created_at FROM memory_entities me
                    JOIN memories m ON m.id=me.memory_id JOIN entities e ON e.id=me.entity_id
                    WHERE m.public_id=?1",
                )?;
                statement
                    .query_map([id], |r| {
                        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                    })?
                    .collect::<rusqlite::Result<Vec<_>>>()?
            };
            for (entity, time) in rows {
                if let Some(other) = self.entity(&entity)? {
                    found.push(Candidate {
                        category: 1,
                        time,
                        edge: derived(id, &entity, MENTIONS, None),
                        other,
                    });
                }
            }
            let rows = {
                let mut statement = self.conn.prepare_cached(
                    "SELECT a_id,b_id,similarity,detected_at FROM near_duplicates
                    WHERE a_id=?1 OR b_id=?1",
                )?;
                statement
                    .query_map([id], |r| {
                        Ok((
                            r.get::<_, String>(0)?,
                            r.get::<_, String>(1)?,
                            r.get::<_, f64>(2)?,
                            r.get::<_, String>(3)?,
                        ))
                    })?
                    .collect::<rusqlite::Result<Vec<_>>>()?
            };
            for (a, b, similarity, time) in rows {
                let other_id = if a == *id { &b } else { &a };
                if let Some(other) = self.memory(other_id)? {
                    found.push(Candidate {
                        category: 2,
                        time,
                        edge: derived(&a, &b, NEAR_DUPLICATE, Some(similarity)),
                        other,
                    });
                }
            }
        } else {
            let rows = {
                let mut statement = self.conn.prepare_cached(
                    "SELECT m.public_id,m.created_at FROM memory_entities me
                    JOIN memories m ON m.id=me.memory_id JOIN entities e ON e.id=me.entity_id
                    WHERE e.public_id=?1",
                )?;
                statement
                    .query_map([id], |r| {
                        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                    })?
                    .collect::<rusqlite::Result<Vec<_>>>()?
            };
            for (memory, time) in rows {
                if let Some(other) = self.memory(&memory)? {
                    found.push(Candidate {
                        category: 1,
                        time,
                        edge: derived(&memory, id, MENTIONS, None),
                        other,
                    });
                }
            }
        }
        Ok(found)
    }
}

impl Walk<'_> {
    /// Relations projected from typed records onto this entity, each with the live records
    /// that support it. Only supports in selected, visible scopes count.
    fn derived_edges(&mut self, id: &str, found: &mut Vec<Candidate>) -> Result<()> {
        let rows = {
            let mut statement = self.conn.prepare_cached(concat!(
                "SELECT p.relation,e1.public_id,e2.public_id,s.name,m.public_id,m.created_at
                FROM memory_projections p JOIN memories m ON m.id=p.memory_id
                JOIN scopes s ON s.id=m.scope_id
                JOIN entities e1 ON e1.id=p.from_entity JOIN entities e2 ON e2.id=p.to_entity
                WHERE (e1.public_id=?1 OR e2.public_id=?1) AND ",
                crate::store::records::live_at_sql!("m", "?2"),
                " ORDER BY p.relation,e1.public_id,e2.public_id,s.name,m.public_id"
            ))?;
            statement
                .query_map(rusqlite::params![id, self.now], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, String>(4)?,
                        r.get::<_, String>(5)?,
                    ))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?
        };
        let now = self.now.clone();
        let mut support = crate::retrieval::SupportReader::new(self.conn, self.policy, &now);
        let mut grouped: Vec<(String, String, String, String, String, Vec<String>)> = Vec::new();
        for (relation, from, to, scope, memory, time) in rows {
            if !self.selected_scope(&scope)
                || support.affected(&memory)?
                || self.memory(&memory)?.is_none()
            {
                continue;
            }
            match grouped
                .iter_mut()
                .find(|g| g.0 == relation && g.1 == from && g.2 == to && g.3 == scope)
            {
                Some(group) => {
                    group.5.push(memory);
                    if time > group.4 {
                        group.4 = time;
                    }
                }
                None => grouped.push((relation, from, to, scope, time, vec![memory])),
            }
        }
        for (relation, from, to, scope, time, supported_by) in grouped {
            let other_id = if from == id { &to } else { &from };
            let Some(other) = self.entity(other_id)? else {
                continue;
            };
            let mut edge = derived(&from, &to, &relation, None);
            edge.scope = Some(scope);
            edge.supported_by = supported_by;
            found.push(Candidate {
                category: 0,
                time,
                edge,
                other,
            });
        }
        Ok(())
    }
}

impl Candidate {
    /// Whether the other end is a memory in another state than live.
    fn not_live(&self) -> bool {
        self.other
            .state
            .as_deref()
            .is_some_and(|state| state != "live")
    }
}

struct Candidate {
    /// 0 typed relations, 1 mentions, 2 near-duplicates (design D14).
    category: u8,
    time: String,
    edge: GraphEdge,
    other: GraphNode,
}

fn derived(from: &str, to: &str, relation: &str, similarity: Option<f64>) -> GraphEdge {
    GraphEdge {
        from: from.to_owned(),
        to: to.to_owned(),
        relation: relation.to_owned(),
        role: None,
        since: None,
        until: None,
        evidence: None,
        similarity,
        scope: None,
        supported_by: Vec::new(),
    }
}

fn kind_of(kind: &str) -> &'static str {
    if kind == "memory" { "memory" } else { "entity" }
}

/// Resolves the start node: a memory fails like `get`; an entity that is unknown or invisible
/// is `not_found` (design D13, D15).
fn start(walk: &mut Walk<'_>, access: &ScopePolicy, value: &str) -> Result<GraphNode> {
    let value = value.trim();
    if uuid::Uuid::parse_str(value).is_ok() {
        let stored = crate::store::records::by_id(walk.conn, value, &walk.now)?;
        if let Some(stored) = stored {
            access.check(&stored.memory.scope)?;
            if stored.memory.state == "forgotten" && !walk.include_forgotten {
                return Err(Error::new("not_found", "memory not found"));
            }
            let memory = stored.memory;
            return Ok(GraphNode {
                kind: "memory".into(),
                id: memory.id,
                scope: Some(memory.scope),
                memory_kind: Some(memory.kind.as_str().to_owned()),
                state: Some(memory.state),
                summary: Some(memory.summary),
                ..GraphNode::default()
            });
        }
    }
    let row = entity::lookup(walk.conn, value)?
        .filter(|row| {
            entities::visible(walk.conn, row.id, &row.public_id, row.curated, walk.policy)
                .unwrap_or(false)
        })
        .ok_or_else(|| {
            if uuid::Uuid::parse_str(value).is_ok() {
                Error::new("not_found", "memory not found")
            } else {
                Error::new("not_found", format!("entity `{value}` not found"))
            }
        })?;
    let view = entity::view(walk.conn, &row, walk.policy, walk.scopes, true)?;
    Ok(GraphNode {
        kind: "entity".into(),
        id: view.id,
        key: Some(view.key),
        name: view.name,
        aliases: Some(view.aliases),
        description: view.description,
        metadata: view.metadata,
        memories: Some(view.memories),
        relations: Some(view.relations),
        ..GraphNode::default()
    })
}

/// Every visible relation of an entity, derived ones included, each with its other end: by
/// relation, those from the entity first, then newest first. The graph shows at most 100 nodes;
/// the UI pages through these.
#[cfg(feature = "ui")]
pub(crate) fn relations_of(
    conn: &Connection,
    policy: &ScopePolicy,
    entity: &str,
) -> Result<(GraphNode, Vec<(GraphEdge, GraphNode)>)> {
    let mut walk = Walk {
        conn,
        policy,
        scopes: &[],
        include_forgotten: false,
        now: model::timestamp(model::now()),
        memories: HashMap::new(),
    };
    let first = start(&mut walk, policy, entity)?;
    let mut found = walk.edges(&(kind_of(&first.kind), first.id.clone()))?;
    found.retain(|candidate| candidate.category == 0);
    found.sort_by(|a, b| {
        a.edge
            .relation
            .cmp(&b.edge.relation)
            .then_with(|| (a.edge.from != first.id).cmp(&(b.edge.from != first.id)))
            .then_with(|| b.time.cmp(&a.time))
            .then_with(|| a.other.id.cmp(&b.other.id))
            .then_with(|| a.edge.role.cmp(&b.edge.role))
            .then_with(|| a.edge.scope.cmp(&b.edge.scope))
    });
    let relations = found.into_iter().map(|c| (c.edge, c.other)).collect();
    Ok((first, relations))
}

pub(crate) async fn graph(server: &Server, request: GraphRequest) -> Result<GraphResult> {
    graph_with(server, request, |_, _, _, result| Ok(result)).await
}

/// Project a graph and any surface-specific details from the same eligible snapshot.
pub(crate) async fn graph_with<T: Send + 'static>(
    server: &Server,
    request: GraphRequest,
    project: impl FnOnce(&Connection, &ScopePolicy, &ScopePolicy, GraphResult) -> Result<T>
    + Send
    + 'static,
) -> Result<T> {
    use crate::retrieval::ScopeSelection;
    let policy = server.policy.clone();
    let selection = if request.scopes.is_empty() {
        ScopeSelection::broad(server)
    } else {
        ScopeSelection::new(server, &request.scopes, None, false)?
    };
    server
        .store
        .read(move |conn| {
            let tx = conn.unchecked_transaction()?;
            let eligible = selection.eligible(&tx)?;
            let visible = policy.intersect_literals(&eligible.names);
            let mut result = graph_filtered(&tx, &policy, &visible, request)?;
            result.warnings.extend(eligible.warning());
            project(&tx, &policy, &visible, result)
        })
        .await
}

#[cfg(feature = "lua")]
pub(crate) fn graph_on(
    conn: &Connection,
    policy: &ScopePolicy,
    request: GraphRequest,
) -> Result<GraphResult> {
    graph_filtered(conn, policy, policy, request)
}

fn graph_filtered(
    conn: &Connection,
    access: &ScopePolicy,
    policy: &ScopePolicy,
    request: GraphRequest,
) -> Result<GraphResult> {
    let depth = request.depth.unwrap_or(1);
    if !(1..=3).contains(&depth) {
        return Err(Error::usage("depth must be from 1 to 3"));
    }
    for pattern in &request.scopes {
        model::validate_scope_pattern(pattern)?;
    }
    for relation in &request.relations {
        super::changes::validate_relation(relation)?;
    }
    read(conn, access, policy, &request, depth)
}

/// The breadth-first walk of a validated request.
fn read(
    conn: &Connection,
    access: &ScopePolicy,
    policy: &ScopePolicy,
    request: &GraphRequest,
    depth: u8,
) -> Result<GraphResult> {
    let mut walk = Walk {
        conn,
        policy,
        scopes: &request.scopes,
        include_forgotten: request.include_forgotten,
        now: model::timestamp(model::now()),
        memories: HashMap::new(),
    };
    let first = start(&mut walk, access, &request.node)?;
    let mut seen: HashSet<Key> = HashSet::from([(kind_of(&first.kind), first.id.clone())]);
    let mut frontier = vec![(kind_of(&first.kind), first.id.clone())];
    let mut nodes = vec![first];
    let mut edges: Vec<GraphEdge> = Vec::new();
    let mut edge_keys = HashSet::new();
    let mut truncated = false;
    for _ in 0..depth {
        let mut candidates = Vec::new();
        for node in &frontier {
            candidates.extend(walk.edges(node)?);
        }
        // What is live comes first, so the cap cuts the rest before it. Then D14: typed
        // relations, then mentions, then near-duplicates; newest first. Ties are broken by
        // the edge itself, so the cap cuts the same nodes every time.
        candidates.sort_by(|a, b| {
            a.not_live()
                .cmp(&b.not_live())
                .then_with(|| a.category.cmp(&b.category))
                .then_with(|| b.time.cmp(&a.time))
                .then_with(|| a.edge.relation.cmp(&b.edge.relation))
                .then_with(|| a.edge.from.cmp(&b.edge.from))
                .then_with(|| a.edge.to.cmp(&b.edge.to))
                .then_with(|| a.edge.role.cmp(&b.edge.role))
                .then_with(|| a.edge.scope.cmp(&b.edge.scope))
        });
        let mut next = Vec::new();
        for candidate in candidates {
            if !request.relations.is_empty()
                && !request.relations.contains(&candidate.edge.relation)
            {
                continue;
            }
            let edge = candidate.edge;
            let edge_key = (
                edge.from.clone(),
                edge.to.clone(),
                edge.relation.clone(),
                edge.role.clone(),
                edge.scope.clone(),
                !edge.supported_by.is_empty(),
            );
            if edge_keys.contains(&edge_key) {
                continue;
            }
            let key = (kind_of(&candidate.other.kind), candidate.other.id.clone());
            if !seen.contains(&key) {
                if nodes.len() >= MAX_NODES {
                    truncated = true;
                    continue;
                }
                seen.insert(key.clone());
                nodes.push(candidate.other);
                next.push(key);
            }
            edge_keys.insert(edge_key);
            edges.push(edge);
        }
        frontier = next;
        if frontier.is_empty() {
            break;
        }
    }
    Ok(GraphResult {
        nodes,
        edges,
        truncated,
        warnings: Vec::new(),
    })
}

/// The most neighbours listed in `first` (design D14).
pub const FIRST_NEIGHBOURS: usize = 5;

/// A memory's visible relations in both directions, on every `recall` result and `list` item
/// (design D14, D15). Mentions and near-duplicates are not counted, nor forgotten memory ends.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct Neighbours {
    pub total: usize,
    pub counts: NeighbourCounts,
    /// At most five: outgoing first, then by relation name, then newest.
    pub first: Vec<Neighbour>,
}

/// Relation counts per direction.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct NeighbourCounts {
    pub out: std::collections::BTreeMap<String, usize>,
    #[serde(rename = "in")]
    pub incoming: std::collections::BTreeMap<String, usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct Neighbour {
    pub relation: String,
    /// `out` or `in`.
    pub direction: String,
    pub role: Option<String>,
    pub node: GraphNode,
}

/// One relation at a page memory's end: the memory, direction, relation, role, time and the
/// other end.
struct NeighbourRow {
    memory: String,
    outgoing: bool,
    relation: String,
    role: String,
    created_at: String,
    kind: String,
    id: String,
}

/// The neighbour summaries of a page of memories (design D14, D22): one relation query per
/// direction, then the other ends' nodes in batches of 500 IDs, never one query per memory.
pub(crate) fn neighbours(
    conn: &Connection,
    policy: &ScopePolicy,
    now: &str,
    ids: &[&str],
) -> Result<HashMap<String, Neighbours>> {
    let mut summaries: HashMap<String, Neighbours> = ids
        .iter()
        .map(|id| ((*id).to_owned(), Neighbours::default()))
        .collect();
    if ids.is_empty() {
        return Ok(summaries);
    }
    let mut rows = Vec::new();
    let marks = super::read::placeholders(ids.len());
    for (outgoing, near, far) in [(true, "from", "to"), (false, "to", "from")] {
        let sql = format!(
            "SELECT r.{near}_id,r.relation,r.role,r.created_at,r.{far}_kind,r.{far}_id,s.name
            FROM relations r JOIN scopes s ON s.id=r.scope_id
            WHERE r.{near}_kind='memory' AND r.{near}_id IN ({marks})"
        );
        let mut statement = conn.prepare(&sql)?;
        let found = statement
            .query_map(rusqlite::params_from_iter(ids), |r| {
                Ok((
                    NeighbourRow {
                        memory: r.get(0)?,
                        outgoing,
                        relation: r.get(1)?,
                        role: r.get(2)?,
                        created_at: r.get(3)?,
                        kind: r.get(4)?,
                        id: r.get(5)?,
                    },
                    r.get::<_, String>(6)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        // D15: only relations in an allowed scope.
        rows.extend(
            found
                .into_iter()
                .filter(|(_, scope)| policy.allows(scope))
                .map(|(row, _)| row),
        );
    }
    let nodes = neighbour_nodes(conn, policy, now, &rows)?;
    let mut entries: HashMap<&str, Vec<(Neighbour, &str)>> = HashMap::new();
    for row in &rows {
        let Some(node) = nodes.get(&(kind_of(&row.kind), row.id.clone())) else {
            continue;
        };
        let summary = summaries.get_mut(&row.memory).expect("memory of the page");
        summary.total += 1;
        let counts = if row.outgoing {
            &mut summary.counts.out
        } else {
            &mut summary.counts.incoming
        };
        *counts.entry(row.relation.clone()).or_default() += 1;
        entries.entry(&row.memory).or_default().push((
            Neighbour {
                relation: row.relation.clone(),
                direction: if row.outgoing { "out" } else { "in" }.into(),
                role: (!row.role.is_empty()).then(|| row.role.clone()),
                node: node.clone(),
            },
            &row.created_at,
        ));
    }
    for (memory, mut list) in entries {
        list.sort_by(|(a, a_time), (b, b_time)| {
            (a.direction == "in")
                .cmp(&(b.direction == "in"))
                .then_with(|| a.relation.cmp(&b.relation))
                .then_with(|| b_time.cmp(a_time))
                .then_with(|| a.node.id.cmp(&b.node.id))
                .then_with(|| a.role.cmp(&b.role))
        });
        list.truncate(FIRST_NEIGHBOURS);
        summaries.get_mut(memory).expect("memory of the page").first =
            list.into_iter().map(|(entry, _)| entry).collect();
    }
    Ok(summaries)
}

/// The visible other ends of neighbour relations: memories in an allowed scope that are not
/// forgotten, and entities (visible as ends of a visible relation, design D13).
fn neighbour_nodes(
    conn: &Connection,
    policy: &ScopePolicy,
    now: &str,
    rows: &[NeighbourRow],
) -> Result<HashMap<Key, GraphNode>> {
    let mut memories: Vec<&str> = Vec::new();
    let mut things: Vec<&str> = Vec::new();
    for row in rows {
        if row.kind == "memory" {
            memories.push(&row.id);
        } else {
            things.push(&row.id);
        }
    }
    memories.sort_unstable();
    memories.dedup();
    things.sort_unstable();
    things.dedup();
    let mut nodes = HashMap::new();
    for chunk in memories.chunks(500) {
        let sql = format!(
            "SELECT m.public_id,s.name,m.kind,m.status,m.summary,m.expires_at,{} FROM memories m
            JOIN scopes s ON s.id=m.scope_id WHERE m.public_id IN ({})",
            crate::store::records::identity_released_sql!(),
            super::read::placeholders(chunk.len())
        );
        let mut statement = conn.prepare(&sql)?;
        let found = statement
            .query_map(rusqlite::params_from_iter(chunk), |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, Option<String>>(5)?,
                    r.get::<_, bool>(6)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for (id, scope, kind, status, summary, expires_at, released) in found {
            let state =
                crate::store::records::record_state(&status, expires_at.as_deref(), now, released);
            if !policy.allows(&scope) || state == "forgotten" {
                continue;
            }
            nodes.insert(
                ("memory", id.clone()),
                GraphNode {
                    kind: "memory".into(),
                    id,
                    scope: Some(scope),
                    memory_kind: Some(kind),
                    state: Some(state),
                    summary: Some(summary),
                    ..GraphNode::default()
                },
            );
        }
    }
    for chunk in things.chunks(500) {
        let sql = format!(
            "SELECT public_id,type||':'||key,name FROM entities WHERE public_id IN ({})",
            super::read::placeholders(chunk.len())
        );
        let mut statement = conn.prepare(&sql)?;
        let found = statement
            .query_map(rusqlite::params_from_iter(chunk), |r| {
                Ok(GraphNode {
                    kind: "entity".into(),
                    id: r.get(0)?,
                    key: Some(r.get(1)?),
                    name: r.get(2)?,
                    ..GraphNode::default()
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for node in found {
            nodes.insert(("entity", node.id.clone()), node);
        }
    }
    Ok(nodes)
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use rusqlite::{Connection, params};

    use super::*;

    /// D22: the graph read stays bounded on a store of about 10 000 memories, all mentioning
    /// one hub entity (the worst case for a hop), and its cap cuts deterministically.
    #[test]
    fn graph_of_a_10k_hub_is_bounded_and_deterministic() {
        const N: i64 = 10_000;
        let home = tempfile::tempdir().unwrap();
        let path = home.path().join("memi.db");
        drop(crate::store::Store::open(&path).unwrap());
        let mut conn = Connection::open(path).unwrap();
        conn.execute(
            "INSERT INTO scopes (id,name,created_at,updated_at) VALUES (1,'s','t','t')",
            [],
        )
        .unwrap();
        {
            let tx = conn.transaction().unwrap();
            for (id, key) in [(1, "alex"), (2, "web")] {
                tx.execute(
                    "INSERT INTO entities (id,public_id,type,key,curated,created_at,updated_at)
                    VALUES (?1,?2,'person',?3,0,'t','t')",
                    params![id, format!("01900000-0000-7000-9000-{id:012}"), key],
                )
                .unwrap();
            }
            for i in 0..N {
                // Every memory has the same created_at, so only the tie-break orders them.
                tx.execute(
                    "INSERT INTO memories (id,public_id,scope_id,kind,summary,text,text_hash,source,
                    entities_json,created_at,updated_at)
                    VALUES (?1,?2,1,'note','s','t','h','test','[]','2026-01-01T00:00:00Z','t')",
                    params![i + 1, format!("01900000-0000-7000-8000-{:012}", N - i)],
                )
                .unwrap();
                tx.execute(
                    "INSERT INTO memory_entities (memory_id,entity_id) VALUES (?1,1),(?1,2)",
                    [i + 1],
                )
                .unwrap();
            }
            tx.commit().unwrap();
        }
        let policy = ScopePolicy::unrestricted();
        let request = GraphRequest {
            node: "person:alex".into(),
            depth: Some(3),
            relations: Vec::new(),
            scopes: Vec::new(),
            include_forgotten: false,
        };
        let started = Instant::now();
        let first = read(&conn, &policy, &policy, &request, 3).unwrap();
        let elapsed = started.elapsed();
        let second = read(&conn, &policy, &policy, &request, 3).unwrap();
        assert_eq!(first.nodes.len(), MAX_NODES);
        assert!(first.truncated);
        let ids = |result: &GraphResult| {
            result
                .nodes
                .iter()
                .map(|node| node.id.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(&first), ids(&second));
        assert_eq!(first.edges, second.edges);
        // The lowest memory IDs are kept: the tie-break does not depend on insertion order.
        assert_eq!(
            first.nodes[1].id,
            format!("01900000-0000-7000-8000-{:012}", 1)
        );
        assert!(
            elapsed < Duration::from_secs(5),
            "graph of a 10k hub took {elapsed:?}"
        );
    }
}
