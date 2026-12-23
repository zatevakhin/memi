use std::time::Duration;

use rusqlite::{Connection, OptionalExtension, Row, params};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::sync::{broadcast::error::RecvError, watch};

use super::{Metadata, Operation, Toolset, read::read_meta};
use crate::{
    error::{Error, Result},
    model,
    protocol::RequestContext,
    server::{ScopePolicy, Server},
    store::{Store, events::Event},
};

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Retention {
    pub retention_days: u32,
    pub max_events: u32,
}

impl Default for Retention {
    fn default() -> Self {
        Self {
            retention_days: 30,
            max_events: 100_000,
        }
    }
}

#[derive(Debug, Default, Clone, Serialize, Deserialize, JsonSchema)]
pub struct EventsRequest {
    /// Exclusive sequence cursor; omit to start at the oldest retained event.
    pub since: Option<i64>,
    /// Page size, from 1 to 1000; defaults to 100.
    pub limit: Option<u32>,
    /// Exact event kinds to match; empty matches all kinds.
    #[serde(default)]
    pub kinds: Vec<String>,
    /// Limit events to this scope; omit for all visible events.
    pub scope: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct EventsResult {
    pub events: Vec<Event>,
    pub next_since: i64,
}

impl Operation for EventsRequest {
    type Output = EventsResult;
    const META: Metadata = Metadata {
        toolset: Toolset::Admin,
        ..read_meta("events", &["events"], "memory_events")
    };
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct FollowRequest {
    #[serde(flatten)]
    pub events: EventsRequest,
    pub until_count: Option<u64>,
    pub timeout_ms: Option<u64>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct FollowResult {
    #[serde(rename = "type")]
    pub kind: String,
    pub reason: String,
    pub next_since: i64,
    pub count: u64,
}

impl Operation for FollowRequest {
    type Output = FollowResult;
    const META: Metadata = Metadata {
        toolset: Toolset::Admin,
        streaming: true,
        ..read_meta("events.follow", &["events", "--follow"], "")
    };
}

impl EventsRequest {
    fn check(&self, policy: &ScopePolicy) -> Result<u32> {
        let limit = self.limit.unwrap_or(100);
        if !(1..=1000).contains(&limit) {
            return Err(Error::usage("event limit must be from 1 to 1000"));
        }
        if self.since.is_some_and(|seq| seq < 0) {
            return Err(Error::usage("since must be nonnegative"));
        }
        if let Some(scope) = &self.scope {
            model::validate_scope(scope)?;
            policy.check(scope)?;
        }
        Ok(limit)
    }

    fn matches(&self, policy: &ScopePolicy, kind: &str, scope: Option<&str>) -> bool {
        scope.is_none_or(|scope| policy.allows(scope))
            && self
                .scope
                .as_deref()
                .is_none_or(|wanted| scope == Some(wanted))
            && (self.kinds.is_empty() || self.kinds.iter().any(|wanted| wanted == kind))
    }
}

fn can_cross_scopes(kind: &str) -> bool {
    matches!(kind, "memory.superseded" | "link.added" | "link.removed")
}

fn all_ids_visible(conn: &Connection, ids: &[String], policy: &ScopePolicy) -> Result<bool> {
    let mut query = conn.prepare_cached(
        "SELECT s.name FROM memories m JOIN scopes s ON s.id=m.scope_id WHERE m.public_id=?1",
    )?;
    for id in ids {
        let scope = query
            .query_row([id], |r| r.get::<_, String>(0))
            .optional()?;
        if !scope.is_some_and(|scope| policy.allows(&scope)) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// The oldest retained and the newest assigned sequence number.
pub(crate) fn bounds(conn: &Connection) -> Result<(i64, i64)> {
    Ok(conn.query_row("SELECT COALESCE((SELECT min(seq) FROM events), COALESCE((SELECT seq FROM sqlite_sequence WHERE name='events'),0)+1),
        COALESCE((SELECT seq FROM sqlite_sequence WHERE name='events'),0)", [], |r| Ok((r.get(0)?,r.get(1)?)))?)
}

/// The columns `visible_event` reads, before a `WHERE`.
pub(crate) const SELECT_EVENT: &str =
    "SELECT e.seq,e.time,e.kind,s.name,e.ids_json,e.data_json FROM events e
    LEFT JOIN scopes s ON s.id=e.scope_id";

/// The event of a `SELECT_EVENT` row, when `wanted` accepts its kind and scope and the policy
/// allows it. An event that can name records of several scopes is hidden from a restricted
/// session unless every ID is a record it may read.
pub(crate) fn visible_event(
    conn: &Connection,
    policy: &ScopePolicy,
    row: &Row<'_>,
    wanted: impl Fn(&str, Option<&str>) -> bool,
) -> Result<Option<Event>> {
    let kind: String = row.get(2)?;
    let scope: Option<String> = row.get(3)?;
    if scope.as_deref().is_some_and(|scope| !policy.allows(scope))
        || !wanted(&kind, scope.as_deref())
    {
        return Ok(None);
    }
    let decode = |e| {
        let _: serde_json::Error = e;
        Error::new("store_unavailable", "invalid event payload")
    };
    let ids: Vec<String> = serde_json::from_str(&row.get::<_, String>(4)?).map_err(decode)?;
    if policy.restricted() && can_cross_scopes(&kind) && !all_ids_visible(conn, &ids, policy)? {
        return Ok(None);
    }
    Ok(Some(Event {
        seq: row.get(0)?,
        time: row.get(1)?,
        kind,
        scope,
        ids,
        data: serde_json::from_str(&row.get::<_, String>(5)?).map_err(decode)?,
    }))
}

fn page(
    conn: &Connection,
    request: &EventsRequest,
    policy: &ScopePolicy,
    limit: u32,
    stop: Option<i64>,
) -> Result<EventsResult> {
    let (oldest, newest) = bounds(conn)?;
    let since = request.since.unwrap_or(oldest.saturating_sub(1));
    check_cursor(since, oldest)?;
    let end = stop.unwrap_or(newest);
    let mut result = EventsResult {
        events: Vec::new(),
        next_since: since,
    };
    let mut stmt = conn.prepare_cached(&format!(
        "{SELECT_EVENT} WHERE e.seq>?1 AND e.seq<=?2 ORDER BY e.seq"
    ))?;
    let mut rows = stmt.query(params![since, end])?;
    while let Some(row) = rows.next()? {
        let wanted = |kind: &str, scope: Option<&str>| request.matches(policy, kind, scope);
        if let Some(event) = visible_event(conn, policy, row, wanted)? {
            if result.events.len() == limit as usize {
                return Ok(result);
            }
            result.events.push(event);
        }
        result.next_since = row.get(0)?;
    }
    result.next_since = result.next_since.max(end);
    Ok(result)
}

pub(crate) async fn events(server: &Server, request: EventsRequest) -> Result<EventsResult> {
    let limit = request.check(&server.policy)?;
    let policy = server.policy.clone();
    server
        .store
        .read(move |conn| {
            let tx = conn.unchecked_transaction()?;
            page(&tx, &request, &policy, limit, None)
        })
        .await
}

fn check_cursor(since: i64, oldest: i64) -> Result<()> {
    if since < oldest.saturating_sub(1) {
        return Err(Error::new(
            "cursor_expired",
            "event history no longer covers the cursor",
        )
        .with_details(json!({"oldest_seq":oldest})));
    }
    Ok(())
}

pub(crate) enum FollowItem<'a> {
    Ready(i64),
    Change(&'a Event),
}

pub(crate) async fn follow(
    server: &Server,
    request: FollowRequest,
    context: RequestContext,
) -> Result<FollowResult> {
    let stopping = context.stopping.clone();
    follow_with(server, request, stopping, |item| match item {
        FollowItem::Ready(_cursor) => Ok(true),
        FollowItem::Change(event) => Ok(context.try_stream(super::encode(event)?)),
    })
    .await
}

pub(crate) async fn follow_with(
    server: &Server,
    mut request: FollowRequest,
    mut stopping: watch::Receiver<bool>,
    mut send: impl FnMut(FollowItem<'_>) -> Result<bool>,
) -> Result<FollowResult> {
    let limit = request.events.check(&server.policy)?;
    if request.until_count == Some(0) {
        return Err(Error::usage("until_count must be positive"));
    }
    let timeout = request.timeout_ms.unwrap_or(120_000);
    let start = tokio::time::Instant::now();
    let deadline = if timeout == 0 {
        None
    } else {
        Some(
            start
                .checked_add(Duration::from_millis(timeout))
                .ok_or_else(|| Error::usage("event timeout is out of range"))?,
        )
    };
    // Subscribe before taking the high-water mark, then suppress overlapping notifications.
    let mut subscription = server.store.subscribe();
    let (oldest, high) = server.store.read(bounds).await?;
    let mut cursor = request.events.since.unwrap_or(high);
    check_cursor(cursor, oldest)?;
    let connected = send(FollowItem::Ready(cursor))?;
    let mut count = 0;
    let reason = 'stream: loop {
        if *stopping.borrow() {
            break "server_stopping";
        }
        if !connected {
            break "lagged";
        }
        if deadline.is_some_and(|deadline| tokio::time::Instant::now() >= deadline) {
            break "timeout";
        }
        if cursor < high {
            request.events.since = Some(cursor);
            let options = request.events.clone();
            let policy = server.policy.clone();
            let page = server
                .store
                .read(move |conn| {
                    let tx = conn.unchecked_transaction()?;
                    page(&tx, &options, &policy, limit, Some(high))
                })
                .await?;
            for event in page.events {
                if *stopping.borrow() {
                    break 'stream "server_stopping";
                }
                if deadline.is_some_and(|deadline| tokio::time::Instant::now() >= deadline) {
                    break 'stream "timeout";
                }
                if !send(FollowItem::Change(&event))? {
                    break 'stream "lagged";
                }
                cursor = event.seq;
                count += 1;
                if Some(count) == request.until_count {
                    break 'stream "count";
                }
                tokio::task::yield_now().await;
            }
            cursor = page.next_since;
            continue;
        }
        let event = tokio::select! {
            biased;
            _ = stopping.changed() => break "server_stopping",
            _ = async { if let Some(at) = deadline { tokio::time::sleep_until(at).await; } else { std::future::pending::<()>().await; } } => break "timeout",
            received = subscription.recv() => match received {
                Ok(event) => event,
                Err(RecvError::Lagged(_)) => break "lagged",
                Err(RecvError::Closed) => break "server_stopping",
            },
        };
        if event.seq <= cursor {
            continue;
        }
        if request
            .events
            .matches(&server.policy, &event.kind, event.scope.as_deref())
        {
            if server.policy.restricted() && can_cross_scopes(&event.kind) {
                let ids = event.ids.clone();
                let policy = server.policy.clone();
                if !server
                    .store
                    .read(move |conn| all_ids_visible(conn, &ids, &policy))
                    .await?
                {
                    cursor = event.seq;
                    continue;
                }
            }
            if !send(FollowItem::Change(&event))? {
                break "lagged";
            }
            count += 1;
            cursor = event.seq;
            if Some(count) == request.until_count {
                break "count";
            }
            tokio::task::yield_now().await;
        } else {
            cursor = event.seq;
        }
    };
    Ok(FollowResult {
        kind: "done".into(),
        reason: reason.into(),
        next_since: cursor,
        count,
    })
}

pub(crate) async fn prune(store: &Store, retention: Retention) -> Result<()> {
    let cutoff = model::now()
        .checked_sub_signed(chrono::Duration::days(i64::from(retention.retention_days)))
        .map(model::timestamp)
        .unwrap_or_default();
    loop {
        let removed = store.write({ let cutoff = cutoff.clone(); move |tx, _| {
            Ok(tx.execute("DELETE FROM events WHERE seq IN (SELECT seq FROM events
                WHERE time<?1 OR seq < COALESCE((SELECT seq FROM events ORDER BY seq DESC LIMIT 1 OFFSET ?2),0)
                ORDER BY seq LIMIT 1000)", params![cutoff, retention.max_events.saturating_sub(1)])?)
        }}).await?;
        if removed < 1000 {
            break;
        }
        tokio::task::yield_now().await;
    }
    Ok(())
}
