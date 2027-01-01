//! What the UI's page of one entity pages through: `POST /ui/api/changes`, what happened to the
//! entity and the records that mention it, and `POST /ui/api/relations`, beyond the 100 nodes of
//! `graph`.

use std::collections::HashSet;

use axum::{
    Json,
    extract::{State, rejection::JsonRejection},
};
use serde::{Deserialize, Serialize};

use super::{
    ApiError, Ui,
    activity::{Change, DESCRIBED, describe, technical},
};
use crate::{
    error::{Error, Result},
    ops::{
        feed::{SELECT_EVENT, Visibility, visible_event},
        graph::{GraphEdge, GraphNode, relations_of},
    },
    retrieval::{Privacy, ScopeSelection},
};

type Body<T> = std::result::Result<Json<T>, JsonRejection>;
type Answer<T> = std::result::Result<Json<T>, ApiError>;

fn page_size(limit: Option<u32>) -> Result<usize> {
    let limit = limit.unwrap_or(50) as usize;
    if (1..=100).contains(&limit) {
        Ok(limit)
    } else {
        Err(Error::usage("limit must be from 1 to 100"))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ChangesRequest {
    /// Canonical `type:key`, an alias or the entity's ID.
    entity: String,
    limit: Option<u32>,
    /// Only events before this sequence number: the last one of the previous page.
    before: Option<i64>,
    privacy: Option<Privacy>,
}

#[derive(Serialize)]
pub(super) struct Changes {
    /// Newest first, as `activity` describes them; technical events are left out.
    events: Vec<Change>,
    /// Whether the retained history holds earlier ones.
    more: bool,
}

pub(super) async fn changes(State(ui): State<Ui>, body: Body<ChangesRequest>) -> Answer<Changes> {
    let Json(request) = body.map_err(|_| Error::usage("invalid changes parameters"))?;
    let limit = page_size(request.limit)?;
    let server = ui.server()?;
    let policy = server.policy.clone();
    let privacy = request.privacy.unwrap_or(server.default_privacy);
    let read = server.store.read(move |conn| {
        let tx = conn.unchecked_transaction()?;
        let visibility = Visibility::new(&tx, &policy, privacy, &[])?;
        let (entity, _) = relations_of(&tx, &visibility.policy, &request.entity)?;
        let mut own: HashSet<String> = tx
            .prepare_cached(
                "SELECT m.public_id FROM memory_entities me JOIN memories m ON m.id=me.memory_id
                JOIN entities e ON e.id=me.entity_id WHERE e.public_id=?1",
            )?
            .query_map([&entity.id], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        own.insert(entity.id);
        let mut events = Vec::new();
        let mut more = false;
        let mut statement = tx.prepare_cached(&format!(
            "{SELECT_EVENT} WHERE ?1 IS NULL OR e.seq<?1 ORDER BY e.seq DESC"
        ))?;
        let mut rows = statement.query([request.before])?;
        while let Some(row) = rows.next()? {
            let Some(mut event) = visible_event(&tx, &visibility, row, |kind, _| !technical(kind))?
            else {
                continue;
            };
            if !event.ids.iter().any(|id| own.contains(id)) {
                continue;
            }
            if events.len() == limit {
                more = true;
                break;
            }
            // An import can name a thousand records; those of the entity are the ones to describe.
            if event.ids.len() > DESCRIBED {
                event.ids.retain(|id| own.contains(id));
            }
            events.push(event);
        }
        Ok(Changes {
            events: describe(&tx, &visibility.policy, events)?,
            more,
        })
    });
    Ok(Json(ui.bounded(&server, read).await?))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RelationsRequest {
    /// Canonical `type:key`, an alias or the entity's ID.
    entity: String,
    limit: Option<u32>,
    #[serde(default)]
    offset: usize,
    privacy: Option<Privacy>,
}

#[derive(Serialize)]
pub(super) struct Relations {
    /// By relation and direction, then newest first.
    relations: Vec<Relation>,
    total: usize,
}

#[derive(Serialize)]
struct Relation {
    #[serde(flatten)]
    edge: GraphEdge,
    /// Whether it starts at the entity.
    outgoing: bool,
    other: GraphNode,
}

pub(super) async fn relations(
    State(ui): State<Ui>,
    body: Body<RelationsRequest>,
) -> Answer<Relations> {
    let Json(request) = body.map_err(|_| Error::usage("invalid relations parameters"))?;
    let limit = page_size(request.limit)?;
    let server = ui.server()?;
    let selection = ScopeSelection::broad(&server)
        .with_privacy(request.privacy.unwrap_or(server.default_privacy));
    let read = server.store.read(move |conn| {
        let tx = conn.unchecked_transaction()?;
        let (policy, _) = selection.neighbours(&tx)?;
        let (entity, found) = relations_of(&tx, &policy, &request.entity)?;
        let total = found.len();
        let relations = found
            .into_iter()
            .skip(request.offset)
            .take(limit)
            .map(|(edge, other)| Relation {
                outgoing: edge.from == entity.id,
                edge,
                other,
            })
            .collect();
        Ok(Relations { relations, total })
    });
    Ok(Json(ui.bounded(&server, read).await?))
}
