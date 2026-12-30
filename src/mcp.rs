mod workflows;

use std::{
    collections::BTreeMap,
    fs::{self, Permissions},
    io::{self, Read},
    os::unix::fs::PermissionsExt,
    sync::{
        Arc, Weak,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use axum::{
    Router,
    body::Body,
    extract::Request as HttpRequest,
    http::{Method, StatusCode},
    middleware,
    response::{IntoResponse, Response as HttpResponse},
};
use rmcp::{
    ServerHandler, ServiceExt,
    model::*,
    transport::{
        async_rw::{AsyncRwTransport, DEFAULT_MAX_LINE_LENGTH},
        streamable_http_server::{
            StreamableHttpServerConfig, StreamableHttpService, session::local::LocalSessionManager,
        },
    },
};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader},
    net::UnixListener,
    sync::mpsc,
    task::JoinSet,
    time::{Instant, timeout, timeout_at},
};
use tokio_util::sync::CancellationToken;

use crate::{
    client::Client,
    config::Config,
    error::{Error, Result},
    paths::remove_socket,
    protocol::{self, Frame},
    server::Server,
};

#[derive(Debug, Default, Deserialize)]
#[serde(transparent)]
pub(crate) struct Profiles {
    profiles: BTreeMap<String, Profile>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct Profile {
    toolset: Selection,
    read_only: bool,
    #[serde(skip)]
    passive: bool,
    scopes: Option<Vec<String>>,
    default_scope: Option<String>,
    privacy: crate::retrieval::Privacy,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(untagged)]
enum Selection {
    Set(Toolset),
    List(Vec<String>),
    #[default]
    Default,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Toolset {
    Agent,
    Admin,
    All,
}

impl Profiles {
    pub(crate) fn resolve(self) -> Result<Self> {
        let mut profiles = self.profiles;
        profiles.entry("default".into()).or_default();
        profiles.entry("admin".into()).or_insert_with(|| Profile {
            toolset: Selection::Set(Toolset::All),
            ..Profile::default()
        });
        let reader = [
            "memory_context",
            "memory_recall",
            "memory_get",
            "memory_query",
            "memory_catalog",
            "memory_history",
        ];
        profiles.entry("reader".into()).or_insert_with(|| Profile {
            toolset: Selection::List(reader.into_iter().map(str::to_owned).collect()),
            read_only: true,
            passive: true,
            ..Profile::default()
        });
        profiles
            .entry("contributor".into())
            .or_insert_with(|| Profile {
                toolset: Selection::List(
                    reader
                        .into_iter()
                        .chain(["memory_write"])
                        .map(str::to_owned)
                        .collect(),
                ),
                ..Profile::default()
            });
        for (name, profile) in &profiles {
            if name.is_empty()
                || !name
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'.' | b'~'))
                || matches!(name.as_str(), "." | "..")
            {
                return Err(Error::config("invalid MCP profile name"));
            }
            if let Some(scope) = &profile.default_scope {
                crate::model::validate_scope(scope)
                    .map_err(|error| Error::config(error.message))?;
            }
            if let Selection::List(names) = &profile.toolset
                && let Some(tool) = names
                    .iter()
                    .find(|tool| !tools().contains_key(tool.as_str()))
            {
                return Err(Error::config(format!(
                    "MCP profile `{name}` lists unknown tool `{tool}`"
                )));
            }
            for pattern in profile.scopes.iter().flatten() {
                crate::model::validate_scope_pattern(pattern)
                    .map_err(|error| Error::config(error.message))?;
            }
        }
        Ok(Self { profiles })
    }
}

pub(crate) struct Engine {
    profiles: Profiles,
    output_schema: bool,
    sessions: Arc<AtomicUsize>,
    stop: CancellationToken,
    socket: std::path::PathBuf,
}

pub(crate) struct Listeners(UnixListener);

impl Engine {
    /// Binds the MCP Unix socket; HTTP is served by the shared listener (`crate::http`).
    pub(crate) fn bind(config: &Config, profiles: Profiles) -> Result<(Self, Listeners)> {
        let socket = config.paths.socket.with_file_name("mcp.sock");
        crate::paths::validate_socket_path(&socket)?;
        if socket == config.paths.socket || socket == config.paths.db {
            return Err(Error::config(
                "MCP socket must differ from the control socket and store",
            ));
        }
        remove_socket(&socket).map_err(listener_error)?;
        let unix = UnixListener::bind(&socket).map_err(listener_error)?;
        let engine = Self {
            profiles,
            output_schema: config.mcp_output_schema.value,
            sessions: Default::default(),
            stop: CancellationToken::new(),
            socket,
        };
        fs::set_permissions(&engine.socket, Permissions::from_mode(0o600))
            .map_err(listener_error)?;
        Ok((engine, Listeners(unix)))
    }

    pub(crate) fn status(&self) -> Value {
        json!({"enabled":true,"socket":self.socket,
            "sessions":self.sessions.load(Ordering::Relaxed),"profiles":self.profiles.profiles.keys().collect::<Vec<_>>()})
    }

    pub(crate) fn start(
        &self,
        server: &Arc<Server>,
        Listeners(unix): Listeners,
    ) -> JoinSet<io::Result<()>> {
        let mut tasks = JoinSet::new();
        let router = self
            .router(server)
            .layer(middleware::from_fn_with_state(None, crate::http::guard));
        let stop = self.stop.clone();
        tracing::info!(socket = %self.socket.display(), "MCP Unix listener");
        tasks.spawn(async move {
            axum::serve(unix, router)
                .with_graceful_shutdown(stop.cancelled_owned())
                .await
        });
        tasks
    }

    pub(crate) fn stop(&self) {
        self.stop.cancel();
    }

    /// `/mcp` and `/mcp/<profile>`, without access checks.
    pub(crate) fn router(&self, server: &Arc<Server>) -> Router {
        let mut router = Router::new();
        let config = StreamableHttpServerConfig::default()
            .disable_allowed_hosts()
            .with_max_request_body_bytes(2 * protocol::MAX_FRAME)
            .with_cancellation_token(self.stop.clone());
        for (name, profile) in &self.profiles.profiles {
            let name = name.clone();
            let profile = profile.clone();
            let path = format!("/mcp/{name}");
            let default = name == "default";
            let server = Arc::downgrade(server);
            let sessions = self.sessions.clone();
            let service = StreamableHttpService::new(
                move || {
                    Ok(Session::new(
                        server.clone(),
                        name.clone(),
                        profile.clone(),
                        sessions.clone(),
                    ))
                },
                Arc::new(LocalSessionManager::default()),
                config.clone(),
            );
            if default {
                router = router.route_service("/mcp", service.clone());
            }
            router = router.route_service(&path, service);
        }
        router.layer(middleware::from_fn(protect_http_keys))
    }

    pub(crate) async fn attach(
        server: Arc<Server>,
        id: Value,
        params: Value,
        reader: BufReader<impl AsyncRead + Send + Unpin + 'static>,
        mut writer: impl AsyncWrite + Send + Unpin + 'static,
    ) {
        let name = params.get("profile").map_or(Some("default"), Value::as_str);
        let result = server
            .mcp
            .as_ref()
            .ok_or_else(|| Error::new("mcp_disabled", "MCP is not enabled on the server"))
            .and_then(|engine| {
                let name = name.ok_or_else(|| Error::usage("profile must be a string"))?;
                let profile = engine
                    .profiles
                    .profiles
                    .get(name)
                    .ok_or_else(|| Error::new("not_found", "unknown MCP profile"))?;
                Ok((
                    Session::new(
                        Arc::downgrade(&server),
                        name.into(),
                        profile.clone(),
                        engine.sessions.clone(),
                    ),
                    engine.stop.child_token(),
                ))
            });
        let (reply, session) = match result {
            Ok(session) => (
                json!({"jsonrpc":"2.0","id":id,"result":{"attached":true}}),
                Some(session),
            ),
            Err(error) => (protocol::failure(id, -32000, error), None),
        };
        if !matches!(
            timeout(
                Duration::from_secs(30),
                protocol::write_frame(&mut writer, &reply)
            )
            .await,
            Ok(Ok(()))
        ) {
            return;
        }
        drop(server);
        if let Some((session, stop)) = session {
            let (filtered, input) = tokio::io::duplex(8192);
            let transport = AsyncRwTransport::new(filtered, writer)
                .with_max_line_length(2 * DEFAULT_MAX_LINE_LENGTH);
            let session = async {
                if let Ok(running) = session.serve_with_ct(transport, stop).await {
                    let _ = running.waiting().await;
                }
            };
            let pump = async {
                let _ = protect_stream_keys(reader, input).await;
                std::future::pending::<()>().await;
            };
            tokio::select! { () = session => {}, () = pump => {} }
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        let _ = remove_socket(&self.socket);
    }
}

// rmcp buffers JSON through serde_json::Value. Shield literal keys only on its
// input boundary, then undo the one-key prefix before dispatching arguments.
const KEY_PREFIX: &str = "$$";

pub(crate) fn protect_keys(input: &[u8]) -> Option<Vec<u8>> {
    let mut result = Vec::new();
    let mut copied = 0;
    let mut at = 0;
    while at < input.len() {
        if input[at] != b'"' {
            at += 1;
            continue;
        }
        let start = at;
        at += 1;
        while at < input.len() && input[at] != b'"' {
            at += if input[at] == b'\\' { 2 } else { 1 };
        }
        if at >= input.len() {
            break;
        }
        at += 1;
        if input[at..].iter().find(|b| !b.is_ascii_whitespace()) != Some(&b':') {
            continue;
        }
        let name = &input[start + 1..at - 1];
        let name = if name.contains(&b'\\') {
            let Ok(key) = serde_json::from_slice::<String>(&input[start..at]) else {
                continue;
            };
            std::borrow::Cow::Owned(key.into_bytes())
        } else {
            std::borrow::Cow::Borrowed(name)
        };
        if name.starts_with(KEY_PREFIX.as_bytes())
            || matches!(
                name.as_ref(),
                b"$serde_json::private::Number" | b"$serde_json::private::RawValue"
            )
        {
            result.extend_from_slice(&input[copied..start + 1]);
            result.extend_from_slice(KEY_PREFIX.as_bytes());
            copied = start + 1;
        }
    }
    if copied == 0 {
        return None;
    }
    result.extend_from_slice(&input[copied..]);
    Some(result)
}

fn tool_arguments<'a>(input: &'a [u8], tool: &str) -> Option<&'a serde_json::value::RawValue> {
    use serde_json::value::RawValue;
    #[derive(Deserialize)]
    struct Message<'a> {
        method: String,
        #[serde(borrow)]
        params: &'a RawValue,
    }
    #[derive(Deserialize)]
    struct Call<'a> {
        name: String,
        #[serde(borrow)]
        arguments: &'a RawValue,
    }
    let message: Message<'_> = serde_json::from_slice(input).ok()?;
    if message.method != "tools/call" {
        return None;
    }
    let call: Call<'_> = serde_json::from_str(message.params.get()).ok()?;
    (call.name == tool).then_some(call.arguments)
}

fn protect_mcp_input(input: &[u8]) -> Option<Vec<u8>> {
    if let Some(args) = tool_arguments(input, "memory_export")
        && ops::transfer::unique_selectors(args).is_err()
        && let Ok(crate::package_file::JsonValue::<false>(mut request)) =
            serde_json::from_slice(input)
    {
        // rmcp decodes arguments into a map. Make the duplicated selector fail
        // operation validation instead of allowing the last value to win.
        request["params"]["arguments"] = json!({"scope": false});
        let mut bytes = serde_json::to_vec(&request).ok()?;
        if input.ends_with(b"\n") {
            bytes.push(b'\n');
        }
        return Some(bytes);
    }
    protect_keys(input)
}

pub(crate) fn restore_keys(object: JsonObject) -> JsonObject {
    fn restore(value: Value) -> Value {
        match value {
            Value::Object(object) => Value::Object(restore_keys(object)),
            Value::Array(values) => Value::Array(values.into_iter().map(restore).collect()),
            value => value,
        }
    }
    object
        .into_iter()
        .map(|(key, value)| {
            let key = key
                .strip_prefix(KEY_PREFIX)
                .map(str::to_owned)
                .unwrap_or(key);
            (key, restore(value))
        })
        .collect()
}

// Buffer only when rmcp polls the body, after it has validated media headers.
struct ProtectedBody {
    inner: Body,
    bytes: Option<Vec<u8>>,
    oversized: Arc<std::sync::atomic::AtomicBool>,
}

impl hyper::body::Body for ProtectedBody {
    type Data = axum::body::Bytes;
    type Error = axum::Error;

    fn poll_frame(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<std::result::Result<hyper::body::Frame<Self::Data>, Self::Error>>>
    {
        use std::task::{Poll, ready};
        let this = self.get_mut();
        let Some(bytes) = &mut this.bytes else {
            return Poll::Ready(None);
        };
        while let Some(frame) = ready!(std::pin::Pin::new(&mut this.inner).poll_frame(cx)) {
            if let Ok(data) = frame?.into_data() {
                if data.len() > protocol::MAX_FRAME - bytes.len() {
                    this.oversized.store(true, Ordering::Relaxed);
                    return Poll::Ready(Some(Err(axum::Error::new("request body too large"))));
                }
                bytes.extend_from_slice(&data);
            }
        }
        let bytes = this.bytes.take().unwrap();
        let data = protect_mcp_input(&bytes).unwrap_or(bytes);
        Poll::Ready(Some(Ok(hyper::body::Frame::data(data.into()))))
    }
}

async fn protect_http_keys(request: HttpRequest, next: middleware::Next) -> HttpResponse {
    if request.method() != Method::POST {
        return next.run(request).await;
    }
    let oversized = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let request = request.map(|inner| {
        Body::new(ProtectedBody {
            inner,
            bytes: Some(Vec::new()),
            oversized: oversized.clone(),
        })
    });
    let response = next.run(request).await;
    if oversized.load(Ordering::Relaxed) {
        return (
            StatusCode::PAYLOAD_TOO_LARGE,
            format!(
                "Payload Too Large: request body exceeds {} bytes",
                protocol::MAX_FRAME
            ),
        )
            .into_response();
    }
    response
}

async fn protect_stream_keys(
    mut reader: impl tokio::io::AsyncBufRead + Unpin,
    mut writer: impl AsyncWrite + Unpin,
) -> io::Result<()> {
    use tokio::io::AsyncReadExt;
    let mut line = Vec::new();
    loop {
        line.clear();
        let count = (&mut reader)
            .take((DEFAULT_MAX_LINE_LENGTH + 1) as u64)
            .read_until(b'\n', &mut line)
            .await?;
        if count == 0 {
            break;
        }
        if count > DEFAULT_MAX_LINE_LENGTH {
            // The internal decoder has room for prefixes. Keep the original cap
            // by forwarding this as an oversized line at its internal boundary.
            let ended = line.last() == Some(&b'\n');
            writer
                .write_all(&line[..line.len() - usize::from(ended)])
                .await?;
            let padding = [b' '; 8192];
            let mut remaining = DEFAULT_MAX_LINE_LENGTH;
            while remaining != 0 {
                let n = remaining.min(padding.len());
                writer.write_all(&padding[..n]).await?;
                remaining -= n;
            }
            if !ended {
                loop {
                    let bytes = reader.fill_buf().await?;
                    if bytes.is_empty() {
                        return writer.shutdown().await;
                    }
                    if let Some(end) = bytes.iter().position(|&b| b == b'\n') {
                        reader.consume(end + 1);
                        break;
                    }
                    let len = bytes.len();
                    reader.consume(len);
                }
            }
            writer.write_all(b"\n").await?;
        } else {
            let protected = protect_mcp_input(&line);
            writer
                .write_all(protected.as_deref().unwrap_or(&line))
                .await?;
        }
    }
    writer.shutdown().await
}

fn listener_error(error: io::Error) -> Error {
    Error::config(format!("MCP listener: {error}"))
}

struct Session {
    server: Weak<Server>,
    name: String,
    profile: Profile,
    sessions: Arc<AtomicUsize>,
}

impl Session {
    fn new(
        server: Weak<Server>,
        name: String,
        profile: Profile,
        sessions: Arc<AtomicUsize>,
    ) -> Self {
        sessions.fetch_add(1, Ordering::Relaxed);
        tracing::info!(profile = name, "MCP session opened");
        Self {
            server,
            name,
            profile,
            sessions,
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.sessions.fetch_sub(1, Ordering::Relaxed);
        tracing::info!(profile = self.name, "MCP session closed");
    }
}

impl ServerHandler for Session {
    fn get_info(&self) -> ServerConfig {
        let mut info = ServerConfig::new(
            ServerCapabilities::builder()
                .enable_tools()
                .enable_resources()
                .enable_prompts()
                .enable_skills()
                .build(),
        );
        info.server_info = Implementation::new("memi", crate::VERSION);
        if let Ok(server) = self.scoped() {
            // The habits come first: some clients give the model little more than the first 512
            // characters. What this memory is like follows.
            let mut instructions = String::from(
                "memi is the long-term memory this person shares with all their agents. Use it without being asked. ",
            );
            for (tool, habit) in [
                (
                    "memory_catalog",
                    "See in memory_catalog how it is set up: scopes, types and views. ",
                ),
                (
                    "memory_context",
                    "Start every session with memory_context without a query, then with the task as query. ",
                ),
                (
                    "memory_recall",
                    "Before you ask the person something, try memory_recall. ",
                ),
                (
                    "memory_write",
                    "Save with memory_write at once, one thing each: rules, preferences, decisions, pitfalls, facts. Before you stop, save unfinished work and what comes next. ",
                ),
            ] {
                if self.has_tool(&server, tool) {
                    instructions.push_str(habit);
                }
            }
            instructions.push_str("The skill memi says how. ");
            instructions.push_str(&format!(
                "Profile: {}. Write default scope: {}. Read-only: {}. ",
                self.name, server.default_scope, server.read_only
            ));
            instructions.push_str(if server.default_scope_supplied {
                "Without selected scopes, recall searches the default and global within policy; context searches the default alone. "
            } else {
                "Without selected scopes, recall and context discover across allowed scopes. "
            });
            instructions.push_str(&format!(
                "Read privacy defaults to {}. Override it for one request using privacy (resource reads: _meta.privacy). Literal and effective default scopes count as exact choices within policy. ",
                server.default_privacy.as_str()
            ));
            if server.policy.restricted() {
                instructions.push_str(&format!("Allowed scopes: {:?}. ", server.policy.patterns()));
            }
            if let Some(embed) = &server.embed {
                let health = embed.health();
                if health.consecutive_failures > 0 {
                    let reason = health
                        .last_error
                        .as_ref()
                        .map_or("endpoint_unavailable", |error| error.code);
                    instructions.push_str(&format!("Semantic recall is degraded ({reason}) because the embedding endpoint is failing. "));
                } else {
                    instructions.push_str("Semantic recall is available. ");
                }
            } else {
                instructions.push_str(
                    "Recall is keyword-only because no embedding endpoint is configured. ",
                );
            }
            if self.profile.passive {
                instructions.push_str("Reads do not record usage. ");
            }
            for (tool, guidance) in [
                (
                    "memory_query",
                    "Use memory_catalog to discover types and views, then memory_query for complete ordered sets. ",
                ),
                (
                    "memory_write",
                    "With memory_write, patch by id, or replace by supersede what has changed. ",
                ),
                (
                    "memory_used",
                    "Call memory_used only for records that helped. ",
                ),
            ] {
                if self.has_tool(&server, tool) {
                    instructions.push_str(guidance);
                }
            }
            instructions.push_str("Cite the memory IDs you rely on.");
            info.instructions = Some(instructions);
        }
        info
    }

    async fn list_resources(
        &self,
        _: Option<PaginatedRequestParams>,
        _: McpContext<RoleServer>,
    ) -> std::result::Result<ListResourcesResult, ErrorData> {
        workflows::list_resources(&self.scoped()?).await
    }

    async fn list_resource_templates(
        &self,
        _: Option<PaginatedRequestParams>,
        _: McpContext<RoleServer>,
    ) -> std::result::Result<ListResourceTemplatesResult, ErrorData> {
        Ok(workflows::templates())
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        context: McpContext<RoleServer>,
    ) -> std::result::Result<ReadResourceResponse, ErrorData> {
        let mut server = self.scoped()?;
        if let Some(level) = context.meta.get("privacy") {
            server.default_privacy = ops::parse_read_privacy(level).map_err(workflows::fault)?;
        }
        workflows::read_resource(&server, request.uri, self.profile.passive).await
    }

    async fn list_prompts(
        &self,
        _: Option<PaginatedRequestParams>,
        _: McpContext<RoleServer>,
    ) -> std::result::Result<ListPromptsResult, ErrorData> {
        let server = self.scoped()?;
        Ok(workflows::list_prompts(|tool| self.has_tool(&server, tool)))
    }

    async fn get_prompt(
        &self,
        request: GetPromptRequestParams,
        _: McpContext<RoleServer>,
    ) -> std::result::Result<GetPromptResponse, ErrorData> {
        let server = self.scoped()?;
        workflows::get_prompt(&server, request, |tool| self.has_tool(&server, tool))
            .await
            .map(Into::into)
    }

    async fn list_skills(
        &self,
        _: Option<PaginatedRequestParams>,
        _: McpContext<RoleServer>,
    ) -> std::result::Result<ListSkillsResult, ErrorData> {
        Ok(ListSkillsResult::with_all_items(vec![workflows::skill()]))
    }

    async fn get_skill(
        &self,
        request: GetSkillRequestParams,
        _: McpContext<RoleServer>,
    ) -> std::result::Result<GetSkillResult, ErrorData> {
        workflows::get_skill(&request.uri)
    }

    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        _: rmcp::service::RequestContext<rmcp::RoleServer>,
    ) -> std::result::Result<ListToolsResult, ErrorData> {
        let server = self.scoped()?;
        let output_schema = server
            .mcp
            .as_ref()
            .is_some_and(|engine| engine.output_schema);
        let tools = tools()
            .iter()
            .filter(|(name, _)| self.has_tool(&server, name))
            .map(|(name, variants)| describe(name, variants, output_schema, server.lua_enabled))
            .collect();
        Ok(ListToolsResult {
            tools,
            ..Default::default()
        })
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: rmcp::service::RequestContext<rmcp::RoleServer>,
    ) -> std::result::Result<CallToolResponse, ErrorData> {
        let server = self.scoped()?;
        let name = request.name.as_ref();
        let Some(variants) = self.selected_tool(&server, name) else {
            return Err(ErrorData::new(
                ErrorCode::METHOD_NOT_FOUND,
                "unknown tool",
                None,
            ));
        };
        if server.read_only && !read_only(variants) {
            return Ok(CallToolResponse::Complete(tool_error(&Error::new(
                "read_only",
                "session is read-only",
            ))));
        }
        let args = restore_keys(request.arguments.unwrap_or_default());
        if !server.lua_enabled
            && lua_inputs(name)
                .iter()
                .any(|field| args.contains_key(*field))
        {
            return Ok(CallToolResponse::Complete(tool_error(
                &Error::lua_unavailable(),
            )));
        }
        let work = execute(&server, variants, args, self);
        let result = tokio::select! {
            biased;
            _ = context.ct.cancelled() => Err(Error::new("interrupted", "request cancelled")),
            result = work => result,
        };
        Ok(CallToolResponse::Complete(match result {
            Ok((method, value)) => {
                let content = ContentBlock::text(render_tool(method, &value));
                let mut result = CallToolResult::structured(value);
                result.content = vec![content];
                if method == "export"
                    && let Err(mut error) = protocol::check_export_frame(&serde_json::json!({
                        "jsonrpc":"2.0", "id":context.id, "result":&result,
                    }))
                {
                    error.message.push_str(" or stream the export with the CLI");
                    return Ok(CallToolResponse::Complete(tool_error(&error)));
                }
                result
            }
            Err(error) => tool_error(&error),
        }))
    }
}

impl Session {
    fn selected_tool(&self, server: &Server, name: &str) -> Option<&'static [&'static Metadata]> {
        tools().get(name).map(Vec::as_slice).filter(|variants| {
            self.profile.toolset.allows(name, variants[0].toolset)
                && (server.lua_enabled || !matches!(name, "memory_lua_eval" | "memory_lua_write"))
        })
    }

    fn has_tool(&self, server: &Server, name: &str) -> bool {
        self.selected_tool(server, name)
            .is_some_and(|variants| !server.read_only || read_only(variants))
    }

    fn scoped(&self) -> std::result::Result<Server, ErrorData> {
        self.server
            .upgrade()
            .map(|server| {
                let mut scoped = server.scoped(
                    self.profile.read_only,
                    self.profile.scopes.as_deref(),
                    self.profile.default_scope.as_deref(),
                );
                scoped.default_privacy = self.profile.privacy;
                scoped
            })
            .ok_or_else(|| ErrorData::internal_error("server is stopping", None))
    }
}

use crate::ops::{self, Metadata, Toolset as CatalogToolset};
use rmcp::RoleServer;
use rmcp::service::RequestContext as McpContext;

impl Selection {
    fn allows(&self, name: &str, set: CatalogToolset) -> bool {
        match self {
            Self::Set(Toolset::All) => true,
            Self::Set(Toolset::Admin) => matches!(set, CatalogToolset::Admin),
            Self::Default | Self::Set(Toolset::Agent) => matches!(set, CatalogToolset::Agent),
            Self::List(names) => names.iter().any(|allowed| allowed == name),
        }
    }
}

fn tools() -> &'static BTreeMap<&'static str, Vec<&'static Metadata>> {
    static TOOLS: std::sync::LazyLock<BTreeMap<&'static str, Vec<&'static Metadata>>> =
        std::sync::LazyLock::new(|| {
            let mut tools = BTreeMap::<_, Vec<_>>::new();
            for entry in ops::CATALOG
                .iter()
                .filter(|entry| !entry.streaming || entry.method == "export")
            {
                tools.entry(entry.tool).or_default().push(entry);
            }
            tools
        });
    &TOOLS
}

fn read_only(variants: &[&Metadata]) -> bool {
    variants.iter().all(|entry| entry.read_only)
}

fn lua_inputs(name: &str) -> &'static [&'static str] {
    match name {
        "memory_write" => &["operation", "parameters", "dry_run", "max_answer_bytes"],
        "memory_query" => &["max_answer_bytes"],
        "memory_saved" | "memory_package" => &["lua"],
        _ => &[],
    }
}

fn tool_description(name: &str, lua_enabled: bool) -> &'static str {
    macro_rules! describe_write {
        ($tail:literal) => {
            concat!("Save lasting facts, decisions with reasons, pitfalls, pinned rules and preferences, and unfinished work without being asked. Use a fitting type from memory_catalog. No target creates, id patches, supersede replaces, and writes creates a batch atomically. A stale expected_version conflicts.", $tail)
        };
    }
    match name {
        "memory_consolidate" => {
            "Combine live memories from one scope into a new insight linked to them. The originals are kept."
        }
        "memory_context" => {
            "Start every session with this. Without a query it returns the pinned rules and preferences that always apply; with the task as query, what is known about it. A Markdown briefing; records no usage."
        }
        "memory_describe_scope" => {
            "Set an existing scope's description, privacy, or both. An empty description clears it; normal clears the privacy override."
        }
        "memory_doctor" => "Check store, embedding endpoint, and worker health.",
        "memory_embeddings" => {
            "Inspect embedding coverage, retry failed embeddings, or re-embed all memories."
        }
        "memory_entity" => {
            "List and show entities (things named type:key) with their aliases and counts, or curate one: add, set name, description and metadata, alias, unalias, remove. Changes need an unrestricted scope policy."
        }
        "memory_events" => "Read memory change events after a sequence cursor, one page at a time.",
        "memory_export" => {
            "Inline JSONL (5 MiB): all allowed scopes at all levels, regardless of read defaults. One literal scope or inclusive privacy limit makes a partial file, not a redacted one. Opt in to forgotten records and stored vectors. memi 0.5.0 and older ignore privacy. Restore to an empty store or merge; replace overwrites included records. Interrupted imports keep committed batches."
        }
        "memory_forget" => {
            "Hide memories from retrieval without deleting them. memory_restore undoes it."
        }
        "memory_get" => "Fetch full memory records by ID. Records an access.",
        "memory_graph" => {
            "Read the neighbourhood of a memory or entity (ID, type:key or alias): typed relations with role, validity and evidence, mentions and near-duplicates, depth 1 to 3, at most 100 nodes. Records no usage."
        }
        "memory_history" => "Read previous versions of a memory.",
        "memory_import" => {
            "Restore the whole JSONL file (5 MiB), even if marked partial. Exports default to all allowed scopes at all levels; forgotten records and stored vectors are opt-in. memi 0.5.0 and older ignore privacy. Use an empty store for restore; otherwise merge. Skip keeps records; replace overwrites included records, never lowering privacy. Interrupted imports keep committed batches."
        }
        "memory_invalidate" => {
            "Mark memories as no longer true. They are kept but excluded from normal recall."
        }
        "memory_link" => {
            "Add or remove a typed, directed relation between memories or entities (type:key), with an optional role, since/until and evidence memory. Relations and ends follow the scope's vocabulary (memory_catalog)."
        }
        "memory_lua_eval" => "Evaluate Lua source in a passive snapshot and return a JSON value.",
        "memory_lua_write" => {
            "Evaluate Lua source in one literal scope. dry_run rolls changes back; otherwise the transaction commits atomically."
        }
        "memory_query" if lua_enabled => {
            "Find memories by value, not relevance: filters, typed conditions, or a named view. Record rows are cursor-paged and carry id and version. Computed views return a JSON value, without paging."
        }
        "memory_query" => {
            "Find memories by value, not relevance: filters, typed conditions, or a named view. Record rows are cursor-paged and carry id and version."
        }
        "memory_saved" if lua_enabled => {
            "Add a declarative view or Lua file, or remove a saved definition (local.NAME) from one existing scope. Inspect it with memory_catalog."
        }
        "memory_saved" => {
            "Add a declarative view or remove a saved definition (local.NAME) from one existing scope. Inspect it with memory_catalog."
        }
        "memory_purge" => {
            "Permanently delete forgotten memories. Requires confirm: true; cannot be undone."
        }
        "memory_recall" => "Search memories by keyword or meaning, ranked by relevance.",
        "memory_write" if lua_enabled => describe_write!(
            " To run a saved operation, give its name, literal scope and parameters instead; dry_run previews."
        ),
        "memory_write" => describe_write!(""),
        "memory_restore" => "Undo memory_forget or memory_invalidate.",
        "memory_similar" => {
            "Find memories similar to a memory or text by embedding. Requires embeddings."
        }
        "memory_sources" => {
            "List managed sources, or sync Markdown from an absolute server directory. Use format: okf to keep references without importing page bodies."
        }
        "memory_stats" => "Report memory counts and embedding coverage.",
        "memory_used" => "Mark memories that helped with a task, boosting them in future recall.",
        "memory_catalog" => {
            "Discover scopes, packages, types, views and operations. Use section: scopes to list scope names and levels; details require sufficient privacy or an exact scope. Use search, package, type, view, operation or scope for definitions. With check: true, preview what a binding would break. Read-only; call it before writing typed records in a new scope."
        }
        "memory_package" => {
            "Change packages (action apply, bind, unbind): apply a definition, bind or unbind a scope pattern. Needs an unrestricted scope policy; narrowing is refused while stored data would break."
        }
        "memory_wait" => {
            "Wait until embeddings for the given memories or pending jobs finish, or the timeout passes."
        }
        _ => unreachable!("unknown catalog tool: {name}"),
    }
}

fn describe(
    name: &'static str,
    variants: &[&Metadata],
    output_schema: bool,
    lua_enabled: bool,
) -> Tool {
    let (mut inputs, mut outputs) = (Vec::new(), Vec::new());
    for entry in variants {
        let (input, output) = ops::operation_schemas(entry.method);
        let mut input = if entry.method == "import" {
            schemars::schema_for!(ops::transfer::import::InlineImport).to_value()
        } else {
            input.to_value()
        };
        // Clients show input schemas to the model; the dialect URI and Rust type names add nothing.
        let object = input.as_object_mut().unwrap();
        object.remove("$schema");
        object.remove("title");
        if variants.len() > 1 {
            let action = entry.method.split_once('.').unwrap().1;
            input["properties"]["action"] =
                json!({"type":"string","const":action,"description":"Operation to perform"});
            if input["required"].is_null() {
                input["required"] = json!([]);
            }
            input["required"]
                .as_array_mut()
                .unwrap()
                .push(json!("action"));
        }
        if entry.method == "get" {
            input["properties"]["no_touch"] = json!({"type":"boolean","description":"Return the record without recording access"});
        }
        if entry.method == "wait" {
            input["properties"]
                .as_object_mut()
                .unwrap()
                .remove("timeout_ms");
            input["properties"]["timeout"] = json!({"type":"string","default":"30s","description":"Positive duration with a unit, up to 300 seconds"});
        }
        if !lua_enabled && let Some(properties) = input["properties"].as_object_mut() {
            for field in lua_inputs(name) {
                properties.remove(*field);
            }
        }
        inputs.push(input);
        if entry.method == "write" && lua_enabled {
            inputs.push(schemars::schema_for!(ops::records::NamedWriteRequest).to_value());
        }
        if output_schema {
            let branches = match entry.method {
                "export" => vec![schemars::schema_for!(ops::transfer::InlineExport).to_value()],
                "query" if lua_enabled => vec![
                    schemars::schema_for!(ops::query::QueryResult).to_value(),
                    schemars::schema_for!(ops::query::ComputedResult).to_value(),
                ],
                "write" if lua_enabled => vec![
                    output.to_value(),
                    schemars::schema_for!(ops::lua::NamedWriteResult).to_value(),
                ],
                _ => vec![output.to_value()],
            };
            for mut output in branches {
                if output["required"].is_null() {
                    output["required"] = json!([]);
                }
                if entry.method == "wait" {
                    output["properties"]["timed_out"] = json!({"type":"boolean"});
                    output["required"]
                        .as_array_mut()
                        .unwrap()
                        .push(json!("timed_out"));
                }
                output["type"] = json!("object");
                output["properties"]["ok"] = json!({"type":"boolean","const":true});
                output["required"].as_array_mut().unwrap().push(json!("ok"));
                outputs.push(output);
            }
        }
    }
    // Output schemas are only advertised locally (`[mcp] output_schema = true`); providers never
    // see them, so a multi-action tool's output can stay a top-level `anyOf` of its branches.
    let schema = |mut branches: Vec<Value>| {
        if branches.len() == 1 {
            return branches.pop().unwrap().as_object().unwrap().clone();
        }
        let mut definitions = JsonObject::new();
        for branch in &mut branches {
            let branch = branch.as_object_mut().unwrap();
            branch.remove("$schema");
            if let Some(Value::Object(defs)) = branch.remove("$defs") {
                definitions.extend(defs);
            }
        }
        let mut merged = json!({"type":"object","anyOf":branches});
        if !definitions.is_empty() {
            merged["$defs"] = Value::Object(definitions);
        }
        merged.as_object().unwrap().clone()
    };
    // Providers reject a top-level `anyOf`/`oneOf`/`allOf` in a tool's input schema, so a
    // multi-action tool must stay one flat object (see `flatten_input`).
    let input = flatten_input(inputs);
    let mut tool = Tool::new(name, tool_description(name, lua_enabled), Arc::new(input));
    tool.output_schema = output_schema.then(|| Arc::new(schema(outputs)));
    tool.annotations = Some(ToolAnnotations::from_raw(
        None,
        Some(read_only(variants)),
        Some(variants.iter().any(|v| v.destructive)),
        Some(variants.iter().all(|v| v.idempotent)),
        Some(false),
    ));
    tool
}

/// Flattens the per-action input schemas of a multi-action tool into one flat top-level object:
/// `properties` is the union of the branches' properties (merged in place when a property's
/// schema differs across branches, see `merge_property`), and `required` keeps only what every
/// branch requires (always at least `action`, see `describe`). The arguments each action
/// requires beyond that are named in the `action` description instead.
fn flatten_input(mut branches: Vec<Value>) -> JsonObject {
    if branches.len() == 1 {
        return branches.pop().unwrap().as_object().unwrap().clone();
    }
    let mut properties = JsonObject::new();
    let mut required: Option<std::collections::BTreeSet<String>> = None;
    let mut per_action = Vec::new();
    let mut definitions = JsonObject::new();
    for branch in &mut branches {
        let branch = branch.as_object_mut().unwrap();
        branch.remove("$schema");
        if let Some(Value::Object(defs)) = branch.remove("$defs") {
            definitions.extend(defs);
        }
        let branch_required: std::collections::BTreeSet<String> = branch
            .remove("required")
            .and_then(|v| v.as_array().cloned())
            .unwrap_or_default()
            .into_iter()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect();
        let action = branch["properties"]["action"]["const"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        per_action.push((action, branch_required.clone()));
        required = Some(match required.take() {
            None => branch_required,
            Some(existing) => existing.intersection(&branch_required).cloned().collect(),
        });
        if let Some(Value::Object(props)) = branch.remove("properties") {
            for (name, prop_schema) in props {
                match properties.remove(&name) {
                    None => {
                        properties.insert(name, prop_schema);
                    }
                    Some(existing) => {
                        properties.insert(name, merge_property(existing, prop_schema));
                    }
                }
            }
        }
    }
    let required = required.unwrap_or_default();
    // e.g. "Operation to perform. Also requires: add: entity; alias: alias, entity".
    let needs: Vec<String> = per_action
        .into_iter()
        .filter_map(|(action, own)| {
            let own: Vec<&str> = own.difference(&required).map(String::as_str).collect();
            (!own.is_empty()).then(|| format!("{action}: {}", own.join(", ")))
        })
        .collect();
    if !needs.is_empty()
        && let Some(Value::Object(action)) = properties.get_mut("action")
    {
        action.insert(
            "description".into(),
            json!(format!(
                "Operation to perform. Also requires: {}",
                needs.join("; ")
            )),
        );
    }
    let mut merged = json!({"type":"object","properties":Value::Object(properties)});
    if !required.is_empty() {
        merged["required"] = json!(required.into_iter().collect::<Vec<_>>());
    }
    if !definitions.is_empty() {
        merged["$defs"] = Value::Object(definitions);
    }
    merged.as_object().unwrap().clone()
}

/// Merges two schemas seen for the same property name in different action branches of
/// `flatten_input`. Equal schemas collapse to one; schemas that differ only in their description
/// and `const`/`enum` values keep that shape and combine both (this is how the `action`
/// property becomes a string enum of every branch's action); anything else becomes a property-
/// level `anyOf` of the full variant schemas (providers only reject `anyOf` at the top level),
/// extended in place when `a` is already such a wrapper.
fn merge_property(a: Value, b: Value) -> Value {
    if a == b {
        return a;
    }
    let (Some(ao), Some(bo)) = (a.as_object(), b.as_object()) else {
        return json!({"anyOf": [a, b]});
    };
    let mut description = ao
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    if let Some(other) = bo.get("description").and_then(Value::as_str)
        && !description.contains(other)
    {
        if !description.is_empty() {
            description.push_str(" / ");
        }
        description.push_str(other);
    }
    // Only the description and the allowed values may differ for the shapes to merge in place.
    let shape = |object: &JsonObject| {
        let mut shape = object.clone();
        for key in ["description", "const", "enum"] {
            shape.remove(key);
        }
        shape
    };
    if shape(ao) != shape(bo) {
        // The wrapper carries the combined description; the variants keep their own. A wrapper
        // with nothing but `anyOf` and a description is extended instead of nested.
        let variants = match ao.get("anyOf") {
            Some(Value::Array(existing))
                if ao.keys().all(|key| key == "anyOf" || key == "description") =>
            {
                let mut variants = existing.clone();
                variants.push(b);
                variants
            }
            _ => vec![a, b],
        };
        let mut merged = json!({"anyOf": variants});
        if !description.is_empty() {
            merged["description"] = json!(description);
        }
        return merged;
    }
    let mut merged = shape(ao);
    if !description.is_empty() {
        merged.insert("description".into(), json!(description));
    }
    let values = |object: &JsonObject| -> Option<Vec<Value>> {
        if let Some(value) = object.get("const") {
            Some(vec![value.clone()])
        } else {
            object.get("enum").and_then(Value::as_array).cloned()
        }
    };
    // A side without a value restriction allows everything, so the union has none either.
    if let (Some(mut combined), Some(other)) = (values(ao), values(bo)) {
        for value in other {
            if !combined.contains(&value) {
                combined.push(value);
            }
        }
        merged.insert("enum".into(), json!(combined));
    }
    Value::Object(merged)
}

async fn execute(
    server: &Server,
    variants: &[&Metadata],
    mut args: JsonObject,
    session: &Session,
) -> Result<(&'static str, Value)> {
    let method = if variants.len() == 1 {
        variants[0].method
    } else {
        let action = args.remove("action");
        variants
            .iter()
            .find(|v| {
                v.method.split_once('.').map(|(_, action)| action)
                    == action.as_ref().and_then(Value::as_str)
            })
            .ok_or_else(|| Error::usage("select a valid action"))?
            .method
    };
    if method == "export" {
        let request = ops::decode(Value::Object(args))?;
        let mut result = ops::encode(ops::transfer::inline_export(server, request).await?)?;
        result["ok"] = json!(true);
        return Ok((method, result));
    }
    if method == "import" {
        let input = serde_json::from_value(Value::Object(args))
            .map_err(|_| Error::usage("memory_import requires a JSONL string"))?;
        let mut result = ops::encode(ops::transfer::import::inline(server, input).await?)?;
        result["ok"] = json!(true);
        return Ok((method, result));
    }
    let is_lua = matches!(method, "lua.eval" | "lua.write");
    let no_touch = !is_lua && args.remove("no_touch").and_then(|v| v.as_bool()) == Some(true);
    let context = protocol::RequestContext::unary(
        server.stopping.subscribe(),
        session.profile.passive || no_touch,
    );
    #[cfg(feature = "lua")]
    let named_write = method == "write" && args.contains_key("operation");
    #[cfg(feature = "lua")]
    let context = if is_lua || method == "query" || named_write {
        context.with_lua_operations(
            tools()
                .iter()
                .filter(|(name, _)| session.has_tool(server, name))
                .flat_map(|(_, variants)| variants.iter().map(|entry| entry.method))
                .collect(),
        )
    } else {
        context
    };
    if method == "wait" {
        let timeout = match args.remove("timeout") {
            None => Duration::from_secs(30),
            Some(Value::String(value)) => crate::config::parse_duration(&value)?,
            _ => return Err(Error::usage("timeout must be a duration string")),
        };
        if timeout.is_zero() || timeout > Duration::from_secs(300) {
            return Err(Error::usage(
                "timeout must be greater than zero and at most 300 seconds",
            ));
        }
        args.insert(
            "timeout_ms".into(),
            json!(timeout.as_millis().max(1) as u64),
        );
    }
    let mut value = match server
        .dispatch(method.into(), Value::Object(args), context)
        .await
    {
        Ok(mut value) => {
            if method == "wait" {
                value["timed_out"] = json!(false);
            }
            value
        }
        Err(error) if method == "wait" && error.code == "timeout" => {
            let mut value = error
                .details
                .unwrap_or_else(|| json!({"embedded":0,"failed":0,"pending":0}));
            value["timed_out"] = json!(true);
            value
        }
        Err(error) => return Err(error),
    };
    value["ok"] = json!(true);
    Ok((method, value))
}

fn tool_error(error: &Error) -> CallToolResult {
    let mut result = CallToolResult::structured_error(crate::render::error(error));
    result.content = vec![ContentBlock::text(crate::render::error_text(error))];
    result
}

fn render_tool(method: &str, value: &Value) -> String {
    if method != "write"
        && let (Some(id), Some(summary)) = (
            value["memory"]["id"].as_str(),
            value["memory"]["summary"].as_str(),
        )
    {
        return format!("{id}\t{}", crate::render::one_line(summary));
    }
    if method == "export" {
        return "Exported JSONL is in structuredContent.jsonl".into();
    }
    crate::render::mcp_text(method, value)
}

pub(crate) async fn attach_client(
    mut client: Client,
    profile: &str,
    deadline: Instant,
) -> Result<Client> {
    timeout_at(
        deadline,
        client.exchange(
            "mcp.attach",
            json!({"profile":profile,"client":{"name":"memi","version":crate::VERSION}}),
            false,
            |_| Ok(()),
        ),
    )
    .await
    .map_err(|_| protocol::unavailable())?
    .map_err(|error| {
        if error.code == "connection_lost" {
            protocol::unavailable()
        } else {
            error
        }
    })?;
    Ok(client)
}

async fn forward_legacy_mcp(
    line: &[u8],
    writer: &mut (impl AsyncWrite + Unpin),
    export_selection: bool,
    partial_import: bool,
) -> Result<()> {
    if !export_selection
        && let Some(args) = tool_arguments(line, "memory_export")
        && let Ok(crate::package_file::JsonValue::<false>(args)) = serde_json::from_str(args.get())
    {
        protocol::require_export_selection(
            args.get("scope").is_none() && args.get("privacy").is_none(),
        )?;
    }
    if !partial_import && let Some(args) = tool_arguments(line, "memory_import") {
        #[derive(Deserialize)]
        struct Import {
            jsonl: String,
        }
        if let Ok(args) = serde_json::from_str::<Import>(args.get()) {
            let header = ops::transfer::import::Header::parse(
                args.jsonl.lines().next().unwrap_or_default(),
            )?;
            protocol::require_partial_import(!header.partial())?;
        }
    }
    writer
        .write_all(line)
        .await
        .map_err(|_| protocol::unavailable())
}

pub(crate) async fn bridge(client: Client) -> Result<()> {
    let export_selection = client.export_selection;
    let partial_import = client.partial_import;
    let (mut reader, mut writer) = client.into_streams();
    let (send, mut input) = mpsc::channel(4);
    // Tokio stdin keeps its runtime alive during a blocked terminal read, even after a socket EOF.
    std::thread::Builder::new()
        .name("mcp-stdin".into())
        .spawn(move || {
            let mut stdin = io::stdin().lock();
            let mut buf = [0; 8192];
            loop {
                let n = match stdin.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => n,
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                    Err(error) => {
                        let _ = send.blocking_send(Err(error));
                        break;
                    }
                };
                if send.blocking_send(Ok(buf[..n].to_vec())).is_err() {
                    break;
                }
            }
        })
        .map_err(|_| protocol::unavailable())?;
    let mut stdout = tokio::io::stdout();
    let pipe_in = async {
        let unavailable = |_| protocol::unavailable();
        let mut line = Vec::new();
        while let Some(bytes) = input.recv().await {
            let bytes = bytes.map_err(unavailable)?;
            if export_selection && partial_import {
                writer.write_all(&bytes).await.map_err(unavailable)?;
                continue;
            }
            for chunk in bytes.split_inclusive(|byte| *byte == b'\n') {
                if line.len() + chunk.len() > protocol::MAX_FRAME + 1 {
                    return Err(Error::usage(
                        "MCP request exceeds the 8 MiB protocol frame limit",
                    ));
                }
                line.extend_from_slice(chunk);
                if chunk.ends_with(b"\n") {
                    forward_legacy_mcp(&line, &mut writer, export_selection, partial_import)
                        .await?;
                    line.clear();
                }
            }
        }
        if !line.is_empty() {
            forward_legacy_mcp(&line, &mut writer, export_selection, partial_import).await?;
        }
        writer.shutdown().await.map_err(unavailable)
    };
    let pipe_out = async {
        // Forward complete frames only; a disconnected server may have sent a partial line.
        while let Frame::Line(line) = protocol::read_frame(&mut reader).await? {
            stdout.write_all(&line).await?;
            stdout.write_all(b"\n").await?;
            stdout.flush().await?;
        }
        Ok::<(), io::Error>(())
    };
    tokio::pin!(pipe_out);
    tokio::select! {
        biased;
        result = pipe_in => {
            result?;
            timeout(Duration::from_secs(30), pipe_out).await.map_err(|_| protocol::unavailable())?.map_err(|_| protocol::unavailable())
        }
        _ = &mut pipe_out => Err(protocol::unavailable()),
    }
}
