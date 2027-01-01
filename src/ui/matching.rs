//! What the UI's lists need beyond `query` and `recall`: `POST /ui/api/records` is `query` with
//! the newest change first, `POST /ui/api/search` ranks among the records of one type or state,
//! `POST /ui/api/tally` counts what a filter matches, and `POST /ui/api/failed` names the records
//! that could not be embedded.

use std::collections::{BTreeMap, BTreeSet};

use axum::{
    Json,
    extract::{State, rejection::JsonRejection},
};
use rusqlite::params_from_iter;
use serde::{Deserialize, Serialize};

use super::{ApiError, Ui, selected::selection};
use crate::{
    error::{Error, Result},
    model,
    ops::{
        query::{self, Narrow, QueryRequest, QueryResult},
        read::{Conditions, Filters, Warning},
    },
    retrieval::{self, Privacy, RecallRequest, RecallResult, ScopeSelection, add_scopes},
    server::Server,
    store::entities::filter_matches,
    views::Condition,
};

type Body<T> = std::result::Result<Json<T>, JsonRejection>;
type Answer<T> = std::result::Result<Json<T>, ApiError>;

#[derive(Default, Deserialize)]
struct NarrowRequest {
    #[serde(rename = "type")]
    type_name: Option<String>,
    /// Typed conditions as in `query`; they need a type.
    #[serde(default, rename = "where")]
    conditions: Vec<Condition>,
    /// Only records without a type.
    #[serde(default)]
    untyped: bool,
    /// Live by default, or expired, superseded, invalidated or inactive; for `search` only.
    state: Option<String>,
}

impl From<NarrowRequest> for Narrow {
    fn from(request: NarrowRequest) -> Self {
        Self {
            type_name: request.type_name,
            conditions: request.conditions,
            untyped: request.untyped,
            state: request.state,
        }
    }
}

#[derive(Deserialize)]
pub(super) struct SearchRequest {
    #[serde(flatten)]
    recall: RecallRequest,
    #[serde(flatten)]
    narrow: NarrowRequest,
    privacy: Option<Privacy>,
    #[serde(default)]
    exclude_scopes: Vec<String>,
}

/// `recall` with its explanation, among the records of a type that meet conditions.
pub(super) async fn search(
    State(ui): State<Ui>,
    body: Body<SearchRequest>,
) -> Answer<RecallResult> {
    let Json(request) = body.map_err(|_| Error::usage("invalid search parameters"))?;
    let server = ui.server()?;
    let result = ui.bounded(&server, async {
        let reader = super::excluding(&server, &request.exclude_scopes).await?;
        let server = reader.as_ref().unwrap_or(&server);
        let mut recall = request.recall;
        if recall.scopes.is_empty() && recall.default_scope.is_none() {
            recall.scopes.push("*".into());
        }
        recall.explain = true;
        let state = request.narrow.state.as_deref().unwrap_or("live");
        recall.include = Vec::from_iter((state != "live").then(|| state.to_owned()));
        let selection = ScopeSelection::for_retrieval(
            server,
            &recall.scopes,
            recall.default_scope.as_deref(),
            true,
        )?
        .with_privacy(request.privacy.unwrap_or(server.default_privacy));
        retrieval::recall_narrowed(server, recall, true, selection, request.narrow.into()).await
    });
    Ok(Json(result.await?))
}

/// `query` as it is, with the records changed last first unless the request orders them.
pub(super) async fn records(
    State(ui): State<Ui>,
    body: Body<serde_json::Value>,
) -> Answer<QueryResult> {
    let Json(mut params) = body.map_err(|_| Error::usage("invalid query parameters"))?;
    let except = super::take_exclusions(&mut params)?;
    let server = ui.server()?;
    let scoped = crate::ops::read_scope_override(&server, &params)?;
    let mut request: QueryRequest = query::decode_request(params)?;
    request.by_change =
        request.view.is_none() && request.order.is_none() && request.order_by.is_none();
    Ok(Json(
        ui.bounded(&server, async {
            let server = scoped.as_ref().unwrap_or(&server);
            let reader = super::excluding(server, &except).await?;
            query::query(reader.as_ref().unwrap_or(server), request).await
        })
        .await?,
    ))
}

#[derive(Deserialize)]
pub(super) struct TallyRequest {
    /// Scopes or patterns; empty means every allowed scope.
    #[serde(default)]
    scopes: Vec<String>,
    #[serde(flatten)]
    filters: Filters,
    #[serde(flatten)]
    narrow: NarrowRequest,
    privacy: Option<Privacy>,
    #[serde(default)]
    exclude_scopes: Vec<String>,
}

#[derive(Serialize)]
pub(super) struct Tally {
    /// Live records that match.
    records: i64,
    /// The same by type or, without one, by kind; largest first.
    groups: Vec<TallyGroup>,
    /// For a request with a `type`: how many of them have a value in each field.
    #[serde(skip_serializing_if = "Option::is_none")]
    fields: Option<BTreeMap<String, i64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    warnings: Option<[Warning; 1]>,
}

#[derive(Serialize)]
struct TallyGroup {
    #[serde(rename = "type")]
    type_name: Option<String>,
    kind: String,
    records: i64,
}

pub(super) async fn tally(State(ui): State<Ui>, body: Body<TallyRequest>) -> Answer<Tally> {
    let Json(request) = body.map_err(|_| Error::usage("invalid tally parameters"))?;
    let server = ui.server()?;
    Ok(Json(ui.bounded(&server, count(&server, request)).await?))
}

async fn count(server: &Server, request: TallyRequest) -> Result<Tally> {
    let reader = super::excluding(server, &request.exclude_scopes).await?;
    let server = reader.as_ref().unwrap_or(server);
    let selection = selection(server, &request.scopes)?
        .with_privacy(request.privacy.unwrap_or(server.default_privacy));
    let policy = server.policy.clone();
    let now = model::timestamp(model::now());
    let narrow = Narrow::from(request.narrow);
    server
        .store
        .read(move |conn| {
            let tx = conn.unchecked_transaction()?;
            let eligible = selection.eligible(&tx)?;
            let scopes = &eligible.names;
            let policy = policy.intersect_literals(scopes);
            let entities = filter_matches(&tx, &request.filters.entities)?;
            let mut conditions = Conditions::default();
            conditions.filters(request.filters, &entities)?;
            conditions.add(
                "m.status='live' AND (m.expires_at IS NULL OR m.expires_at>?)",
                [now.into()],
            );
            add_scopes(&mut conditions, scopes);
            narrow.apply(&tx, &policy, scopes, &mut conditions)?;
            let mut statement = tx.prepare(&format!(
                "SELECT m.type,m.kind,count(*) AS records FROM memories m
                JOIN scopes s ON s.id=m.scope_id WHERE {}
                GROUP BY m.type,m.kind ORDER BY records DESC,m.type,m.kind",
                conditions.where_sql()
            ))?;
            let groups = statement
                .query_map(params_from_iter(&conditions.values), |r| {
                    Ok(TallyGroup {
                        type_name: r.get(0)?,
                        kind: r.get(1)?,
                        records: r.get(2)?,
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let fields = if narrow.type_name.is_some() {
                let mut statement = tx.prepare(&format!(
                    "SELECT f.key,count(*) FROM memories m JOIN scopes s ON s.id=m.scope_id,
                    json_each(m.fields_json) f WHERE {} AND f.value IS NOT NULL GROUP BY f.key",
                    conditions.where_sql()
                ))?;
                let rows = statement.query_map(params_from_iter(&conditions.values), |r| {
                    Ok((r.get(0)?, r.get(1)?))
                })?;
                Some(rows.collect::<rusqlite::Result<_>>()?)
            } else {
                None
            };
            Ok(Tally {
                records: groups.iter().map(|group| group.records).sum(),
                groups,
                fields,
                warnings: eligible.warning().map(|warning| [warning]),
            })
        })
        .await
}

/// The most records `failed` names at once, as many as `get` takes.
const FAILED: usize = 100;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct FailedRequest {
    /// How many to leave out at the start.
    #[serde(default)]
    offset: usize,
    privacy: Option<Privacy>,
    #[serde(default)]
    scopes: Vec<String>,
    #[serde(default)]
    exclude_scopes: Vec<String>,
}

#[derive(Serialize)]
pub(super) struct Failed {
    /// The latest failures first; `get` tells each error.
    ids: Vec<String>,
    /// All of them, as `embeddings.status` counts.
    total: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    warnings: Option<[Warning; 1]>,
}

pub(super) async fn failed(State(ui): State<Ui>, body: Body<FailedRequest>) -> Answer<Failed> {
    let Json(FailedRequest {
        offset,
        privacy,
        scopes,
        exclude_scopes,
    }) = body.map_err(|_| Error::usage("invalid parameters"))?;
    let server = ui.server()?;
    let selection =
        selection(&server, &scopes)?.with_privacy(privacy.unwrap_or(server.default_privacy));
    let excluded: BTreeSet<_> = exclude_scopes.into_iter().collect();
    let read = server.store.read(move |conn| {
        let tx = conn.unchecked_transaction()?;
        let eligible = selection.eligible_where(&tx, |scope| !excluded.contains(scope))?;
        let mut statement = tx.prepare_cached(
            "SELECT m.public_id,s.name FROM memory_embeddings e JOIN memories m ON m.id=e.memory_id
            JOIN scopes s ON s.id=m.scope_id WHERE e.state='failed' AND m.status<>'forgotten'
            AND (SELECT value FROM meta WHERE key='embedding.enabled')='true'
            ORDER BY e.updated_at DESC,m.public_id",
        )?;
        let rows = statement.query_map([], |r| Ok((r.get(0)?, r.get::<_, String>(1)?)))?;
        let mut ids = Vec::new();
        for row in rows {
            let (id, scope): (String, _) = row?;
            if eligible.names.binary_search(&scope).is_ok() {
                ids.push(id);
            }
        }
        let total = ids.len();
        let ids = ids.into_iter().skip(offset).take(FAILED).collect();
        Ok(Failed {
            ids,
            total,
            warnings: eligible.warning().map(|warning| [warning]),
        })
    });
    Ok(Json(ui.bounded(&server, read).await?))
}
