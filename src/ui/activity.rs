//! `GET /ui/api/activity`: the last changes that pass a filter, then live ones, as one SSE
//! stream. The stored feed is the only source; the store's broadcast just says when to read on,
//! so a burst or a slow browser delays events but never loses or repeats one.

use std::{
    collections::{BTreeSet, HashMap},
    convert::Infallible,
};

use axum::{
    extract::{Query, State, rejection::QueryRejection},
    http::HeaderMap,
    response::sse::{Event as Frame, Sse},
};
use rusqlite::{Connection, Row, params};
use serde::Serialize;
use serde_json::json;
use tokio::sync::{broadcast::error::RecvError, mpsc};
use tokio_stream::wrappers::ReceiverStream;

use super::{
    ApiError, Ui,
    selected::selection,
    title::{self, Untitled},
};
use crate::{
    error::{Error, Result},
    model,
    ops::{
        feed::{SELECT_EVENT, Visibility, bounds, visible_event, warnings},
        read::Warning,
    },
    retrieval::Privacy,
    server::{ScopePolicy, Server},
    store::{self, events::Event},
};

/// The most events a stream opens with, and the events read at once after that.
const LAST: usize = 200;
/// Records described per event; an import or a sync can name a thousand.
pub(super) const DESCRIBED: usize = 20;

#[derive(Clone)]
struct Filter {
    last: usize,
    kinds: Vec<String>,
    scopes: Vec<String>,
    exclude_scopes: Vec<String>,
    privacy: Privacy,
    resume: Option<i64>,
    checkpoints: bool,
    technical: bool,
    /// Record types, and kinds of records without a type.
    types: Vec<String>,
    untyped: Vec<String>,
}

/// Work of the engine itself, not a change somebody made.
pub(super) fn technical(kind: &str) -> bool {
    kind.starts_with("embedding.") || kind == "memory.near_duplicate"
}

impl Filter {
    fn parse(server: &Server, parameters: Vec<(String, String)>) -> Result<Self> {
        let mut filter = Self {
            last: LAST,
            kinds: Vec::new(),
            scopes: Vec::new(),
            exclude_scopes: Vec::new(),
            privacy: server.default_privacy,
            resume: None,
            checkpoints: false,
            technical: false,
            types: Vec::new(),
            untyped: Vec::new(),
        };
        for (name, value) in parameters {
            match name.as_str() {
                "last" => {
                    filter.last = value
                        .parse()
                        .ok()
                        .filter(|last| *last <= LAST)
                        .ok_or_else(|| Error::usage(format!("last must be from 0 to {LAST}")))?;
                }
                "kind" => filter.kinds.push(value),
                "scope" => filter.scopes.push(value),
                "exclude_scopes" => filter.exclude_scopes.push(value),
                "privacy" => {
                    filter.privacy = crate::ops::parse_read_privacy(&json!(value))?;
                    filter.checkpoints = true;
                }
                "resume" => {
                    filter.resume = Some(sequence(&value)?);
                    filter.checkpoints = true;
                }
                "type" => filter.types.push(value),
                "untyped" => filter.untyped.push(value),
                "technical" => {
                    filter.technical = value
                        .parse()
                        .map_err(|_| Error::usage("technical must be true or false"))?;
                }
                _ => return Err(Error::usage("unknown activity parameter")),
            }
        }
        selection(server, &filter.scopes)?;
        Ok(filter)
    }

    /// Technical events pass when asked for as such or by their kind, others unless other kinds are named.
    fn accepts(&self, kind: &str, scope: Option<&str>) -> bool {
        let named = self.kinds.iter().any(|wanted| wanted == kind);
        let unnamed = if technical(kind) {
            self.technical
        } else {
            self.kinds.is_empty()
        };
        (named || unnamed)
            && (self.scopes.is_empty() || scope.is_some_and(|scope| self.selects(scope)))
    }

    fn selects(&self, scope: &str) -> bool {
        self.scopes.is_empty()
            || self
                .scopes
                .iter()
                .any(|pattern| model::scope_matches(pattern, scope))
    }

    /// Whether a visible record of the event is of a wanted type or, without a type, of a wanted kind.
    fn names_type(&self, conn: &Connection, policy: &ScopePolicy, ids: &[String]) -> Result<bool> {
        if self.types.is_empty() && self.untyped.is_empty() {
            return Ok(true);
        }
        let mut statement = conn.prepare_cached(
            "SELECT s.name FROM memories m JOIN scopes s ON s.id=m.scope_id
            WHERE m.public_id IN (SELECT value FROM json_each(?1))
            AND (m.type IN (SELECT value FROM json_each(?2))
                OR m.type IS NULL AND m.kind IN (SELECT value FROM json_each(?3)))",
        )?;
        let mut rows = statement.query(params![
            json!(ids).to_string(),
            json!(self.types).to_string(),
            json!(self.untyped).to_string()
        ])?;
        while let Some(row) = rows.next()? {
            if policy.allows(&row.get::<_, String>(0)?) {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

/// What the stream opens with. It replaces whatever the page showed before.
#[derive(Serialize)]
struct Recent {
    /// Oldest first, like the live events that follow.
    events: Vec<Change>,
    /// The time since which no matching event is missing; null when none ever was.
    covers_from: Option<String>,
    /// Whether the browser asked to resume from a cursor the history no longer covers.
    expired: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    reset: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    warnings: Vec<Warning>,
}

/// A feed event with what a person needs to recognise its records and entities.
#[derive(Serialize)]
pub(super) struct Change {
    #[serde(flatten)]
    pub event: Event,
    /// The records of `ids` as they are now; one that is purged or not allowed is absent.
    records: Vec<Record>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    entities: Vec<Entity>,
    /// IDs after the first 20, which are not described.
    undescribed: usize,
}

#[derive(Clone, Serialize)]
struct Record {
    id: String,
    scope: String,
    kind: String,
    #[serde(rename = "type")]
    type_name: Option<String>,
    state: String,
    summary: String,
    #[serde(flatten)]
    untitled: Untitled,
}

#[derive(Clone, Serialize)]
struct Entity {
    id: String,
    key: String,
    name: Option<String>,
}

enum Page {
    Recent(Recent),
    More {
        events: Vec<Change>,
        warnings: Vec<Warning>,
        reset: bool,
        checkpoint: bool,
    },
}

/// Invalidate old enriched rows if a scope was changed and is now excluded, including
/// changes committed while disconnected. Do not send the scope name with the notice.
fn invalidate(conn: &Connection, visibility: &Visibility, since: i64, next: i64) -> Result<bool> {
    if visibility.omitted.is_empty() {
        return Ok(false);
    }
    let mut statement = conn.prepare_cached(
        "SELECT s.name FROM events e JOIN scopes s ON s.id=e.scope_id
         WHERE e.seq>?1 AND e.seq<=?2 AND e.kind='scope.updated'",
    )?;
    let mut rows = statement.query(params![since, next])?;
    while let Some(row) = rows.next()? {
        if visibility.omitted.contains_key(&row.get::<_, String>(0)?) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Reads one page in one transaction: after `cursor`, or the recent events without one or when
/// the history no longer covers it. Returns the next cursor and whether it is the feed's head.
fn page(
    conn: &Connection,
    filter: &Filter,
    policy: &ScopePolicy,
    cursor: Option<i64>,
    opening: bool,
) -> Result<(Page, i64, bool)> {
    let tx = conn.unchecked_transaction()?;
    let (oldest, newest) = bounds(&tx)?;
    let literals: Vec<_> = filter
        .scopes
        .iter()
        .filter(|s| !model::is_scope_pattern(s))
        .cloned()
        .collect();
    let policy = super::policy_except(&tx, policy, &filter.exclude_scopes)?;
    let visibility = Visibility::new(&tx, &policy, filter.privacy, &literals)?;
    let warnings = warnings(&visibility.omitted, |scope| filter.selects(scope));
    let wanted = |row: &Row<'_>| -> Result<Option<Event>> {
        let event = visible_event(&tx, &visibility, row, |kind, scope| {
            filter.accepts(kind, scope)
        })?;
        Ok(match event {
            Some(event) if filter.names_type(&tx, &visibility.policy, &event.ids)? => Some(event),
            _ => None,
        })
    };
    // A cursor beyond the head belongs to another store.
    let valid = cursor.filter(|since| (oldest.saturating_sub(1)..=newest).contains(since));
    if let Some(since) = valid.filter(|_| !(opening && filter.resume.is_some())) {
        let mut events = Vec::new();
        let mut next = newest;
        let mut statement =
            tx.prepare_cached(&format!("{SELECT_EVENT} WHERE e.seq>?1 ORDER BY e.seq"))?;
        let mut rows = statement.query([since])?;
        while let Some(row) = rows.next()? {
            if let Some(event) = wanted(row)? {
                next = event.seq;
                events.push(event);
                if events.len() == LAST {
                    break;
                }
                next = newest;
            }
        }
        let more = Page::More {
            events: describe(&tx, &visibility.policy, events)?,
            warnings,
            reset: invalidate(&tx, &visibility, since, next)?,
            checkpoint: filter.checkpoints || !visibility.omitted.is_empty(),
        };
        return Ok((more, next, next == newest));
    }
    let mut events = Vec::new();
    let mut cut = false;
    let mut statement = tx.prepare_cached(&format!(
        "{SELECT_EVENT} WHERE e.seq>?1 ORDER BY e.seq DESC"
    ))?;
    let mut rows = statement.query([valid.unwrap_or(0)])?;
    while let Some(row) = rows.next()? {
        if let Some(event) = wanted(row)? {
            if events.len() == filter.last {
                cut = true;
                break;
            }
            events.push(event);
        }
    }
    events.reverse();
    let covers_from = if cut {
        Some(match events.first() {
            Some(event) => event.time.clone(),
            None => model::timestamp(model::now()),
        })
    } else if valid.is_none() && oldest > 1 {
        let time = tx.query_row(
            "SELECT time FROM events WHERE seq=?1",
            params![oldest],
            |r| r.get(0),
        );
        // Without a retained event, everything up to now has been removed.
        Some(
            rusqlite::OptionalExtension::optional(time)?
                .unwrap_or_else(|| model::timestamp(model::now())),
        )
    } else {
        None
    };
    let recent = Page::Recent(Recent {
        events: describe(&tx, &visibility.policy, events)?,
        covers_from,
        expired: cursor.is_some() && (valid.is_none() || cut),
        reset: match valid {
            Some(since) => invalidate(&tx, &visibility, since, newest)?,
            None => cursor.is_some(),
        },
        warnings,
    });
    Ok((recent, newest, true))
}

pub(super) fn describe(
    conn: &Connection,
    policy: &ScopePolicy,
    events: Vec<Event>,
) -> Result<Vec<Change>> {
    let ids: BTreeSet<&str> = events
        .iter()
        .flat_map(|event| event.ids.iter().take(DESCRIBED))
        .map(String::as_str)
        .collect();
    let ids = json!(ids).to_string();
    let now = model::timestamp(model::now());
    let mut records = HashMap::new();
    let mut statement = conn.prepare_cached(&format!(
        "SELECT m.public_id,s.name,m.kind,m.type,m.status,m.expires_at,m.summary,{} FROM memories m
        JOIN scopes s ON s.id=m.scope_id WHERE m.public_id IN (SELECT value FROM json_each(?1))",
        title::COLUMNS
    ))?;
    let mut rows = statement.query([&ids])?;
    while let Some(row) = rows.next()? {
        let scope: String = row.get(1)?;
        if !policy.allows(&scope) {
            continue;
        }
        let id: String = row.get(0)?;
        let expires_at: Option<String> = row.get(5)?;
        records.insert(
            id.clone(),
            Record {
                id,
                scope,
                kind: row.get(2)?,
                type_name: row.get(3)?,
                state: model::effective_state(
                    &row.get::<_, String>(4)?,
                    expires_at.as_deref(),
                    &now,
                ),
                summary: model::default_summary(&row.get::<_, String>(6)?),
                untitled: Untitled::read(row, 7)?,
            },
        );
    }
    let mut entities = HashMap::new();
    let mut statement = conn.prepare_cached(
        "SELECT id,public_id,type||':'||key,name,curated FROM entities
        WHERE public_id IN (SELECT value FROM json_each(?1))",
    )?;
    let mut rows = statement.query([&ids])?;
    while let Some(row) = rows.next()? {
        let id: String = row.get(1)?;
        if store::entities::visible(conn, row.get(0)?, &id, row.get(4)?, policy)? {
            entities.insert(
                id.clone(),
                Entity {
                    id,
                    key: row.get(2)?,
                    name: row.get(3)?,
                },
            );
        }
    }
    Ok(events
        .into_iter()
        .map(|event| {
            let named = || event.ids.iter().take(DESCRIBED);
            Change {
                records: named().filter_map(|id| records.get(id).cloned()).collect(),
                entities: named().filter_map(|id| entities.get(id).cloned()).collect(),
                undescribed: event.ids.len().saturating_sub(DESCRIBED),
                event,
            }
        })
        .collect())
}

/// The cursor a reconnecting browser sends.
fn last_event_id(headers: &HeaderMap) -> Result<Option<i64>> {
    headers
        .get("last-event-id")
        .map(|header| {
            sequence(header.to_str().unwrap_or_default())
                .map_err(|_| Error::usage("Last-Event-ID must be a nonnegative event sequence"))
        })
        .transpose()
}

fn sequence(value: &str) -> Result<i64> {
    value
        .parse()
        .ok()
        .filter(|seq| *seq >= 0)
        .ok_or_else(|| Error::usage("activity cursor must be a nonnegative event sequence"))
}

fn data(frame: Frame, value: impl Serialize) -> Result<Frame> {
    frame
        .json_data(value)
        .map_err(|_| Error::new("internal_error", "cannot encode event frame"))
}

type Frames = mpsc::Sender<std::result::Result<Frame, Infallible>>;

fn omission_counts(warnings: &[Warning]) -> std::collections::BTreeMap<Privacy, usize> {
    warnings
        .first()
        .map(|warning| warning.counts.clone())
        .unwrap_or_default()
}

/// Sends until the browser is gone or the store closes.
async fn run(server: &Server, filter: &Filter, resume: Option<i64>, frames: &Frames) -> Result<()> {
    // Subscribe before the first read, so that no change falls between it and the wait.
    let mut changes = server.store.subscribe();
    let mut cursor = resume.or(filter.resume);
    let mut opening = true;
    let mut current_omissions = std::collections::BTreeMap::new();
    loop {
        let (page, next, head) = {
            let (filter, policy) = (filter.clone(), server.policy.clone());
            server
                .store
                .read(move |conn| page(conn, &filter, &policy, cursor, opening))
                .await?
        };
        let mut out = Vec::new();
        match page {
            Page::Recent(recent) => {
                let frame = Frame::default().event("recent").id(next.to_string());
                current_omissions = omission_counts(&recent.warnings);
                out.push(data(frame, recent)?);
            }
            Page::More {
                events,
                warnings,
                reset,
                checkpoint,
            } => {
                if opening {
                    let frame = Frame::default()
                        .event("ready")
                        .id(cursor.unwrap_or(0).to_string());
                    out.push(data(frame, json!({}))?);
                }
                let omissions = omission_counts(&warnings);
                if reset || current_omissions != omissions {
                    current_omissions = omissions;
                    out.push(data(
                        Frame::default().event("privacy"),
                        json!({"warnings": warnings, "reset": reset}),
                    )?);
                }
                let last = events.last().map(|change| change.event.seq).or(cursor);
                for change in events {
                    let frame = Frame::default().id(change.event.seq.to_string());
                    out.push(data(frame, change)?);
                }
                if checkpoint && last.is_none_or(|last| next > last) {
                    out.push(data(
                        Frame::default().event("checkpoint").id(next.to_string()),
                        json!({}),
                    )?);
                }
            }
        }
        opening = false;
        cursor = Some(next);
        for frame in out {
            if frames.send(Ok(frame)).await.is_err() {
                return Ok(());
            }
        }
        if head {
            if matches!(changes.recv().await, Err(RecvError::Closed)) {
                return Ok(());
            }
            // One read serves everything committed so far.
            changes = changes.resubscribe();
        }
    }
}

pub(super) async fn follow(
    State(ui): State<Ui>,
    parameters: std::result::Result<Query<Vec<(String, String)>>, QueryRejection>,
    headers: HeaderMap,
) -> std::result::Result<Sse<ReceiverStream<std::result::Result<Frame, Infallible>>>, ApiError> {
    let resume = last_event_id(&headers)?;
    let Query(parameters) = parameters.map_err(|_| Error::usage("invalid activity parameters"))?;
    let server = ui.server()?;
    let filter = Filter::parse(&server, parameters)?;
    let (frames, receive) = mpsc::channel(64);
    tokio::spawn(async move {
        let mut stop = server.stopping.subscribe();
        let result = tokio::select! {
            biased;
            _ = frames.closed() => return,
            _ = stop.wait_for(|stopping| *stopping) => Ok(()),
            result = run(&server, &filter, resume, &frames) => result,
        };
        // A slow reader can delay the terminal frame, but must not hold the store open.
        drop(server);
        let frame = match result {
            Ok(()) => data(
                Frame::default().event("done"),
                json!({"reason": "server_stopping"}),
            ),
            Err(error) => data(
                Frame::default().event("feed-error"),
                json!({"error": error}),
            ),
        };
        if let Ok(frame) = frame {
            let _ = frames.send(Ok(frame)).await;
        }
    });
    Ok(Sse::new(ReceiverStream::new(receive)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn technical_events_pass_only_when_asked_for() {
        let mut filter = Filter {
            last: LAST,
            kinds: Vec::new(),
            scopes: vec!["lab*".into()],
            exclude_scopes: Vec::new(),
            privacy: Privacy::Normal,
            resume: None,
            checkpoints: false,
            technical: false,
            types: Vec::new(),
            untyped: Vec::new(),
        };
        assert!(filter.accepts("memory.created", Some("lab")));
        assert!(!filter.accepts("memory.created", Some("office")));
        assert!(!filter.accepts("package.changed", None));
        assert!(!filter.accepts("embedding.completed", Some("lab")));
        assert!(!filter.accepts("memory.near_duplicate", Some("lab")));
        filter.technical = true;
        assert!(filter.accepts("embedding.completed", Some("lab")));
        filter.technical = false;
        filter.kinds = vec!["embedding.failed".into()];
        assert!(filter.accepts("embedding.failed", Some("lab")));
        assert!(!filter.accepts("memory.created", Some("lab")));
        filter.technical = true;
        assert!(filter.accepts("embedding.completed", Some("lab")));
        assert!(!filter.accepts("memory.created", Some("lab")));
    }
}
