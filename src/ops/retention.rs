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
        let mut seen = HashSet::new();
        let mut memories = Vec::new();
        for id in request.ids.into_iter().filter(|id| seen.insert(id.clone())) {
            let memory = get_required(tx, &id, &now, &policy)?;
            check_managed(&memory, request.force)?;
            if memory.state == "forgotten" {
                memories.push(memory);
                continue;
            }
            let scope = tx.query_row("UPDATE memories SET status_before_forget=status,status='forgotten',
                forgotten_at=?2,status_reason=?3,updated_at=?2 WHERE public_id=?1 RETURNING scope_id",
                params![id, now, request.reason], |r| r.get::<_, i64>(0))?;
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
