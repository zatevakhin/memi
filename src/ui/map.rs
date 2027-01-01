use std::collections::{BTreeMap, HashMap, HashSet};

use axum::{
    Json,
    extract::{State, rejection::JsonRejection},
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use nalgebra::DMatrix;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{
    ApiError, Ui,
    map_terms::{self, RowText},
};
use crate::{
    embed::{queue::table_exists, worker::meta},
    error::{Error, Result},
    model,
    ops::read::Warning,
    retrieval::{Privacy, ScopeSelection, semantic},
    server::{ScopePolicy, Server},
    vocab::Catalog,
};

#[derive(Deserialize)]
pub(super) struct MapRequest {
    query: Option<String>,
    privacy: Option<Privacy>,
}

#[derive(Serialize)]
struct Row {
    id: String,
    scope: String,
    kind: String,
    #[serde(rename = "type")]
    type_name: Option<String>,
    state: String,
    summary: String,
}

#[derive(Serialize)]
pub(super) struct MapResult {
    rows: Vec<Row>,
    component_dim: usize,
    xy_f32le: String,
    components_f32le: String,
    terms: Vec<String>,
    row_terms_u32le: String,
    row_term_starts_u32le: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    query_xy_f32le: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    query_unavailable: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    warnings: Option<[Warning; 1]>,
}

struct Snapshot {
    generation: Option<String>,
    dims: usize,
    rows: Vec<Row>,
    /// The words people wrote or read of each row, outside the serialized `Row`.
    texts: Vec<RowText>,
    /// Keys of the entities of the rows, without their type.
    keys: HashSet<String>,
    vectors: Vec<f64>,
    warnings: Option<[Warning; 1]>,
}

pub(super) async fn project(
    State(ui): State<Ui>,
    body: std::result::Result<Json<MapRequest>, JsonRejection>,
) -> std::result::Result<Json<MapResult>, ApiError> {
    let Json(request) = body.map_err(|_| Error::usage("invalid map parameters"))?;
    let server = ui.server()?;
    Ok(Json(ui.bounded(&server, run(&server, request)).await?))
}

async fn run(server: &Server, request: MapRequest) -> Result<MapResult> {
    let policy = server.policy.clone();
    let selection = ScopeSelection::broad(server)
        .with_privacy(request.privacy.unwrap_or(server.default_privacy));
    let snapshot = server
        .store
        .read(move |conn| snapshot(conn, &policy, &selection))
        .await?;
    let query = if let Some(text) = request
        .query
        .as_deref()
        .filter(|text| !text.trim().is_empty())
    {
        Some(if snapshot.rows.len() < 2 {
            Err("no_basis")
        } else {
            match semantic::query(server, text).await? {
                Ok(query) if query.generation != snapshot.generation => Err("generation_changed"),
                Ok(query) => decode(&query.vector, snapshot.dims).ok_or("incompatible_vector"),
                Err(error) => Err(error.code),
            }
        })
    } else {
        None
    };
    tokio::task::spawn_blocking(move || fit(snapshot, query))
        .await
        .map_err(|_| Error::new("internal_error", "map projection failed"))
}

fn snapshot(
    conn: &Connection,
    policy: &ScopePolicy,
    selection: &ScopeSelection,
) -> Result<Snapshot> {
    let tx = conn.unchecked_transaction()?;
    let eligible = selection.eligible(&tx)?;
    let policy = policy.intersect_literals(&eligible.names);
    let generation = meta(&tx, "embedding.generation")?;
    let dims = meta(&tx, "embedding.dims")?
        .and_then(|value| value.parse().ok())
        .unwrap_or(0);
    let mut snapshot = Snapshot {
        generation,
        dims,
        rows: Vec::new(),
        texts: Vec::new(),
        keys: HashSet::new(),
        vectors: Vec::new(),
        warnings: eligible.warning().map(|warning| [warning]),
    };
    if dims == 0 || !table_exists(&tx)? {
        return Ok(snapshot);
    }
    let now = model::timestamp(model::now());
    let texts = string_fields(&Catalog::load(&tx)?.discoverable(&policy));
    let names = entity_names(&tx)?;
    let mut stmt = tx.prepare(
        "SELECT m.public_id,s.name,m.kind,m.status,m.expires_at,m.summary,v.embedding,
        m.topics_json,m.entities_json,m.type,m.summary_defaulted,m.fields_json,m.text
        FROM memory_vectors v JOIN memories m ON m.id=v.memory_id JOIN scopes s ON s.id=m.scope_id
        WHERE m.status<>'forgotten' ORDER BY m.public_id,v.chunk",
    )?;
    let mut rows = stmt.query([])?;
    let mut record: Option<(Row, RowText)> = None;
    let mut sum = vec![0.0; dims];
    while let Some(row) = rows.next()? {
        let scope: String = row.get(1)?;
        if !policy.allows(&scope) {
            continue;
        }
        let id: String = row.get(0)?;
        if record.as_ref().is_none_or(|(record, _)| record.id != id) {
            if let Some(record) = record.take() {
                snapshot.push(record, &mut sum);
            }
            let expires_at: Option<String> = row.get(4)?;
            let summary = model::default_summary(&row.get::<_, String>(5)?);
            let list = |index| -> Result<Vec<String>> {
                Ok(serde_json::from_str(&row.get::<_, String>(index)?).unwrap_or_default())
            };
            let type_name: Option<String> = row.get(9)?;
            let entities = list(8)?;
            let text = RowText {
                text: match type_name.as_deref() {
                    None => summary.clone(),
                    Some(name) => typed_text(
                        (!row.get::<_, bool>(10)?).then_some(summary.as_str()),
                        texts.get(name).map_or(&[], Vec::as_slice),
                        &row.get::<_, String>(11)?,
                        &row.get::<_, String>(12)?,
                    ),
                },
                topics: list(7)?,
                entities: entities
                    .iter()
                    .filter_map(|entity| names.get(entity).cloned())
                    .collect(),
            };
            snapshot.keys.extend(entities.iter().map(|entity| {
                let key = entity
                    .split_once(':')
                    .map_or(entity.as_str(), |(_, key)| key);
                key.to_lowercase()
            }));
            record = Some((
                Row {
                    id,
                    scope,
                    kind: row.get(2)?,
                    type_name,
                    state: model::effective_state(
                        &row.get::<_, String>(3)?,
                        expires_at.as_deref(),
                        &now,
                    ),
                    summary,
                },
                text,
            ));
        }
        if let Some(vector) = decode(&row.get::<_, Vec<u8>>(6)?, dims) {
            for (sum, value) in sum.iter_mut().zip(vector) {
                *sum += value;
            }
        }
    }
    if let Some(record) = record {
        snapshot.push(record, &mut sum);
    }
    Ok(snapshot)
}

/// The text fields of each type.
fn string_fields(catalog: &Catalog) -> HashMap<String, Vec<String>> {
    catalog
        .vocabularies
        .iter()
        .flat_map(|stored| &stored.definition.types)
        .map(|(name, ty)| {
            let fields = ty
                .fields
                .iter()
                .filter(|(_, def)| def.field_type == "string");
            (name.clone(), fields.map(|(name, _)| name.clone()).collect())
        })
        .collect()
}

/// The names of entities by `type:key`, for those that have one.
fn entity_names(conn: &Connection) -> Result<HashMap<String, String>> {
    let mut stmt = conn.prepare("SELECT type||':'||key,name FROM entities WHERE trim(name)<>''")?;
    let names = stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
    Ok(names.collect::<rusqlite::Result<_>>()?)
}

/// What a person wrote of a typed record: its summary, its text fields and its text. The summary
/// the engine makes for one names every field and value, so it is no such text.
fn typed_text(summary: Option<&str>, strings: &[String], fields: &str, text: &str) -> String {
    let fields: BTreeMap<String, Value> = serde_json::from_str(fields).unwrap_or_default();
    let mut parts: Vec<_> = summary.map(str::to_owned).into_iter().collect();
    let values = strings.iter().filter_map(|name| fields.get(name)?.as_str());
    parts.extend(values.chain([text]).map(model::default_summary));
    parts.join("\n")
}

impl Snapshot {
    fn push(&mut self, (row, text): (Row, RowText), sum: &mut [f64]) {
        // Normalizing the sum is equivalent to normalizing the equal-weight mean.
        let norm = sum.iter().map(|value| value * value).sum::<f64>().sqrt();
        if norm > 0.0 && norm.is_finite() {
            self.rows.push(row);
            self.texts.push(text);
            self.vectors.extend(sum.iter().map(|value| value / norm));
        }
        sum.fill(0.0);
    }
}

fn decode(blob: &[u8], dims: usize) -> Option<Vec<f64>> {
    if blob.len() != dims.checked_mul(4)? {
        return None;
    }
    // sqlite-vec reads native-endian float blobs. Only the HTTP encoding is always LE.
    let vector: Vec<_> = blob
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&word| f64::from(f32::from_ne_bytes(word)))
        .collect();
    vector
        .iter()
        .all(|value| value.is_finite())
        .then_some(vector)
}

fn fit(
    snapshot: Snapshot,
    query: Option<std::result::Result<Vec<f64>, &'static str>>,
) -> MapResult {
    let Snapshot {
        rows,
        texts,
        keys,
        dims,
        vectors,
        warnings,
        ..
    } = snapshot;
    let component_dim = 32.min(dims).min(rows.len());
    let mut mean = vec![0.0; dims];
    let mut axes = Vec::new();
    if rows.len() > 1 {
        for vector in vectors.chunks_exact(dims) {
            for (mean, value) in mean.iter_mut().zip(vector) {
                *mean += value;
            }
        }
        mean.iter_mut()
            .for_each(|value| *value /= rows.len() as f64);
        let centered = |r: usize, c: usize| vectors[r * dims + c] - mean[c];
        // Singular values of the centered rows, or the eigenvalues of their scatter matrix (the
        // squared singular values) once rows reach the dimension: a full SVD of a large store
        // is an order of magnitude slower than accumulating the small scatter matrix.
        let (values, v) = if rows.len() < dims {
            let svd = DMatrix::from_fn(rows.len(), dims, centered).svd_unordered(false, true);
            (svd.singular_values, svd.v_t.expect("requested PCA axes"))
        } else {
            let mut scatter = DMatrix::<f64>::zeros(dims, dims);
            for start in (0..rows.len()).step_by(4096) {
                let block = DMatrix::from_fn(dims, 4096.min(rows.len() - start), |c, r| {
                    centered(start + r, c)
                });
                scatter.gemm(1.0, &block, &block.transpose(), 1.0);
            }
            let eigen = scatter.symmetric_eigen();
            (eigen.eigenvalues, eigen.eigenvectors.transpose())
        };
        let mut order: Vec<_> = (0..values.len()).collect();
        order.sort_unstable_by(|&a, &b| values[b].total_cmp(&values[a]).then(a.cmp(&b)));
        // Unit input vectors can leave roundoff after centering even if all rows coincide. The
        // bound is relative to the largest value on either scale.
        let tolerance = values[order[0]].max(1.0) * f64::EPSILON * rows.len().max(dims) as f64;
        for &index in order.iter().take(component_dim) {
            if values[index] <= tolerance {
                break;
            }
            let axis = v.row(index);
            // Make the first largest-magnitude loading positive to fix the sign ambiguity.
            let (_, pivot) = axis
                .iter()
                .enumerate()
                .max_by(|(a, x), (b, y)| x.abs().total_cmp(&y.abs()).then(b.cmp(a)))
                .unwrap();
            axes.push(
                axis.iter()
                    .map(|value| if *pivot < 0.0 { -value } else { *value })
                    .collect::<Vec<_>>(),
            );
        }
    }
    let score = |vector: &[f64], axis: usize| -> f32 {
        axes.get(axis).map_or(0.0, |axis| {
            vector
                .iter()
                .zip(&mean)
                .zip(axis)
                .map(|((&value, &mean), &loading)| (value - mean) * loading)
                .sum::<f64>() as f32
        })
    };
    let mut xy = Vec::new();
    let mut components = Vec::new();
    if component_dim != 0 {
        for vector in vectors.chunks_exact(dims) {
            for c in 0..component_dim.max(2) {
                let bytes = score(vector, c).to_le_bytes();
                if c < 2 {
                    xy.extend(bytes);
                }
                if c < component_dim {
                    components.extend(bytes);
                }
            }
        }
    }
    let (query_xy_f32le, query_unavailable) = match query {
        None => (None, None),
        Some(Err(reason)) => (None, Some(reason)),
        Some(Ok(_)) if axes.is_empty() => (None, Some("no_basis")),
        Some(Ok(query)) => (
            Some(
                STANDARD.encode(
                    [
                        score(&query, 0).to_le_bytes(),
                        score(&query, 1).to_le_bytes(),
                    ]
                    .concat(),
                ),
            ),
            None,
        ),
    };
    let labels = map_terms::build(&texts, &keys);
    MapResult {
        rows,
        component_dim,
        xy_f32le: STANDARD.encode(xy),
        components_f32le: STANDARD.encode(components),
        terms: labels.terms,
        row_terms_u32le: labels.row_terms_u32le,
        row_term_starts_u32le: labels.row_term_starts_u32le,
        query_xy_f32le,
        query_unavailable,
        warnings,
    }
}

#[cfg(test)]
mod tests {
    use std::f64::consts::FRAC_1_SQRT_2 as U;

    use super::*;

    fn fit_rows(vectors: &[[f64; 3]], query: [f64; 3]) -> MapResult {
        let rows = (0..vectors.len())
            .map(|n| Row {
                id: n.to_string(),
                scope: "work".into(),
                kind: "note".into(),
                type_name: None,
                state: "live".into(),
                summary: String::new(),
            })
            .collect();
        let texts = (0..vectors.len()).map(|_| RowText::default()).collect();
        let snapshot = Snapshot {
            generation: None,
            dims: 3,
            rows,
            texts,
            keys: HashSet::new(),
            vectors: vectors.concat(),
            warnings: None,
        };
        fit(snapshot, Some(Ok(query.to_vec())))
    }

    fn floats(encoded: &str) -> Vec<f32> {
        let bytes = STANDARD.decode(encoded).unwrap();
        bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&word| f32::from_le_bytes(word))
            .collect()
    }

    fn close(actual: &[f32], expected: &[f32]) {
        assert_eq!(actual.len(), expected.len());
        for (a, b) in actual.iter().zip(expected) {
            assert!((a - b).abs() < 1e-6, "{actual:?} != {expected:?}");
        }
    }

    #[test]
    fn scatter_fit_matches_known_axes() {
        // Rows reach the dimension, so the scatter matrix is decomposed. The third axis is absent.
        let rows = [
            [U, U, 0.0],
            [-U, -U, 0.0],
            [0.0, 0.0, 0.5],
            [0.0, 0.0, -0.5],
        ];
        let result = fit_rows(&rows, [0.6, 0.8, 0.0]);
        assert_eq!(result.component_dim, 3);
        let components = floats(&result.components_f32le);
        close(
            &components,
            &[1.0, 0.0, 0.0, -1.0, 0.0, 0.0, 0.0, 0.5, 0.0, 0.0, -0.5, 0.0],
        );
        assert!(components.chunks(3).all(|row| row[2] == 0.0));
        close(
            &floats(&result.xy_f32le),
            &[1.0, 0.0, -1.0, 0.0, 0.0, 0.5, 0.0, -0.5],
        );
        let query = floats(result.query_xy_f32le.as_deref().unwrap());
        close(&query, &[(1.4 * U) as f32, 0.0]);
    }

    #[test]
    fn svd_fit_matches_known_axes() {
        // Fewer rows than dimensions keep the SVD. The one axis is (2, -1, 0) / sqrt(5).
        let result = fit_rows(&[[1.0, 0.0, 0.0], [0.0, 0.5, 0.0]], [1.0, 0.0, 0.0]);
        let score = (1.25 / 5f64.sqrt()) as f32;
        assert_eq!(result.component_dim, 2);
        let components = floats(&result.components_f32le);
        close(&components, &[score, 0.0, -score, 0.0]);
        assert!(components.chunks(2).all(|row| row[1] == 0.0));
        close(&floats(&result.xy_f32le), &[score, 0.0, -score, 0.0]);
        let query = floats(result.query_xy_f32le.as_deref().unwrap());
        close(&query, &[score, 0.0]);
    }
}
