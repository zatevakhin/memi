use rusqlite::{Connection, params_from_iter, types::Value as Sql};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{Metadata, Operation, Toolset};
use crate::{
    error::{Error, Result},
    model::{self, Kind, Memory},
    retrieval::{InsightSupport, ScopeSelection, SupportReader},
    server::{ScopePolicy, Server},
    store::records::{self},
    text::normalize_term,
    usage::Signal,
};

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct GetRequest {
    /// IDs of memories to fetch.
    pub ids: Vec<String>,
    /// Allow fetching forgotten memories.
    #[serde(default)]
    pub include_forgotten: bool,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct GetResult {
    pub memories: Vec<MemoryWithLinks>,
    pub missing: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct MemoryWithLinks {
    #[serde(flatten)]
    pub memory: Memory,
    pub links: Links,
    /// Relations with a thing (an entity) at the other end (design D14).
    #[serde(
        default,
        skip_serializing_if = "super::relation::ThingRelations::is_empty"
    )]
    pub relations: super::relation::ThingRelations,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub near_duplicates: Vec<NearDuplicate>,
    /// Relations projected from this typed record's entity fields, with their supporting records.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub derived_relations: Vec<super::graph::DerivedRelation>,
    #[serde(flatten)]
    pub insight: Option<InsightSupport>,
}

#[derive(Debug, Default, Serialize, Deserialize, JsonSchema)]
pub struct Links {
    pub outgoing: Vec<Link>,
    pub incoming: Vec<Link>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct Link {
    pub from: String,
    pub to: String,
    pub relation: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<String>,
    /// Shown only when the evidence memory's scope is allowed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence: Option<String>,
    pub created_at: String,
}

impl Operation for GetRequest {
    type Output = GetResult;
    const META: Metadata = Metadata {
        toolset: Toolset::Agent,
        ..read_meta("get", &["get"], "memory_get")
    };
}

pub(crate) const fn read_meta(
    method: &'static str,
    cli_path: &'static [&'static str],
    tool: &'static str,
) -> Metadata {
    Metadata {
        method,
        cli_path,
        tool,
        toolset: Toolset::Admin,
        read_only: true,
        destructive: false,
        idempotent: true,
        streaming: false,
    }
}

pub(crate) fn validate_ids(ids: &[String]) -> Result<()> {
    if ids.is_empty() || ids.len() > 100 {
        return Err(Error::usage("specify 1 to 100 memory IDs"));
    }
    Ok(())
}

pub(crate) fn links(conn: &Connection, id: &str, policy: &ScopePolicy) -> Result<Links> {
    let mut statement = conn.prepare_cached(
        "SELECT l.from_id,l.to_id,l.relation,l.created_at,s.name,l.role,l.since,l.until,
            l.evidence_id,rs.name FROM relations l
        JOIN scopes rs ON rs.id=l.scope_id
        LEFT JOIN memories m ON m.public_id=CASE WHEN l.from_id=?1 THEN l.to_id ELSE l.from_id END
        LEFT JOIN scopes s ON s.id=m.scope_id
        WHERE l.from_kind='memory' AND l.to_kind='memory' AND (l.from_id=?1 OR l.to_id=?1)
        ORDER BY l.from_id,l.to_id,l.relation,l.role",
    )?;
    let mut links = Links::default();
    let rows = statement
        .query_map([id], |r| {
            let role: String = r.get(5)?;
            Ok((
                Link {
                    from: r.get(0)?,
                    to: r.get(1)?,
                    relation: r.get(2)?,
                    role: (!role.is_empty()).then_some(role),
                    since: r.get(6)?,
                    until: r.get(7)?,
                    evidence: r.get(8)?,
                    created_at: r.get(3)?,
                },
                r.get::<_, Option<String>>(4)?,
                r.get::<_, String>(9)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (mut link, scope, relation_scope) in rows {
        if scope.as_ref().is_some_and(|scope| !policy.allows(scope))
            || !policy.allows(&relation_scope)
        {
            continue;
        }
        if let Some(evidence) = &link.evidence
            && !super::relation::evidence_visible(conn, evidence, policy)?
        {
            link.evidence = None;
        }
        if link.from == id && link.to == id {
            links.outgoing.push(link.clone());
            links.incoming.push(link);
        } else if link.from == id {
            links.outgoing.push(link);
        } else {
            links.incoming.push(link);
        }
    }
    Ok(links)
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct NearDuplicate {
    pub id: String,
    pub similarity: f64,
}

fn near_duplicates(
    conn: &Connection,
    id: &str,
    now: &str,
    policy: &ScopePolicy,
) -> Result<Vec<NearDuplicate>> {
    let mut stmt = conn.prepare("SELECT m.public_id,d.similarity,s.name FROM near_duplicates d
        JOIN memories m ON m.public_id=CASE WHEN d.a_id=?1 THEN d.b_id ELSE d.a_id END
        JOIN scopes s ON s.id=m.scope_id
        WHERE (d.a_id=?1 OR d.b_id=?1) AND m.status='live' AND (m.expires_at IS NULL OR m.expires_at>?2)
        ORDER BY d.similarity DESC,m.public_id DESC")?;
    let mut result = Vec::new();
    for row in stmt.query_map([id, now], |r| {
        Ok((
            r.get::<_, String>(2)?,
            NearDuplicate {
                id: r.get(0)?,
                similarity: r.get(1)?,
            },
        ))
    })? {
        let (scope, duplicate) = row?;
        if policy.allows(&scope) {
            result.push(duplicate);
        }
    }
    Ok(result)
}

pub(crate) async fn get(server: &Server, request: GetRequest, no_touch: bool) -> Result<GetResult> {
    let policy = server.policy.clone();
    let result = server
        .store
        .read(move |conn| {
            let tx = conn.unchecked_transaction()?;
            get_on(&tx, &policy, request)
        })
        .await?;
    if !no_touch {
        server.usage.record(
            result.memories.iter().map(|m| m.memory.id.as_str()),
            Signal::Access,
        );
    }
    Ok(result)
}

pub(crate) fn get_on(
    conn: &Connection,
    policy: &ScopePolicy,
    request: GetRequest,
) -> Result<GetResult> {
    validate_ids(&request.ids)?;
    let now = model::timestamp(model::now());
    let mut support = SupportReader::new(conn, policy, &now);
    let mut result = GetResult {
        memories: Vec::new(),
        missing: Vec::new(),
    };
    let single = request.ids.len() == 1;
    let mut seen = std::collections::HashSet::new();
    for id in request.ids.into_iter().filter(|id| seen.insert(id.clone())) {
        let found = records::by_id(conn, &id, &now)?;
        if let Some(record) = &found {
            policy.check(&record.memory.scope)?;
        }
        if let Some(mut record) = found
            && (request.include_forgotten || record.memory.state != "forgotten")
        {
            super::typed_write::revalidate(conn, &mut record.memory)?;
            result.memories.push(MemoryWithLinks {
                links: links(conn, &id, policy)?,
                relations: super::relation::thing_relations(
                    conn,
                    &id,
                    &record.memory.scope,
                    policy,
                )?,
                near_duplicates: near_duplicates(conn, &id, &now, policy)?,
                derived_relations: super::graph::derived_relations(conn, &id, &now, policy)?,
                insight: support.read(&record.memory)?,
                memory: record.memory,
            });
        } else if single {
            return Err(Error::new("not_found", "memory not found"));
        } else {
            result.missing.push(id);
        }
    }
    Ok(result)
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct UsedRequest {
    /// IDs of memories that helped with the task.
    pub ids: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct UsedResult {
    pub ids: Vec<String>,
    pub missing: Vec<String>,
}

impl Operation for UsedRequest {
    type Output = UsedResult;
    const META: Metadata = Metadata {
        idempotent: false,
        ..read_meta("maintenance.used", &["maintenance", "used"], "memory_used")
    };
}

pub(crate) async fn used(
    server: &Server,
    request: UsedRequest,
    no_touch: bool,
) -> Result<UsedResult> {
    validate_ids(&request.ids)?;
    let policy = server.policy.clone();
    let now = model::timestamp(model::now());
    let result = server
        .store
        .read(move |conn| {
            let mut result = UsedResult {
                ids: Vec::new(),
                missing: Vec::new(),
            };
            let mut seen = std::collections::HashSet::new();
            for id in request.ids.into_iter().filter(|id| seen.insert(id.clone())) {
                if let Some(record) = records::by_id(conn, &id, &now)? {
                    policy.check(&record.memory.scope)?;
                    result.ids.push(id);
                } else {
                    result.missing.push(id);
                }
            }
            if result.ids.is_empty() {
                return Err(Error::new("not_found", "none of the memories were found"));
            }
            Ok(result)
        })
        .await?;
    if !no_touch {
        server
            .usage
            .record(result.ids.iter().map(String::as_str), Signal::Use);
    }
    Ok(result)
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct Filters {
    /// Match only this memory category.
    pub kind: Option<Kind>,
    /// Match any listed topic after normalization.
    #[serde(default)]
    pub topics: Vec<String>,
    /// Match any listed entity: its canonical key or an alias by the type's case rule, or,
    /// for a value that names no entity, the stored string ignoring case. No stemming.
    #[serde(default)]
    pub entities: Vec<String>,
    /// Match memories mentioning an entity of any listed type.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub entity_types: Vec<String>,
    /// Earliest creation time, inclusive, in RFC 3339.
    pub since: Option<String>,
    /// Latest creation time, inclusive, in RFC 3339.
    pub until: Option<String>,
    /// Match pinned or unpinned memories; omit for both.
    pub pinned: Option<bool>,
}

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema, clap::ValueEnum,
)]
#[serde(rename_all = "snake_case")]
pub enum Order {
    #[default]
    Newest,
    Oldest,
    #[value(name = "last_used")]
    LastUsed,
}

/// A field that is `Some` whenever its key is present, even with a `null` value. The value is
/// kept so that a client forwarding a parsed request (`--in`) still sends it to be refused.
pub(crate) fn present<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    deserializer: D,
) -> std::result::Result<Option<T>, D::Error> {
    T::deserialize(deserializer).map(Some)
}

/// A non-fatal note on a read (design V0.3).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct Warning {
    pub code: String,
    pub message: String,
    #[serde(flatten, skip_serializing_if = "Option::is_none")]
    pub qualification: Option<Qualification>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
pub struct Qualification {
    pub from: String,
    pub to: String,
    pub relation: String,
}

/// The `default_scopes_empty` warning when no scope was named and no searched scope holds a
/// live memory; run it in the read transaction of the query.
pub(crate) fn scope_warnings(
    conn: &Connection,
    selection: &ScopeSelection,
    searched: &[String],
    now: &str,
) -> Result<Vec<Warning>> {
    if !selection.defaulted() {
        return Ok(Vec::new());
    }
    let live: bool = if searched.is_empty() {
        false
    } else {
        conn.query_row(
            &format!(
                "SELECT EXISTS(SELECT 1 FROM memories m JOIN scopes s ON s.id=m.scope_id
                WHERE s.name IN ({}) AND m.status='live' AND (m.expires_at IS NULL OR m.expires_at>?))",
                placeholders(searched.len())
            ),
            params_from_iter(
                searched
                    .iter()
                    .cloned()
                    .map(Sql::Text)
                    .chain([Sql::Text(now.to_owned())]),
            ),
            |r| r.get(0),
        )?
    };
    Ok(if live {
        Vec::new()
    } else {
        vec![Warning {
            code: "default_scopes_empty".into(),
            qualification: None,
            message: format!(
                "no scope was named and the default scopes ({}) hold no live memory; name scopes, or run scopes to list them",
                searched.join(", ")
            ),
        }]
    })
}

#[derive(Default)]
pub(crate) struct Conditions {
    pub clauses: Vec<String>,
    pub values: Vec<Sql>,
}

impl Conditions {
    pub fn add(&mut self, sql: &str, values: impl IntoIterator<Item = Sql>) {
        self.clauses.push(sql.into());
        self.values.extend(values);
    }
    /// Adds the filters; `entities` are `filters.entities` resolved with
    /// `store::entities::filter_matches` (design D14).
    pub fn filters(
        &mut self,
        filters: Filters,
        entities: &[crate::store::entities::FilterMatch],
    ) -> Result<()> {
        if let Some(kind) = filters.kind {
            self.add("m.kind=?", [kind.as_str().to_owned().into()]);
        }
        if let Some(pinned) = filters.pinned {
            self.add("m.pinned=?", [i64::from(pinned).into()]);
        }
        if let Some(since) = filters.since {
            self.add("m.created_at>=?", [model::parse_timestamp(&since)?.into()]);
        }
        if let Some(until) = filters.until {
            self.add("m.created_at<=?", [model::parse_timestamp(&until)?.into()]);
        }
        let topics = filters.topics;
        if !topics.is_empty() {
            self.add(&format!("EXISTS(SELECT 1 FROM memory_terms t WHERE t.memory_id=m.id AND t.field='topic' AND t.normalized IN ({}))", placeholders(topics.len())),
                topics.iter().map(|value| Sql::Text(normalize_term(value))));
        }
        if !filters.entities.is_empty() {
            debug_assert_eq!(filters.entities.len(), entities.len());
            let lower = entities
                .iter()
                .flat_map(|m| m.lower.iter().cloned())
                .collect::<Vec<_>>();
            let exact = entities
                .iter()
                .flat_map(|m| m.exact.iter().cloned())
                .collect::<Vec<_>>();
            let ids = entities.iter().filter_map(|m| m.entity).collect::<Vec<_>>();
            let mut alternatives = Vec::new();
            let mut values = Vec::new();
            if !lower.is_empty() {
                alternatives.push(format!("t.normalized IN ({})", placeholders(lower.len())));
                values.extend(lower.into_iter().map(Sql::Text));
            }
            if !exact.is_empty() {
                alternatives.push(format!("t.value IN ({})", placeholders(exact.len())));
                values.extend(exact.into_iter().map(Sql::Text));
            }
            let mut clause = if alternatives.is_empty() {
                "0".to_owned()
            } else {
                format!(
                    "EXISTS(SELECT 1 FROM memory_terms t WHERE t.memory_id=m.id AND t.field='entity' AND ({}))",
                    alternatives.join(" OR ")
                )
            };
            if !ids.is_empty() {
                clause = format!(
                    "({clause} OR EXISTS(SELECT 1 FROM memory_entities me WHERE me.memory_id=m.id AND me.entity_id IN ({})))",
                    placeholders(ids.len())
                );
                values.extend(ids.into_iter().map(Sql::Integer));
            }
            self.add(&clause, values);
        }
        if !filters.entity_types.is_empty() {
            self.add(&format!("EXISTS(SELECT 1 FROM memory_entities me JOIN entities e ON e.id=me.entity_id WHERE me.memory_id=m.id AND e.type IN ({}))", placeholders(filters.entity_types.len())),
                filters.entity_types.iter().map(|t| Sql::Text(t.trim().to_lowercase())));
        }
        Ok(())
    }

    pub fn where_sql(&self) -> String {
        self.clauses.join(" AND ")
    }
}

/// Resolves `--entity` filter values in one read (design D14).
pub(crate) fn placeholders(count: usize) -> String {
    vec!["?"; count].join(",")
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct Counts {
    pub total: i64,
    pub states: std::collections::BTreeMap<String, i64>,
    pub kinds: std::collections::BTreeMap<String, i64>,
    pub embedding: std::collections::BTreeMap<String, i64>,
    pub unconsolidated: i64,
    pub insights: i64,
    pub pinned: i64,
    pub never_used: i64,
    pub latest_memory_at: Option<String>,
    pub latest_insight_at: Option<String>,
}

impl Default for Counts {
    fn default() -> Self {
        let zeros = |keys: &[&str]| keys.iter().map(|key| ((*key).to_owned(), 0)).collect();
        Self {
            total: 0,
            states: zeros(&[
                "live",
                "superseded",
                "invalidated",
                "inactive",
                "forgotten",
                "expired",
            ]),
            kinds: zeros(&[
                "note",
                "fact",
                "preference",
                "procedure",
                "event",
                "insight",
            ]),
            embedding: zeros(&["embedded", "pending", "failed"]),
            unconsolidated: 0,
            insights: 0,
            pinned: 0,
            never_used: 0,
            latest_memory_at: None,
            latest_insight_at: None,
        }
    }
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
struct CountGroup {
    scope: String,
    state: String,
    kind: String,
    embedding: Option<String>,
    count: i64,
    unconsolidated: i64,
    pinned: i64,
    never_used: i64,
    latest: String,
}

impl Counts {
    /// Adds a group. A forgotten memory counts only in `states.forgotten` (design D4); the
    /// latest times are not counts and still include it.
    fn add(&mut self, group: &CountGroup) {
        *self.states.entry(group.state.clone()).or_default() += group.count;
        let set_latest = |latest: &mut Option<String>| {
            if latest.as_ref().is_none_or(|date| group.latest > *date) {
                *latest = Some(group.latest.clone());
            }
        };
        set_latest(&mut self.latest_memory_at);
        if group.kind == "insight" {
            set_latest(&mut self.latest_insight_at);
        }
        if group.state == "forgotten" {
            return;
        }
        self.total += group.count;
        *self.kinds.entry(group.kind.clone()).or_default() += group.count;
        if let Some(state) = &group.embedding {
            *self.embedding.entry(state.clone()).or_default() += group.count;
        }
        self.unconsolidated += group.unconsolidated;
        self.pinned += group.pinned;
        self.never_used += group.never_used;
        if group.kind == "insight" {
            self.insights += group.count;
        }
    }

    /// Whether the scope holds no memory but forgotten ones.
    fn forgotten_only(&self) -> bool {
        self.states
            .iter()
            .all(|(state, count)| state == "forgotten" || *count == 0)
    }
}

pub(crate) async fn stats(
    server: &Server,
    request: super::StatsRequest,
) -> Result<super::StatsResult> {
    let selection = request
        .scope
        .as_ref()
        .map(|scope| ScopeSelection::new(server, std::slice::from_ref(scope), None, false))
        .transpose()?;
    stats_in(server, selection).await
}

/// Statistics over a validated scope selection, or every allowed scope without one.
pub(crate) async fn stats_in(
    server: &Server,
    selection: Option<ScopeSelection>,
) -> Result<super::StatsResult> {
    let policy = server.policy.clone();
    let embed = server.embed.clone();
    server
        .store
        .read(move |conn| stats_on(conn, &policy, selection, embed.as_deref()))
        .await
}

pub(crate) fn stats_on(
    conn: &Connection,
    policy: &ScopePolicy,
    selection: Option<ScopeSelection>,
    embed: Option<&crate::embed::EmbedClient>,
) -> Result<super::StatsResult> {
    let now = model::timestamp(model::now());
    let selected = selection.as_ref().map(|s| s.resolve(conn)).transpose()?;
    let mut stmt = conn.prepare("SELECT name FROM scopes")?;
    let mut scopes = stmt
        .query_map([], |r| r.get::<_, String>(0))?
        .map(|r| r.map(|name| (name, Counts::default())))
        .collect::<rusqlite::Result<std::collections::BTreeMap<_, _>>>()?;
    match &selected {
        Some(selected) => scopes.retain(|name, _| selected.binary_search(name).is_ok()),
        None => scopes.retain(|name, _| policy.allows(name)),
    }
    let mut counts = Counts::default();
    let local = embed.and_then(|client| {
        let file = client.settings.local_file.as_deref()?;
        Some((client.settings.model.as_str(), file))
    });
    let (repo, file) = local.unzip();
    // Failed local switches still report the preserved index. During preparation, count
    // retained rows only when the selected local artifact might keep that index.
    let local_failed = embed
        .and_then(|client| client.local_status())
        .is_some_and(|status| status.state == "failed");
    let mut stmt = conn.prepare("SELECT s.name, CASE WHEN m.status='live' AND m.expires_at <= ?1 THEN 'expired' ELSE m.status END AS effective_state,
            m.kind,CASE
              WHEN NOT EXISTS(SELECT 1 FROM meta WHERE key='embedding.replacement' AND value='true') THEN e.state
              WHEN m.status<>'live' OR m.expires_at<=?1 THEN NULL
              WHEN ?3 OR ((SELECT value FROM meta WHERE key='embedding.provider')='local'
                AND (SELECT value FROM meta WHERE key='embedding.model')=?4
                AND (SELECT value FROM meta WHERE key='embedding.file')=?5)
              THEN coalesce(e.state,'pending')
              ELSE 'pending' END AS embedding_state,count(*),sum(CASE WHEN m.kind <> 'insight' AND m.consolidated_at IS NULL AND m.status='live' AND (m.expires_at IS NULL OR m.expires_at>?1) THEN 1 ELSE 0 END),
            sum(m.pinned),sum(CASE WHEN m.access_count=0 AND m.use_count=0 THEN 1 ELSE 0 END),max(m.created_at)
            FROM memories m JOIN scopes s ON s.id=m.scope_id LEFT JOIN memory_embeddings e ON e.memory_id=m.id
              AND (SELECT value FROM meta WHERE key='embedding.enabled')='true'
            WHERE ?2 IS NULL OR s.name=?2 GROUP BY s.name,effective_state,m.kind,embedding_state")?;
    // A literal scope narrows the query; a pattern counts every scope, then keeps the selected.
    let literal = selection.as_ref().and_then(ScopeSelection::single_literal);
    let params = rusqlite::params![now, literal, local_failed, repo, file];
    for group in stmt.query_map(params, |r| {
        Ok(CountGroup {
            scope: r.get(0)?,
            state: r.get(1)?,
            kind: r.get(2)?,
            embedding: r.get(3)?,
            count: r.get(4)?,
            unconsolidated: r.get(5)?,
            pinned: r.get(6)?,
            never_used: r.get(7)?,
            latest: r.get(8)?,
        })
    })? {
        let group = group?;
        if let Some(scope_counts) = scopes.get_mut(&group.scope) {
            scope_counts.add(&group);
            counts.add(&group);
        }
    }
    // D5: a forgotten-only scope stays out of the per-scope map unless named literally; its
    // forgotten memories stay in the totals.
    let literals = selection
        .as_ref()
        .map(ScopeSelection::literals)
        .unwrap_or_default();
    scopes.retain(|name, scope_counts| !scope_counts.forgotten_only() || literals.contains(name));
    Ok(super::StatsResult { counts, scopes })
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct ScopesRequest {
    /// Only list scope names starting with this prefix.
    pub prefix: Option<String>,
    /// Also list scopes whose memories are all superseded, invalidated, expired or inactive.
    #[serde(default)]
    pub all: bool,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct ScopeInfo {
    pub scope: String,
    pub description: Option<String>,
    pub live: i64,
    pub updated_at: String,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct ScopesResult {
    pub scopes: Vec<ScopeInfo>,
}

pub(crate) async fn scopes(server: &Server, request: ScopesRequest) -> Result<ScopesResult> {
    let policy = server.policy.clone();
    server
        .store
        .read(move |conn| scopes_on(conn, &policy, request))
        .await
}

pub(crate) fn scopes_on(
    conn: &Connection,
    policy: &ScopePolicy,
    request: ScopesRequest,
) -> Result<ScopesResult> {
    let now = model::timestamp(model::now());
    let mut stmt = conn.prepare("SELECT s.name, count(m.id), s.updated_at, s.description FROM scopes s
            LEFT JOIN memories m ON m.scope_id=s.id AND m.status='live' AND (m.expires_at IS NULL OR m.expires_at>?1)
            WHERE (?2 IS NULL OR instr(s.name,?2)=1)
              AND EXISTS(SELECT 1 FROM memories f WHERE f.scope_id=s.id AND f.status<>'forgotten')
            GROUP BY s.id ORDER BY s.name")?;
    let mut scopes = stmt
        .query_map(rusqlite::params![now, request.prefix], |r| {
            Ok(ScopeInfo {
                scope: r.get(0)?,
                live: r.get(1)?,
                updated_at: r.get(2)?,
                description: r.get(3)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    // V0.6: scopes without a live memory are listed only with `all`.
    scopes.retain(|row| policy.allows(&row.scope) && (request.all || row.live > 0));
    Ok(ScopesResult { scopes })
}
