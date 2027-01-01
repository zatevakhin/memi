//! `query`: exact, paged retrieval by filters, typed conditions or a named view. Nothing here
//! ranks, scores or needs an embedding endpoint.

use rusqlite::{Connection, params_from_iter, types::Value as Sql};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use super::{
    Metadata, Operation, Toolset,
    read::{Conditions, Filters, Order, Warning, placeholders, present, read_meta, scope_warnings},
};
use crate::{
    error::{Error, Result},
    model::{self, Memory},
    protocol::RequestContext,
    retrieval::{InsightSupport, ScopeSelection, SupportReader, add_scopes},
    server::Server,
    store::records::{SELECT_MEMORY, Stored},
    views::{self, Condition, OrderBy, ViewDef, ViewQuery},
    vocab::{Catalog, MemoryType},
};

#[derive(Debug, Default, Serialize, Deserialize, JsonSchema)]
pub struct QueryRequest {
    /// Scopes or patterns (`*`, `prefix*`) to query, as a union; empty uses the default scope.
    #[serde(default)]
    pub scopes: Vec<String>,
    /// Refused: `query` takes `scopes`. Any value, `null` included, marks the field present.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present"
    )]
    #[schemars(skip)]
    pub scope: Option<Value>,
    /// Override the session's default scope when scopes is empty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_scope: Option<String>,
    #[serde(flatten)]
    pub filters: Filters,
    /// True selects unconsolidated non-insights; false selects consolidated entries.
    pub unconsolidated: Option<bool>,
    /// Live by default; also accepts expired, superseded, invalidated, inactive, or forgotten.
    pub state: Option<String>,
    /// Match the exact provenance label.
    pub source: Option<String>,
    /// Match the exact Markdown sync source name.
    pub managed_source: Option<String>,
    /// Literal substring of summary or text, matching ASCII letters case-insensitively.
    pub text_contains: Option<String>,
    /// Match an exact attached locator.
    pub reference: Option<String>,
    /// Page only insights whose evidence needs review or is unsupported.
    #[serde(default)]
    pub needs_review: bool,
    /// Restrict to memories with a live near-duplicate.
    #[serde(default)]
    pub has_near_duplicates: bool,
    /// `newest` (default), `oldest` or `last_used`; typed ordering uses `order_by` instead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<Order>,
    /// Minimum time since last use, expressed as a duration with a unit.
    pub stale: Option<String>,
    /// Page size, from 1 to 100; defaults to 20.
    pub limit: Option<u32>,
    /// Cursor from the previous page of the same query; it is refused if anything differs.
    pub cursor: Option<String>,
    /// Match only records of this memory type; needed for `where` and `order_by`.
    #[serde(default, rename = "type", skip_serializing_if = "Option::is_none")]
    pub type_name: Option<String>,
    /// `untyped` (ordinary records), `complete` or `incomplete` (typed records with open issues).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub validation: Option<String>,
    /// Typed conditions on declared fields, all of which must hold: `{field, op, value}` with
    /// `eq`, `ne`, `in`, `not_in`, `lt`, `lte`, `gt`, `gte` or `exists`. An absent value
    /// satisfies only `exists: false`.
    #[serde(default, rename = "where", skip_serializing_if = "Vec::is_empty")]
    pub conditions: Vec<Condition>,
    /// Order by one declared field; missing values sort last, ties break by ID.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order_by: Option<OrderBy>,
    /// Run a named view (`<package>.<name>` or `local.<name>`) instead of filters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view: Option<String>,
    /// Values of the view's parameters by name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parameters: Option<Map<String, Value>>,
    /// Maximum JSON bytes in a computed view answer, from 1 to 1048576.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_answer_bytes: Option<u32>,
    /// Newest change first instead of `order`. Only the UI's `records` sets it; no request can.
    #[serde(skip)]
    pub(crate) by_change: bool,
    /// A restored web pin may name a local view, but cannot opt into its scope.
    #[serde(skip)]
    #[schemars(skip)]
    pub(crate) pin: bool,
}

/// The view a result came from.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct ViewRef {
    pub name: String,
    #[serde(rename = "version")]
    pub revision: i64,
    /// The view's display columns, if it declares any.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub columns: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct QueryResult {
    pub items: Vec<ListItem>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
    /// The scopes searched, sorted, after defaults, patterns, bindings and the policy.
    pub searched_scopes: Vec<String>,
    pub warnings: Vec<Warning>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view: Option<ViewRef>,
}

/// A matching memory with its neighbour summary.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct ListItem {
    #[serde(flatten)]
    pub memory: Memory,
    pub neighbours: super::graph::Neighbours,
    /// Present and true when this core reference's title needs a review marker.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outdated: Option<bool>,
    #[serde(flatten)]
    pub insight: Option<InsightSupport>,
}

impl Operation for QueryRequest {
    type Output = QueryAnswer;
    const META: Metadata = Metadata {
        toolset: Toolset::Agent,
        ..read_meta("query", &["query"], "memory_query")
    };
}

pub(crate) fn restart() -> Error {
    Error::usage(
        "the cursor belongs to a different query, privacy level, scope set, policy or definition revision; restart paging without a cursor",
    )
}

pub(crate) fn cursor_binding(binding: Value) -> String {
    let digest = Sha256::digest(binding.to_string().as_bytes());
    digest[..8]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub(crate) fn cursor_position<'a>(cursor: &'a str, binding: &str) -> Result<&'a str> {
    let (found, position) = cursor.split_once('.').ok_or_else(restart)?;
    if found != binding {
        return Err(restart());
    }
    Ok(position)
}

fn sql_value(value: &Value) -> Sql {
    match value {
        Value::Bool(flag) => Sql::Integer(i64::from(*flag)),
        Value::Number(number) => number
            .as_i64()
            .map(Sql::Integer)
            .or_else(|| number.as_f64().map(Sql::Real))
            .unwrap_or(Sql::Null),
        Value::String(text) => Sql::Text(text.clone()),
        _ => Sql::Null,
    }
}

/// The SQL expression for a declared field's stored value; the name is a checked slug.
fn field_sql(field: &str) -> Result<String> {
    if field.is_empty()
        || !field
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    {
        return Err(Error::usage(format!("invalid field name `{field}`")));
    }
    Ok(format!("json_extract(m.fields_json,'$.\"{field}\"')"))
}

/// Adds one checked condition; entity values are canonicalized to the stored key.
fn condition(
    conn: &Connection,
    conditions: &mut Conditions,
    ty: &MemoryType,
    index: usize,
    c: &Condition,
) -> Result<()> {
    let path = format!("where[{index}] (field `{}`, op `{}`)", c.field, c.op);
    views::check_condition(&path, ty, c, None)?;
    let def = &ty.fields[&c.field];
    let x = field_sql(&c.field)?;
    let canonical = |value: &Value| -> Result<Sql> {
        let value = crate::typed::check_value(def, value)
            .map_err(|reason| Error::usage(format!("{path}: {reason}")))?;
        if def.field_type == "entity" {
            let text = value.as_str().unwrap_or_default().to_owned();
            let resolved = crate::store::entities::with_resolver(conn, |resolver| {
                resolver.resolve_any(&text)
            })?;
            return match resolved {
                Ok(key) => Ok(Sql::Text(key)),
                Err(violation) => Err(Error::usage(format!(
                    "{path}: `{text}` is not a valid entity ({})",
                    violation.rule
                ))),
            };
        }
        Ok(sql_value(&value))
    };
    match c.op.as_str() {
        "exists" => {
            let sql = if c.value == Value::Bool(true) {
                format!("{x} IS NOT NULL")
            } else {
                format!("{x} IS NULL")
            };
            conditions.add(&sql, []);
        }
        "in" | "not_in" => {
            let mut values = Vec::new();
            for value in c.value.as_array().into_iter().flatten() {
                values.push(canonical(value)?);
            }
            let not = if c.op == "in" { "" } else { "NOT " };
            conditions.add(
                &format!("{x} {not}IN ({})", placeholders(values.len())),
                values,
            );
        }
        op => {
            let operator = match op {
                "eq" => "=",
                "ne" => "<>",
                "lt" => "<",
                "lte" => "<=",
                "gt" => ">",
                _ => ">=",
            };
            let value = canonical(&c.value)?;
            conditions.add(&format!("{x} {operator} ?"), [value]);
        }
    }
    Ok(())
}

/// What the UI's search limits recall to beyond recall's own filters.
#[derive(Debug, Clone, Default)]
pub(crate) struct Narrow {
    pub type_name: Option<String>,
    /// Typed conditions as in `query`; they need a type.
    pub conditions: Vec<Condition>,
    /// Only records without a type.
    pub untyped: bool,
    /// Only records in this state, not also live ones as `include` of recall gives.
    pub state: Option<String>,
}

impl Narrow {
    /// Adds what `query` would add for the same type and conditions.
    pub fn apply(
        &self,
        conn: &Connection,
        policy: &crate::server::ScopePolicy,
        scopes: &[String],
        conditions: &mut Conditions,
    ) -> Result<()> {
        if self.untyped {
            conditions.add("m.type IS NULL", []);
        }
        match self.state.as_deref() {
            None | Some("live") => {}
            // Recall has compared the time already: it leaves live and expired ones.
            Some("expired") => conditions.add(
                crate::store::records::EXPIRED,
                [model::timestamp(model::now()).into()],
            ),
            Some(state) => conditions.add("m.status=?", [state.to_owned().into()]),
        }
        let Some(name) = &self.type_name else {
            if self.conditions.is_empty() {
                return Ok(());
            }
            return Err(Error::usage(
                "`where` compares declared fields: name a `type`",
            ));
        };
        conditions.add("m.type=?", [name.clone().into()]);
        if !self.conditions.is_empty() {
            let catalog = Catalog::load(conn)?.discoverable(policy);
            let (ty, _) = active_type(&catalog, scopes, name)?;
            for (index, wanted) in self.conditions.iter().enumerate() {
                condition(conn, conditions, ty, index, wanted)?;
            }
        }
        Ok(())
    }
}

enum ViewBody {
    Query(Box<ViewQuery>),
    Computed {
        source: String,
        parameters: Map<String, Value>,
    },
}

struct Located {
    body: ViewBody,
    reference: ViewRef,
}

/// The type `name` as the searched scopes define it: one definition, from the packages in
/// effect there (not from every package the caller may discover).
fn active_type<'a>(
    catalog: &'a Catalog,
    scopes: &[String],
    name: &str,
) -> Result<(&'a crate::vocab::MemoryType, i64)> {
    if scopes.is_empty() {
        // Nothing is searched (an empty binding intersection): the result is empty, so only the
        // definition's existence is checked.
        return catalog
            .vocabularies
            .iter()
            .find_map(|v| v.definition.types.get(name).map(|ty| (ty, v.version)))
            .ok_or_else(|| {
                Error::usage(format!("type `{name}` is not defined"))
                    .with_details(json!({"type": name}))
            });
    }
    let mut found: Vec<(&crate::vocab::Stored, &crate::vocab::MemoryType)> = Vec::new();
    for scope in scopes {
        if let Some((stored, ty)) = catalog.memory_type(scope, name)
            && !found
                .iter()
                .any(|(other, _)| other.definition.name == stored.definition.name)
        {
            found.push((stored, ty));
        }
    }
    match found.as_slice() {
        [(stored, ty)] => Ok((ty, stored.version)),
        [] => Err(Error::usage(format!(
            "type `{name}` is not active in the searched scopes"
        ))
        .with_details(json!({"type": name}))),
        several => Err(Error::usage(format!(
            "type `{name}` is defined by several packages in the searched scopes; narrow `scopes`"
        ))
        .with_details(json!({
            "type": name,
            "packages": several
                .iter()
                .map(|(stored, _)| stored.definition.name.clone())
                .collect::<Vec<_>>(),
        }))),
    }
}

fn view_not_found(name: &str) -> Error {
    Error::new(
        "not_found",
        format!(
            "view `{name}` not found in the selected scopes; check --scope, or --privacy if the task needs a higher level"
        ),
    )
    .with_details(json!({"view": name}))
}

fn locate(
    conn: &Connection,
    catalog: &Catalog,
    name: &str,
    (owner, short): (&str, &str),
    parameters: &Map<String, Value>,
    scope: Option<&str>,
) -> Result<Located> {
    let not_found = || view_not_found(name);
    let (definition, revision, package) = if owner == views::LOCAL {
        let scope = scope.ok_or_else(|| {
            Error::usage(format!(
                "local view `{name}` runs against exactly one literal scope: name it with --scope"
            ))
        })?;
        let stored: Option<(String, i64)> = rusqlite::OptionalExtension::optional(
            conn.query_row(
                "SELECT v.definition_json,v.revision FROM saved_views v JOIN scopes s ON s.id=v.scope_id
                WHERE s.name=?1 AND v.name=?2",
                rusqlite::params![scope, short],
                |r| Ok((r.get(0)?, r.get(1)?)),
            ),
        )?;
        let (text, revision) = stored.ok_or_else(not_found)?;
        (text, revision, None)
    } else {
        let stored = catalog.get(owner).ok_or_else(not_found)?;
        let view = stored.definition.views.get(short).ok_or_else(not_found)?;
        (view.to_string(), stored.version, Some(owner.to_owned()))
    };
    let raw = serde_json::from_str::<crate::package_file::JsonValue>(&definition)
        .map_err(|_| Error::new("store_unavailable", "invalid stored view"))?
        .0;
    if views::is_operation(&raw) {
        return Err(not_found());
    }
    if raw.get("lua").is_some() {
        let program = views::validate_program(&format!("view `{name}`"), &raw)?;
        let parameters = views::bind_parameters(&program.parameters, parameters)?;
        return Ok(Located {
            body: ViewBody::Computed {
                source: program.lua,
                parameters,
            },
            reference: ViewRef {
                name: name.into(),
                revision,
                columns: Vec::new(),
            },
        });
    }
    let definition: ViewDef = serde_json::from_value(raw)
        .map_err(|_| Error::new("store_unavailable", "invalid stored view"))?;
    // The active definitions may have changed since the view was saved.
    // A package view reads the types of its own package; a local view those in effect in its scope.
    let lookup = |type_name: &str| match (&package, scope) {
        (Some(owner), _) => catalog
            .vocabularies
            .iter()
            .filter(|v| v.definition.name == *owner)
            .find_map(|v| v.definition.types.get(type_name)),
        (None, Some(scope)) => catalog.memory_type(scope, type_name).map(|(_, ty)| ty),
        (None, None) => None,
    };
    views::validate(&format!("view `{name}`"), &definition, &lookup)?;
    let query = views::bind(&definition, parameters)?;
    Ok(Located {
        body: ViewBody::Query(Box::new(query)),
        reference: ViewRef {
            name: name.to_owned(),
            revision,
            columns: definition.columns.clone(),
        },
    })
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum QueryAnswer {
    Page(QueryResult),
    Computed(ComputedResult),
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct ComputedResult {
    pub value: Value,
    pub view: ViewRef,
    pub searched_scopes: Vec<String>,
    pub warnings: Vec<Warning>,
}

pub(crate) struct Computed {
    #[cfg_attr(not(feature = "lua"), allow(dead_code))]
    pub(crate) source: String,
    #[cfg_attr(not(feature = "lua"), allow(dead_code))]
    pub(crate) parameters: Map<String, Value>,
    #[cfg_attr(not(feature = "lua"), allow(dead_code))]
    pub(crate) max_answer_bytes: Option<u32>,
    pub(crate) result: ComputedResult,
}

pub(crate) fn decode_request(mut raw: Value) -> Result<QueryRequest> {
    // Typed invocation arguments must not pass through the flattened filter decoder.
    let parameters = raw
        .as_object_mut()
        .and_then(|object| object.remove("parameters"));
    let mut request: QueryRequest = super::decode(raw)?;
    request.parameters = match parameters {
        Some(Value::Object(parameters)) => Some(parameters),
        None | Some(Value::Null) => None,
        _ => return Err(Error::usage("view parameters must be an object")),
    };
    Ok(request)
}

/// A page for the web UI. There the chosen scopes also limit what is told of a link, as in the details beside it.
#[cfg(feature = "ui")]
pub(crate) async fn query(server: &Server, request: QueryRequest) -> Result<QueryResult> {
    let scoped = server.scoped(false, None, None);
    let selection = ScopeSelection::new(
        &scoped,
        &request.scopes,
        request.default_scope.as_deref(),
        false,
    )?;
    server
        .store
        .read(move |conn| {
            let tx = conn.unchecked_transaction()?;
            match select_on(&scoped, &tx, request, Target::Page)? {
                Selection::Page(mut page) => {
                    let mut told = page
                        .items
                        .iter_mut()
                        .filter(|item| item.memory.forget_wait_detail.is_some())
                        .peekable();
                    if told.peek().is_some() {
                        let chosen = selection.eligible(&tx)?.names;
                        let visible = scoped.policy.intersect_literals(&chosen);
                        let now = model::timestamp(model::now());
                        for item in told {
                            item.memory.forget_wait_detail = None;
                            super::retention::explain_link_wait(
                                &tx,
                                &mut item.memory,
                                &now,
                                &visible,
                                scoped.default_privacy,
                            )?;
                        }
                    }
                    Ok(page)
                }
                Selection::Computed(_) => {
                    Err(Error::usage("select a declarative view for record results"))
                }
                Selection::Ids(..) => unreachable!("page target must not return IDs"),
            }
        })
        .await
}

pub(crate) async fn answer(
    server: &Server,
    request: QueryRequest,
    context: Option<RequestContext>,
) -> Result<QueryAnswer> {
    #[cfg(feature = "lua")]
    let (_cancel, control) = crate::lua::control(context);
    #[cfg(not(feature = "lua"))]
    let _ = context;
    let scoped = server.scoped(false, None, None);
    server
        .store
        .read(move |conn| {
            let tx = conn.unchecked_transaction()?;
            match select_on(&scoped, &tx, request, Target::Page)? {
                Selection::Page(result) => Ok(QueryAnswer::Page(result)),
                Selection::Computed(mut plan) => {
                    #[cfg(feature = "lua")]
                    if !plan.result.searched_scopes.is_empty() {
                        plan.result.value =
                            crate::lua::read_view_on(&scoped, &tx, &control, &plan)?;
                    }
                    #[cfg(not(feature = "lua"))]
                    let _ = &mut plan;
                    Ok(QueryAnswer::Computed(plan.result))
                }
                Selection::Ids(..) => unreachable!("page target must not return IDs"),
            }
        })
        .await
}

enum Target<'a> {
    Page,
    #[cfg_attr(not(feature = "lua"), allow(dead_code))]
    Ids(&'a mut dyn FnMut() -> Result<()>),
}

enum Selection {
    Page(QueryResult),
    Computed(Computed),
    Ids(
        #[cfg_attr(not(feature = "lua"), allow(dead_code))] Vec<String>,
        #[cfg_attr(not(feature = "lua"), allow(dead_code))] Vec<String>,
    ),
}

#[cfg(feature = "lua")]
pub(crate) fn ids_on(
    server: &Server,
    conn: &Connection,
    request: QueryRequest,
    charge: &mut dyn FnMut() -> Result<()>,
) -> Result<Vec<String>> {
    match select_on(server, conn, request, Target::Ids(charge))? {
        Selection::Ids(ids, _) => Ok(ids),
        Selection::Page(_) => unreachable!("ID target must return IDs"),
        Selection::Computed(_) => unreachable!("query iterators cannot name a view"),
    }
}

#[cfg(feature = "lua")]
pub(crate) enum NestedView {
    Rows(Vec<String>, Vec<String>),
    Computed(Computed),
}

#[cfg(feature = "lua")]
pub(crate) fn view_on(
    server: &Server,
    conn: &Connection,
    request: QueryRequest,
    charge: &mut dyn FnMut() -> Result<()>,
) -> Result<NestedView> {
    match select_on(server, conn, request, Target::Ids(charge))? {
        Selection::Ids(ids, scopes) => Ok(NestedView::Rows(ids, scopes)),
        Selection::Computed(plan) => Ok(NestedView::Computed(plan)),
        Selection::Page(_) => unreachable!("view iterators cannot produce a page"),
    }
}

#[cfg(feature = "lua")]
pub(crate) fn item_on(server: &Server, conn: &Connection, id: &str) -> Result<ListItem> {
    let now = model::timestamp(model::now());
    let policy = &server.policy;
    let mut memory = crate::store::records::by_id(conn, id, &now)?
        .filter(|stored| policy.allows(&stored.memory.scope))
        .ok_or_else(|| Error::new("not_found", "memory not found"))?
        .memory;
    super::typed_write::revalidate(conn, &mut memory)?;
    let insight = SupportReader::new(conn, policy, &now).read(&memory)?;
    let neighbours = super::graph::neighbours(conn, policy, &now, &[id])?
        .remove(id)
        .unwrap_or_default();
    Ok(ListItem {
        outdated: None,
        memory,
        insight,
        neighbours,
    })
}

fn select_on(
    server: &Server,
    conn: &Connection,
    mut request: QueryRequest,
    mut target: Target<'_>,
) -> Result<Selection> {
    if request.scope.is_some() {
        return Err(Error::usage(
            "query takes `scopes`, a list of scopes or patterns, not `scope`",
        )
        .with_details(json!({"field":"scopes"})));
    }
    let limit = request.limit.unwrap_or(20);
    if !matches!(target, Target::Ids(_)) && !(1..=100).contains(&limit) {
        return Err(Error::usage("limit must be from 1 to 100"));
    }
    super::lua::validate_max_answer_bytes(request.max_answer_bytes)?;
    if request.view.is_none() && request.max_answer_bytes.is_some() {
        return Err(Error::usage("max_answer_bytes requires a computed view"));
    }
    if request.view.is_none() && request.parameters.is_some() {
        return Err(Error::usage("`parameters` belong to a `view`"));
    }
    if request.order.is_some() && request.order_by.is_some() {
        return Err(Error::usage(
            "give `order` (newest, oldest, last_used) or `order_by` (a typed field), not both",
        ));
    }
    let selection = ScopeSelection::new(
        server,
        &request.scopes,
        request.default_scope.as_deref(),
        false,
    )?;
    // A view fixes every predicate; scopes and paging are the only overrides.
    if request.view.is_some() {
        let probe = |request: &QueryRequest| {
            let mut value = serde_json::to_value(request).unwrap_or_default();
            if let Some(map) = value.as_object_mut() {
                for key in [
                    "scopes",
                    "default_scope",
                    "limit",
                    "cursor",
                    "view",
                    "parameters",
                    "max_answer_bytes",
                ] {
                    map.remove(key);
                }
            }
            value
        };
        if probe(&request) != probe(&QueryRequest::default()) {
            return Err(Error::usage(
                "a view fixes its own filters, order and type; only `scopes`, `limit`, `cursor`, `parameters` and `max_answer_bytes` may accompany `view`",
            ));
        }
    }
    let literal_scope = selection.single_literal();
    if request.pin {
        if request.view.is_none() || (literal_scope.is_none() && request.scopes != ["*"]) {
            return Err(Error::usage(
                "pin requires a view and either one scope or all scopes",
            ));
        }
        if let Some(scope) = literal_scope
            && crate::retrieval::stored_privacy(conn, scope)? > server.default_privacy
        {
            return Err(Error::new("not_found", "pinned view is not available"));
        }
    }
    let instant = model::now();
    let now = model::timestamp(instant);
    let server_recall = server.recall_counts_as_use;
    let policy = server.policy.clone();
    let mut summary = serde_json::to_value(&request).unwrap_or_default();
    if let Some(map) = summary.as_object_mut() {
        map.remove("cursor");
        map.remove("limit");
    }
    let eligible = selection.eligible(conn)?;
    let definition_policy = if eligible.omitted.is_empty() {
        policy.clone()
    } else {
        policy.intersect_literals(&eligible.names)
    };
    let stale = |error| {
        if request.cursor.is_some() {
            restart()
        } else {
            error
        }
    };
    let privacy_warning = eligible.warning();
    let mut searched_scopes = eligible.names;
    let mut warnings = scope_warnings(conn, &selection, &searched_scopes, &now)?;
    if request.view.is_none() {
        warnings.extend(privacy_warning.clone());
    }
    let name = request.view.take();
    let parts = if let Some(name) = &name {
        let parts = views::split(name).map_err(stale)?;
        let (owner, _) = parts;
        if owner != views::LOCAL {
            // Resolve bindings without loading or validating any view definitions.
            let mut statement =
                conn.prepare_cached("SELECT pattern FROM package_bindings WHERE package=?1")?;
            let patterns = statement
                .query_map([owner], |row| row.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let bound = selection.eligible_where(conn, |scope| {
                owner == crate::vocab::CORE
                    || patterns
                        .iter()
                        .any(|pattern| model::scope_matches(pattern, scope))
            })?;
            warnings.extend(bound.warning());
            searched_scopes = bound.names;
        } else {
            warnings.extend(privacy_warning);
        }
        if searched_scopes.is_empty() {
            return Err(stale(view_not_found(name)));
        }
        Some(parts)
    } else {
        None
    };
    let catalog = super::catalog::load_visible(
        conn,
        &definition_policy,
        (!searched_scopes.is_empty() || request.type_name.is_none())
            .then_some(searched_scopes.as_slice()),
    )?;
    let mut shown = None;
    let mut bound = Value::Null;
    if let (Some(name), Some(parts)) = (&name, parts) {
        let parameters = request.parameters.take().unwrap_or_default();
        let located =
            locate(conn, &catalog, name, parts, &parameters, literal_scope).map_err(stale)?;
        let q = match located.body {
            ViewBody::Query(query) => {
                if request.max_answer_bytes.is_some() {
                    return Err(Error::usage("max_answer_bytes requires a computed view"));
                }
                *query
            }
            ViewBody::Computed { source, parameters } => {
                if request.cursor.is_some() || request.limit.is_some() {
                    return Err(Error::usage(
                        "a computed view does not take limit or cursor",
                    ));
                }
                if !server.lua_enabled {
                    return Err(Error::lua_unavailable());
                }
                return Ok(Selection::Computed(Computed {
                    source,
                    parameters,
                    max_answer_bytes: request.max_answer_bytes,
                    result: ComputedResult {
                        value: Value::Null,
                        view: located.reference,
                        searched_scopes,
                        warnings,
                    },
                }));
            }
        };
        bound = json!(q);
        request.type_name = q.type_name;
        request.validation = q.validation;
        request.conditions = q.conditions;
        request.order_by = q.order_by;
        request.filters.kind = q.kind.map(model::Kind::new);
        request.filters.topics = q.topics;
        request.filters.entities = q.entities;
        request.filters.pinned = q.pinned;
        request.unconsolidated = q.unconsolidated;
        request.state = q.state;
        shown = Some(located.reference);
    }
    // The type and its revision, from what this caller may discover.
    let typed = match &request.type_name {
        Some(name) => Some(active_type(&catalog, &searched_scopes, name).map_err(stale)?),
        None => None,
    };
    let type_revision = typed.map(|(_, revision)| revision);
    if typed.is_none() && (!request.conditions.is_empty() || request.order_by.is_some()) {
        return Err(Error::usage(
            "`where` and `order_by` compare declared fields: name a `type`",
        ));
    }
    if let Some((ty, _)) = typed {
        let check = ViewQuery {
            validation: request.validation.clone(),
            order_by: request.order_by.clone(),
            conditions: Vec::new(),
            ..ViewQuery::default()
        };
        views::check_query("query", &check, Some(ty), None)?;
    }
    if let Some(validation) = &request.validation
        && !["untyped", "complete", "incomplete"].contains(&validation.as_str())
    {
        return Err(Error::usage(
            "validation must be untyped, complete or incomplete",
        ));
    }
    if request.type_name.is_some() && request.validation.as_deref() == Some("untyped") {
        return Err(Error::usage(
            "a typed query cannot ask for `untyped` records",
        ));
    }
    let mut binding = json!({
        "request": summary,
        "scopes": searched_scopes,
        "privacy": server.default_privacy,
        "policy": policy.fingerprint(),
        "view": shown.as_ref().map(|v| json!([v.name, v.revision])),
        "bound": bound,
        "type_revision": type_revision,
    });
    if request.by_change {
        binding["by_change"] = true.into();
    }
    let hash = cursor_binding(binding);
    let entity_matches = if request.filters.entities.is_empty() {
        Vec::new()
    } else {
        crate::store::entities::filter_matches(conn, &request.filters.entities)?
    };
    let mut conditions = Conditions::default();
    conditions.filters(std::mem::take(&mut request.filters), &entity_matches)?;
    match request.state.as_deref().unwrap_or("live") {
        "live" => conditions.add(crate::store::records::LIVE, [now.clone().into()]),
        "expired" => conditions.add(crate::store::records::EXPIRED, [now.clone().into()]),
        state @ ("superseded" | "invalidated" | "inactive" | "forgotten") => {
            conditions.add("m.status=?", [state.to_owned().into()])
        }
        _ => return Err(Error::usage("unknown memory state")),
    }
    if let Some(name) = &request.type_name {
        conditions.add("m.type=?", [name.clone().into()]);
    }
    match request.validation.as_deref() {
        Some("untyped") => conditions.add("m.type IS NULL", []),
        Some(_) => conditions.add("m.type IS NOT NULL", []),
        None => {}
    }
    if let Some((ty, _)) = typed {
        for (index, c) in request.conditions.iter().enumerate() {
            condition(conn, &mut conditions, ty, index, c)?;
        }
    }
    if let Some(source) = request.source.take() {
        conditions.add("m.source=?", [source.into()]);
    }
    if let Some(source) = request.managed_source.take() {
        conditions.add("m.managed_source=?", [source.into()]);
    }
    if let Some(text) = request.text_contains.take() {
        // SQLite's built-in lower() folds ASCII only; instr() treats '%' and '_' literally.
        let needle = text.to_ascii_lowercase();
        conditions.add(
                    "(instr(lower(m.summary), ?) > 0 OR instr(lower(COALESCE(m.rendered_text,m.text)), ?) > 0)",
                    [needle.clone().into(), needle.into()],
                );
    }
    if let Some(locator) = request.reference.take() {
        conditions.add(
                    "EXISTS(SELECT 1 FROM scope_references r JOIN memory_attachments a ON a.reference_id=r.id
                     WHERE r.scope_id=m.scope_id AND r.locator=? AND a.memory_id=m.id)",
                    [locator.into()],
                );
    }
    if request.needs_review {
        conditions.add("(m.kind='insight' OR m.type IS NOT NULL)", []);
    }
    let (visible, filtered) = selection.neighbours(conn)?;
    if request.has_near_duplicates {
        let mut allowed = ScopeSelection::broad(server).resolve(conn)?;
        allowed.retain(|name| visible.allows(name));
        let scope_json = serde_json::json!(allowed).to_string();
        conditions.add(
            concat!(
                "EXISTS(SELECT 1 FROM near_duplicates d JOIN memories other
                  ON other.public_id=CASE WHEN d.a_id=m.public_id THEN d.b_id ELSE d.a_id END
                  JOIN scopes os ON os.id=other.scope_id
                  WHERE (d.a_id=m.public_id OR d.b_id=m.public_id) AND ",
                crate::store::records::live_at_sql!("other", "?"),
                " AND os.name IN (SELECT value FROM json_each(?)))"
            ),
            [now.clone().into(), scope_json.into()],
        );
    }
    if let Some(unconsolidated) = request.unconsolidated {
        conditions.add(
            if unconsolidated {
                "m.consolidated_at IS NULL AND m.kind<>'insight'"
            } else {
                "m.consolidated_at IS NOT NULL"
            },
            [],
        );
    }
    let appearances = if server_recall {
        ",coalesce(m.last_recalled_at,'')"
    } else {
        ""
    };
    let last_use = format!(
        "max(m.created_at,m.updated_at,coalesce(m.last_accessed_at,''),coalesce(m.last_used_at,''){appearances})"
    );
    if let Some(stale) = &request.stale {
        let duration = chrono::Duration::from_std(crate::config::parse_duration(stale)?)
            .map_err(|_| Error::usage("stale duration is out of range"))?;
        let cutoff = instant
            .checked_sub_signed(duration)
            .ok_or_else(|| Error::usage("stale duration is out of range"))?;
        conditions.add(
            &format!("{last_use} < ?"),
            [model::timestamp(cutoff).into()],
        );
    }
    // Ordering: a typed field, or one of the creation/usage orders.
    let typed_order = match &request.order_by {
        Some(order) => Some((
            order.field.clone(),
            field_sql(&order.field)?,
            order.direction == "desc",
        )),
        None => None,
    };
    let order = request.order.unwrap_or_default();
    let (direction, operator, order_expr) = match order {
        _ if request.by_change => ("DESC", "<", "m.updated_at"),
        Order::Newest => ("DESC", "<", "m.created_at"),
        Order::Oldest => ("ASC", ">", "m.created_at"),
        Order::LastUsed => ("DESC", "<", last_use.as_str()),
    };
    if let Some(cursor) = &request.cursor {
        let position = cursor_position(cursor, &hash)?;
        let position: Vec<Value> = serde_json::from_str(position).map_err(|_| restart())?;
        match (&typed_order, position.as_slice()) {
            (Some((_, x, descending)), [Value::Number(null), value, Value::String(id)]) => {
                let id: Sql = id.clone().into();
                if null.as_i64() == Some(1) {
                    conditions.add(&format!("({x} IS NULL AND m.public_id>?)"), [id]);
                } else {
                    let cmp = if *descending { "<" } else { ">" };
                    let value = sql_value(value);
                    conditions.add(
                        &format!("({x} {cmp} ? OR ({x}=? AND m.public_id>?) OR {x} IS NULL)"),
                        [value.clone(), value, id],
                    );
                }
            }
            (None, [Value::String(time), Value::String(id)]) => {
                // SQLite compares the stored timestamp text, which import preserves verbatim.
                if chrono::DateTime::parse_from_rfc3339(time).is_err()
                    || uuid::Uuid::parse_str(id).is_err()
                {
                    return Err(restart());
                }
                conditions.add(
                    &format!("({order_expr},m.public_id) {operator} (?,?)"),
                    [time.clone().into(), id.clone().into()],
                );
            }
            _ => return Err(restart()),
        }
    }
    add_scopes(&mut conditions, &searched_scopes);
    let order_sql = match &typed_order {
        Some((_, x, descending)) => format!(
            "({x} IS NULL),{x} {},m.public_id ASC",
            if *descending { "DESC" } else { "ASC" }
        ),
        None => format!("{order_expr} {direction},m.public_id {direction}"),
    };
    let post_filter = request.needs_review
        || matches!(
            request.validation.as_deref(),
            Some("complete" | "incomplete")
        );
    // An iterator freezes only the ordered IDs. Validation and review filters
    // need the ordinary row checks before an ID can enter the selection.
    if !post_filter && let Target::Ids(charge) = &mut target {
        let mut sql = format!(
            "SELECT m.public_id FROM memories m JOIN scopes s ON s.id=m.scope_id WHERE {} ORDER BY {order_sql}",
            conditions.where_sql()
        );
        if let Some(limit) = request.limit {
            sql.push_str(" LIMIT ?");
            conditions.values.push(i64::from(limit).into());
        }
        let mut statement = conn.prepare(&sql)?;
        let mut rows = statement.query(params_from_iter(conditions.values))?;
        let mut ids = Vec::new();
        while let Some(row) = rows.next()? {
            charge()?;
            ids.push(row.get(0)?);
        }
        return Ok(Selection::Ids(ids, searched_scopes));
    }
    let mut sql = format!(
        "{SELECT_MEMORY} WHERE {} ORDER BY {order_sql}",
        conditions.where_sql()
    );
    if !post_filter {
        sql.push_str(" LIMIT ?");
        conditions.values.push(i64::from(limit + 1).into());
    }
    let mut statement = conn.prepare(&sql)?;
    let mut support = SupportReader::new(conn, &visible, &now).reject_unknown_sources(filtered);
    let mut memories = Vec::new();
    let mut ids = Vec::new();
    let mut rows = statement.query(params_from_iter(conditions.values))?;
    while let Some(row) = rows.next()? {
        if request.limit.is_none()
            && let Target::Ids(charge) = &mut target
        {
            charge()?;
        }
        let mut memory = Stored::from_row(row, &now)?.memory;
        super::typed_write::revalidate_with_catalog(&catalog, &mut memory);
        if let Some(wanted) = request.validation.as_deref()
            && memory.validation.status != wanted
        {
            continue;
        }
        let insight = support.read(&memory)?;
        if request.needs_review && !insight.as_ref().is_some_and(|s| s.support.affected()) {
            continue;
        }
        if let Target::Ids(charge) = &mut target {
            if request.limit.is_some() {
                charge()?;
            }
            ids.push(memory.id);
            if request
                .limit
                .is_some_and(|limit| ids.len() == limit as usize)
            {
                break;
            }
            continue;
        }
        memory.forget_wait = super::retention::wait_reason(conn, &memory, &now)?;
        super::retention::explain_link_wait(
            conn,
            &mut memory,
            &now,
            &server.policy,
            server.default_privacy,
        )?;
        memories.push((memory, insight));
        if memories.len() > limit as usize {
            break;
        }
    }
    if matches!(target, Target::Ids(_)) {
        return Ok(Selection::Ids(ids, searched_scopes));
    }
    let next_cursor = if memories.len() > limit as usize {
        memories.pop();
        let (last, _) = memories.last().expect("nonempty result page");
        let position = match &typed_order {
            Some((field, _, _)) => match last.fields.get(field) {
                Some(value) => json!([0, value, last.id]),
                None => json!([1, null, last.id]),
            },
            None => {
                let mut time = last.created_at.as_str();
                if request.by_change {
                    time = &last.updated_at;
                } else if matches!(order, Order::LastUsed) {
                    time = [
                        Some(time),
                        Some(last.updated_at.as_str()),
                        last.usage.last_accessed_at.as_deref(),
                        last.usage.last_used_at.as_deref(),
                        server_recall
                            .then_some(last.usage.last_recalled_at.as_deref())
                            .flatten(),
                    ]
                    .into_iter()
                    .flatten()
                    .max()
                    .expect("created_at");
                }
                json!([time, last.id])
            }
        };
        Some(format!("{hash}.{position}"))
    } else {
        None
    };
    let ids = memories
        .iter()
        .map(|(m, _)| m.id.as_str())
        .collect::<Vec<_>>();
    let mut neighbours = super::graph::neighbours(conn, &visible, &now, &ids)?;
    let has_core_reference = catalog.has_core_reference();
    let items = memories
        .into_iter()
        .map(|(memory, insight)| ListItem {
            outdated: model::reference_needs_review(&memory, has_core_reference).then_some(true),
            neighbours: neighbours.remove(&memory.id).unwrap_or_default(),
            insight,
            memory,
        })
        .collect();
    Ok(Selection::Page(QueryResult {
        items,
        next_cursor,
        searched_scopes,
        warnings,
        view: shown,
    }))
}
