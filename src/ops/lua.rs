use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::{Metadata, Operation, Toolset};

pub(crate) const SOURCE_BYTES: usize = 64 * 1024;

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct EvalRequest {
    pub script: String,
    #[serde(default)]
    pub scopes: Vec<String>,
    #[serde(default, deserialize_with = "parameters")]
    pub parameters: Map<String, Value>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct WriteRequest {
    pub script: String,
    pub scopes: Vec<String>,
    #[serde(default, deserialize_with = "parameters")]
    pub parameters: Map<String, Value>,
    pub mode: Mode,
}

fn parameters<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Map<String, Value>, D::Error> {
    match crate::package_file::JsonValue::<false>::deserialize(d)?.0 {
        Value::Object(map) => Ok(map),
        _ => Err(serde::de::Error::custom("expected a JSON object")),
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Mode {
    Preview,
    Commit,
}

#[derive(Deserialize, Serialize, JsonSchema)]
pub(crate) struct EvalResult {
    pub value: Value,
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
