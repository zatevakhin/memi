//! The scopes a UI read covers, resolved once inside its read transaction.

use std::collections::BTreeMap;

use rusqlite::Connection;
use serde_json::json;

use crate::{
    error::Result,
    retrieval::ScopeSelection,
    server::{ScopePolicy, Server},
};

/// Validates requested scopes or patterns against the policy; none means every allowed scope.
pub(super) fn selection(server: &Server, requested: &[String]) -> Result<ScopeSelection> {
    let every = ["*".to_owned()];
    let requested = if requested.is_empty() {
        &every
    } else {
        requested
    };
    ScopeSelection::new(server, requested, None, false)
}

pub(super) struct Selected {
    /// Names of the selected scopes by row ID.
    pub names: BTreeMap<i64, String>,
    /// The selected row IDs as a JSON array, for `IN (SELECT value FROM json_each(?))`.
    pub ids: String,
    /// The row IDs of every scope the policy allows, in the same form.
    pub allowed: String,
}

impl Selected {
    pub fn resolve(
        conn: &Connection,
        selection: &ScopeSelection,
        policy: &ScopePolicy,
    ) -> Result<Self> {
        Self::from_names(conn, &selection.resolve(conn)?, policy)
    }

    pub fn from_names(conn: &Connection, chosen: &[String], policy: &ScopePolicy) -> Result<Self> {
        let mut names = BTreeMap::new();
        let mut allowed = Vec::new();
        let mut statement = conn.prepare_cached("SELECT id,name FROM scopes")?;
        for row in statement.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))? {
            let (id, name) = row?;
            if !policy.allows(&name) {
                continue;
            }
            allowed.push(id);
            if chosen.binary_search(&name).is_ok() {
                names.insert(id, name);
            }
        }
        Ok(Self {
            ids: json!(names.keys().collect::<Vec<_>>()).to_string(),
            allowed: json!(allowed).to_string(),
            names,
        })
    }
}
