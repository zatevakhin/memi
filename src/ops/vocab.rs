//! Package operations: the Agent reads `package.show|list|check` (tool `memory_catalog`) and the
//! Admin changes `package.apply|bind|unbind` (tool `memory_package`)
//! (design D7, D9, D10, D14, D16, D19).

use std::collections::{BTreeMap, BTreeSet, HashMap};

use rusqlite::{Connection, Transaction, params};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{Metadata, Operation, Toolset, changes::write_meta, read::read_meta};
use crate::{
    error::{Error, Result},
    model,
    server::{ScopePolicy, Server},
    store::events::Outbox,
    vocab::{self, CORE, CaseRule, Catalog, Definition, RelationDef, Rules, TypeDef},
};

const fn admin_meta(method: &'static str, cli_path: &'static [&'static str]) -> Metadata {
    Metadata {
        toolset: Toolset::Admin,
        ..write_meta(method, cli_path, "memory_package", true)
    }
}

// ─── Reads ───────────────────────────────────────────────────────────────────

#[derive(Debug, Default, Serialize, Deserialize, JsonSchema)]
pub struct PackageShowRequest {
    /// Literal scope whose rules in effect to show; omit for the default scope.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    /// Show this package's definition instead of the rules for a scope.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct PackageRef {
    pub name: String,
    pub version: i64,
    pub bindings: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct TypeView {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern: Option<String>,
    pub case: CaseRule,
    pub description: String,
    pub examples: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct RelationView {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package: Option<String>,
    pub from: Vec<String>,
    pub to: Vec<String>,
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inverse: Option<String>,
    pub roles: Vec<String>,
}

/// Rules in effect for `scope`, or one package's definition when `name` was given.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct PackageShowResult {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub packages: Option<Vec<PackageRef>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bindings: Option<Vec<String>>,
    pub entities: Vec<TypeView>,
    pub relations: Vec<RelationView>,
    /// Memory kinds: name, owning package (scope view) and description.
    pub kinds: Vec<Value>,
    /// Memory types with their kind, behavior and fields.
    pub memory_types: Vec<Value>,
}

impl Operation for PackageShowRequest {
    type Output = PackageShowResult;
    const META: Metadata = read_meta("package.show", &["package", "show"], "memory_catalog");
}

#[derive(Debug, Default, Serialize, Deserialize, JsonSchema)]
pub struct PackageListRequest {}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct PackageSummary {
    pub name: String,
    pub description: String,
    pub version: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    pub bindings: Vec<String>,
    pub entities: usize,
    pub relations: usize,
    pub kinds: usize,
    pub types: usize,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct PackageListResult {
    pub packages: Vec<PackageSummary>,
}

impl Operation for PackageListRequest {
    type Output = PackageListResult;
    const META: Metadata = read_meta("package.list", &["package", "list"], "memory_catalog");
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

impl Operation for PackageCheckRequest {
    type Output = PackageCheckResult;
    const META: Metadata = read_meta("package.check", &["package", "check"], "memory_catalog");
}

pub(crate) async fn show(
    server: &Server,
    request: PackageShowRequest,
) -> Result<PackageShowResult> {
    let scope = match (&request.name, request.scope) {
        (Some(_), Some(_)) => return Err(Error::usage("give either a package name or a scope")),
        (Some(_), None) => None,
        (None, scope) => Some(scope.unwrap_or_else(|| server.default_scope.clone())),
    };
    if let Some(scope) = &scope {
        model::validate_scope(scope)?;
        if model::is_scope_pattern(scope) {
            return Err(Error::usage(
                "package show takes a literal scope, not a pattern",
            ));
        }
        server.policy.check(scope)?;
    }
    let name = request.name;
    let policy = server.policy.clone();
    server
        .store
        .read(move |conn| {
            let catalog = Catalog::load(conn)?.visible(&policy);
            if let Some(name) = name {
                let stored = catalog.get(&name).ok_or_else(|| not_found(&name))?;
                let definition = &stored.definition;
                return Ok(PackageShowResult {
                    scope: None,
                    packages: None,
                    name: Some(definition.name.clone()),
                    description: Some(definition.description.clone()),
                    version: Some(stored.version),
                    updated_at: stored.updated_at.clone(),
                    bindings: Some(stored.bindings.clone()),
                    entities: definition
                        .entities
                        .iter()
                        .map(|t| type_view(t, None))
                        .collect(),
                    relations: definition
                        .relations
                        .iter()
                        .map(|r| relation_view(r, None))
                        .collect(),
                    kinds: kind_views(definition, None),
                    memory_types: type_views(definition, None),
                });
            }
            let scope = scope.expect("scope chosen when no name is given");
            let in_effect = catalog.in_effect(&scope, None);
            let mut types = Vec::new();
            let mut relations = Vec::new();
            let mut kinds = Vec::new();
            let mut memory_types = Vec::new();
            for stored in &in_effect {
                let package = Some(stored.definition.name.clone());
                kinds.extend(kind_views(&stored.definition, package.clone()));
                memory_types.extend(type_views(&stored.definition, package.clone()));
                types.extend(
                    stored
                        .definition
                        .entities
                        .iter()
                        .map(|t| type_view(t, package.clone())),
                );
                relations.extend(
                    stored
                        .definition
                        .relations
                        .iter()
                        .map(|r| relation_view(r, package.clone())),
                );
            }
            types.sort_by(|a, b| a.name.cmp(&b.name));
            relations.sort_by(|a, b| a.name.cmp(&b.name));
            Ok(PackageShowResult {
                scope: Some(scope),
                packages: Some(
                    in_effect
                        .iter()
                        .map(|stored| PackageRef {
                            name: stored.definition.name.clone(),
                            version: stored.version,
                            bindings: stored.bindings.clone(),
                        })
                        .collect(),
                ),
                name: None,
                description: None,
                version: None,
                updated_at: None,
                bindings: None,
                entities: types,
                relations,
                kinds,
                memory_types,
            })
        })
        .await
}

fn kind_views(definition: &Definition, package: Option<String>) -> Vec<Value> {
    definition
        .kinds
        .iter()
        .map(|(name, kind)| json!({"name": name, "package": package, "description": kind.description}))
        .collect()
}

fn type_views(definition: &Definition, package: Option<String>) -> Vec<Value> {
    definition
        .types
        .iter()
        .map(|(name, ty)| {
            let mut value = json!(ty);
            value["name"] = json!(name);
            value["package"] = json!(package);
            value
        })
        .collect()
}

fn type_view(ty: &TypeDef, package: Option<String>) -> TypeView {
    TypeView {
        name: ty.name.clone(),
        package,
        pattern: ty.pattern.clone(),
        case: ty.case,
        description: ty.description.clone(),
        examples: ty.examples.clone(),
    }
}

fn relation_view(relation: &RelationDef, package: Option<String>) -> RelationView {
    RelationView {
        name: relation.name.clone(),
        package,
        from: relation.from.clone(),
        to: relation.to.clone(),
        description: relation.description.clone(),
        inverse: relation.inverse.clone(),
        roles: relation.roles.clone(),
    }
}

pub(crate) async fn list(server: &Server, _: PackageListRequest) -> Result<PackageListResult> {
    let policy = server.policy.clone();
    server
        .store
        .read(move |conn| {
            let catalog = Catalog::load(conn)?.visible(&policy);
            Ok(PackageListResult {
                packages: catalog
                    .vocabularies
                    .into_iter()
                    .map(|stored| PackageSummary {
                        entities: stored.definition.entities.len(),
                        relations: stored.definition.relations.len(),
                        kinds: stored.definition.kinds.len(),
                        types: stored.definition.types.len(),
                        name: stored.definition.name,
                        description: stored.definition.description,
                        version: stored.version,
                        updated_at: stored.updated_at,
                        bindings: stored.bindings,
                    })
                    .collect(),
            })
        })
        .await
}

pub(crate) async fn check(
    server: &Server,
    request: PackageCheckRequest,
) -> Result<PackageCheckResult> {
    let limit = request.limit.unwrap_or(100) as usize;
    if !(1..=1000).contains(&limit) {
        return Err(Error::usage("limit must be from 1 to 1000"));
    }
    for pattern in &request.scopes {
        model::validate_scope_pattern(pattern)?;
    }
    let policy = server.policy.clone();
    server
        .store
        .read(move |conn| {
            let catalog = Catalog::load(conn)?;
            if let Some(name) = &request.name
                && catalog.get(name).is_none()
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
            let mut items = collect(conn, &catalog, request.name.as_deref(), &selected, &policy)?;
            // Field diagnostics are reported, never used to refuse a definition change: a new
            // required field must not block its own package.
            items.extend(field_items(conn, &catalog, &selected)?);
            // D5 rule 1, as on writes: an untyped string matching one visible entity suggests it.
            let mut matches = HashMap::<String, Option<String>>::new();
            for item in &mut items {
                if item.kind == "entity" && item.rule == "entity_untyped" {
                    let value = item.value.trim();
                    if !matches.contains_key(value) {
                        let mut found =
                            crate::store::entities::untyped_matches(conn, value, &policy)?;
                        let one = (found.len() == 1).then(|| found.remove(0));
                        matches.insert(value.to_owned(), one);
                    }
                    item.suggestion = matches[value].clone();
                }
            }
            Ok(summarize(items, limit))
        })
        .await
}

/// Typed records of selected scopes whose fields break the active definition: rejected or
/// unresolved values, required fields without a value, and types that are no longer active.
fn field_items(
    conn: &Connection,
    catalog: &Catalog,
    selected: &dyn Fn(&str) -> bool,
) -> Result<Vec<CheckItem>> {
    let mut statement = conn.prepare(
        "SELECT m.public_id,s.name,m.type,m.fields_json,m.issues_json FROM memories m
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
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let invalid = || Error::new("store_unavailable", "invalid stored fields");
    let mut items = Vec::new();
    for (id, scope, type_name, fields, issues) in rows {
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
            });
        }
    }
    Ok(items)
}

/// Design D10: a narrowing applies only if no stored item breaks that did not break before.
fn narrowing(tx: &Transaction<'_>, before: &Catalog, after: &Catalog) -> Result<()> {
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
    Err(Error::new(
        "invalid_state",
        format!(
            "the change would break {total} stored item(s); fix them first (see `memi package check`)"
        ),
    )
    .with_details(
        json!({"total": total, "violations": breaking.into_iter().take(100).collect::<Vec<_>>()}),
    ))
}

// ─── Changes ─────────────────────────────────────────────────────────────────

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct PackageApplyRequest {
    /// The package definition; it replaces the stored one (a missing type is a removal).
    pub definition: Definition,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct PackageBindRequest {
    /// Package to bind.
    pub package: String,
    /// Exact scope, `*`, or `prefix*`.
    pub pattern: String,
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
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct PackageBindResult {
    pub package: String,
    pub pattern: String,
    pub version: i64,
    pub changed: bool,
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
    for (name, view) in &definition.views {
        tx.execute(
            "INSERT INTO package_views (package,name,definition_json) VALUES (?1,?2,?3)",
            params![package, name, view.to_string()],
        )?;
    }
    Ok(())
}

/// A change may not orphan a kind or memory type in use, or change the behavior, identity,
/// kind or a field's type of a type that has records. Adding required fields is allowed.
fn narrowing_parts(tx: &Transaction<'_>, before: &Definition, after: &Definition) -> Result<()> {
    let mut broken: Vec<Value> = Vec::new();
    let mut note = |id: String, what: &str, reason: String| {
        broken.push(json!({"id": id, "kind": what, "reason": reason}));
    };
    let ids = |sql: &str, arg: &str| -> Result<Vec<String>> {
        let mut statement = tx.prepare(sql)?;
        Ok(statement
            .query_map([arg], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?)
    };
    for kind in before
        .kinds
        .keys()
        .filter(|k| !after.kinds.contains_key(*k))
    {
        for id in ids(
            "SELECT public_id FROM memories WHERE kind=?1 ORDER BY id",
            kind,
        )? {
            note(id, "kind", format!("kind `{kind}` is still used"));
        }
    }
    for (name, old) in &before.types {
        let list = "SELECT public_id FROM memories WHERE type=?1 ORDER BY id";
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
                Some(next) if next.values.iter().any(|_| false) => None,
                Some(next) => def
                    .values
                    .iter()
                    .any(|v| !next.values.contains(v))
                    .then(|| "an enum value was removed".to_owned()),
            };
            if let Some(reason) = gone {
                for id in ids(
                    &format!(
                        "SELECT public_id FROM memories WHERE type=?1 AND json_extract(fields_json,'$.{field}') IS NOT NULL ORDER BY id"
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
    if broken.is_empty() {
        return Ok(());
    }
    Err(Error::new(
        "invalid_state",
        format!(
            "the change would break {} stored item(s); fix them first (see `memi package check`)",
            broken.len()
        ),
    )
    .with_details(
        json!({"total": broken.len(), "violations": broken.iter().take(100).collect::<Vec<_>>()}),
    ))
}

pub(crate) async fn apply(
    server: &Server,
    request: PackageApplyRequest,
) -> Result<PackageChangeResult> {
    unrestricted(server)?;
    let definition = request.definition.normalized();
    if definition.name == CORE {
        return Err(vocab::core_is_built_in());
    }
    let now = model::timestamp(model::now());
    server
        .store
        .write(move |tx, outbox| {
            let catalog = Catalog::load(tx)?;
            let name = definition.name.clone();
            let existing = catalog.get(&name).cloned();
            if let Some(stored) = &existing
                && stored.definition == definition
            {
                return Ok(PackageChangeResult { package: name, version: stored.version, changed: false });
            }
            catalog.without(&name).validate(&definition)?;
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
                narrowing(tx, &catalog, &catalog.with(definition.clone()))?;
                narrowing_parts(tx, &stored.definition, &definition)?;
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
            crate::store::entities::reindex(tx)?;
            Ok(PackageChangeResult { package: name, version, changed: true })
        })
        .await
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
    let PackageBindRequest { package, pattern } = request;
    server
        .store
        .write(move |tx, outbox| {
            let catalog = Catalog::load(tx)?;
            let stored = existing(&catalog, &package)?;
            let bound = stored.bindings.contains(&pattern);
            let result = |changed| PackageBindResult {
                package: package.clone(),
                pattern: pattern.clone(),
                version: stored.version,
                changed,
            };
            if bound == add {
                return Ok(result(false));
            }
            if add {
                tx.execute(
                    "INSERT INTO package_bindings (package,pattern,created_at) VALUES (?1,?2,?3)",
                    params![package, pattern, now],
                )?;
            } else {
                let mut after = catalog.clone();
                if let Some(entry) = after
                    .vocabularies
                    .iter_mut()
                    .find(|v| v.definition.name == package)
                {
                    entry.bindings.retain(|p| *p != pattern);
                }
                narrowing(tx, &catalog, &after)?;
                tx.execute(
                    "DELETE FROM package_bindings WHERE package=?1 AND pattern=?2",
                    params![package, pattern],
                )?;
            }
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
            Ok(result(true))
        })
        .await
}
