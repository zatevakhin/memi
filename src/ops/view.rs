//! Local views: named, data-only questions saved in one existing literal scope. Reading goes
//! through `catalog`, running through `query`.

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
pub struct ViewSaveRequest {
    /// The existing literal scope that owns the view.
    pub scope: String,
    /// `local.<name>`: lowercase letter, then lowercase letters, digits, `_` or `-`.
    pub name: String,
    /// Required to replace an existing view: its current revision. Omit to create.
    pub expected_version: Option<i64>,
    #[serde(flatten)]
    pub definition: ViewBody,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum ViewBody {
    Query(Box<ViewDef>),
    Lua(views::ProgramDef),
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct OperationSaveRequest {
    /// The existing literal scope that owns the operation.
    pub scope: String,
    /// `local.<name>`: lowercase letter, then lowercase letters, digits, `_` or `-`.
    pub name: String,
    /// The current revision when replacing the operation; omit to create.
    pub expected_version: Option<i64>,
    #[serde(flatten)]
    pub definition: views::ProgramDef,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(transparent)]
pub struct OperationRemoveRequest(pub ViewRemoveRequest);

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct ViewRemoveRequest {
    /// The scope that owns the view.
    pub scope: String,
    /// `local.<name>`.
    pub name: String,
    /// The view's current revision.
    pub expected_version: i64,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct ViewResult {
    pub scope: String,
    pub name: String,
    /// The revision after the change; the removed revision for a removal.
    pub revision: i64,
    /// `saved`, `unchanged` or `removed`.
    pub result: String,
}

impl Operation for ViewSaveRequest {
    type Output = ViewResult;
    const META: Metadata = admin_meta("view.save", &["view", "save"], "memory_view");
}

impl Operation for ViewRemoveRequest {
    type Output = ViewResult;
    const META: Metadata = admin_meta("view.remove", &["view", "remove"], "memory_view");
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

impl Operation for OperationSaveRequest {
    type Output = ViewResult;
    const META: Metadata = admin_meta("operation.save", &["operation", "save"], "memory_operation");
}

impl Operation for OperationRemoveRequest {
    type Output = ViewResult;
    const META: Metadata = admin_meta(
        "operation.remove",
        &["operation", "remove"],
        "memory_operation",
    );
}

pub(crate) async fn save_operation(
    server: &Server,
    request: OperationSaveRequest,
) -> Result<ViewResult> {
    save(
        server,
        ViewSaveRequest {
            scope: request.scope,
            name: request.name,
            expected_version: request.expected_version,
            definition: ViewBody::Lua(request.definition),
        },
        true,
    )
    .await
}

fn conflict(current: i64) -> Error {
    Error::new(
        "conflict",
        "the view changed; read the current revision and retry",
    )
    .with_details(json!({"revision": current}))
}

pub(crate) async fn save(
    server: &Server,
    request: ViewSaveRequest,
    operation: bool,
) -> Result<ViewResult> {
    let category = if operation { views::OPERATION } else { "view" };
    #[cfg(feature = "lua")]
    let check_syntax = server.lua_enabled;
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
                ViewBody::Lua(_program) => {
                    views::validate_program(&path, &raw)?;
                    #[cfg(feature = "lua")]
                    if check_syntax {
                        views::check_syntax(&path, &_program.lua)?;
                    }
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
                (Some((revision, _)), None) => return Err(conflict(revision)),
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
                json!({"name": format!("local.{name}"), "revision": revision, "action": "save"}),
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

pub(crate) async fn remove(
    server: &Server,
    request: ViewRemoveRequest,
    operation: bool,
) -> Result<ViewResult> {
    let category = if operation { views::OPERATION } else { "view" };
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
            let (scope_id, revision, stored_operation) = found.ok_or_else(|| {
                Error::new("not_found", format!("{category} `local.{name}` not found"))
            })?;
            if stored_operation != operation || revision != expected {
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
                json!({"name": format!("local.{name}"), "revision": revision, "action": "remove"}),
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
