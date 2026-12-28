//! Saved views and operations in one existing literal scope.

use rusqlite::{OptionalExtension, params};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::{Metadata, Operation, Toolset, changes::write_meta};
use crate::{
    error::{Error, Result},
    model,
    server::Server,
    views::{self, ViewDef},
    vocab::Catalog,
};

const fn admin_meta(
    method: &'static str,
    cli_path: &'static [&'static str],
    tool: &'static str,
) -> Metadata {
    Metadata {
        toolset: Toolset::Admin,
        destructive: true,
        ..write_meta(method, cli_path, tool, false)
    }
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SavedAddRequest {
    pub scope: String,
    pub expected_version: Option<i64>,
    /// A self-describing Lua file as text.
    pub lua: Option<String>,
    /// A declarative JSON view.
    pub view: Option<SavedJsonView>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct SavedJsonView {
    /// Unprefixed definition name.
    pub name: String,
    #[serde(flatten)]
    pub definition: ViewDef,
}

pub(crate) fn decode_json_view(value: serde_json::Value) -> Result<SavedJsonView> {
    if value.get("lua").is_some() || value.get("lua_file").is_some() {
        return Err(Error::usage(
            "JSON views cannot have `lua` or `lua_file`; use a self-describing Lua file",
        ));
    }
    serde_json::from_value(value).map_err(|e| Error::usage(format!("invalid JSON view: {e}")))
}

impl Operation for SavedAddRequest {
    type Output = ViewResult;
    const META: Metadata = admin_meta("saved.add", &["saved", "add"], "memory_saved");
}

pub(crate) async fn add(
    server: &Server,
    request: SavedAddRequest,
    _context: crate::protocol::RequestContext,
) -> Result<ViewResult> {
    let SavedAddRequest {
        scope,
        expected_version,
        lua,
        view,
    } = request;
    model::validate_scope(&scope)?;
    if model::is_scope_pattern(&scope) {
        return Err(Error::usage(
            "a saved definition belongs to one literal scope",
        ));
    }
    server.policy.check(&scope)?;
    let (name, definition, operation) = match (lua, view) {
        (None, Some(view)) => {
            if view.name.contains('.') {
                return Err(Error::usage("a JSON view name takes no prefix"));
            }
            (view.name, ViewBody::Query(Box::new(view.definition)), false)
        }
        (Some(source), None) => {
            if !server.lua_enabled {
                return Err(Error::lua_unavailable());
            }
            #[cfg(feature = "lua")]
            {
                let mut definitions =
                    crate::lua::load_definitions(vec![source], _context, false).await?;
                let parsed = definitions.pop().expect("one definition loaded");
                (parsed.name, ViewBody::Lua(parsed.program), parsed.operation)
            }
            #[cfg(not(feature = "lua"))]
            {
                let _ = source;
                unreachable!("uncompiled Lua cannot be enabled");
            }
        }
        _ => return Err(Error::usage("provide exactly one of `lua` or `view`")),
    };
    save(
        server,
        ViewSaveRequest {
            scope,
            name: format!("local.{name}"),
            expected_version,
            definition,
        },
        operation,
    )
    .await
}

struct ViewSaveRequest {
    scope: String,
    name: String,
    expected_version: Option<i64>,
    definition: ViewBody,
}

#[derive(Serialize)]
#[serde(untagged)]
enum ViewBody {
    Query(Box<ViewDef>),
    #[cfg(feature = "lua")]
    Lua(views::ProgramDef),
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SavedRemoveRequest {
    /// The scope that owns the definition.
    pub scope: String,
    /// `local.<name>`.
    pub name: String,
    /// The current version of the definition.
    pub expected_version: i64,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct ViewResult {
    pub scope: String,
    pub name: String,
    /// The version after the change; the removed version for a removal.
    #[serde(rename = "version")]
    pub revision: i64,
    /// `saved`, `unchanged` or `removed`.
    pub result: String,
}

impl Operation for SavedRemoveRequest {
    type Output = ViewResult;
    const META: Metadata = admin_meta("saved.remove", &["saved", "remove"], "memory_saved");
}

fn short(name: &str) -> Result<&str> {
    let (owner, short) = views::split(name)?;
    if owner != views::LOCAL {
        return Err(Error::usage(
            "a saved view is named `local.<name>`; package views change with `package apply`",
        ));
    }
    views::name(short, "view")?;
    Ok(short)
}

fn conflict(current: i64) -> Error {
    Error::new(
        "conflict",
        format!("the saved definition changed; read the current version and retry (current version: {current})"),
    )
    .with_details(json!({"version": current}))
}

async fn save(server: &Server, request: ViewSaveRequest, operation: bool) -> Result<ViewResult> {
    let category = if operation { views::OPERATION } else { "view" };
    model::validate_scope(&request.scope)?;
    if model::is_scope_pattern(&request.scope) {
        return Err(Error::usage("a view belongs to one literal scope"));
    }
    server.policy.check(&request.scope)?;
    let name = short(&request.name)?.to_owned();
    let ViewSaveRequest {
        scope,
        expected_version,
        definition,
        ..
    } = request;
    let now = model::timestamp(model::now());
    server
        .store
        .write(move |tx, outbox| {
            let catalog = Catalog::load(tx)?;
            let lookup = |type_name: &str| {
                catalog
                    .memory_type(&scope, type_name)
                    .map(|(_, ty)| ty)
            };
            let path = format!("{category} `local.{name}`");
            let raw = super::encode(&definition)?;
            match &definition {
                ViewBody::Query(query) => views::validate(&path, query, &lookup)?,
                #[cfg(feature = "lua")]
                ViewBody::Lua(_program) => {
                    views::validate_program(&path, &raw)?;
                }
            }
            let raw = if operation { views::tagged_operation(raw) } else { raw };
            let scope_id: i64 = tx
                .query_row("SELECT id FROM scopes WHERE name=?1", [&scope], |r| r.get(0))
                .optional()?
                .ok_or_else(|| Error::new("not_found", "scope not found"))?;
            let text = raw.to_string();
            let current: Option<(i64, String)> = tx
                .query_row(
                    "SELECT revision,definition_json FROM saved_views WHERE scope_id=?1 AND name=?2",
                    params![scope_id, name],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            let revision = match (current, expected_version) {
                (None, None) => {
                    tx.execute(
                        "INSERT INTO saved_views(scope_id,name,definition_json,revision,created_at,updated_at)
                         VALUES (?1,?2,?3,1,?4,?4)",
                        params![scope_id, name, text, now],
                    )?;
                    1
                }
                (None, Some(_)) => {
                    return Err(Error::new("conflict", "the view does not exist; omit expected_version to create it"));
                }
                (Some((revision, _)), None) => {
                    return Err(Error::new(
                        "conflict",
                        format!("saved definition `local.{name}` already exists (current version: {revision}); use --expected-version {revision} to replace it"),
                    )
                    .with_details(json!({"version": revision})));
                }
                (Some((revision, _)), Some(expected)) if expected != revision => {
                    return Err(conflict(revision));
                }
                (Some((revision, stored)), Some(_)) => {
                    let stored = serde_json::from_str::<crate::package_file::JsonValue>(&stored)
                        .map_err(|_| Error::new("store_unavailable", "invalid stored definition"))?.0;
                    if views::is_operation(&stored) != operation {
                        return Err(Error::new("conflict", "the name belongs to a different definition category"));
                    }
                    let same = stored == raw;
                    if same {
                        return Ok(ViewResult {
                            scope,
                            name: format!("local.{name}"),
                            revision,
                            result: "unchanged".into(),
                        });
                    }
                    tx.execute(
                        "UPDATE saved_views SET definition_json=?3,revision=?4,updated_at=?5
                         WHERE scope_id=?1 AND name=?2",
                        params![scope_id, name, text, revision + 1, now],
                    )?;
                    revision + 1
                }
            };
            outbox.append(
                tx,
                &now,
                &format!("{category}.changed"),
                Some(scope_id),
                vec![],
                json!({"name": format!("local.{name}"), "version": revision, "action": "save"}),
            )?;
            Ok(ViewResult {
                scope,
                name: format!("local.{name}"),
                revision,
                result: "saved".into(),
            })
        })
        .await
}

pub(crate) async fn remove(server: &Server, request: SavedRemoveRequest) -> Result<ViewResult> {
    model::validate_scope(&request.scope)?;
    if model::is_scope_pattern(&request.scope) {
        return Err(Error::usage("a view belongs to one literal scope"));
    }
    server.policy.check(&request.scope)?;
    let name = short(&request.name)?.to_owned();
    let scope = request.scope;
    let expected = request.expected_version;
    let now = model::timestamp(model::now());
    server
        .store
        .write(move |tx, outbox| {
            let found: Option<(i64, i64, bool)> = tx
                .query_row(
                    "SELECT v.scope_id,v.revision,COALESCE(json_extract(v.definition_json,'$.category')='operation',0)
                     FROM saved_views v JOIN scopes s ON s.id=v.scope_id WHERE s.name=?1 AND v.name=?2",
                    params![scope, name],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()?;
            let (scope_id, revision, operation) = found.ok_or_else(|| {
                Error::new("not_found", format!("saved definition `local.{name}` not found"))
            })?;
            let category = if operation { views::OPERATION } else { "view" };
            if revision != expected {
                return Err(conflict(revision));
            }
            tx.execute(
                "DELETE FROM saved_views WHERE scope_id=?1 AND name=?2",
                params![scope_id, name],
            )?;
            outbox.append(
                tx,
                &now,
                &format!("{category}.changed"),
                Some(scope_id),
                vec![],
                json!({"name": format!("local.{name}"), "version": revision, "action": "remove"}),
            )?;
            Ok(ViewResult {
                scope,
                name: format!("local.{name}"),
                revision,
                result: "removed".into(),
            })
        })
        .await
}
