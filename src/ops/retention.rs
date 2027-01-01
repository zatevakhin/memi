use std::collections::{BTreeMap, HashSet};

use rusqlite::params;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::{
    Metadata, Operation, Toolset,
    changes::{MemoriesResult, check_managed, get_required, write_meta},
    read::validate_ids,
};
use crate::{
    config::parse_duration,
    error::{Error, Result},
    model,
    server::Server,
};

/// Recompute the end from the resulting fields without overriding a manual choice.
pub(crate) fn apply_type_expiry(
    conn: &rusqlite::Connection,
    memory: &mut model::Memory,
    ty: Option<&crate::vocab::MemoryType>,
    start: chrono::DateTime<chrono::Utc>,
    now: &str,
) -> Result<()> {
    use model::ExpirySource;
    if memory.expires_at_source == Some(ExpirySource::Manual) {
        return Ok(());
    }
    let mut end = None;
    if let Some(ty) = ty
        && let Some(expire) = &ty.expire
        && !memory.pinned
    {
        let matches = crate::store::entities::with_resolver(conn, |resolver| {
            for (name, value) in &expire.when {
                if memory
                    .validation
                    .issues
                    .iter()
                    .any(|issue| issue.field == *name)
                {
                    return Ok(false);
                }
                let Some(actual) = memory.fields.get(name) else {
                    return Ok(false);
                };
                let Some(field) = ty.fields.get(name) else {
                    return Ok(false);
                };
                let alternatives = value
                    .as_array()
                    .map_or_else(|| std::slice::from_ref(value), Vec::as_slice);
                let mut matched = false;
                for choice in alternatives {
                    let Ok(mut expected) = crate::typed::check_value(field, choice) else {
                        continue;
                    };
                    if field.field_type == "entity" {
                        let Some(entity) = expected.as_str() else {
                            continue;
                        };
                        let Ok(canonical) = resolver.resolve(&memory.scope, entity)? else {
                            continue;
                        };
                        expected = json!(canonical);
                    }
                    if actual == &expected {
                        matched = true;
                        break;
                    }
                }
                if !matched {
                    return Ok(false);
                }
            }
            Ok(true)
        })?;
        if matches {
            let delay = crate::vocab::TypeExpiry::duration(&expire.after, "expire.after")?;
            end = Some(model::timestamp(
                start.checked_add_signed(delay).ok_or_else(|| {
                    Error::usage(
                        "expire.after overflows the record timestamp; use a shorter duration",
                    )
                })?,
            ));
        }
    }
    memory.expires_at_source = end.as_ref().map(|_| ExpirySource::Type);
    memory.expires_at = end;
    if matches!(memory.state.as_str(), "live" | "expired") {
        memory.state = model::effective_state("live", memory.expires_at.as_deref(), now);
    }
    Ok(())
}

// Share the worker's qualification predicate with the read-only explanation.
macro_rules! lasting_link_candidate {
    () => {
        "r.to_kind='memory' AND r.to_id=m.public_id AND r.from_kind='memory'
            AND origin.status='live' AND origin.expires_at IS NULL AND origin.id<>m.id
            AND r.relation<>'supersedes'
            AND (r.relation<>'derived_from' OR (origin.scope_id=m.scope_id AND r.scope_id=m.scope_id))
            AND ((r.since IS NULL AND r.until IS NULL) OR memi_link_active(r.since,r.until,?1))"
    };
}

macro_rules! link_privacy_allows {
    () => {
        "(CASE lp.privacy WHEN 'confidential' THEN 2 WHEN 'private' THEN 1 ELSE 0 END)
                <= (CASE tp.privacy WHEN 'confidential' THEN 2 WHEN 'private' THEN 1 ELSE 0 END)
         AND (CASE op.privacy WHEN 'confidential' THEN 2 WHEN 'private' THEN 1 ELSE 0 END)
                <= (CASE tp.privacy WHEN 'confidential' THEN 2 WHEN 'private' THEN 1 ELSE 0 END)"
    };
}

macro_rules! link_sources {
    () => {
        "relations r JOIN memories origin ON origin.public_id=r.from_id
          LEFT JOIN scope_privacy lp ON lp.scope_id=r.scope_id
          LEFT JOIN scope_privacy op ON op.scope_id=origin.scope_id
          LEFT JOIN scope_privacy tp ON tp.scope_id=m.scope_id"
    };
}

macro_rules! lasting_link_sql {
    () => {
        concat!(
            "EXISTS(SELECT 1 FROM ",
            link_sources!(),
            " WHERE ",
            lasting_link_candidate!(),
            " AND (",
            link_privacy_allows!(),
            "))"
        )
    };
}

pub(crate) fn reschedule(
    tx: &rusqlite::Transaction<'_>,
    rowid: i64,
    rule: Option<&crate::vocab::TypeForget>,
    now: &str,
    reset_start: bool,
) -> Result<()> {
    let Some((after, linked)) = rule.and_then(crate::vocab::TypeForget::timing) else {
        tx.execute("UPDATE memory_cleanup SET started_at=NULL,due_at=NULL,requires_link=0 WHERE memory_id=?1", [rowid])?;
        return Ok(());
    };
    let (end, old_start): (Option<String>, Option<String>) = tx.query_row(
        "SELECT m.expires_at,c.started_at FROM memories m
        LEFT JOIN memory_cleanup c ON c.memory_id=m.id WHERE m.id=?1",
        [rowid],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let start = old_start.as_deref().filter(|_| !reset_start).unwrap_or(now);
    let due = end
        .as_deref()
        .map(|end| {
            let parse = |value: &str| {
                value
                    .parse::<chrono::DateTime<chrono::Utc>>()
                    .map_err(|_| Error::new("store_unavailable", "invalid retention timestamp"))
            };
            let base = parse(end)?.max(parse(start)?);
            let delay = crate::vocab::TypeExpiry::duration(after, "forget.after")?;
            base.checked_add_signed(delay)
                .map(model::timestamp)
                .ok_or_else(|| {
                    Error::usage(
                        "forget.after overflows the record timestamp; use a shorter duration",
                    )
                })
        })
        .transpose()?;
    tx.execute("INSERT INTO memory_cleanup(memory_id,started_at,due_at,requires_link) VALUES (?1,?2,?3,?4)
      ON CONFLICT(memory_id) DO UPDATE SET started_at=excluded.started_at,due_at=excluded.due_at,requires_link=excluded.requires_link",
        params![rowid,start,due,linked])?;
    Ok(())
}

pub(crate) fn has_lasting_link(conn: &rusqlite::Connection, id: &str, now: &str) -> Result<bool> {
    Ok(conn.query_row(
        concat!(
            "SELECT ",
            lasting_link_sql!(),
            " FROM memories m WHERE m.public_id=?2"
        ),
        params![now, id],
        |row| row.get(0),
    )?)
}

pub(crate) fn wait_reason(
    conn: &rusqlite::Connection,
    memory: &model::Memory,
    now: &str,
) -> Result<Option<String>> {
    use rusqlite::OptionalExtension;
    if memory.state != "expired" {
        return Ok(None);
    }
    let timing = conn.query_row(concat!("SELECT c.due_at,c.requires_link,", lasting_link_sql!(),
        " FROM memories m JOIN memory_cleanup c ON c.memory_id=m.id WHERE m.public_id=?2 AND c.due_at IS NOT NULL"),
        params![now,memory.id], |r| Ok((r.get::<_, String>(0)?,r.get::<_, bool>(1)?,r.get::<_, bool>(2)?))).optional()?;
    Ok(timing
        .and_then(|(due, linked, qualifies)| {
            if memory.managed.is_some() || memory.authority == "external" {
                Some("managed")
            } else if memory.pinned {
                Some("pinned")
            } else if due.as_str() > now {
                Some("delay")
            } else if linked && !qualifies {
                Some("link")
            } else {
                None
            }
        })
        .map(str::to_owned))
}

pub(crate) fn explain_link_wait(
    conn: &rusqlite::Connection,
    memory: &mut model::Memory,
    now: &str,
    policy: &crate::server::ScopePolicy,
    ceiling: crate::retrieval::Privacy,
) -> Result<()> {
    if memory.forget_wait.as_deref() != Some("link") || ceiling == crate::retrieval::Privacy::Normal
    {
        return Ok(());
    }
    let mut statement = conn.prepare_cached(concat!(
        "SELECT ls.name, os.name, COALESCE(lp.privacy,'normal'), COALESCE(op.privacy,'normal')
         FROM memories m JOIN ",
        link_sources!(),
        " JOIN scopes ls ON ls.id=r.scope_id
         JOIN scopes os ON os.id=origin.scope_id WHERE m.public_id=?2 AND ",
        lasting_link_candidate!(),
        " AND NOT (",
        link_privacy_allows!(),
        ")"
    ))?;
    let mut rows = statement.query(params![now, memory.id])?;
    while let Some(row) = rows.next()? {
        let allowed = |scope, level| -> rusqlite::Result<bool> {
            Ok(policy.allows(row.get_ref(scope)?.as_str()?)
                && crate::retrieval::Privacy::parse(row.get_ref(level)?.as_str()?)
                    .is_some_and(|level| level <= ceiling))
        };
        if allowed(0, 2)? && allowed(1, 3)? {
            memory.forget_wait_detail = Some("privacy");
            break;
        }
    }
    Ok(())
}

pub(crate) fn drop_embedding(tx: &rusqlite::Transaction<'_>, rowid: i64, id: &str) -> Result<()> {
    crate::embed::queue::drop_work(tx, rowid, id)?;
    tx.execute(
        "INSERT INTO memory_cleanup(memory_id,embedding_dropped) VALUES (?1,1)
        ON CONFLICT(memory_id) DO UPDATE SET embedding_dropped=1",
        [rowid],
    )?;
    Ok(())
}

fn cancel_unfinished(tx: &rusqlite::Transaction<'_>, rowid: i64, id: &str) -> Result<()> {
    if tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM memory_embeddings WHERE memory_id=?1 AND state<>'embedded')",
        [rowid],
        |r| r.get::<_, bool>(0),
    )? {
        crate::embed::queue::drop_work(tx, rowid, id)?;
    }
    Ok(())
}

// Pick a single scope and at most one batch, skipping blocked candidates before
// choosing the first scope. An immediate write transaction fences all link edits.
const DUE_BATCH: &str = concat!("WITH eligible AS NOT MATERIALIZED (
    SELECT m.id,m.public_id,m.scope_id,m.type,c.due_at FROM memory_cleanup c INDEXED BY memory_cleanup_due
    JOIN memories m ON m.id=c.memory_id WHERE c.due_at IS NOT NULL AND c.due_at<=?1
    AND m.status='live' AND m.expires_at<=?1 AND NOT m.pinned AND m.managed_source IS NULL
    AND m.authority='local' AND (?2 IS NULL OR m.scope_id IN (SELECT value FROM json_each(?2)))
    AND (NOT c.requires_link OR ", lasting_link_sql!(), "))
    SELECT id,public_id,scope_id,type FROM eligible
    WHERE scope_id=(SELECT scope_id FROM eligible ORDER BY due_at,id LIMIT 1)
    ORDER BY due_at,id LIMIT 100");

#[cfg(test)]
#[tokio::test]
async fn due_selection_uses_a_bounded_index_search() {
    let home = tempfile::tempdir().unwrap();
    let store = crate::store::Store::open(&home.path().join("plan.db")).unwrap();
    let plan = store
        .read(|conn| {
            let mut stmt = conn.prepare(&format!("EXPLAIN QUERY PLAN {DUE_BATCH}"))?;
            Ok(stmt
                .query_map(
                    params!["2026-05-04T00:00:00.000000Z", None::<String>],
                    |row| row.get::<_, String>(3),
                )?
                .collect::<rusqlite::Result<Vec<_>>>()?)
        })
        .await
        .unwrap();
    assert!(
        plan.iter()
            .filter(
                |step| step.contains("SEARCH c USING INDEX memory_cleanup_due")
                    && step.contains("due_at")
            )
            .count()
            >= 2,
        "{plan:?}"
    );
    assert!(
        plan.iter()
            .any(|step| step.contains("SEARCH r USING INDEX relations_to")),
        "{plan:?}"
    );
}

pub(crate) async fn cleanup(server: &Server) -> Result<()> {
    loop {
        if server.read_only || *server.stopping.borrow() {
            return Ok(());
        }
        let now = model::timestamp(model::now());
        let policy = server.policy.clone();
        let count = server.store.write(move |tx, outbox| {
            let scopes = if policy.restricted() {
                let mut stmt = tx.prepare("SELECT id,name FROM scopes")?;
                let mut allowed = Vec::new();
                for row in stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?,r.get::<_, String>(1)?)))? {
                    let (id, name) = row?;
                    if policy.allows(&name) { allowed.push(id); }
                }
                Some(json!(allowed).to_string())
            } else { None };
            let mut query = tx.prepare(DUE_BATCH)?;
            let rows = query.query_map(params![now,scopes], |r| Ok((r.get::<_, i64>(0)?,r.get::<_, String>(1)?,r.get::<_, i64>(2)?,r.get::<_, Option<String>>(3)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let Some((_, _, scope_id, _)) = rows.first() else { return Ok(0); };
            let scope: String = tx.query_row("SELECT name FROM scopes WHERE id=?1", [scope_id], |r| r.get(0))?;
            let catalog = crate::vocab::Catalog::load(tx)?;
            let mut ids = Vec::with_capacity(rows.len());
            for (rowid,id,_,name) in &rows {
                tx.execute("UPDATE memories SET status_before_forget=status,status='forgotten',forgotten_at=?2,
                    status_reason='type_cleanup',identity_key=NULL WHERE id=?1", params![rowid,now])?;
                tx.execute("UPDATE memory_cleanup SET forgotten_by_type=1,due_at=NULL WHERE memory_id=?1", [rowid])?;
                if name.as_deref().and_then(|name| catalog.memory_type(&scope,name)).and_then(|(_,ty)| ty.forget.as_ref()).is_some_and(|rule| rule.drop_embedding) {
                    drop_embedding(tx, *rowid, id)?;
                } else {
                    cancel_unfinished(tx, *rowid, id)?;
                }
                ids.push(id.clone());
            }
            let count = ids.len();
            outbox.append(tx, &now, "memory.forgotten", Some(*scope_id), ids,
                json!({"state":"forgotten","reason":"type_cleanup","count":count}))?;
            Ok(count)
        }).await?;
        if count == 0 {
            return Ok(());
        }
        tokio::task::yield_now().await;
    }
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct ForgetRequest {
    /// IDs of memories to hide from retrieval.
    pub ids: Vec<String>,
    /// Reason to record with the forgotten memories.
    pub reason: Option<String>,
    /// Allow forgetting memories managed by a source.
    #[serde(default)]
    pub force: bool,
}

impl Operation for ForgetRequest {
    type Output = MemoriesResult;
    const META: Metadata = Metadata {
        destructive: true,
        ..write_meta(
            "maintenance.forget",
            &["maintenance", "forget"],
            "memory_forget",
            false,
        )
    };
}

pub(crate) async fn forget(server: &Server, request: ForgetRequest) -> Result<MemoriesResult> {
    validate_ids(&request.ids)?;
    let policy = server.policy.clone();
    let now = model::timestamp(model::now());
    server.store.write(move |tx, outbox| {
        let catalog = crate::vocab::Catalog::load(tx)?;
        let mut seen = HashSet::new();
        let mut memories = Vec::new();
        for id in request.ids.into_iter().filter(|id| seen.insert(id.clone())) {
            let memory = get_required(tx, &id, &now, &policy)?;
            check_managed(&memory, request.force)?;
            if memory.state == "forgotten" {
                memories.push(memory);
                continue;
            }
            let (scope,rowid) = tx.query_row("UPDATE memories SET status_before_forget=status,status='forgotten',
                forgotten_at=?2,status_reason=?3,updated_at=?2 WHERE public_id=?1 RETURNING scope_id,id",
                params![id, now, request.reason], |r| Ok((r.get::<_, i64>(0)?,r.get::<_, i64>(1)?)))?;
            if memory.type_name.as_deref().and_then(|name| catalog.memory_type(&memory.scope,name)).and_then(|(_,ty)| ty.forget.as_ref()).is_some_and(|rule| rule.drop_embedding) {
                drop_embedding(tx, rowid, &id)?;
            } else {
                cancel_unfinished(tx, rowid, &id)?;
            }
            tx.execute("UPDATE scopes SET updated_at=?2 WHERE id=?1", params![scope, now])?;
            outbox.append(tx, &now, "memory.forgotten", Some(scope), vec![id.clone()], json!({"state":"forgotten"}))?;
            memories.push(get_required(tx, &id, &now, &policy)?);
        }
        Ok(MemoriesResult { memories })
    }).await
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct PurgeRequest {
    /// IDs of forgotten memories to delete; use instead of forgotten_before.
    #[serde(default)]
    pub ids: Vec<String>,
    /// Restrict deletion to this scope.
    pub scope: Option<String>,
    /// Delete memories forgotten longer ago than this duration with a unit.
    pub forgotten_before: Option<String>,
    /// Must be true to permit permanent deletion.
    #[serde(default)]
    pub confirm: bool,
    /// Clean the deleted text out of memi's own database at once; touches nothing else on the computer.
    #[serde(default)]
    pub vacuum: bool,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct PurgeResult {
    pub ids: Vec<String>,
    pub vacuumed: bool,
}

impl Operation for PurgeRequest {
    type Output = PurgeResult;
    const META: Metadata = Metadata {
        destructive: true,
        toolset: Toolset::Admin,
        ..write_meta(
            "maintenance.purge",
            &["maintenance", "purge"],
            "memory_purge",
            false,
        )
    };
}

pub(crate) async fn purge(server: &Server, request: PurgeRequest) -> Result<PurgeResult> {
    if !request.confirm {
        return Err(Error::new(
            "confirmation_required",
            "purge permanently deletes records and needs confirmation (CLI `--yes`, MCP `confirm: true`); nothing was removed",
        ));
    }
    let instant = model::now();
    let now = model::timestamp(instant);
    let cutoff = if let Some(age) = &request.forgotten_before {
        if !request.ids.is_empty() {
            return Err(Error::usage("specify IDs or forgotten_before, not both"));
        }
        let age = chrono::Duration::from_std(parse_duration(age)?)
            .map_err(|_| Error::usage("age is out of range"))?;
        Some(model::timestamp(
            instant
                .checked_sub_signed(age)
                .ok_or_else(|| Error::usage("age is out of range"))?,
        ))
    } else {
        validate_ids(&request.ids)?;
        None
    };
    if let Some(scope) = &request.scope {
        model::validate_scope(scope)?;
        server.policy.check(scope)?;
    }
    let policy = server.policy.clone();
    let ids = server
        .store
        .write(move |tx, outbox| {
            let mut ids = Vec::new();
            if let Some(cutoff) = cutoff {
                let mut stmt = tx.prepare(
                    "SELECT m.public_id,s.name FROM memories m JOIN scopes s ON s.id=m.scope_id
                WHERE m.status='forgotten' AND m.forgotten_at < ?1 AND (?2 IS NULL OR s.name=?2)
                ORDER BY m.forgotten_at,m.public_id",
                )?;
                for row in stmt.query_map(params![cutoff, request.scope], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                })? {
                    let (id, scope) = row?;
                    if policy.allows(&scope) {
                        ids.push(id);
                    }
                }
            } else {
                let mut seen = HashSet::new();
                for id in request.ids.into_iter().filter(|id| seen.insert(id.clone())) {
                    let memory = get_required(tx, &id, &now, &policy)?;
                    if request
                        .scope
                        .as_ref()
                        .is_some_and(|scope| scope != &memory.scope)
                    {
                        return Err(Error::new("not_found", "memory not found in scope"));
                    }
                    if memory.state != "forgotten" {
                        return Err(Error::new(
                            "invalid_state",
                            "only forgotten memories can be purged",
                        )
                        .with_details(json!({"id":id,"state":memory.state})));
                    }
                    ids.push(id);
                }
            }
            let mut events = BTreeMap::<i64, Vec<String>>::new();
            for id in &ids {
                let (rowid, scope): (i64, i64) = tx.query_row(
                    "SELECT id,scope_id FROM memories WHERE public_id=?1",
                    [id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )?;
                tx.execute("DELETE FROM memories_fts WHERE rowid=?1", [rowid])?;
                crate::embed::queue::delete_vectors(tx, rowid)?;
                tx.execute("DELETE FROM near_duplicates WHERE a_id=?1 OR b_id=?1", [id])?;
                // D17: relations with the memory at either end go, except incoming
                // `derived_from` (an insight's sources stay readable); entities at their other
                // end are pruned below when nothing else references them.
                let ends = {
                    let mut statement = tx.prepare_cached(
                        "SELECT e.id FROM relations r JOIN entities e ON e.public_id=r.from_id
                        WHERE r.from_kind='entity' AND r.to_kind='memory' AND r.to_id=?1
                        UNION SELECT e.id FROM relations r JOIN entities e ON e.public_id=r.to_id
                        WHERE r.to_kind='entity' AND r.from_kind='memory' AND r.from_id=?1",
                    )?;
                    statement
                        .query_map([id], |r| r.get::<_, i64>(0))?
                        .collect::<rusqlite::Result<Vec<_>>>()?
                };
                tx.execute(
                    "DELETE FROM relations WHERE (from_kind='memory' AND from_id=?1)
                    OR (to_kind='memory' AND to_id=?1 AND relation<>'derived_from')",
                    [id],
                )?;
                // D17: evidence citing the purged memory is cleared, not left dangling.
                tx.execute(
                    "UPDATE relations SET evidence_id=NULL WHERE evidence_id=?1",
                    [id],
                )?;
                // D17: the memory's entity rows go, and with them every uncurated entity that
                // nothing references any more, so a key seen only in purged text is gone.
                let mut mentioned = {
                    let mut statement = tx.prepare_cached(
                        "SELECT entity_id FROM memory_entities WHERE memory_id=?1",
                    )?;
                    statement
                        .query_map([rowid], |r| r.get::<_, i64>(0))?
                        .collect::<rusqlite::Result<Vec<_>>>()?
                };
                mentioned.extend(ends);
                tx.execute("DELETE FROM memory_entities WHERE memory_id=?1", [rowid])?;
                tx.execute("DELETE FROM memories WHERE id=?1", [rowid])?;
                crate::store::entities::prune(tx, &mentioned)?;
                events.entry(scope).or_default().push(id.clone());
            }
            for (scope, ids) in events {
                crate::store::records::prune_references(tx, scope)?;
                tx.execute(
                    "UPDATE scopes SET updated_at=?2 WHERE id=?1",
                    params![scope, now],
                )?;
                outbox.append(tx, &now, "memory.purged", Some(scope), ids, json!({}))?;
            }
            Ok(ids)
        })
        .await?;
    if request.vacuum {
        let result = server
            .store
            .on_writer(|conn| {
                let truncate = |conn: &rusqlite::Connection| -> Result<()> {
                    let busy: i64 =
                        conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get(0))?;
                    if busy != 0 {
                        return Err(Error::new(
                            "store_busy",
                            "cannot truncate the write-ahead log",
                        ));
                    }
                    Ok(())
                };
                truncate(conn)?;
                // A deleted row only marks its words in the search index as gone. Writing the index
                // anew drops them; VACUUM alone would copy them.
                conn.execute_batch(
                    "INSERT INTO memories_fts(memories_fts) VALUES('optimize'); VACUUM",
                )?;
                truncate(conn)
            })
            .await;
        if let Err(mut error) = result {
            error.recovery = Some(json!({"outcome":"committed","ids":ids}));
            return Err(error);
        }
    }
    Ok(PurgeResult {
        ids,
        vacuumed: request.vacuum,
    })
}
