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

const fn admin_meta(method: &'static str, cli_path: &'static [&'static str]) -> Metadata {
    Metadata {
        toolset: Toolset::Admin,
        destructive: true,
        ..write_meta(method, cli_path, "memory_view", false)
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
    pub definition: ViewDef,
}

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
    const META: Metadata = admin_meta("view.save", &["view", "save"]);
}

impl Operation for ViewRemoveRequest {
    type Output = ViewResult;
    const META: Metadata = admin_meta("view.remove", &["view", "remove"]);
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
        "the view changed; read the current revision and retry",
    )
    .with_details(json!({"revision": current}))
}

pub(crate) async fn save(server: &Server, request: ViewSaveRequest) -> Result<ViewResult> {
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
            views::validate(&format!("view `local.{name}`"), &definition, &lookup)?;
            let scope_id: i64 = tx
                .query_row("SELECT id FROM scopes WHERE name=?1", [&scope], |r| r.get(0))
                .optional()?
                .ok_or_else(|| Error::new("not_found", "scope not found"))?;
            let text = serde_json::to_string(&definition)
                .map_err(|_| Error::new("internal_error", "cannot encode view"))?;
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
                    let same = serde_json::from_str::<ViewDef>(&stored)
                        .is_ok_and(|stored| stored == definition);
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
                "view.changed",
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

pub(crate) async fn remove(server: &Server, request: ViewRemoveRequest) -> Result<ViewResult> {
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
            let found: Option<(i64, i64)> = tx
                .query_row(
                    "SELECT v.scope_id,v.revision FROM saved_views v JOIN scopes s ON s.id=v.scope_id
                     WHERE s.name=?1 AND v.name=?2",
                    params![scope, name],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            let (scope_id, revision) = found.ok_or_else(|| {
                Error::new("not_found", format!("view `local.{name}` not found"))
            })?;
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
                "view.changed",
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
