//! Named views: reusable, data-only questions. A view is a description, optional typed
//! parameters, a query and optional display columns. Nothing here executes code, calls
//! another view or interpolates syntax: `{"param":"name"}` stands only where a typed value
//! of a `where` condition goes.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::{
    error::{Error, Result},
    typed::check_value,
    vocab::{FieldDef, MemoryType},
};

/// The owner namespace of views saved in a scope; no package may use it.
pub const LOCAL: &str = "local";

const MAX_DESCRIPTION: usize = 500;
const OPS: [&str; 9] = [
    "eq", "ne", "in", "not_in", "lt", "lte", "gt", "gte", "exists",
];
const STATES: [&str; 6] = [
    "live",
    "expired",
    "superseded",
    "invalidated",
    "inactive",
    "forgotten",
];

/// One condition on a declared field of the queried type.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Condition {
    /// A field declared by the type.
    pub field: String,
    /// `eq`, `ne`, `in`, `not_in`, `lt`, `lte`, `gt`, `gte` or `exists`.
    pub op: String,
    /// A typed value; an array for `in` and `not_in`; a boolean for `exists`.
    pub value: Value,
}

/// Orders by one declared field; ties break by ascending ID and absent values sort last.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OrderBy {
    /// A field declared by the type.
    pub field: String,
    /// `asc` (default) or `desc`.
    #[serde(default = "asc")]
    pub direction: String,
}

fn asc() -> String {
    "asc".into()
}

/// The query of a view: the structured part of a `query` request.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ViewQuery {
    /// The memory type the conditions apply to.
    #[serde(default, rename = "type", skip_serializing_if = "Option::is_none")]
    pub type_name: Option<String>,
    /// `untyped`, `complete` or `incomplete`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub validation: Option<String>,
    /// Conditions that must all hold.
    #[serde(default, rename = "where", skip_serializing_if = "Vec::is_empty")]
    pub conditions: Vec<Condition>,
    /// One declared field and a direction; absent values sort last.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order_by: Option<OrderBy>,
    /// Memory category.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// Topics the memory must carry.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub topics: Vec<String>,
    /// Entity keys the memory must reference.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub entities: Vec<String>,
    /// Only pinned or only unpinned memories.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned: Option<bool>,
    /// Only memories not yet consolidated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unconsolidated: Option<bool>,
    /// Memory state; live by default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
}

/// A named view as stored in a package or a scope.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ViewDef {
    /// What the view answers, at most 500 characters.
    pub description: String,
    /// Required typed parameters by name; each is used in a `where` value.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub parameters: BTreeMap<String, FieldDef>,
    /// The fixed query; `{"param":"name"}` stands for a parameter in a value position.
    pub query: ViewQuery,
    /// Declared field names to show; display metadata only.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub columns: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProgramDef {
    /// What this program does or returns.
    pub description: String,
    /// Required typed arguments by name, if any.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub parameters: BTreeMap<String, FieldDef>,
    /// Inline Luau source, not a path or bytecode.
    pub lua: String,
}

/// The stored discriminator is only needed for mutations. Plain views keep their old shape.
pub(crate) const OPERATION: &str = "operation";

pub(crate) fn is_operation(raw: &Value) -> bool {
    raw.get("category").and_then(Value::as_str) == Some(OPERATION)
}

pub(crate) fn tagged_operation(mut raw: Value) -> Value {
    raw["category"] = json!(OPERATION);
    raw
}

pub(crate) fn untag_operation(mut raw: Value) -> Value {
    if is_operation(&raw) {
        raw.as_object_mut()
            .expect("tagged object")
            .remove("category");
    }
    raw
}

pub(crate) fn validate_program(path: &str, raw: &Value) -> Result<ProgramDef> {
    let body: ProgramDef =
        serde_json::from_value(raw.clone()).map_err(|error| invalid(path, error.to_string()))?;
    validate_header(path, &body.description, &body.parameters)?;
    let path = format!("{path}.lua");
    if body.lua.trim().is_empty() || body.lua.as_bytes().contains(&0) {
        return Err(invalid(&path, "expected nonempty text source"));
    }
    if body.lua.len() > crate::ops::lua::SOURCE_BYTES {
        return Err(invalid(&path, "source exceeds 64 KiB"));
    }
    Ok(body)
}

#[cfg(feature = "lua")]
pub(crate) fn check_syntax(path: &str, source: &str) -> Result<()> {
    crate::lua::check_syntax(source).map_err(|error| {
        let mut result = invalid(&format!("{path}.lua"), error.message);
        if let Some(line) = error
            .details
            .as_ref()
            .and_then(|details| details.get("line"))
        {
            result.details.as_mut().expect("validation details")["line"] = line.clone();
        }
        result
    })
}

fn invalid(path: &str, reason: impl Into<String>) -> Error {
    let reason = reason.into();
    Error::usage(format!("{path}: {reason}")).with_details(json!({"path": path, "reason": reason}))
}

/// A view name: lowercase letter, then lowercase letters, digits, `_` or `-`, at most 64.
pub fn name(name: &str, what: &str) -> Result<()> {
    let mut chars = name.chars();
    let valid = name.len() <= 64
        && chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-');
    if !valid {
        return Err(Error::usage(format!(
            "{what} name `{name}` must be a lowercase letter followed by lowercase letters, digits, `_` or `-`, at most 64 characters"
        )));
    }
    Ok(())
}

/// Splits `owner.name`.
pub fn split(full: &str) -> Result<(&str, &str)> {
    full.split_once('.').ok_or_else(|| {
        Error::usage(format!(
            "view `{full}` must be written `<package>.<name>` or `local.<name>`"
        ))
    })
}

/// The parameter a value position names, if it is a `{"param": name}` object.
fn param_of(value: &Value) -> Option<&str> {
    match value {
        Value::Object(map) if map.len() == 1 => map.get("param").and_then(Value::as_str),
        _ => None,
    }
}

fn operator(path: &str, op: &str) -> Result<()> {
    if OPS.contains(&op) {
        Ok(())
    } else {
        Err(invalid(
            path,
            format!("operator `{op}` must be one of {}", OPS.join(", ")),
        ))
    }
}

/// Checks one condition against the declared fields of `ty`. With `params`, a value position
/// may name a declared parameter of the same field type; `used` collects those names.
pub fn check_condition(
    path: &str,
    ty: &MemoryType,
    condition: &Condition,
    params: Option<(&BTreeMap<String, FieldDef>, &mut Vec<String>)>,
) -> Result<()> {
    operator(path, &condition.op)?;
    let Some(def) = ty.fields.get(&condition.field) else {
        return Err(invalid(
            path,
            format!(
                "field `{}` is not declared by the type; declared fields: {}",
                condition.field,
                ty.fields.keys().cloned().collect::<Vec<_>>().join(", ")
            ),
        ));
    };
    let mut params = params;
    let mut scalar = |value: &Value, path: &str| -> Result<()> {
        if let Some(name) = param_of(value) {
            let Some((declared, used)) = params.as_mut() else {
                return Err(invalid(
                    path,
                    "a parameter can only be used inside a view that declares it",
                ));
            };
            let Some(param) = declared.get(name) else {
                return Err(invalid(path, format!("parameter `{name}` is not declared")));
            };
            if param.field_type != def.field_type {
                return Err(invalid(
                    path,
                    format!(
                        "parameter `{name}` is {} but field `{}` is {}",
                        param.field_type, condition.field, def.field_type
                    ),
                ));
            }
            used.push(name.to_owned());
            return Ok(());
        }
        check_value(def, value)
            .map(|_| ())
            .map_err(|reason| invalid(path, format!("field `{}`: {reason}", condition.field)))
    };
    match condition.op.as_str() {
        "exists" => {
            if !condition.value.is_boolean() {
                return Err(invalid(path, "`exists` takes true or false"));
            }
        }
        "in" | "not_in" => {
            let Value::Array(values) = &condition.value else {
                return Err(invalid(
                    path,
                    format!("`{}` takes an array of values", condition.op),
                ));
            };
            if values.is_empty() {
                return Err(invalid(path, "the array must not be empty"));
            }
            for value in values {
                scalar(value, path)?;
            }
        }
        _ => scalar(&condition.value, path)?,
    }
    Ok(())
}

/// Checks the structure of a query against `ty` (`None` for an untyped query).
pub fn check_query(
    path: &str,
    query: &ViewQuery,
    ty: Option<&MemoryType>,
    mut params: Option<(&BTreeMap<String, FieldDef>, &mut Vec<String>)>,
) -> Result<()> {
    if let Some(validation) = &query.validation
        && !["untyped", "complete", "incomplete"].contains(&validation.as_str())
    {
        return Err(invalid(
            &format!("{path}.validation"),
            "must be untyped, complete or incomplete",
        ));
    }
    if let Some(state) = &query.state
        && !STATES.contains(&state.as_str())
    {
        return Err(invalid(
            &format!("{path}.state"),
            format!("must be one of {}", STATES.join(", ")),
        ));
    }
    let Some(ty) = ty else {
        if !query.conditions.is_empty() || query.order_by.is_some() {
            return Err(invalid(
                path,
                "`where` and `order_by` compare declared fields: name a `type`",
            ));
        }
        return Ok(());
    };
    for (index, condition) in query.conditions.iter().enumerate() {
        let reborrow = params
            .as_mut()
            .map(|(declared, used)| (*declared, &mut **used));
        check_condition(&format!("{path}.where[{index}]"), ty, condition, reborrow)?;
    }
    if let Some(order) = &query.order_by {
        if !ty.fields.contains_key(&order.field) {
            return Err(invalid(
                &format!("{path}.order_by"),
                format!("field `{}` is not declared by the type", order.field),
            ));
        }
        if !["asc", "desc"].contains(&order.direction.as_str()) {
            return Err(invalid(
                &format!("{path}.order_by"),
                "direction must be asc or desc",
            ));
        }
    }
    Ok(())
}

/// Checks a view before it is activated. `lookup` finds a memory type by name.
pub fn validate<'a>(
    path: &str,
    view: &ViewDef,
    lookup: &dyn Fn(&str) -> Option<&'a MemoryType>,
) -> Result<()> {
    validate_header(path, &view.description, &view.parameters)?;
    validate_query(path, view, lookup)
}

fn validate_header(
    path: &str,
    description: &str,
    parameters: &BTreeMap<String, FieldDef>,
) -> Result<()> {
    if description.trim().is_empty() || description.chars().count() > MAX_DESCRIPTION {
        return Err(invalid(
            &format!("{path}.description"),
            format!("needs 1 to {MAX_DESCRIPTION} characters"),
        ));
    }
    for (name, def) in parameters {
        let valid = name.len() <= 32
            && name.chars().next().is_some_and(|c| c.is_ascii_lowercase())
            && name
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
        if !valid {
            return Err(invalid(
                &format!("{path}.parameters.{name}"),
                "a parameter name is a lowercase letter followed by lowercase letters, digits or `_`",
            ));
        }
        crate::vocab::validate_field(&format!("{path}.parameters.{name}"), def)?;
    }
    Ok(())
}

fn validate_query<'a>(
    path: &str,
    view: &ViewDef,
    lookup: &dyn Fn(&str) -> Option<&'a MemoryType>,
) -> Result<()> {
    let ty = match &view.query.type_name {
        Some(name) => Some(lookup(name).ok_or_else(|| {
            invalid(
                &format!("{path}.query.type"),
                format!("type `{name}` is not defined"),
            )
        })?),
        None => None,
    };
    let mut used = Vec::new();
    check_query(
        &format!("{path}.query"),
        &view.query,
        ty,
        Some((&view.parameters, &mut used)),
    )?;
    for name in view.parameters.keys() {
        if !used.contains(name) {
            return Err(invalid(
                &format!("{path}.parameters.{name}"),
                "declared but not used in a `where` value",
            ));
        }
    }
    for column in &view.columns {
        if !ty.is_some_and(|ty| ty.fields.contains_key(column)) {
            return Err(invalid(
                &format!("{path}.columns"),
                format!("`{column}` is not a declared field of the queried type"),
            ));
        }
    }
    Ok(())
}

/// Substitutes the call's parameters into the view's query. Every declared parameter is
/// required, none may be extra, and each value must have its declared type.
pub fn bind(view: &ViewDef, parameters: &Map<String, Value>) -> Result<ViewQuery> {
    let values = bind_parameters(&view.parameters, parameters)?;
    let substitute = |value: &Value| match param_of(value) {
        Some(name) => values[name].clone(),
        None => value.clone(),
    };
    let mut query = view.query.clone();
    for condition in &mut query.conditions {
        condition.value = match &condition.value {
            Value::Array(items) => Value::Array(items.iter().map(substitute).collect()),
            other => substitute(other),
        };
    }
    Ok(query)
}

pub(crate) fn bind_parameters(
    declared: &BTreeMap<String, FieldDef>,
    parameters: &Map<String, Value>,
) -> Result<Map<String, Value>> {
    for name in parameters.keys() {
        if !declared.contains_key(name) {
            return Err(Error::usage(format!(
                "parameter `{name}` is not declared by the definition"
            ))
            .with_details(json!({"parameter": name})));
        }
    }
    let mut values = Map::new();
    for (name, def) in declared {
        let Some(value) = parameters.get(name) else {
            return Err(Error::usage(format!("parameter `{name}` is required"))
                .with_details(json!({"parameter": name})));
        };
        let value = check_value(def, value).map_err(|reason| {
            Error::usage(format!("parameter `{name}`: {reason}"))
                .with_details(json!({"parameter": name}))
        })?;
        values.insert(name.clone(), value);
    }
    Ok(values)
}
