//! Typed memories: field validation, recoverable issues, deterministic rendering and
//! identity keys. Pure functions over package definitions; the write path in `ops` applies
//! them inside the store transaction.

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

use crate::{
    error::{Error, Result},
    model::Issue,
    vocab::{FieldDef, MemoryType},
};

/// Validates one value against a field definition and returns its canonical form.
/// Entity values are only checked to be strings here; the write path resolves them.
pub fn check_value(def: &FieldDef, value: &Value) -> std::result::Result<Value, String> {
    match def.field_type.as_str() {
        "string" => match value {
            Value::String(_) => Ok(value.clone()),
            _ => Err("expected a string".into()),
        },
        "integer" => match value {
            Value::Number(n) if n.is_i64() || n.is_u64() => Ok(value.clone()),
            _ => Err("expected an integer".into()),
        },
        "number" => match value {
            Value::Number(_) => Ok(value.clone()),
            _ => Err("expected a number".into()),
        },
        "boolean" => match value {
            Value::Bool(_) => Ok(value.clone()),
            _ => Err("expected true or false".into()),
        },
        "enum" => match value {
            Value::String(text) if def.values.contains(text) => Ok(value.clone()),
            _ => Err(format!("expected one of {}", def.values.join(", "))),
        },
        "date" => match value {
            Value::String(text)
                if text.len() == 10
                    && chrono::NaiveDate::parse_from_str(text, "%Y-%m-%d").is_ok() =>
            {
                Ok(value.clone())
            }
            _ => Err("expected a calendar date YYYY-MM-DD".into()),
        },
        "datetime" => match value {
            Value::String(text) => crate::model::parse_timestamp(text)
                .map(Value::String)
                .map_err(|_| "expected an RFC 3339 datetime".to_owned()),
            _ => Err("expected an RFC 3339 datetime".into()),
        },
        "entity" => match value {
            Value::String(text) if !text.trim().is_empty() => Ok(value.clone()),
            _ => Err("expected an entity reference such as `person:alex`".into()),
        },
        _ => Err("unknown field type".into()),
    }
}

/// The outcome of merging supplied field values into a record.
#[derive(Debug, Default)]
pub struct Merged {
    pub fields: BTreeMap<String, Value>,
    pub issues: Vec<Issue>,
}

/// Resolves a supplied entity string to its canonical form, or explains why it cannot be used.
pub type EntityResolver<'a> = dyn FnMut(&str) -> Result<std::result::Result<String, String>> + 'a;

fn unknown_field(ty_name: &str, name: &str, ty: &MemoryType) -> Error {
    Error::usage(format!(
        "type `{ty_name}` has no field `{name}`; declared fields: {}. Look the type up with `memi catalog`",
        ty.fields.keys().cloned().collect::<Vec<_>>().join(", ")
    ))
    .with_details(json!({"field": name, "type": ty_name}))
}

/// Merges `input` into `base`: a valid value replaces, `null` (or an empty date) clears, an
/// invalid value becomes an issue and leaves the previous valid value in place. Defaults apply
/// to new records only. Required fields without a value become issues.
pub fn merge(
    ty_name: &str,
    ty: &MemoryType,
    base: &BTreeMap<String, Value>,
    base_issues: &[Issue],
    input: &Map<String, Value>,
    create: bool,
    resolve: &mut EntityResolver<'_>,
) -> Result<Merged> {
    for name in input.keys() {
        if !ty.fields.contains_key(name) {
            return Err(unknown_field(ty_name, name, ty));
        }
    }
    let mut fields = base.clone();
    let mut issues = base_issues
        .iter()
        .filter(|issue| issue.code != "missing_required")
        .cloned()
        .collect::<Vec<_>>();
    for (name, value) in input {
        let def = &ty.fields[name];
        issues.retain(|issue| &issue.field != name);
        let empty_date = matches!(def.field_type.as_str(), "date" | "datetime")
            && value.as_str().is_some_and(|text| text.trim().is_empty());
        if value.is_null() || empty_date {
            fields.remove(name);
            continue;
        }
        let rejected = |code: &str, reason: String| Issue {
            field: name.clone(),
            code: code.into(),
            reason,
            rejected: Some(value.clone()),
        };
        match check_value(def, value) {
            Err(reason) => issues.push(rejected("invalid_value", reason)),
            Ok(valid) if def.field_type == "entity" => {
                let text = valid.as_str().unwrap_or_default();
                match resolve(text)? {
                    Err(reason) => issues.push(rejected("unresolved_entity", reason)),
                    Ok(canonical) => {
                        let ty_of = canonical.split(':').next().unwrap_or_default();
                        if def.accepts.iter().any(|accepted| accepted == ty_of) {
                            fields.insert(name.clone(), Value::String(canonical));
                        } else {
                            issues.push(rejected(
                                "invalid_value",
                                format!("expected an entity of type {}", def.accepts.join(", ")),
                            ));
                        }
                    }
                }
            }
            Ok(valid) => {
                fields.insert(name.clone(), valid);
            }
        }
    }
    if create {
        for (name, def) in &ty.fields {
            if let Some(default) = &def.default
                && !fields.contains_key(name)
                && !input.contains_key(name)
            {
                fields.insert(name.clone(), default.clone());
            }
        }
    }
    let issues = current_issues(ty, &fields, &issues);
    Ok(Merged { fields, issues })
}

/// The issues of a record judged against `ty` as it is now: the stored rejections of declared
/// values, plus a `missing_required` for each required field that has neither a value nor a
/// rejected input. Used on every write and on read, so a field added to a definition later
/// makes older records incomplete without new versions.
pub fn current_issues(
    ty: &MemoryType,
    fields: &BTreeMap<String, Value>,
    stored: &[Issue],
) -> Vec<Issue> {
    let mut issues = stored
        .iter()
        .filter(|issue| issue.code != "missing_required")
        .cloned()
        .collect::<Vec<_>>();
    for (name, def) in &ty.fields {
        if def.required
            && !fields.contains_key(name)
            && !issues.iter().any(|issue| &issue.field == name)
        {
            issues.push(Issue {
                field: name.clone(),
                code: "missing_required".into(),
                reason: "a value is required".into(),
                rejected: None,
            });
        }
    }
    issues.sort_by(|a, b| a.field.cmp(&b.field));
    issues
}

fn display(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// The deterministic rendering: `name: value` lines in name order, then the authored text.
pub fn render(fields: &BTreeMap<String, Value>, text: &str) -> String {
    let mut out = fields
        .iter()
        .map(|(name, value)| format!("{name}: {}", display(value)))
        .collect::<Vec<_>>()
        .join("\n");
    let text = text.trim();
    if !text.is_empty() {
        if !out.is_empty() {
            out.push_str("\n\n");
        }
        out.push_str(text);
    }
    out
}

/// The canonical identity of a `current` record, or `None` while a component is missing or
/// invalid (an incomplete key never matches another record).
pub fn identity_key(ty: &MemoryType, fields: &BTreeMap<String, Value>) -> Option<String> {
    if ty.behavior != "current" {
        return None;
    }
    let parts = ty
        .identity
        .iter()
        .map(|name| fields.get(name).cloned())
        .collect::<Option<Vec<_>>>()?;
    Some(Value::Array(parts).to_string())
}

/// Entity values of the valid entity fields, in field order.
pub fn field_mentions(ty: &MemoryType, fields: &BTreeMap<String, Value>) -> Vec<String> {
    ty.fields
        .iter()
        .filter(|(_, def)| def.field_type == "entity")
        .filter_map(|(name, _)| fields.get(name).and_then(Value::as_str).map(str::to_owned))
        .collect()
}
