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
    let server = ui.server()?;
    let result = ui
        .bounded(&server, async {
            match operation.as_str() {
                "server.status" => server.status().await,
                "recall" => {
                    let mut request: retrieval::RecallRequest = ops::decode(params)?;
                    request.explain = true;
                    ops::encode(retrieval::recall(&server, request, true).await?)
                }
                _ => {
                    let context = RequestContext::unary(server.stopping.subscribe(), true);
                    ops::dispatch(&server, &operation, params, context).await
                }
            }
        })
        .await?;
    Ok(Json(result))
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
