use serde_json::{Value, json};

use crate::error::Error;

pub fn ok(mut result: Value) -> Value {
    result["ok"] = Value::Bool(true);
    result
}

pub fn error(error: &Error) -> Value {
    json!({"ok":false,"error":error})
}

pub fn text(method: &str, result: &Value) -> String {
    if let Some(text) = result["text"].as_str() {
        return text.to_owned();
    }
    let records = result["results"]
        .as_array()
        .or_else(|| result["memories"].as_array());
    if let Some(records) = records {
        return records
            .iter()
            .filter_map(|record| {
                let memory = record.get("memory").unwrap_or(record);
                Some(format!(
                    "{}\t{}",
                    memory["id"].as_str()?,
                    memory["summary"].as_str()?
                ))
            })
            .collect::<Vec<_>>()
            .join("\n");
    }
    format!("{method}: {result}")
}
