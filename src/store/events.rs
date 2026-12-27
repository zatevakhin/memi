use rusqlite::Transaction;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::{Error, Result};

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
pub struct Event {
    pub seq: i64,
    pub time: String,
    pub kind: String,
    pub scope: Option<String>,
    pub ids: Vec<String>,
    pub data: Value,
}

#[derive(Default)]
pub struct Outbox(pub(super) Vec<Event>);

impl Outbox {
    #[cfg(feature = "lua")]
    pub(crate) fn last_event(&self) -> Option<&Event> {
        self.0.last()
    }

    pub fn append(
        &mut self,
        tx: &Transaction<'_>,
        time: &str,
        kind: &str,
        scope_id: Option<i64>,
        ids: Vec<String>,
        data: Value,
    ) -> Result<()> {
        if !data.is_object() {
            return Err(Error::new("internal_error", "event data must be an object"));
        }
        let scope = scope_id
            .map(|id| {
                tx.query_row("SELECT name FROM scopes WHERE id=?1", [id], |row| {
                    row.get::<_, String>(0)
                })
            })
            .transpose()?;
        tx.execute(
            "INSERT INTO events(time,kind,scope_id,ids_json,data_json) VALUES (?1,?2,?3,?4,?5)",
            (
                time,
                kind,
                scope_id,
                serde_json::json!(ids).to_string(),
                data.to_string(),
            ),
        )?;
        self.0.push(Event {
            seq: tx.last_insert_rowid(),
            time: time.to_owned(),
            kind: kind.to_owned(),
            scope,
            ids,
            data,
        });
        Ok(())
    }
}
