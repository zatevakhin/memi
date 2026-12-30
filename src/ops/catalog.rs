//! `catalog`: what an agent may ask and write. It reads packages, types, views and scopes
//! the caller may see, previews a binding with `check`, and never changes anything.

use rusqlite::params;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{
    Metadata, Operation, Toolset,
    read::{ScopeInfo, ScopesRequest, read_meta},
    vocab::{PackageCheckRequest, PackageCheckResult},
};
use crate::{
    error::{Error, Result},
    model,
    server::Server,
    views,
    vocab::{Catalog, Definition, Stored},
};

#[derive(Debug, Default, Serialize, Deserialize, JsonSchema)]
pub struct CatalogRequest {
    /// Case-insensitive text matched against names and descriptions of packages, types,
    /// kinds, entity types, relations and views.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub search: Option<String>,
    /// Show this package's definition.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package: Option<String>,
    /// Show this memory type: fields, accepted values, behavior and its views.
    #[serde(default, rename = "type", skip_serializing_if = "Option::is_none")]
    pub type_name: Option<String>,
    /// Show this view (`<package>.<name>` or `local.<name>`): parameters and query.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view: Option<String>,
    /// Show one operation's parameters and source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation: Option<String>,
    /// A literal scope: show what is in effect there and its local views. With `check`, a scope
    /// pattern to check.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    /// `scopes` lists only scopes, with details when included by privacy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section: Option<String>,
    /// With `section: scopes`: only scopes starting with this prefix.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefix: Option<String>,
    /// List only scopes, including scopes whose non-forgotten memories are all non-live.
    #[serde(default)]
    pub all: bool,
    /// Highest level for scope listing details; allowed names and levels remain visible.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "super::read::present"
    )]
    pub privacy: Option<crate::retrieval::Privacy>,
    /// Preview what a binding would break, without changing anything: list stored entity
    /// strings, relations and typed fields that break the rules in effect. `package` checks as
    /// if it were also bound to the selected scopes.
    #[serde(default)]
    pub check: bool,
    /// With `check`: scopes or patterns to check; omit for every allowed scope.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scopes: Vec<String>,
    /// With `check`: maximum items, 1 to 1000 (default 100).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct PackageEntry {
    pub name: String,
    pub description: String,
    pub version: i64,
    pub bindings: Vec<String>,
    pub entities: usize,
    pub relations: usize,
    pub kinds: usize,
    pub types: usize,
    pub views: usize,
    pub operations: usize,
}

#[derive(Debug, Default, Serialize, Deserialize, JsonSchema)]
pub struct CatalogResult {
    /// The literal scope whose rules are shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub packages: Vec<PackageEntry>,
    /// Memory types with kind, behavior, fields, identity and package.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub types: Vec<Value>,
    /// Package and local views with description, parameters, columns and revision.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub views: Vec<Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub operations: Vec<Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kinds: Vec<Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub entities: Vec<Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub relations: Vec<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scopes: Option<Vec<ScopeInfo>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check: Option<PackageCheckResult>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<super::read::Warning>,
}

impl Operation for CatalogRequest {
    type Output = CatalogResult;
    const META: Metadata = Metadata {
        toolset: Toolset::Agent,
        ..read_meta("catalog", &["catalog"], "memory_catalog")
    };
}

fn definition_entry(
    name: &str,
    (owner, scope): (Option<&str>, Option<&str>),
    revision: i64,
    raw: &Value,
    category: &str,
    detail: bool,
    lua_enabled: bool,
) -> Value {
    let computed = raw.get("lua").is_some();
    let mut entry = json!({
        "name": name,
        "package": owner,
        "scope": scope,
        "version": revision,
        "category": category,
        "implementation": if computed { "lua" } else { "query" },
        "available": !computed || lua_enabled,
        "description": raw["description"],
        "parameters": raw.get("parameters").cloned().unwrap_or_else(|| json!({})),
        "columns": raw.get("columns").cloned().unwrap_or_else(|| json!([])),
    });
    if detail {
        let key = if computed { "lua" } else { "query" };
        entry[key] = raw[key].clone();
    }
    entry
}

fn package_entry(stored: &Stored) -> PackageEntry {
    let definition = &stored.definition;
    PackageEntry {
        name: definition.name.clone(),
        description: definition.description.clone(),
        version: stored.version,
        bindings: stored.bindings.clone(),
        entities: definition.entities.len(),
        relations: definition.relations.len(),
        kinds: definition.kinds.len(),
        types: definition.types.len(),
        views: definition.views.len(),
        operations: definition.operations.len(),
    }
}

fn type_entries(definition: &Definition) -> Vec<Value> {
    definition
        .types
        .iter()
        .map(|(name, ty)| {
            let mut value = json!(ty);
            value["name"] = json!(name);
            value["package"] = json!(definition.name);
            value
        })
        .collect()
}

pub(crate) async fn catalog(server: &Server, request: CatalogRequest) -> Result<CatalogResult> {
    let scoped = server.scoped(false, None, None);
    server
        .store
        .read(move |conn| {
            let tx = conn.unchecked_transaction()?;
            catalog_on(&tx, &scoped, request, false)
        })
        .await
}

// Filter binding metadata before parsing definitions, including for ordinary queries.
pub(super) fn load_visible(
    conn: &rusqlite::Connection,
    policy: &crate::server::ScopePolicy,
    scopes: Option<&[String]>,
) -> Result<Catalog> {
    let mut statement = conn.prepare_cached(
        "SELECT p.name,b.pattern FROM packages p LEFT JOIN package_bindings b ON b.package=p.name",
    )?;
    let packages = statement
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let visible = packages
        .iter()
        .filter(|(_, pattern)| match (scopes, pattern) {
            (Some(scopes), Some(pattern)) => {
                scopes.iter().any(|s| model::scope_matches(pattern, s))
            }
            (Some(_), None) => false,
            (None, Some(pattern)) => policy.may_match(pattern),
            (None, None) => true,
        })
        .map(|(name, _)| name.as_str())
        .collect();
    Ok(Catalog::load_packages(conn, Some(&visible))?.visible(policy))
}

pub(crate) fn catalog_on(
    conn: &rusqlite::Connection,
    server: &Server,
    request: CatalogRequest,
    script: bool,
) -> Result<CatalogResult> {
    if request.check {
        if request.search.is_some()
            || request.type_name.is_some()
            || request.view.is_some()
            || request.operation.is_some()
            || request.section.is_some()
        {
            return Err(Error::usage(
                "`check` previews a binding: it takes only `package`, `scope`, `scopes` and `limit`",
            ));
        }
        use crate::retrieval::ScopeSelection;
        let mut scopes = request.scopes;
        scopes.extend(request.scope);
        let selection = if scopes.is_empty() {
            ScopeSelection::broad(server)
        } else {
            ScopeSelection::new(server, &scopes, None, false)?
        };
        let eligible = selection.eligible(conn)?;
        let visible = server.policy.intersect_literals(&eligible.names);
        let (discoverable, filtered) = selection.neighbours(conn)?;
        let package_visibility = if script {
            Some(&visible)
        } else {
            filtered.then_some(&discoverable)
        };
        let check = super::vocab::check_on(
            conn,
            &visible,
            PackageCheckRequest {
                scopes: Vec::new(),
                name: request.package,
                limit: request.limit,
            },
            package_visibility,
        )?;
        return Ok(CatalogResult {
            check: Some(check),
            warnings: eligible.warning().into_iter().collect(),
            ..CatalogResult::default()
        });
    }
    if !request.scopes.is_empty() || request.limit.is_some() {
        return Err(Error::usage("`scopes` and `limit` belong to `check`"));
    }
    let scopes_only = match request.section.as_deref() {
        None => request.all,
        Some("scopes") => true,
        Some(_) => return Err(Error::usage("section must be `scopes`")),
    };
    if request.prefix.is_some() && !scopes_only {
        return Err(Error::usage("`prefix` belongs to `section: scopes`"));
    }
    let overview = request.scope.is_none()
        && request.search.is_none()
        && request.package.is_none()
        && request.type_name.is_none()
        && request.view.is_none()
        && request.operation.is_none();
    let scope_rows = if scopes_only || overview {
        let scopes = super::read::scopes_on(
            conn,
            &server.policy,
            ScopesRequest {
                prefix: request.prefix,
                all: request.all,
                scope: request.scope.clone(),
                privacy: request.privacy.unwrap_or(server.default_privacy),
            },
        )?;
        Some(scopes.scopes)
    } else {
        None
    };
    if scopes_only {
        return Ok(CatalogResult {
            scopes: scope_rows,
            ..CatalogResult::default()
        });
    }
    if let Some(scope) = &request.scope {
        model::validate_scope(scope)?;
        if model::is_scope_pattern(scope) {
            return Err(Error::usage("catalog takes a literal scope, not a pattern"));
        }
        server.policy.check(scope)?;
    }
    let mut warnings = Vec::new();
    let policy = if let Some(scope) = &request.scope {
        let selection = crate::retrieval::ScopeSelection::literal(server, scope)?;
        selection.neighbours(conn)?.0
    } else {
        let eligible = crate::retrieval::ScopeSelection::broad(server).eligible(conn)?;
        if let Some(warning) = eligible.warning() {
            warnings.push(warning);
            server.policy.intersect_literals(&eligible.names)
        } else {
            server.policy.clone()
        }
    };
    let scope = request.scope.clone();
    let catalog = load_visible(conn, &policy, scope.as_ref().map(std::slice::from_ref))?;
    let search = request.search.as_ref().map(|s| s.to_lowercase());
    let searching = search.is_some();
    let hit = |texts: &[&str]| {
        search
            .as_ref()
            .is_none_or(|needle| texts.iter().any(|t| t.to_lowercase().contains(needle)))
    };
    let not_found = |what: &str, name: &str| {
        Error::new("not_found", format!("{what} `{name}` not found"))
            .with_details(json!({what: name}))
    };
    // Candidates: the packages in effect for the scope, or every visible one.
    let candidates: Vec<&Stored> = match &scope {
        Some(scope) => catalog.in_effect(scope, None),
        None => catalog.vocabularies.iter().collect(),
    };
    let mut result = CatalogResult {
        scope: scope.clone(),
        scopes: scope_rows,
        warnings,
        ..CatalogResult::default()
    };
    if request.operation.is_some() && (request.view.is_some() || request.type_name.is_some()) {
        return Err(Error::usage("select one of operation, view or type"));
    }
    let narrow =
        request.type_name.is_some() || request.view.is_some() || request.operation.is_some();
    let show = |name: &str, raw: &Value, operation: bool| {
        let selected = if operation {
            &request.operation
        } else {
            &request.view
        };
        let other = if operation {
            &request.view
        } else {
            &request.operation
        };
        other.is_none()
            && selected.as_ref().is_none_or(|n| n == name)
            && request
                .type_name
                .as_ref()
                .is_none_or(|ty| raw["query"]["type"].as_str() == Some(ty))
            && (narrow || hit(&[name, raw["description"].as_str().unwrap_or_default()]))
    };
    let detail = request.package.is_some() || (scope.is_some() && !searching);
    if let Some(name) = &request.package
        && !candidates.iter().any(|s| s.definition.name == *name)
    {
        return Err(not_found("package", name));
    }
    for stored in &candidates {
        let definition = &stored.definition;
        if request
            .package
            .as_ref()
            .is_some_and(|n| *n != definition.name)
        {
            continue;
        }
        let mut matched = hit(&[&definition.name, &definition.description]);
        let mut types = Vec::new();
        if request.view.is_none() && request.operation.is_none() {
            for entry in type_entries(definition) {
                let name = entry["name"].as_str().unwrap_or_default();
                if request.type_name.as_ref().is_some_and(|n| n != name) {
                    continue;
                }
                let text = entry["description"].as_str().unwrap_or_default();
                if request.type_name.is_some() || !searching || hit(&[name, text]) {
                    types.push(entry);
                }
            }
        }
        let mut view_entries = Vec::new();
        let mut operation_entries = Vec::new();
        for (category, definitions, entries, explicit) in [
            (
                "view",
                &definition.views,
                &mut view_entries,
                request.view.is_some(),
            ),
            (
                views::OPERATION,
                &definition.operations,
                &mut operation_entries,
                request.operation.is_some(),
            ),
        ] {
            for (name, raw) in definitions {
                let full = format!("{}.{name}", definition.name);
                if show(&full, raw, category == views::OPERATION) {
                    entries.push(definition_entry(
                        &full,
                        (Some(&definition.name), None),
                        stored.version,
                        raw,
                        category,
                        explicit,
                        server.lua_enabled,
                    ));
                }
            }
        }
        let mut others = false;
        if !narrow && (detail || searching) {
            for (name, kind) in definition
                .kinds
                .iter()
                .filter(|(n, k)| hit(&[n, &k.description]))
            {
                others = true;
                result.kinds.push(json!({"name": name, "package": definition.name, "description": kind.description}));
            }
            for ty in definition
                .entities
                .iter()
                .filter(|t| hit(&[&t.name, &t.description]))
            {
                others = true;
                result.entities.push(json!({"name": ty.name, "package": definition.name, "pattern": ty.pattern, "case": ty.case, "description": ty.description, "examples": ty.examples}));
            }
            for relation in definition
                .relations
                .iter()
                .filter(|r| hit(&[&r.name, &r.description]))
            {
                others = true;
                result.relations.push(json!({"name": relation.name, "package": definition.name, "from": relation.from, "to": relation.to, "description": relation.description, "inverse": relation.inverse, "roles": relation.roles}));
            }
        }
        if searching {
            matched |= !types.is_empty()
                || !view_entries.is_empty()
                || !operation_entries.is_empty()
                || others;
        }
        if narrow && types.is_empty() && view_entries.is_empty() && operation_entries.is_empty() {
            continue;
        }
        if matched {
            result.packages.push(package_entry(stored));
        }
        if matched || !searching {
            result.types.extend(types);
            result.views.extend(view_entries);
            result.operations.extend(operation_entries);
        }
    }
    // Local views: those of the scope, or of every scope the policy allows.
    if request.package.is_none() {
        let mut statement = conn.prepare_cached(
                    "SELECT s.name,v.name,v.definition_json,v.revision FROM saved_views v
                     JOIN scopes s ON s.id=v.scope_id WHERE (?1 IS NULL OR s.name=?1) ORDER BY s.name,v.name",
                )?;
        let rows = statement
            .query_map(params![scope], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, i64>(3)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for (scope_name, name, text, revision) in rows {
            if !policy.allows(&scope_name) {
                continue;
            }
            let full = format!("{}.{name}", views::LOCAL);
            let Ok(crate::package_file::JsonValue::<false>(raw)) = serde_json::from_str(&text)
            else {
                continue;
            };
            let operation = views::is_operation(&raw);
            if show(&full, &raw, operation) {
                let (entries, category, detail) = if operation {
                    (
                        &mut result.operations,
                        views::OPERATION,
                        request.operation.is_some(),
                    )
                } else {
                    (&mut result.views, "view", request.view.is_some())
                };
                entries.push(definition_entry(
                    &full,
                    (None, Some(&scope_name)),
                    revision,
                    &raw,
                    category,
                    detail,
                    server.lua_enabled,
                ));
            }
        }
    }
    if let Some(name) = &request.type_name
        && result.types.is_empty()
    {
        return Err(not_found("type", name));
    }
    if let Some(name) = &request.view
        && result.views.is_empty()
    {
        return Err(not_found("view", name));
    }
    if let Some(name) = &request.operation
        && result.operations.is_empty()
    {
        return Err(not_found("operation", name));
    }
    Ok(result)
}
