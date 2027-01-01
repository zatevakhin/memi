use std::{
    collections::HashMap,
    io,
    sync::{Arc, Mutex},
    time::Duration,
};

use serde::Deserialize;
use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufRead, AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader},
    sync::{mpsc, oneshot, watch},
    task::JoinSet,
    time::{Instant, timeout},
};

use crate::error::Error;

pub const VERSION: u32 = 2;
pub const MAX_FRAME: usize = 8 * 1024 * 1024;
const MAX_IN_FLIGHT: usize = 32;
const WRITE_TIMEOUT: Duration = Duration::from_secs(30);

pub enum Frame {
    Line(Vec<u8>),
    TooLarge,
    Eof,
}

pub async fn read_frame(reader: &mut (impl AsyncBufRead + Unpin)) -> io::Result<Frame> {
    let mut line = Vec::new();
    loop {
        let buf = reader.fill_buf().await?;
        if buf.is_empty() {
            return Ok(Frame::Eof);
        }
        let newline = buf.iter().position(|&b| b == b'\n');
        let n = newline.unwrap_or(buf.len());
        if line.len() + n > MAX_FRAME {
            return Ok(Frame::TooLarge);
        }
        line.extend_from_slice(&buf[..n]);
        reader.consume(n + usize::from(newline.is_some()));
        if newline.is_some() {
            return Ok(Frame::Line(line));
        }
    }
}

pub async fn write_frame(
    writer: &mut (impl AsyncWrite + Unpin),
    message: &Value,
) -> io::Result<()> {
    let mut bytes = serde_json::to_vec(message)?;
    bytes.push(b'\n');
    writer.write_all(&bytes).await
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Meta {
    pub timeout_ms: Option<u64>,
    #[serde(default)]
    pub no_touch: bool,
}

#[derive(Clone)]
pub struct RequestContext {
    pub meta: Meta,
    pub stopping: watch::Receiver<bool>,
    pub(crate) import_session: crate::ops::transfer::import::ImportSession,
    #[cfg(feature = "lua")]
    pub(crate) lua_operations: Option<Arc<[&'static str]>>,
    id: Value,
    output: mpsc::Sender<Value>,
    recovery: Arc<Mutex<Option<Value>>>,
}

impl RequestContext {
    pub(crate) fn unary(stopping: watch::Receiver<bool>, no_touch: bool) -> Self {
        Self {
            meta: Meta {
                timeout_ms: None,
                no_touch,
            },
            stopping,
            import_session: Default::default(),
            #[cfg(feature = "lua")]
            lua_operations: None,
            id: Value::Null,
            output: mpsc::channel(1).0,
            recovery: Default::default(),
        }
    }

    #[cfg(feature = "lua")]
    pub(crate) fn with_lua_operations(mut self, methods: Arc<[&'static str]>) -> Self {
        self.lua_operations = Some(methods);
        self
    }

    pub(crate) fn committed(&self, recovery: Value) {
        let _ = self.try_stream(json!({"type":"committed","recovery":recovery}));
        *self.recovery.lock().unwrap() = Some(recovery);
    }

    /// A follower can finish with `lagged` if the connection's queue is full.
    pub(crate) async fn stream(&mut self, item: Value) -> crate::error::Result<()> {
        let frame =
            json!({"jsonrpc":"2.0", "method":"stream", "params":{"id":self.id, "item":item}});
        check_export_frame(&frame)?;
        tokio::select! {
            biased;
            _ = self.stopping.wait_for(|stopping| *stopping) => Err(Error::new("server_stopping", "server is stopping")),
            sent = self.output.send(frame) => {
                sent.map_err(|_| Error::new("connection_lost", "export connection closed"))
            }
        }
    }

    pub fn try_stream(&self, item: Value) -> bool {
        self.output
            .try_send(
                json!({"jsonrpc":"2.0", "method":"stream", "params":{"id":self.id, "item":item}}),
            )
            .is_ok()
    }
}

struct Request {
    id: Option<Value>,
    method: String,
    params: Value,
    meta: Meta,
}

impl Request {
    fn parse(line: &[u8]) -> std::result::Result<Self, Value> {
        let crate::package_file::JsonValue::<false>(value) = serde_json::from_slice(line)
            .map_err(|_| failure(Value::Null, -32700, Error::usage("invalid JSON")))?;
        let id = value.get("id").cloned();
        let invalid = || {
            failure(
                Value::Null,
                -32600,
                Error::usage("invalid JSON-RPC request"),
            )
        };
        if value["jsonrpc"] != "2.0"
            || id
                .as_ref()
                .is_some_and(|id| !(id.is_null() || id.is_string() || id.is_number()))
        {
            return Err(invalid());
        }
        let method = value["method"].as_str().ok_or_else(invalid)?.to_owned();
        if method == "export" && value.get("params").is_some_and(Value::is_object) {
            #[derive(Deserialize)]
            struct RawParams<'a> {
                #[serde(borrow)]
                params: &'a serde_json::value::RawValue,
            }
            let raw: RawParams<'_> = serde_json::from_slice(line).map_err(|_| invalid())?;
            crate::ops::transfer::unique_selectors(raw.params)
                .map_err(|error| failure(id.clone().unwrap_or_default(), -32602, error))?;
        }
        let mut params = value.get("params").cloned().unwrap_or_else(|| json!({}));
        let obj = params.as_object_mut().ok_or_else(|| {
            failure(
                id.clone().unwrap_or_default(),
                -32602,
                Error::usage("params must be an object"),
            )
        })?;
        let meta = obj
            .remove("_meta")
            .map(serde_json::from_value)
            .transpose()
            .map_err(|_| {
                failure(
                    id.clone().unwrap_or_default(),
                    -32602,
                    Error::usage("invalid _meta"),
                )
            })?
            .unwrap_or_default();
        Ok(Self {
            id,
            method,
            params,
            meta,
        })
    }
}

pub fn unavailable() -> Error {
    Error::new(
        "daemon_unavailable",
        "no memi server; run `memi serve` or `memi server start`",
    )
}

pub fn protocol_mismatch(peer: &Value) -> Error {
    Error::new(
        "protocol_mismatch",
        format!("protocol mismatch: local {VERSION}, peer {peer}; run `memi server restart`"),
    )
    .with_details(json!({"local":VERSION,"peer":peer}))
}

pub(crate) fn require_partial_import(supported: bool) -> crate::error::Result<()> {
    if supported {
        return Ok(());
    }
    Err(Error::new(
        "protocol_mismatch",
        "server does not advertise partial import safeguards; upgrade the server and run `memi server restart`",
    ))
}

pub(crate) fn require_export_selection(supported: bool) -> crate::error::Result<()> {
    if supported {
        return Ok(());
    }
    Err(Error::new(
        "protocol_mismatch",
        "server does not advertise JSONL export selection; upgrade the server and run `memi server restart`",
    ))
}

pub(crate) fn check_export_frame(frame: &impl serde::Serialize) -> crate::error::Result<()> {
    check_frame(
        frame,
        "export exceeds the 8 MiB protocol frame limit; try a smaller selection or omit stored vectors",
    )
}

pub(crate) fn check_import_frame(frame: &impl serde::Serialize) -> crate::error::Result<()> {
    check_frame(
        frame,
        "import exceeds the 8 MiB protocol frame limit; shorten oversized JSONL records or remove optional vectors",
    )
}

fn check_frame(frame: &impl serde::Serialize, message: &str) -> crate::error::Result<()> {
    struct Budget(usize);
    impl io::Write for Budget {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0 = self
                .0
                .checked_sub(bytes.len())
                .ok_or_else(|| io::Error::other("frame too large"))?;
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    serde_json::to_writer(Budget(MAX_FRAME), frame).map_err(|_| Error::usage(message))
}

pub fn deadline_error() -> Error {
    Error::new("timeout", "request deadline elapsed")
}

fn success(id: Value, result: Value) -> Value {
    json!({"jsonrpc":"2.0", "id":id, "result":result})
}

pub fn failure(id: Value, rpc_code: i32, error: Error) -> Value {
    let mut data = serde_json::to_value(&error).expect("serializable error");
    data.as_object_mut()
        .expect("error object")
        .remove("message");
    json!({"jsonrpc":"2.0", "id":id, "error":{"code":rpc_code,"message":error.message,"data":data}})
}

fn too_large() -> Value {
    failure(
        Value::Null,
        -32000,
        Error::new("frame_too_large", "line exceeds 8 MiB"),
    )
}

#[derive(Clone, Copy)]
pub(crate) enum ControlTransport {
    Unix,
    /// An HTTP connection upgraded on `/api`; the HTTP layer has already checked the token.
    Http,
}

pub(crate) async fn serve_connection(
    read: impl AsyncRead + Send + Unpin + 'static,
    mut write: impl AsyncWrite + Send + Unpin + 'static,
    server: Arc<crate::server::Server>,
    transport: ControlTransport,
) {
    let mut stopping = server.stopping.subscribe();
    let mut read = BufReader::new(read);
    // Handshake before accepting parallel requests on the connection.
    let frame = tokio::select! {
        _ = stopping.wait_for(|v| *v) => return,
        _ = tokio::time::sleep(WRITE_TIMEOUT), if matches!(transport, ControlTransport::Http) => return,
        frame = read_frame(&mut read) => frame,
    };
    let (hello, ready) = match frame {
        Ok(Frame::Line(line)) => match Request::parse(&line) {
            Ok(request) => {
                let id = request.id.unwrap_or_default();
                if request.method != "hello" {
                    (
                        failure(
                            id,
                            -32000,
                            Error::new("hello_required", "first request must be hello"),
                        ),
                        false,
                    )
                } else if request.params["protocol"] != VERSION {
                    (
                        failure(id, -32000, protocol_mismatch(&request.params["protocol"])),
                        false,
                    )
                } else {
                    (
                        success(
                            id,
                            json!({"protocol":VERSION, "server":{"name":"memi", "version":crate::VERSION, "build":crate::BUILD}, "features":{"mcp":server.mcp.is_some(),"export_selection":true,"partial_import":true}}),
                        ),
                        true,
                    )
                }
            }
            Err(response) => (response, false),
        },
        Ok(Frame::TooLarge) => (too_large(), false),
        _ => return,
    };
    if !matches!(
        timeout(WRITE_TIMEOUT, write_frame(&mut write, &hello)).await,
        Ok(Ok(()))
    ) || !ready
    {
        return;
    }
    let (output, mut outgoing) = mpsc::channel(64);
    let mut writer = Box::pin(async {
        while let Some(message) = outgoing.recv().await {
            if !matches!(
                timeout(WRITE_TIMEOUT, write_frame(&mut write, &message)).await,
                Ok(Ok(()))
            ) {
                return;
            }
        }
    });
    let mut tasks = JoinSet::new();
    let import_session = crate::ops::transfer::import::ImportSession::default();
    let mut requests = HashMap::<String, Option<oneshot::Sender<()>>>::new();
    // read_frame is not cancellation-safe. Keep the same future until it returns.
    let drain = 'connection: loop {
        let line = {
            let frame = read_frame(&mut read);
            tokio::pin!(frame);
            loop {
                tokio::select! {
                    biased;
                    _ = &mut writer => return,
                    _ = stopping.wait_for(|v| *v) => break 'connection true,
                    Some(result) = tasks.join_next(), if !tasks.is_empty() => {
                        if let Ok(key) = result { requests.remove(&key); }
                    }
                    next = &mut frame => match next {
                        Ok(Frame::Line(line)) => break line,
                        Ok(Frame::TooLarge) => {
                            if output.try_send(too_large()).is_err() { break 'connection false; }
                            break 'connection true;
                        }
                        _ => break 'connection false,
                    }
                }
            }
        };
        let request = match Request::parse(&line) {
            Ok(request) => request,
            Err(response) => {
                if output.try_send(response).is_err() {
                    break false;
                }
                continue;
            }
        };
        if request.method == "cancel" && request.id.is_none() {
            if let Some(cancel) = requests
                .get_mut(&request.params["id"].to_string())
                .and_then(Option::take)
            {
                let _ = cancel.send(());
            }
            continue;
        }
        let Some(id) = request.id else { continue };
        if request.method == "mcp.attach" {
            if !requests.is_empty() {
                if output
                    .try_send(failure(
                        id,
                        -32000,
                        Error::new("busy", "MCP attach requires an idle connection"),
                    ))
                    .is_err()
                {
                    break false;
                }
                continue;
            }
            drop(output);
            tokio::select! {
                _ = stopping.wait_for(|v| *v) => return,
                _ = &mut writer => {},
            }
            drop(writer);
            crate::mcp::Engine::attach(server, id, request.params, read, write).await;
            return;
        }
        let key = id.to_string();
        if requests.contains_key(&key) {
            // Reusing an in-flight ID makes responses ambiguous; close rather than reply twice.
            break false;
        }
        if tasks.len() >= MAX_IN_FLIGHT {
            if output
                .try_send(failure(
                    id,
                    -32000,
                    Error::new("busy", "too many requests in flight"),
                ))
                .is_err()
            {
                break false;
            }
            continue;
        }
        let (cancel, mut cancelled) = oneshot::channel();
        requests.insert(key.clone(), Some(cancel));
        let started = Instant::now();
        let deadline = request
            .meta
            .timeout_ms
            .and_then(|ms| started.checked_add(Duration::from_millis(ms)));
        let recovery = Arc::new(Mutex::new(None));
        let ctx = RequestContext {
            meta: request.meta,
            stopping: stopping.clone(),
            import_session: import_session.clone(),
            #[cfg(feature = "lua")]
            lua_operations: None,
            id: id.clone(),
            output: output.clone(),
            recovery: recovery.clone(),
        };
        let method = request.method;
        let server = server.clone();
        let output = output.clone();
        tasks.spawn(async move {
            let work = server.dispatch(method.clone(), request.params, ctx);
            let mut result = tokio::select! {
                biased;
                _ = &mut cancelled => Err(Error::new("interrupted", "request cancelled")),
                _ = async { if let Some(at) = deadline { tokio::time::sleep_until(at).await; } else { std::future::pending::<()>().await; } } => Err(deadline_error()),
                result = work => result,
            };
            if let Err(error) = &mut result
                && error.recovery.is_none()
            {
                error.recovery = recovery.lock().unwrap().take();
            }
            tracing::debug!(method, duration_ms = started.elapsed().as_millis() as u64, error_code = result.as_ref().err().map(|err| err.code.as_str()), "request");
            let response = match result {
                Ok(result) => success(id, result),
                Err(error) => failure(id, if error.code == "method_not_found" { -32601 } else { -32000 }, error),
            };
            let _ = output.send(response).await;
            key
        });
    };
    if drain {
        let finish = async move {
            while tasks.join_next().await.is_some() {}
            drop(output);
        };
        tokio::select! {
            _ = &mut writer => {},
            _ = finish => writer.await,
        }
    }
}
