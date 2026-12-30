//! Entities as nodes (design D13): resolution with aliases, the `memory_entities` index,
//! removal of unreferenced uncurated entities, re-resolution, and the
//! write-time check of entity strings with the closest valid form (D5, D8).

use std::{
    cell::RefCell,
    collections::{BTreeMap, HashMap},
};

use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde_json::{Value, json};

use crate::{
    error::{Error, Result},
    model::{self, Memory},
    server::ScopePolicy,
    vocab::{Catalog, Rules, Violation},
};

/// The vocabularies and aliases of a store, with the rules per scope compiled on demand.
pub(crate) struct Resolver {
    pub catalog: Catalog,
    aliases: HashMap<(String, String), String>,
    rules: HashMap<String, Rules>,
    all: Option<Rules>,
}

impl Resolver {
    pub fn load(conn: &Connection) -> Result<Self> {
        Self::with_catalog(conn, Catalog::load(conn)?)
    }

    pub fn with_catalog(conn: &Connection, catalog: Catalog) -> Result<Self> {
        Ok(Self {
            catalog,
            aliases: aliases(conn)?,
            rules: HashMap::new(),
            all: None,
        })
    }

    /// The rules in effect for `scope`.
    pub fn rules(&mut self, scope: &str) -> Result<&Rules> {
        if !self.rules.contains_key(scope) {
            let rules = self.catalog.rules(scope, None)?;
            self.rules.insert(scope.to_owned(), rules);
        }
        Ok(&self.rules[scope])
    }

    /// Resolves an entity string under the rules of `scope`, aliases included.
    pub fn resolve(
        &mut self,
        scope: &str,
        value: &str,
    ) -> Result<std::result::Result<String, Violation>> {
        self.rules(scope)?;
        let aliases = &self.aliases;
        let alias = |ty: &str, key: &str| aliases.get(&(ty.to_owned(), key.to_owned())).cloned();
        Ok(self.rules[scope].resolve_with(value, &alias))
    }

    /// Resolves an entity string using every type in the store (reads are not bound to a
    /// scope, design D14).
    pub fn resolve_any(&mut self, value: &str) -> Result<std::result::Result<String, Violation>> {
        if self.all.is_none() {
            self.all = Some(self.catalog.all_rules()?);
        }
        let aliases = &self.aliases;
        let alias = |ty: &str, key: &str| aliases.get(&(ty.to_owned(), key.to_owned())).cloned();
        Ok(self
            .all
            .as_ref()
            .expect("set above")
            .resolve_with(value, &alias))
    }

    /// Every type in the store with its case rule.
    pub fn store_types(&mut self) -> Result<&Rules> {
        if self.all.is_none() {
            self.all = Some(self.catalog.all_rules()?);
        }
        Ok(self.all.as_ref().expect("set above"))
    }
}

/// Every alias of the store: `(type, alias)` to the canonical key of its entity.
pub(crate) fn aliases(conn: &Connection) -> Result<HashMap<(String, String), String>> {
    let mut statement = conn.prepare_cached(
        "SELECT a.type,a.alias,e.key FROM entity_aliases a JOIN entities e ON e.id=a.entity_id",
    )?;
    Ok(statement
        .query_map([], |r| Ok(((r.get(0)?, r.get(1)?), r.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?)
}

type Stamp = (String, i64, i64, i64, i64, i64);

thread_local! {
    /// The writer's resolver (design D22), checked against a cheap stamp of the vocabulary and
    /// alias tables and cleared by every vocabulary, binding or alias change.
    static CACHE: RefCell<Option<(Stamp, Resolver)>> = const { RefCell::new(None) };
}

fn stamp(conn: &Connection) -> Result<Stamp> {
    Ok(conn.query_row(
        "SELECT COALESCE((SELECT value FROM meta WHERE key='store_id'),''),
            (SELECT count(*) FROM package_changes), (SELECT COALESCE(max(rowid),0) FROM package_changes),
            (SELECT count(*) FROM package_bindings), (SELECT count(*) FROM entity_aliases),
            COALESCE((SELECT CAST(value AS INTEGER) FROM meta WHERE key='aliases.version'),0)",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
    )?)
}

/// Runs `f` with the cached resolver of this thread, reloading it when the store changed.
pub(crate) fn with_resolver<T>(
    conn: &Connection,
    f: impl FnOnce(&mut Resolver) -> Result<T>,
) -> Result<T> {
    let current = stamp(conn)?;
    let cached = CACHE.with(|cache| cache.borrow_mut().take());
    let (stamp, mut resolver) = match cached {
        Some((stamp, resolver)) if stamp == current => (stamp, resolver),
        _ => (current, Resolver::load(conn)?),
    };
    let result = f(&mut resolver);
    CACHE.with(|cache| *cache.borrow_mut() = Some((stamp, resolver)));
    result
}

/// Records an alias change so that every connection's cached resolver reloads.
pub(crate) fn aliases_changed(tx: &Transaction<'_>) -> Result<()> {
    tx.execute(
        "INSERT INTO meta (key,value) VALUES ('aliases.version','1')
        ON CONFLICT(key) DO UPDATE SET value=CAST(value AS INTEGER)+1",
        [],
    )?;
    clear_cache();
    Ok(())
}

/// Drops the cached resolver; called by every vocabulary, binding and alias change.
pub(crate) fn clear_cache() {
    CACHE.with(|cache| *cache.borrow_mut() = None);
}

fn split(canonical: &str) -> (&str, &str) {
    canonical.split_once(':').unwrap_or(("", canonical))
}

/// Returns the row ID of the entity with this canonical key, creating it (uncurated) if new.
pub(crate) fn ensure(tx: &Transaction<'_>, canonical: &str, now: &str) -> Result<i64> {
    let (ty, key) = split(canonical);
    if let Some(id) = find(tx, ty, key)? {
        return Ok(id);
    }
    tx.execute(
        "INSERT INTO entities (public_id,type,key,created_at,updated_at) VALUES (?1,?2,?3,?4,?4)",
        params![uuid::Uuid::now_v7().to_string(), ty, key, now],
    )?;
    Ok(tx.last_insert_rowid())
}

pub(crate) fn find(conn: &Connection, ty: &str, key: &str) -> Result<Option<i64>> {
    Ok(conn
        .prepare_cached("SELECT id FROM entities WHERE type=?1 AND key=?2")?
        .query_row(params![ty, key], |r| r.get(0))
        .optional()?)
}

/// Check a proposed name overlay using the same scope rules as reindexing, but without
/// updating historical projections or touching any other scope's rows.
pub(crate) fn mentions_changed_by_entity(
    conn: &Connection,
    ty: &str,
    key: &str,
    new_aliases: &std::collections::BTreeSet<String>,
) -> Result<bool> {
    let canonical = format!("{ty}:{key}");
    let mut statement = conn.prepare_cached(
        "SELECT s.name,m.entities_json FROM memories m JOIN scopes s ON s.id=m.scope_id
         WHERE m.entities_json<>'[]'",
    )?;
    let mut rows = statement.query([])?;
    with_resolver(conn, |resolver| {
        while let Some(row) = rows.next()? {
            let scope: String = row.get(0)?;
            let encoded: String = row.get(1)?;
            let values: Vec<String> = serde_json::from_str(&encoded)
                .map_err(|_| Error::new("store_unavailable", "invalid stored entities"))?;
            resolver.rules(&scope)?;
            let rules = &resolver.rules[&scope];
            let existing = |ty: &str, key: &str| {
                resolver
                    .aliases
                    .get(&(ty.to_owned(), key.to_owned()))
                    .cloned()
            };
            let proposed = |name_type: &str, alias: &str| {
                if name_type == ty && new_aliases.contains(alias) {
                    Some(key.to_owned())
                } else {
                    existing(name_type, alias)
                }
            };
            for value in values {
                if !value
                    .split_once(':')
                    .is_some_and(|(t, _)| t.eq_ignore_ascii_case(ty))
                {
                    continue;
                }
                let before = rules.resolve_with(&value, &existing).ok();
                // The new canonical row also gives previously unowned mentions an identity.
                if before.as_deref() == Some(canonical.as_str())
                    || before != rules.resolve_with(&value, &proposed).ok()
                {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    })
}

/// Rewrites one memory's `memory_entities` rows from its stored strings and removes the
/// entities it no longer references when nothing else does (design D13). Strings that do not
/// resolve under the rules of the memory's scope get no entity; they stay as stored.
pub(crate) fn index(tx: &Transaction<'_>, rowid: i64, memory: &Memory) -> Result<()> {
    with_resolver(tx, |resolver| {
        index_with(tx, resolver, rowid, &memory.scope, &memory.entities).map(|_| ())
    })
}

// Export emits entity rows before memories. Link only to exact stored keys; a historical
// mention without an exported entity row may have been unresolved in the original store.
pub(crate) fn index_imported_history(
    tx: &Transaction<'_>,
    rowid: i64,
    values: &[String],
) -> Result<()> {
    let mut insert = tx.prepare_cached(
        "INSERT OR IGNORE INTO memory_entities (memory_id,entity_id)
         SELECT ?1,id FROM entities WHERE type=?2 AND key=?3",
    )?;
    for value in values {
        let (ty, key) = split(value);
        insert.execute(params![rowid, ty, key])?;
    }
    Ok(())
}

/// Returns the number of strings that resolved to no entity.
fn index_with(
    tx: &Transaction<'_>,
    resolver: &mut Resolver,
    rowid: i64,
    scope: &str,
    entities: &[String],
) -> Result<usize> {
    let old = {
        let mut statement =
            tx.prepare_cached("SELECT entity_id FROM memory_entities WHERE memory_id=?1")?;
        statement
            .query_map([rowid], |r| r.get::<_, i64>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?
    };
    tx.execute("DELETE FROM memory_entities WHERE memory_id=?1", [rowid])?;
    let mut unresolved = 0;
    let now = model::timestamp(model::now());
    for value in entities {
        match resolver.resolve(scope, value)? {
            Ok(canonical) => {
                let id = ensure(tx, &canonical, &now)?;
                tx.prepare_cached(
                    "INSERT OR IGNORE INTO memory_entities (memory_id,entity_id) VALUES (?1,?2)",
                )?
                .execute(params![rowid, id])?;
            }
            Err(_) => unresolved += 1,
        }
    }
    prune(tx, &old)?;
    Ok(unresolved)
}

/// Deletes those of `ids` that are uncurated and referenced by no memory or relation.
pub(crate) fn prune(tx: &Transaction<'_>, ids: &[i64]) -> Result<usize> {
    // The 1 -> 2 conversion prunes before schema 4 creates the projection table.
    let projections = tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type='table' AND name='memory_projections')",
        [],
        |r| r.get::<_, bool>(0),
    )?;
    let mut statement = tx.prepare_cached(if projections {
        "DELETE FROM entities WHERE id=?1 AND curated=0
        AND NOT EXISTS (SELECT 1 FROM memory_entities WHERE entity_id=?1)
        AND NOT EXISTS (SELECT 1 FROM memory_projections WHERE from_entity=?1 OR to_entity=?1)
        AND NOT EXISTS (SELECT 1 FROM relations WHERE from_kind='entity' AND from_id=entities.public_id)
        AND NOT EXISTS (SELECT 1 FROM relations WHERE to_kind='entity' AND to_id=entities.public_id)"
    } else {
        "DELETE FROM entities WHERE id=?1 AND curated=0
        AND NOT EXISTS (SELECT 1 FROM memory_entities WHERE entity_id=?1)
        AND NOT EXISTS (SELECT 1 FROM relations WHERE from_kind='entity' AND from_id=entities.public_id)
        AND NOT EXISTS (SELECT 1 FROM relations WHERE to_kind='entity' AND to_id=entities.public_id)"
    })?;
    let mut removed = 0;
    for id in ids {
        removed += statement.execute([id])?;
    }
    Ok(removed)
}

/// Deletes every uncurated entity that nothing references.
pub(crate) fn prune_all(tx: &Transaction<'_>) -> Result<usize> {
    let ids = {
        let mut statement = tx.prepare("SELECT id FROM entities WHERE curated=0")?;
        statement
            .query_map([], |r| r.get::<_, i64>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?
    };
    prune(tx, &ids)
}

/// Counts of a re-resolution.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Reindexed {
    pub entities_created: usize,
    pub strings_unresolved: usize,
}

/// Re-resolves every stored entity string (memories in any state) under the store's current
/// vocabularies, bindings and aliases: after apply, bind, unbind and alias changes (design
/// D13). Stored strings are never rewritten.
pub(crate) fn reindex(tx: &Transaction<'_>) -> Result<Reindexed> {
    reindex_with(tx, true)
}

/// As `reindex`; without `prune`, unreferenced uncurated entities stay, as import needs for
/// entity records whose memories follow in a later batch (design D18).
pub(crate) fn reindex_with(tx: &Transaction<'_>, prune: bool) -> Result<Reindexed> {
    clear_cache();
    let mut resolver = Resolver::load(tx)?;
    let before: i64 = tx.query_row("SELECT count(*) FROM entities", [], |r| r.get(0))?;
    let rows = {
        let mut statement = tx.prepare(
            "SELECT m.id,s.name,m.entities_json FROM memories m JOIN scopes s ON s.id=m.scope_id
            WHERE m.entities_json<>'[]' ORDER BY m.id",
        )?;
        statement
            .query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?
    };
    tx.execute("DELETE FROM memory_entities", [])?;
    let mut report = Reindexed::default();
    for (rowid, scope, entities) in rows {
        let entities: Vec<String> = serde_json::from_str(&entities)
            .map_err(|_| Error::new("store_unavailable", "invalid stored entities"))?;
        report.strings_unresolved += index_with(tx, &mut resolver, rowid, &scope, &entities)?;
    }
    if prune {
        prune_all(tx)?;
    }
    let after: i64 = tx.query_row("SELECT count(*) FROM entities", [], |r| r.get(0))?;
    report.entities_created = (after - before).max(0) as usize;
    Ok(report)
}

// ─── Visibility (design D13, D15) ────────────────────────────────────────────

/// Whether a relation row is visible: its scope and every memory end that still exists are
/// allowed.
fn relation_visible(
    policy: &ScopePolicy,
    scope: &str,
    from_scope: Option<&str>,
    to_scope: Option<&str>,
) -> bool {
    policy.allows(scope)
        && from_scope.is_none_or(|s| policy.allows(s))
        && to_scope.is_none_or(|s| policy.allows(s))
}

/// Counts of an entity in the scopes the policy allows, intersected with `scopes` patterns
/// when given: memories that are not forgotten, and visible relations.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Counts {
    pub memories: usize,
    pub relations: usize,
}

pub(crate) fn counts(
    conn: &Connection,
    id: i64,
    public_id: &str,
    policy: &ScopePolicy,
    scopes: &[String],
) -> Result<Counts> {
    let selected = |scope: &str| {
        policy.allows(scope)
            && (scopes.is_empty() || scopes.iter().any(|p| model::scope_matches(p, scope)))
    };
    let mut counts = Counts::default();
    let mut statement = conn.prepare_cached(
        "SELECT s.name, count(*) FROM memory_entities me JOIN memories m ON m.id=me.memory_id
        JOIN scopes s ON s.id=m.scope_id WHERE me.entity_id=?1 AND m.status<>'forgotten'
        GROUP BY s.name",
    )?;
    for row in statement.query_map([id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))? {
        let (scope, count) = row?;
        if selected(&scope) {
            counts.memories += count as usize;
        }
    }
    let mut statement = conn.prepare_cached(
        "SELECT s.name, fs.name, ts.name FROM relations r JOIN scopes s ON s.id=r.scope_id
        LEFT JOIN memories fm ON r.from_kind='memory' AND fm.public_id=r.from_id
        LEFT JOIN scopes fs ON fs.id=fm.scope_id
        LEFT JOIN memories tm ON r.to_kind='memory' AND tm.public_id=r.to_id
        LEFT JOIN scopes ts ON ts.id=tm.scope_id
        WHERE (r.from_kind='entity' AND r.from_id=?1) OR (r.to_kind='entity' AND r.to_id=?1)",
    )?;
    for row in statement.query_map([public_id], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, Option<String>>(1)?,
            r.get::<_, Option<String>>(2)?,
        ))
    })? {
        let (scope, from, to) = row?;
        if selected(&scope) && relation_visible(policy, &scope, from.as_deref(), to.as_deref()) {
            counts.relations += 1;
        }
    }
    Ok(counts)
}

/// Whether an entity is visible to the session: curated, mentioned by a memory that is not
/// forgotten in an allowed scope, or an end of a visible relation (design D13).
pub(crate) fn visible(
    conn: &Connection,
    id: i64,
    public_id: &str,
    curated: bool,
    policy: &ScopePolicy,
) -> Result<bool> {
    if curated {
        return Ok(true);
    }
    let counts = counts(conn, id, public_id, policy, &[])?;
    Ok(counts.memories > 0 || counts.relations > 0)
}

// ─── Filters and query recognition (design D14) ──────────────────────────────

/// One `--entity` filter value, resolved: the stored strings it matches (lowercased for
/// `lower` types and unresolved values, as written for `exact` types) and its entity.
#[derive(Debug, Clone, Default)]
pub(crate) struct FilterMatch {
    pub entity: Option<i64>,
    /// The canonical key, when the value resolves.
    pub key: Option<String>,
    pub lower: Vec<String>,
    pub exact: Vec<String>,
}

/// Resolves entity filter values with every type of the store (reads are not bound to a
/// scope): a value naming an entity matches its canonical key and aliases by the type's case
/// rule; any other value matches stored strings equal to it ignoring case. No stemming.
pub(crate) fn filter_matches(conn: &Connection, values: &[String]) -> Result<Vec<FilterMatch>> {
    if values.is_empty() {
        return Ok(Vec::new());
    }
    let mut resolver = Resolver::load(conn)?;
    let mut matches = Vec::new();
    for value in values {
        let Ok(canonical) = resolver.resolve_any(value)? else {
            matches.push(FilterMatch {
                lower: vec![crate::text::normalize_entity(value)],
                ..FilterMatch::default()
            });
            continue;
        };
        let (ty, key) = split(&canonical);
        let exact = resolver
            .store_types()?
            .types
            .get(ty)
            .is_some_and(|rule| rule.def.case == crate::vocab::CaseRule::Exact);
        let entity = find(conn, ty, key)?;
        let mut forms = vec![canonical.clone()];
        if let Some(id) = entity {
            let mut statement = conn.prepare_cached(
                "SELECT type||':'||alias FROM entity_aliases WHERE entity_id=?1 ORDER BY alias",
            )?;
            forms.extend(
                statement
                    .query_map([id], |r| r.get::<_, String>(0))?
                    .collect::<rusqlite::Result<Vec<_>>>()?,
            );
        }
        matches.push(if exact {
            FilterMatch {
                entity,
                key: Some(canonical),
                exact: forms,
                lower: Vec::new(),
            }
        } else {
            FilterMatch {
                entity,
                key: Some(canonical.clone()),
                lower: forms
                    .iter()
                    .map(|f| crate::text::normalize_entity(f))
                    .collect(),
                exact: Vec::new(),
            }
        });
    }
    Ok(matches)
}

/// Design memory-graph "Recall recognises entities in the query": each whitespace-separated
/// token, stripped of surrounding `,;?()"'` and a trailing `.`, is read as an entity. A
/// `type:key` resolves as a key or alias; a token without a type matches every visible entity
/// whose key or alias equals it by the type's case rule. Returns entity row IDs.
pub(crate) fn recognise(
    conn: &Connection,
    query: &str,
    policy: &ScopePolicy,
) -> Result<BTreeMap<i64, String>> {
    let mut found = BTreeMap::new();
    let tokens = query
        .split_whitespace()
        .map(|token| {
            let token = token.trim_matches(|c| ",;?()\"'".contains(c));
            let token = token.strip_suffix('.').unwrap_or(token);
            token.trim_matches(|c| ",;?()\"'".contains(c))
        })
        .filter(|token| token.chars().any(char::is_alphanumeric))
        .collect::<std::collections::BTreeSet<_>>();
    if tokens.is_empty() {
        return Ok(found);
    }
    let any = conn.query_row("SELECT EXISTS(SELECT 1 FROM entities)", [], |r| {
        r.get::<_, bool>(0)
    })?;
    if !any {
        return Ok(found);
    }
    let mut resolver = Resolver::load(conn)?;
    for token in tokens {
        if token.contains(':')
            && let Ok(canonical) = resolver.resolve_any(token)?
        {
            let (ty, key) = split(&canonical);
            if let Some(id) = find(conn, ty, key)? {
                found.insert(id, canonical.clone());
            }
            continue;
        }
        if token.contains(':') {
            continue;
        }
        let mut statement = conn.prepare_cached(
            "SELECT e.id,e.public_id,e.curated,e.type,e.key,e.key FROM entities e WHERE lower(e.key)=lower(?1)
            UNION SELECT e.id,e.public_id,e.curated,e.type,e.key,a.alias FROM entity_aliases a
            JOIN entities e ON e.id=a.entity_id WHERE lower(a.alias)=lower(?1)",
        )?;
        let rows = statement
            .query_map([token], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, bool>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for (id, public_id, curated, ty, key, matched) in rows {
            let case = resolver
                .store_types()?
                .types
                .get(&ty)
                .map_or(crate::vocab::CaseRule::Lower, |rule| rule.def.case);
            if case.apply(token) != matched {
                continue;
            }
            if visible(conn, id, &public_id, curated, policy)? {
                found.insert(id, format!("{ty}:{key}"));
            }
        }
    }
    Ok(found)
}

// ─── Enforcement (design D5, D8) ─────────────────────────────────────────────

/// D5 rule 1: the visible entities whose key or alias equals `value` ignoring case.
pub(crate) fn untyped_matches(
    conn: &Connection,
    value: &str,
    policy: &ScopePolicy,
) -> Result<Vec<String>> {
    let mut statement = conn.prepare_cached(
        "SELECT DISTINCT e.id,e.public_id,e.curated,e.type,e.key FROM entities e
        LEFT JOIN entity_aliases a ON a.entity_id=e.id
        WHERE lower(e.key)=lower(?1) OR lower(a.alias)=lower(?1) ORDER BY e.type,e.key",
    )?;
    let rows = statement
        .query_map([value], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, bool>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut found = Vec::new();
    for (id, public_id, curated, ty, key) in rows {
        if visible(conn, id, &public_id, curated, policy)? {
            found.push(format!("{ty}:{key}"));
        }
    }
    Ok(found)
}

/// Checks the entity strings a write sets against the rules in effect for `scope` and returns
/// them in canonical form, or fails with `invalid_argument`, `details.violations` and
/// `recovery.suggestions`. Suggestions use only entities visible under `policy`.
pub(crate) fn enforce(
    conn: &Connection,
    policy: &ScopePolicy,
    scope: &str,
    field: &str,
    values: &[String],
) -> Result<Vec<String>> {
    if values.is_empty() {
        return Ok(Vec::new());
    }
    with_resolver(conn, |resolver| {
        let mut canonical = Vec::with_capacity(values.len());
        let mut violations = Vec::new();
        for (index, value) in values.iter().enumerate() {
            match resolver.resolve(scope, value)? {
                Ok(form) => {
                    if !canonical.contains(&form) {
                        canonical.push(form);
                    }
                }
                Err(mut violation) => {
                    let mut candidates = Vec::new();
                    if violation.rule == "entity_untyped" {
                        candidates = untyped_matches(conn, value.trim(), policy)?;
                        if candidates.len() == 1 {
                            violation.suggestion = candidates.pop();
                        }
                    }
                    violations.push((index, value.clone(), violation, candidates));
                }
            }
        }
        if violations.is_empty() {
            return Ok(canonical);
        }
        let rules = resolver.rules(scope)?;
        Err(violation_error(field, scope, rules, violations))
    })
}

fn violation_error(
    field: &str,
    scope: &str,
    rules: &Rules,
    violations: Vec<(usize, String, Violation, Vec<String>)>,
) -> Error {
    let (_, value, first, _) = &violations[0];
    let mut message = format!("entity `{value}` breaks `{}`", first.rule);
    if let Some(ty) = &first.type_name {
        message.push_str(&format!(" of type `{ty}`"));
    }
    if let Some(vocabulary) = &first.package {
        message.push_str(&format!(" (vocabulary `{vocabulary}`)"));
    }
    if let Some(pattern) = &first.pattern {
        message.push_str(&format!("; expected key pattern `{pattern}`"));
    }
    match &first.suggestion {
        Some(form) => message.push_str(&format!("; closest valid form `{form}`")),
        None => message.push_str(&format!(
            "; see `memi catalog --scope {scope}` for the types in effect"
        )),
    }
    let mut suggestions = BTreeMap::new();
    let items = violations
        .iter()
        .map(|(index, value, violation, candidates)| {
            let mut item = crate::vocab::violation_json(violation);
            item["field"] = json!(field);
            item["index"] = json!(index);
            item["value"] = json!(value);
            if let Some(form) = &violation.suggestion {
                suggestions.insert(value.clone(), form.clone());
            } else if let Some(rule) = violation
                .type_name
                .as_ref()
                .and_then(|ty| rules.types.get(ty))
            {
                item["examples"] = json!(rule.def.examples);
            }
            if candidates.len() > 1 {
                item["candidates"] = json!(candidates);
            }
            item
        })
        .collect::<Vec<Value>>();
    Error::usage(message)
        .with_details(json!({"violations": items}))
        .with_recovery(json!({
            "suggestions": suggestions,
            "package": format!("memi catalog --scope {scope}"),
        }))
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use rusqlite::{Connection, params};

    /// DEV-15: re-resolution re-indexes the whole store in the change's transaction. At
    /// 10 000 memories with three entity strings each it stays well under a second in a
    /// release build; the debug budget is wider.
    #[test]
    fn whole_store_reindex_of_10k_memories_is_bounded() {
        const N: i64 = 10_000;
        super::super::register_vec().unwrap();
        let home = tempfile::tempdir().unwrap();
        let mut conn = Connection::open(home.path().join("memi.db")).unwrap();
        conn.pragma_update(None, "journal_mode", "WAL").unwrap();
        super::super::create(&mut conn).unwrap();
        conn.execute(
            "INSERT INTO scopes (id,name,created_at,updated_at) VALUES (1,'s','t','t')",
            [],
        )
        .unwrap();
        {
            let tx = conn.transaction().unwrap();
            for i in 0..N {
                let entities = format!(
                    "[\"person:p{}\",\"project:x{}\",\"Place:Here{}\"]",
                    i % 500,
                    i % 50,
                    i
                );
                tx.execute(
                    "INSERT INTO memories (id,public_id,scope_id,kind,summary,text,text_hash,source,
                    entities_json,created_at,updated_at) VALUES (?1,?2,1,'note','s','t','h','test',?3,'t','t')",
                    params![i + 1, format!("01900000-0000-7000-8000-{i:012}"), entities],
                )
                .unwrap();
            }
            tx.commit().unwrap();
        }
        let tx = conn.transaction().unwrap();
        let started = Instant::now();
        let first = super::reindex(&tx).unwrap();
        let cold = started.elapsed();
        let started = Instant::now();
        let second = super::reindex(&tx).unwrap();
        let warm = started.elapsed();
        tx.commit().unwrap();
        assert_eq!(first.entities_created, 500 + 50 + N as usize);
        assert_eq!(first.strings_unresolved, 0);
        assert_eq!(second, super::Reindexed::default());
        eprintln!("reindex of {N} memories: cold {cold:?}, warm {warm:?}");
        let budget = if cfg!(debug_assertions) {
            Duration::from_secs(5)
        } else {
            Duration::from_secs(2)
        };
        assert!(warm < budget, "reindex took {warm:?}");
    }
}
