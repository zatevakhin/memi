use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::{Error, Metadata, Operation, Toolset};

pub(crate) const SOURCE_BYTES: usize = 64 * 1024;
pub(crate) const MAX_ANSWER_BYTES: u32 = 1024 * 1024;

pub(crate) fn source_limit_message() -> String {
    format!("Lua source bytes limit of {SOURCE_BYTES} exceeded; shorten the program")
}

pub(crate) fn validate_max_answer_bytes(limit: Option<u32>) -> super::Result<()> {
    if limit.is_some_and(|limit| !(1..=MAX_ANSWER_BYTES).contains(&limit)) {
        return Err(Error::usage(format!(
            "max_answer_bytes must be from 1 to {MAX_ANSWER_BYTES}"
        )));
    }
    Ok(())
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct EvalRequest {
    /// Lua source text, not a path.
    #[serde(rename = "lua")]
    pub script: String,
    #[serde(default)]
    pub scopes: Vec<String>,
    #[serde(default, deserialize_with = "parameters")]
    pub parameters: Map<String, Value>,
    /// Maximum JSON bytes in the answer, from 1 to 1048576.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_answer_bytes: Option<u32>,
    /// Highest scope privacy level for reads in the program.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub privacy: Option<crate::retrieval::Privacy>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct WriteRequest {
    /// Lua source text, not a path.
    #[serde(rename = "lua")]
    pub script: String,
    pub scopes: Vec<String>,
    #[serde(default, deserialize_with = "parameters")]
    pub parameters: Map<String, Value>,
    /// Maximum JSON bytes in the answer, from 1 to 1048576.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_answer_bytes: Option<u32>,
    /// Highest scope privacy level for reads in the program.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub privacy: Option<crate::retrieval::Privacy>,
    /// Run the transaction and roll it back instead of committing it.
    #[serde(default)]
    pub dry_run: bool,
}

fn parameters<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Map<String, Value>, D::Error> {
    match crate::package_file::JsonValue::<false>::deserialize(d)?.0 {
        Value::Object(map) => Ok(map),
        _ => Err(serde::de::Error::custom("expected a JSON object")),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    Preview,
    Commit,
}

#[derive(Deserialize, Serialize, JsonSchema)]
pub(crate) struct EvalResult {
    pub value: Value,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<super::read::Warning>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
pub(crate) struct WriteResult {
    pub value: Value,
    pub committed: bool,
    pub changes: Vec<Change>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
pub(crate) struct NamedWriteResult {
    pub operation: String,
    #[serde(rename = "version")]
    pub revision: i64,
    #[serde(flatten)]
    pub result: WriteResult,
}

#[derive(Deserialize, Serialize, JsonSchema)]
pub(crate) struct Change {
    pub action: String,
    pub ids: Vec<String>,
    pub fields: Vec<String>,
    pub issues: Vec<crate::model::Issue>,
}

impl Operation for EvalRequest {
    type Output = EvalResult;
    const META: Metadata = Metadata {
        method: "lua.eval",
        cli_path: &["lua", "eval"],
        tool: "memory_lua_eval",
        toolset: Toolset::Admin,
        read_only: true,
        destructive: false,
        idempotent: true,
        streaming: false,
    };
}

impl Operation for WriteRequest {
    type Output = WriteResult;
    const META: Metadata = Metadata {
        method: "lua.write",
        cli_path: &["lua", "eval"],
        tool: "memory_lua_write",
        toolset: Toolset::Admin,
        read_only: false,
        destructive: false,
        idempotent: false,
        streaming: false,
    };
}
