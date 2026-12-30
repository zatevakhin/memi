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
        let names = UiNames {
            bind_host: config.http_host.value.clone(),
            extra: config.ui_hosts.value.clone(),
        };
        app = app.merge(
            crate::ui::router(Arc::downgrade(server), config.deadline.value)
                .fallback(|| async { StatusCode::NOT_FOUND })
                .layer(middleware::from_fn_with_state(Arc::new(names), ui_guard)),
        );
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

fn loopback_host(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost")
        || host
            .trim_matches(['[', ']'])
            .parse::<IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
}

#[cfg(feature = "ui")]
struct UiNames {
    bind_host: String,
    extra: Vec<String>,
}

#[cfg(feature = "ui")]
impl UiNames {
    fn allows(&self, host: &str) -> bool {
        let ip = host.parse::<IpAddr>().ok();
        let matches_host = |configured| {
            crate::config::bare_host(configured).is_some_and(|name| {
                host.eq_ignore_ascii_case(name) || ip.is_some_and(|ip| name.parse() == Ok(ip))
            })
        };
        loopback_host(host)
            || (!ip.is_some_and(|ip| ip.is_unspecified()) && matches_host(&self.bind_host))
            || self.extra.iter().any(|name| matches_host(name))
    }
}

#[cfg(feature = "ui")]
fn authority_host(value: &str) -> Option<&str> {
    let host_end = if value.starts_with('[') {
        value.find(']')? + 1
    } else {
        value.find(':').unwrap_or(value.len())
    };
    let (host, suffix) = value.split_at(host_end);
    if !suffix.is_empty() {
        let port = suffix.strip_prefix(':')?;
        if !port.bytes().all(|b| b.is_ascii_digit()) || port.parse::<u16>().is_err() {
            return None;
        }
    }
    crate::config::bare_host(host)
}

#[cfg(feature = "ui")]
fn origin_host(value: &str) -> Option<&str> {
    let (scheme, authority) = value.split_once("://")?;
    (scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
        .then(|| authority_host(authority))
        .flatten()
}

#[cfg(feature = "ui")]
async fn ui_guard(State(names): State<Arc<UiNames>>, request: Request, next: Next) -> Response {
    fn refused(header: &str, host: Option<&str>) -> Response {
        let reason = match host {
            Some(host) => format!("The memi web UI does not accept the {header} name `{host}`."),
            None => format!("The memi web UI requires a single valid {header} header here."),
        };
        (
            StatusCode::FORBIDDEN,
            format!(
                "{reason} Add the name you use to `ui_hosts` in the settings, then restart memi.\n"
            ),
        )
            .into_response()
    }

    // The fallback also sees unknown paths outside the UI after the routers are merged.
    let path = request.uri().path();
    if !(matches!(path, "/" | "/ui/api")
        || path.starts_with("/assets/")
        || path.starts_with("/ui/api/"))
    {
        return next.run(request).await;
    }

    let mut hosts = request.headers().get_all(header::HOST).iter();
    let host = hosts
        .next()
        .and_then(|value| authority_host(value.to_str().ok()?));
    if hosts.next().is_some() {
        return refused("Host", None);
    }
    if !host.is_some_and(|host| names.allows(host)) {
        return refused("Host", host);
    }
    let mut origins = request.headers().get_all(header::ORIGIN).iter();
    if let Some(origin) = origins.next() {
        if origins.next().is_some() {
            return refused("Origin", None);
        }
        let host = origin.to_str().ok().and_then(origin_host);
        if !host.is_some_and(|host| names.allows(host)) {
            return refused("Origin", host);
        }
    }
    next.run(request).await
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
                && url.host_str().is_some_and(loopback_host)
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

#[cfg(all(test, feature = "ui"))]
mod tests {
    use super::*;

    #[test]
    fn ui_accepts_a_specific_bind_address_but_not_a_wildcard() {
        for (bind_host, host, allowed) in [
            ("192.0.2.1", "192.0.2.1", true),
            ("192.0.2.1", "192.0.2.10", false),
            ("2001:0db8::1", "2001:db8::1", true),
            ("0.0.0.0", "0.0.0.0", false),
            ("::", "::", false),
            ("::", "2001:db8::1", false),
        ] {
            let names = UiNames {
                bind_host: bind_host.into(),
                extra: Vec::new(),
            };
            assert_eq!(names.allows(host), allowed, "{bind_host} / {host}");
        }
    }
}
