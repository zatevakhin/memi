use std::{
    future::Future,
    sync::{Arc, Weak},
    time::Duration,
};

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, State, rejection::JsonRejection},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use rust_embed::RustEmbed;
use serde_json::{Value, json};
use tokio::{net::TcpListener, sync::watch};

use crate::{
    config::Config,
    error::{Error, Result},
    ops,
    protocol::{self, RequestContext},
    retrieval,
    server::Server,
};

pub(crate) async fn bind(config: &Config) -> Result<(TcpListener, String)> {
    let host = config.ui_host.value.as_str();
    let port = config.ui_port.value;
    let address = if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    };
    let bind_error =
        |error| Error::config(format!("cannot bind UI listener at {address}: {error}"));
    let listener = TcpListener::bind((host, port)).await.map_err(bind_error)?;
    let bound = listener.local_addr().map_err(bind_error)?;
    Ok((listener, format!("http://{bound}")))
}

mod events;
mod map;

pub(crate) async fn serve(
    listener: TcpListener,
    server: Weak<Server>,
    mut stopping: watch::Receiver<bool>,
    deadline: Duration,
) -> std::io::Result<()> {
    let app = Router::new()
        .route("/", get(|| async { asset("index.html") }))
        .route(
            "/assets/{*path}",
            get(|Path(path): Path<String>| async move { asset(&format!("assets/{path}")) }),
        )
        .route("/api/{operation}", post(read))
        .route("/api/events", get(events::follow))
        .route("/api/map", post(map::project))
        // An unlisted operation is 404 whatever the method, not 405 with an `Allow` hint.
        .method_not_allowed_fallback(|| async { unknown_operation() })
        .layer(DefaultBodyLimit::max(protocol::MAX_FRAME))
        .with_state(Ui { server, deadline });
    axum::serve(listener, app)
        .with_graceful_shutdown(async move {
            let _ = stopping.wait_for(|stopping| *stopping).await;
        })
        .await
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
    if !matches!(
        operation.as_str(),
        "stats"
            | "scopes"
            | "list"
            | "get"
            | "history"
            | "recall"
            | "embeddings.status"
            | "server.status"
    ) {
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
#[folder = "web/ui/dist"]
struct Assets;

fn asset(path: &str) -> Response {
    let Some(file) = Assets::get(path) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let mime = mime_guess::from_path(path).first_or_octet_stream();
    ([(header::CONTENT_TYPE, mime.as_ref())], file.data).into_response()
}
