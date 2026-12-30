use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque},
    sync::Mutex,
};

pub(crate) mod semantic;
pub mod similar;

use chrono::{DateTime, Utc};
use rusqlite::{Connection, params_from_iter, types::Value as Sql};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    error::{Error, Result},
    model::{self, Kind, Memory},
    ops::{
        Metadata, Operation, Toolset,
        query::Narrow,
        read::{
            Conditions, Filters, Qualification, Warning, placeholders, read_meta, scope_warnings,
        },
    },
    server::{ScopePolicy, Server},
    store::records::{SELECT_MEMORY, Stored, enum_column},
    text::{extract_keywords, normalize_entity, normalize_term, stem_keywords},
    usage::Signal,
    vocab::Catalog,
};

#[derive(Debug, Clone, Copy, Deserialize, Serialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Weights {
    pub relevance: f64,
    pub importance: f64,
    pub activation: f64,
    pub pinned: f64,
}

impl Default for Weights {
    fn default() -> Self {
        Self {
            relevance: 0.70,
            importance: 0.15,
            activation: 0.10,
            pinned: 0.05,
        }
    }
}

impl Weights {
    pub(crate) fn validate(&self) -> Result<()> {
        if [
            self.relevance,
            self.importance,
            self.activation,
            self.pinned,
        ]
        .into_iter()
        .any(|w| !w.is_finite() || w < 0.0)
        {
            return Err(Error::config(
                "retrieval weights must be finite and nonnegative",
            ));
        }
        Ok(())
    }
}

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, clap::ValueEnum, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Keyword,
    Semantic,
    #[default]
    Hybrid,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct RecallRequest {
    /// Search text; empty returns recent memories.
    pub query: String,
    /// Scopes or patterns (`*`, `prefix*`) to search. Empty discovers across allowed scopes unless a default was supplied, in which case search it and global within policy.
    #[serde(default)]
    pub scopes: Vec<String>,
    #[serde(default, flatten)]
    pub filters: Filters,
    /// Also search expired, inactive, superseded, or invalidated memories.
    #[serde(default)]
    pub include: Vec<String>,
    /// Minimum importance score, from 0 to 1.
    pub min_importance: Option<f64>,
    /// Maximum results, from 1 to 100; defaults to 10.
    pub limit: Option<u32>,
    /// Include insights; defaults to true.
    pub include_insights: Option<bool>,
    /// Return full memory text as well as snippets.
    #[serde(default)]
    pub include_text: bool,
    /// Preview related memory IDs without expanding the ranked results.
    #[serde(default)]
    pub related: bool,
    /// Include the score breakdown without recording recall usage.
    #[serde(default)]
    pub explain: bool,
    /// Search mode; defaults to hybrid.
    #[serde(default)]
    pub mode: Mode,
    /// Override the session's default scope when scopes is empty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_scope: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct RecallResult {
    pub results: Vec<RecallMatch>,
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub degraded: Vec<Degraded>,
    /// The scopes searched, sorted, after defaults, patterns and the policy.
    pub searched_scopes: Vec<String>,
    pub warnings: Vec<Warning>,
}

/// The contributions to a result's score, which sum to it (design V0.4).
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, JsonSchema)]
pub struct Parts {
    pub keyword: f64,
    pub semantic: f64,
    pub structured: f64,
    pub importance: f64,
    pub activation: f64,
    pub pinned: f64,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct Degraded {
    pub signal: String,
    pub reason: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retry_after_ms: Option<u64>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct RecallMatch {
    #[serde(flatten)]
    pub memory: Memory,
    pub snippet: String,
    pub score: f64,
    pub matched_by: Vec<String>,
    pub parts: Parts,
    /// Present and true when this core reference's title needs a review marker.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outdated: Option<bool>,
    /// Visible relations in both directions (design D14).
    pub neighbours: crate::ops::graph::Neighbours,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub leads: Option<Vec<Lead>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub leads_truncated: Option<bool>,
    #[serde(flatten)]
    pub insight: Option<InsightSupport>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub explain: Option<Explanation>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct Lead {
    pub id: String,
    pub scope: String,
    #[serde(flatten)]
    pub reason: LeadReason,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "via", rename_all = "snake_case")]
pub enum LeadReason {
    Relation { relation: String, direction: String },
    Entity { entity: String },
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct InsightSupport {
    pub support: SupportStatus,
    pub derived_from: Vec<Source>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SupportStatus {
    Supported,
    NeedsReview,
    Unsupported,
}

impl SupportStatus {
    pub(crate) fn affected(self) -> bool {
        self != Self::Supported
    }

    fn warning(self, id: &str, excluded: bool) -> Warning {
        let status = match self {
            Self::Supported => "supported",
            Self::NeedsReview => "needs_review",
            Self::Unsupported => "unsupported",
        };
        let prefix = if excluded {
            "excluded insight"
        } else {
            "insight"
        };
        Warning {
            code: if excluded {
                "insight_excluded"
            } else {
                "insight_support"
            }
            .into(),
            message: format!("{prefix} {id}: {status}"),
            qualification: None,
            counts: Default::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct Source {
    pub id: String,
    pub state: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub captured_version: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<SupportReason>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SupportReason {
    Unavailable,
    UnknownBaseline,
    EvidenceEdited,
    AffectedInsight,
    Cycle,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct Rank {
    pub rank: Option<usize>,
    pub score: Option<f64>,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
pub struct SemanticRank {
    pub rank: Option<usize>,
    pub score: Option<f64>,
    pub similarity: Option<f64>,
    pub chunk: Option<usize>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct Explanation {
    pub keyword: Rank,
    pub semantic: SemanticRank,
    pub topics: Vec<String>,
    pub entities: Vec<String>,
    pub fused: f64,
    pub importance: f64,
    pub activation: Activation,
    pub pinned: f64,
    pub weights: Weights,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct Activation {
    pub value: f64,
    pub contribution: f64,
    pub uses: i64,
    pub last_use: String,
}

impl Operation for RecallRequest {
    type Output = RecallResult;
    const META: Metadata = Metadata {
        toolset: Toolset::Agent,
        ..read_meta("recall", &["recall"], "memory_recall")
    };
}

/// Read visibility ceiling, not a permission or a record property.
#[derive(
    Debug,
    Default,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Serialize,
    JsonSchema,
    clap::ValueEnum,
)]
#[serde(rename_all = "snake_case")]
pub enum Privacy {
    #[default]
    Normal,
    Private,
    Confidential,
}

impl Privacy {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Private => "private",
            Self::Confidential => "confidential",
        }
    }

    pub(crate) fn parse(value: &str) -> Option<Self> {
        match value {
            "normal" => Some(Self::Normal),
            "private" => Some(Self::Private),
            "confidential" => Some(Self::Confidential),
            _ => None,
        }
    }
}

// Derived enum decoding would also accept objects such as {"confidential":null}.
impl<'de> Deserialize<'de> for Privacy {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        let value = String::deserialize(deserializer)?;
        Self::parse(&value).ok_or_else(|| {
            serde::de::Error::unknown_variant(&value, &["normal", "private", "confidential"])
        })
    }
}

pub(crate) fn stored_privacy(conn: &Connection, scope: &str) -> Result<Privacy> {
    use rusqlite::OptionalExtension;
    let level: Option<String> = conn
        .query_row(
            "SELECT p.privacy FROM scope_privacy p JOIN scopes s ON s.id=p.scope_id WHERE s.name=?1",
            [scope],
            |row| row.get(0),
        )
        .optional()?;
    level.map_or(Ok(Privacy::Normal), |level| {
        Privacy::parse(&level)
            .ok_or_else(|| Error::new("internal_error", "invalid stored scope privacy"))
    })
}

/// Selection before record predicates. Count each omitted, allowed scope once; no names.
pub(crate) struct EligibleScopes {
    pub(crate) names: Vec<String>,
    pub(crate) omitted: BTreeMap<Privacy, usize>,
}

impl EligibleScopes {
    pub(crate) fn warning(&self) -> Option<Warning> {
        if self.omitted.is_empty() {
            return None;
        }
        let groups = self
            .omitted
            .iter()
            .map(|(level, count)| {
                let scopes = if *count == 1 { "scope" } else { "scopes" };
                format!("{count} {} {scopes}", level.as_str())
            })
            .collect::<Vec<_>>()
            .join(" and ");
        let options = self
            .omitted
            .keys()
            .map(|level| format!("privacy {}", level.as_str()))
            .collect::<Vec<_>>()
            .join(" or ");
        Some(Warning {
            code: "privacy".into(),
            message: format!("{groups} not searched. Use {options} only if the task needs them."),
            qualification: None,
            counts: self.omitted.clone(),
        })
    }
}

/// The scopes a read asked for, validated and checked against the access policy, before the
/// patterns among them are resolved against the store (design D1, D2).
///
/// Explicit literal scopes must all be allowed. Patterns (`*`, or a value ending in `*`) select
/// the existing scopes they match that the policy allows, and never fail with
/// `permission_denied`. Without explicit scopes, the implicit default set (the default scope,
/// plus `global` for recall and similar) keeps only the members the policy allows, and fails
/// with `permission_denied` only when it allows none of them (archived DEV-11). The default
/// scope is always literal.
#[derive(Clone)]
pub(crate) struct ScopeSelection {
    literals: Vec<String>,
    patterns: Vec<String>,
    policy: ScopePolicy,
    defaulted: bool,
    implicit_global: bool,
    privacy: Privacy,
}

impl ScopeSelection {
    pub(crate) fn new(
        server: &Server,
        requested: &[String],
        default_scope: Option<&str>,
        include_global: bool,
    ) -> Result<Self> {
        Self::from_request(
            server.policy.clone(),
            requested,
            default_scope.or(Some(&server.default_scope)),
            include_global,
        )
        .map(|selection| selection.with_privacy(server.default_privacy))
    }

    pub(crate) fn with_privacy(mut self, privacy: Privacy) -> Self {
        self.privacy = privacy;
        self
    }

    /// Select all allowed scopes without inheriting a default scope.
    pub(crate) fn broad(server: &Server) -> Self {
        Self {
            literals: Vec::new(),
            patterns: vec!["*".into()],
            policy: server.policy.clone(),
            defaulted: false,
            implicit_global: false,
            privacy: server.default_privacy,
        }
    }

    fn from_request(
        policy: ScopePolicy,
        requested: &[String],
        effective_default: Option<&str>,
        include_global: bool,
    ) -> Result<Self> {
        if requested.is_empty() {
            let Some(default) = effective_default else {
                return Ok(Self {
                    literals: Vec::new(),
                    patterns: vec!["*".into()],
                    policy,
                    defaulted: true,
                    implicit_global: false,
                    privacy: Privacy::Normal,
                });
            };
            model::validate_scope(default)?;
            let mut literals = vec![default.to_owned()];
            let implicit_global = include_global && default != "global";
            if implicit_global {
                literals.push("global".into());
            }
            literals.retain(|scope| policy.allows(scope));
            if literals.is_empty() {
                policy.check(default)?;
            }
            return Ok(Self {
                literals,
                patterns: Vec::new(),
                policy,
                defaulted: true,
                implicit_global,
                privacy: Privacy::Normal,
            });
        }
        let (patterns, literals): (Vec<_>, Vec<_>) = requested
            .iter()
            .cloned()
            .partition(|scope| model::is_scope_pattern(scope));
        for pattern in &patterns {
            model::validate_scope_pattern(pattern)?;
        }
        for scope in &literals {
            model::validate_scope(scope)?;
        }
        for scope in &literals {
            policy.check(scope)?;
        }
        Ok(Self {
            literals,
            patterns,
            policy,
            defaulted: false,
            implicit_global: false,
            privacy: Privacy::Normal,
        })
    }

    /// Only recall and context discover across allowed scopes when no default was supplied.
    pub(crate) fn for_retrieval(
        server: &Server,
        requested: &[String],
        default_scope: Option<&str>,
        include_global: bool,
    ) -> Result<Self> {
        let default = default_scope.or_else(|| {
            server
                .default_scope_supplied
                .then_some(server.default_scope.as_str())
        });
        Self::from_request(server.policy.clone(), requested, default, include_global)
            .map(|selection| selection.with_privacy(server.default_privacy))
    }

    /// One literal scope, checked against the policy; never a pattern, even with a trailing `*`.
    pub(crate) fn literal(server: &Server, scope: &str) -> Result<Self> {
        model::validate_scope(scope)?;
        server.policy.check(scope)?;
        Ok(Self {
            literals: vec![scope.to_owned()],
            patterns: Vec::new(),
            policy: server.policy.clone(),
            defaulted: false,
            implicit_global: false,
            privacy: server.default_privacy,
        })
    }

    /// Whether no scope was named, so the selection is the implicit default set.
    pub(crate) fn defaulted(&self) -> bool {
        self.defaulted
    }

    /// The scopes named literally (explicitly or as the default set).
    pub(crate) fn literals(&self) -> &[String] {
        &self.literals
    }

    /// The scope when the selection is exactly one literal scope.
    pub(crate) fn single_literal(&self) -> Option<&str> {
        match (self.literals.as_slice(), self.patterns.is_empty()) {
            ([scope], true) => Some(scope),
            _ => None,
        }
    }

    /// The selected scope names, sorted and deduplicated; possibly empty. Run it in the read
    /// transaction of the query so the pattern sees the same scopes as the query.
    pub(crate) fn resolve(&self, conn: &Connection) -> Result<Vec<String>> {
        // Existing callers stay unfiltered until they supply a snapshot level lookup.
        let resolved =
            self.resolve_eligible(conn, Privacy::Confidential, |_| Ok(Privacy::Normal))?;
        debug_assert!(resolved.omitted.is_empty());
        Ok(resolved.names)
    }

    pub(crate) fn eligible(&self, conn: &Connection) -> Result<EligibleScopes> {
        self.eligible_where(conn, |_| true)
    }

    pub(crate) fn eligible_where(
        &self,
        conn: &Connection,
        includes: impl Fn(&str) -> bool,
    ) -> Result<EligibleScopes> {
        self.filter_levels(self.resolve_names(conn)?, self.privacy, includes, |name| {
            stored_privacy(conn, name)
        })
    }

    /// Neighbour previews historically span scopes, but only deliberate selections grant exceptions.
    pub(crate) fn neighbours(&self, conn: &Connection) -> Result<(ScopePolicy, bool)> {
        if self.privacy == Privacy::Confidential {
            return Ok((self.policy.clone(), self.policy.restricted()));
        }
        let broad = Self {
            patterns: vec!["*".into()],
            ..self.clone()
        };
        let eligible = broad.eligible(conn)?;
        let filtered = !eligible.omitted.is_empty() || self.policy.restricted();
        let policy = if filtered {
            self.policy.intersect_literals(&eligible.names)
        } else {
            self.policy.clone()
        };
        Ok((policy, filtered))
    }

    /// Apply a level lookup from the same read snapshot, after policy and deduplication.
    pub(crate) fn resolve_eligible(
        &self,
        conn: &Connection,
        ceiling: Privacy,
        level: impl FnMut(&str) -> Result<Privacy>,
    ) -> Result<EligibleScopes> {
        self.filter_levels(self.resolve_names(conn)?, ceiling, |_| true, level)
    }

    fn filter_levels(
        &self,
        mut names: Vec<String>,
        ceiling: Privacy,
        includes: impl Fn(&str) -> bool,
        mut level: impl FnMut(&str) -> Result<Privacy>,
    ) -> Result<EligibleScopes> {
        names.retain(|name| includes(name));
        let mut omitted = BTreeMap::new();
        if ceiling != Privacy::Confidential {
            let mut selected = Vec::new();
            for name in names {
                let exact =
                    !(self.implicit_global && name == "global") && self.literals.contains(&name);
                if exact {
                    selected.push(name);
                    continue;
                }
                let stored = level(&name)?;
                if stored <= ceiling {
                    selected.push(name);
                } else {
                    *omitted.entry(stored).or_default() += 1;
                }
            }
            names = selected;
        }
        Ok(EligibleScopes { names, omitted })
    }

    fn resolve_names(&self, conn: &Connection) -> Result<Vec<String>> {
        let mut names = self.literals.clone();
        if !self.patterns.is_empty() {
            let mut stmt = conn.prepare_cached("SELECT name FROM scopes")?;
            for name in stmt.query_map([], |r| r.get::<_, String>(0))? {
                let name = name?;
                if self
                    .patterns
                    .iter()
                    .any(|pattern| model::scope_matches(pattern, &name))
                    && self.policy.allows(&name)
                {
                    names.push(name);
                }
            }
        }
        names.sort_unstable();
        names.dedup();
        Ok(names)
    }
}

/// Restricts `conditions` to the given scope names; an empty list selects nothing.
pub(crate) fn add_scopes(conditions: &mut Conditions, names: &[String]) {
    if names.is_empty() {
        conditions.add("0", []);
    } else {
        conditions.add(
            &format!("s.name IN ({})", placeholders(names.len())),
            names.iter().cloned().map(Sql::Text),
        );
    }
}

/// The recall conditions without the scope restriction, which `add_scopes` appends once the
/// selection is resolved.
fn conditions(
    request: &RecallRequest,
    now: &str,
    entities: Option<&[crate::store::entities::FilterMatch]>,
) -> Result<Conditions> {
    let mut conditions = Conditions::default();
    let mut filters = request.filters.clone();
    if entities.is_none() {
        // Preflight can validate the other predicates without resolving entities.
        filters.entities.clear();
    }
    conditions.filters(filters, entities.unwrap_or_default())?;
    let mut states =
        vec!["m.status='live' AND (m.expires_at IS NULL OR m.expires_at>?)".to_owned()];
    let mut state_values = vec![Sql::Text(now.into())];
    for state in &request.include {
        match state.as_str() {
            "expired" => {
                states.push("m.status='live' AND m.expires_at<=?".into());
                state_values.push(Sql::Text(now.into()));
            }
            "superseded" | "invalidated" | "inactive" => {
                states.push("m.status=?".into());
                state_values.push(Sql::Text(state.clone()));
            }
            _ => {
                return Err(Error::usage(
                    "include must name superseded, invalidated, inactive or expired",
                ));
            }
        }
    }
    conditions.add(&format!("({})", states.join(" OR ")), state_values);
    if request.include_insights == Some(false) {
        conditions.add("m.kind<>'insight'", []);
    }
    if let Some(min) = request.min_importance {
        if !(0.0..=1.0).contains(&min) {
            return Err(Error::usage("min_importance must be from 0 to 1"));
        }
        conditions.add("m.importance>=?", [Sql::Real(min)]);
    }
    Ok(conditions)
}

pub(crate) async fn recall(
    server: &Server,
    request: RecallRequest,
    no_touch: bool,
) -> Result<RecallResult> {
    let selection = ScopeSelection::for_retrieval(
        server,
        &request.scopes,
        request.default_scope.as_deref(),
        true,
    )?;
    recall_in_scopes(server, request, no_touch, selection).await
}

/// Recall in an already validated scope selection; `request.scopes` and
/// `request.default_scope` are ignored. The MCP prompts use it to search one literal scope.
pub(crate) async fn recall_in_scopes(
    server: &Server,
    request: RecallRequest,
    no_touch: bool,
    selection: ScopeSelection,
) -> Result<RecallResult> {
    recall_narrowed(server, request, no_touch, selection, Narrow::default()).await
}

/// Recall among the records `narrow` leaves. Without a narrowing it is recall itself.
pub(crate) async fn recall_narrowed(
    server: &Server,
    request: RecallRequest,
    no_touch: bool,
    selection: ScopeSelection,
    narrow: Narrow,
) -> Result<RecallResult> {
    let limit = recall_limit(&request)?;
    let touch = !no_touch && !request.explain;
    let (page, degraded, searched_scopes, warnings) =
        search_in_scopes(server, request, selection, SearchFor::Recall(limit), narrow).await?;
    let SearchPage::Recall(results) = page else {
        unreachable!("recall search returns a recall page");
    };
    if touch {
        server.usage.record(
            results.iter().map(|item| item.memory.id.as_str()),
            Signal::Recall,
        );
    }
    Ok(RecallResult {
        results,
        degraded,
        searched_scopes,
        warnings,
    })
}

pub(crate) fn recall_limit(request: &RecallRequest) -> Result<usize> {
    let limit = request.limit.unwrap_or(10) as usize;
    if !(1..=100).contains(&limit) {
        return Err(Error::usage("limit must be from 1 to 100"));
    }
    Ok(limit)
}

#[derive(Clone, Copy)]
enum SearchFor {
    Recall(usize),
    Briefing(usize),
}

enum SearchPage {
    Recall(Vec<RecallMatch>),
    Briefing(ContextResult),
}

type SearchResult = (SearchPage, Vec<Degraded>, Vec<String>, Vec<Warning>);

#[derive(Default)]
pub(crate) struct SearchEmbedding {
    vector: Option<semantic::Query>,
    degraded: Vec<Degraded>,
}

async fn search_in_scopes(
    server: &Server,
    request: RecallRequest,
    selection: ScopeSelection,
    purpose: SearchFor,
    narrow: Narrow,
) -> Result<SearchResult> {
    let embedding = search_embedding(server, &request, None).await?;
    let scoped = server.scoped(false, None, None);
    server
        .store
        .read(move |conn| {
            let tx = conn.unchecked_transaction()?;
            search_on(&scoped, &tx, request, selection, purpose, narrow, embedding)
        })
        .await
}

const LEXICAL_BM25: &str = "bm25(memories_fts,10,1,4,4,0.5)";

// A read connection is query-only. If it contains out-of-scope documents, score on a
// disposable index populated from the very same snapshot instead of writing to it.
// Different selections share an index whenever they withhold the same scopes.
#[derive(Default)]
pub(crate) struct LexicalCache(Mutex<VecDeque<(Vec<i64>, LexicalCorpus)>>);

const LEXICAL_CACHE_CAPACITY: usize = 4;

struct LexicalCorpus {
    index: Connection,
    documents: HashMap<i64, [String; 5]>,
}

impl LexicalCorpus {
    fn new(snapshot: &Connection) -> Result<Self> {
        let index = Connection::open_in_memory()?;
        let schema: String = snapshot.query_row(
            "SELECT sql FROM sqlite_schema WHERE name='memories_fts'",
            [],
            |r| r.get(0),
        )?;
        index.execute_batch(&schema)?;
        Ok(Self {
            index,
            documents: HashMap::new(),
        })
    }

    fn scores(&mut self, snapshot: &Connection, withheld: &[i64], query: &str) -> Result<String> {
        use crate::store::records::{insert_fts_document, json_column};
        use rusqlite::types::ValueRef;

        let contents = self.index.transaction()?;
        let mut read = snapshot.prepare_cached(
            "SELECT m.id,m.summary,coalesce(m.rendered_text,m.text),m.topics_json,m.entities_json,m.source
             FROM memories_fts f CROSS JOIN memories m ON m.id=f.rowid
             WHERE m.scope_id NOT IN (SELECT value FROM json_each(?))",
        )?;
        let mut rows = read.query([serde_json::json!(withheld).to_string()])?;
        let mut seen = HashSet::with_capacity(self.documents.len());
        // Compare exact inputs from this snapshot, not version/timestamp counters: an older
        // reader can arrive after a newer one, and import can replace a row at the same version.
        // This scans the visible inputs but only tokenizes and writes changed documents.
        let mut delete = contents.prepare_cached("DELETE FROM memories_fts WHERE rowid=?")?;
        while let Some(row) = rows.next()? {
            let id = row.get(0)?;
            seen.insert(id);
            if let Some(previous) = self.documents.get(&id) {
                let mut same = true;
                for (i, column) in previous.iter().enumerate() {
                    if row.get_ref(i + 1)? != ValueRef::Text(column.as_bytes()) {
                        same = false;
                        break;
                    }
                }
                if same {
                    continue;
                }
                delete.execute([id])?;
            }
            let columns: [String; 5] = [
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
                row.get(5)?,
            ];
            let topics: Vec<String> = json_column(row, 3)?;
            let entities: Vec<String> = json_column(row, 4)?;
            insert_fts_document(
                &contents,
                id,
                [
                    &columns[0],
                    &columns[1],
                    &topics.join(" "),
                    &entities.join(" "),
                    &columns[4],
                ],
            )?;
            self.documents.insert(id, columns);
        }
        for id in self.documents.keys().filter(|id| !seen.contains(id)) {
            delete.execute([id])?;
        }
        self.documents.retain(|id, _| seen.contains(id));
        drop(delete);
        contents.commit()?;

        let mut ranked = self.index.prepare_cached(&format!(
            "SELECT rowid,{LEXICAL_BM25} FROM memories_fts WHERE memories_fts MATCH ?"
        ))?;
        let scores = ranked
            // Use exact bits across connections. More-negative BM25 scores have larger signed bits.
            .query_map([query], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, f64>(1)?.to_bits() as i64))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(serde_json::json!(scores).to_string())
    }
}

fn scoped_lexical_scores(
    cache: &LexicalCache,
    snapshot: &Connection,
    visibility: &ScopePolicy,
    query: &str,
) -> Result<Option<String>> {
    if !visibility.restricted() {
        return Ok(None);
    }
    let mut stmt = snapshot.prepare_cached("SELECT id,name FROM scopes ORDER BY id")?;
    let mut rows = stmt.query([])?;
    let mut withheld = Vec::new();
    while let Some(row) = rows.next()? {
        if !visibility.allows(&row.get::<_, String>(1)?) {
            withheld.push(row.get(0)?);
        }
    }
    if withheld.is_empty() {
        return Ok(None);
    }
    // Lua can search from the writer transaction. Never publish its uncommitted inputs.
    if !snapshot.is_readonly("main")? {
        return LexicalCorpus::new(snapshot)?
            .scores(snapshot, &withheld, query)
            .map(Some);
    }
    let mut entries = cache.0.lock().unwrap_or_else(|poisoned| {
        // A panic can leave document maps out of sync with their disposable indexes.
        let mut entries = poisoned.into_inner();
        entries.clear();
        cache.0.clear_poison();
        entries
    });
    let mut corpus = match entries.iter().position(|(key, _)| *key == withheld) {
        Some(i) => entries.remove(i).unwrap().1,
        None => LexicalCorpus::new(snapshot)?,
    };
    // Keep synchronization and MATCH together. If synchronization fails, discard the entry.
    let scores = corpus.scores(snapshot, &withheld, query)?;
    if entries.len() == LEXICAL_CACHE_CAPACITY {
        entries.pop_back();
    }
    entries.push_front((withheld, corpus));
    Ok(Some(scores))
}

fn search_on(
    server: &Server,
    tx: &Connection,
    request: RecallRequest,
    selection: ScopeSelection,
    purpose: SearchFor,
    narrow: Narrow,
    embedding: SearchEmbedding,
) -> Result<SearchResult> {
    let instant = model::now();
    let now = model::timestamp(instant);
    let entity_filter = if request.filters.entities.is_empty() {
        Vec::new()
    } else {
        crate::store::entities::filter_matches(tx, &request.filters.entities)?
    };
    let mut conditions = conditions(&request, &now, Some(&entity_filter))?;
    let policy = &server.policy;
    let query_text = request.query.clone();
    let mode = request.mode;
    let (keywords, language) = extract_keywords(&request.query);
    let terms = keywords
        .iter()
        .map(|word| normalize_term(word))
        .collect::<BTreeSet<_>>();
    // D4: entity rows are lowercased, never stemmed; the keywords are already lowercase.
    let entity_terms = keywords
        .iter()
        .map(|word| normalize_entity(word))
        .collect::<BTreeSet<_>>();
    let stems = stem_keywords(&keywords, &language);
    let fts_terms = keywords
        .iter()
        .chain(&stems)
        .filter(|word| word.chars().any(char::is_alphanumeric))
        .cloned()
        .collect::<BTreeSet<_>>();
    // D9: only a blank query falls back to recent memories; a non-blank query whose keywords
    // are all stop words has no keyword candidates.
    let recent = mode != Mode::Semantic && request.query.trim().is_empty();
    let SearchEmbedding {
        vector,
        mut degraded,
    } = embedding;
    let run = || -> Result<_> {
        let chunk_chars = server.embed.as_ref().map(|e| e.settings.chunk_chars);
        let weights = server.retrieval_weights;
        let count_recall = server.recall_counts_as_use;
        let literals = literal_tokens(&request.query);
        // The structured signal runs on both query terms and entity filter matches.
        let structured =
            mode != Mode::Semantic && !recent && (!terms.is_empty() || !entity_filter.is_empty());
        let lexical_share = if vector.is_some() { 0.70 } else { 1.0 };
        let mut groups = std::collections::BTreeMap::<_, BTreeSet<_>>::new();
        // Group variants so one query concept cannot earn credit twice for its word and stem.
        for (word, stem) in keywords.iter().zip(&stems) {
            if stem.chars().any(char::is_alphanumeric) {
                groups.entry(stem).or_default().extend([word, stem]);
            }
        }
        let groups = groups.into_values().map(fts_query).collect::<Vec<_>>();
        let eligible = selection.eligible(tx)?;
        let mut warnings = scope_warnings(tx, &selection, &eligible.names, &now)?;
        warnings.extend(eligible.warning());
        let scope_names = eligible.names;
        let (visible, filtered) = selection.neighbours(tx)?;
        let mut support = SupportReader::new(tx, &visible, &now).reject_unknown_sources(filtered);
        add_scopes(&mut conditions, &scope_names);
        narrow.apply(tx, policy, &scope_names, &mut conditions)?;
        let (limit, lexical_ceiling) = match purpose {
            SearchFor::Recall(limit) => (limit, (limit * 4).max(40) as i64),
            SearchFor::Briefing(_) => (0, -1),
        };
        let mut candidates = HashMap::<i64, Signals>::new();
        let base = conditions.where_sql();
        if mode != Mode::Semantic && !fts_terms.is_empty() && !scope_names.is_empty() {
            let query = fts_query(&fts_terms);
            let scoped_scores =
                scoped_lexical_scores(&server.store.lexical_cache, tx, &visible, &query)?;
            let (score, hits) = if scoped_scores.is_some() {
                (
                    "j.value->>1",
                    "json_each(?) j JOIN memories m ON m.id=j.value->>0",
                )
            } else {
                (
                    LEXICAL_BM25,
                    "memories_fts JOIN memories m ON m.id=memories_fts.rowid",
                )
            };
            let scoped = scoped_scores.is_some();
            let (matching, direction) = if scoped {
                ("", "DESC")
            } else {
                ("memories_fts MATCH ? AND", "ASC")
            };
            // Apply the scoring coverage before the candidate cut, not only after BM25.
            let literal_count = if literals.is_empty() {
                "0".to_owned()
            } else {
                vec!["(instr(lower(m.summary),?)>0 OR instr(lower(COALESCE(m.rendered_text,m.text)),?)>0)"; literals.len()].join("+")
            };
            let sql = format!("WITH coverage AS MATERIALIZED (
                  SELECT memories_fts.rowid AS id, count(*) AS matched
                  FROM json_each(?) g CROSS JOIN memories_fts WHERE memories_fts MATCH g.value
                  GROUP BY memories_fts.rowid
                ), hits AS (
                  SELECT m.id, {score} AS score,
                    {literal_count} AS literals, coalesce(coverage.matched,0) AS matched, m.created_at, m.public_id
                  FROM {hits} JOIN scopes s ON s.id=m.scope_id
                  LEFT JOIN coverage ON coverage.id=m.id WHERE {matching} {base}
                ), best AS (
                  SELECT * FROM hits ORDER BY (matched + 2*literals) DESC, literals DESC,
                    score {direction}, created_at DESC, public_id DESC LIMIT ?
                ) SELECT id,score,literals,matched FROM best ORDER BY literals DESC, score {direction}, created_at DESC, public_id DESC");
            let args = [Sql::Text(serde_json::json!(groups).to_string())]
                .into_iter()
                .chain(
                    literals
                        .iter()
                        .flat_map(|token| [Sql::Text(token.clone()), Sql::Text(token.clone())]),
                )
                .chain([Sql::Text(scoped_scores.unwrap_or(query))])
                .chain(conditions.values.iter().cloned())
                .chain([Sql::Integer(lexical_ceiling)]);
            let mut stmt = tx.prepare(&sql)?;
            let rows = stmt.query_map(params_from_iter(args), |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    if scoped {
                        f64::from_bits(row.get::<_, i64>(1)? as u64)
                    } else {
                        row.get::<_, f64>(1)?
                    },
                    row.get::<_, i64>(2)?,
                    row.get::<_, i64>(3)?,
                ))
            })?;
            for (index, row) in rows.enumerate() {
                let (id, score, exact, matches) = row?;
                let coverage = (matches + 2 * exact) as f64
                    / (groups.len() + 2 * literals.len()).max(1) as f64;
                candidates.entry(id).or_default().keyword =
                    Some((index + 1, score, coverage * coverage));
            }
        }
        // memory-graph: entities named in the query (key, alias, or key without its type) feed
        // the entity signal through `memory_entities`, whatever the FTS tokenizer splits.
        let mut recognised = if mode != Mode::Semantic && !terms.is_empty() {
            crate::store::entities::recognise(tx, &query_text, &visible)?
        } else {
            Default::default()
        };
        // D14: the entity filter feeds the structured signal through the same match.
        let mut entity_terms = entity_terms;
        for filter in entity_filter.iter().filter(|_| mode != Mode::Semantic) {
            if let (Some(id), Some(key)) = (filter.entity, &filter.key) {
                recognised.insert(id, key.clone());
            }
            entity_terms.extend(filter.lower.iter().cloned());
        }
        let mut mentions = HashMap::<String, Vec<String>>::new();
        if !recognised.is_empty() {
            let ids = recognised
                .keys()
                .copied()
                .map(Sql::Integer)
                .collect::<Vec<_>>();
            let mut stmt = tx.prepare(&format!(
                "SELECT m.public_id, me.entity_id FROM memory_entities me
                JOIN memories m ON m.id=me.memory_id WHERE me.entity_id IN ({})",
                placeholders(ids.len())
            ))?;
            for row in stmt.query_map(params_from_iter(ids), |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
            })? {
                let (memory, entity) = row?;
                mentions
                    .entry(memory)
                    .or_default()
                    .push(recognised[&entity].clone());
            }
        }
        // Never runs for the recent fallback of a blank query.
        if structured {
            let mentioned = if recognised.is_empty() {
                String::new()
            } else {
                format!("UNION ALL SELECT m.id AS id, 'entity:' || lower(e.type || ':' || e.key) AS k
                    FROM memory_entities me JOIN entities e ON e.id=me.entity_id JOIN memories m ON m.id=me.memory_id
                    JOIN scopes s ON s.id=m.scope_id WHERE me.entity_id IN ({}) AND {base}", placeholders(recognised.len()))
            };
            let sql = format!("SELECT m.id, count(DISTINCT x.k) AS matches FROM (
                SELECT m.id AS id, t.field || ':' || t.normalized AS k
                FROM memory_terms t JOIN memories m ON m.id=t.memory_id JOIN scopes s ON s.id=m.scope_id
                WHERE ((t.field='topic' AND t.normalized IN ({})) OR (t.field='entity' AND t.normalized IN ({}))) AND {base}
                {mentioned}) x JOIN memories m ON m.id=x.id GROUP BY m.id
                ORDER BY matches DESC, m.created_at DESC, m.public_id DESC LIMIT ?", placeholders(terms.len()), placeholders(entity_terms.len()));
            let mut stmt = tx.prepare(&sql)?;
            let mut args = terms
                .iter()
                .chain(&entity_terms)
                .cloned()
                .map(Sql::Text)
                .chain(conditions.values.iter().cloned())
                .collect::<Vec<_>>();
            if !recognised.is_empty() {
                args.extend(recognised.keys().copied().map(Sql::Integer));
                args.extend(conditions.values.iter().cloned());
            }
            args.push(Sql::Integer(lexical_ceiling));
            for row in stmt.query_map(params_from_iter(args), |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))
            })? {
                let (id, matches) = row?;
                candidates.entry(id).or_default().structured = matches;
            }
        }
        if let Some(vector) = vector {
            let hits = match purpose {
                SearchFor::Recall(_) => semantic::nearest(
                    tx,
                    &vector,
                    &scope_names,
                    &conditions,
                    lexical_ceiling as usize,
                )?,
                SearchFor::Briefing(_) => semantic::briefing_hits(tx, &vector, &conditions)?,
            };
            for (index, hit) in hits.into_iter().enumerate() {
                if mode == Mode::Semantic || hit.similarity > 0.0 {
                    let id = hit.id;
                    candidates.entry(id).or_default().semantic = Some((index + 1, hit));
                }
            }
        }
        let reembedding = mode != Mode::Keyword
            && !recent
            && chunk_chars.is_some()
            && crate::embed::worker::meta(tx, "embedding.reembedding")?.as_deref() == Some("true");
        let reembedding = if reembedding {
            let mut stmt = tx.prepare(&format!("SELECT EXISTS(SELECT 1 FROM memory_embeddings e
                JOIN memories m ON m.id=e.memory_id JOIN scopes s ON s.id=m.scope_id WHERE e.state='pending' AND {base})"))?;
            stmt.query_row(params_from_iter(conditions.values.iter()), |r| {
                r.get::<_, bool>(0)
            })?
        } else {
            false
        };
        let (sql, args) = if recent {
            let sql = format!(
                "{SELECT_MEMORY} WHERE {base} ORDER BY m.created_at DESC, m.public_id DESC LIMIT ?"
            );
            (
                sql,
                conditions
                    .values
                    .iter()
                    .cloned()
                    .chain([Sql::Integer(limit as i64)])
                    .collect::<Vec<_>>(),
            )
        } else {
            // A briefing can consider more candidates than SQLite permits bound parameters.
            let ids = serde_json::json!(candidates.keys().copied().collect::<Vec<_>>()).to_string();
            (
                format!("{SELECT_MEMORY} WHERE m.id IN (SELECT value FROM json_each(?))"),
                vec![Sql::Text(ids)],
            )
        };
        let mut stmt = tx.prepare(&sql)?;
        let mut ranked = Vec::new();
        for row in stmt.query_map(params_from_iter(args), |r| {
            Ok((r.get::<_, i64>(0)?, Stored::from_row(r, &now)?.memory))
        })? {
            let (id, memory) = row?;
            let signals = candidates.remove(&id).unwrap_or_default();
            let cosine = signals
                .semantic
                .as_ref()
                .map_or(0.0, |(_, hit)| hit.similarity);
            let keyword = signals.keyword.map_or(0.0, |(_, _, strength)| strength);
            let structured = if signals.structured == 0 {
                0.0
            } else {
                (0.6 + 0.1 * (signals.structured - 1) as f64).min(1.0)
            };
            let (keyword, structured, semantic) = (
                lexical_share * keyword,
                lexical_share * (1.0 - keyword) * structured,
                (1.0 - lexical_share) * cosine.clamp(0.0, 1.0).powi(2),
            );
            let relevance = if mode == Mode::Semantic {
                cosine
            } else {
                keyword + structured + semantic
            };
            let activation = activation(&memory, instant, count_recall);
            let parts = if mode == Mode::Semantic {
                Parts {
                    semantic: cosine,
                    ..Parts::default()
                }
            } else {
                // Weak evidence cannot gain a large score solely from a pin or other preference.
                let preference = if recent { 1.0 } else { relevance };
                Parts {
                    keyword: weights.relevance * keyword,
                    semantic: weights.relevance * semantic,
                    structured: weights.relevance * structured,
                    importance: preference * weights.importance * memory.importance,
                    activation: preference * weights.activation * activation.value,
                    pinned: preference * weights.pinned * f64::from(memory.pinned),
                }
            };
            let score = parts.sum();
            let insight = support.read(&memory)?;
            if matches!(purpose, SearchFor::Briefing(_))
                && let Some(details) = &insight
                && details.support.affected()
            {
                warnings.push(details.support.warning(&memory.id, true));
                continue;
            }
            ranked.push((
                memory, signals, score, relevance, activation, parts, insight,
            ));
        }
        if !recent {
            let affected = |evidence: &Option<InsightSupport>| {
                evidence.as_ref().is_some_and(|s| s.support.affected())
            };
            // Make an affected insight rank below every equally relevant sound candidate,
            // without replacing the evidence score shown in the response.
            let mut sound = HashMap::<u64, f64>::new();
            for (_, _, score, relevance, _, _, evidence) in &ranked {
                if !affected(evidence) {
                    sound
                        .entry(relevance.to_bits())
                        .and_modify(|min| *min = min.min(*score))
                        .or_insert(*score);
                }
            }
            ranked.sort_by(|a, b| {
                let a_affected = affected(&a.6);
                let b_affected = affected(&b.6);
                let key = |score: f64, relevance: f64, affected: bool| {
                    if affected {
                        score.min(*sound.get(&relevance.to_bits()).unwrap_or(&score))
                    } else {
                        score
                    }
                };
                key(b.2, b.3, b_affected)
                    .total_cmp(&key(a.2, a.3, a_affected))
                    .then_with(|| a_affected.cmp(&b_affected))
                    .then_with(|| b.2.total_cmp(&a.2))
                    .then_with(|| recency(&a.0, &b.0))
            });
        }
        let has_core_reference = Catalog::load(tx)?.has_core_reference();
        if let SearchFor::Briefing(budget) = purpose {
            let mut result = ContextResult::from_ranked(
                ranked.into_iter().map(|item| item.0),
                budget,
                has_core_reference,
            );
            let hits = result
                .items
                .iter()
                .map(|item| item.id.clone())
                .collect::<Vec<_>>();
            let hits = hits.iter().map(String::as_str).collect::<Vec<_>>();
            qualifications(
                &mut support,
                &conditions,
                &scope_names,
                &hits,
                &mut warnings,
                Some((&mut result, budget, has_core_reference)),
            )?;
            return Ok((
                SearchPage::Briefing(result),
                reembedding,
                scope_names,
                warnings,
            ));
        }
        ranked.truncate(limit);
        let page = ranked
            .iter()
            .map(|item| item.0.id.as_str())
            .collect::<Vec<_>>();
        let mut neighbours = crate::ops::graph::neighbours(tx, &visible, &now, &page)?;
        let eligible_hits = ranked
            .iter()
            .filter(|item| {
                item.0.state == "live" && !item.6.as_ref().is_some_and(|s| s.support.affected())
            })
            .map(|item| item.0.id.as_str())
            .collect::<Vec<_>>();
        qualifications(
            &mut support,
            &conditions,
            &scope_names,
            &eligible_hits,
            &mut warnings,
            None,
        )?;
        let mut leads = if request.related {
            related_leads(&mut support, &conditions, &scope_names, &eligible_hits)?
        } else {
            HashMap::new()
        };
        ranked
            .into_iter()
            .map(
                |(mut memory, signals, score, relevance, mut activation, parts, insight)| {
                    let mut matched_by = Vec::new();
                    if signals.keyword.is_some() {
                        matched_by.push("keyword".into());
                    }
                    if signals.semantic.is_some() {
                        matched_by.push("semantic".into());
                    }
                    let matched = |values: &[String],
                                   terms: &BTreeSet<String>,
                                   normalize: fn(&str) -> String|
                     -> Vec<String> {
                        values
                            .iter()
                            .filter(|value| terms.contains(&normalize(value)))
                            .cloned()
                            .collect()
                    };
                    let topics = if mode == Mode::Semantic {
                        Vec::new()
                    } else {
                        matched(&memory.topics, &terms, normalize_term)
                    };
                    let mut entities = if mode == Mode::Semantic {
                        Vec::new()
                    } else {
                        matched(&memory.entities, &entity_terms, normalize_entity)
                    };
                    for key in mentions.get(&memory.id).into_iter().flatten() {
                        if !entities.contains(key) {
                            entities.push(key.clone());
                        }
                    }
                    if signals.structured > 0 && !topics.is_empty() {
                        matched_by.push("topic".into());
                    }
                    if signals.structured > 0 && !entities.is_empty() {
                        matched_by.push("entity".into());
                    }
                    let snippet_text = if let Some((_, hit)) = &signals.semantic
                        && signals.keyword.is_none()
                    {
                        let size: Option<i64> = tx.query_row(
                            "SELECT chunk_chars FROM memory_embeddings WHERE memory_id=?1",
                            [hit.id],
                            |r| r.get(0),
                        )?;
                        let body = memory.rendered_text.as_deref().unwrap_or(&memory.text);
                        crate::embed::chunk(
                            body,
                            size.map(|n| n as usize).or(chunk_chars).unwrap_or(1500),
                        )
                        .parts
                        .get(hit.chunk)
                        .copied()
                        .unwrap_or(body)
                    } else {
                        memory.rendered_text.as_deref().unwrap_or(&memory.text)
                    };
                    let snippet = snippet(snippet_text, &fts_terms);
                    if let Some(details) = &insight
                        && details.support.affected()
                    {
                        warnings.push(details.support.warning(&memory.id, false));
                    }
                    if !request.include_text {
                        memory.text.clear();
                    }
                    activation.contribution = parts.activation;
                    let explain = request.explain.then(|| Explanation {
                        keyword: Rank {
                            rank: signals.keyword.map(|s| s.0),
                            score: signals.keyword.map(|s| s.1),
                        },
                        semantic: SemanticRank {
                            rank: signals.semantic.as_ref().map(|s| s.0),
                            score: signals.semantic.as_ref().map(|s| s.1.similarity),
                            similarity: signals.semantic.as_ref().map(|s| s.1.similarity),
                            chunk: signals.semantic.as_ref().map(|s| s.1.chunk),
                        },
                        topics,
                        entities,
                        fused: relevance,
                        importance: parts.importance,
                        activation,
                        pinned: parts.pinned,
                        weights,
                    });
                    crate::ops::typed_write::revalidate(tx, &mut memory)?;
                    let neighbours = neighbours.remove(&memory.id).unwrap_or_default();
                    let (preview, truncated) = leads.remove(&memory.id).unwrap_or_default();
                    Ok(RecallMatch {
                        outdated: model::reference_needs_review(&memory, has_core_reference)
                            .then_some(true),
                        memory,
                        snippet,
                        score,
                        matched_by,
                        parts,
                        neighbours,
                        insight,
                        explain,
                        leads: request.related.then_some(preview),
                        leads_truncated: request.related.then_some(truncated),
                    })
                },
            )
            .collect::<Result<Vec<_>>>()
            .map(|results| {
                (
                    SearchPage::Recall(results),
                    reembedding,
                    scope_names,
                    warnings,
                )
            })
    };
    let (page, reembedding, searched_scopes, warnings) = run()?;
    if reembedding {
        degraded.push(Degraded {
            signal: "semantic".into(),
            reason: "reembedding".into(),
            message: None,
            retry_after_ms: None,
        });
    }
    Ok((page, degraded, searched_scopes, warnings))
}

pub(crate) async fn search_embedding(
    server: &Server,
    request: &RecallRequest,
    index: Option<semantic::Index>,
) -> Result<SearchEmbedding> {
    let mode = request.mode;
    let recent = mode != Mode::Semantic && request.query.trim().is_empty();
    let mut degraded = Vec::new();
    let vector = if !recent && mode != Mode::Keyword {
        conditions(request, &model::timestamp(model::now()), None)?;
        match semantic::query_with_index(server, &request.query, index).await? {
            Ok(vector) => Some(vector),
            Err(failure) if mode == Mode::Semantic => {
                return Err(Error::new("embedding_unavailable", failure.message)
                    .with_details(serde_json::json!({"reason":failure.code})));
            }
            Err(failure) => {
                let reason = match failure.code {
                    "not_configured" | "endpoint_timeout" | "circuit_open" => failure.code,
                    _ => "endpoint_unavailable",
                };
                degraded.push(Degraded {
                    signal: "semantic".into(),
                    reason: reason.into(),
                    message: (reason == "endpoint_timeout").then_some(failure.message),
                    retry_after_ms: if reason == "circuit_open" {
                        failure
                            .retry_after
                            .map(|delay| delay.as_nanos().div_ceil(1_000_000) as u64)
                    } else {
                        None
                    },
                });
                None
            }
        }
    } else {
        None
    };
    Ok(SearchEmbedding { vector, degraded })
}

type LeadPreviews = HashMap<String, (Vec<Lead>, bool)>;

fn related_leads(
    support: &mut SupportReader<'_>,
    conditions: &Conditions,
    scopes: &[String],
    hits: &[&str],
) -> Result<LeadPreviews> {
    let mut previews = LeadPreviews::new();
    visit_relationships(support, conditions, scopes, hits, true, |row, support| {
        let hit: String = row.get(0)?;
        let id: String = row.get(1)?;
        let (leads, truncated) = previews.entry(hit).or_default();
        if *truncated
            || leads.iter().any(|lead| lead.id == id)
            || !relationship_supported(row, support, &id)?
        {
            return Ok(());
        }
        if leads.len() == crate::ops::graph::FIRST_NEIGHBOURS {
            *truncated = true;
            return Ok(());
        }
        let reason = if let Some(relation) = row.get(3)? {
            LeadReason::Relation {
                relation,
                direction: row.get(4)?,
            }
        } else {
            LeadReason::Entity {
                entity: row.get(5)?,
            }
        };
        leads.push(Lead {
            id,
            scope: row.get(2)?,
            reason,
        });
        Ok(())
    })?;
    Ok(previews)
}

fn qualifications(
    support: &mut SupportReader<'_>,
    conditions: &Conditions,
    scopes: &[String],
    hits: &[&str],
    warnings: &mut Vec<Warning>,
    mut briefing: Option<(&mut ContextResult, usize, bool)>,
) -> Result<()> {
    let mut seen = HashSet::new();
    let mut cited = hits
        .iter()
        .map(|id| (*id).to_owned())
        .collect::<HashSet<_>>();
    visit_relationships(support, conditions, scopes, hits, false, |row, support| {
        let hit: String = row.get(0)?;
        let id: String = row.get(1)?;
        if !relationship_supported(row, support, &id)? {
            return Ok(());
        }
        let relation: String = row.get(3)?;
        let (from, to) = if row.get::<_, String>(4)? == "out" {
            (hit, id.clone())
        } else {
            (id.clone(), hit)
        };
        let qualification = Qualification { from, to, relation };
        if seen.insert(qualification.clone()) {
            let Qualification { from, to, relation } = &qualification;
            let explanation = if relation == "elaborates" {
                "partial qualification, not a replacement"
            } else {
                "review both claims"
            };
            warnings.push(Warning {
                code: "relationship_qualification".into(),
                message: format!("{from} {relation} {to} ({explanation})"),
                qualification: Some(qualification),
                counts: Default::default(),
            });
        }
        if let Some((result, budget, has_core_reference)) = &mut briefing
            && cited.insert(id.clone())
        {
            result.append_item(
                ContextItem {
                    section: "qualification".into(),
                    id,
                    scope: row.get(2)?,
                    kind: enum_column(row, "kind")?.expect("memory kind is not null"),
                    summary: row.get("summary")?,
                    outdated: *has_core_reference && row.get::<_, bool>("outdated")?,
                },
                *budget,
            );
        }
        Ok(())
    })
}

fn visit_relationships(
    support: &mut SupportReader<'_>,
    conditions: &Conditions,
    scopes: &[String],
    hits: &[&str],
    include_mentions: bool,
    mut visit: impl FnMut(&rusqlite::Row<'_>, &mut SupportReader<'_>) -> Result<()>,
) -> Result<()> {
    if hits.is_empty() {
        return Ok(());
    }
    let edge = |near: &str, far: &str, direction: &str| {
        let filter = if include_mentions {
            ""
        } else if direction == "out" {
            "WHERE r.relation='contradicts'"
        } else {
            "WHERE r.relation IN ('elaborates','contradicts')"
        };
        format!(
            "SELECT h.public_id, target.id, r.relation, '{direction}', NULL, r.evidence_id, r.since, r.until
            FROM hits h JOIN relations r ON r.{near}_kind='memory' AND r.{near}_id=h.public_id
            JOIN selected ON selected.id=r.scope_id
            JOIN memories target ON target.public_id=r.{far}_id AND r.{far}_kind='memory'
            {filter}"
        )
    };
    let mentions = if include_mentions {
        "UNION ALL
            SELECT h.public_id, other.memory_id, NULL, NULL, e.type || ':' || e.key, NULL, NULL, NULL
            FROM hits h JOIN memory_entities own ON own.memory_id=h.id
            JOIN memory_entities other ON other.entity_id=own.entity_id
            JOIN entities e ON e.id=own.entity_id"
    } else {
        ""
    };
    let summary = if include_mentions {
        "NULL"
    } else {
        "m.summary"
    };
    let outdated = if include_mentions {
        "0"
    } else {
        "COALESCE(m.type='reference' AND m.kind='reference'

         AND json_type(m.fields_json,'$.outdated')='true',0)"
    };
    // Stream candidates in preview order, leaving the ordinary neighbour summary untouched.
    let sql = format!(
        "WITH hits AS (
            SELECT id, public_id FROM memories WHERE public_id IN (SELECT value FROM json_each(?1))
        ), selected AS (
            SELECT id FROM scopes WHERE name IN (SELECT value FROM json_each(?2))
        ), paths(hit, target, relation, direction, entity, evidence, since, until) AS (
            {} UNION ALL {} {mentions}
        )
        SELECT p.hit, m.public_id, s.name, p.relation, p.direction, p.entity,
            evidence.public_id, m.kind, {summary} AS summary, p.since, p.until,
            {outdated} AS outdated
        FROM paths p JOIN memories m ON m.id=p.target JOIN scopes s ON s.id=m.scope_id
        LEFT JOIN memories evidence ON evidence.public_id=p.evidence
        WHERE p.hit<>m.public_id AND m.status='live' AND (m.expires_at IS NULL OR m.expires_at>?3)
          AND (p.evidence IS NULL OR (evidence.scope_id IN (SELECT id FROM selected)
            AND evidence.status='live' AND (evidence.expires_at IS NULL OR evidence.expires_at>?3)))
          AND {}
        ORDER BY p.hit, p.relation IS NULL, m.created_at DESC, m.public_id DESC,
            p.relation, p.direction DESC, p.entity, p.evidence",
        edge("from", "to", "out"),
        edge("to", "from", "in"),
        conditions.where_sql()
    );
    let mut stmt = support.conn.prepare(&sql)?;
    let args = [
        serde_json::json!(hits).to_string(),
        serde_json::json!(scopes).to_string(),
        support.now.into(),
    ];
    let mut rows = stmt.query(params_from_iter(
        args.into_iter()
            .map(Sql::Text)
            .chain(conditions.values.iter().cloned()),
    ))?;
    // Relation timestamps preserve the author's spelling (date or RFC 3339 with
    // an offset); compare instants, not stored strings.
    let now = DateTime::parse_from_rfc3339(support.now).expect("valid evaluation timestamp");
    let bound = |row: &rusqlite::Row<'_>, name| {
        row.get::<_, Option<String>>(name)?
            .map(|value| crate::ops::relation::validity(&value, name))
            .transpose()
    };
    while let Some(row) = rows.next()? {
        if bound(row, "since")?.is_none_or(|since| since <= now)
            && bound(row, "until")?.is_none_or(|until| now < until)
        {
            visit(row, support)?;
        }
    }
    Ok(())
}

fn relationship_supported(
    row: &rusqlite::Row<'_>,
    support: &mut SupportReader<'_>,
    id: &str,
) -> Result<bool> {
    if support.affected(id)? {
        return Ok(false);
    }
    match row.get::<_, Option<String>>(6)? {
        Some(evidence) => Ok(!support.affected(&evidence)?),
        None => Ok(true),
    }
}

/// The query's literal tokens (design V0.5): whitespace-separated, stripped of surrounding
/// `,;?()"'` and a trailing `.`, holding a letter or digit and an inner `.#!@/:` or a leading
/// `-`; ASCII lowercased and deduplicated.
fn literal_tokens(query: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    for raw in query.split_whitespace() {
        let token = raw.trim_matches(|c| ",;?()\"'".contains(c));
        let token = token.strip_suffix('.').unwrap_or(token);
        let inner = token.char_indices().any(|(index, c)| {
            index > 0 && index + c.len_utf8() < token.len() && ".#!@/:".contains(c)
        });
        if token.chars().any(char::is_alphanumeric) && (inner || token.starts_with('-')) {
            let token = token.to_ascii_lowercase();
            if !tokens.contains(&token) {
                tokens.push(token);
            }
        }
    }
    tokens
}

#[derive(Default)]
struct Signals {
    // Candidate rank, BM25 score, and absolute keyword evidence.
    keyword: Option<(usize, f64, f64)>,
    semantic: Option<(usize, semantic::Hit)>,
    structured: i64,
}

fn fts_query(terms: impl IntoIterator<Item = impl AsRef<str>>) -> String {
    terms
        .into_iter()
        .map(|s| format!("\"{}\"", s.as_ref().replace('"', "\"\"")))
        .collect::<Vec<_>>()
        .join(" OR ")
}

impl Parts {
    fn sum(&self) -> f64 {
        self.keyword
            + self.semantic
            + self.structured
            + self.importance
            + self.activation
            + self.pinned
    }
}

fn recency(a: &Memory, b: &Memory) -> std::cmp::Ordering {
    b.created_at
        .cmp(&a.created_at)
        .then_with(|| b.id.cmp(&a.id))
}

fn activation(memory: &Memory, now: DateTime<Utc>, count_recall: bool) -> Activation {
    let usage = &memory.usage;
    let last = [
        Some(memory.created_at.as_str()),
        usage.last_used_at.as_deref(),
        if count_recall {
            usage.last_recalled_at.as_deref()
        } else {
            None
        },
    ]
    .into_iter()
    .flatten()
    .max_by_key(|time| DateTime::parse_from_rfc3339(time).ok())
    .expect("created_at");
    let days = |time| {
        DateTime::parse_from_rfc3339(time).map_or(0.0, |time| {
            (now - time.to_utc()).num_milliseconds() as f64 / 86_400_000.0
        })
    };
    let latest = days(last).max(1.0 / 24.0);
    let lifetime = days(&memory.created_at).max(latest);
    let uses = 1_i64
        .saturating_add(usage.use_count)
        .saturating_add(if count_recall { usage.recall_count } else { 0 });
    // Rationalize the power difference in D9 to avoid cancellation for nearly equal ages.
    let strength =
        1.0 / latest.sqrt() + 2.0 * (uses - 1) as f64 / (lifetime.sqrt() + latest.sqrt());
    let baseline = 1.0 / 90.0_f64.sqrt();
    Activation {
        value: strength / (strength + baseline),
        contribution: 0.0,
        uses,
        last_use: last.into(),
    }
}

fn snippet(text: &str, terms: &BTreeSet<String>) -> String {
    let mut match_at = None;
    let mut start = None;
    for (length, (index, c)) in text.char_indices().enumerate() {
        if c.is_alphanumeric() {
            start.get_or_insert((index, length));
        } else if let Some((byte, position)) = start.take()
            && terms.contains(&normalize_term(&text[byte..index]))
        {
            match_at = Some(position);
            break;
        }
    }
    if match_at.is_none()
        && let Some((byte, position)) = start
        && terms.contains(&normalize_term(&text[byte..]))
    {
        match_at = Some(position);
    }
    text.chars()
        .skip(match_at.unwrap_or(0).saturating_sub(100))
        .take(300)
        .collect()
}

pub(crate) struct SupportReader<'a> {
    conn: &'a Connection,
    policy: &'a ScopePolicy,
    now: &'a str,
    memo: HashMap<String, InsightSupport>,
    reject_unknown_sources: bool,
}

struct SupportFrame {
    id: String,
    sources: Vec<(Source, bool)>,
    next: usize,
    omitted: bool,
}

impl<'a> SupportReader<'a> {
    pub(crate) fn new(conn: &'a Connection, policy: &'a ScopePolicy, now: &'a str) -> Self {
        Self {
            conn,
            policy,
            now,
            memo: HashMap::new(),
            reject_unknown_sources: false,
        }
    }

    pub(crate) fn reject_unknown_sources(mut self, reject: bool) -> Self {
        self.reject_unknown_sources = reject;
        self
    }

    pub(crate) fn read(&mut self, memory: &Memory) -> Result<Option<InsightSupport>> {
        if !self.is_derivative(
            &memory.id,
            memory.kind == Kind::insight(),
            memory.type_name.is_some(),
        )? {
            return Ok(None);
        }
        self.insight(&memory.id).map(Some)
    }

    pub(crate) fn affected(&mut self, id: &str) -> Result<bool> {
        use rusqlite::OptionalExtension;
        if let Some(record) = self.memo.get(id) {
            return Ok(record.support.affected());
        }
        let flags = self
            .conn
            .prepare_cached(
                "SELECT kind='insight',type IS NOT NULL FROM memories WHERE public_id=?1",
            )?
            .query_row([id], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        if let Some((insight, typed)) = flags
            && self.is_derivative(id, insight, typed)?
        {
            return Ok(self.insight(id)?.support.affected());
        }
        Ok(false)
    }

    fn is_derivative(&self, id: &str, insight: bool, typed: bool) -> Result<bool> {
        // A typed record without lineage has nothing to support or doubt.
        Ok(insight || (typed && self.has_evidence(id)?))
    }

    fn has_evidence(&self, id: &str) -> Result<bool> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT EXISTS (SELECT 1 FROM relations WHERE from_kind='memory' AND from_id=?1
             AND to_kind='memory' AND relation='derived_from')",
        )?;
        Ok(stmt.query_row([id], |row| row.get(0))?)
    }

    fn insight(&mut self, id: &str) -> Result<InsightSupport> {
        if let Some(record) = self.memo.get(id) {
            return Ok(record.clone());
        }
        // Use an explicit DFS stack: imported lineage can be deep or cyclic.
        let mut visiting = HashSet::from([id.to_owned()]);
        let mut stack = vec![self.frame(id.to_owned())?];
        while let Some(frame) = stack.last_mut() {
            if let Some((source, derivative)) = frame.sources.get_mut(frame.next) {
                if *derivative && source.reason.is_none() {
                    if let Some(result) = self.memo.get(&source.id) {
                        if result.support != SupportStatus::Supported {
                            source.reason = Some(SupportReason::AffectedInsight);
                        }
                    } else if visiting.insert(source.id.clone()) {
                        let child = self.frame(source.id.clone())?;
                        stack.push(child);
                        continue;
                    } else {
                        source.reason = Some(SupportReason::Cycle);
                    }
                }
                frame.next += 1;
                continue;
            }
            let frame = stack.pop().expect("visited frame");
            let derived_from = frame
                .sources
                .into_iter()
                .map(|(source, _)| source)
                .collect::<Vec<_>>();
            let support = if !derived_from.iter().any(|source| source.state == "live") {
                SupportStatus::Unsupported
            } else if frame.omitted || derived_from.iter().any(|source| source.reason.is_some()) {
                SupportStatus::NeedsReview
            } else {
                SupportStatus::Supported
            };
            visiting.remove(&frame.id);
            self.memo.insert(
                frame.id,
                InsightSupport {
                    support,
                    derived_from,
                },
            );
        }
        Ok(self.memo[id].clone())
    }

    fn frame(&self, id: String) -> Result<SupportFrame> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT l.to_id,l.source_version,s.name FROM relations l JOIN scopes s ON s.id=l.scope_id
             WHERE l.from_kind='memory' AND l.from_id=?1 AND l.to_kind='memory'
             AND l.relation='derived_from' ORDER BY l.to_id,l.id",
        )?;
        let edges = stmt
            .query_map([&id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, Option<i64>>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut sources = Vec::new();
        let mut omitted = false;
        for (id, captured_version, edge_scope) in edges {
            if !self.policy.allows(&edge_scope) {
                omitted = true;
                continue;
            }
            let source = crate::store::records::by_id(self.conn, &id, self.now)?.map(|s| s.memory);
            if source
                .as_ref()
                .map_or(self.reject_unknown_sources, |memory| {
                    !self.policy.allows(&memory.scope)
                })
            {
                omitted = true;
                continue;
            }
            let state = source
                .as_ref()
                .map_or_else(|| "purged".into(), |m| m.state.clone());
            let derivative = if let Some(memory) = &source {
                self.is_derivative(
                    &id,
                    memory.kind == Kind::insight(),
                    memory.type_name.is_some(),
                )?
            } else {
                false
            };
            let reason = match (source.as_ref(), captured_version) {
                (Some(memory), Some(version)) if memory.state == "live" => {
                    self.compare(memory, version)?
                }
                (Some(memory), None) if memory.state == "live" => {
                    Some(SupportReason::UnknownBaseline)
                }
                _ => Some(SupportReason::Unavailable),
            };
            sources.push((
                Source {
                    id,
                    state,
                    captured_version,
                    reason,
                },
                derivative,
            ));
        }
        Ok(SupportFrame {
            id,
            sources,
            next: 0,
            omitted,
        })
    }

    fn compare(&self, memory: &Memory, version: i64) -> Result<Option<SupportReason>> {
        if version == memory.version {
            return Ok(None);
        }
        use rusqlite::OptionalExtension;
        let snapshot: Option<String> = self
            .conn
            .query_row(
                "SELECT v.snapshot_json FROM memory_versions v JOIN memories m ON m.id=v.memory_id
             WHERE m.public_id=?1 AND v.version=?2",
                (&memory.id, version),
                |row| row.get(0),
            )
            .optional()?;
        let Some(old) = snapshot
            .as_ref()
            .and_then(|json| serde_json::from_str::<Memory>(json).ok())
        else {
            return Ok(Some(SupportReason::UnknownBaseline));
        };
        Ok((!old.same_evidence(memory)).then_some(SupportReason::EvidenceEdited))
    }
}

#[derive(Debug, Default, Serialize, Deserialize, JsonSchema)]
pub struct ContextRequest {
    /// Scopes or patterns (`*`, `prefix*`) to brief. Empty uses a supplied default alone, or discovers across allowed scopes if no default was supplied.
    #[serde(default)]
    pub scopes: Vec<String>,
    /// Brief relevant task matches instead of standing memories.
    pub query: Option<String>,
    /// Maximum briefing length in characters; defaults to 4000.
    pub budget: Option<u32>,
    /// Override the session's default scope when scopes is empty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_scope: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct ContextResult {
    pub items: Vec<ContextItem>,
    pub text: String,
    pub used_chars: usize,
    pub truncated: bool,
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub degraded: Vec<Degraded>,
    /// The scopes searched, sorted, after defaults, patterns and the policy.
    pub searched_scopes: Vec<String>,
    pub warnings: Vec<Warning>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct ContextItem {
    pub section: String,
    pub id: String,
    pub scope: String,
    pub kind: Kind,
    pub summary: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub outdated: bool,
}

impl Operation for ContextRequest {
    type Output = ContextResult;
    const META: Metadata = Metadata {
        toolset: Toolset::Agent,
        ..read_meta("context", &["context"], "memory_context")
    };
}

pub(crate) async fn context(server: &Server, request: ContextRequest) -> Result<ContextResult> {
    let selection = ScopeSelection::for_retrieval(
        server,
        &request.scopes,
        request.default_scope.as_deref(),
        false,
    )?;
    context_in_scopes(server, request.query, request.budget, selection).await
}

/// Context for an already validated scope selection.
pub(crate) async fn context_in_scopes(
    server: &Server,
    query: Option<String>,
    budget: Option<u32>,
    selection: ScopeSelection,
) -> Result<ContextResult> {
    let budget = budget.unwrap_or(4000) as usize;
    if let Some(query) = query.filter(|query| !query.trim().is_empty()) {
        let (page, degraded, searched_scopes, warnings) = search_in_scopes(
            server,
            RecallRequest {
                query,
                ..Default::default()
            },
            selection,
            SearchFor::Briefing(budget),
            Narrow::default(),
        )
        .await?;
        return Ok(task_context_result((
            page,
            degraded,
            searched_scopes,
            warnings,
        )));
    }
    let scoped = server.scoped(false, None, None);
    server
        .store
        .read(move |conn| {
            let tx = conn.unchecked_transaction()?;
            standing_context_on(&scoped, &tx, selection, budget)
        })
        .await
}

fn task_context_result((page, degraded, searched_scopes, warnings): SearchResult) -> ContextResult {
    let SearchPage::Briefing(mut result) = page else {
        unreachable!("task search returns a briefing");
    };
    result.searched_scopes = searched_scopes;
    result.warnings = warnings;
    result.degraded = degraded;
    result
}

#[cfg(feature = "lua")]
pub(crate) fn recall_on(
    server: &Server,
    conn: &Connection,
    request: RecallRequest,
    selection: ScopeSelection,
    embedding: SearchEmbedding,
) -> Result<RecallResult> {
    let limit = recall_limit(&request)?;
    let (page, degraded, searched_scopes, warnings) = search_on(
        server,
        conn,
        request,
        selection,
        SearchFor::Recall(limit),
        Narrow::default(),
        embedding,
    )?;
    let SearchPage::Recall(results) = page else {
        unreachable!("recall search returns a recall page")
    };
    Ok(RecallResult {
        results,
        degraded,
        searched_scopes,
        warnings,
    })
}

#[cfg(feature = "lua")]
pub(crate) fn task_context_on(
    server: &Server,
    conn: &Connection,
    request: RecallRequest,
    selection: ScopeSelection,
    budget: usize,
    embedding: SearchEmbedding,
) -> Result<ContextResult> {
    Ok(task_context_result(search_on(
        server,
        conn,
        request,
        selection,
        SearchFor::Briefing(budget),
        Narrow::default(),
        embedding,
    )?))
}

pub(crate) fn standing_context_on(
    server: &Server,
    conn: &Connection,
    selection: ScopeSelection,
    budget: usize,
) -> Result<ContextResult> {
    let instant = model::now();
    let now = model::timestamp(instant);
    let cutoff = model::timestamp(instant - chrono::Duration::days(30));
    let count_recall = server.recall_counts_as_use;
    let mut conditions = conditions(&RecallRequest::default(), &now, None)?;
    let (briefing, searched_scopes, warnings) = {
        let eligible = selection.eligible(conn)?;
        let mut warnings = scope_warnings(conn, &selection, &eligible.names, &now)?;
        warnings.extend(eligible.warning());
        let searched_scopes = eligible.names;
        let (visible, filtered) = selection.neighbours(conn)?;
        let mut support = SupportReader::new(conn, &visible, &now).reject_unknown_sources(filtered);
        add_scopes(&mut conditions, &searched_scopes);
        let mut stmt = conn.prepare(&format!("{SELECT_MEMORY} WHERE {} AND (m.pinned OR m.kind='insight' OR (m.created_at>=? AND m.importance>=0.7)) ORDER BY m.created_at DESC,m.public_id DESC", conditions.where_sql()))?;
        let mut pinned = Vec::new();
        let mut insights = Vec::new();
        let mut recent = Vec::new();
        for row in stmt.query_map(
            params_from_iter(conditions.values.into_iter().chain([Sql::Text(cutoff)])),
            |r| Ok(Stored::from_row(r, &now)?.memory),
        )? {
            let memory = row?;
            if let Some(details) = support.read(&memory)?
                && details.support.affected()
            {
                warnings.push(details.support.warning(&memory.id, true));
                continue;
            }
            if memory.pinned {
                pinned.push(memory);
            } else if memory.kind == Kind::insight() {
                let score = 0.6 * memory.importance
                    + 0.4 * activation(&memory, instant, count_recall).value;
                insights.push((score, memory));
            } else {
                recent.push(memory);
            }
        }
        insights.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| recency(&a.1, &b.1)));
        (
            pinned
                .into_iter()
                .map(|m| ("pinned", m))
                .chain(insights.into_iter().map(|(_, m)| ("insights", m)))
                .chain(recent.into_iter().map(|m| ("recent", m)))
                .collect::<Vec<_>>(),
            searched_scopes,
            warnings,
        )
    };
    let has_core_reference = Catalog::load(conn)?.has_core_reference();
    let mut result = ContextResult::new(searched_scopes, warnings, Vec::new());
    for (section, memory) in briefing {
        result.append(section, memory, budget, has_core_reference);
    }
    Ok(result)
}

impl ContextResult {
    fn new(searched_scopes: Vec<String>, warnings: Vec<Warning>, degraded: Vec<Degraded>) -> Self {
        Self {
            items: Vec::new(),
            text: String::new(),
            used_chars: 0,
            truncated: false,
            degraded,
            searched_scopes,
            warnings,
        }
    }

    fn from_ranked(
        memories: impl IntoIterator<Item = Memory>,
        budget: usize,
        has_core_reference: bool,
    ) -> Self {
        let mut result = Self::new(Vec::new(), Vec::new(), Vec::new());
        let mut represented = HashSet::new();
        let mut repeats = Vec::new();
        for memory in memories {
            if represented.contains(&memory.scope) {
                repeats.push(memory);
            } else if result.append("recall", memory, budget, has_core_reference) {
                represented.insert(result.items.last().expect("appended item").scope.clone());
            }
        }
        for memory in repeats {
            result.append("recall", memory, budget, has_core_reference);
        }
        result
    }

    fn append(
        &mut self,
        section: &str,
        memory: Memory,
        budget: usize,
        has_core_reference: bool,
    ) -> bool {
        let outdated = model::reference_needs_review(&memory, has_core_reference);
        self.append_item(
            ContextItem {
                section: section.into(),
                id: memory.id,
                scope: memory.scope,
                kind: memory.kind,
                summary: memory.summary,
                outdated,
            },
            budget,
        )
    }

    fn append_item(&mut self, item: ContextItem, budget: usize) -> bool {
        let summary = item
            .summary
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let label = if item.outdated { " [outdated]" } else { "" };
        let line = format!(
            "- [{}] {summary}{label} ({})\n",
            item.kind.as_str(),
            item.id
        );
        let len = line.chars().count();
        if len > budget - self.used_chars {
            self.truncated = true;
            return false;
        }
        self.used_chars += len;
        self.text.push_str(&line);
        self.items.push(item);
        true
    }
}

#[cfg(test)]
mod privacy_tests {
    use super::*;
    use Privacy::{Confidential, Normal, Private};

    fn fixture() -> (Connection, ScopePolicy) {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE scopes (id INTEGER PRIMARY KEY, name TEXT UNIQUE, level TEXT);
             CREATE TABLE memories (scope_id INTEGER, sequence INTEGER);
             INSERT INTO scopes VALUES (1,'global','normal'), (2,'notes:two','private'),
                (3,'notes:one','confidential'), (4,'notes:three','confidential'),
                (5,'notes:denied','confidential');
             INSERT INTO memories VALUES (1,1), (2,2), (3,3), (4,4), (5,5);",
        )
        .unwrap();
        let allowed = ["global", "notes:one", "notes:two", "notes:three"].map(str::to_owned);
        (conn, ScopePolicy::unrestricted().narrow(Some(&allowed)))
    }

    fn eligible(conn: &Connection, selection: &ScopeSelection, ceiling: Privacy) -> EligibleScopes {
        selection
            .resolve_eligible(conn, ceiling, |name| {
                // The lookup stands in for step 2's storage, not for selection or policy.
                let level: String =
                    conn.query_row("SELECT level FROM scopes WHERE name=?1", [name], |r| {
                        r.get(0)
                    })?;
                assert_ne!(
                    name, "notes:denied",
                    "denied names must not reach level lookup"
                );
                Ok(serde_json::from_value(serde_json::Value::String(level)).unwrap())
            })
            .unwrap()
    }

    fn latest(conn: &Connection, scopes: &[String], min_sequence: i64) -> Option<String> {
        let mut conditions = Conditions::default();
        add_scopes(&mut conditions, scopes);
        conditions.add("m.sequence>=?", [min_sequence.into()]);
        conn.query_row(
            &format!(
                "SELECT s.name FROM memories m JOIN scopes s ON s.id=m.scope_id
                      WHERE {} ORDER BY m.sequence DESC LIMIT 1",
                conditions.where_sql()
            ),
            params_from_iter(conditions.values),
            |r| r.get(0),
        )
        .map(Some)
        .or_else(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => Ok(None),
            _ => Err(e),
        })
        .unwrap()
    }

    #[test]
    fn privacy_latest_is_limited_after_selection() {
        let (conn, policy) = fixture();
        let selection =
            ScopeSelection::from_request(policy, &["*".into()], Some("global"), false).unwrap();
        for (ceiling, expected) in [
            (Normal, "global"),
            (Private, "notes:two"),
            (Confidential, "notes:three"),
        ] {
            let scopes = eligible(&conn, &selection, ceiling);
            assert_eq!(latest(&conn, &scopes.names, 0).as_deref(), Some(expected));
        }
    }

    #[test]
    fn privacy_overlaps_count_only_distinct_allowed_omissions_even_on_empty_pages() {
        let (conn, policy) = fixture();
        let broad = ["*", "notes:*"].map(str::to_owned);
        let selection =
            ScopeSelection::from_request(policy.clone(), &broad, Some("global"), true).unwrap();
        let scopes = eligible(&conn, &selection, Normal);
        assert_eq!(scopes.names, ["global"]);
        assert_eq!(scopes.omitted, [(Private, 1), (Confidential, 2)].into());
        assert_eq!(latest(&conn, &scopes.names, 2), None);

        let mixed = ["notes:*", "notes:one", "notes:one"].map(str::to_owned);
        let selection =
            ScopeSelection::from_request(policy.clone(), &mixed, Some("global"), true).unwrap();
        let scopes = eligible(&conn, &selection, Private);
        assert_eq!(scopes.names, ["notes:one", "notes:two"]);
        assert_eq!(scopes.omitted, [(Confidential, 1)].into());
        let scopes = eligible(&conn, &selection, Normal);
        assert_eq!(scopes.names, ["notes:one"]);
        assert_eq!(scopes.omitted, [(Private, 1), (Confidential, 1)].into());

        let denied = ["notes:*", "notes:denied"].map(str::to_owned);
        let Err(error) =
            ScopeSelection::from_request(policy.clone(), &denied, Some("global"), true)
        else {
            panic!("a policy-denied literal must fail")
        };
        assert_eq!(error.code, "permission_denied");

        let higher_only =
            ScopeSelection::from_request(policy, &["notes:*".into()], Some("global"), true)
                .unwrap();
        let scopes = eligible(&conn, &higher_only, Normal);
        assert!(scopes.names.is_empty());
        assert_eq!(latest(&conn, &scopes.names, 0), None);
    }

    #[test]
    fn privacy_exact_default_is_not_discovery_or_global_fallback() {
        let (conn, policy) = fixture();
        conn.execute(
            "UPDATE scopes SET level='confidential' WHERE name='global'",
            [],
        )
        .unwrap();
        let read = |default, include_global| {
            let selection =
                ScopeSelection::from_request(policy.clone(), &[], default, include_global).unwrap();
            eligible(&conn, &selection, Normal)
        };
        let default = read(Some("notes:one"), true);
        assert_eq!(default.names, ["notes:one"]);
        assert_eq!(default.omitted, [(Confidential, 1)].into());
        assert_eq!(read(Some("global"), true).names, ["global"]);
        assert!(read(None, true).names.is_empty());
    }

    fn lexical_fixture() -> (tempfile::TempDir, Connection, Connection, Connection) {
        let home = tempfile::tempdir().unwrap();
        let path = home.path().join("test.db");
        let mut writer = Connection::open(&path).unwrap();
        crate::store::create(&mut writer).unwrap();
        writer.execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE scope_privacy (scope_id INTEGER PRIMARY KEY, privacy TEXT);
             INSERT INTO scopes (id,name,created_at,updated_at) VALUES
                (1,'chosen','',''), (2,'other','',''), (3,'denied','','');
             INSERT INTO memories (id,public_id,scope_id,kind,summary,text,text_hash,source,created_at,updated_at)
                VALUES (1,'a',1,'fact','quartz','','','manual','',''),
                       (2,'b',2,'fact','quartz padding padding','','','manual','',''),
                       (3,'c',3,'fact','topaz','','','manual','','');
             INSERT INTO memories_fts(rowid,summary,text,topics,entities,source)
                SELECT id,summary,text,'','',source FROM memories;",
        ).unwrap();
        let reader = || {
            Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap()
        };
        (home, writer, reader(), reader())
    }

    #[test]
    fn lexical_cache_discards_all_indexes_after_poison() {
        let (_home, _writer, reader, _) = lexical_fixture();
        let cache = LexicalCache::default();
        let scores = |name: &str| {
            let policy = ScopePolicy::unrestricted().intersect_literals(&[name.into()]);
            scoped_lexical_scores(&cache, &reader, &policy, "quartz").unwrap()
        };
        let initial = scores("chosen");
        assert_ne!(initial, scores("other"));
        assert_eq!(cache.0.lock().unwrap().len(), 2);
        let interrupted = std::panic::catch_unwind(|| {
            let entries = cache.0.lock().unwrap();
            // Make the index disagree with its document map before unwinding.
            let index = &entries[1].1.index;
            index.execute("DELETE FROM memories_fts", []).unwrap();
            panic!("interrupted cache update");
        });
        assert!(interrupted.is_err());
        assert!(cache.0.is_poisoned());
        assert_eq!(scores("chosen"), initial);
        assert_eq!(cache.0.lock().unwrap().len(), 1);
    }

    #[test]
    fn lexical_cache_tracks_privacy_changes_with_concurrent_readers() {
        let (_home, writer, reader, fresh) = lexical_fixture();
        let cache = LexicalCache::default();
        let policy =
            ScopePolicy::unrestricted().intersect_literals(&["chosen".into(), "other".into()]);
        let scores = |db: &Connection, default| {
            let selection =
                ScopeSelection::from_request(policy.clone(), &[], default, false).unwrap();
            let (visibility, _) = selection.neighbours(db).unwrap();
            scoped_lexical_scores(&cache, db, &visibility, "quartz")
                .unwrap()
                .unwrap()
        };
        let old = reader.unchecked_transaction().unwrap();
        let initial = scores(&old, None);
        std::thread::scope(|scope| {
            let scores = &scores;
            let initial = &initial;
            let (raised, wait) = std::sync::mpsc::sync_channel(0);
            let (resume, paused) = std::sync::mpsc::sync_channel(0);
            scope.spawn(move || {
                writer
                    .execute("INSERT INTO scope_privacy VALUES (2,'confidential')", [])
                    .unwrap();
                let restricted = fresh.unchecked_transaction().unwrap();
                let hidden = scores(&restricted, None);
                let hits: Vec<(i64, i64)> = serde_json::from_str(&hidden).unwrap();
                assert_eq!(hits.len(), 1);
                assert_eq!(hits[0].0, 1);
                raised.send(()).unwrap();
                paused.recv().unwrap();
                assert_eq!(&scores(&restricted, Some("other")), initial);
                writer
                    .execute("DELETE FROM scope_privacy WHERE scope_id=2", [])
                    .unwrap();
                assert_eq!(scores(&restricted, None), hidden);
                drop(restricted);
                assert_eq!(&scores(&fresh, None), initial);
            });
            wait.recv().unwrap();
            assert_eq!(&scores(&old, None), initial);
            resume.send(()).unwrap();
        });
        assert_eq!(scores(&old, None), initial);
    }

    #[test]
    fn lexical_cache_reconciles_old_snapshots_and_isolates_writes() {
        let (_home, mut writer, old_conn, new_conn) = lexical_fixture();
        let old = old_conn.unchecked_transaction().unwrap();
        let cache = LexicalCache::default();
        let selection = ScopeSelection::from_request(
            ScopePolicy::unrestricted().intersect_literals(&["chosen".into(), "other".into()]),
            &["chosen".into()],
            None,
            false,
        )
        .unwrap();
        let scores = |db: &Connection| {
            let (visibility, _) = selection.neighbours(db).unwrap();
            scoped_lexical_scores(&cache, db, &visibility, "quartz OR topaz")
                .unwrap()
                .unwrap()
        };
        let initial = scores(&old);
        assert_eq!(
            serde_json::from_str::<Vec<(i64, i64)>>(&initial)
                .unwrap()
                .iter()
                .map(|pair| pair.0)
                .collect::<Vec<_>>(),
            [1, 2]
        );
        let index_writes = || cache.0.lock().unwrap()[0].1.index.total_changes();
        let writes = index_writes();
        writer
            .execute("UPDATE memories SET recall_count=1 WHERE id=1", [])
            .unwrap();
        let fresh = new_conn.unchecked_transaction().unwrap();
        assert_eq!(scores(&fresh), initial);
        assert_eq!(
            index_writes(),
            writes,
            "usage must not rewrite the lexical index"
        );
        drop(fresh);

        let edit = "UPDATE memories SET summary='topaz' WHERE id=2;
                    DELETE FROM memories_fts WHERE rowid=2;
                    INSERT INTO memories_fts(rowid,summary,text,topics,entities,source)
                      VALUES (2,'topaz','','','','manual');";
        let draft = writer.transaction().unwrap();
        draft.execute_batch(edit).unwrap();
        let changed = scores(&draft);
        assert_ne!(changed, initial);
        assert_eq!(
            index_writes(),
            writes,
            "writer must not publish the private draft"
        );
        draft.rollback().unwrap();
        let fresh = new_conn.unchecked_transaction().unwrap();
        assert_eq!(scores(&fresh), initial);
        drop(fresh);

        writer.execute_batch(edit).unwrap();
        let fresh = new_conn.unchecked_transaction().unwrap();
        assert_eq!(scores(&fresh), changed);
        assert_eq!(
            scores(&old),
            initial,
            "a late reader must still get its old corpus"
        );
        assert_eq!(scores(&fresh), changed);
        drop(fresh);
        drop(old);

        writer
            .execute("INSERT INTO scope_privacy VALUES (2,'confidential')", [])
            .unwrap();
        let fresh = new_conn.unchecked_transaction().unwrap();
        let (visibility, _) = selection.neighbours(&fresh).unwrap();
        let hidden = scoped_lexical_scores(&cache, &fresh, &visibility, "topaz").unwrap();
        assert_eq!(hidden.as_deref(), Some("[]"));
        let exact = ScopeSelection::from_request(
            selection.policy,
            &["chosen".into(), "other".into()],
            None,
            false,
        )
        .unwrap();
        let (visibility, _) = exact.neighbours(&fresh).unwrap();
        assert_eq!(
            scoped_lexical_scores(&cache, &fresh, &visibility, "quartz OR topaz")
                .unwrap()
                .as_deref(),
            Some(changed.as_str())
        );
        assert_eq!(cache.0.lock().unwrap().len(), 2);
    }

    #[test]
    fn privacy_levels_round_trip_and_reject_non_names() {
        for (level, name) in [
            (Normal, "normal"),
            (Private, "private"),
            (Confidential, "confidential"),
        ] {
            let json = format!("\"{name}\"");
            assert_eq!(serde_json::to_string(&level).unwrap(), json);
            assert_eq!(serde_json::from_str::<Privacy>(&json).unwrap(), level);
        }
        assert_eq!(Privacy::default(), Normal);
        assert!(Normal < Private && Private < Confidential);
        for invalid in [
            "\"restricted\"",
            "\"Private\"",
            "null",
            "1",
            "1.0",
            "1e0",
            r#"{"confidential":null}"#,
        ] {
            assert!(
                serde_json::from_str::<Privacy>(invalid).is_err(),
                "accepted {invalid}"
            );
        }
    }
}
