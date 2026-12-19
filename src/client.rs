use std::{path::Path, time::Duration};

use serde_json::{Value, json};
use tokio::{
    io::{AsyncRead, AsyncWrite, BufReader},
    net::{TcpStream, UnixStream},
    time::{Instant, timeout_at},
};

use crate::{
    error::{Error, Result},
    protocol::{self, Frame},
};

type Reader = BufReader<Box<dyn AsyncRead + Send + Unpin>>;
type Writer = Box<dyn AsyncWrite + Send + Unpin>;

pub(crate) fn control_address(url: &str) -> Result<&str> {
    let invalid = || Error::config("client URL must be tcp://host:port (no credentials or path)");
    let address = url.strip_prefix("tcp://").ok_or_else(invalid)?;
    if address.contains(['@', '/', '\\', '?', '#', '%'])
        || address
            .bytes()
            .any(|b| b.is_ascii_whitespace() || b.is_ascii_control())
    {
        return Err(invalid());
    }
    let parsed = reqwest::Url::parse(url).map_err(|_| invalid())?;
    if !parsed.has_host() || !parsed.port().is_some_and(|port| port != 0) {
        return Err(invalid());
    }
    Ok(address)
}

pub struct Client {
    reader: Reader,
    writer: Writer,
    next_id: u64,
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
            Self::handshake(reader, writer, None).await
        })
        .await
        .map_err(|_| protocol::deadline_error())?
    }

    pub(crate) async fn connect_tcp(
        url: &str,
        token: Option<&str>,
        deadline: Instant,
    ) -> Result<Self> {
        let address = control_address(url)?;
        timeout_at(deadline, async {
            let stream = TcpStream::connect(address).await.map_err(|error| {
                Error::new(
                    "daemon_unavailable",
                    format!("cannot connect to memi at {address}: {error}"),
                )
            })?;
            let _ = stream.set_nodelay(true);
            let (reader, writer) = stream.into_split();
            Self::handshake(reader, writer, token).await
        })
        .await
        .map_err(|_| protocol::deadline_error())?
    }

    async fn handshake(
        reader: impl AsyncRead + Send + Unpin + 'static,
        writer: impl AsyncWrite + Send + Unpin + 'static,
        token: Option<&str>,
    ) -> Result<Self> {
        let mut client = Self {
            reader: BufReader::new(Box::new(reader)),
            writer: Box::new(writer),
            next_id: 1,
        };
        let mut params = json!({"protocol": protocol::VERSION,"client":{"name":"memi","version":crate::VERSION}});
        if let Some(token) = token {
            params["token"] = json!(token);
        }
        let result = client.exchange("hello", params, false, |_| Ok(())).await?;
        if result["protocol"] != protocol::VERSION {
            return Err(protocol::protocol_mismatch(&result["protocol"]));
        }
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
            let mut response: Value = serde_json::from_slice(&line).map_err(|_| lost())?;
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
