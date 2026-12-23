//! What the page needs to title a record nobody gave a summary. The engine's own summary of a
//! typed record is its rendering (`name: … status: …`); the page picks a title from the fields
//! and the authored text instead. Other records keep their summary and carry nothing here.

use std::collections::BTreeMap;

use rusqlite::Row;
use serde::Serialize;
use serde_json::Value;

use crate::{error::Result, model};

/// The columns `Untitled::read` takes, from a `memories m`.
pub(super) const COLUMNS: &str =
    "CASE WHEN m.summary_defaulted AND m.type IS NOT NULL THEN m.fields_json END,
    CASE WHEN m.summary_defaulted AND m.type IS NOT NULL THEN m.text END";

#[derive(Clone, Default, Serialize)]
pub(super) struct Untitled {
    /// The valid field values; long texts are cut like a summary.
    #[serde(skip_serializing_if = "Option::is_none")]
    fields: Option<BTreeMap<String, Value>>,
    /// The start of the authored text.
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<String>,
}

impl Untitled {
    /// Reads `COLUMNS`, the first of which is column `at`.
    pub fn read(row: &Row<'_>, at: usize) -> Result<Self> {
        let Some(fields) = row.get::<_, Option<String>>(at)? else {
            return Ok(Self::default());
        };
        let mut fields: BTreeMap<String, Value> = serde_json::from_str(&fields).unwrap_or_default();
        for value in fields.values_mut() {
            if let Value::String(text) = value {
                *text = model::default_summary(text);
            }
        }
        let text: String = row.get(at + 1)?;
        Ok(Self {
            fields: Some(fields),
            text: (!text.is_empty()).then(|| model::default_summary(&text)),
        })
    }
}
