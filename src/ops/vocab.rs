//! Package operations: the Agent previews a binding through `catalog` with `check` (tool
//! `memory_catalog`) and the Admin changes `package.apply|bind|unbind` (tool `memory_package`)
//! (design D7, D9, D10, D14, D16, D19).

use std::collections::{BTreeMap, BTreeSet, HashMap};

use rusqlite::{Connection, Transaction, params};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{Metadata, Operation, Toolset, changes::write_meta};
use crate::{
    error::{Error, Result},
    model,
    server::{ScopePolicy, Server},
    store::events::Outbox,
    vocab::{self, CORE, Catalog, Definition, RelationDef, Rules, TypeDef},
};

const fn admin_meta(method: &'static str, cli_path: &'static [&'static str]) -> Metadata {
    // Applying replaces a package's earlier definition and unbinding drops a binding.
    Metadata {
        toolset: Toolset::Admin,
        destructive: true,
        ..write_meta(method, cli_path, "memory_package", true)
    }
}

#[derive(Debug, Default, Serialize, Deserialize, JsonSchema)]
pub struct PackageCheckRequest {
    /// Scopes or patterns (`*`, `prefix*`) to check; omit for every allowed scope.
    #[serde(default)]
    pub scopes: Vec<String>,
    /// Check as if this package were also bound to the selected scopes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Maximum items to return, 1 to 1000 (default 100).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
}

/// A stored entity string or relation that breaks the rules of its scope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CheckItem {
    /// `entity`, `relation` or `field` (a typed record's unresolved issue).
    pub kind: String,
    pub scope: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub index: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    pub value: String,
    pub rule: String,
    #[serde(default, rename = "type", skip_serializing_if = "Option::is_none")]
    pub type_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggestion: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length: Option<crate::typed::LengthDiagnostic>,
}

impl CheckItem {
    /// What the item is about and the rule it breaks: narrowing compares these (design D10),
    /// so an item that breaks a different rule after the change (for example a non-canonical
    /// string that a new pattern makes invalid) counts as breaking.
    fn subject(&self) -> String {
        json!([
            self.kind,
            self.memory,
            self.index,
            self.from,
            self.to,
            self.role,
            self.value,
            self.rule
        ])
        .to_string()
    }
}

#[derive(Debug, Default, Serialize, Deserialize, JsonSchema)]
pub struct PackageCheckResult {
    pub total: usize,
    pub counts: BTreeMap<String, usize>,
    pub items: Vec<CheckItem>,
}

pub(crate) fn check_on(
    conn: &rusqlite::Connection,
    policy: &crate::server::ScopePolicy,
    request: PackageCheckRequest,
    package_visibility: Option<&crate::server::ScopePolicy>,
) -> Result<PackageCheckResult> {
    let limit = request.limit.unwrap_or(100) as usize;
    if !(1..=1000).contains(&limit) {
        return Err(Error::usage("limit must be from 1 to 1000"));
    }
    for pattern in &request.scopes {
        model::validate_scope_pattern(pattern)?;
    }
    let catalog = Catalog::load(conn)?;
    if let Some(name) = &request.name
        && catalog.get(name).is_none_or(|v| {
            package_visibility.is_some_and(|visible| {
                !v.bindings.is_empty()
                    && !v.bindings.iter().any(|pattern| visible.may_match(pattern))
            })
        })
    {
        return Err(not_found(name));
    }
    let selected = |scope: &str| {
        policy.allows(scope)
            && (request.scopes.is_empty()
                || request
                    .scopes
                    .iter()
                    .any(|pattern| model::scope_matches(pattern, scope)))
    };
    let mut items = collect(conn, &catalog, request.name.as_deref(), &selected, policy)?;
    // Field diagnostics are reported, never used to refuse a definition change: a new
    // required field or limit must not block its own package.
    items.extend(field_items(
        conn,
        &catalog,
        &selected,
        request.name.as_deref(),
    )?);
    // D5 rule 1, as on writes: an untyped string matching one visible entity suggests it.
    let mut matches = HashMap::<String, Option<String>>::new();
    for item in &mut items {
        if item.kind == "entity" && item.rule == "entity_untyped" {
            let value = item.value.trim();
            if !matches.contains_key(value) {
                let mut found = crate::store::entities::untyped_matches(conn, value, policy)?;
                let one = (found.len() == 1).then(|| found.remove(0));
                matches.insert(value.to_owned(), one);
            }
            item.suggestion = matches[value].clone();
        }
    }
    Ok(summarize(items, limit))
}

/// Typed records of selected scopes whose fields break the active definition: rejected or
/// unresolved values, required fields without a value, and types that are no longer active.
fn field_items(
    conn: &Connection,
    catalog: &Catalog,
    selected: &dyn Fn(&str) -> bool,
    package_filter: Option<&str>,
) -> Result<Vec<CheckItem>> {
    let mut statement = conn.prepare(
        "SELECT m.public_id,s.name,m.type,m.fields_json,m.issues_json,
            CASE WHEN NOT m.summary_defaulted THEN m.summary END FROM memories m
        JOIN scopes s ON s.id=m.scope_id WHERE m.type IS NOT NULL AND m.status<>'forgotten'
        ORDER BY s.name,m.public_id",
    )?;
    let rows = statement
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, Option<String>>(5)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let invalid = || Error::new("store_unavailable", "invalid stored fields");
    let mut items = Vec::new();
    for (id, scope, type_name, fields, issues, summary) in rows {
        if !selected(&scope) {
            continue;
        }
        let item = |value: String, rule: &str, package: Option<String>| CheckItem {
            kind: "field".into(),
            scope: scope.clone(),
            memory: Some(id.clone()),
            index: None,
            from: None,
            to: None,
            role: None,
            value,
            rule: rule.into(),
            type_name: Some(type_name.clone()),
            package,
            pattern: None,
            suggestion: None,
            length: None,
        };
        let Some((package, ty)) = catalog.memory_type(&scope, &type_name) else {
            items.push(item(type_name.clone(), "type_inactive", None));
            continue;
        };
        let fields = serde_json::from_str(&fields).map_err(|_| invalid())?;
        let stored: Vec<model::Issue> = serde_json::from_str(&issues).map_err(|_| invalid())?;
        for issue in crate::typed::current_issues(ty, &fields, &stored) {
            items.push(item(
                issue.field,
                &issue.code,
                Some(package.definition.name.clone()),
            ));
        }
        if package_filter.is_none_or(|name| package.definition.name == name) {
            for diagnostic in
                crate::typed::length_diagnostics(ty, summary.as_deref(), |name| fields.get(name))
            {
                let mut finding = item(
                    diagnostic.path.clone(),
                    &diagnostic.code,
                    Some(package.definition.name.clone()),
                );
                finding.suggestion = Some(diagnostic.message.clone());
                finding.length = Some(diagnostic);
                items.push(finding);
            }
        }
    }
    Ok(items)
}

fn summarize(items: Vec<CheckItem>, limit: usize) -> PackageCheckResult {
    let mut counts = BTreeMap::new();
    for item in &items {
        *counts.entry(item.rule.clone()).or_insert(0) += 1;
    }
    PackageCheckResult {
        total: items.len(),
        counts,
        items: items.into_iter().take(limit).collect(),
    }
}

/// The resolver over stored data (design D9): every entity string of a memory that is not
/// forgotten and every relation, in the scopes `selected` accepts, checked against the rules in
/// effect for its scope (plus `extra` as if bound there).
fn collect(
    conn: &Connection,
    catalog: &Catalog,
    extra: Option<&str>,
    selected: &dyn Fn(&str) -> bool,
    policy: &ScopePolicy,
) -> Result<Vec<CheckItem>> {
    let mut cache = HashMap::<String, Rules>::new();
    let mut rules = |scope: &str| -> Result<Rules> {
        if let Some(rules) = cache.get(scope) {
            return Ok(rules.clone());
        }
        let rules = catalog.rules(scope, extra)?;
        cache.insert(scope.to_owned(), rules.clone());
        Ok(rules)
    };
    let aliases = crate::store::entities::aliases(conn)?;
    let alias = |ty: &str, key: &str| aliases.get(&(ty.to_owned(), key.to_owned())).cloned();
    let mut items = Vec::new();
    let mut memories = conn.prepare(
        "SELECT m.public_id,s.name,m.entities_json FROM memories m JOIN scopes s ON s.id=m.scope_id
        WHERE m.status<>'forgotten' AND m.entities_json<>'[]' ORDER BY s.name,m.public_id",
    )?;
    let rows = memories
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (id, scope, entities) in rows {
        if !selected(&scope) {
            continue;
        }
        let entities: Vec<String> = serde_json::from_str(&entities)
            .map_err(|_| Error::new("store_unavailable", "invalid stored entities"))?;
        let rules = rules(&scope)?;
        for (index, value) in entities.into_iter().enumerate() {
            let violation = match rules.resolve_with(&value, &alias) {
                Ok(canonical) if canonical == value => continue,
                Ok(canonical) => vocab::Violation {
                    rule: "entity_not_canonical",
                    type_name: canonical.split_once(':').map(|(ty, _)| ty.to_owned()),
                    package: canonical
                        .split_once(':')
                        .and_then(|(ty, _)| rules.types.get(ty))
                        .map(|rule| rule.package.clone()),
                    pattern: None,
                    suggestion: Some(canonical),
                },
                Err(violation) => violation,
            };
            items.push(CheckItem {
                kind: "entity".into(),
                scope: scope.clone(),
                memory: Some(id.clone()),
                index: Some(index),
                from: None,
                to: None,
                role: None,
                value,
                rule: violation.rule.into(),
                type_name: violation.type_name,
                package: violation.package,
                pattern: violation.pattern,
                suggestion: violation.suggestion,
                length: None,
            });
        }
    }
    let mut relations = conn.prepare(
        "SELECT r.from_kind,r.from_id,r.to_kind,r.to_id,r.relation,r.role,s.name,
            fm.status,fs.name,tm.status,ts.name,fe.type,te.type
        FROM relations r JOIN scopes s ON s.id=r.scope_id
        LEFT JOIN memories fm ON r.from_kind='memory' AND fm.public_id=r.from_id
        LEFT JOIN scopes fs ON fs.id=fm.scope_id
        LEFT JOIN memories tm ON r.to_kind='memory' AND tm.public_id=r.to_id
        LEFT JOIN scopes ts ON ts.id=tm.scope_id
        LEFT JOIN entities fe ON r.from_kind='entity' AND fe.public_id=r.from_id
        LEFT JOIN entities te ON r.to_kind='entity' AND te.public_id=r.to_id
        ORDER BY s.name,r.from_id,r.to_id,r.relation,r.role",
    )?;
    let rows = relations
        .query_map([], |r| {
            Ok((
                [
                    r.get::<_, String>(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                ],
                [
                    r.get::<_, Option<String>>(7)?,
                    r.get(8)?,
                    r.get(9)?,
                    r.get(10)?,
                    r.get(11)?,
                    r.get(12)?,
                ],
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (
        [from_kind, from, to_kind, to, relation, role, scope],
        [
            from_status,
            from_scope,
            to_status,
            to_scope,
            from_type,
            to_type,
        ],
    ) in rows
    {
        // D15: the relation's scope and every memory end that still exists must be allowed.
        let hidden = |scope: &Option<String>| scope.as_deref().is_some_and(|s| !policy.allows(s));
        if !selected(&scope)
            || hidden(&from_scope)
            || hidden(&to_scope)
            || from_status.as_deref() == Some("forgotten")
            || to_status.as_deref() == Some("forgotten")
        {
            continue;
        }
        let end = |kind: &str, ty: Option<String>| {
            if kind == "memory" {
                vocab::MEMORY.to_owned()
            } else {
                ty.unwrap_or_else(|| vocab::ENTITY.to_owned())
            }
        };
        let rules = rules(&scope)?;
        if let Err(violation) = rules.check_relation(
            &relation,
            &end(&from_kind, from_type),
            &end(&to_kind, to_type),
            &role,
        ) {
            items.push(CheckItem {
                kind: "relation".into(),
                scope,
                memory: None,
                index: None,
                from: Some(from),
                to: Some(to),
                role: (!role.is_empty()).then_some(role),
                value: relation,
                rule: violation.rule.into(),
                type_name: None,
                package: violation.package,
                pattern: None,
                suggestion: None,
                length: None,
            });
        }
    }
    Ok(items)
}

/// Design D10: a narrowing applies only if no stored item breaks that did not break before.
fn narrowing(
    tx: &Transaction<'_>,
    before: &Catalog,
    after: &Catalog,
    read: &crate::retrieval::EligibleScopes,
) -> Result<()> {
    let everything = |_: &str| true;
    let unrestricted = ScopePolicy::unrestricted();
    let old = collect(tx, before, None, &everything, &unrestricted)?
        .into_iter()
        .map(|item| item.subject())
        .collect::<BTreeSet<_>>();
    let breaking = collect(tx, after, None, &everything, &unrestricted)?
        .into_iter()
        .filter(|item| !old.contains(&item.subject()))
        .collect::<Vec<_>>();
    if breaking.is_empty() {
        return Ok(());
    }
    let total = breaking.len();
    let visible = unrestricted.intersect_literals(&read.names);
    let breaking = collect(tx, after, None, &|scope| visible.allows(scope), &visible)?
        .into_iter()
        .filter(|item| !old.contains(&item.subject()))
        .collect::<Vec<_>>();
    let error = narrowing_error(total, breaking, read)?;
    Err(error)
}

fn narrowing_error<T: Serialize>(
    total: usize,
    visible: Vec<T>,
    read: &crate::retrieval::EligibleScopes,
) -> Result<Error> {
    let count = visible.len();
    let message = if count == total && read.omitted.is_empty() {
        format!(
            "the change would break {count} stored item(s); fix them first (see `memi package check`)"
        )
    } else {
        "the change would break stored items; fix them first (see `memi package check`)".into()
    };
    let mut details =
        json!({"total": count, "violations": visible.into_iter().take(100).collect::<Vec<_>>()});
    if let Some(warning) = read.warning() {
        details["warnings"] = json!([warning]);
    }
    Ok(Error::new("invalid_state", message).with_details(details))
}

fn diagnostic_scopes(
    conn: &Connection,
    privacy: crate::retrieval::Privacy,
    scopes: &[String],
    exact: Option<&str>,
) -> Result<crate::retrieval::EligibleScopes> {
    let mut selected = crate::retrieval::EligibleScopes {
        names: Vec::new(),
        omitted: BTreeMap::new(),
    };
    let mut stmt = conn.prepare("SELECT name FROM scopes ORDER BY name")?;
    for scope in stmt.query_map([], |row| row.get::<_, String>(0))? {
        let scope = scope?;
        let level = crate::retrieval::stored_privacy(conn, &scope)?;
        if level <= privacy || scopes.contains(&scope) || exact == Some(&scope) {
            selected.names.push(scope);
        } else {
            *selected.omitted.entry(level).or_default() += 1;
        }
    }
    Ok(selected)
}

// ─── Changes ─────────────────────────────────────────────────────────────────

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PackageApplyRequest {
    /// The package definition; it replaces the stored one (a missing type is a removal).
    pub definition: Definition,
    /// Self-describing Lua file contents, not paths.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lua: Vec<String>,
    #[serde(flatten)]
    pub preview: PreviewOptions,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct PackageBindRequest {
    /// Package to bind.
    pub package: String,
    /// Exact scope, `*`, or `prefix*`.
    pub pattern: String,
    #[serde(flatten)]
    pub preview: PreviewOptions,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct PackageUnbindRequest {
    /// Package to unbind.
    pub package: String,
    /// The bound pattern to remove.
    pub pattern: String,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct PackageChangeResult {
    pub package: String,
    pub version: i64,
    pub changed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<RetentionPreview>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct PackageBindResult {
    pub package: String,
    pub pattern: String,
    pub version: i64,
    pub changed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<RetentionPreview>,
}

#[derive(Debug, Default, Serialize, Deserialize, JsonSchema)]
pub struct PreviewOptions {
    /// Preview this definition change without committing it or writing events.
    #[serde(default)]
    pub dry_run: bool,
    /// Confirm changes to expiry dates or automatic forgetting.
    #[serde(default)]
    pub confirm: bool,
    /// Maximum number of visible scope and type groups, from 1 to 1000.
    pub limit: Option<u32>,
    /// Exact scopes to include in the preview regardless of the read privacy level.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scopes: Vec<String>,
}

#[derive(Debug, Default, Serialize, Deserialize, JsonSchema)]
pub struct RetentionPreview {
    pub total: usize,
    pub groups: Vec<RetentionGroup>,
    pub truncated: bool,
    pub confirmation_required: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<super::read::Warning>,
}

#[derive(Debug, Default, Serialize, Deserialize, JsonSchema)]
pub struct RetentionGroup {
    pub scope: String,
    pub privacy: crate::retrieval::Privacy,
    #[serde(rename = "type")]
    pub type_name: String,
    pub expiring_now: usize,
    pub expiring_later: usize,
    pub returning_to_live: usize,
    pub scheduled_forgetting: usize,
    pub waiting_for_link: usize,
    pub forgotten_losing_embeddings: usize,
}

impl PreviewOptions {
    fn validate(&self) -> Result<()> {
        if self.dry_run && self.confirm {
            return Err(Error::usage("use dry_run or confirm, not both"));
        }
        if self.limit.is_some_and(|n| !(1..=1000).contains(&n)) {
            return Err(Error::usage("limit must be from 1 to 1000"));
        }
        for scope in &self.scopes {
            model::validate_scope(scope)?;
        }
        Ok(())
    }

    fn require_confirmation(&self, preview: &RetentionPreview) -> Result<()> {
        if preview.confirmation_required && !self.dry_run && !self.confirm {
            return Err(Error::new("confirmation_required", "retention changes need confirmation; preview with --dry-run or apply with --yes (MCP: dry_run or confirm)")
                .with_details(json!({"preview": preview})));
        }
        Ok(())
    }
}

impl Operation for PackageApplyRequest {
    type Output = PackageChangeResult;
    const META: Metadata = admin_meta("package.apply", &["package", "apply"]);
}
impl Operation for PackageBindRequest {
    type Output = PackageBindResult;
    const META: Metadata = admin_meta("package.bind", &["package", "bind"]);
}

impl Operation for PackageUnbindRequest {
    type Output = PackageBindResult;
    const META: Metadata = admin_meta("package.unbind", &["package", "unbind"]);
}

fn not_found(name: &str) -> Error {
    Error::new("not_found", format!("package `{name}` does not exist"))
}

/// Design D10: package changes act on the whole store, so they need an unrestricted policy.
fn unrestricted(server: &Server) -> Result<()> {
    if server.policy.restricted() {
        return Err(Error::new(
            "permission_denied",
            "package changes need a session whose scope policy allows every scope",
        ));
    }
    Ok(())
}

pub(crate) fn record(
    tx: &Transaction<'_>,
    outbox: &mut Outbox,
    now: &str,
    package: &str,
    version: i64,
    action: &str,
    detail: Value,
) -> Result<()> {
    tx.execute(
        "INSERT INTO package_changes (package,seq,version,action,detail_json,at)
        VALUES (?1,(SELECT COALESCE(max(seq),0)+1 FROM package_changes WHERE package=?1),?2,?3,?4,?5)",
        params![package, version, action, detail.to_string(), now],
    )?;
    // D16: no scope, no definitions; only the name, the version and the action.
    outbox.append(
        tx,
        now,
        "package.changed",
        None,
        Vec::new(),
        json!({"package": package, "version": version, "action": action}),
    )
}

pub(crate) fn insert_type(
    tx: &Transaction<'_>,
    package: &str,
    ty: &TypeDef,
    added_in: i64,
) -> Result<()> {
    tx.execute(
        "INSERT INTO package_entities (name,package,pattern,case_rule,description,examples_json,added_in)
        VALUES (?1,?2,?3,?4,?5,?6,?7)",
        params![ty.name, package, ty.pattern, ty.case.as_str(), ty.description, json!(ty.examples).to_string(), added_in],
    )?;
    Ok(())
}

pub(crate) fn insert_relation(
    tx: &Transaction<'_>,
    package: &str,
    relation: &RelationDef,
    added_in: i64,
) -> Result<()> {
    tx.execute(
        "INSERT INTO package_relations (name,package,from_json,to_json,roles_json,inverse,description,added_in)
        VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
        params![
            relation.name,
            package,
            json!(relation.from).to_string(),
            json!(relation.to).to_string(),
            json!(relation.roles).to_string(),
            relation.inverse,
            relation.description,
            added_in
        ],
    )?;
    Ok(())
}

fn bump(tx: &Transaction<'_>, package: &str, now: &str) -> Result<i64> {
    Ok(tx.query_row(
        "UPDATE packages SET version=version+1,updated_at=?2 WHERE name=?1 RETURNING version",
        params![package, now],
        |r| r.get(0),
    )?)
}

/// Replaces the kinds, memory types and views of `package`, keeping each name's first version.
pub(crate) fn replace_parts(
    tx: &Transaction<'_>,
    package: &str,
    definition: &Definition,
    version: i64,
) -> Result<()> {
    let added = |table: &str| -> Result<HashMap<String, i64>> {
        let mut statement = tx.prepare(&format!(
            "SELECT name,added_in FROM {table} WHERE package=?1"
        ))?;
        Ok(statement
            .query_map([package], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?)
    };
    let (kinds, types) = (added("package_kinds")?, added("package_types")?);
    for table in ["package_kinds", "package_types", "package_views"] {
        tx.execute(&format!("DELETE FROM {table} WHERE package=?1"), [package])?;
    }
    for (name, kind) in &definition.kinds {
        tx.execute(
            "INSERT INTO package_kinds (name,package,description,added_in) VALUES (?1,?2,?3,?4)",
            params![
                name,
                package,
                kind.description,
                kinds.get(name).copied().unwrap_or(version)
            ],
        )?;
    }
    for (name, ty) in &definition.types {
        tx.execute(
            "INSERT INTO package_types (name,package,definition_json,added_in) VALUES (?1,?2,?3,?4)",
            params![name, package, json!(ty).to_string(), types.get(name).copied().unwrap_or(version)],
        )?;
    }
    let mut insert = tx.prepare_cached(
        "INSERT INTO package_views (package,name,definition_json) VALUES (?1,?2,?3)",
    )?;
    for (name, view) in &definition.views {
        insert.execute(params![package, name, view.to_string()])?;
    }
    for (name, operation) in &definition.operations {
        let raw = crate::views::tagged_operation(operation.clone());
        insert.execute(params![package, name, raw.to_string()])?;
    }
    Ok(())
}

/// A change may not orphan a kind or memory type in use, or change the behavior, identity,
/// kind or a field's type of a type that has records. Adding required fields is allowed.
fn narrowing_parts(
    tx: &Transaction<'_>,
    before: &Definition,
    after: &Definition,
    read: &crate::retrieval::EligibleScopes,
) -> Result<()> {
    let mut broken = Vec::new();
    let mut total = 0;
    let mut note = |(id, scope): (String, String), what: &str, reason: String| {
        total += 1;
        if read.names.binary_search(&scope).is_ok() {
            broken.push(json!({"id": id, "kind": what, "reason": reason}));
        }
    };
    let ids = |sql: &str, arg: &str| -> Result<Vec<(String, String)>> {
        let mut statement = tx.prepare(sql)?;
        Ok(statement
            .query_map([arg], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?)
    };
    for kind in before
        .kinds
        .keys()
        .filter(|k| !after.kinds.contains_key(*k))
    {
        for id in ids(
            "SELECT m.public_id,s.name FROM memories m JOIN scopes s ON s.id=m.scope_id WHERE m.kind=?1 ORDER BY m.id",
            kind,
        )? {
            note(id, "kind", format!("kind `{kind}` is still used"));
        }
    }
    for (name, old) in &before.types {
        let list = "SELECT m.public_id,s.name FROM memories m JOIN scopes s ON s.id=m.scope_id WHERE m.type=?1 ORDER BY m.id";
        let Some(new) = after.types.get(name) else {
            for id in ids(list, name)? {
                note(id, "type", format!("type `{name}` is still used"));
            }
            continue;
        };
        let mut reasons = Vec::new();
        if old.kind != new.kind {
            reasons.push("the kind changed".to_owned());
        }
        if old.behavior != new.behavior {
            reasons.push("the behavior changed".to_owned());
        }
        if old.identity != new.identity {
            reasons.push("the identity changed".to_owned());
        }
        if let Some(reason) = reasons.first() {
            for id in ids(list, name)? {
                note(id, "type", format!("type `{name}`: {reason}"));
            }
        }
        for (field, def) in &old.fields {
            let gone = match new.fields.get(field) {
                None => Some("the field was removed".to_owned()),
                Some(next) if next.field_type != def.field_type => {
                    Some("the field type changed".to_owned())
                }
                Some(next) => def
                    .values
                    .iter()
                    .any(|v| !next.values.contains(v))
                    .then(|| "an enum value was removed".to_owned()),
            };
            if let Some(reason) = gone {
                for id in ids(
                    &format!(
                        "SELECT m.public_id,s.name FROM memories m JOIN scopes s ON s.id=m.scope_id WHERE m.type=?1 AND json_extract(m.fields_json,'$.{field}') IS NOT NULL ORDER BY m.id"
                    ),
                    name,
                )? {
                    note(
                        id,
                        "field",
                        format!("type `{name}` field `{field}`: {reason}"),
                    );
                }
            }
        }
    }
    if total == 0 {
        return Ok(());
    }
    Err(narrowing_error(total, broken, read)?)
}

fn regenerate_summaries(
    tx: &Transaction<'_>,
    before: &Catalog,
    after: &Catalog,
    now: &str,
) -> Result<()> {
    let mut statement = tx.prepare(
        "SELECT m.id, s.name, m.type FROM memories m JOIN scopes s ON s.id=m.scope_id
         WHERE m.type IS NOT NULL AND m.summary_defaulted",
    )?;
    let records = statement
        .query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let limits =
        |ty: &vocab::MemoryType| ty.limits.as_ref().and_then(|l| l.summary.as_ref()).cloned();
    for (rowid, scope, name) in records {
        let Some((_, ty)) = after.memory_type(&scope, &name) else {
            continue;
        };
        let old_limit = before
            .memory_type(&scope, &name)
            .and_then(|(_, ty)| limits(ty));
        if limits(ty) == old_limit {
            continue;
        }
        let Some(row) = crate::store::records::find(tx, now, "WHERE m.id=?1", [rowid])? else {
            continue;
        };
        let mut memory = row.memory;
        let summary = crate::typed::generated_summary(
            ty,
            memory.rendered_text.as_deref().unwrap_or(&memory.text),
        );
        if memory.summary != summary {
            memory.summary = summary;
            tx.execute(
                "UPDATE memories SET summary=?1 WHERE id=?2",
                params![memory.summary, rowid],
            )?;
            crate::store::records::write_text_index(tx, rowid, &memory)?;
        }
    }
    Ok(())
}

fn reconcile_expiry(
    tx: &Transaction<'_>,
    before: &Catalog,
    after: &Catalog,
    package: &str,
    now: &str,
    options: &PreviewOptions,
    visibility: (crate::retrieval::Privacy, Option<&str>),
) -> Result<RetentionPreview> {
    use crate::{
        ops::{retention, typed_write},
        store::records,
    };
    let (privacy, exact_binding) = visibility;
    let configured: BTreeSet<_> = [before, after]
        .into_iter()
        .flat_map(|catalog| catalog.get(package))
        .flat_map(|entry| &entry.definition.types)
        .filter_map(|(name, ty)| (ty.expire.is_some() || ty.forget.is_some()).then_some(name))
        .collect();
    if configured.is_empty() {
        return Ok(RetentionPreview::default());
    }
    let mut groups = BTreeMap::new();
    let mut preview = RetentionPreview::default();
    let mut omissions = crate::retrieval::EligibleScopes {
        names: Vec::new(),
        omitted: BTreeMap::new(),
    };
    let mut stmt = tx.prepare("SELECT id,name FROM scopes ORDER BY name")?;
    for scope in stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))? {
        let (scope_id, scope) = scope?;
        let level = crate::retrieval::stored_privacy(tx, &scope)?;
        let visible =
            level <= privacy || options.scopes.contains(&scope) || exact_binding == Some(&scope);
        let mut omitted = false;
        for name in &configured {
            let old = before.memory_type(&scope, name).map(|(_, ty)| ty);
            let ty = after.memory_type(&scope, name).map(|(_, ty)| ty);
            let expiry_changed =
                old.and_then(|t| t.expire.as_ref()) != ty.and_then(|t| t.expire.as_ref());
            let prior_rule = old.and_then(|t| t.forget.as_ref());
            let next_rule = ty.and_then(|t| t.forget.as_ref());
            let timing = |rule: Option<&vocab::TypeForget>| {
                rule.and_then(vocab::TypeForget::timing)
                    .map(|(d, l)| (d.to_owned(), l))
            };
            let timing_changed = timing(prior_rule) != timing(next_rule);
            let dropping = next_rule.is_some_and(|r| r.drop_embedding)
                && !prior_rule.is_some_and(|r| r.drop_embedding);
            if !expiry_changed && !timing_changed && !dropping {
                continue;
            }
            if !visible {
                preview.confirmation_required |= expiry_changed || timing_changed;
                omitted = true;
            }
            let mut rows = tx.prepare_cached(
                "SELECT id FROM memories WHERE scope_id=?1 AND type=?2 ORDER BY id",
            )?;
            let ids = rows
                .query_map(params![scope_id, name], |r| r.get::<_, i64>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            for id in ids {
                let Some(row) = records::find(tx, now, "WHERE m.id=?1", [id])? else {
                    continue;
                };
                let mut memory = row.memory;
                let old_end = memory.expires_at.clone();
                let old_state = memory.state.clone();
                if expiry_changed && matches!(old_state.as_str(), "live" | "expired") {
                    let start = memory
                        .updated_at
                        .parse::<chrono::DateTime<chrono::Utc>>()
                        .map_err(|_| Error::new("store_unavailable", "invalid record timestamp"))?;
                    retention::apply_type_expiry(tx, &mut memory, ty, start, now)?;
                }
                let date_changed = old_end != memory.expires_at;
                if date_changed {
                    if old_state == "expired"
                        && memory.state == "live"
                        && let Some(key) =
                            ty.and_then(|t| crate::typed::identity_key(t, &memory.fields))
                    {
                        if let Some(owner) =
                            typed_write::find_owner(tx, &scope, name, &key, Some(&memory.id), now)?
                        {
                            if visible {
                                return Err(typed_write::conflict(&owner));
                            }
                            return Err(Error::new(
                                "conflict",
                                "retention change conflicts with a current record",
                            ));
                        }
                        tx.execute(
                            "UPDATE memories SET identity_key=?2 WHERE id=?1",
                            params![id, key],
                        )?;
                        tx.execute(
                            "UPDATE memory_cleanup SET identity_released=0 WHERE memory_id=?1",
                            [id],
                        )?;
                    }
                    tx.execute(
                        "UPDATE memories SET expires_at=?2 WHERE id=?1",
                        params![id, memory.expires_at],
                    )?;
                    records::save_expiry_source(tx, id, memory.expires_at_source)?;
                }
                let eligible = matches!(memory.state.as_str(), "live" | "expired")
                    && !memory.pinned
                    && memory.managed.is_none()
                    && memory.authority == "local";
                let timing_affected = eligible
                    && (timing_changed || date_changed)
                    && (prior_rule.and_then(vocab::TypeForget::timing).is_some()
                        && old_end.is_some()
                        || next_rule.and_then(vocab::TypeForget::timing).is_some()
                            && memory.expires_at.is_some());
                if timing_changed || date_changed {
                    retention::reschedule(tx, id, next_rule, now, timing_changed || date_changed)?;
                }
                let loses = dropping && memory.state == "forgotten" && tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM memory_embeddings WHERE memory_id=?1 AND state='embedded')", [id], |r| r.get::<_, bool>(0))?;
                if dropping && memory.state == "forgotten" {
                    retention::drop_embedding(tx, id, &memory.id)?;
                }
                preview.confirmation_required |= date_changed || timing_affected;
                if visible && (date_changed || timing_affected || loses) {
                    let group = groups
                        .entry((scope.clone(), (*name).clone()))
                        .or_insert_with(|| RetentionGroup {
                            scope: scope.clone(),
                            privacy: level,
                            type_name: (*name).clone(),
                            ..Default::default()
                        });
                    if date_changed {
                        match (
                            old_state.as_str(),
                            memory.state.as_str(),
                            memory.expires_at.is_some(),
                        ) {
                            ("expired", "live", _) => group.returning_to_live += 1,
                            (_, "expired", _) => group.expiring_now += 1,
                            (_, "live", true) => group.expiring_later += 1,
                            _ => {}
                        }
                    }
                    if timing_affected
                        && let Some((_, linked)) = next_rule.and_then(vocab::TypeForget::timing)
                        && memory.expires_at.is_some()
                    {
                        group.scheduled_forgetting += 1;
                        if linked && !retention::has_lasting_link(tx, &memory.id, now)? {
                            group.waiting_for_link += 1;
                        }
                    }
                    if loses {
                        group.forgotten_losing_embeddings += 1;
                    }
                }
            }
        }
        if omitted {
            *omissions.omitted.entry(level).or_default() += 1;
        }
    }
    preview.warnings.extend(omissions.warning());
    preview.total = groups.len();
    let limit = options.limit.unwrap_or(100) as usize;
    preview.truncated = preview.total > limit;
    preview.groups = groups.into_values().take(limit).collect();
    Ok(preview)
}

fn reconcile_embedding(
    tx: &Transaction<'_>,
    before: &Catalog,
    after: &Catalog,
    package: &str,
    now: &str,
    embed: Option<&crate::embed::EmbedClient>,
) -> Result<()> {
    use crate::{embed::queue, store::records};
    let excluded_types: std::collections::BTreeSet<_> = [before, after]
        .into_iter()
        .flat_map(|catalog| catalog.get(package))
        .flat_map(|entry| &entry.definition.types)
        .filter_map(|(name, ty)| (ty.embed == Some(false)).then_some(name))
        .collect();
    if excluded_types.is_empty() {
        return Ok(());
    }
    let mut stmt = tx.prepare(
        "SELECT m.id,m.public_id,m.type,s.name,m.summary_defaulted
        FROM memories m JOIN scopes s ON s.id=m.scope_id
        WHERE m.type IN (SELECT value FROM json_each(?1))",
    )?;
    let rows = stmt
        .query_map([json!(excluded_types).to_string()], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, bool>(4)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (rowid, id, name, scope, summary_defaulted) in rows {
        let excluded = |catalog: &Catalog| {
            catalog
                .memory_type(&scope, &name)
                .is_some_and(|(_, ty)| ty.embed == Some(false))
        };
        match (excluded(before), excluded(after)) {
            (false, true) => queue::drop_work(tx, rowid, &id)?,
            (true, false) => {
                if let Some(embed) = embed
                    && let Some(mut stored) = records::find(tx, now, "WHERE m.id=?1", [rowid])?
                    && stored.memory.state == "live"
                {
                    queue::enqueue(
                        tx,
                        rowid,
                        &mut stored.memory,
                        summary_defaulted,
                        &embed.settings,
                    )?;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

pub(crate) async fn apply(
    server: &Server,
    request: PackageApplyRequest,
    _context: crate::protocol::RequestContext,
) -> Result<PackageChangeResult> {
    unrestricted(server)?;
    let preview_options = request.preview;
    preview_options.validate()?;
    let dry_run = preview_options.dry_run;
    let privacy = server.default_privacy;
    let definition = request.definition.normalized();
    #[cfg(feature = "lua")]
    let mut definition = definition;
    if definition.name == CORE {
        return Err(vocab::core_is_built_in());
    }
    if !request.lua.is_empty() {
        if !server.lua_enabled {
            return Err(Error::lua_unavailable());
        }
        #[cfg(feature = "lua")]
        for program in crate::lua::load_definitions(request.lua, _context, true).await? {
            let name = program.name;
            if definition.views.contains_key(&name) || definition.operations.contains_key(&name) {
                return Err(Error::usage(format!("duplicate saved definition `{name}`")));
            }
            let definitions = if program.operation {
                &mut definition.operations
            } else {
                &mut definition.views
            };
            definitions.insert(name, super::encode(&program.program)?);
        }
    }
    let now = model::timestamp(model::now());
    let embed = server.embed.clone();
    let result = server
        .store
        .transaction(!dry_run, move |tx, outbox| {
            let catalog = Catalog::load(tx)?;
            let name = definition.name.clone();
            let existing = catalog.get(&name).cloned();
            catalog.validate_install(&definition)?;
            if let Some(stored) = &existing
                && stored.definition == definition
            {
                return Ok(PackageChangeResult { package: name, version: stored.version, changed: false, preview: dry_run.then(RetentionPreview::default) });
            }
            let version = if let Some(stored) = &existing {
                let kept = definition.entities.iter().map(|t| t.name.as_str()).collect::<BTreeSet<_>>();
                let removed = stored
                    .definition
                    .entities
                    .iter()
                    .map(|t| t.name.as_str())
                    .filter(|name| !kept.contains(name))
                    .collect::<BTreeSet<_>>();
                if let Some((ty, relation, owner)) = catalog.ends_using(&name, &removed) {
                    return Err(Error::usage(format!(
                        "type `{ty}` cannot be removed: relation `{relation}` of package `{owner}` names it as an end"
                    )));
                }
                let read = diagnostic_scopes(tx, privacy, &preview_options.scopes, None)?;
                narrowing(tx, &catalog, &catalog.with(definition.clone()), &read)?;
                narrowing_parts(tx, &stored.definition, &definition, &read)?;
                let added = |table: &str| -> Result<HashMap<String, i64>> {
                    let mut statement = tx.prepare(&format!("SELECT name,added_in FROM {table} WHERE package=?1"))?;
                    Ok(statement
                        .query_map([&name], |r| Ok((r.get(0)?, r.get(1)?)))?
                        .collect::<rusqlite::Result<_>>()?)
                };
                let (types, relations) = (added("package_entities")?, added("package_relations")?);
                tx.execute("DELETE FROM package_entities WHERE package=?1", [&name])?;
                tx.execute("DELETE FROM package_relations WHERE package=?1", [&name])?;
                tx.execute("UPDATE packages SET description=?2 WHERE name=?1", params![name, definition.description])?;
                let version = bump(tx, &name, &now)?;
                for ty in &definition.entities {
                    insert_type(tx, &name, ty, types.get(&ty.name).copied().unwrap_or(version))?;
                }
                for relation in &definition.relations {
                    insert_relation(tx, &name, relation, relations.get(&relation.name).copied().unwrap_or(version))?;
                }
                replace_parts(tx, &name, &definition, version)?;
                version
            } else {
                tx.execute(
                    "INSERT INTO packages (name,description,version,created_at,updated_at) VALUES (?1,?2,1,?3,?3)",
                    params![name, definition.description, now],
                )?;
                for ty in &definition.entities {
                    insert_type(tx, &name, ty, 1)?;
                }
                for relation in &definition.relations {
                    insert_relation(tx, &name, relation, 1)?;
                }
                replace_parts(tx, &name, &definition, 1)?;
                1
            };
            record(tx, outbox, &now, &name, version, "apply", json!(definition))?;
            if definition.types.values().any(|ty| ty.limits.as_ref().is_some_and(|l| l.summary.is_some()))
                || existing.as_ref().is_some_and(|p| p.definition.types.values().any(|ty| ty.limits.as_ref().is_some_and(|l| l.summary.is_some()))) {
                regenerate_summaries(tx, &catalog, &Catalog::load(tx)?, &now)?;
            }
            let after = Catalog::load(tx)?;
            let preview = reconcile_expiry(tx, &catalog, &after, &name, &now, &preview_options, (privacy, None))?;
            preview_options.require_confirmation(&preview)?;
            reconcile_embedding(tx, &catalog, &after, &name, &now, embed.as_deref())?;
            crate::store::entities::reindex(tx)?;
            Ok(PackageChangeResult { package: name, version, changed: true,
                preview: (dry_run || preview.confirmation_required).then_some(preview) })
        })
        .await?;
    if result.changed && !dry_run {
        server.embedding_worker.wake.notify_one();
    }
    Ok(result)
}

fn existing(catalog: &Catalog, package: &str) -> Result<vocab::Stored> {
    if package == CORE {
        return Err(vocab::core_is_built_in());
    }
    catalog
        .get(package)
        .cloned()
        .ok_or_else(|| not_found(package))
}

pub(crate) async fn bind(
    server: &Server,
    request: PackageBindRequest,
    add: bool,
) -> Result<PackageBindResult> {
    unrestricted(server)?;
    if request.package == CORE {
        return Err(vocab::core_is_built_in());
    }
    model::validate_scope_pattern(&request.pattern)?;
    let now = model::timestamp(model::now());
    let PackageBindRequest {
        package,
        pattern,
        preview: options,
    } = request;
    options.validate()?;
    let dry_run = options.dry_run;
    let privacy = server.default_privacy;
    let embed = server.embed.clone();
    let result = server
        .store
        .transaction(!dry_run, move |tx, outbox| {
            let catalog = Catalog::load(tx)?;
            let stored = existing(&catalog, &package)?;
            let bound = stored.bindings.contains(&pattern);
            let result = |changed, preview| PackageBindResult {
                package: package.clone(),
                pattern: pattern.clone(),
                version: stored.version,
                changed,
                preview,
            };
            if bound == add {
                return Ok(result(false, dry_run.then(RetentionPreview::default)));
            }
            if add {
                tx.execute(
                    "INSERT INTO package_bindings (package,pattern,created_at) VALUES (?1,?2,?3)",
                    params![package, pattern, now],
                )?;
                if stored
                    .definition
                    .types
                    .values()
                    .any(|ty| ty.limits.as_ref().is_some_and(|l| l.summary.is_some()))
                {
                    regenerate_summaries(tx, &catalog, &Catalog::load(tx)?, &now)?;
                }
            } else {
                let mut after = catalog.clone();
                if let Some(entry) = after
                    .vocabularies
                    .iter_mut()
                    .find(|v| v.definition.name == package)
                {
                    entry.bindings.retain(|p| *p != pattern);
                }
                let exact = (!pattern.ends_with('*')).then_some(pattern.as_str());
                let read = diagnostic_scopes(tx, privacy, &options.scopes, exact)?;
                narrowing(tx, &catalog, &after, &read)?;
                let mut typed_scopes = tx.prepare_cached(
                    "SELECT DISTINCT s.name FROM memories m JOIN scopes s ON s.id=m.scope_id WHERE m.type=?1",
                )?;
                for (name, ty) in &stored.definition.types {
                    // Do not strand retention state or change unbind behavior for ordinary types.
                    if ty.expire.is_none() && ty.forget.is_none() {
                        continue;
                    }
                    for scope in typed_scopes.query_map([name], |row| row.get::<_, String>(0))? {
                        let scope = scope?;
                        if catalog.memory_type(&scope, name).is_some()
                            && after.memory_type(&scope, name).is_none()
                        {
                            return Err(Error::new(
                                "invalid_state",
                                "the change would leave stored records without their type; keep a matching binding",
                            ));
                        }
                    }
                }
                tx.execute(
                    "DELETE FROM package_bindings WHERE package=?1 AND pattern=?2",
                    params![package, pattern],
                )?;
            }
            let after = Catalog::load(tx)?;
            let preview = reconcile_expiry(
                tx,
                &catalog,
                &after,
                &package,
                &now,
                &options,
                (privacy, Some(&pattern)),
            )?;
            options.require_confirmation(&preview)?;
            reconcile_embedding(tx, &catalog, &after, &package, &now, embed.as_deref())?;
            crate::store::entities::reindex(tx)?;
            let action = if add { "bind" } else { "unbind" };
            record(
                tx,
                outbox,
                &now,
                &package,
                stored.version,
                action,
                json!({"pattern": pattern}),
            )?;
            Ok(result(
                true,
                (dry_run || preview.confirmation_required).then_some(preview),
            ))
        })
        .await?;
    if result.changed && !dry_run {
        server.embedding_worker.wake.notify_one();
    }
    Ok(result)
}
