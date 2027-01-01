use std::collections::HashMap;

use rusqlite::{Connection, params};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{
    ScopeSelection,
    semantic::{self, Hit, Query},
};
use crate::{
    embed::worker::{meta, vector_blob},
    error::{Error, Result},
    model::{self, Memory},
    ops::{
        Metadata, Operation,
        read::{Conditions, read_meta, validate_ids},
    },
    server::Server,
    store::{events::Outbox, records},
};

#[derive(Deserialize, Serialize, JsonSchema)]
pub struct SimilarRequest {
    /// ID of an embedded memory; use instead of text.
    pub id: Option<String>,
    /// Text to embed for comparison; use instead of an ID.
    pub text: Option<String>,
    /// Scopes or patterns (`*`, `prefix*`) to search; empty uses the default scope and global.
    #[serde(default)]
    pub scopes: Vec<String>,
    /// Override the session's default scope when scopes is empty.
    pub default_scope: Option<String>,
    /// Maximum results, from 1 to 100; defaults to 10.
    pub limit: Option<u32>,
    /// Minimum cosine similarity, from -1 to 1; defaults to 0.
    pub min_similarity: Option<f64>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
pub struct SimilarResult {
    pub results: Vec<SimilarMatch>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<crate::ops::read::Warning>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
pub struct SimilarMatch {
    #[serde(flatten)]
    pub memory: Memory,
    pub similarity: f64,
}

impl Operation for SimilarRequest {
    type Output = SimilarResult;
    const META: Metadata = read_meta("similar", &["similar"], "memory_similar");
}

fn conditions(now: &str, exclude: Option<i64>) -> Conditions {
    let mut conditions = Conditions::default();
    conditions.add(
        "m.status='live' AND (m.expires_at IS NULL OR m.expires_at>?)",
        [now.to_owned().into()],
    );
    if let Some(id) = exclude {
        conditions.add("m.id<>?", [id.into()]);
    }
    conditions
}

pub(crate) async fn similar(server: &Server, request: SimilarRequest) -> Result<SimilarResult> {
    let selection = ScopeSelection::new(
        server,
        &request.scopes,
        request.default_scope.as_deref(),
        true,
    )?;
    let query = similar_query(server, &request, None).await?;
    let policy = server.policy.clone();
    server
        .store
        .read(move |conn| {
            let tx = conn.unchecked_transaction()?;
            similar_on(&tx, &policy, request, selection, query)
        })
        .await
}

fn bounds(request: &SimilarRequest) -> Result<(usize, f64)> {
    let limit = request.limit.unwrap_or(10) as usize;
    let min = request.min_similarity.unwrap_or(0.0);
    if !(1..=100).contains(&limit) || !(-1.0..=1.0).contains(&min) {
        return Err(Error::usage(
            "limit must be 1 to 100 and min_similarity must be -1 to 1",
        ));
    }
    Ok((limit, min))
}

pub(crate) async fn similar_query(
    server: &Server,
    request: &SimilarRequest,
    index: Option<semantic::Index>,
) -> Result<Option<semantic::Query>> {
    bounds(request)?;
    match (&request.id, &request.text) {
        (Some(id), None) => {
            validate_ids(std::slice::from_ref(id))?;
            Ok(None)
        }
        (None, Some(text)) => Ok(Some(
            semantic::query_with_index(server, text, index)
                .await?
                .map_err(|error| {
                    Error::new("embedding_unavailable", error.message)
                        .with_details(serde_json::json!({"reason":error.code}))
                })?,
        )),
        _ => Err(Error::usage("provide either a memory ID or --query")),
    }
}

pub(crate) fn similar_on(
    conn: &Connection,
    policy: &crate::server::ScopePolicy,
    request: SimilarRequest,
    selection: ScopeSelection,
    query: Option<semantic::Query>,
) -> Result<SimilarResult> {
    let (limit, min) = bounds(&request)?;
    let now = model::timestamp(model::now());
    let eligible = selection.eligible(conn)?;
    let warnings = eligible.warning().into_iter().collect();
    let names = eligible.names;
    let hits = if let Some(query) = query {
        semantic::nearest(conn, &query, &names, &conditions(&now, None), limit)?
    } else {
        let id = request
            .id
            .as_ref()
            .ok_or_else(|| Error::usage("provide either a memory ID or --query"))?;
        validate_ids(std::slice::from_ref(id))?;
        let anchor = crate::ops::changes::get_required(conn, id, &now, policy)?;
        if anchor.embedding.reason.as_deref() == Some("type") {
            return Err(
                Error::new("embedding_unavailable", "this type is not embedded")
                    .with_details(serde_json::json!({"reason":"type"})),
            );
        }
        if anchor.embedding.state != "embedded" {
            return Err(Error::new("embedding_pending", "memory is not embedded"));
        }
        let rowid: i64 =
            conn.query_row("SELECT id FROM memories WHERE public_id=?1", [id], |r| {
                r.get(0)
            })?;
        let generation = meta(conn, "embedding.generation")?;
        let mut stmt =
            conn.prepare("SELECT embedding FROM memory_vectors WHERE memory_id=?1 ORDER BY chunk")?;
        let vectors = stmt
            .query_map([rowid], |r| r.get(0))?
            .collect::<rusqlite::Result<Vec<Vec<u8>>>>()?;
        nearest_for_chunks(
            conn,
            generation,
            vectors,
            &names,
            &conditions(&now, Some(rowid)),
            limit,
        )?
    };
    let mut results = Vec::new();
    for hit in hits.into_iter().filter(|hit| hit.similarity >= min) {
        if let Some(stored) = records::find(conn, &now, "WHERE m.id=?1", [hit.id])? {
            let mut memory = stored.memory;
            memory.text.clear();
            results.push(SimilarMatch {
                memory,
                similarity: hit.similarity,
            });
        }
    }
    Ok(SimilarResult { results, warnings })
}

fn nearest_for_chunks(
    conn: &Connection,
    generation: Option<String>,
    vectors: impl IntoIterator<Item = Vec<u8>>,
    names: &[String],
    filters: &Conditions,
    limit: usize,
) -> Result<Vec<Hit>> {
    let mut best = HashMap::<i64, Hit>::new();
    for vector in vectors {
        let query = Query {
            generation: generation.clone(),
            vector,
        };
        for hit in semantic::nearest(conn, &query, names, filters, limit)? {
            let id = hit.id;
            if best
                .get(&id)
                .is_none_or(|prior| hit.similarity > prior.similarity)
            {
                best.insert(id, hit);
            }
        }
    }
    let mut hits = best.into_values().collect::<Vec<_>>();
    hits.sort_by(Hit::order);
    hits.truncate(limit);
    Ok(hits)
}

/// A memory whose vectors are about to be committed by an embedding batch.
pub(crate) struct Embedded<'a> {
    pub rowid: i64,
    pub scope: i64,
    pub vectors: &'a [Vec<f32>],
    pub id: &'a str,
}

/// D9/D10: the near-duplicate KNN (`k = 5` per memory in its scope) runs on a reader snapshot
/// before the batch commits, so the writer transaction only re-checks and records pairs and stays
/// short (D7). Neighbours in the same batch are not committed yet, so they are compared in memory.
pub(crate) fn duplicate_candidates(
    conn: &Connection,
    now: &str,
    generation: &Option<String>,
    threshold: f64,
    batch: &[Embedded<'_>],
) -> Result<HashMap<i64, Vec<(String, f64)>>> {
    let mut found = HashMap::new();
    for item in batch {
        let Some(scope_name) = conn
            .query_row("SELECT name FROM scopes WHERE id=?1", [item.scope], |r| {
                r.get::<_, String>(0)
            })
            .optional()?
        else {
            continue;
        };
        let mut best = HashMap::<String, f64>::new();
        for hit in nearest_for_chunks(
            conn,
            generation.clone(),
            item.vectors.iter().map(|v| vector_blob(v)),
            &[scope_name],
            &conditions(now, Some(item.rowid)),
            5,
        )? {
            best.insert(hit.public_id, hit.similarity);
        }
        for other in batch
            .iter()
            .filter(|o| o.scope == item.scope && o.rowid != item.rowid)
        {
            let similarity = item
                .vectors
                .iter()
                .flat_map(|a| other.vectors.iter().map(move |b| cosine(a, b)))
                .fold(f64::NEG_INFINITY, f64::max);
            let entry = best.entry(other.id.to_owned()).or_insert(similarity);
            *entry = entry.max(similarity);
        }
        let mut hits = best.into_iter().collect::<Vec<_>>();
        hits.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| b.0.cmp(&a.0)));
        hits.truncate(5);
        hits.retain(|(_, similarity)| *similarity >= threshold);
        if !hits.is_empty() {
            found.insert(item.rowid, hits);
        }
    }
    Ok(found)
}

fn cosine(a: &[f32], b: &[f32]) -> f64 {
    // Vectors are L2-normalized before storage (D10), so the dot product is the cosine similarity.
    a.iter()
        .zip(b)
        .map(|(x, y)| f64::from(*x) * f64::from(*y))
        .sum::<f64>()
        .clamp(-1.0, 1.0)
}

/// Records candidate pairs inside the batch's writer transaction, after re-checking both memories:
/// a neighbour may have been changed, forgotten or purged since the reader snapshot.
pub(crate) fn record_duplicates(
    conn: &rusqlite::Transaction<'_>,
    outbox: &mut Outbox,
    now: &str,
    item: (i64, i64, &str),
    candidates: Vec<(String, f64)>,
) -> Result<()> {
    let (rowid, scope, id) = item;
    let live: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM memories WHERE id=?1 AND status='live'
            AND (expires_at IS NULL OR expires_at>?2))",
        params![rowid, now],
        |r| r.get(0),
    )?;
    if !live {
        return Ok(());
    }
    for (other, similarity) in candidates {
        let current: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM memories m JOIN memory_embeddings e ON e.memory_id=m.id
                WHERE m.public_id=?1 AND m.scope_id=?2 AND m.status='live'
                  AND (m.expires_at IS NULL OR m.expires_at>?3) AND e.state='embedded')",
            params![other, scope, now],
            |r| r.get(0),
        )?;
        if !current {
            continue;
        }
        let (a, b) = if id < other.as_str() {
            (id, other.as_str())
        } else {
            (other.as_str(), id)
        };
        if conn.execute("INSERT OR IGNORE INTO near_duplicates(a_id,b_id,similarity,detected_at) VALUES (?1,?2,?3,?4)", params![a, b, similarity, now])? > 0 {
            outbox.append(conn, now, "memory.near_duplicate", Some(scope), vec![a.into(), b.into()], serde_json::json!({"similarity":similarity}))?;
        }
    }
    Ok(())
}

use rusqlite::OptionalExtension;
