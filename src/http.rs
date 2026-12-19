//! The one HTTP listener: MCP at `/mcp`, the CLI control API at `/api` and the web UI at `/`.

use std::{
    net::{IpAddr, SocketAddr},
    sync::Arc,
    time::Duration,
};

use axum::{
    Router,
    extract::{Request, State},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::any,
};
use hyper::{StatusCode, header};
use hyper_util::rt::TokioIo;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use tokio::{net::TcpListener, sync::mpsc};

use crate::{
    config::Config,
    error::{Error, Result},
    server::Server,
};

/// A connection upgraded on `/api`, handed to the server's control loop.
pub(crate) type Upgraded = TokioIo<hyper::upgrade::Upgraded>;

/// What the HTTP listener serves, for `server status`.
#[derive(Clone, Copy)]
pub(crate) struct Status {
    pub(crate) address: Option<SocketAddr>,
    pub(crate) mcp: bool,
    pub(crate) api: bool,
    pub(crate) ui: bool,
    pub(crate) mcp_token: bool,
    pub(crate) api_token: bool,
}

impl Status {
    pub(crate) fn new(config: &Config, address: Option<SocketAddr>) -> Self {
        let on = address.is_some();
        Self {
            address,
            mcp: on && config.mcp.value,
            api: on && config.api.value,
            ui: on && config.ui.value,
            mcp_token: config.mcp_token.value.is_some(),
            api_token: config.api_token.value.is_some(),
        }
    }

    fn url(&self, path: &str) -> Option<String> {
        self.address
            .map(|address| format!("http://{address}{path}"))
    }

    pub(crate) fn to_json(self) -> Value {
        json!({"enabled": self.address.is_some(), "address": self.address, "url": self.url(""),
            "mcp": self.mcp, "api": self.api, "ui": self.ui,
            "mcp_token": self.mcp_token, "api_token": self.api_token})
    }

    pub(crate) fn mcp_url(&self) -> Option<String> {
        self.url("/mcp").filter(|_| self.mcp)
    }

    pub(crate) fn api_json(&self) -> Value {
        json!({"enabled": self.api, "url": self.url("/api").filter(|_| self.api), "token": self.api_token})
    }

    pub(crate) fn ui_url(&self) -> Option<String> {
        self.url("").filter(|_| self.ui)
    }
}

/// Binds the HTTP listener if it is on and serves at least one path.
pub(crate) async fn bind(config: &Config) -> Result<Option<TcpListener>> {
    let Some((host, port)) = config.http_address() else {
        return Ok(None);
    };
    let address = if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    };
    let listener = TcpListener::bind((host, port)).await.map_err(|error| {
        Error::config(format!(
            "cannot bind the HTTP listener at {address}: {error}; set server.http_host and server.http_port (MEMI_HTTP_HOST, MEMI_HTTP_PORT, --http-host, --http-port), or turn it off with server.http = false"
        ))
    })?;
    if config.ui.value
        && let Ok(bound) = listener.local_addr()
        && !bound.ip().is_loopback()
    {
        tracing::warn!(address = %bound, "the web UI has no login: anyone who can reach this address can read every memory the scope policy allows");
    }
    if config.api.value
        && config.api_token.value.is_none()
        && let Ok(bound) = listener.local_addr()
        && !bound.ip().is_loopback()
    {
        tracing::warn!(address = %bound, "the CLI API at /api is reachable beyond loopback without a token");
    }
    Ok(Some(listener))
}

/// The router of the HTTP listener: each enabled path with its own token.
pub(crate) fn router(
    server: &Arc<Server>,
    config: &Config,
    upgrades: mpsc::Sender<Upgraded>,
) -> Router {
    let hash = |token: &Option<String>| -> Option<[u8; 32]> {
        token
            .as_ref()
            .map(|token| Sha256::digest(token.as_bytes()).into())
    };
    let mut app = Router::new();
    if config.mcp.value
        && let Some(engine) = &server.mcp
    {
        app = app.merge(engine.router(server).layer(middleware::from_fn_with_state(
            hash(&config.mcp_token.value),
            guard,
        )));
    }
    if config.api.value {
        app = app.merge(
            Router::new()
                .route("/api", any(upgrade))
                .with_state(upgrades)
                .layer(middleware::from_fn_with_state(
                    hash(&config.api_token.value),
                    guard,
                )),
        );
    }
    #[cfg(feature = "ui")]
    if config.ui.value {
        app = app.merge(crate::ui::router(
            Arc::downgrade(server),
            config.deadline.value,
        ));
    }
    app
}

/// Upgrades `GET /api` with `Upgrade: memi-control` to the newline-delimited control protocol.
async fn upgrade(State(upgrades): State<mpsc::Sender<Upgraded>>, mut request: Request) -> Response {
    let wanted = request
        .headers()
        .get_all(header::UPGRADE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .any(|protocol| protocol.trim().eq_ignore_ascii_case(crate::client::UPGRADE));
    if !wanted || request.method() != hyper::Method::GET {
        return (
            StatusCode::UPGRADE_REQUIRED,
            [
                (header::UPGRADE, crate::client::UPGRADE),
                (header::CONNECTION, "upgrade"),
            ],
            "the memi CLI API needs `Upgrade: memi-control`; use `memi --url http://host:port`\n",
        )
            .into_response();
    }
    let Some(pending) = request
        .extensions_mut()
        .remove::<hyper::upgrade::OnUpgrade>()
    else {
        return (StatusCode::BAD_REQUEST, "connection cannot be upgraded\n").into_response();
    };
    let Ok(permit) = upgrades.clone().try_reserve_owned() else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    tokio::spawn(async move {
        if let Ok(Ok(upgraded)) = tokio::time::timeout(Duration::from_secs(30), pending).await {
            permit.send(TokioIo::new(upgraded));
        }
    });
    (
        StatusCode::SWITCHING_PROTOCOLS,
        [
            (header::UPGRADE, crate::client::UPGRADE),
            (header::CONNECTION, "upgrade"),
        ],
    )
        .into_response()
}

/// Refuses non-loopback browser origins and, with a token hash, requests without that bearer token.
pub(crate) async fn guard(
    State(token): State<Option<[u8; 32]>>,
    mut request: Request,
    next: Next,
) -> Response {
    for origin in request.headers().get_all(header::ORIGIN) {
        let parsed = origin
            .to_str()
            .ok()
            .and_then(|value| reqwest::Url::parse(value).ok());
        if !parsed.is_some_and(|url| {
            matches!(url.scheme(), "http" | "https")
                && url.username().is_empty()
                && url.password().is_none()
                && url.path() == "/"
                && url.query().is_none()
                && url.fragment().is_none()
                && url.host_str().is_some_and(|host| {
                    host.eq_ignore_ascii_case("localhost")
                        || host
                            .trim_matches(['[', ']'])
                            .parse::<IpAddr>()
                            .is_ok_and(|ip| ip.is_loopback())
                })
        }) {
            return StatusCode::FORBIDDEN.into_response();
        }
    }
    if let Some(hash) = token {
        let mut headers = request.headers().get_all(header::AUTHORIZATION).iter();
        let authorized = headers
            .next()
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.split_once(' '))
            .is_some_and(|(scheme, credential)| {
                scheme.eq_ignore_ascii_case("bearer")
                    && bool::from(hash.ct_eq(Sha256::digest(credential).as_slice()))
            });
        if !authorized || headers.next().is_some() {
            return (
                StatusCode::UNAUTHORIZED,
                [(header::WWW_AUTHENTICATE, "Bearer")],
            )
                .into_response();
        }
    }
    request.headers_mut().remove(header::AUTHORIZATION);
    next.run(request).await
}
