use std::{
    collections::{HashSet, VecDeque},
    sync::Mutex,
};

use rusqlite::{Connection, OptionalExtension, params_from_iter, types::Value as Sql};
use sha2::{Digest, Sha256};

use crate::{
    embed::{
        EmbedResult, Failure,
        worker::{meta, vector_blob},
    },
    error::Result,
    ops::read::Conditions,
    server::Server,
};

type Entry = ([u8; 32], Vec<f32>);

#[derive(Default)]
pub(crate) struct Cache(Mutex<VecDeque<Entry>>);

impl Cache {
    fn get(&self, key: &[u8; 32]) -> Option<Vec<f32>> {
        let mut entries = self.0.lock().unwrap();
        let index = entries.iter().position(|(k, _)| k == key)?;
        let entry = entries.remove(index)?;
        let vector = entry.1.clone();
        entries.push_front(entry);
        Some(vector)
    }

    fn insert(&self, key: [u8; 32], vector: Vec<f32>) {
        let mut entries = self.0.lock().unwrap();
        entries.retain(|(k, _)| *k != key);
        entries.push_front((key, vector));
        entries.truncate(1000);
    }

    pub(crate) fn clear(&self) {
        self.0.lock().unwrap().clear();
    }
}

pub(crate) struct Query {
    pub generation: Option<String>,
    pub vector: Vec<u8>,
}

pub(crate) struct Index {
    generation: Option<String>,
    dims: Option<usize>,
    active: bool,
    identity: Option<String>,
}

impl Index {
    pub(crate) fn load(conn: &Connection) -> Result<Self> {
        Ok(Self {
            generation: meta(conn, "embedding.generation")?,
            dims: meta(conn, "embedding.dims")?.and_then(|d| d.parse().ok()),
            active: crate::embed::worker::vectors_active(conn)?,
            identity: meta(conn, "embedding.fingerprint")?,
        })
    }
}

#[cfg(feature = "ui")]
pub(crate) async fn query(server: &Server, text: &str) -> Result<EmbedResult<Query>> {
    query_with_index(server, text, None).await
}

pub(crate) async fn query_with_index(
    server: &Server,
    text: &str,
    index: Option<Index>,
) -> Result<EmbedResult<Query>> {
    let Some(embed) = &server.embed else {
        return Ok(Err(Failure::new(
            "not_configured",
            "no embedding provider is configured",
            false,
        )));
    };
    if let Some(remaining) = embed.health().circuit_remaining() {
        let mut failure = Failure::new("circuit_open", "embedding endpoint circuit is open", true);
        failure.retry_after = Some(remaining);
        return Ok(Err(failure));
    }
    let Index {
        generation,
        dims,
        active,
        identity,
    } = match index {
        Some(index) => index,
        None => {
            server
                .store
                .read(|conn| {
                    let tx = conn.unchecked_transaction()?;
                    Index::load(&tx)
                })
                .await?
        }
    };
    if !active {
        return Ok(Err(embed.health().last_error.unwrap_or_else(|| {
            let (code, message) = match embed.local_status().map(|status| status.state) {
                Some("downloading") => ("model_downloading", "the local model is downloading"),
                Some("loading") => ("model_loading", "the local model is loading"),
                _ => (
                    "reembedding",
                    "waiting for the replacement embedding model to pass its probe",
                ),
            };
            Failure::new(code, message, true)
        })));
    }
    let input = embed.settings.query(text);
    let mut sha = Sha256::new();
    if let Some(generation) = &generation {
        sha.update(generation);
    }
    sha.update(input.as_bytes());
    let key = sha.finalize().into();
    if let Some(vector) = server.query_cache.get(&key) {
        return Ok(Ok(Query {
            generation,
            vector: vector_blob(&vector),
        }));
    }
    let response = tokio::time::timeout(server.semantic_budget, async {
        let mut vectors = embed.request(&[input]).await?;
        // A script can still see the previous index after a local backend has switched.
        // Do not compare or cache a freshly inferred vector against that older snapshot.
        if embed.settings.endpoint.is_none() && embed.local_identity() != identity {
            return Err(Failure::new(
                "reembedding",
                "the local model changed after this read began",
                true,
            ));
        }
        let vector = vectors.pop().expect("one input has one result");
        let dims = dims.unwrap_or(vector.len());
        embed.settings.normalize(vector, dims)
    })
    .await
    .unwrap_or_else(|_| {
        Err(Failure::new(
            "endpoint_timeout",
            format!(
                "semantic query budget expired ({} ms)",
                server.semantic_budget.as_millis()
            ),
            true,
        ))
    });
    embed.record(&response);
    Ok(response.map(|vector| {
        let blob = vector_blob(&vector);
        if dims.is_some() {
            server.query_cache.insert(key, vector);
        }
        Query {
            generation,
            vector: blob,
        }
    }))
}

#[derive(Clone, Debug)]
pub(super) struct Hit {
    pub id: i64,
    pub similarity: f64,
    pub chunk: usize,
    created_at: String,
    pub public_id: String,
}

impl Hit {
    pub fn order(a: &Self, b: &Self) -> std::cmp::Ordering {
        b.similarity
            .total_cmp(&a.similarity)
            .then_with(|| b.created_at.cmp(&a.created_at))
            .then_with(|| b.public_id.cmp(&a.public_id))
    }
}

pub(super) fn nearest(
    conn: &Connection,
    query: &Query,
    scopes: &[String],
    conditions: &Conditions,
    limit: usize,
) -> Result<Vec<Hit>> {
    let mut results = nearest_by_scope(conn, query, scopes, conditions, limit)?;
    results.truncate(limit);
    Ok(results)
}

/// Briefing fit is checked after ranking, so it needs every positive semantic candidate.
pub(super) fn briefing_hits(
    conn: &Connection,
    query: &Query,
    conditions: &Conditions,
) -> Result<Vec<Hit>> {
    if !vectors_current(conn, query)? {
        return Ok(Vec::new());
    }
    scan(conn, query, conditions, None)
}

fn vectors_current(conn: &Connection, query: &Query) -> Result<bool> {
    Ok(crate::embed::worker::vectors_active(conn)?
        && meta(conn, "embedding.generation")? == query.generation
        && crate::embed::queue::table_exists(conn)?)
}

fn nearest_by_scope(
    conn: &Connection,
    query: &Query,
    scopes: &[String],
    conditions: &Conditions,
    limit: usize,
) -> Result<Vec<Hit>> {
    if !vectors_current(conn, query)? {
        return Ok(Vec::new());
    }
    let mut results = Vec::new();
    let filter = conditions.where_sql();
    // D9: KNN over the scope's partition, over-fetched, then filtered. Filtering inside the KNN
    // (`rowid IN (…)`) would build the scope's whole filtered vector list on every query (17.4).
    // Every row of the KNN is returned, with `keep` telling whether its memory passes the filter,
    // so that `found < k` still means the partition is exhausted.
    let knn = format!(
        "WITH nearest AS MATERIALIZED (
            SELECT memory_id,chunk,distance FROM memory_vectors
            WHERE embedding MATCH ? AND k=? AND scope_id=?
        ) SELECT m.id,nearest.distance,nearest.chunk,m.created_at,m.public_id,
            CASE WHEN m.id IS NOT NULL AND ({filter}) THEN 1 ELSE 0 END AS keep
          FROM nearest LEFT JOIN memories m ON m.id=nearest.memory_id
          LEFT JOIN scopes s ON s.id=m.scope_id
          ORDER BY nearest.distance,m.created_at DESC,m.public_id DESC,nearest.chunk"
    );
    for scope in scopes {
        let Some(scope_id) = conn
            .query_row("SELECT id FROM scopes WHERE name=?1", [scope], |r| {
                r.get::<_, i64>(0)
            })
            .optional()?
        else {
            continue;
        };
        let mut k = (limit * 4).min(4096);
        loop {
            let mut stmt = conn.prepare_cached(&knn)?;
            let args = [
                Sql::Blob(query.vector.clone()),
                Sql::Integer(k as i64),
                Sql::Integer(scope_id),
            ]
            .into_iter()
            .chain(conditions.values.iter().cloned());
            let mut found = 0;
            let mut hits = Vec::new();
            let mut rows = stmt.query(params_from_iter(args))?;
            while let Some(row) = rows.next()? {
                found += 1;
                if row.get::<_, i64>(5)? == 1 {
                    hits.push(hit(row)?);
                }
            }
            let best = unique(hits, limit);
            // Rows beyond the KNN are no closer than its last row, so `limit` filtered memories
            // are final; with fewer, `found < k` means the partition has no more rows.
            if best.len() >= limit || found < k {
                results.extend(best);
                break;
            }
            if k == 4096 {
                // vec0 caps k. A scope full of multi-chunk memories can need more chunks.
                results.extend(scan(conn, query, conditions, Some((scope_id, limit)))?);
                break;
            }
            k = (k * 2).min(4096);
        }
    }
    results.sort_by(Hit::order);
    Ok(results)
}

fn scan(
    conn: &Connection,
    query: &Query,
    conditions: &Conditions,
    bounded: Option<(i64, usize)>,
) -> Result<Vec<Hit>> {
    let scope_filter = if bounded.is_some() {
        "v.scope_id=? AND "
    } else {
        ""
    };
    let filter = conditions.where_sql();
    let sql = format!("SELECT m.id,vec_distance_cosine(v.embedding,?) AS distance,v.chunk,m.created_at,m.public_id
        FROM memory_vectors v JOIN memories m ON m.id=v.memory_id JOIN scopes s ON s.id=m.scope_id
        WHERE {scope_filter}{filter} ORDER BY distance,m.created_at DESC,m.public_id DESC,v.chunk");
    let mut stmt = conn.prepare(&sql)?;
    let args = [Sql::Blob(query.vector.clone())]
        .into_iter()
        .chain(bounded.map(|(scope, _)| Sql::Integer(scope)))
        .chain(conditions.values.iter().cloned());
    let mut seen = HashSet::new();
    let mut results = Vec::new();
    for row in stmt.query_map(params_from_iter(args), hit)? {
        let row = row?;
        if bounded.is_none() && row.similarity <= 0.0 {
            break;
        }
        if seen.insert(row.id) {
            results.push(row);
        }
        if bounded.is_some_and(|(_, limit)| results.len() == limit) {
            break;
        }
    }
    Ok(results)
}

fn unique(hits: Vec<Hit>, limit: usize) -> Vec<Hit> {
    let mut seen = HashSet::new();
    hits.into_iter()
        .filter(|hit| seen.insert(hit.id))
        .take(limit)
        .collect()
}

fn hit(row: &rusqlite::Row<'_>) -> rusqlite::Result<Hit> {
    Ok(Hit {
        id: row.get(0)?,
        similarity: (1.0 - row.get::<_, f64>(1)?).clamp(-1.0, 1.0),
        chunk: row.get::<_, i64>(2)? as usize,
        created_at: row.get(3)?,
        public_id: row.get(4)?,
    })
}
