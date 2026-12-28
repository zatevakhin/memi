use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
pub struct Error {
    pub code: String,
    pub message: String,
    pub retryable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recovery: Option<Value>,
}

impl Error {
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        let retryable = matches!(
            code,
            "daemon_unavailable"
                | "connection_lost"
                | "store_busy"
                | "busy"
                | "server_stopping"
                | "timeout"
        );
        Self {
            code: code.into(),
            message: message.into(),
            retryable,
            details: None,
            recovery: None,
        }
    }

    pub fn usage(message: impl Into<String>) -> Self {
        Self::new("invalid_argument", message)
    }

    pub(crate) fn lua_unavailable() -> Self {
        let message = if cfg!(feature = "lua") {
            "Lua execution is switched off; set `[lua] enabled = true` in the server configuration to enable it"
        } else {
            "this server build has no Lua support"
        };
        Self::new("lua_unavailable", message)
    }

    pub fn config(message: impl Into<String>) -> Self {
        Self::new("invalid_config", message)
    }

    pub fn with_details(mut self, details: Value) -> Self {
        self.details = Some(details);
        self
    }

    pub fn with_recovery(mut self, recovery: Value) -> Self {
        self.recovery = Some(recovery);
        self
    }

    pub fn unknown_outcome(self) -> Self {
        self.with_recovery(json!({"outcome": "unknown"}))
    }

    pub fn exit_code(&self) -> u8 {
        match self.code.as_str() {
            "invalid_argument" | "invalid_config" | "confirmation_required" => 1,
            "busy"
            | "daemon_running"
            | "daemon_unavailable"
            | "mcp_disabled"
            | "lua_unavailable"
            | "protocol_mismatch"
            | "connection_lost"
            | "store_unavailable"
            | "store_busy"
            | "schema_unsupported"
            | "server_stopping"
            | "embedding_unavailable" => 2,
            "timeout" | "interrupted" => 4,
            _ => 3,
        }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for Error {}

impl From<rusqlite::Error> for Error {
    fn from(error: rusqlite::Error) -> Self {
        match error.sqlite_error_code() {
            Some(rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked) => {
                Self::new("store_busy", "SQLite store is locked")
            }
            _ => {
                // SQLite messages can include values from the operation. Don't echo them.
                Self::new("store_unavailable", "SQLite store operation failed")
            }
        }
    }
}
