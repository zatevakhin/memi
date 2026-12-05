use std::collections::{BTreeSet, HashMap, HashSet};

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
        Metadata, Operation,
        read::{Conditions, Filters, placeholders, read_meta},
    },
    server::Server,
    store::records::{SELECT_MEMORY, Stored},
    text::{extract_keywords, normalize_term, stem_keywords},
    usage::Signal,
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
    /// Scopes to search; empty uses the default scope and global, where allowed.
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
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct Degraded {
    pub signal: String,
    pub reason: String,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct RecallMatch {
    #[serde(flatten)]
    pub memory: Memory,
    pub snippet: String,
    pub score: f64,
    pub matched_by: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub derived_from: Option<Vec<Source>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub explain: Option<Explanation>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct Source {
    pub id: String,
    pub state: String,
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
    const META: Metadata = read_meta("recall", &["recall"], "memory_recall");
}

/// Resolves the searched scopes. Explicit scopes must all be allowed. Without them, the implicit
/// default set (the default scope, plus `global` for recall) keeps only the members the policy
/// allows, and fails with `permission_denied` only when it allows none of them.
fn scopes(
    server: &Server,
    requested: &[String],
    default_scope: Option<&str>,
    include_global: bool,
) -> Result<Vec<String>> {
    let mut scopes = if requested.is_empty() {
        let default = default_scope.unwrap_or(&server.default_scope);
        model::validate_scope(default)?;
        let mut defaults = vec![default.to_owned()];
        if include_global && default != "global" {
            defaults.push("global".into());
        }
        defaults.retain(|scope| server.policy.allows(scope));
        if defaults.is_empty() {
            server.policy.check(default)?;
        }
        defaults
    } else {
        requested.to_vec()
    };
    scopes.sort_unstable();
    scopes.dedup();
    for scope in &scopes {
        model::validate_scope(scope)?;
        server.policy.check(scope)?;
    }
    Ok(scopes)
}

fn conditions(scopes: Vec<String>, request: &RecallRequest, now: &str) -> Result<Conditions> {
    let mut conditions = Conditions::default();
    conditions.add(
        &format!("s.name IN ({})", placeholders(scopes.len())),
        scopes.into_iter().map(Sql::Text),
    );
    conditions.filters(request.filters.clone())?;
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
    recall_in_scopes(server, request, no_touch, true).await
}

async fn recall_in_scopes(
    server: &Server,
    request: RecallRequest,
    no_touch: bool,
    include_global: bool,
) -> Result<RecallResult> {
    let limit = request.limit.unwrap_or(10) as usize;
    if !(1..=100).contains(&limit) {
        return Err(Error::usage("limit must be from 1 to 100"));
    }
    let scope_names = scopes(
        server,
        &request.scopes,
        request.default_scope.as_deref(),
        include_global,
    )?;
    let instant = model::now();
    let now = model::timestamp(instant);
    let conditions = conditions(scope_names.clone(), &request, &now)?;
    let touch = !no_touch && !request.explain;
    let mode = request.mode;
    let (keywords, language) = extract_keywords(&request.query);
    let terms = keywords
        .iter()
        .map(|word| normalize_term(word))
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
    let mut degraded = Vec::new();
    let vector = if !recent && mode != Mode::Keyword {
        match semantic::query(server, &request.query).await? {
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
                });
                None
            }
        }
    } else {
        None
    };
    let chunk_chars = server.embed.as_ref().map(|e| e.settings.chunk_chars);
    let weights = server.retrieval_weights;
    let count_recall = server.recall_counts_as_use;
    let (results, reembedding) = server.store.read(move |conn| {
        let tx = conn.unchecked_transaction()?;
        let ceiling = limit.saturating_mul(4).max(40);
        let mut candidates = HashMap::<i64, Signals>::new();
        let base = conditions.where_sql();
        if mode != Mode::Semantic && !fts_terms.is_empty() {
            let query = fts_terms.iter().map(|s| format!("\"{}\"", s.replace('"', "\"\""))).collect::<Vec<_>>().join(" OR ");
            let sql = format!("SELECT m.id, bm25(memories_fts,10,1,4,4,0.5) AS score
                FROM memories_fts JOIN memories m ON m.id=memories_fts.rowid JOIN scopes s ON s.id=m.scope_id
                WHERE memories_fts MATCH ? AND {base} ORDER BY score, m.created_at DESC, m.public_id DESC LIMIT ?");
            let mut stmt = tx.prepare(&sql)?;
            let args = [Sql::Text(query)].into_iter().chain(conditions.values.iter().cloned()).chain([Sql::Integer(ceiling as i64)]);
            let rows = stmt.query_map(params_from_iter(args), |row| Ok((row.get::<_, i64>(0)?, row.get::<_, f64>(1)?)))?;
            for (index, row) in rows.enumerate() {
                let (id, score) = row?;
                candidates.entry(id).or_default().keyword = Some((index + 1, score));
            }
        }
        // A blank query has no terms, so this never runs for the recent fallback.
        if mode != Mode::Semantic && !terms.is_empty() {
            let sql = format!("SELECT m.id, count(DISTINCT t.field || ':' || t.normalized) AS matches
                FROM memory_terms t JOIN memories m ON m.id=t.memory_id JOIN scopes s ON s.id=m.scope_id
                WHERE t.normalized IN ({}) AND {base} GROUP BY m.id
                ORDER BY matches DESC, m.created_at DESC, m.public_id DESC LIMIT ?", placeholders(terms.len()));
            let mut stmt = tx.prepare(&sql)?;
            let args = terms.iter().cloned().map(Sql::Text).chain(conditions.values.iter().cloned()).chain([Sql::Integer(ceiling as i64)]);
            for (index, id) in stmt.query_map(params_from_iter(args), |r| r.get::<_, i64>(0))?.enumerate() {
                candidates.entry(id?).or_default().structured = Some(index + 1);
            }
        }
        if let Some(vector) = vector {
            for (index, hit) in semantic::nearest(&tx, &vector, &scope_names, &conditions, ceiling)?.into_iter().enumerate() {
                let id = hit.id;
                candidates.entry(id).or_default().semantic = Some((index + 1, hit));
            }
        }
        let reembedding = mode != Mode::Keyword && !recent && chunk_chars.is_some()
            && crate::embed::worker::meta(&tx, "embedding.reembedding")?.as_deref() == Some("true");
        let reembedding = if reembedding {
            let mut stmt = tx.prepare(&format!("SELECT EXISTS(SELECT 1 FROM memory_embeddings e
                JOIN memories m ON m.id=e.memory_id JOIN scopes s ON s.id=m.scope_id WHERE e.state='pending' AND {base})"))?;
            stmt.query_row(params_from_iter(conditions.values.iter()), |r| r.get::<_, bool>(0))?
        } else { false };
        let (sql, args) = if recent {
            let sql = format!("{SELECT_MEMORY} WHERE {base} ORDER BY m.created_at DESC, m.public_id DESC LIMIT ?");
            (sql, conditions.values.into_iter().chain([Sql::Integer(limit as i64)]).collect::<Vec<_>>())
        } else if candidates.is_empty() {
            return Ok((Vec::new(), reembedding));
        } else {
            (format!("{SELECT_MEMORY} WHERE m.id IN ({})", placeholders(candidates.len())), candidates.keys().copied().map(Sql::Integer).collect())
        };
        let best_rrf = candidates.values().map(Signals::rrf).fold(0.0, f64::max);
        let mut stmt = tx.prepare(&sql)?;
        let mut ranked = Vec::new();
        for row in stmt.query_map(params_from_iter(args), |r| Ok((r.get::<_, i64>(0)?, Stored::from_row(r, &now)?.memory)))? {
            let (id, memory) = row?;
            let signals = candidates.remove(&id).unwrap_or_default();
            let relevance = if recent { 0.0 } else { signals.rrf() / best_rrf };
            let activation = activation(&memory, instant, count_recall);
            let score = if mode == Mode::Semantic {
                signals.semantic.as_ref().map_or(0.0, |(_, hit)| hit.similarity)
            } else {
                weights.relevance * relevance + weights.importance * memory.importance + weights.activation * activation.value + weights.pinned * f64::from(memory.pinned)
            };
            ranked.push((memory, signals, score, relevance, activation));
        }
        if !recent {
            ranked.sort_by(|a, b| b.2.total_cmp(&a.2).then_with(|| recency(&a.0, &b.0)));
        }
        ranked.truncate(limit);
        ranked.into_iter().map(|(mut memory, signals, score, relevance, mut activation)| {
            let mut matched_by = Vec::new();
            if signals.keyword.is_some() { matched_by.push("keyword".into()); }
            if signals.semantic.is_some() { matched_by.push("semantic".into()); }
            let matched = |values: &[String]| -> Vec<String> { values.iter().filter(|value| terms.contains(&normalize_term(value))).cloned().collect() };
            let topics = if mode == Mode::Semantic { Vec::new() } else { matched(&memory.topics) };
            let entities = if mode == Mode::Semantic { Vec::new() } else { matched(&memory.entities) };
            if signals.structured.is_some() && !topics.is_empty() { matched_by.push("topic".into()); }
            if signals.structured.is_some() && !entities.is_empty() { matched_by.push("entity".into()); }
            let snippet_text = if let Some((_, hit)) = &signals.semantic && signals.keyword.is_none() {
                let size: Option<i64> = tx.query_row("SELECT chunk_chars FROM memory_embeddings WHERE memory_id=?1", [hit.id], |r| r.get(0))?;
                crate::embed::chunk(&memory.text, size.map(|n| n as usize).or(chunk_chars).unwrap_or(1500))
                    .parts.get(hit.chunk).copied().unwrap_or(&memory.text)
            } else { &memory.text };
            let snippet = snippet(snippet_text, &fts_terms);
            let derived_from = if memory.kind == Kind::Insight { Some(sources(&tx, &memory.id, &now)?) } else { None };
            if !request.include_text { memory.text.clear(); }
            activation.contribution = weights.activation * activation.value;
            let explain = request.explain.then(|| Explanation {
                keyword: Rank { rank: signals.keyword.map(|s| s.0), score: signals.keyword.map(|s| s.1) },
                semantic: SemanticRank { rank: signals.semantic.as_ref().map(|s| s.0),
                    score: signals.semantic.as_ref().map(|s| s.1.similarity),
                    similarity: signals.semantic.as_ref().map(|s| s.1.similarity),
                    chunk: signals.semantic.as_ref().map(|s| s.1.chunk) },
                topics, entities, fused: relevance, importance: weights.importance * memory.importance,
                activation, pinned: weights.pinned * f64::from(memory.pinned), weights,
            });
            Ok(RecallMatch { memory, snippet, score, matched_by, derived_from, explain })
        }).collect::<Result<Vec<_>>>().map(|results| (results, reembedding))
    }).await?;
    if touch {
        server.usage.record(
            results.iter().map(|item| item.memory.id.as_str()),
            Signal::Recall,
        );
    }
    if reembedding {
        degraded.push(Degraded {
            signal: "semantic".into(),
            reason: "reembedding".into(),
        });
    }
    Ok(RecallResult { results, degraded })
}

#[derive(Default)]
struct Signals {
    keyword: Option<(usize, f64)>,
    semantic: Option<(usize, semantic::Hit)>,
    structured: Option<usize>,
}

impl Signals {
    fn rrf(&self) -> f64 {
        self.keyword
            .map_or(0.0, |(rank, _)| 1.0 / (60.0 + rank as f64))
            + self
                .semantic
                .as_ref()
                .map_or(0.0, |(rank, _)| 1.0 / (60.0 + *rank as f64))
            + self
                .structured
                .map_or(0.0, |rank| 0.5 / (60.0 + rank as f64))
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
        Some(memory.updated_at.as_str()),
        usage.last_accessed_at.as_deref(),
        usage.last_used_at.as_deref(),
        if count_recall {
            usage.last_recalled_at.as_deref()
        } else {
            None
        },
    ]
    .into_iter()
    .flatten()
    .max()
    .expect("created_at");
    let days = |time| {
        DateTime::parse_from_rfc3339(time).map_or(0.0, |time| {
            (now - time.to_utc()).num_milliseconds() as f64 / 86_400_000.0
        })
    };
    let latest = days(last).max(1.0 / 24.0);
    let lifetime = days(&memory.created_at).max(latest);
    let uses = memory.version
        + usage.access_count
        + usage.use_count
        + if count_recall { usage.recall_count } else { 0 };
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

pub(crate) fn sources(conn: &Connection, id: &str, now: &str) -> Result<Vec<Source>> {
    let mut stmt = conn.prepare_cached("SELECT l.to_id, m.status, m.expires_at FROM links l LEFT JOIN memories m ON m.public_id=l.to_id WHERE l.from_id=?1 AND l.relation='derived_from' ORDER BY l.to_id")?;
    let entries = stmt
        .query_map([id], |r| {
            let state: Option<String> = r.get(1)?;
            let expires_at: Option<String> = r.get(2)?;
            Ok(Source {
                id: r.get(0)?,
                state: model::effective_state(
                    state.as_deref().unwrap_or("purged"),
                    expires_at.as_deref(),
                    now,
                ),
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(entries)
}

#[derive(Debug, Default, Serialize, Deserialize, JsonSchema)]
pub struct ContextRequest {
    /// Scopes to brief; empty uses the default scope only.
    #[serde(default)]
    pub scopes: Vec<String>,
    /// Append relevant recall hits after the briefing.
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
    pub truncated: bool,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct ContextItem {
    pub section: String,
    pub id: String,
    pub scope: String,
    pub kind: Kind,
    pub summary: String,
}

impl Operation for ContextRequest {
    type Output = ContextResult;
    const META: Metadata = read_meta("context", &["context"], "memory_context");
}

pub(crate) async fn context(server: &Server, request: ContextRequest) -> Result<ContextResult> {
    let scopes = scopes(
        server,
        &request.scopes,
        request.default_scope.as_deref(),
        false,
    )?;
    let instant = model::now();
    let now = model::timestamp(instant);
    let cutoff = model::timestamp(instant - chrono::Duration::days(30));
    let count_recall = server.recall_counts_as_use;
    let conditions = conditions(scopes.clone(), &RecallRequest::default(), &now)?;
    let mut briefing = server.store.read(move |conn| {
        let mut stmt = conn.prepare(&format!("{SELECT_MEMORY} WHERE {} AND (m.pinned OR m.kind='insight' OR (m.created_at>=? AND m.importance>=0.7)) ORDER BY m.created_at DESC,m.public_id DESC", conditions.where_sql()))?;
        let mut pinned = Vec::new();
        let mut insights = Vec::new();
        let mut recent = Vec::new();
        for row in stmt.query_map(params_from_iter(conditions.values.into_iter().chain([Sql::Text(cutoff)])), |r| Ok(Stored::from_row(r, &now)?.memory))? {
            let memory = row?;
            if memory.pinned { pinned.push(memory); }
            else if memory.kind == Kind::Insight {
                let score = 0.6 * memory.importance + 0.4 * activation(&memory, instant, count_recall).value;
                insights.push((score, memory));
            } else { recent.push(memory); }
        }
        insights.sort_by(|a,b| b.0.total_cmp(&a.0).then_with(|| recency(&a.1,&b.1)));
        Ok(pinned.into_iter().map(|m| ("pinned",m)).chain(insights.into_iter().map(|(_,m)| ("insights",m))).chain(recent.into_iter().map(|m| ("recent",m))).collect::<Vec<_>>())
    }).await?;
    if let Some(query) = request.query {
        let recall = recall_in_scopes(
            server,
            RecallRequest {
                scopes,
                query,
                ..Default::default()
            },
            true,
            false,
        )
        .await?;
        briefing.extend(
            recall
                .results
                .into_iter()
                .map(|item| ("recall", item.memory)),
        );
    }
    let mut budget = request.budget.unwrap_or(4000) as usize;
    let mut result = ContextResult {
        items: Vec::new(),
        text: String::new(),
        truncated: false,
    };
    let mut seen = HashSet::new();
    for (section, memory) in briefing {
        if !seen.insert(memory.id.clone()) {
            continue;
        }
        let summary = memory
            .summary
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let line = format!("- [{}] {} ({})\n", memory.kind.as_str(), summary, memory.id);
        let len = line.chars().count();
        if len > budget {
            result.truncated = true;
            break;
        }
        budget -= len;
        result.text.push_str(&line);
        result.items.push(ContextItem {
            section: section.into(),
            id: memory.id,
            scope: memory.scope,
            kind: memory.kind,
            summary: memory.summary,
        });
    }
    Ok(result)
}
