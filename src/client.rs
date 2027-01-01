use std::{path::Path, time::Duration};

use serde_json::{Value, json};
use tokio::{
    io::{AsyncRead, AsyncWrite, BufReader},
    net::UnixStream,
    time::{Instant, timeout_at},
};

use crate::{
    error::{Error, Result},
    protocol::{self, Frame},
};

type Reader = BufReader<Box<dyn AsyncRead + Send + Unpin>>;
type Writer = Box<dyn AsyncWrite + Send + Unpin>;

/// The HTTP upgrade token of the control protocol on `/api`.
pub(crate) const UPGRADE: &str = "memi-control";

/// The `/api` endpoint for a client URL `http(s)://host[:port][/prefix]`.
pub(crate) fn api_url(url: &str) -> Result<reqwest::Url> {
    let invalid =
        || Error::config("client URL must be http://host:port (no credentials, query or fragment)");
    let mut parsed = reqwest::Url::parse(url).map_err(|_| invalid())?;
    if !matches!(parsed.scheme(), "http" | "https")
        || !parsed.has_host()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
        || parsed.port() == Some(0)
    {
        return Err(invalid());
    }
    let path = format!("{}/api", parsed.path().trim_end_matches('/'));
    parsed.set_path(&path);
    Ok(parsed)
}

pub struct Client {
    reader: Reader,
    writer: Writer,
    next_id: u64,
    pub(crate) export_selection: bool,
    pub(crate) partial_import: bool,
}

impl Client {
    pub(crate) fn into_streams(self) -> (Reader, Writer) {
        (self.reader, self.writer)
    }

    pub async fn connect(path: &Path, deadline: Instant) -> Result<Self> {
        timeout_at(deadline, async {
            let stream = UnixStream::connect(path)
                .await
                .map_err(|_| protocol::unavailable())?;
            let (reader, writer) = stream.into_split();
            Self::handshake(reader, writer).await
        })
        .await
        .map_err(|_| protocol::deadline_error())?
    }

    /// Connects to `/api` of a remote server and upgrades the HTTP connection to the line protocol.
    pub(crate) async fn connect_http(
        url: &str,
        token: Option<&str>,
        deadline: Instant,
    ) -> Result<Self> {
        let endpoint = api_url(url)?;
        let shown = crate::config::redacted_url(endpoint.as_str());
        timeout_at(deadline, async {
            let mut builder = reqwest::Client::builder()
                .http1_only()
                .no_proxy()
                .tcp_nodelay(true)
                .redirect(reqwest::redirect::Policy::none());
            if endpoint.scheme() == "http" {
                // Plain HTTP uses no TLS: do not require system CA certificates, which minimal
                // containers and build sandboxes lack.
                builder = builder.tls_certs_only([]);
            }
            let http = builder.build().map_err(|error| {
                Error::new(
                    "internal_error",
                    format!("cannot build HTTP client: {error}"),
                )
            })?;
            let mut request = http
                .get(endpoint.clone())
                .header(reqwest::header::CONNECTION, "upgrade")
                .header(reqwest::header::UPGRADE, UPGRADE);
            if let Some(token) = token {
                request = request.bearer_auth(token);
            }
            let response = request.send().await.map_err(|error| {
                Error::new(
                    "daemon_unavailable",
                    format!("cannot connect to memi at {shown}: {error}"),
                )
            })?;
            let status = response.status();
            if status != reqwest::StatusCode::SWITCHING_PROTOCOLS {
                return Err(match status.as_u16() {
                    401 => Error::new("unauthorized", "missing or invalid API token"),
                    403 => Error::new("permission_denied", "the server refused this origin"),
                    404 => Error::new(
                        "daemon_unavailable",
                        format!("no memi API at {shown}; is the API enabled on the server?"),
                    ),
                    503 => Error::new("busy", "too many connections"),
                    _ => Error::new(
                        "daemon_unavailable",
                        format!("memi API at {shown} answered HTTP {status}"),
                    ),
                });
            }
            let upgraded = response.upgrade().await.map_err(|error| {
                Error::new(
                    "connection_lost",
                    format!("cannot upgrade the connection to {shown}: {error}"),
                )
            })?;
            let (reader, writer) = tokio::io::split(upgraded);
            Self::handshake(reader, writer).await
        })
        .await
        .map_err(|_| protocol::deadline_error())?
    }

    async fn handshake(
        reader: impl AsyncRead + Send + Unpin + 'static,
        writer: impl AsyncWrite + Send + Unpin + 'static,
    ) -> Result<Self> {
        let mut client = Self {
            reader: BufReader::new(Box::new(reader)),
            writer: Box::new(writer),
            next_id: 1,
            export_selection: false,
            partial_import: false,
        };
        let params = json!({"protocol": protocol::VERSION,"client":{"name":"memi","version":crate::VERSION}});
        let result = client.exchange("hello", params, false, |_| Ok(())).await?;
        if result["protocol"] != protocol::VERSION {
            return Err(protocol::protocol_mismatch(&result["protocol"]));
        }
        client.export_selection = result["features"]["export_selection"].as_bool() == Some(true);
        client.partial_import = result["features"]["partial_import"].as_bool() == Some(true);
        Ok(client)
    }

    pub async fn request(
        &mut self,
        method: &str,
        mut params: Value,
        deadline: Instant,
        no_touch: bool,
        mutation: bool,
    ) -> Result<Value> {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(protocol::deadline_error());
        }
        params["_meta"] = json!({"timeout_ms": left.as_millis() as u64, "no_touch": no_touch});
        match timeout_at(
            deadline,
            self.exchange(method, params, mutation, |_| Ok(())),
        )
        .await
        {
            Ok(result) => result,
            Err(_) if mutation => Err(protocol::deadline_error().unknown_outcome()),
            Err(_) => Err(protocol::deadline_error()),
        }
    }

    pub async fn exchange(
        &mut self,
        method: &str,
        params: Value,
        mutation: bool,
        mut item: impl FnMut(Value) -> Result<()>,
    ) -> Result<Value> {
        let id = self.next_id;
        self.next_id += 1;
        let lost = || {
            let error = Error::new(
                "connection_lost",
                "memi server connection closed or sent an invalid response",
            );
            if mutation {
                error.unknown_outcome()
            } else {
                error
            }
        };
        let message = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        if method == "import" {
            protocol::check_import_frame(&message)?;
        }
        protocol::write_frame(&mut self.writer, &message)
            .await
            .map_err(|_| lost())?;
        loop {
            let Frame::Line(line) = protocol::read_frame(&mut self.reader)
                .await
                .map_err(|_| lost())?
            else {
                return Err(lost());
            };
            let crate::package_file::JsonValue::<false>(mut response) =
                serde_json::from_slice(&line).map_err(|_| lost())?;
            if response["jsonrpc"] != "2.0" {
                return Err(lost());
            }
            if response["method"] == "stream" && response["params"]["id"] == id {
                item(response["params"]["item"].take())?;
                continue;
            }
            let matches_id = response["id"] == id;
            if let Some(error) = response.get_mut("error") {
                if matches_id || error["data"]["code"] == "busy" {
                    let message = error["message"].take();
                    if error["data"].is_object() {
                        error["data"]["message"] = message;
                        return Err(
                            serde_json::from_value(error["data"].take()).map_err(|_| lost())?
                        );
                    }
                }
                return Err(lost());
            }
            if response["id"] != id || !response["result"].is_object() {
                return Err(lost());
            }
            return Ok(response["result"].take());
        }
    }
}

pub async fn call(
    path: &Path,
    method: &str,
    params: Value,
    duration: Duration,
    no_touch: bool,
    mutation: bool,
) -> Result<Value> {
    let deadline = Instant::now()
        .checked_add(duration)
        .ok_or_else(|| Error::usage("deadline is too large"))?;
    Client::connect(path, deadline)
        .await?
        .request(method, params, deadline, no_touch, mutation)
        .await
}
