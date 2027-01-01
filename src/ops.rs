use schemars::{JsonSchema, Schema, schema_for};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;

pub mod catalog;
pub mod changes;
pub mod doctor;
pub mod embeddings;
pub mod entity;
pub mod feed;
pub mod graph;
pub(crate) mod lua;
use feed::{EventsRequest, FollowRequest};
pub mod query;
pub mod read;
pub mod records;
pub mod relation;
pub mod retention;
pub mod sources;
pub mod transfer;
pub mod typed_write;
pub mod view;
pub mod vocab;
pub mod wait;
use catalog::CatalogRequest;
use changes::{
    DescribeScopeRequest, HistoryRequest, InvalidateRequest, LinkAddRequest, LinkRemoveRequest,
    RestoreRequest,
};
use query::QueryRequest;
use read::{GetRequest, UsedRequest};
use records::{ConsolidateRequest, WriteRequest};
use retention::{ForgetRequest, PurgeRequest};

use crate::{
    error::{Error, Result},
    protocol::RequestContext,
    retrieval::{self, ContextRequest, RecallRequest},
    server::Server,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Toolset {
    Agent,
    Admin,
}

#[derive(Debug, Clone, Copy)]
pub struct Metadata {
    pub method: &'static str,
    pub cli_path: &'static [&'static str],
    pub tool: &'static str,
    pub toolset: Toolset,
    pub read_only: bool,
    pub destructive: bool,
    pub idempotent: bool,
    pub streaming: bool,
}

pub trait Operation: Serialize + DeserializeOwned + JsonSchema {
    type Output: Serialize + DeserializeOwned + JsonSchema;
    const META: Metadata;
}

pub fn schemas<T: Operation>() -> (Schema, Schema) {
    let mut input = schema_for!(T);
    if accepts_read_privacy(T::META.method)
        && let Some(properties) = input
            .ensure_object()
            .entry("properties")
            .or_insert_with(|| serde_json::json!({}))
            .as_object_mut()
    {
        properties.entry("privacy").or_insert_with(|| serde_json::json!({
            "type": "string",
            "enum": ["normal", "private", "confidential"],
            "description": "Highest scope privacy level for this read. Exact scopes are still included."
        }));
    }
    (input, schema_for!(T::Output))
}

pub fn request<T: Operation>(request: T) -> Result<Value> {
    serde_json::to_value(request).map_err(|_| Error::usage("cannot encode operation parameters"))
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct StatsRequest {
    /// Scope or pattern (`*`, `prefix*`) to summarize; omit for all allowed scopes.
    pub scope: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct StatsResult {
    #[serde(flatten)]
    pub counts: read::Counts,
    pub scopes: std::collections::BTreeMap<String, read::Counts>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<read::Warning>,
}

impl Operation for StatsRequest {
    type Output = StatsResult;
    const META: Metadata = Metadata {
        method: "stats",
        cli_path: &["stats"],
        tool: "memory_stats",
        toolset: Toolset::Admin,
        read_only: true,
        destructive: false,
        idempotent: true,
        streaming: false,
    };
}

macro_rules! catalog {
    ($($request:ty),+ $(,)?) => {
        pub const CATALOG: &[Metadata] = &[$(<$request>::META),+];

        pub(crate) fn operation_schemas(method: &str) -> (Schema, Schema) {
            match method {
                $(method if method == <$request>::META.method => schemas::<$request>(),)+
                _ => unreachable!("unknown catalog method"),
            }
        }
    };
}

catalog!(
    StatsRequest,
    embeddings::RetryRequest,
    embeddings::ReindexRequest,
    embeddings::StatusRequest,
    DescribeScopeRequest,
    WriteRequest,
    GetRequest,
    UsedRequest,
    query::QueryRequest,
    catalog::CatalogRequest,
    HistoryRequest,
    InvalidateRequest,
    RestoreRequest,
    ForgetRequest,
    PurgeRequest,
    LinkAddRequest,
    LinkRemoveRequest,
    ConsolidateRequest,
    RecallRequest,
    retrieval::similar::SimilarRequest,
    ContextRequest,
    EventsRequest,
    FollowRequest,
    wait::WaitRequest,
    doctor::DoctorRequest,
    sources::SyncRequest,
    sources::SourcesListRequest,
    transfer::ExportRequest,
    transfer::import::ImportRequest,
    view::SavedAddRequest,
    view::SavedRemoveRequest,
    vocab::PackageApplyRequest,
    vocab::PackageBindRequest,
    vocab::PackageUnbindRequest,
    entity::EntityListRequest,
    entity::EntityShowRequest,
    entity::EntityAddRequest,
    entity::EntitySetRequest,
    entity::EntityAliasRequest,
    entity::EntityUnaliasRequest,
    entity::EntityRemoveRequest,
    graph::GraphRequest,
    lua::EvalRequest,
    lua::WriteRequest,
);

pub(crate) fn decode<T: Operation>(params: Value) -> Result<T> {
    serde_json::from_value(params).map_err(|_| invalid_parameters::<T>())
}

pub(crate) fn decode_preserving_numbers<T: Operation>(params: &Value) -> Result<T> {
    // Deserializing from Value normalizes -0 and can send i128/u128 to Serde's
    // flatten buffer, which cannot represent them. Reparse from JSON text.
    serde_json::from_str(&params.to_string()).map_err(|_| invalid_parameters::<T>())
}

// In a Value-based decode, buffered typed floats need a spelling that
// serde_json can present to Serde's buffer as an f64 rather than a number map.
// Apply this only to known float slots; never normalize arbitrary JSON data.
fn normalize_buffered_float(value: &mut Value) {
    if let Value::Number(number) = value
        && !number.is_i64()
        && !number.is_u64()
        && let Some(number) = number.as_f64()
    {
        *value = Value::from(number);
    }
}

fn invalid_parameters<T: Operation>() -> Error {
    // Serde's full error can quote user-provided data. Report the operation instead.
    Error::usage(format!("invalid {} parameters", T::META.method))
}

pub(crate) fn encode<T: Serialize>(result: T) -> Result<Value> {
    serde_json::to_value(result)
        .map_err(|_| Error::new("internal_error", "cannot encode operation result"))
}

pub(crate) fn accepts_read_privacy(method: &str) -> bool {
    matches!(
        method,
        "query"
            | "recall"
            | "context"
            | "similar"
            | "catalog"
            | "stats"
            | "get"
            | "history"
            | "graph"
            | "entity.list"
            | "entity.show"
            | "embeddings.status"
            | "sources.list"
            | "doctor"
            | "wait"
            | "server.status"
            | "events"
            | "events.follow"
            | "lua.eval"
            | "lua.write"
            | "package.apply"
            | "package.bind"
    )
}

pub(crate) fn read_scope_override(server: &Server, params: &Value) -> Result<Option<Server>> {
    let Some(level) = params.get("privacy") else {
        return Ok(None);
    };
    let level = parse_read_privacy(level)?;
    let mut scoped = server.scoped(false, None, None);
    scoped.default_privacy = level;
    Ok(Some(scoped))
}

pub(crate) fn parse_read_privacy(level: &Value) -> Result<retrieval::Privacy> {
    level
        .as_str()
        .and_then(retrieval::Privacy::parse)
        .ok_or_else(|| Error::usage("privacy must be normal, private or confidential"))
}

pub async fn dispatch(
    server: &Server,
    method: &str,
    params: Value,
    context: RequestContext,
) -> Result<Value> {
    let metadata = CATALOG
        .iter()
        .find(|entry| entry.method == method)
        .ok_or_else(|| Error::new("method_not_found", "unknown method"))?;
    if matches!(method, "lua.eval" | "lua.write") && !server.lua_enabled {
        return Err(Error::lua_unavailable());
    }
    if server.read_only && !metadata.read_only {
        return Err(Error::new("read_only", "server is read-only"));
    }
    let scoped = if accepts_read_privacy(method)
        || (method == "write" && params.get("operation").is_some())
    {
        read_scope_override(server, &params)?
    } else {
        None
    };
    let server = scoped.as_ref().unwrap_or(server);
    match method {
        method if method == transfer::import::ImportRequest::META.method => {
            let mut params = params;
            let records = params
                .get_mut("records")
                .and_then(Value::as_array_mut)
                .map(std::mem::take);
            let mut request: transfer::import::ImportRequest = decode(params)?;
            if let Some(records) = records {
                request.records = records;
            }
            encode(transfer::import::import(server, request, context.import_session).await?)
        }
        method if method == transfer::ExportRequest::META.method => {
            encode(transfer::export(server, decode(params)?, context).await?)
        }
        method if method == sources::SyncRequest::META.method => {
            encode(sources::sync(server, decode(params)?).await?)
        }
        method if method == sources::SourcesListRequest::META.method => {
            encode(sources::list(server, decode(params)?).await?)
        }
        method if method == embeddings::StatusRequest::META.method => {
            encode(embeddings::status(server, decode(params)?).await?)
        }
        method if method == embeddings::ReindexRequest::META.method => {
            encode(embeddings::reindex(server, decode(params)?).await?)
        }
        method if method == embeddings::RetryRequest::META.method => {
            encode(embeddings::retry(server, decode(params)?).await?)
        }
        method if method == StatsRequest::META.method => {
            encode(read::stats(server, decode(params)?).await?)
        }
        method if method == CatalogRequest::META.method => {
            encode(catalog::catalog(server, decode(params)?).await?)
        }
        "saved.add" => {
            if let Some(view) = params.get("view").filter(|view| !view.is_null()) {
                view::decode_json_view(view.clone())?;
            }
            encode(view::add(server, decode_preserving_numbers(&params)?, context).await?)
        }
        "saved.remove" => encode(view::remove(server, decode(params)?).await?),
        method if method == DescribeScopeRequest::META.method => {
            encode(changes::describe_scope(server, decode(params)?).await?)
        }
        method if method == WriteRequest::META.method => {
            if params.get("operation").is_some() {
                let request = records::NamedWriteRequest::parse(&params.to_string())?;
                request.validate_scope()?;
                lua::validate_max_answer_bytes(request.max_answer_bytes)?;
                server.policy.check(&request.scope)?;
                if !server.lua_enabled {
                    return Err(Error::lua_unavailable());
                }
                #[cfg(feature = "lua")]
                return crate::lua::write_named(server, request, context).await;
                #[cfg(not(feature = "lua"))]
                unreachable!("uncompiled Lua cannot be enabled");
            }
            let result = records::write(server, records::decode_write(params)?).await?;
            #[cfg(feature = "test-hooks")]
            if result.created
                && std::env::var("MEMI_TEST_FAULT").as_deref() == Ok("crash_after_commit:write")
            {
                // Exit without shutdown after the durable commit, before sending a reply.
                std::process::exit(99);
            }
            encode(result)
        }
        method if method == GetRequest::META.method => {
            encode(read::get(server, decode(params)?, context.meta.no_touch).await?)
        }
        method if method == UsedRequest::META.method => {
            encode(read::used(server, decode(params)?, context.meta.no_touch).await?)
        }
        method if method == QueryRequest::META.method => {
            encode(query::answer(server, query::decode_request(params)?, Some(context)).await?)
        }
        method if method == HistoryRequest::META.method => {
            encode(changes::history(server, decode(params)?).await?)
        }
        method if method == InvalidateRequest::META.method => {
            let request: InvalidateRequest = decode(params)?;
            encode(
                changes::transition(server, request.ids, true, request.reason, request.force)
                    .await?,
            )
        }
        method if method == RestoreRequest::META.method => {
            let request: RestoreRequest = decode(params)?;
            encode(changes::transition(server, request.ids, false, None, false).await?)
        }
        method if method == ForgetRequest::META.method => {
            encode(retention::forget(server, decode(params)?).await?)
        }
        method if method == PurgeRequest::META.method => {
            encode(retention::purge(server, decode(params)?).await?)
        }
        method if method == LinkAddRequest::META.method => {
            let request: LinkAddRequest = decode(params)?;
            encode(changes::change_link(server, request.link, true).await?)
        }
        method if method == LinkRemoveRequest::META.method => {
            let request: LinkRemoveRequest = decode(params)?;
            encode(changes::change_link(server, request.link, false).await?)
        }
        method if method == ConsolidateRequest::META.method => {
            let mut params = params;
            if let Some(importance) = params.get_mut("importance") {
                normalize_buffered_float(importance);
            }
            encode(records::consolidate(server, decode(params)?).await?)
        }
        method if method == retrieval::similar::SimilarRequest::META.method => {
            encode(retrieval::similar::similar(server, decode(params)?).await?)
        }
        method if method == RecallRequest::META.method => {
            encode(retrieval::recall(server, decode(params)?, context.meta.no_touch).await?)
        }
        method if method == ContextRequest::META.method => {
            encode(retrieval::context(server, decode(params)?).await?)
        }
        method if method == EventsRequest::META.method => {
            encode(feed::events(server, decode(params)?).await?)
        }
        method if method == doctor::DoctorRequest::META.method => {
            encode(doctor::doctor(server, decode(params)?).await)
        }
        method if method == wait::WaitRequest::META.method => {
            encode(wait::wait(server, decode(params)?, context).await?)
        }
        method if method == FollowRequest::META.method => {
            encode(feed::follow(server, decode(params)?, context).await?)
        }
        method if method == vocab::PackageApplyRequest::META.method => {
            if params.get("lua_files").is_some() {
                return Err(Error::usage(
                    "`lua_files` is only for the CLI; send Lua file text as `lua`",
                ));
            }
            if params["definition"].get("operations").is_some() {
                return Err(Error::usage(
                    "package `operations` is not accepted; send Lua files as `lua`",
                ));
            }
            if let Some(views) = params["definition"]["views"].as_object() {
                for (name, view) in views {
                    if view.get("lua").is_some() || view.get("lua_file").is_some() {
                        return Err(Error::usage(format!(
                            "views.{name}: use a self-describing Lua file instead of `lua` or `lua_file`"
                        )));
                    }
                }
            }
            crate::vocab::check_settings_shape(&params["definition"])?;
            let mut params = params;
            if let Some(fields) = params.as_object_mut() {
                // The outer selector was validated and applied before decoding the request.
                fields.remove("privacy");
            }
            encode(vocab::apply(server, decode_preserving_numbers(&params)?, context).await?)
        }
        method if method == vocab::PackageBindRequest::META.method => {
            encode(vocab::bind(server, decode(params)?, true).await?)
        }
        method if method == vocab::PackageUnbindRequest::META.method => {
            let request: vocab::PackageUnbindRequest = decode(params)?;
            let request = vocab::PackageBindRequest {
                package: request.package,
                pattern: request.pattern,
                preview: Default::default(),
            };
            encode(vocab::bind(server, request, false).await?)
        }
        method if method == entity::EntityListRequest::META.method => {
            encode(entity::list(server, decode(params)?).await?)
        }
        method if method == entity::EntityShowRequest::META.method => {
            encode(entity::show(server, decode(params)?).await?)
        }
        method if method == entity::EntityAddRequest::META.method => {
            encode(entity::add(server, decode(params)?).await?)
        }
        method if method == entity::EntitySetRequest::META.method => {
            encode(entity::set(server, decode(params)?).await?)
        }
        method if method == entity::EntityAliasRequest::META.method => {
            encode(entity::alias(server, decode(params)?, true).await?)
        }
        method if method == entity::EntityUnaliasRequest::META.method => {
            let request: entity::EntityUnaliasRequest = decode(params)?;
            let request = entity::EntityAliasRequest {
                entity: request.entity,
                alias: request.alias,
            };
            encode(entity::alias(server, request, false).await?)
        }
        method if method == entity::EntityRemoveRequest::META.method => {
            encode(entity::remove(server, decode(params)?).await?)
        }
        method if method == graph::GraphRequest::META.method => {
            encode(graph::graph(server, decode(params)?).await?)
        }
        "lua.eval" | "lua.write" => {
            #[cfg(feature = "lua")]
            {
                crate::lua::dispatch(server, method, params, context).await
            }
            #[cfg(not(feature = "lua"))]
            unreachable!("uncompiled Lua cannot be enabled");
        }
        _ => unreachable!("catalog entry without a handler"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_exposes_deserializable_request_and_result_schemas() {
        let (input, output) = schemas::<StatsRequest>();
        let schema = |s: Schema| serde_json::to_value(s).unwrap();
        assert!(schema(input)["properties"]["scope"].is_object());
        assert_eq!(schema(output)["properties"]["total"]["type"], "integer");
    }
}
