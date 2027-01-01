use std::{
    future::Future,
    sync::{Arc, Weak},
    time::Duration,
};

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, State, rejection::JsonRejection},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use rust_embed::RustEmbed;
use serde_json::{Value, json};

use crate::{
    error::{Error, Result},
    ops,
    protocol::{self, RequestContext},
    retrieval,
    server::Server,
};

/// The state `get` gives a record at the time in `$now`: a record also ends when another one takes its
/// identity, whatever the clock says later. Goes with `live_at_sql`, for reads without `Stored`.
macro_rules! state_at_sql {
    ($now:literal) => {
        concat!(
            "CASE WHEN m.status='live' AND (m.expires_at<=",
            $now,
            " OR ",
            crate::store::records::identity_released_sql!(),
            ") THEN 'expired' ELSE m.status END"
        )
    };
}

mod activity;
mod entities;
mod entity;
mod map;
mod map_terms;
mod matching;
mod overview;
mod selected;
mod title;

const DISPATCHED_READS: &[&str] = &[
    "stats",
    "catalog",
    "query",
    "get",
    "history",
    "recall",
    "context",
    "graph",
    "entity.list",
    "entity.show",
    "embeddings.status",
    "server.status",
];

// Register the dedicated handlers and expose their names from the same list.
macro_rules! api_routes {
    ($($name:literal => $handler:expr),+ $(,)?) => {
        fn api_router(router: Router<Ui>) -> Router<Ui> {
            router.route("/ui/api/{operation}", post(read))
                $(.route(concat!("/ui/api/", $name), $handler))+
        }

        pub fn api_operations() -> impl Iterator<Item = &'static str> {
            DISPATCHED_READS.iter().copied().chain([$($name),+])
        }
    };
}

api_routes! {
    "activity" => get(activity::follow),
    "changes" => post(entity::changes),
    "entities" => post(entities::list),
    "failed" => post(matching::failed),
    "map" => post(map::project),
    "overview" => post(overview::read),
    "records" => post(matching::records),
    "relations" => post(entity::relations),
    "search" => post(matching::search),
    "tally" => post(matching::tally),
}

/// The UI's routes on the shared HTTP listener: the page and its assets at `/` and `/assets`,
/// and its read-only JSON operations under `/ui/api`.
pub(crate) fn router(server: Weak<Server>, deadline: Duration) -> Router {
    let assets = Router::new()
        .route(
            "/",
            get(|headers: HeaderMap| async move { asset("index.html", &headers) }),
        )
        .route(
            "/assets/{*path}",
            get(|Path(path): Path<String>, headers: HeaderMap| async move {
                asset(&format!("assets/{path}"), &headers)
            }),
        );
    api_router(assets)
        // An unlisted operation is 404 whatever the method, not 405 with an `Allow` hint.
        .method_not_allowed_fallback(|| async { unknown_operation() })
        .layer(DefaultBodyLimit::max(protocol::MAX_FRAME))
        .with_state(Ui { server, deadline })
}

#[derive(Clone)]
struct Ui {
    // Idle connections must not retain the store during shutdown.
    server: Weak<Server>,
    deadline: Duration,
}

impl Ui {
    fn server(&self) -> Result<Arc<Server>> {
        self.server.upgrade().ok_or_else(stopping)
    }

    async fn bounded<T>(
        &self,
        server: &Server,
        work: impl Future<Output = Result<T>>,
    ) -> Result<T> {
        let mut stop = server.stopping.subscribe();
        tokio::select! {
            biased;
            _ = stop.wait_for(|stopping| *stopping) => Err(stopping()),
            result = tokio::time::timeout(self.deadline, work) => result.map_err(|_| protocol::deadline_error())?,
        }
    }
}

fn stopping() -> Error {
    Error::new("server_stopping", "server is stopping")
}

struct ApiError(Error);

fn unknown_operation() -> ApiError {
    Error::new("method_not_found", "unknown UI operation").into()
}

impl From<Error> for ApiError {
    fn from(error: Error) -> Self {
        Self(error)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let error = self.0;
        let status = match error.code.as_str() {
            "invalid_argument" => StatusCode::BAD_REQUEST,
            "permission_denied" => StatusCode::FORBIDDEN,
            "method_not_found" | "not_found" => StatusCode::NOT_FOUND,
            "timeout" => StatusCode::GATEWAY_TIMEOUT,
            _ if error.exit_code() == 2 => StatusCode::SERVICE_UNAVAILABLE,
            _ => StatusCode::INTERNAL_SERVER_ERROR,
        };
        (status, Json(json!({"error": error}))).into_response()
    }
}

async fn read(
    State(ui): State<Ui>,
    Path(operation): Path<String>,
    payload: std::result::Result<Json<Value>, JsonRejection>,
) -> std::result::Result<Json<Value>, ApiError> {
    // Do not infer this from catalog hints: `used` is marked read-only but changes usage.
    if !DISPATCHED_READS.contains(&operation.as_str()) {
        return Err(unknown_operation());
    }
    let mut params = payload
        .map_err(|_| Error::usage("expected a JSON object"))?
        .0;
    params
        .as_object_mut()
        .ok_or_else(|| Error::usage("expected a JSON object"))?
        .remove("_meta");
    let except = take_exclusions(&mut params)?;
    let server = ui.server()?;
    let result = ui
        .bounded(&server, async {
            let access = server.policy.clone();
            let narrowed = excluding(&server, &except).await?;
            let server = narrowed.as_ref().unwrap_or(&server);
            let scoped = ops::read_scope_override(server, &params)?;
            let server = scoped.as_ref().unwrap_or(server);
            let context = RequestContext::unary(server.stopping.subscribe(), true);
            match operation.as_str() {
                "server.status" => server.status().await,
                "get" => read_ids(server, access, !except.is_empty(), params).await,
                "graph" => {
                    let request: ops::graph::GraphRequest = ops::decode(params)?;
                    let include_forgotten = request.include_forgotten;
                    let ceiling = server.default_privacy;
                    ops::graph::graph_with(server, request, move |conn, access, visible, graph| {
                        // Only hydrate nodes admitted by this walk, with the same neighbour policy.
                        let ids: Vec<_> = graph
                            .nodes
                            .iter()
                            .filter(|node| node.kind == "memory" && node.summary.is_some())
                            .map(|node| node.id.clone())
                            .collect();
                        let memories = if ids.is_empty() {
                            Vec::new()
                        } else {
                            ops::read::get_explained(
                                conn,
                                access,
                                visible,
                                true,
                                ceiling,
                                ops::read::GetRequest {
                                    ids,
                                    include_forgotten,
                                },
                            )?
                            .memories
                        };
                        let mut result = ops::encode(graph)?;
                        result["memories"] = ops::encode(memories)?;
                        Ok(result)
                    })
                    .await
                }
                "query" => {
                    let pin = params
                        .as_object_mut()
                        .and_then(|object| object.remove("pin"));
                    let mut request = ops::query::decode_request(params)?;
                    request.pin = match pin {
                        Some(Value::Bool(pin)) => pin,
                        None => false,
                        _ => return Err(Error::usage("pin must be a boolean")),
                    };
                    ops::encode(ops::query::answer(server, request, Some(context)).await?)
                }
                "recall" => {
                    let mut request: retrieval::RecallRequest = ops::decode(params)?;
                    request.explain = true;
                    if request.scopes.is_empty() && request.default_scope.is_none() {
                        request.scopes.push("*".into());
                    }
                    ops::encode(retrieval::recall(server, request, true).await?)
                }
                _ => ops::dispatch(server, &operation, params, context).await,
            }
        })
        .await?;
    Ok(Json(result))
}

async fn read_ids(
    server: &Server,
    access: crate::server::ScopePolicy,
    has_exclusions: bool,
    mut params: Value,
) -> Result<Value> {
    use retrieval::{Privacy, ScopeSelection, stored_privacy};
    let scopes = params
        .as_object_mut()
        .and_then(|object| object.remove("scopes"))
        .map(decode_scope_names)
        .transpose()?;
    let request: ops::read::GetRequest = ops::decode(params)?;
    let selection = scopes
        .as_deref()
        .map(|names| selected::selection(server, names))
        .transpose()?;
    let broad = ScopeSelection::broad(server);
    let ceiling = server.default_privacy;
    let constrained = selection.is_some() || has_exclusions;
    server
        .store
        .read(move |conn| {
            let tx = conn.unchecked_transaction()?;
            let (mut visible, mut filtered) = broad.neighbours(&tx)?;
            if let Some(selection) = &selection {
                visible = visible.intersect_literals(&selection.resolve(&tx)?);
                filtered = true;
            }
            let result =
                ops::read::get_explained(&tx, &access, &visible, filtered, ceiling, request)?;
            let mut missing = result.missing;
            let mut memories = Vec::new();
            for record in result.memories {
                let scope = &record.memory.scope;
                if constrained && !visible.allows(scope) {
                    missing.push(record.memory.id);
                } else {
                    let privacy = stored_privacy(&tx, scope)?;
                    let mut record = ops::encode(record)?;
                    if privacy != Privacy::Normal {
                        record["privacy"] = json!(privacy);
                    }
                    memories.push(record);
                }
            }
            Ok(json!({"memories": memories, "missing": missing}))
        })
        .await
}

fn decode_scope_names(value: Value) -> Result<Vec<String>> {
    serde_json::from_value(value).map_err(|_| Error::usage("expected an array of scope names"))
}

fn take_exclusions(params: &mut Value) -> Result<Vec<String>> {
    params
        .as_object_mut()
        .and_then(|object| object.remove("exclude_scopes"))
        .map_or_else(|| Ok(Vec::new()), decode_scope_names)
}

/// Narrow policy to the remaining stored names without rewriting patterns as explicit choices.
async fn excluding(server: &Server, except: &[String]) -> Result<Option<Server>> {
    if except.is_empty() {
        return Ok(None);
    }
    let except = except.to_vec();
    let policy = server.policy.clone();
    let policy = server
        .store
        .read(move |conn| policy_except(conn, &policy, &except))
        .await?;
    let mut reader = server.scoped(true, None, None);
    reader.policy = policy;
    Ok(Some(reader))
}

fn policy_except(
    conn: &rusqlite::Connection,
    policy: &crate::server::ScopePolicy,
    except: &[String],
) -> Result<crate::server::ScopePolicy> {
    if except.is_empty() {
        return Ok(policy.clone());
    }
    let except: std::collections::BTreeSet<_> = except.iter().collect();
    let mut stmt = conn.prepare_cached("SELECT name FROM scopes ORDER BY name")?;
    let names = stmt.query_map([], |row| row.get::<_, String>(0))?;
    let mut included = Vec::new();
    for name in names {
        let name = name?;
        if !except.contains(&name) {
            included.push(name);
        }
    }
    Ok(policy.intersect_literals(&included))
}

#[derive(RustEmbed)]
#[folder = "$MEMI_UI_EMBED_DIR"]
struct Assets;

/// Whether an `Accept-Encoding` value allows `gzip`: an explicit `gzip`/`x-gzip` entry decides,
/// else `*`; `q=0` refuses.
fn accepts_gzip(value: &str) -> bool {
    let mut explicit = None;
    let mut wildcard = None;
    for entry in value.split(',') {
        let mut parts = entry.split(';');
        let coding = parts.next().unwrap_or("").trim().to_ascii_lowercase();
        let quality = parts
            .filter_map(|parameter| {
                let (name, number) = parameter.split_once('=')?;
                name.trim()
                    .eq_ignore_ascii_case("q")
                    .then(|| number.trim().parse::<f32>().ok())
                    .flatten()
            })
            .next_back()
            .unwrap_or(1.0);
        match coding.as_str() {
            "gzip" | "x-gzip" => explicit = Some(quality > 0.0),
            "*" => wildcard = Some(quality > 0.0),
            _ => {}
        }
    }
    explicit.or(wildcard).unwrap_or(false)
}

fn matches_etag(request: &HeaderMap, etag: &str) -> bool {
    request
        .get_all(header::IF_NONE_MATCH)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .map(str::trim)
        .any(|candidate| {
            candidate == "*" || candidate.strip_prefix("W/").unwrap_or(candidate) == etag
        })
}

fn asset(path: &str, request: &HeaderMap) -> Response {
    // Only the plain name addresses an asset; the stored `.gz` variant is an implementation detail.
    if path.ends_with(".gz") {
        return StatusCode::NOT_FOUND.into_response();
    }
    let (file, gzipped) = match Assets::get(&format!("{path}.gz")) {
        Some(file) => (file, true),
        None => match Assets::get(path) {
            Some(file) => (file, false),
            None => return StatusCode::NOT_FOUND.into_response(),
        },
    };
    let hash: String = file.metadata.sha256_hash()[..16]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let send_gzip = gzipped
        && request
            .get_all(header::ACCEPT_ENCODING)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .any(accepts_gzip);
    let etag = if gzipped && !send_gzip {
        format!("\"{hash}-identity\"")
    } else {
        format!("\"{hash}\"")
    };
    let mime = mime_guess::from_path(path).first_or_octet_stream();
    let mut headers = HeaderMap::new();
    for (name, value) in [
        (header::CONTENT_TYPE, mime.to_string()),
        (header::ETAG, etag.clone()),
        (header::CACHE_CONTROL, "no-cache".to_owned()),
    ] {
        if let Ok(value) = HeaderValue::from_str(&value) {
            headers.insert(name, value);
        }
    }
    if gzipped {
        headers.insert(header::VARY, HeaderValue::from_static("accept-encoding"));
    }
    if matches_etag(request, &etag) {
        return (StatusCode::NOT_MODIFIED, headers).into_response();
    }
    let body = if send_gzip {
        headers.insert(header::CONTENT_ENCODING, HeaderValue::from_static("gzip"));
        file.data.into_owned()
    } else if gzipped {
        let mut body = Vec::new();
        if std::io::Read::read_to_end(&mut flate2::read::GzDecoder::new(&*file.data), &mut body)
            .is_err()
        {
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
        body
    } else {
        file.data.into_owned()
    };
    (headers, body).into_response()
}
