//! Helpers shared by creating and patching writes of typed memories: type lookup, field merging
//! with entity resolution, current-identity ownership, derived relations and evidence.

use std::collections::{BTreeMap, HashMap};

use rusqlite::{OptionalExtension, Transaction, params};
use serde_json::{Map, Value, json};

use crate::{
    error::{Error, Result},
    model::{Issue, Memory},
    store::{entities, records},
    typed,
    vocab::MemoryType,
};

/// A memory type in effect, with the revision of its package.
#[derive(Debug, Clone)]
pub(crate) struct Typed {
    pub name: String,
    pub ty: MemoryType,
    pub revision: i64,
    pub core_reference: bool,
}

/// Finds `name` among the types in effect for `scope`, or explains where to look.
pub(crate) fn lookup(tx: &Transaction<'_>, scope: &str, name: &str) -> Result<Typed> {
    entities::with_resolver(tx, |resolver| {
        match resolver.catalog.memory_type(scope, name) {
            Some((package, ty)) => Ok(Typed {
                name: name.to_owned(),
                ty: ty.clone(),
                revision: package.version,
                core_reference: package.definition.name == crate::vocab::CORE
                    && name == "reference",
            }),
            None => Err(Error::usage(format!(
                "type `{name}` is not active in scope `{scope}`; list the active types with \
                 `memi catalog --scope {scope}` (tool memory_catalog)"
            ))
            .with_details(json!({"type": name, "scope": scope}))),
        }
    })
}

/// Checks that `kind` is defined by a package in effect for `scope`.
pub(crate) fn check_kind(conn: &rusqlite::Connection, scope: &str, kind: &str) -> Result<()> {
    entities::with_resolver(conn, |resolver| {
        if resolver.catalog.kind_active(scope, kind) {
            return Ok(());
        }
        let known = resolver.catalog.kinds(scope).join(", ");
        Err(Error::usage(format!(
            "kind `{kind}` is not active in scope `{scope}` (active: {known}); see \
             `memi catalog --scope {scope}`"
        ))
        .with_details(json!({"field": "kind", "kind": kind, "scope": scope})))
    })
}

/// Judges a typed memory against the definition in effect now (read time): a required field
/// added after the last write makes it incomplete, without a new version. A type that is no
/// longer active leaves the stored issues as they are.
pub(crate) fn revalidate(conn: &rusqlite::Connection, memory: &mut Memory) -> Result<()> {
    if memory.type_name.is_none() {
        return Ok(());
    }
    entities::with_resolver(conn, |resolver| {
        revalidate_with_catalog(&resolver.catalog, memory);
        Ok(())
    })
}

pub(super) fn revalidate_with_catalog(catalog: &crate::vocab::Catalog, memory: &mut Memory) {
    if let Some(name) = &memory.type_name
        && let Some((_, ty)) = catalog.memory_type(&memory.scope, name)
    {
        let issues = typed::current_issues(ty, &memory.fields, &memory.validation.issues);
        memory.validation = crate::model::Validation::of(issues);
    }
}

/// Merges supplied field values (see `typed::merge`), resolving entity references under the
/// rules and aliases of `scope`.
pub(crate) fn merge(
    tx: &Transaction<'_>,
    scope: &str,
    typed: &Typed,
    base: &BTreeMap<String, Value>,
    base_issues: &[Issue],
    input: &Map<String, Value>,
    create: bool,
) -> Result<typed::Merged> {
    entities::with_resolver(tx, |resolver| {
        let mut resolve = |value: &str| -> Result<std::result::Result<String, String>> {
            Ok(resolver.resolve(scope, value)?.map_err(|violation| {
                let mut reason = format!("entity `{value}` breaks `{}`", violation.rule);
                if let Some(ty) = &violation.type_name {
                    reason.push_str(&format!(" of type `{ty}`"));
                }
                if let Some(suggestion) = &violation.suggestion {
                    reason.push_str(&format!("; closest valid form `{suggestion}`"));
                }
                reason
            }))
        };
        typed::merge(
            &typed.name,
            &typed.ty,
            base,
            base_issues,
            input,
            create,
            &mut resolve,
        )
    })
}

/// The live owner of a current identity in `scope`, other than `except`.
pub(crate) struct Owner {
    pub id: String,
    pub version: i64,
    pub fields: BTreeMap<String, Value>,
}

pub(crate) fn find_owner(
    tx: &Transaction<'_>,
    scope: &str,
    type_name: &str,
    key: &str,
    except: Option<&str>,
    now: &str,
) -> Result<Option<Owner>> {
    let row = tx
        .query_row(
            "SELECT m.public_id,m.version,m.fields_json,m.expires_at,m.id FROM memories m
            JOIN scopes s ON s.id=m.scope_id
            WHERE s.name=?1 AND m.type=?2 AND m.identity_key=?3 AND m.status='live'
            AND m.public_id<>COALESCE(?4,'')",
            params![scope, type_name, key, except],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, Option<String>>(3)?,
                    r.get::<_, i64>(4)?,
                ))
            },
        )
        .optional()?;
    let Some((id, version, fields, expires_at, rowid)) = row else {
        return Ok(None);
    };
    if expires_at.as_deref().is_some_and(|at| at <= now) {
        // An expired record no longer owns its key.
        tx.execute("UPDATE memories SET identity_key=NULL WHERE id=?1", [rowid])?;
        tx.execute(
            "INSERT INTO memory_cleanup(memory_id,identity_released) VALUES (?1,1)
            ON CONFLICT(memory_id) DO UPDATE SET identity_released=1",
            [rowid],
        )?;
        return Ok(None);
    }
    Ok(Some(Owner {
        id,
        version,
        fields: serde_json::from_str(&fields).unwrap_or_default(),
    }))
}

/// Refuses with `conflict` when the stored record `id` would become a second live owner of its
/// current identity (restore or reactivation).
pub(crate) fn ensure_unowned(tx: &Transaction<'_>, id: &str, now: &str) -> Result<()> {
    if let Some(row) = crate::store::records::by_id(tx, id, now)?
        && let Some(name) = row.memory.type_name.as_deref()
        && let Ok(found) = lookup(tx, &row.memory.scope, name)
        && let Some(key) = crate::typed::identity_key(&found.ty, &row.memory.fields)
    {
        if let Some(owner) = find_owner(tx, &row.memory.scope, name, &key, Some(id), now)? {
            return Err(conflict(&owner));
        }
        tx.execute(
            "UPDATE memories SET identity_key=?2 WHERE public_id=?1",
            params![id, key],
        )?;
        tx.execute("UPDATE memory_cleanup SET identity_released=0 WHERE memory_id=(SELECT id FROM memories WHERE public_id=?1)", [id])?;
    }
    Ok(())
}

pub(crate) fn conflict(owner: &Owner) -> Error {
    Error::new(
        "conflict",
        "another live record already owns this identity; patch it by id with expected_version",
    )
    .with_details(json!({"id": owner.id, "version": owner.version, "fields": owner.fields}))
}

/// Stores the identity key and the explicit (non-field) mentions of a memory.
pub(crate) fn save_state(
    tx: &Transaction<'_>,
    rowid: i64,
    identity_key: Option<&str>,
    explicit_entities: &[String],
) -> Result<()> {
    tx.execute(
        "UPDATE memories SET identity_key=?2, explicit_entities_json=?3 WHERE id=?1",
        params![rowid, identity_key, json!(explicit_entities).to_string()],
    )?;
    Ok(())
}

/// The explicit mentions of a memory: stored ones for typed records, all for untyped ones.
pub(crate) fn explicit_entities(
    tx: &Transaction<'_>,
    rowid: i64,
    memory: &Memory,
) -> Result<Vec<String>> {
    let stored: Option<String> = tx.query_row(
        "SELECT explicit_entities_json FROM memories WHERE id=?1",
        [rowid],
        |r| r.get(0),
    )?;
    Ok(match stored {
        Some(text) => serde_json::from_str(&text).unwrap_or_default(),
        None => memory.entities.clone(),
    })
}

/// Explicit mentions followed by the field mentions, without duplicates.
pub(crate) fn mentions(
    explicit: &[String],
    ty: &MemoryType,
    fields: &BTreeMap<String, Value>,
) -> Vec<String> {
    let mut all = explicit.to_vec();
    for value in typed::field_mentions(ty, fields) {
        if !all.contains(&value) {
            all.push(value);
        }
    }
    all
}

/// Rebuilds the relations derived from the entity fields of one live memory.
pub(crate) fn project(
    tx: &Transaction<'_>,
    rowid: i64,
    ty: Option<&MemoryType>,
    fields: &BTreeMap<String, Value>,
    now: &str,
) -> Result<()> {
    tx.execute("DELETE FROM memory_projections WHERE memory_id=?1", [rowid])?;
    let Some(ty) = ty else { return Ok(()) };
    for rule in &ty.derive {
        let (Some(from), Some(to)) = (
            fields.get(&rule.from).and_then(Value::as_str),
            fields.get(&rule.to).and_then(Value::as_str),
        ) else {
            continue;
        };
        let from = entities::ensure(tx, from, now)?;
        let to = entities::ensure(tx, to, now)?;
        tx.execute(
            "INSERT OR IGNORE INTO memory_projections (memory_id,relation,from_entity,to_entity)
            VALUES (?1,?2,?3,?4)",
            params![rowid, rule.relation, from, to],
        )?;
    }
    Ok(())
}

/// Resolves evidence IDs and `$label` placeholders to live same-scope memories with their
/// current versions.
pub(crate) fn resolve_evidence(
    tx: &Transaction<'_>,
    scope: &str,
    evidence: &[String],
    labels: &HashMap<String, String>,
    now: &str,
) -> Result<Vec<(String, i64)>> {
    let mut out: Vec<(String, i64)> = Vec::new();
    for item in evidence {
        let id = match item.strip_prefix('$') {
            Some(label) => labels.get(label).cloned().ok_or_else(|| {
                Error::usage(format!(
                    "evidence label `{item}` does not name an earlier item"
                ))
            })?,
            None => item.clone(),
        };
        let found = records::by_id(tx, &id, now)?.map(|s| s.memory);
        let memory = found.ok_or_else(|| {
            Error::new(
                "not_found",
                format!("evidence memory `{id}` does not exist"),
            )
        })?;
        if memory.scope != scope {
            return Err(Error::usage(format!(
                "evidence memory `{id}` belongs to another scope"
            )));
        }
        if memory.state != "live" {
            return Err(Error::new(
                "invalid_state",
                format!("evidence memory `{id}` is {}, not live", memory.state),
            ));
        }
        if !out.iter().any(|(known, _)| *known == id) {
            out.push((id, memory.version));
        }
    }
    Ok(out)
}

/// Records evidence links (`derived_from` with the captured version) without consolidating.
pub(crate) fn link_evidence(
    tx: &Transaction<'_>,
    memory_id: &str,
    scope_id: i64,
    evidence: &[(String, i64)],
    now: &str,
) -> Result<()> {
    for (id, version) in evidence {
        tx.execute(
            "INSERT INTO relations(from_kind,from_id,to_kind,to_id,relation,scope_id,created_at,source_version)
            VALUES ('memory',?1,'memory',?2,'derived_from',?3,?4,?5)
            ON CONFLICT DO NOTHING",
            params![memory_id, id, scope_id, now, version],
        )?;
    }
    Ok(())
}
