//! `POST /ui/api/entities`: the entities of some types, the most used or most connected first.

use std::{
    cmp::Reverse,
    collections::{BTreeMap, HashMap},
};

use axum::{
    Json,
    extract::{State, rejection::JsonRejection},
};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::{ApiError, Ui, overview, selected::Selected, selected::selection};
use crate::{
    error::{Error, Result},
    model,
    server::Server,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct EntitiesRequest {
    /// Entity types to keep; empty keeps all.
    #[serde(default, rename = "type")]
    types: Vec<String>,
    /// Canonical `type:key` strings to keep; empty keeps all.
    #[serde(default)]
    keys: Vec<String>,
    /// Case-insensitive substring of the key, an alias or the name.
    #[serde(rename = "match")]
    match_text: Option<String>,
    /// Scopes or patterns whose records and relations count; empty means every allowed scope.
    #[serde(default)]
    scopes: Vec<String>,
    #[serde(default)]
    order: Order,
    limit: Option<u32>,
    cursor: Option<String>,
    privacy: Option<crate::retrieval::Privacy>,
    #[serde(default)]
    exclude_scopes: Vec<String>,
}

#[derive(Clone, Copy, Default, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Order {
    /// By live records.
    #[default]
    Use,
    /// The order of the members in `overview`, with the number each has there.
    Connections,
}

#[derive(Serialize)]
pub(super) struct EntitiesResult {
    entities: Vec<Entry>,
    /// Entities that match, over all pages.
    total: usize,
    next_cursor: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    warnings: Vec<crate::ops::read::Warning>,
}

/// An entity visible in the selected scopes.
#[derive(Serialize)]
pub(super) struct Entry {
    #[serde(skip)]
    pub rowid: i64,
    pub id: String,
    pub key: String,
    #[serde(rename = "type")]
    pub type_name: String,
    pub name: Option<String>,
    pub aliases: Vec<String>,
    pub curated: bool,
    /// Live records that mention it.
    pub live: i64,
    /// Those in each other state that occurs, forgotten ones left out.
    pub not_live: BTreeMap<String, i64>,
    /// Records that mention it and are not forgotten, as in `entity.show`.
    pub memories: i64,
    pub relations: i64,
    /// Live records and visible entities it is directly connected to, when that is the order.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub connections: Option<usize>,
}

/// The place of an entity in a list, also the cursor of the page that ends with it.
type Place = (bool, Reverse<usize>, Reverse<i64>, Reverse<i64>, String);

impl Entry {
    /// Whether records mention it and none of them is live.
    pub fn is_past(&self) -> bool {
        self.live == 0 && self.memories > 0
    }

    /// By connections, if they are known, those of the past last; then the order of `visible`.
    fn place(&self) -> Place {
        (
            self.connections.is_some() && self.is_past(),
            Reverse(self.connections.unwrap_or(0)),
            Reverse(self.live),
            Reverse(self.memories),
            self.key.clone(),
        )
    }
}

/// Every visible entity (the rule of `entity.list`): mentioned by a record that is not
/// forgotten or an end of a relation in the selected scopes, or curated when `every` scope is
/// read. Ordered by live records, then by all records, then by key; aliases and `not_live` are
/// left empty.
pub(super) fn visible(
    conn: &Connection,
    selected: &Selected,
    every: bool,
    now: &str,
) -> Result<Vec<Entry>> {
    let mut statement = conn.prepare_cached(
        "WITH chosen AS MATERIALIZED (SELECT value AS id FROM json_each(?1)),
        allowed AS MATERIALIZED (SELECT value AS id FROM json_each(?2)),
        mentioned AS (
            SELECT me.entity_id, count(*) AS memories,
                sum(m.status='live' AND (m.expires_at IS NULL OR m.expires_at>?3)) AS live
            FROM memories m JOIN memory_entities me ON me.memory_id=m.id
            WHERE m.status<>'forgotten' AND m.scope_id IN (SELECT id FROM chosen)
            GROUP BY me.entity_id),
        shown AS (
            SELECT r.id,r.from_kind,r.from_id,r.to_kind,r.to_id FROM relations r
            WHERE (r.from_kind='entity' OR r.to_kind='entity')
            AND r.scope_id IN (SELECT id FROM chosen)
            AND NOT EXISTS (SELECT 1 FROM memories f WHERE r.from_kind='memory'
                AND f.public_id=r.from_id AND f.scope_id NOT IN (SELECT id FROM allowed))
            AND NOT EXISTS (SELECT 1 FROM memories t WHERE r.to_kind='memory'
                AND t.public_id=r.to_id AND t.scope_id NOT IN (SELECT id FROM allowed))),
        related AS (
            SELECT end_id, count(*) AS relations FROM (
                SELECT id, from_id AS end_id FROM shown WHERE from_kind='entity'
                UNION SELECT id, to_id FROM shown WHERE to_kind='entity')
            GROUP BY end_id)
        SELECT e.id,e.public_id,e.type||':'||e.key AS full_key,e.type,e.name,e.curated,
            coalesce(n.live,0) AS live,coalesce(n.memories,0) AS memories,
            coalesce(r.relations,0) AS relations
        FROM entities e LEFT JOIN mentioned n ON n.entity_id=e.id
        LEFT JOIN related r ON r.end_id=e.public_id
        WHERE n.memories>0 OR r.relations>0 OR (?4 AND e.curated)
        ORDER BY live DESC,memories DESC,full_key",
    )?;
    Ok(statement
        .query_map(params![selected.ids, selected.allowed, now, every], |r| {
            Ok(Entry {
                rowid: r.get(0)?,
                id: r.get(1)?,
                key: r.get(2)?,
                type_name: r.get(3)?,
                name: r.get(4)?,
                aliases: Vec::new(),
                curated: r.get(5)?,
                live: r.get(6)?,
                not_live: BTreeMap::new(),
                memories: r.get(7)?,
                relations: r.get(8)?,
                connections: None,
            })
        })?
        .collect::<rusqlite::Result<_>>()?)
}

fn aliases(conn: &Connection) -> Result<HashMap<i64, Vec<String>>> {
    let mut found: HashMap<i64, Vec<String>> = HashMap::new();
    let mut statement = conn
        .prepare_cached("SELECT entity_id,type||':'||alias FROM entity_aliases ORDER BY alias")?;
    for row in statement.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))? {
        let (entity, alias) = row?;
        found.entry(entity).or_default().push(alias);
    }
    Ok(found)
}

/// How many records in the selected scopes mention an entity, by state, without the live and the
/// forgotten ones.
fn not_live(
    conn: &Connection,
    entity: i64,
    selected: &Selected,
    now: &str,
) -> Result<BTreeMap<String, i64>> {
    let mut statement = conn.prepare_cached(
        "SELECT CASE m.status WHEN 'live' THEN 'expired' ELSE m.status END AS state,count(*)
        FROM memory_entities me JOIN memories m ON m.id=me.memory_id
        WHERE me.entity_id=?1 AND m.status<>'forgotten'
        AND (m.status<>'live' OR m.expires_at<=?2)
        AND m.scope_id IN (SELECT value FROM json_each(?3)) GROUP BY state",
    )?;
    let rows = statement.query_map(params![entity, now, selected.ids], |r| {
        Ok((r.get(0)?, r.get(1)?))
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub(super) async fn list(
    State(ui): State<Ui>,
    body: std::result::Result<Json<EntitiesRequest>, JsonRejection>,
) -> std::result::Result<Json<EntitiesResult>, ApiError> {
    let Json(request) = body.map_err(|_| Error::usage("invalid entities parameters"))?;
    let server = ui.server()?;
    Ok(Json(ui.bounded(&server, run(&server, request)).await?))
}

async fn run(server: &Server, request: EntitiesRequest) -> Result<EntitiesResult> {
    let limit = request.limit.unwrap_or(50) as usize;
    if !(1..=100).contains(&limit) {
        return Err(Error::usage("limit must be from 1 to 100"));
    }
    use crate::ops::query::{cursor_binding, cursor_position, restart};
    let reader = super::excluding(server, &request.exclude_scopes).await?;
    let server = reader.as_ref().unwrap_or(server);
    let privacy = request.privacy.unwrap_or(server.default_privacy);
    let needle = request.match_text.as_deref().map(str::to_lowercase);
    let selection = selection(server, &request.scopes)?.with_privacy(privacy);
    let policy = server.policy.clone();
    let now = model::timestamp(model::now());
    server
        .store
        .read(move |conn| {
            let tx = conn.unchecked_transaction()?;
            let eligible = selection.eligible(&tx)?;
            let binding = cursor_binding(json!({
                "privacy": privacy, "scopes": eligible.names, "policy": policy.fingerprint(),
                "selectors": request.scopes, "types": request.types, "keys": request.keys,
                "match": needle, "order": matches!(request.order, Order::Connections),
            }));
            let after: Option<Place> = request
                .cursor
                .as_deref()
                .map(|cursor| {
                    serde_json::from_str(cursor_position(cursor, &binding)?).map_err(|_| restart())
                })
                .transpose()?;
            let policy = policy.intersect_literals(&eligible.names);
            let selected = Selected::from_names(&tx, &eligible.names, &policy)?;
            let mut aliases = aliases(&tx)?;
            let matches = |entry: &Entry| {
                (request.types.is_empty() || request.types.contains(&entry.type_name))
                    && (request.keys.is_empty() || request.keys.contains(&entry.key))
                    && needle.as_ref().is_none_or(|needle| {
                        std::iter::once(&entry.key)
                            .chain(&entry.aliases)
                            .chain(&entry.name)
                            .any(|text| text.to_lowercase().contains(needle))
                    })
            };
            let every = request.scopes.is_empty() || request.scopes == ["*"];
            let mut found = match request.order {
                Order::Use => visible(&tx, &selected, every, &now)?,
                Order::Connections => overview::entities(&tx, &selected, every, &policy, &now)?,
            };
            for entry in &mut found {
                entry.aliases = aliases.remove(&entry.rowid).unwrap_or_default();
            }
            found.retain(matches);
            let total = found.len();
            let start = after.map_or(0, |after| {
                found.partition_point(|entry| entry.place() <= after)
            });
            let mut entities: Vec<_> = found.into_iter().skip(start).take(limit + 1).collect();
            let next_cursor = (entities.len() > limit).then(|| {
                entities.truncate(limit);
                format!("{binding}.{}", json!(entities[limit - 1].place()))
            });
            for entry in entities.iter_mut().filter(|e| e.live < e.memories) {
                entry.not_live = not_live(&tx, entry.rowid, &selected, &now)?;
            }
            Ok(EntitiesResult {
                entities,
                total,
                next_cursor,
                warnings: eligible.warning().into_iter().collect(),
            })
        })
        .await
}
