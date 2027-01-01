use std::{collections::BTreeMap, time::Duration};

use rusqlite::{Connection, OptionalExtension, Row, params};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::sync::broadcast::error::RecvError;

use super::{
    Metadata, Operation, Toolset,
    read::{Warning, read_meta},
};
use crate::{
    error::{Error, Result},
    model,
    protocol::RequestContext,
    retrieval::{EligibleScopes, Privacy},
    server::{ScopePolicy, Server},
    store::{self, Store, events::Event},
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<Warning>,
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<Warning>,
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

pub(crate) type Omissions = BTreeMap<String, Privacy>;

pub(crate) fn warnings(omitted: &Omissions, includes: impl Fn(&str) -> bool) -> Vec<Warning> {
    let mut levels = BTreeMap::new();
    for (name, level) in omitted {
        if includes(name) {
            *levels.entry(*level).or_default() += 1;
        }
    }
    EligibleScopes {
        names: Vec::new(),
        omitted: levels,
    }
    .warning()
    .into_iter()
    .collect()
}

/// The same snapshot governs the event's scope, participants and any enrichment.
pub(crate) struct Visibility {
    pub(crate) policy: ScopePolicy,
    pub(crate) omitted: Omissions,
    restricted: bool,
    filtered: bool,
}

impl Visibility {
    pub(crate) fn new(
        conn: &Connection,
        policy: &ScopePolicy,
        ceiling: Privacy,
        literals: &[String],
    ) -> Result<Self> {
        let mut omitted = Omissions::new();
        if ceiling != Privacy::Confidential {
            let mut query = conn.prepare_cached(
                "SELECT s.name,p.privacy FROM scope_privacy p JOIN scopes s ON s.id=p.scope_id",
            )?;
            let mut rows = query.query([])?;
            while let Some(row) = rows.next()? {
                let name: String = row.get(0)?;
                if !policy.allows(&name) {
                    continue;
                }
                let level = Privacy::parse(&row.get::<_, String>(1)?)
                    .ok_or_else(|| Error::new("internal_error", "invalid stored scope privacy"))?;
                if level > ceiling && !literals.contains(&name) {
                    omitted.insert(name, level);
                }
            }
        }
        let restricted = policy.restricted();
        let filtered = ceiling != Privacy::Confidential || restricted;
        let policy = if omitted.is_empty() {
            policy.clone()
        } else {
            let mut query = conn.prepare_cached("SELECT name FROM scopes")?;
            let eligible = query
                .query_map([], |row| row.get::<_, String>(0))?
                .filter(|name| !name.as_ref().is_ok_and(|name| omitted.contains_key(name)))
                .collect::<rusqlite::Result<Vec<_>>>()?;
            policy.intersect_literals(&eligible)
        };
        Ok(Self {
            policy,
            omitted,
            restricted,
            filtered,
        })
    }

    fn all_ids_visible<'a>(
        &self,
        conn: &Connection,
        ids: impl IntoIterator<Item = &'a str>,
        allow_entities: bool,
    ) -> Result<bool> {
        let mut memory = conn.prepare_cached(
            "SELECT s.name FROM memories m JOIN scopes s ON s.id=m.scope_id WHERE m.public_id=?1",
        )?;
        let mut entity =
            conn.prepare_cached("SELECT id,curated FROM entities WHERE public_id=?1")?;
        for id in ids {
            if let Some(scope) = memory
                .query_row([id], |r| r.get::<_, String>(0))
                .optional()?
            {
                if !self.policy.allows(&scope) {
                    return Ok(false);
                }
            } else if allow_entities
                && let Some((row, curated)) = entity
                    .query_row([id], |r| Ok((r.get(0)?, r.get(1)?)))
                    .optional()?
            {
                if !store::entities::visible(conn, row, id, curated, &self.policy)? {
                    return Ok(false);
                }
            } else {
                return Ok(false);
            }
        }
        Ok(true)
    }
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

/// Scoped events with only same-scope participants can use the durable scope, even after purge.
/// Cross-scope or unscoped participants must be provably visible on filtered reads.
pub(crate) fn visible_event(
    conn: &Connection,
    visibility: &Visibility,
    row: &Row<'_>,
    wanted: impl Fn(&str, Option<&str>) -> bool,
) -> Result<Option<Event>> {
    let kind: String = row.get(2)?;
    let scope: Option<String> = row.get(3)?;
    if scope
        .as_deref()
        .is_some_and(|scope| !visibility.policy.allows(scope))
        || !wanted(&kind, scope.as_deref())
    {
        return Ok(None);
    }
    let decode = |e| {
        let _: serde_json::Error = e;
        Error::new("store_unavailable", "invalid event payload")
    };
    let ids: Vec<String> = serde_json::from_str(&row.get::<_, String>(4)?).map_err(decode)?;
    let data: serde_json::Value =
        serde_json::from_str(&row.get::<_, String>(5)?).map_err(decode)?;
    if visibility.filtered {
        let cross_scope = matches!(
            kind.as_str(),
            "memory.superseded" | "link.added" | "link.removed"
        );
        // A hard-restricted session still needs a record scope for each cross-scope endpoint.
        if (scope.is_none() || cross_scope)
            && !visibility.all_ids_visible(
                conn,
                ids.iter().map(String::as_str),
                !cross_scope || !visibility.restricted,
            )?
        {
            return Ok(None);
        }
        if kind == "insight.created"
            && let Some(sources) = data["derived_from"].as_array()
        {
            let sources = sources.iter().map(|id| id.as_str().unwrap_or(""));
            if !visibility.all_ids_visible(conn, sources, false)? {
                return Ok(None);
            }
        }
    }
    Ok(Some(Event {
        seq: row.get(0)?,
        time: row.get(1)?,
        kind,
        scope,
        ids,
        data,
    }))
}

fn page(
    conn: &Connection,
    request: &EventsRequest,
    policy: &ScopePolicy,
    privacy: Privacy,
    limit: u32,
    stop: Option<i64>,
) -> Result<(EventsResult, Omissions)> {
    let (oldest, newest) = bounds(conn)?;
    let since = request.since.unwrap_or(oldest.saturating_sub(1));
    check_cursor(since, oldest)?;
    let end = stop.unwrap_or(newest);
    let visibility = Visibility::new(conn, policy, privacy, request.scope.as_slice())?;
    let mut result = EventsResult {
        events: Vec::new(),
        next_since: since,
        warnings: Vec::new(),
    };
    // Stored event kinds are nonempty; an empty kind alone is a cursor-only read.
    if request.kinds.as_slice() == [""] {
        result.next_since = since.max(end);
        return Ok((result, visibility.omitted));
    }
    let mut stmt = conn.prepare_cached(&format!(
        "{SELECT_EVENT} WHERE e.seq>?1 AND e.seq<=?2 ORDER BY e.seq"
    ))?;
    let mut rows = stmt.query(params![since, end])?;
    while let Some(row) = rows.next()? {
        let wanted = |kind: &str, scope: Option<&str>| request.matches(policy, kind, scope);
        if let Some(event) = visible_event(conn, &visibility, row, wanted)? {
            if result.events.len() == limit as usize {
                return Ok((result, visibility.omitted));
            }
            result.events.push(event);
        }
        result.next_since = row.get(0)?;
    }
    result.next_since = result.next_since.max(end);
    Ok((result, visibility.omitted))
}

pub(crate) async fn events(server: &Server, request: EventsRequest) -> Result<EventsResult> {
    let limit = request.check(&server.policy)?;
    let (policy, privacy) = (server.policy.clone(), server.default_privacy);
    server
        .store
        .read(move |conn| {
            let tx = conn.unchecked_transaction()?;
            let (mut result, omitted) = page(&tx, &request, &policy, privacy, limit, None)?;
            result.warnings = warnings(&omitted, |_| request.scope.is_none());
            Ok(result)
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

pub(crate) async fn follow(
    server: &Server,
    mut request: FollowRequest,
    context: RequestContext,
) -> Result<FollowResult> {
    let mut stopping = context.stopping.clone();
    request.events.check(&server.policy)?;
    if request.until_count == Some(0) {
        return Err(Error::usage("until_count must be positive"));
    }
    let timeout = request.timeout_ms.unwrap_or(120_000);
    let deadline = if timeout == 0 {
        None
    } else {
        Some(
            tokio::time::Instant::now()
                .checked_add(Duration::from_millis(timeout))
                .ok_or_else(|| Error::usage("event timeout is out of range"))?,
        )
    };
    // Broadcasts supply watermarks; both backlog and live events use the durable feed.
    let mut subscription = server.store.subscribe();
    let (policy, privacy) = (server.policy.clone(), server.default_privacy);
    let exact = request.events.scope.clone();
    let ((oldest, mut high), mut omitted) = server
        .store
        .read(move |conn| {
            let tx = conn.unchecked_transaction()?;
            let visibility = Visibility::new(&tx, &policy, privacy, exact.as_slice())?;
            Ok((bounds(&tx)?, visibility.omitted))
        })
        .await?;
    let mut cursor = request.events.since.unwrap_or(high);
    check_cursor(cursor, oldest)?;
    let mut count = 0;
    let reason = loop {
        if *stopping.borrow() {
            break "server_stopping";
        }
        if deadline.is_some_and(|at| tokio::time::Instant::now() >= at) {
            break "timeout";
        }
        if cursor < high {
            request.events.since = Some(cursor);
            let options = request.events.clone();
            let policy = server.policy.clone();
            let (page, current) = server
                .store
                .read(move |conn| {
                    let tx = conn.unchecked_transaction()?;
                    // Recheck each item rather than handing a buffered replay page to the stream.
                    page(&tx, &options, &policy, privacy, 1, Some(high))
                })
                .await?;
            omitted.extend(current);
            if let Some(event) = page.events.first() {
                cursor = event.seq - 1;
                if *stopping.borrow() {
                    break "server_stopping";
                }
                if deadline.is_some_and(|at| tokio::time::Instant::now() >= at) {
                    break "timeout";
                }
                if !context.try_stream(super::encode(event)?) {
                    break "lagged";
                }
                count += 1;
                if Some(count) == request.until_count {
                    cursor = page.next_since;
                    break "count";
                }
                tokio::task::yield_now().await;
            }
            cursor = page.next_since;
            continue;
        }
        high = tokio::select! {
            biased;
            _ = stopping.changed() => break "server_stopping",
            _ = async { if let Some(at) = deadline { tokio::time::sleep_until(at).await; } else { std::future::pending::<()>().await; } } => break "timeout",
            received = subscription.recv() => match received {
                Ok(event) => high.max(event.seq),
                Err(RecvError::Lagged(_)) => break "lagged",
                Err(RecvError::Closed) => break "server_stopping",
            },
        };
    };
    Ok(FollowResult {
        kind: "done".into(),
        reason: reason.into(),
        next_since: cursor,
        count,
        warnings: warnings(&omitted, |_| request.events.scope.is_none()),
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
