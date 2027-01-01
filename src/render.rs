use serde_json::{Value, json};

use crate::error::Error;

pub fn ok(mut result: Value) -> Value {
    result["ok"] = Value::Bool(true);
    result
}

pub fn error(error: &Error) -> Value {
    json!({"ok":false,"error":error})
}

/// Most bytes of a conflict's details shown in the error text.
const CONFLICT_DETAILS_BYTES: usize = 2048;

/// The one-line error text of an MCP tool error. A `conflict` appends its details (the current
/// `version`, the `expected_version` and the current typed `fields`, as compact JSON), so a client
/// that shows only text can merge and retry. Details over the bound drop `fields`; the full
/// details stay in `structuredContent.error.details`.
pub fn error_text(error: &Error) -> String {
    let mut text = format!("{}: {}", error.code, error.message);
    if error.code != "conflict" {
        return text;
    }
    let Some(Value::Object(mut details)) = error.details.clone() else {
        return text;
    };
    if details
        .get("fields")
        .is_some_and(|f| f.as_object().is_some_and(|f| f.is_empty()))
    {
        details.remove("fields");
    }
    let mut shown = Value::Object(details.clone()).to_string();
    if shown.len() > CONFLICT_DETAILS_BYTES && details.remove("fields").is_some() {
        details.insert("fields_omitted".into(), Value::Bool(true));
        shown = Value::Object(details).to_string();
    }
    if shown.len() <= CONFLICT_DETAILS_BYTES {
        text.push(' ');
        text.push_str(&shown);
    }
    text
}

/// The concise text rendering of a result, shared by `--text`, MCP tool text blocks and prompts.
pub fn text(method: &str, result: &Value) -> String {
    // Change only the outer warning, never strings in a program's returned value.
    if let Some((index, message)) = result["warnings"].as_array().and_then(|warnings| {
        warnings.iter().enumerate().find_map(|(index, warning)| {
            (warning["code"] == "privacy").then_some((index, warning["message"].as_str()?))
        })
    }) {
        let mut rendered = result.clone();
        rendered["warnings"][index]["message"] = message.replace("privacy ", "--privacy ").into();
        return mcp_text(method, &rendered);
    }
    mcp_text(method, result)
}

pub(crate) fn mcp_text(method: &str, result: &Value) -> String {
    if matches!(method, "lua.eval" | "lua.write")
        || (method == "query" && result.get("value").is_some())
        || (method == "write" && result.get("operation").is_some())
    {
        return result.to_string();
    }
    let body = body(method, result);
    let mut lines = Vec::new();
    let body = body.trim_end_matches('\n');
    if !body.is_empty() {
        lines.push(body.to_owned());
    }
    if method == "write" && result["created"] == false && result["result"] == "reused" {
        let id = result["memory"]["id"].as_str().unwrap_or_default();
        let reason = result["reason"].as_str().unwrap_or("idempotency_key");
        let mut outcome = format!("reused: {id} ({reason})");
        if result["content_matches"] == false {
            outcome.push_str("; content_matches:false (requested text was not applied)");
        }
        if let Some(fields) = result["differences"]
            .as_object()
            .filter(|fields| !fields.is_empty())
        {
            let fields = fields.keys().map(|name| one_line(name)).collect::<Vec<_>>();
            outcome.push_str(&format!("; not applied: {}", fields.join(", ")));
        }
        lines.push(outcome);
    }
    if method == "query" {
        if let Some(view) = result["view"]["name"].as_str() {
            lines.push(format!(
                "view: {} (version {})",
                one_line(view),
                result["view"]["version"].as_i64().unwrap_or_default()
            ));
        }
        if let Some(cursor) = result["next_cursor"].as_str() {
            lines.push(format!("continuation: {}", one_line(cursor)));
        }
    }
    lines.extend(degradation(result));
    if method == "context" && result["truncated"] == true {
        lines.push("truncated: eligible lines did not fit the context budget".into());
    }
    if let Some(searched) = result["searched_scopes"].as_array() {
        let names = searched
            .iter()
            .filter_map(Value::as_str)
            .map(one_line)
            .collect::<Vec<_>>();
        lines.push(
            format!("searched: {}", names.join(", "))
                .trim_end()
                .to_owned(),
        );
    }
    if method == "get"
        && result["memories"].as_array().is_some_and(|records| {
            records
                .iter()
                .any(|record| record["embedding"]["reason"] == "type")
        })
    {
        lines.push("Some requested records belong to types that are not embedded.".into());
    }
    for warning in result["warnings"].as_array().into_iter().flatten() {
        let message = one_line(warning["message"].as_str().unwrap_or_default());
        if warning["code"] == "privacy" {
            lines.push(message);
        } else {
            lines.push(format!(
                "warning: {}: {message}",
                one_line(warning["code"].as_str().unwrap_or_default())
            ));
        }
    }
    lines.join("\n")
}

pub(crate) fn degradation(result: &Value) -> impl Iterator<Item = String> + '_ {
    result["degraded"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|diagnostic| {
            let signal = one_line(diagnostic["signal"].as_str().unwrap_or_default());
            let reason = one_line(diagnostic["reason"].as_str().unwrap_or_default());
            let mut line = format!("degraded: {signal}: {reason}");
            if let Some(message) = diagnostic["message"].as_str() {
                line.push_str(&format!("; {}", one_line(message)));
            }
            if let Some(delay) = diagnostic["retry_after_ms"].as_u64() {
                line.push_str(&format!("; another query can try again in {delay} ms"));
            }
            line
        })
}

fn body(method: &str, result: &Value) -> String {
    if method == "write" {
        if let Some(items) = result["items"].as_array() {
            return items
                .iter()
                .filter_map(|item| {
                    let mut row = write_rows(item)?;
                    for warning in item["warnings"].as_array().into_iter().flatten() {
                        if let Some(message) = warning["message"].as_str() {
                            row.push_str(&format!("\n  warning: {}", one_line(message)));
                        }
                    }
                    Some(row)
                })
                .collect::<Vec<_>>()
                .join("\n");
        }
        if let Some(rows) = write_rows(result) {
            return rows;
        }
    }
    if let Some(text) = result["text"].as_str() {
        return text.to_owned();
    }
    if method == "get"
        && let Some(memories) = result["memories"].as_array()
    {
        return get(memories, result["missing"].as_array());
    }
    if method == "graph" {
        return graph(result);
    }
    let records = result["results"]
        .as_array()
        .or_else(|| result["items"].as_array())
        .or_else(|| result["memories"].as_array());
    if let Some(records) = records {
        // Design D6: recall, list and similar rows carry scope and kind.
        let rows = matches!(method, "recall" | "query" | "similar");
        return records
            .iter()
            .filter_map(|record| {
                let memory = record.get("memory").unwrap_or(record);
                let id = memory["id"].as_str()?;
                let mut summary = one_line(memory["summary"].as_str()?);
                if matches!(method, "recall" | "query") && record["outdated"] == true {
                    summary.push_str(" [outdated]");
                }
                if method == "query"
                    && let Some(status @ ("needs_review" | "unsupported")) =
                        record["support"].as_str()
                {
                    summary.push_str(&format!(" [support: {status}]"));
                }
                let mut row = if rows {
                    format!(
                        "{id}\t{}\t{}\t{summary}",
                        one_line(memory["scope"].as_str()?),
                        one_line(memory["kind"].as_str()?)
                    )
                } else {
                    format!("{id}\t{summary}")
                };
                if method == "query" {
                    row.push_str(&query_details(record));
                }
                if method == "recall" {
                    for lead in record["leads"].as_array().into_iter().flatten() {
                        let id = one_line(lead["id"].as_str().unwrap_or_default());
                        let scope = one_line(lead["scope"].as_str().unwrap_or_default());
                        let reason = if let Some(entity) = lead["entity"].as_str() {
                            format!("shared entity {}", one_line(entity))
                        } else {
                            format!(
                                "{} {}",
                                one_line(lead["direction"].as_str().unwrap_or_default()),
                                one_line(lead["relation"].as_str().unwrap_or_default())
                            )
                        };
                        row.push_str(&format!("\n  lead: {id} ({scope}; {reason})"));
                    }
                    if record["leads_truncated"] == true {
                        row.push_str("\n  more leads omitted");
                    }
                }
                Some(row)
            })
            .collect::<Vec<_>>()
            .join("\n");
    }
    format!("{method}: {result}")
}

/// One write outcome: `<id>\t<version>\t<result>\t<summary>`, then its validation issues.
fn write_rows(result: &Value) -> Option<String> {
    let memory = &result["memory"];
    let id = memory["id"].as_str()?;
    let summary = memory["summary"].as_str()?;
    let version = memory["version"].as_i64().unwrap_or_default();
    let outcome = result["result"].as_str().unwrap_or("created");
    let mut row = format!("{id}\t{version}\t{outcome}\t{}", one_line(summary));
    for issue in memory["validation"]["issues"]
        .as_array()
        .into_iter()
        .flatten()
    {
        row.push_str(&format!(
            "\n  issue: {}: {}",
            one_line(issue["field"].as_str().unwrap_or_default()),
            one_line(issue["reason"].as_str().unwrap_or_default())
        ));
    }
    Some(row)
}

/// What a text-only client needs to act on a query row: its version, typed values and issues.
fn query_details(record: &Value) -> String {
    let mut details = format!(
        "\n  version: {}",
        record["version"].as_i64().unwrap_or_default()
    );
    if let Some(fields) = record["fields"].as_object().filter(|f| !f.is_empty()) {
        let values = fields
            .iter()
            .map(|(name, value)| match value {
                Value::String(text) => format!("{name}={}", one_line(text)),
                value => format!("{name}={}", one_line(&value.to_string())),
            })
            .collect::<Vec<_>>();
        details.push_str(&format!("\n  fields: {}", values.join(", ")));
    }
    for issue in record["validation"]["issues"]
        .as_array()
        .into_iter()
        .flatten()
    {
        details.push_str(&format!(
            "\n  issue: {}: {}",
            one_line(issue["field"].as_str().unwrap_or_default()),
            one_line(issue["reason"].as_str().unwrap_or_default())
        ));
    }
    for name in ["expires_at_source", "forget_wait", "forgotten_by"] {
        if let Some(value) = record[name].as_str() {
            details.push_str(&format!("\n  {name}: {}", one_line(value)));
        }
    }
    if let Some(message) = privacy_wait(record) {
        details.push_str(&format!("\n  {message}"));
    }
    details
}

fn privacy_wait(record: &Value) -> Option<&'static str> {
    (record["forget_wait"] == "link" && record["forget_wait_detail"] == "privacy")
        .then_some("Waiting for a lasting link: an existing link is more private than this record.")
}

/// A value for a one-line field: tabs, line breaks and other control characters become spaces,
/// so a summary (by default the start of a multi-line text) cannot split a row or forge a label.
pub(crate) fn one_line(value: &str) -> String {
    value
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

/// One line per node (`node`, ID, then key and name, or scope, kind and summary) and per edge
/// (`edge`, relation, from, to, then role, validity, evidence, similarity and scope when set).
fn graph(result: &Value) -> String {
    let mut lines = Vec::new();
    let text = |value: &Value| value.as_str().map(one_line);
    for node in result["nodes"].as_array().into_iter().flatten() {
        let fields = if node["kind"] == "entity" {
            [&node["key"], &node["name"]]
                .into_iter()
                .filter_map(text)
                .collect::<Vec<_>>()
        } else {
            [
                &node["scope"],
                &node["memory_kind"],
                &node["state"],
                &node["summary"],
            ]
            .into_iter()
            .filter_map(text)
            .collect()
        };
        lines.push(format!(
            "node\t{}\t{}",
            node["id"].as_str().unwrap_or_default(),
            fields.join("\t")
        ));
    }
    for edge in result["edges"].as_array().into_iter().flatten() {
        let mut line = format!(
            "edge\t{}\t{} -> {}",
            edge["relation"].as_str().unwrap_or_default(),
            edge["from"].as_str().unwrap_or_default(),
            edge["to"].as_str().unwrap_or_default()
        );
        for name in ["role", "since", "until", "evidence", "similarity", "scope"] {
            match &edge[name] {
                Value::Null => {}
                Value::String(value) => line.push_str(&format!(" {name}={}", one_line(value))),
                value => line.push_str(&format!(" {name}={value}")),
            }
        }
        lines.push(line);
    }
    if result["truncated"] == true {
        lines.push("truncated: more nodes were reachable".into());
    }
    lines.join("\n")
}

/// Full labelled records, separated by a blank line, then the missing IDs (design D6).
fn get(memories: &[Value], missing: Option<&Vec<Value>>) -> String {
    let mut blocks = memories.iter().map(record).collect::<Vec<_>>();
    let missing = missing
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect::<Vec<_>>();
    if !missing.is_empty() {
        blocks.push(format!("missing: {}", missing.join(", ")));
    }
    blocks.join("\n\n")
}

fn record(memory: &Value) -> String {
    let mut lines = Vec::new();
    let mut line =
        |label: &str, value: String| lines.push(format!("{label}: {}", one_line(&value)));
    let field = |name: &str| match &memory[name] {
        Value::String(text) => text.clone(),
        Value::Null => String::new(),
        value => value.to_string(),
    };
    let list = |name: &str| {
        memory[name]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(", ")
    };
    for name in ["id", "scope", "kind", "state", "importance", "pinned"] {
        line(name, field(name));
    }
    for name in ["expires_at_source", "forget_wait", "forgotten_by"] {
        if let Some(value) = memory[name].as_str() {
            line(name, value.to_owned());
        }
    }
    if let Some(message) = privacy_wait(memory) {
        line("retention", message.into());
    }
    for name in ["topics", "entities"] {
        let values = list(name);
        if !values.is_empty() {
            line(name, values);
        }
    }
    line("summary", field("summary"));
    if memory["metadata"]
        .as_object()
        .is_some_and(|metadata| !metadata.is_empty())
    {
        line("metadata", memory["metadata"].to_string());
    }
    // One line per link or relation: relation, role, direction, the other end (memory ID or
    // entity key), validity and evidence (design D14).
    let qualifiers = |link: &Value| {
        ["role", "since", "until", "evidence"]
            .into_iter()
            .filter_map(|name| link[name].as_str().map(|value| format!(" {name}={value}")))
            .collect::<String>()
    };
    for (direction, arrow, other) in [("outgoing", "->", "to"), ("incoming", "<-", "from")] {
        for link in memory["links"][direction].as_array().into_iter().flatten() {
            line(
                "link",
                format!(
                    "{} {arrow} {}{}",
                    link["relation"].as_str().unwrap_or_default(),
                    link[other].as_str().unwrap_or_default(),
                    qualifiers(link)
                ),
            );
        }
        for relation in memory["relations"][direction]
            .as_array()
            .into_iter()
            .flatten()
        {
            line(
                "relation",
                format!(
                    "{} {arrow} {}{}",
                    relation["relation"].as_str().unwrap_or_default(),
                    relation["entity"]["key"].as_str().unwrap_or_default(),
                    qualifiers(relation)
                ),
            );
        }
    }
    for name in [
        "source",
        "recorded_by",
        "origin",
        "observed_at",
        "change_reason",
        "created_at",
        "updated_at",
        "consolidated_at",
        "expires_at",
        "invalidated_at",
    ] {
        let value = field(name);
        if !value.is_empty() {
            line(name, value);
        }
    }
    if let Some(status) = memory["support"].as_str() {
        line("support", status.to_owned());
        for source in memory["derived_from"].as_array().into_iter().flatten() {
            let id = source["id"].as_str().unwrap_or_default();
            let state = source["state"].as_str().unwrap_or_default();
            let mut value = format!("{id} ({state})");
            if let Some(version) = source["captured_version"].as_i64() {
                value.push_str(&format!(" version {version}"));
            }
            if let Some(reason) = source["reason"].as_str() {
                value.push_str(&format!(" [{reason}]"));
            }
            line("derived_from", value);
        }
    }
    for reference in memory["references"].as_array().into_iter().flatten() {
        let locator = reference["locator"].as_str().unwrap_or_default();
        let label = reference["description"].as_str().map_or_else(
            || locator.to_owned(),
            |description| format!("{locator} ({description})"),
        );
        line("reference", label);
    }
    lines.push(format!("text:\n{}", field("text")));
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn rows_stay_one_line() {
        let memory = json!({"id":"m1","scope":"a","kind":"note","summary":"first\tline\nsecond",
            "state":"live","importance":0.5,"pinned":false,"text":"first\tline\nsecond"});
        let list = super::text("query", &json!({"items":[memory.clone()]}));
        assert_eq!(list, "m1\ta\tnote\tfirst line second\n  version: 0");
        let get = super::text("get", &json!({"memories":[memory],"missing":[]}));
        assert!(get.contains("\nsummary: first line second\n"), "{get}");
        assert!(get.ends_with("text:\nfirst\tline\nsecond"), "{get}");
    }

    #[test]
    fn conflict_text_carries_bounded_details() {
        use crate::error::Error;
        let conflict = |fields: serde_json::Value| {
            super::error_text(
                &Error::new("conflict", "memory version changed")
                    .with_details(json!({"version": 3, "expected_version": 2, "fields": fields})),
            )
        };
        assert_eq!(
            conflict(json!({})),
            r#"conflict: memory version changed {"expected_version":2,"version":3}"#
        );
        // Over the bound, the fields are dropped whole (never cut mid-character) and flagged.
        let big = conflict(json!({"note": "é".repeat(super::CONFLICT_DETAILS_BYTES)}));
        assert_eq!(
            big,
            r#"conflict: memory version changed {"expected_version":2,"fields_omitted":true,"version":3}"#
        );
        // Only a conflict shows its details.
        let other = Error::new("invalid_request", "bad").with_details(json!({"version": 1}));
        assert_eq!(super::error_text(&other), "invalid_request: bad");
    }
}
