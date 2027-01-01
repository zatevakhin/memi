mod support;

use std::{fs, os::unix::fs::PermissionsExt, process::Stdio, time::Duration};

use rmcp::{
    RoleClient, ServiceExt,
    model::*,
    service::RunningService,
    transport::{
        StreamableHttpClientTransport, async_rw::AsyncRwTransport,
        streamable_http_client::StreamableHttpClientTransportConfig,
    },
};
use serde_json::{Value, json};
use support::server::{TestHome, TestServer, ok};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::{Child, Command},
    time::timeout,
};

const BOUND: Duration = Duration::from_secs(8);
type Client = RunningService<RoleClient, ()>;

fn unix_path(home: &TestHome) -> std::path::PathBuf {
    home.socket().with_file_name("mcp.sock")
}

async fn unix(home: &TestHome, path: &str) -> Client {
    let transport = StreamableHttpClientTransport::from_unix_socket(
        unix_path(home).to_str().unwrap(),
        format!("http://localhost{path}"),
    );
    timeout(BOUND, ().serve(transport)).await.unwrap().unwrap()
}

async fn tcp(address: &str, path: &str, token: Option<&str>) -> Client {
    let config = StreamableHttpClientTransportConfig::with_uri(format!("http://{address}{path}"));
    let config = if let Some(token) = token {
        config.auth_header(token)
    } else {
        config
    };
    let transport = StreamableHttpClientTransport::with_client(http(), config);
    timeout(BOUND, ().serve(transport)).await.unwrap().unwrap()
}

fn http() -> reqwest::Client {
    reqwest::Client::builder()
        .tls_certs_only([]) // Tests use plain HTTP; the Nix sandbox has no CA certificates.
        .no_proxy()
        .timeout(BOUND)
        .build()
        .unwrap()
}

fn bridge(home: &TestHome, args: &[&str]) -> Child {
    Command::from(home.command(args))
        .kill_on_drop(true)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
}

async fn stdio(child: &mut Child) -> Client {
    let transport =
        AsyncRwTransport::new(child.stdout.take().unwrap(), child.stdin.take().unwrap());
    timeout(BOUND, ().serve(transport)).await.unwrap().unwrap()
}

async fn tools(client: &Client) -> Vec<Tool> {
    timeout(BOUND, client.list_all_tools())
        .await
        .unwrap()
        .unwrap()
}

async fn call(client: &Client, name: &str, args: Value) -> CallToolResult {
    assert!(args.is_object());
    let params = CallToolRequestParams::new(name.to_owned())
        .with_arguments(args.as_object().unwrap().clone());
    timeout(BOUND, client.call_tool(params))
        .await
        .unwrap()
        .unwrap()
}

async fn cancel(client: Client) {
    timeout(BOUND, client.cancel()).await.unwrap().unwrap();
}

fn address(server: &TestServer) -> String {
    server.ok(&["server", "status"])["http"]["address"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[test]
fn mcp_disabled() {
    let server = TestServer::start(TestHome::new(), &["--mcp=false"], &[]);
    let output = server.run(&["mcp"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    assert_eq!(
        serde_json::from_slice::<Value>(&output.stderr).unwrap()["error"]["code"],
        "mcp_disabled"
    );
    assert!(!unix_path(&server.home).exists());
}

#[tokio::test]
async fn shared_store() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    let client = unix(&server.home, "/mcp").await;
    let result = call(
        &client,
        "memory_write",
        json!({"text":"ultramarine seagull"}),
    )
    .await
    .structured_content
    .unwrap();
    let recalled = server.ok(&["recall", "ultramarine"]);
    assert_eq!(recalled["results"][0]["id"], result["memory"]["id"]);
    cancel(client).await;
}

#[tokio::test]
async fn client_over_the_socket() {
    let home = TestHome::new();
    fs::write(home.path().join("config.toml"), "[server]\nmcp = true\n").unwrap();
    let server = TestServer::start(home, &[], &[]);
    assert_eq!(
        fs::metadata(unix_path(&server.home))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o600
    );
    let client = unix(&server.home, "/mcp").await;
    assert_eq!(tools(&client).await.len(), 7);
    cancel(client).await;
}

#[tokio::test]
async fn unknown_profile() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    let http = reqwest::Client::builder()
        .tls_certs_only([])
        .unix_socket(unix_path(&server.home))
        .timeout(BOUND)
        .build()
        .unwrap();
    let response = http.post("http://localhost/mcp/nope").send().await.unwrap();
    assert_eq!(response.status(), 404);
    assert_eq!(server.ok(&["server", "status"])["mcp"]["sessions"], 0);
}

#[tokio::test]
async fn clean_stdout() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    let mut child = bridge(&server.home, &["mcp"]);
    let (mut output, input) = (child.stdout.take().unwrap(), child.stdin.take().unwrap());
    let (mut relay, client_side) = tokio::io::duplex(16 * 1024);
    let checked = tokio::spawn(async move {
        let mut lines = BufReader::new(&mut output).lines();
        while let Some(line) = lines.next_line().await.unwrap() {
            assert_eq!(
                serde_json::from_str::<Value>(&line).unwrap()["jsonrpc"],
                "2.0"
            );
            if relay.write_all(line.as_bytes()).await.is_err()
                || relay.write_all(b"\n").await.is_err()
            {
                break;
            }
        }
    });
    let client = timeout(BOUND, ().serve(AsyncRwTransport::new(client_side, input)))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(tools(&client).await.len(), 7);
    let result = call(&client, "memory_write", json!({"text":"from the bridge"})).await;
    assert_eq!(
        result.structured_content.unwrap()["memory"]["text"],
        "from the bridge"
    );
    cancel(client).await;
    assert!(
        timeout(BOUND, child.wait())
            .await
            .unwrap()
            .unwrap()
            .success()
    );
    timeout(BOUND, checked).await.unwrap().unwrap();
}

#[tokio::test]
async fn server_goes_away() {
    let mut server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    let mut child = bridge(&server.home, &["mcp"]);
    let client = stdio(&mut child).await;
    assert_eq!(tools(&client).await.len(), 7);
    assert!(server.stop().success());
    assert_eq!(
        timeout(BOUND, child.wait()).await.unwrap().unwrap().code(),
        Some(2)
    );
    let mut stderr = Vec::new();
    timeout(BOUND, child.stderr.take().unwrap().read_to_end(&mut stderr))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&stderr).unwrap()["error"]["code"],
        "daemon_unavailable"
    );
    drop(client);
    assert!(!unix_path(&server.home).exists());
}

#[tokio::test]
async fn bridge_with_opt_in_start() {
    let home = TestHome::new();
    std::fs::write(home.path().join("config.toml"), "[server]\nmcp = false\n").unwrap();
    let mut child = bridge(&home, &["mcp", "--start-server"]);
    let client = stdio(&mut child).await;
    assert_eq!(tools(&client).await.len(), 7);
    assert_eq!(ok(&home.run(&["server", "status"]))["mcp"]["enabled"], true);
    cancel(client).await;
    assert!(
        timeout(BOUND, child.wait())
            .await
            .unwrap()
            .unwrap()
            .success()
    );
    let restarted = ok(&home.run(&["server", "restart"]));
    assert_eq!(restarted["status"]["mcp"]["enabled"], false);
}

#[tokio::test]
async fn loopback_listener_without_a_token() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    let address = address(&server);
    assert!(address.starts_with("127.0.0.1:"));
    let client = tcp(&address, "/mcp", None).await;
    assert_eq!(tools(&client).await.len(), 7);
    cancel(client).await;
}

#[tokio::test]
async fn host_from_the_environment() {
    let server = TestServer::start(
        TestHome::new(),
        &["--mcp"],
        &[("MEMI_HTTP_HOST", "0.0.0.0")],
    );
    let address = address(&server);
    assert!(address.starts_with("0.0.0.0:"));
    let client = tcp(&address.replacen("0.0.0.0", "127.0.0.1", 1), "/mcp", None).await;
    assert_eq!(tools(&client).await.len(), 7);
    cancel(client).await;
}

#[tokio::test]
async fn token_required_when_set() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[("MEMI_MCP_TOKEN", "s3cret")]);
    let address = address(&server);
    for credential in [None, Some("wrong")] {
        for method in [
            reqwest::Method::POST,
            reqwest::Method::GET,
            reqwest::Method::DELETE,
        ] {
            let request = http().request(method, format!("http://{address}/mcp"));
            let request = if let Some(credential) = credential {
                request.bearer_auth(credential)
            } else {
                request
            };
            let reply = request.send().await.unwrap();
            assert_eq!(reply.status(), 401);
            assert_eq!(reply.headers()["www-authenticate"], "Bearer");
        }
    }
    let client = tcp(&address, "/mcp/admin", Some("s3cret")).await;
    assert!(
        tools(&client)
            .await
            .iter()
            .any(|tool| tool.name == "memory_purge")
    );
    cancel(client).await;
    let client = unix(&server.home, "/mcp").await;
    cancel(client).await;
}

#[tokio::test]
async fn token_stays_secret() {
    let server = TestServer::start(
        TestHome::new(),
        &["--mcp"],
        &[("MEMI_LOG", "debug"), ("MEMI_MCP_TOKEN", "s3cret")],
    );
    let client = tcp(&address(&server), "/mcp", Some("s3cret")).await;
    tools(&client).await;
    cancel(client).await;
    assert_eq!(server.ok(&["server", "status"])["mcp"]["token"], true);
    for output in [
        server.ok(&["config", "show"]).to_string(),
        server.ok(&["server", "status"]).to_string(),
        server.stderr(),
        server.stdout(),
    ] {
        assert!(!output.contains("s3cret"));
    }
}

#[tokio::test]
async fn browser_origin_refused() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    let url = format!("http://{}/mcp", address(&server));
    let response = http()
        .post(url)
        .header("Origin", "https://evil.example")
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 403);
    assert_eq!(server.ok(&["server", "status"])["mcp"]["sessions"], 0);
}

fn with_config(config: &str) -> TestServer {
    let home = TestHome::new();
    fs::write(home.path().join("config.toml"), config).unwrap();
    TestServer::start(home, &["--mcp"], &[])
}

#[tokio::test]
async fn mcp_media_headers_precede_body_limit() {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

    let server = with_config("");
    let addr = address(&server);
    let size = memi::protocol::MAX_FRAME + 1;
    for (accept, content, status) in [
        ("application/json", "application/json", 406),
        ("application/json, text/event-stream", "text/plain", 415),
    ] {
        let mut socket = tokio::net::TcpStream::connect(&addr).await.unwrap();
        let headers = format!(
            "POST /mcp/admin HTTP/1.1\r\nHost: {addr}\r\nAccept: {accept}\r\nContent-Type: {content}\r\nContent-Length: {size}\r\nExpect: 100-continue\r\n\r\n"
        );
        socket.write_all(headers.as_bytes()).await.unwrap();
        let mut line = String::new();
        timeout(BOUND, BufReader::new(socket).read_line(&mut line))
            .await
            .unwrap()
            .unwrap();
        assert!(line.starts_with(&format!("HTTP/1.1 {status} ")), "{line}");
    }
    let response = http()
        .post(format!("http://{addr}/mcp/admin"))
        .header("accept", "application/json, text/event-stream")
        .header("content-type", "application/json")
        .body(vec![b' '; size])
        .send()
        .await
        .unwrap();
    assert_eq!(response.status().as_u16(), 413);
}

async fn tool_fault(client: &Client, name: &str, args: Value, code: &str) {
    let reply = call(client, name, args).await;
    assert_eq!(reply.is_error, Some(true), "{reply:?}");
    assert_eq!(reply.structured_content.unwrap()["error"]["code"], code);
}

async fn unknown_lua_tool(client: &Client, name: &str, args: Value) {
    let error = timeout(
        BOUND,
        client.call_tool(
            CallToolRequestParams::new(name.to_owned())
                .with_arguments(args.as_object().unwrap().clone()),
        ),
    )
    .await
    .unwrap()
    .unwrap_err();
    assert!(matches!(error, rmcp::ServiceError::McpError(error)
        if error.code == rmcp::model::ErrorCode::METHOD_NOT_FOUND));
}

#[tokio::test]
async fn lua_disabled_is_hidden_and_not_callable() {
    // Exercise missing build support independently of the server switch.
    let enabled = if cfg!(feature = "lua") {
        "false"
    } else {
        "true"
    };
    let server = with_config(&format!("[lua]\nenabled = {enabled}\n"));
    let client = unix(&server.home, "/mcp/admin").await;
    let listed = tools(&client).await;
    for (name, args) in [
        ("memory_lua_eval", json!({"lua":"return true"})),
        (
            "memory_lua_write",
            json!({"lua":"return true","scopes":["test"],"dry_run":true}),
        ),
    ] {
        assert!(!listed.iter().any(|tool| tool.name == name));
        unknown_lua_tool(&client, name, args).await;
    }
    for (name, args) in [
        (
            "memory_write",
            json!({"scope":"test","operation":"local.write","parameters":{},"dry_run":true,"max_answer_bytes":20000}),
        ),
        (
            "memory_query",
            json!({"view":"local.read","max_answer_bytes":20000}),
        ),
        (
            "memory_saved",
            json!({"action":"add","scope":"test","lua":"return {}"}),
        ),
        (
            "memory_package",
            json!({"action":"apply","lua":["return {}"]}),
        ),
    ] {
        let tool = listed.iter().find(|tool| tool.name == name).unwrap();
        for field in [
            "operation",
            "parameters",
            "dry_run",
            "lua",
            "max_answer_bytes",
        ] {
            if args.get(field).is_some() {
                assert!(
                    tool.input_schema["properties"].get(field).is_none(),
                    "{name}: {field}"
                );
            }
        }
        tool_fault(&client, name, args, "lua_unavailable").await;
    }
    for key in ["lua_file", "operations"] {
        tool_fault(
            &client,
            "memory_package",
            json!({"action":"apply","definition":{"name":"demo","description":"Demo"},key:"x.lua"}),
            "invalid_argument",
        )
        .await;
    }
    cancel(client).await;
}

#[cfg(feature = "lua")]
#[tokio::test]
async fn lua_execution_is_separately_selected() {
    let server =
        with_config("[lua]\nenabled = true\n[mcp.profiles.eval]\ntoolset = ['memory_lua_eval']\n");
    for (path, count) in [("/mcp", 7), ("/mcp/reader", 6), ("/mcp/contributor", 7)] {
        let client = unix(&server.home, path).await;
        let listed = tools(&client).await;
        assert_eq!(listed.len(), count);
        assert!(
            !listed
                .iter()
                .any(|tool| tool.name.starts_with("memory_lua_"))
        );
        unknown_lua_tool(&client, "memory_lua_eval", json!({"lua":"return true"})).await;
        cancel(client).await;
    }
    let admin = unix(&server.home, "/mcp/admin").await;
    let listed = tools(&admin).await;
    for (name, read_only) in [("memory_lua_eval", true), ("memory_lua_write", false)] {
        let tool = listed.iter().find(|tool| tool.name == name).unwrap();
        let annotations = tool.annotations.as_ref().unwrap();
        assert_eq!(annotations.read_only_hint, Some(read_only));
        assert_eq!(annotations.idempotent_hint, Some(read_only));
    }
    cancel(admin).await;
    let eval = unix(&server.home, "/mcp/eval").await;
    assert!(
        tools(&eval)
            .await
            .iter()
            .any(|tool| tool.name == "memory_lua_eval")
    );
    assert!(
        !tools(&eval)
            .await
            .iter()
            .any(|tool| tool.name == "memory_lua_write")
    );
    assert_eq!(
        call(&eval, "memory_lua_eval", json!({"lua":"return 42"}))
            .await
            .structured_content
            .unwrap()["value"],
        42
    );
    unknown_lua_tool(
        &eval,
        "memory_lua_write",
        json!({"lua":"return true","scopes":["test"],"dry_run":true}),
    )
    .await;
    cancel(eval).await;
}

#[cfg(feature = "lua")]
#[tokio::test]
async fn saved_programs_use_the_same_tools_over_stdio_and_http() {
    let server = with_config(
        "[lua]\nenabled = true\n[mcp]\noutput_schema = true\n\
         [mcp.profiles.publisher]\ntoolset = ['memory_saved']\nscopes = ['work']\n\
         [mcp.profiles.eval]\ntoolset = ['memory_lua_eval']\nscopes = ['work']\n",
    );
    let seed = server.ok(&["write", "--scope", "work", "Seed record"]);
    server.ok(&["write", "--scope", "private", "Private record"]);
    let publisher = unix(&server.home, "/mcp/publisher").await;
    let evaluator = unix(&server.home, "/mcp/eval").await;
    let admin = unix(&server.home, "/mcp/admin").await;
    let reader = tcp(&address(&server), "/mcp/reader", None).await;
    let contributor = tcp(&address(&server), "/mcp/contributor", None).await;
    let mut child = bridge(&server.home, &["mcp", "--profile", "contributor"]);
    let pipe = stdio(&mut child).await;
    let before_reader = tools(&reader).await;
    let before_contributor = tools(&contributor).await;
    let query = "memory_query";
    let write = "memory_write";
    let source =
        "return {type='view',name='empty',description='Null answer',run=function() return nil end}";
    let save = json!({"action":"add","scope":"work","lua":source});
    assert_eq!(
        call(&publisher, "memory_saved", save.clone())
            .await
            .structured_content
            .unwrap()["version"],
        1
    );
    unknown_lua_tool(&publisher, "memory_lua_eval", json!({"lua":source})).await;
    unknown_lua_tool(&evaluator, "memory_saved", save).await;
    let disallowed = call(
        &publisher,
        "memory_saved",
        json!({"action":"add","scope":"private","lua":source}),
    )
    .await;
    let view = json!({"name":"rows","description":"Records","query":{}});
    let declarative = call(
        &admin,
        "memory_saved",
        json!({"action":"add","scope":"work","view":view}),
    )
    .await;
    assert_eq!(declarative.is_error, Some(false), "{declarative:?}");
    for input in [
        json!({"action":"add","scope":"work","lua":source,"view":view}),
        json!({"action":"add","scope":"work","lua_file":"answer.lua"}),
    ] {
        let error = call(&admin, "memory_saved", input).await;
        assert_eq!(error.is_error, Some(true), "{error:?}");
    }
    assert_eq!(disallowed.is_error, Some(true));
    assert_eq!(
        call(
            &evaluator,
            "memory_lua_eval",
            json!({"lua":"return 42","scopes":["work"]})
        )
        .await
        .structured_content
        .unwrap()["value"],
        42
    );
    let applied = call(&admin, "memory_package", json!({"action":"apply","definition":{
        "name":"demo_programs","description":"Saved programs","views":{"rows":{"description":"Record rows","query":{}}}},
        "lua":["return {type='view',name='answer',description='Nested answer',run=function() return {{false, 0}, {1, 2}} end}",
        "return {type='operation',name='count',description='Count the requested number',parameters={n={type='integer'}},run=function(args) return args.n end}"]
    })).await;
    assert_eq!(applied.is_error, Some(false), "{applied:?}");
    let bound = call(
        &admin,
        "memory_package",
        json!({"action":"bind","package":"demo_programs","pattern":"work"}),
    )
    .await;
    assert_eq!(bound.is_error, Some(false), "{bound:?}");
    assert_eq!(tools(&reader).await, before_reader);
    assert_eq!(tools(&contributor).await, before_contributor);
    assert_eq!(before_reader.len(), 6);
    assert_eq!(before_contributor.len(), 7);
    let list = call(&reader, "memory_catalog", json!({"scope":"work"}))
        .await
        .structured_content
        .unwrap();
    let found = list["views"]
        .as_array()
        .unwrap()
        .iter()
        .find(|view| view["name"] == "local.empty")
        .unwrap();
    assert!(found.get("lua").is_none());
    let detail = call(
        &reader,
        "memory_catalog",
        json!({"scope":"work","view":"local.empty"}),
    )
    .await
    .structured_content
    .unwrap();
    assert_eq!(detail["views"][0]["lua"], source);
    let named = json!({"scope":"work","operation":"demo_programs.count","parameters":{"n":3},"dry_run":true});
    unknown_lua_tool(&reader, write, named.clone()).await;
    for client in [&contributor, &pipe] {
        let write_tool = before_contributor.iter().find(|t| t.name == write).unwrap();
        for property in ["operation", "parameters", "dry_run"] {
            assert!(
                write_tool.input_schema["properties"]
                    .get(property)
                    .is_some(),
                "{property}"
            );
        }
        for (name, value) in [
            ("local.empty", Value::Null),
            ("demo_programs.answer", json!([[false, 0], [1, 2]])),
        ] {
            let expected = json!({"ok":true,"value":value,"view":{"name":name,"version":1},"searched_scopes":["work"],"warnings":[]});
            let result = call(client, query, json!({"view":name,"scopes":["work"]})).await;
            assert_eq!(
                serde_json::from_str::<Value>(&text_block(&result)).unwrap(),
                expected
            );
            assert_eq!(result.structured_content.unwrap(), expected);
        }
        let rows = call(
            client,
            query,
            json!({"view":"demo_programs.rows","scopes":["work"]}),
        )
        .await;
        let text = text_block(&rows);
        assert!(
            text.contains(seed["memory"]["id"].as_str().unwrap()),
            "{text}"
        );
        assert!(text.contains("searched: work"), "{text}");
        let result = call(client, write, named.clone()).await;
        let expected = json!({"ok":true,"operation":"demo_programs.count","version":1,"value":3,"changes":[],"committed":false});
        assert_eq!(
            serde_json::from_str::<Value>(&text_block(&result)).unwrap(),
            expected
        );
        assert_eq!(result.structured_content.unwrap(), expected);
        let schema = write_tool.output_schema.as_ref().unwrap();
        let branches = schema["anyOf"].as_array().unwrap();
        for (key, required) in [
            (
                "operation",
                &[
                    "ok",
                    "operation",
                    "version",
                    "value",
                    "committed",
                    "changes",
                ][..],
            ),
            ("memory", &["ok", "result", "created", "memory"][..]),
        ] {
            let branch = branches
                .iter()
                .find(|branch| branch["properties"].get(key).is_some())
                .unwrap();
            for field in required {
                assert!(
                    branch["required"]
                        .as_array()
                        .unwrap()
                        .contains(&json!(field)),
                    "{branch}"
                );
            }
        }
        tool_fault(
            client,
            write,
            json!({"scope":"work","operation":"demo_programs.count","parameters":{"n":"3"}}),
            "invalid_argument",
        )
        .await;
    }
    let mut commit = named;
    commit["dry_run"] = false.into();
    assert_eq!(
        call(&contributor, write, commit)
            .await
            .structured_content
            .unwrap()["committed"],
        true
    );
    for client in [publisher, evaluator, admin, reader, contributor, pipe] {
        cancel(client).await;
    }
    assert!(
        timeout(BOUND, child.wait())
            .await
            .unwrap()
            .unwrap()
            .success()
    );
}

#[cfg(feature = "lua")]
#[tokio::test]
async fn lua_host_calls_keep_profile_permissions() {
    let server = with_config(
        r#"
[lua]
enabled = true
[mcp.profiles.narrow]
toolset = ['memory_lua_eval', 'memory_query']
scopes = ['visible']
[mcp.profiles.author]
toolset = ['memory_lua_write', 'memory_write']
"#,
    );
    let visible = remember_in(&server, "visible", "visible record", &[]);
    remember_in(&server, "hidden", "hidden record", &[]);
    let narrow = unix(&server.home, "/mcp/narrow").await;
    let script =
        "local ids = {}; for row in memi.query({}) do table.insert(ids, row.id) end; return ids";
    assert_eq!(
        call(
            &narrow,
            "memory_lua_eval",
            json!({"lua":script,"scopes":["*"]})
        )
        .await
        .structured_content
        .unwrap()["value"],
        json!([visible])
    );
    tool_fault(
        &narrow,
        "memory_lua_eval",
        json!({"lua":script,"scopes":["hidden"]}),
        "permission_denied",
    )
    .await;
    tool_fault(
        &narrow,
        "memory_lua_eval",
        json!({"lua":
        "local function read(id) return memi.graph({node=id}) end; return read(args.id)",
        "scopes":["visible"],"parameters":{"id":visible}}),
        "permission_denied",
    )
    .await;
    cancel(narrow).await;

    let author = unix(&server.home, "/mcp/author").await;
    for script in [
        "return memi.query({})().id",
        "return memi.view('local.missing', {})().id",
    ] {
        tool_fault(
            &author,
            "memory_lua_write",
            json!({"lua":script,"scopes":["visible"],"dry_run":true}),
            "permission_denied",
        )
        .await;
    }
    let script = r#"
        local staged = memi.write({text='staged record'})
        pcall(memi.link, {from=staged.memory.id,to=args.id,relation='elaborates'})
        return true
    "#;
    tool_fault(
        &author,
        "memory_lua_write",
        json!({"lua":script,"scopes":["visible"],
        "parameters":{"id":visible}}),
        "permission_denied",
    )
    .await;
    assert_eq!(
        sorted_ids(&server.ok(&["query", "--scope", "visible"])["items"]),
        [visible]
    );
    cancel(author).await;
}

#[cfg(feature = "lua")]
#[tokio::test]
async fn lua_read_only_profile_can_evaluate_but_cannot_write() {
    let server = with_config(
        "[lua]\nenabled = true\n[mcp.profiles.plan]\ntoolset = 'all'\nread_only = true\n",
    );
    let client = unix(&server.home, "/mcp/plan").await;
    let listed = tools(&client).await;
    assert!(listed.iter().any(|tool| tool.name == "memory_lua_eval"));
    assert!(!listed.iter().any(|tool| tool.name == "memory_lua_write"));
    assert_eq!(
        call(&client, "memory_lua_eval", json!({"lua":"return true"}))
            .await
            .structured_content
            .unwrap()["value"],
        true
    );
    for mode in ["preview", "commit"] {
        tool_fault(
            &client,
            "memory_lua_write",
            json!({
                "lua":"return memi.write({text='not permitted'})","scopes":["test"],"dry_run":mode == "preview"
            }),
            "read_only",
        )
        .await;
    }
    cancel(client).await;
}

#[cfg(feature = "lua")]
#[tokio::test]
async fn lua_results_and_errors_match_across_clients() {
    let server = with_config("[lua]\nenabled = true\n[mcp]\noutput_schema = true\n");
    let addr = address(&server);
    let url = format!("http://{addr}");
    let remote = TestHome::new().with_socket("missing.sock");
    let http = tcp(&addr, "/mcp/admin", None).await;
    let mut child = bridge(&server.home, &["mcp", "--profile", "admin"]);
    let stdio = stdio(&mut child).await;
    let eval = "memory_lua_eval";
    let write = "memory_lua_write";
    for (script, expected) in [("return false", json!(false)), ("return nil", Value::Null)] {
        let envelope = json!({"ok":true,"value":expected});
        for (tool, mode) in [(eval, None), (write, Some("preview"))] {
            let file = server.home.path().join("parity.lua");
            fs::write(&file, script).unwrap();
            let mut args = vec![
                "lua",
                "eval",
                "--in",
                file.to_str().unwrap(),
                "--scope",
                "demo",
            ];
            let mut params = json!({"lua":script,"scopes":["demo"]});
            let expected = if mode.is_some() {
                args.push("--dry-run");
                params["dry_run"] = json!(true);
                json!({"ok":true,"value":expected,"committed":false,"changes":[]})
            } else {
                envelope.clone()
            };
            assert_eq!(server.ok(&args), expected);
            let mut remote_args = vec!["--url", &url];
            remote_args.extend(args);
            assert_eq!(ok(&remote.run(&remote_args)), expected);
            for client in [&http, &stdio] {
                let result = call(client, tool, params.clone()).await;
                assert_eq!(result.is_error, Some(false));
                assert_eq!(
                    serde_json::from_str::<Value>(&text_block(&result)).unwrap(),
                    expected
                );
                let value = result.structured_content.unwrap();
                assert_eq!(value, expected);
                let listed = tools(client).await;
                let schema = listed
                    .iter()
                    .find(|t| t.name == tool)
                    .unwrap()
                    .output_schema
                    .as_ref()
                    .unwrap();
                // The result schema permits any JSON value, not just objects.
                let value_schema = &schema["properties"]["value"];
                assert!(
                    value_schema == true || value_schema == &json!({}),
                    "{schema:?}"
                );
                for field in schema["required"].as_array().unwrap() {
                    assert!(value.get(field.as_str().unwrap()).is_some(), "{field}");
                }
            }
        }
    }

    let file = server.home.path().join("parity.lua");
    let script = "local n = 1\nreturn +";
    fs::write(&file, script).unwrap();
    let args = ["lua", "eval", "--in", file.to_str().unwrap()];
    let fault = support::server::fault(&server.run(&args), 1, "invalid_argument");
    let mut remote_args = vec!["--url", &url];
    remote_args.extend(args);
    assert_eq!(
        support::server::fault(&remote.run(&remote_args), 1, "invalid_argument"),
        fault
    );
    for client in [&http, &stdio] {
        let result = call(client, eval, json!({"lua":script})).await;
        assert_eq!(result.is_error, Some(true));
        assert_eq!(result.structured_content.unwrap()["error"], fault);
        tool_fault(
            client,
            write,
            json!({"lua":"return true","scopes":["demo"],"dry_run":"preview"}),
            "invalid_argument",
        )
        .await;
    }
    cancel(http).await;
    cancel(stdio).await;
    assert!(
        timeout(BOUND, child.wait())
            .await
            .unwrap()
            .unwrap()
            .success()
    );
}

#[cfg(feature = "lua")]
#[tokio::test]
async fn mcp_lua_answer_size_override() {
    for (setting, limit) in [("", 131072), ("max_answer_bytes = 16\n", 16)] {
        let server = with_config(&format!("[lua]\nenabled = true\n{setting}"));
        let client = tcp(&address(&server), "/mcp/admin", None).await;
        let mut params = json!({"lua":"return string.rep('x', 153600)"});
        let reply = call(&client, "memory_lua_eval", params.clone()).await;
        assert_eq!(reply.is_error, Some(true), "{reply:?}");
        let error = &reply.structured_content.unwrap()["error"];
        assert_eq!(error["code"], "lua_limit", "{error}");
        assert!(
            error["message"]
                .as_str()
                .unwrap()
                .contains(&format!("limit is {limit}.")),
            "{error}"
        );
        params["max_answer_bytes"] = json!(153602);
        let result = call(&client, "memory_lua_eval", params).await;
        assert_eq!(
            result.structured_content.unwrap()["value"],
            "x".repeat(153600)
        );
        cancel(client).await;
    }
}

#[cfg(feature = "lua")]
#[tokio::test]
async fn lua_literal_json_keys_survive_cli_and_mcp() {
    use memi::package_file::JsonValue;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

    let server = with_config("[lua]\nenabled = true\n");
    let url = format!("http://{}", address(&server));
    let remote = TestHome::new().with_socket("missing.sock");
    let file = server.home.path().join("literal.lua");
    let script = "return {kind=type(args.x[1]), nested=args.x}";
    fs::write(&file, script).unwrap();
    let value = json!([{"$serde_json::private::Number":"1.5"}, {"$$$serde_json::private::Number":false}, 1.5]);
    let params = json!({"x":value});
    let parameter_text = params.to_string();
    let args = [
        "lua",
        "eval",
        "--in",
        file.to_str().unwrap(),
        "--parameters",
        &parameter_text,
    ];
    let remote_args = [&["--url", &url][..], &args].concat();
    let expected = json!({"ok":true,"value":{"kind":"table","nested":value}});
    assert_eq!(server.ok(&args), expected);
    assert_eq!(ok(&remote.run(&remote_args)), expected);

    // Inspect the wire output, independent of rmcp's own Value deserializer.
    let initialize = json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
        "protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"test","version":"1"}
    }});
    let ready = json!({"jsonrpc":"2.0","method":"notifications/initialized"});
    let call = json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{
        "name":"memory_lua_eval","arguments":{"lua":script,"parameters":params}
    }});
    let client = http();
    let post = |frame: &Value| {
        client
            .post(format!("{url}/mcp/admin"))
            .header("accept", "application/json, text/event-stream")
            .header("mcp-protocol-version", "2025-11-25")
            .json(frame)
    };
    let reply = post(&initialize)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let session = reply.headers()["mcp-session-id"].clone();
    post(&ready)
        .header("mcp-session-id", &session)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let body = post(&call)
        .header("mcp-session-id", &session)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .text()
        .await
        .unwrap();
    let http_text = body
        .lines()
        .find_map(|line| {
            line.strip_prefix("data:")
                .filter(|line| !line.trim().is_empty())
        })
        .unwrap_or(&body);
    let JsonValue::<false>(http_value) = serde_json::from_str(http_text).unwrap();

    let mut child = bridge(&server.home, &["mcp", "--profile", "admin"]);
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    stdin
        .write_all(format!("{initialize}\n").as_bytes())
        .await
        .unwrap();
    let mut line = String::new();
    assert_ne!(
        timeout(BOUND, stdout.read_line(&mut line))
            .await
            .unwrap()
            .unwrap(),
        0
    );
    stdin
        .write_all(format!("{ready}\n{call}\n").as_bytes())
        .await
        .unwrap();
    line.clear();
    assert_ne!(
        timeout(BOUND, stdout.read_line(&mut line))
            .await
            .unwrap()
            .unwrap(),
        0
    );
    let JsonValue::<false>(stdio_value) = serde_json::from_str(&line).unwrap();
    drop(stdin);
    assert!(
        timeout(BOUND, child.wait())
            .await
            .unwrap()
            .unwrap()
            .success()
    );

    for reply in [http_value, stdio_value] {
        assert_eq!(reply["result"]["structuredContent"], expected, "{reply}");
        let JsonValue::<false>(text) =
            serde_json::from_str(reply["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(text, expected);
    }
}

#[cfg(feature = "lua")]
#[tokio::test]
async fn lua_number_parameters_keep_their_kind_through_cli_api_and_mcp() {
    let server = with_config("[lua]\nenabled = true\n");
    let addr = address(&server);
    let url = format!("http://{addr}");
    let remote = TestHome::new().with_socket("missing.sock");
    let http = tcp(&addr, "/mcp/admin", None).await;
    let mut child = bridge(&server.home, &["mcp", "--profile", "admin"]);
    let stdio = stdio(&mut child).await;
    let file = server.home.path().join("number.lua");
    let script = "memi.write({text='staged'}); return args.n";
    fs::write(&file, script).unwrap();
    for (number, mode, flag, expected) in [
        ("18446744073709551617", "commit", "--write", None),
        ("1e30", "preview", "--dry-run", Some(1e30)),
    ] {
        let parameters = format!(r#"{{"n":{number}}}"#);
        let args = [
            "lua",
            "eval",
            "--in",
            file.to_str().unwrap(),
            "--scope",
            "demo",
            "--parameters",
            &parameters,
            flag,
        ];
        let remote_args = [&["--url", &url][..], &args].concat();
        for output in [server.run(&args), remote.run(&remote_args)] {
            if let Some(expected) = expected {
                assert_eq!(ok(&output)["value"].as_f64(), Some(expected));
            } else {
                let error = support::server::fault(&output, 1, "invalid_argument");
                assert_eq!(error["details"]["phase"], "conversion", "{error}");
            }
        }
        let params: Value = serde_json::from_str(&parameters).unwrap();
        for client in [&http, &stdio] {
            let result = call(
                client,
                "memory_lua_write",
                json!({
                    "lua":script, "scopes":["demo"], "dry_run":mode == "preview", "parameters":params
                }),
            )
            .await;
            let body = result.structured_content.unwrap();
            assert_eq!(result.is_error, Some(expected.is_none()), "{body}");
            if let Some(expected) = expected {
                assert_eq!(body["value"].as_f64(), Some(expected), "{body}");
            } else {
                assert_eq!(body["error"]["code"], "invalid_argument", "{body}");
                assert_eq!(body["error"]["details"]["phase"], "conversion", "{body}");
            }
        }
    }
    assert_eq!(server.ok(&["--scope", "demo", "query"])["items"], json!([]));
    cancel(http).await;
    cancel(stdio).await;
    assert!(
        timeout(BOUND, child.wait())
            .await
            .unwrap()
            .unwrap()
            .success()
    );
}

#[tokio::test]
async fn reader_is_passive() {
    let home = TestHome::new();
    let mut server = TestServer::start(home.clone(), &["--mcp"], &[]);
    let id = remember_in(&server, "global", "reader marker", &[]);
    let client = unix(&server.home, "/mcp/reader").await;
    let names = tools(&client)
        .await
        .into_iter()
        .map(|tool| tool.name.into_owned())
        .collect::<Vec<_>>();
    assert_eq!(
        names,
        [
            "memory_catalog",
            "memory_context",
            "memory_get",
            "memory_history",
            "memory_query",
            "memory_recall"
        ]
    );
    for (name, args) in [
        ("memory_write", json!({"text":"no"})),
        ("memory_used", json!({"ids":[&id]})),
    ] {
        let error = client
            .call_tool(
                CallToolRequestParams::new(name).with_arguments(args.as_object().unwrap().clone()),
            )
            .await
            .unwrap_err();
        assert!(error.to_string().contains("unknown tool"));
    }
    let recall = call(
        &client,
        "memory_recall",
        json!({"query":"marker","no_touch":false}),
    )
    .await;
    assert_eq!(recall.structured_content.unwrap()["results"][0]["id"], id);
    let get = call(&client, "memory_get", json!({"ids":[&id],"no_touch":false})).await;
    assert_eq!(get.structured_content.unwrap()["memories"][0]["id"], id);
    let (resource, _) = read_resource(&client, &format!("memi://memories/{id}")).await;
    assert!(resource.contains(&id));
    let prompt = prompt(&client, "recall_answer", json!({"question":"marker"})).await;
    assert!(prompt.contains(&id));
    assert!(!prompt.contains("memory_used"));
    cancel(client).await;
    assert!(server.stop().success());
    let server = TestServer::start(home, &[], &[]);
    let usage = &server.ok(&["--no-touch", "get", &id])["memories"][0]["usage"];
    for field in ["access_count", "use_count", "recall_count"] {
        assert_eq!(usage[field], 0);
    }
}

#[tokio::test]
async fn reader_guidance_matches_the_available_tools() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    let client = unix(&server.home, "/mcp/reader").await;
    let info = client.peer_info().unwrap();
    let instructions = info.instructions.as_deref().unwrap();
    for text in [
        "Profile: reader",
        "Write default scope: global",
        "Read-only: true",
    ] {
        assert!(instructions.contains(text), "{instructions}");
    }
    for tool in ["memory_write", "memory_used"] {
        assert!(!instructions.contains(tool), "{instructions}");
    }
    cancel(client).await;
    let client = unix(&server.home, "/mcp").await;
    let info = client.peer_info().unwrap();
    let instructions = info.instructions.as_deref().unwrap();
    assert!(instructions.contains("memory_write"), "{instructions}");
    cancel(client).await;
}

#[tokio::test]
async fn contributor_can_correct_but_not_administer() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    let id = remember_in(&server, "global", "old fact", &[]);
    let client = unix(&server.home, "/mcp/contributor").await;
    let names = tools(&client)
        .await
        .into_iter()
        .map(|tool| tool.name.into_owned())
        .collect::<Vec<_>>();
    assert_eq!(
        names,
        [
            "memory_catalog",
            "memory_context",
            "memory_get",
            "memory_history",
            "memory_query",
            "memory_recall",
            "memory_write"
        ]
    );
    let result = call(
        &client,
        "memory_write",
        json!({"supersede":id,"text":"new fact"}),
    )
    .await;
    assert_eq!(result.structured_content.unwrap()["ok"], true);
    assert_eq!(
        server.ok(&["--no-touch", "get", &id])["memories"][0]["state"],
        "superseded"
    );
    cancel(client).await;
}

#[tokio::test]
async fn configured_profile() {
    let server = with_config(
        "[mcp.profiles.notes]\nread_only = true\nscopes = ['notes:*']\ndefault_scope = 'notes:inbox'\n",
    );
    server.ok(&["write", "durable blue notes", "--scope", "notes:inbox"]);
    let client = unix(&server.home, "/mcp/notes").await;
    assert!(
        tools(&client)
            .await
            .iter()
            .all(|tool| tool.annotations.as_ref().unwrap().read_only_hint == Some(true))
    );
    tool_fault(
        &client,
        "memory_recall",
        json!({"query":"notes","scopes":["global"]}),
        "permission_denied",
    )
    .await;
    assert_eq!(
        call(&client, "memory_recall", json!({"query":"notes"}))
            .await
            .structured_content
            .unwrap()["results"][0]["scope"],
        "notes:inbox"
    );
    cancel(client).await;
}

#[tokio::test]
async fn profile_cannot_widen_the_policy() {
    let server = with_config(
        "default_scope = 'global'\n[policy]\nallowed_scopes = ['work:*']\n[mcp.profiles.notes]\nscopes = ['*']\n",
    );
    let client = unix(&server.home, "/mcp/notes").await;
    tool_fault(
        &client,
        "memory_query",
        json!({"scopes":["global"]}),
        "permission_denied",
    )
    .await;
    for args in [
        json!({"query":"x","scopes":["global"]}),
        json!({"query":"x"}),
    ] {
        tool_fault(&client, "memory_recall", args, "permission_denied").await;
    }
    cancel(client).await;
}

#[tokio::test]
async fn profile_hides_a_tool() {
    let chosen = memi::ops::CATALOG
        .iter()
        .filter(|op| matches!(op.toolset, memi::ops::Toolset::Agent) && op.tool != "memory_write")
        .map(|op| op.tool)
        .collect::<std::collections::BTreeSet<_>>();
    let server = with_config(&format!(
        "[mcp.profiles.custom]\ntoolset = {:?}\n",
        chosen.into_iter().collect::<Vec<_>>()
    ));
    let client = unix(&server.home, "/mcp/custom").await;
    assert_eq!(tools(&client).await.len(), 6);
    let error = timeout(
        BOUND,
        client.call_tool(CallToolRequestParams::new("memory_write")),
    )
    .await
    .unwrap()
    .unwrap_err();
    assert!(error.to_string().contains("unknown tool"));
    cancel(client).await;
}

#[tokio::test]
async fn bridge_profile() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    let mut child = bridge(&server.home, &["mcp", "--profile", "admin"]);
    let client = stdio(&mut child).await;
    assert!(
        tools(&client)
            .await
            .iter()
            .any(|tool| tool.name == "memory_doctor")
    );
    cancel(client).await;
    assert!(
        timeout(BOUND, child.wait())
            .await
            .unwrap()
            .unwrap()
            .success()
    );
}

#[tokio::test]
async fn bridge_profile_from_the_environment() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    // The variable selects the profile; `--profile` takes precedence over it.
    for (args, admin) in [
        (&["mcp"][..], true),
        (&["mcp", "--profile", "default"][..], false),
    ] {
        let mut command = server.home.command(args);
        command.env("MEMI_MCP_PROFILE", "admin");
        let mut child = Command::from(command)
            .kill_on_drop(true)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let client = stdio(&mut child).await;
        let listed = tools(&client).await;
        let has_doctor = listed.iter().any(|tool| tool.name == "memory_doctor");
        assert_eq!(has_doctor, admin, "{args:?}");
        if !admin {
            assert_eq!(listed.len(), 7, "{args:?}");
        }
        cancel(client).await;
        assert!(
            timeout(BOUND, child.wait())
                .await
                .unwrap()
                .unwrap()
                .success()
        );
    }
}

#[tokio::test]
async fn no_touch_get_works_across_surfaces() {
    let home = TestHome::new();
    let endpoint = fake_embedder::FakeEmbedder::start();
    home.embedding_config(&endpoint.url, "");
    let mut server = TestServer::start(home.clone(), &["--mcp"], &[]);
    let record = server.ok(&["write", "inspect without recording access"]);
    let id = record["memory"]["id"].as_str().unwrap();
    server.wait_embedding(id, "embedded");
    let client = unix(&home, "/mcp").await;
    let tool = tools(&client)
        .await
        .into_iter()
        .find(|tool| tool.name == "memory_get")
        .unwrap();
    assert_eq!(
        tool.input_schema["properties"]["no_touch"]["type"],
        "boolean"
    );
    assert!(
        !tool.input_schema["required"]
            .as_array()
            .unwrap()
            .contains(&json!("no_touch"))
    );
    let raw = memi::client::call(
        &home.socket(),
        "get",
        json!({"ids":[id]}),
        BOUND,
        true,
        false,
    )
    .await
    .unwrap();
    let cli = server.ok(&["get", "--no-touch", id]);
    let mcp = call(&client, "memory_get", json!({"ids":[id],"no_touch":true}))
        .await
        .structured_content
        .unwrap();
    assert_eq!(raw["memories"], cli["memories"]);
    assert_eq!(mcp["memories"], cli["memories"]);
    cancel(client).await;
    assert!(server.stop().success());
    let mut server = TestServer::start(home.clone(), &[], &[]);
    let usage = &cli["memories"][0]["usage"];
    assert_eq!(&server.ok(&["get", id])["memories"][0]["usage"], usage);
    assert!(server.stop().success());
    let server = TestServer::start(home, &[], &[]);
    let accessed = &server.ok(&["get", "--no-touch", id])["memories"][0]["usage"];
    assert_eq!(accessed["access_count"], 1);
    assert!(accessed["last_accessed_at"].is_string());
}

#[tokio::test]
async fn parity_check() {
    let server = with_config("[mcp]\noutput_schema = true\n");
    let client = unix(&server.home, "/mcp/admin").await;
    let tools = tools(&client).await;
    let want = memi::ops::CATALOG
        .iter()
        .filter(|op| !op.streaming || op.method == "export")
        .filter(|op| !matches!(op.method, "lua.eval" | "lua.write"))
        .map(|op| op.tool)
        .collect::<std::collections::BTreeSet<_>>();
    let names = tools
        .iter()
        .map(|tool| tool.name.as_ref())
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(names, want);
    assert_eq!(tools.len(), want.len());
    for tool in &tools {
        assert_eq!(tool.input_schema["type"], "object");
        assert_eq!(tool.output_schema.as_ref().unwrap()["type"], "object");
    }
    cancel(client).await;
}

#[tokio::test]
async fn tools_describe_themselves() {
    fn check_properties<'a>(
        tool: &str,
        schema: &'a Value,
        root: &'a Value,
        visited: &mut std::collections::BTreeSet<&'a str>,
    ) {
        if let Some(reference) = schema["$ref"].as_str()
            && visited.insert(reference)
        {
            let target = root.pointer(reference.strip_prefix('#').unwrap()).unwrap();
            check_properties(tool, target, root, visited);
        }
        if let Some(properties) = schema["properties"].as_object() {
            for (name, property) in properties {
                assert!(
                    property["description"]
                        .as_str()
                        .is_some_and(|s| !s.trim().is_empty()),
                    "{tool}.{name} has no input description"
                );
                check_properties(tool, property, root, visited);
            }
        }
        for keyword in ["anyOf", "allOf", "oneOf", "prefixItems"] {
            for branch in schema[keyword].as_array().into_iter().flatten() {
                check_properties(tool, branch, root, visited);
            }
        }
        for keyword in ["items", "additionalProperties"] {
            if schema[keyword].is_object() {
                check_properties(tool, &schema[keyword], root, visited);
            }
        }
    }

    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    let client = unix(&server.home, "/mcp/admin").await;
    for tool in tools(&client).await {
        let description = tool.description.as_deref().unwrap_or_default().trim();
        assert!(
            !description.is_empty()
                && !description.starts_with("Run memi")
                && description.chars().count() <= 400,
            "{} has an empty, placeholder, or oversized description",
            tool.name
        );
        let schema = Value::Object((*tool.input_schema).clone());
        check_properties(&tool.name, &schema, &schema, &mut Default::default());
        let properties = &schema["properties"];
        assert!(properties.get("exclude_scopes").is_none(), "{}", tool.name);
        if tool.name == "memory_get" {
            assert!(properties.get("scopes").is_none());
        }
        if tool.name == "memory_query" {
            assert!(properties.get("pin").is_none());
        }
    }
    cancel(client).await;
}

#[tokio::test]
async fn output_schema_is_opt_in() {
    let default = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    let enabled = with_config("[mcp]\noutput_schema = true\n");
    for (server, enabled, source) in [(&default, false, "default"), (&enabled, true, "file")] {
        assert_eq!(
            server.ok(&["config", "show"])["server"]["mcp_output_schema"],
            json!({"value":enabled,"source":source})
        );
        let client = unix(&server.home, "/mcp/admin").await;
        let listed = tools(&client).await;
        assert!(
            listed
                .iter()
                .all(|tool| tool.output_schema.is_some() == enabled)
        );
        let export = listed
            .iter()
            .find(|tool| tool.name == "memory_export")
            .unwrap();
        let result = call(&client, "memory_export", json!({})).await;
        assert_eq!(result.content.len(), 1);
        assert!(result.content[0].as_text().is_some());
        let value = result.structured_content.unwrap();
        assert_eq!(value["ok"], true);
        assert!(value["jsonl"].is_string());
        if let Some(schema) = &export.output_schema {
            // Validate this flat result against the advertised required fields, types and constant.
            assert_eq!(schema["type"], "object");
            assert!(value.is_object());
            for name in schema["required"].as_array().unwrap() {
                assert!(value.get(name.as_str().unwrap()).is_some());
            }
            let properties = schema["properties"].as_object().unwrap();
            assert_eq!(properties.len(), 6);
            assert_eq!(properties["jsonl"]["type"], "string");
            assert_eq!(properties["dropped_derivatives"]["type"], "integer");
            assert_eq!(value["dropped_derivatives"], 0);
            assert_eq!(properties["partial"]["type"], "boolean");
            assert_eq!(properties["included"]["type"], "object");
            assert_eq!(properties["omitted"]["type"], "object");
            assert_eq!(properties["ok"]["type"], "boolean");
            assert_eq!(properties["ok"]["const"], value["ok"]);
        }
        cancel(client).await;
    }
}

#[tokio::test]
async fn relative_path_refused() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    let client = unix(&server.home, "/mcp/admin").await;
    let reply = call(
        &client,
        "memory_sources",
        json!({"action":"sync","path":"notes","source":"notes"}),
    )
    .await;
    assert_eq!(reply.is_error, Some(true));
    let result = reply.structured_content.unwrap();
    assert_eq!(result["error"]["code"], "invalid_argument");
    assert!(
        result["error"]["message"]
            .as_str()
            .unwrap()
            .contains("must be absolute")
    );
    let root = server.home.path().join("notes");
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("note.md"), "server-side document").unwrap();
    let reply = call(
        &client,
        "memory_sources",
        json!({"action":"sync","path":root,"source":"notes"}),
    )
    .await;
    assert_eq!(reply.structured_content.unwrap()["created"], 1);
    let reply = call(&client, "memory_sources", json!({"action":"list"})).await;
    assert_eq!(
        reply.structured_content.unwrap()["sources"][0]["name"],
        "notes"
    );
    cancel(client).await;
}

#[tokio::test]
async fn inline_export() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    let target = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    server.ok(&["write", "portable data", "--scope", "s"]);
    let files = || {
        std::fs::read_dir(server.home.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect::<std::collections::BTreeSet<_>>()
    };
    let before = files();
    let client = unix(&server.home, "/mcp/admin").await;
    let result = call(&client, "memory_export", json!({"scope":"s"}))
        .await
        .structured_content
        .unwrap();
    let jsonl = result["jsonl"].as_str().unwrap();
    assert!(jsonl.lines().any(|line| line.contains("portable data")));
    let header: Value = serde_json::from_str(jsonl.lines().next().unwrap()).unwrap();
    assert_eq!(header["partial"], true);
    assert_eq!(header["included"], json!({"normal":1}));
    for key in ["partial", "included", "omitted"] {
        assert_eq!(result[key], header[key]);
    }
    assert_eq!(files(), before);
    let target_client = unix(&target.home, "/mcp/admin").await;
    let result = call(&target_client, "memory_import", json!({"jsonl":jsonl}))
        .await
        .structured_content
        .unwrap();
    assert_eq!(result["imported"], 1);
    assert_eq!(
        result["input_coverage"],
        json!({"partial":true,"included":{"normal":1},"omitted":{}})
    );
    assert_eq!(target.ok(&["stats", "--scope", "s"])["total"], 1);
    let stamp = "2026-01-01T00:00:00Z";
    let scope = json!({"type":"scope","name":"fixture","privacy":"private","created_at":stamp});
    let rows = format!(
        "{header}\n{}{}\n",
        format!("{scope}\n").repeat(1000),
        json!({"type":"scope","name":"fixture","privacy":"unknown","created_at":stamp})
    );
    let failure = call(&target_client, "memory_import", json!({"jsonl":rows}))
        .await
        .structured_content
        .unwrap();
    assert_eq!(failure["error"]["code"], "invalid_argument");
    let committed = &failure["error"]["recovery"]["committed"];
    assert!(committed.is_null() || committed == 0, "{failure}");
    assert!(
        !target.ok(&["catalog", "--scopes", "--all"])["scopes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["scope"] == "fixture")
    );
    assert_eq!(
        target.ok(&["stats", "--privacy", "confidential"])["total"],
        1
    );
    // Even `catalog --scopes --all` hides a declaration with no memories.
    let scope_count: i64 = rusqlite::Connection::open_with_flags(
        target.home.path().join("memi.db"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap()
    .query_row(
        "SELECT count(*) FROM scopes WHERE name = 'fixture'",
        [],
        |row| row.get(0),
    )
    .unwrap();
    assert_eq!(
        scope_count, 0,
        "invalid import committed a scope declaration"
    );
    let hidden = json!({"type":"memory","id":"01940000-0000-7000-8000-000000000001",
        "scope":"fixture","text":"invented private sample","created_at":stamp});
    let rows = format!(
        "{header}\n{hidden}\n{}{}\n{scope}\n",
        format!("{hidden}\n").repeat(999),
        json!({"type":"invalid_record"}),
    );
    let failure = call(&target_client, "memory_import", json!({"jsonl":rows}))
        .await
        .structured_content
        .unwrap();
    assert_eq!(failure["error"]["code"], "invalid_argument", "{failure}");
    assert_eq!(target.ok(&["stats"])["total"], 1);
    assert_eq!(target.ok(&["stats", "--privacy", "private"])["total"], 2);
    let oversized = call(
        &target_client,
        "memory_import",
        json!({"jsonl":"x".repeat(5 * 1024 * 1024 + 1)}),
    )
    .await;
    assert_eq!(
        oversized.structured_content.unwrap()["error"]["code"],
        "invalid_argument"
    );
    cancel(target_client).await;
    cancel(client).await;
}

#[tokio::test]
async fn late_scope_declarations_protect_inline_batches() {
    let target = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    let client = unix(&target.home, "/mcp/admin").await;
    let stamp = "2026-01-01T00:00:00Z";
    for (case, (mode, partial)) in [
        ("skip", false),
        ("skip", true),
        ("replace", false),
        ("replace", true),
    ]
    .into_iter()
    .enumerate()
    {
        let promoted = format!("promoted:{case}");
        let fresh = format!("fresh:{case}");
        remember_in(&target, &promoted, "fixture already at normal", &[]);
        let header = json!({"type":"header","format":"memi-export","version":4,"schema":4,"partial":partial,"exported_at":stamp});
        let mut rows = format!("{header}\n");
        for i in 1..=1000 {
            let scope = if i == 2 { &promoted } else { &fresh };
            rows.push_str(&format!("{}\n", json!({"type":"memory","id":format!("01940000-0000-7000-8000-{:012x}", case * 1000 + i),"scope":scope,"text":"invented sample","created_at":stamp})));
        }
        let scopes = format!(
            "{}\n{}",
            json!({"type":"scope","name":fresh,"privacy":"private","created_at":stamp}),
            json!({"type":"scope","name":promoted,"privacy":"confidential","created_at":stamp})
        );
        let invalid = json!({"type":"invalid_record"});
        let failure = call(
            &client,
            "memory_import",
            json!({"jsonl":format!("{rows}{invalid}\n{scopes}"),"on_conflict":mode}),
        )
        .await
        .structured_content
        .unwrap();
        assert_eq!(failure["error"]["code"], "invalid_argument", "{failure}");
        assert_eq!(failure["error"]["recovery"]["committed"], 1000, "{failure}");
        assert_eq!(
            target.ok(&["stats"])["total"],
            0,
            "mode={mode}, partial={partial}"
        );
        assert_eq!(target.ok(&["stats", "--scope", &fresh])["total"], 997);
        assert_eq!(target.ok(&["stats", "--scope", &promoted])["total"], 2);
        let replay = call(
            &client,
            "memory_import",
            json!({"jsonl":format!("{rows}{scopes}"),"on_conflict":mode}),
        )
        .await;
        assert_eq!(replay.is_error, Some(false), "{replay:?}");
        assert_eq!(target.ok(&["stats"])["total"], 0);
        assert_eq!(target.ok(&["stats", "--scope", &fresh])["total"], 999);
    }
    cancel(client).await;
}

#[tokio::test]
async fn guarded_inline_transfers_are_not_forwarded_to_legacy_peers() {
    let partial = concat!(
        r#"{"type":"header","format":"memi-export","version":4,"schema":4,"exported_at":"2026-01-01T00:00:00Z","partial":true}"#,
        "\n"
    );
    for (name, arguments) in [
        ("memory_export", json!({"privacy":"normal"})),
        ("memory_import", json!({"jsonl":partial})),
    ] {
        not_forwarded_to_legacy_peer(name, arguments).await;
    }
}

async fn not_forwarded_to_legacy_peer(name: &str, arguments: Value) {
    let home = TestHome::new().with_socket("legacy.sock");
    let listener = tokio::net::UnixListener::bind(home.socket()).unwrap();
    let peer = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let mut stream = BufReader::new(stream);
        let mut line = String::new();
        stream.read_line(&mut line).await.unwrap();
        assert!(line.contains("hello"));
        stream
            .get_mut()
            .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"protocol\":2}}\n")
            .await
            .unwrap();
        line.clear();
        stream.read_line(&mut line).await.unwrap();
        assert!(line.contains("mcp.attach"));
        stream
            .get_mut()
            .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{}}\n")
            .await
            .unwrap();
        line.clear();
        assert_eq!(stream.read_line(&mut line).await.unwrap(), 0, "{line}");
    });
    let mut child = bridge(&home, &["mcp"]);
    let mut request = json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":name,"arguments":arguments}}).to_string();
    request.push('\n');
    child
        .stdin
        .take()
        .unwrap()
        .write_all(request.as_bytes())
        .await
        .unwrap();
    let output = timeout(BOUND, child.wait_with_output())
        .await
        .unwrap()
        .unwrap();
    assert!(output.stdout.is_empty());
    support::server::fault(&output, 2, "protocol_mismatch");
    timeout(BOUND, peer).await.unwrap().unwrap();
}

#[tokio::test]
async fn subset_export_scans_mcp_text_and_structured_results() {
    use support::server::SubsetFixture;

    let embedder = fake_embedder::FakeEmbedder::start();
    let home = TestHome::new();
    home.embedding_config(&embedder.url, "dims = 768");
    let server = TestServer::start(home, &["--mcp"], &[]);
    let fixture = SubsetFixture::seed(&server, true);
    let client = reqwest::Client::builder()
        .unix_socket(unix_path(&server.home))
        .tls_certs_only([])
        .no_proxy()
        .timeout(BOUND)
        .build()
        .unwrap();
    let post = |frame: Value| {
        client
            .post("http://localhost/mcp/admin")
            .header("accept", "application/json, text/event-stream")
            .header("mcp-protocol-version", "2025-11-25")
            .json(&frame)
    };
    let initialized = post(json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
        "protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"test","version":"1"}
    }})).send().await.unwrap().error_for_status().unwrap();
    let session = initialized.headers()["mcp-session-id"].clone();
    post(json!({"jsonrpc":"2.0","method":"notifications/initialized"}))
        .header("mcp-session-id", &session)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let scanned = |args: Value, forgotten| {
        let request = post(
            json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{
                "name":"memory_export","arguments":args
            }}),
        )
        .header("mcp-session-id", &session);
        let fixture = &fixture;
        async move {
            let raw = request
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap()
                .bytes()
                .await
                .unwrap();
            fixture.scan(&raw, forgotten);
            let body = std::str::from_utf8(&raw).unwrap();
            let text = body
                .lines()
                .find_map(|line| {
                    line.strip_prefix("data:")
                        .filter(|line| !line.trim().is_empty())
                })
                .unwrap_or(body);
            fixture.scan(text.as_bytes(), forgotten);
            let wire: Value = serde_json::from_str(text).unwrap();
            let reply: CallToolResult = serde_json::from_value(wire["result"].clone()).unwrap();
            assert!(!reply.content.is_empty());
            for item in &reply.content {
                if let Some(text) = item.as_text() {
                    fixture.scan(text.text.as_bytes(), forgotten);
                }
            }
            let structured = reply.structured_content.unwrap();
            fixture.scan(&serde_json::to_vec(&structured).unwrap(), forgotten);
            if let Some(jsonl) = structured["jsonl"].as_str() {
                fixture.scan(jsonl.as_bytes(), forgotten);
            }
            structured
        }
    };
    for forgotten in [false, true] {
        let payload = scanned(
            json!({"privacy":"normal","include_forgotten":forgotten,"include_vectors":true}),
            forgotten,
        )
        .await;
        assert_eq!(payload["ok"], true);
        assert_eq!(
            payload["dropped_derivatives"],
            if forgotten { 5 } else { 6 }
        );
        let mut args = vec!["export", "--privacy", "normal", "--include-vectors"];
        if forgotten {
            args.push("--include-forgotten");
        }
        let cli = server.run(&args);
        assert!(cli.status.success());
        fixture.scan(&cli.stderr, forgotten);
        assert_eq!(
            std::str::from_utf8(&cli.stdout)
                .unwrap()
                .split_once('\n')
                .unwrap()
                .1,
            payload["jsonl"]
                .as_str()
                .unwrap()
                .split_once('\n')
                .unwrap()
                .1
        );
    }
    let error = scanned(
        json!({"scope":SubsetFixture::HIDDEN_SCOPE,"privacy":"normal"}),
        false,
    )
    .await;
    assert_eq!(error["error"]["code"], "invalid_argument");
    assert!(error.get("jsonl").is_none());
    let conn = rusqlite::Connection::open(server.home.path().join("memi.db")).unwrap();
    conn.execute("UPDATE memory_versions SET snapshot_json=json_set(snapshot_json,'$.id',?1) WHERE memory_id=(SELECT id FROM memories WHERE public_id=?2)", [&fixture.hidden, &fixture.kept]).unwrap();
    let error = scanned(json!({"privacy":"normal"}), false).await;
    assert_eq!(error["error"]["code"], "store_unavailable");
    assert!(error.get("jsonl").is_none());
}

#[tokio::test]
async fn inline_export_selection_and_bounds() {
    let server = with_config(
        "[mcp.profiles.backup]\ntoolset = 'admin'\nprivacy = 'normal'\ndefault_scope = 'outbox'\n",
    );
    server.ok(&["write", "normal fixture", "--scope", "outbox"]);
    let added = server.ok(&["write", "higher-level fixture", "--scope", "cabinet"]);
    server.ok(&[
        "maintenance",
        "describe-scope",
        "cabinet",
        "--privacy",
        "confidential",
    ]);
    let client = unix(&server.home, "/mcp/backup").await;
    let listed = tools(&client).await;
    for (name, export) in [("memory_export", true), ("memory_import", false)] {
        let tool = listed.iter().find(|t| t.name == name).unwrap();
        let properties = &tool.input_schema["properties"];
        for selector in ["scope", "privacy"] {
            assert_eq!(properties.get(selector).is_some(), export, "{name}");
        }
        assert!(properties.get("scopes").is_none(), "{name}");
        let description = tool.description.as_deref().unwrap().to_lowercase();
        for phrase in [
            "all allowed scopes",
            "partial",
            "0.5.0 and older ignore privacy",
            "empty store",
            "overwrites included records",
            "committed batches",
        ] {
            assert!(description.contains(phrase), "{name}: {phrase}");
        }
    }
    let jsonl = "{\"type\":\"header\",\"format\":\"memi-export\",\"version\":4,\"schema\":4,\"exported_at\":\"2026-01-01T00:00:00Z\"}\n";
    for (field, value) in [
        ("scope", json!("outbox")),
        ("scopes", json!(["outbox"])),
        ("privacy", json!("normal")),
    ] {
        let mut args = json!({"jsonl":jsonl});
        args[field] = value;
        let reply = call(&client, "memory_import", args).await;
        assert_eq!(reply.is_error, Some(true), "{field}: {reply:?}");
        assert_eq!(
            reply.structured_content.unwrap()["error"]["code"],
            "invalid_argument"
        );
    }
    let full = call(&client, "memory_export", json!({}))
        .await
        .structured_content
        .unwrap();
    assert_eq!(full["partial"], false);
    assert_eq!(full["included"], json!({"normal":1,"confidential":1}));
    let selected = call(&client, "memory_export", json!({"privacy":"normal"}))
        .await
        .structured_content
        .unwrap();
    assert_eq!(selected["omitted"], json!({"confidential":1}));
    let output = server.run(&["export", "--privacy", "normal"]);
    let cli = String::from_utf8(output.stdout).unwrap();
    let tail = |text: &str| text.split_once('\n').unwrap().1.to_owned();
    assert_eq!(tail(&cli), tail(selected["jsonl"].as_str().unwrap()));
    for params in [
        json!({"privacy":1.0}),
        json!({"scope":null}),
        json!({"privacy":"private","scope":"cabinet"}),
    ] {
        let error = call(&client, "memory_export", params)
            .await
            .structured_content
            .unwrap();
        assert_eq!(error["error"]["code"], "invalid_argument");
        assert!(error.get("jsonl").is_none());
    }
    server.ok(&[
        "write",
        "new revision",
        "--id",
        added["memory"]["id"].as_str().unwrap(),
    ]);
    let db = rusqlite::Connection::open(server.home.path().join("memi.db")).unwrap();
    for (padding, expected) in [
        ("x".repeat(5 * 1024 * 1024), "5 MiB"),
        ("\"".repeat(2 * 1024 * 1024 + 128), "8 MiB"),
    ] {
        assert_eq!(
            db.execute(
                "UPDATE memory_versions SET snapshot_json=json_set(snapshot_json, '$.text', ?1)",
                [padding]
            )
            .unwrap(),
            1
        );
        let error = call(&client, "memory_export", json!({}))
            .await
            .structured_content
            .unwrap();
        assert_eq!(error["error"]["code"], "invalid_argument");
        let message = error["error"]["message"].as_str().unwrap();
        assert!(
            message.contains(expected) && message.contains("CLI"),
            "{error}"
        );
        assert!(error.get("jsonl").is_none());
    }
    cancel(client).await;
}

#[tokio::test]
async fn same_result_as_the_cli() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    server.ok(&["write", "one record", "--scope", "s"]);
    let client = unix(&server.home, "/mcp").await;
    assert_eq!(
        call(&client, "memory_query", json!({"scopes":["s"]}))
            .await
            .structured_content
            .unwrap(),
        server.ok(&["query", "--scope", "s"])
    );
    cancel(client).await;
}

#[tokio::test]
async fn demo_memories_round_trip_over_mcp() {
    let demo = include_str!("../docs/demo/memories.jsonl");
    let mut setup = String::new();
    let mut records = Vec::new();
    for (index, line) in demo.lines().enumerate() {
        let mut row: Value = serde_json::from_str(line).unwrap();
        match row["type"].as_str().unwrap() {
            "memory" => {
                records.push((index + 1, row.clone()));
                // Insights cannot be created by memory_write. Seed them for the patch path.
                if row["kind"] == "insight" {
                    row.as_object_mut().unwrap().remove("importance");
                    setup.push_str(&format!("{row}\n"));
                }
            }
            "header" | "scope" | "package" | "binding" | "entity" => {
                setup.push_str(line);
                setup.push('\n');
            }
            "relation" | "version" => {}
            other => panic!("unexpected demo row type: {other}"),
        }
    }
    let scores: Vec<_> = records
        .iter()
        .filter_map(|(_, row)| row.get("importance").cloned())
        .collect();
    assert!(scores.iter().any(|score| score.as_f64() == Some(0.8)));
    assert!(scores.iter().any(|score| score.as_f64() == Some(1.0)));
    let insights = records
        .iter()
        .filter(|(_, row)| row["kind"] == "insight")
        .count();
    assert!(insights > 0);

    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    let client = unix(&server.home, "/mcp/admin").await;
    let imported = call(&client, "memory_import", json!({"jsonl":setup}))
        .await
        .structured_content
        .unwrap();
    assert_eq!(imported["ok"], true, "demo setup: {imported}");
    assert_eq!(imported["imported"], insights);

    for (line, row) in records {
        let mut args = row.as_object().unwrap().clone();
        // Backup bookkeeping and lifecycle state are not writable attributes.
        let change_reason = args.remove("change_reason");
        for field in [
            "type",
            "id",
            "version",
            "created_at",
            "updated_at",
            "usage",
            "state",
            "status_reason",
            "invalidated_at",
            "consolidated_at",
        ] {
            args.remove(field);
        }
        if let Some(ty) = args.remove("memory_type") {
            args.insert("type".into(), ty);
        }
        let create = call(&client, "memory_write", json!(args)).await;
        let insight = row["kind"] == "insight";
        let (id, mut version) = if insight {
            assert!(error_text(&create).contains("insight is reserved for consolidation"));
            (row["id"].clone(), row["version"].as_i64().unwrap_or(1))
        } else {
            assert_ne!(
                create.is_error,
                Some(true),
                "demo line {line} create: {create:?}"
            );
            let created = create.structured_content.unwrap();
            assert_eq!(created["created"], true, "demo line {line}");
            let id = created["memory"]["id"].clone();
            assert_demo_memory(&client, line, "create", &id, 1, &args).await;
            (id, 1)
        };
        if let Some(score) = args.get("importance").and_then(Value::as_f64) {
            if !insight {
                // Change the persisted score first so a patch that ignores importance fails.
                let other = scores
                    .iter()
                    .find(|value| value.as_f64() != Some(score))
                    .unwrap();
                let seed = call(
                    &client,
                    "memory_write",
                    json!({"id":id,"expected_version":version,"importance":other}),
                )
                .await;
                assert_ne!(
                    seed.is_error,
                    Some(true),
                    "demo line {line} score seed: {seed:?}"
                );
                version += 1;
                assert_demo_memory(
                    &client,
                    line,
                    "score seed",
                    &id,
                    version,
                    json!({"importance":other}).as_object().unwrap(),
                )
                .await;
            }
            // Same fixture value, but an exponent token on the buffered patch path.
            args.insert(
                "importance".into(),
                serde_json::from_str(&format!("{score:e}")).unwrap(),
            );
        }
        // Only a replacement can carry the fixture's change_reason.
        if let Some(reason) = change_reason {
            args.insert("change_reason".into(), reason);
        }
        let expected = args.clone();
        let replacing = args.contains_key("change_reason");
        let operation = if replacing {
            args.insert("supersede".into(), id.clone());
            "supersede"
        } else {
            args.remove("scope");
            args.insert("id".into(), id.clone());
            "patch"
        };
        args.insert("expected_version".into(), json!(version));
        let change = call(&client, "memory_write", json!(args)).await;
        assert_ne!(
            change.is_error,
            Some(true),
            "demo line {line} {operation}: {change:?}"
        );
        let (stored_id, stored_version) = if replacing {
            let reply = change.structured_content.unwrap();
            assert_eq!(reply["previous"]["id"], id, "demo line {line}");
            assert_ne!(reply["memory"]["id"], id, "demo line {line}");
            (reply["memory"]["id"].clone(), 1)
        } else {
            (id, version + 1)
        };
        assert_demo_memory(
            &client,
            line,
            operation,
            &stored_id,
            stored_version,
            &expected,
        )
        .await;
    }
    cancel(client).await;
}

async fn assert_demo_memory(
    client: &Client,
    line: usize,
    operation: &str,
    id: &Value,
    version: i64,
    expected: &serde_json::Map<String, Value>,
) {
    let stored = call(client, "memory_get", json!({"ids":[id],"no_touch":true}))
        .await
        .structured_content
        .unwrap();
    let memory = &stored["memories"][0];
    let context = format!("demo line {line} after {operation}");
    assert_eq!(&memory["id"], id, "{context}");
    assert_eq!(memory["version"], version, "{context}");
    for (field, value) in expected {
        let actual = &memory[field];
        match field.as_str() {
            // memory_get omits empty authored text on typed records.
            "text" if value == "" => assert!(actual.is_null(), "{context}: {field}"),
            "importance" => {
                assert!(actual.is_number(), "{context}: importance is not numeric");
                assert_eq!(actual.as_f64(), value.as_f64(), "{context}: {field}");
            }
            "expires_at" => {
                let timestamp =
                    |v: &Value| chrono::DateTime::parse_from_rfc3339(v.as_str().unwrap()).unwrap();
                assert_eq!(timestamp(actual), timestamp(value), "{context}: {field}");
            }
            "entities" if expected.contains_key("type") => {
                // Typed reads append mentions projected from the separately checked fields.
                assert!(
                    actual
                        .as_array()
                        .unwrap()
                        .starts_with(value.as_array().unwrap()),
                    "{context}: {field}"
                );
            }
            _ => assert_eq!(actual, value, "{context}: {field}"),
        }
    }
}

#[tokio::test]
async fn json_write_importance() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    let client = unix(&server.home, "/mcp").await;
    let cli = |input: &Value| {
        let output = server.home.run_script(&format!(
            "printf '%s' '{input}' | \"$MEMI_BIN\" write --in -"
        ));
        support::server::value(&output)
    };
    let mut failures = Vec::new();
    let metadata: Value = serde_json::from_str(
        r#"{"integers":[9007199254740993,18446744073709551617],"decimal":0.6}"#,
    )
    .unwrap();
    for (number, score) in [(json!(0.6), 0.6), (json!(1), 1.0)] {
        for surface in ["CLI", "MCP"] {
            let scope = format!("{surface}:{number}");
            let seed =
                |text| server.ok(&["write", "--scope", &scope, text])["memory"]["id"].clone();
            for (name, args) in [
                (
                    "single",
                    json!({"scope":scope,"text":"single","importance":number,"metadata":metadata}),
                ),
                (
                    "batch",
                    json!({"scope":scope,"writes":[{"text":"nested","importance":number},{"text":"endpoint","importance":0}]}),
                ),
                (
                    "patch",
                    json!({"id":seed("patch target"),"expected_version":1,"importance":number}),
                ),
                (
                    "supersede",
                    json!({"supersede":seed("supersede target"),"text":"replacement","importance":number}),
                ),
            ] {
                let reply = if surface == "CLI" {
                    cli(&args)
                } else {
                    call(&client, "memory_write", args)
                        .await
                        .structured_content
                        .unwrap()
                };
                let memory = if name == "batch" {
                    &reply["items"][0]["memory"]
                } else {
                    &reply["memory"]
                };
                if memory["importance"].as_f64() != Some(score) {
                    failures.push(format!("{surface} {name} {number}: {reply}"));
                } else if name == "batch" {
                    assert_eq!(
                        reply["items"][1]["memory"]["importance"].as_f64(),
                        Some(0.0)
                    );
                } else if name == "single" {
                    assert_eq!(memory["metadata"], metadata);
                }
            }
        }
    }
    let spoof = json!({"$serde_json::private::Number":"0.6"});
    for input in [
        json!({"scope":"d","text":"spoof","importance":spoof}),
        json!({"scope":"d","writes":[{"text":"spoof","importance":spoof}]}),
    ] {
        assert_eq!(cli(&input)["error"]["code"], "invalid_argument");
        tool_fault(&client, "memory_write", input, "invalid_argument").await;
    }
    cancel(client).await;
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[tokio::test]
async fn json_write_importance_at_consolidation_and_import() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    let client = unix(&server.home, "/mcp/admin").await;
    let mut failures = Vec::new();
    for (number, expected) in [("6e-1", 0.6), ("1", 1.0)] {
        let source = server.ok(&["write", "source", "--allow-duplicate"])["memory"]["id"].clone();
        let reply = call(
            &client,
            "memory_consolidate",
            json!({
                "source_ids":[source], "summary":"summary", "insight":"insight",
                "importance":serde_json::from_str::<Value>(number).unwrap(),
            }),
        )
        .await
        .structured_content
        .unwrap();
        if reply["memory"]["importance"].as_f64() != Some(expected) {
            failures.push(format!("MCP consolidate {number}: {reply}"));
        }
    }

    let time = "2025-01-01T00:00:00Z";
    let header = json!({"type":"header", "format":"memi-export", "version":4,
        "schema":4, "exported_at":time});
    for (index, surface) in ["CLI", "MCP"].into_iter().enumerate() {
        let id = format!("01940000-0000-7000-8000-{index:012x}");
        let memory = format!(
            r#"{{"type":"memory","id":"{id}","scope":"imported","text":"{surface}","created_at":"{time}","importance":6e-1}}"#,
        );
        let mut snapshot = server.ok(&["write", "snapshot"])["memory"].clone();
        snapshot["id"] = json!(id);
        snapshot["scope"] = json!("imported");
        snapshot["importance"] = serde_json::from_str("4e-1").unwrap();
        let version =
            json!({"type":"version","id":id,"version":1,"snapshot":snapshot,"replaced_at":time});
        let integer_id = format!("01940000-0000-7001-8000-{index:012x}");
        let integer = format!(
            r#"{{"type":"memory","id":"{integer_id}","scope":"imported","text":"{surface} integer","created_at":"{time}","importance":1}}"#,
        );
        let vectors = format!(
            r#"{{"type":"vectors","id":"{id}","embedding":{{"model":"test","dims":2,"fingerprint":"test"}},"chunks":[[6e-1,1]]}}"#,
        );
        let jsonl = format!("{header}\n{memory}\n{version}\n{integer}\n{vectors}\n");
        let reply = if surface == "CLI" {
            let path = server.home.path().join("decimal.jsonl");
            fs::write(&path, jsonl).unwrap();
            support::server::value(&server.run(&["import", "--in", path.to_str().unwrap()]))
        } else {
            call(&client, "memory_import", json!({"jsonl":jsonl}))
                .await
                .structured_content
                .unwrap()
        };
        if reply["imported"] != 2 || reply["ok"] != true {
            failures.push(format!("{surface} import: {reply}"));
            continue;
        }
        let memories = server.ok(&["get", &id, &integer_id]);
        assert_eq!(memories["memories"][0]["importance"].as_f64(), Some(0.6));
        assert_eq!(memories["memories"][1]["importance"].as_f64(), Some(1.0));
        let history = server.ok(&["history", &id]);
        assert_eq!(
            history["versions"][0]["snapshot"]["importance"].as_f64(),
            Some(0.4)
        );
    }
    cancel(client).await;
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[cfg(feature = "lua")]
#[tokio::test]
async fn json_write_importance_from_lua() {
    let server = with_config("[lua]\nenabled = true\n");
    let client = unix(&server.home, "/mcp/admin").await;
    let script = r#"
local n = args.importance
local single = memi.write({scope='d', text='single', importance=n}).memory
local batch = memi.write({scope='d', writes={{text='batch', importance=n}, {text='integer', importance=1}}}).items
local patched = memi.write({id=single.id, importance=n}).memory
local replaced = memi.write({supersede=patched.id, text='replacement', importance=n}).memory
return {single.importance, batch[1].memory.importance, batch[2].memory.importance, patched.importance, replaced.importance}
"#;
    let file = server.home.path().join("importance.lua");
    fs::write(&file, script).unwrap();
    for (input, expected) in [(json!(0.6), 0.6), (json!(0), 0.0)] {
        let parameters = json!({"importance":input});
        let cli = server.ok(&[
            "lua",
            "eval",
            "--dry-run",
            "--scope",
            "d",
            "--in",
            file.to_str().unwrap(),
            "--parameters",
            &parameters.to_string(),
        ]);
        let mcp = call(
            &client,
            "memory_lua_write",
            json!({"lua":script,"scopes":["d"],"dry_run":true,"parameters":parameters}),
        )
        .await
        .structured_content
        .unwrap();
        for reply in [cli, mcp] {
            assert_eq!(reply["ok"], true, "{reply}");
            let scores: Vec<_> = reply["value"]
                .as_array()
                .unwrap()
                .iter()
                .map(|value| value.as_f64().unwrap())
                .collect();
            assert_eq!(scores, [expected, expected, 1.0, expected, expected]);
        }
    }
    cancel(client).await;
}

#[tokio::test]
async fn default_toolset() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    let client = unix(&server.home, "/mcp/default").await;
    let catalog = tools(&client).await;
    assert_eq!(catalog.len(), 7);
    assert!(catalog.iter().all(|tool| {
        memi::ops::CATALOG
            .iter()
            .any(|op| op.tool == tool.name && matches!(op.toolset, memi::ops::Toolset::Agent))
    }));
    cancel(client).await;
}

#[tokio::test]
async fn all_tools() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    let client = unix(&server.home, "/mcp/admin").await;
    let tools = tools(&client).await;
    for name in [
        "memory_purge",
        "memory_embeddings",
        "memory_graph",
        "memory_used",
        "memory_doctor",
    ] {
        assert!(tools.iter().any(|tool| tool.name == name), "{name}");
    }
    cancel(client).await;
}

#[tokio::test]
async fn web_snapshot_fields_are_not_in_mcp_output() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    let record = server.ok(&["write", "--entity", "person:sculptor", "A clay tile"]);
    let id = record["memory"]["id"].as_str().unwrap();
    let client = unix(&server.home, "/mcp/admin").await;
    let reply = call(&client, "memory_graph", json!({"node":"person:sculptor"})).await;
    let graph = reply.structured_content.unwrap();
    assert!(graph.get("memories").is_none());
    assert_eq!(graph["nodes"][0]["memories"], 1);
    assert_eq!(graph["nodes"][1]["id"], id);
    assert_eq!(graph["nodes"][1]["scope"], "global");
    assert_eq!(graph["edges"].as_array().unwrap().len(), 1);
    assert_eq!(graph["truncated"], false);
    assert_eq!(graph, server.ok(&["graph", "person:sculptor"]));
    let text = &reply.content[0].as_text().unwrap().text;
    let cli = server.run(&["--text", "graph", "person:sculptor"]);
    assert!(cli.status.success());
    assert_eq!(text.trim(), String::from_utf8(cli.stdout).unwrap().trim());

    let reply = call(&client, "memory_stats", json!({})).await;
    let stats = reply.structured_content.unwrap();
    assert!(stats["scopes"]["global"].is_object());
    assert!(stats.get("record_types").is_none()); // Overview members are web-only.
    cancel(client).await;
}

#[tokio::test]
async fn admin_can_set_and_clear_a_visible_scope_description() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    remember_in(&server, "docs", "pump manual", &[]);
    let admin = unix(&server.home, "/mcp/admin").await;
    assert!(
        tools(&admin)
            .await
            .iter()
            .any(|t| t.name == "memory_describe_scope")
    );
    let reader = unix(&server.home, "/mcp/default").await;
    assert!(
        !tools(&reader)
            .await
            .iter()
            .any(|t| t.name == "memory_describe_scope")
    );
    for (given, expected) in [
        ("Service manuals", json!("Service manuals")),
        ("", Value::Null),
    ] {
        let updated = call(
            &admin,
            "memory_describe_scope",
            json!({"name":"docs","description":given}),
        )
        .await
        .structured_content
        .unwrap();
        assert_eq!(updated["changed"], true);
        let repeated = call(
            &admin,
            "memory_describe_scope",
            json!({"name":"docs","description":given}),
        )
        .await
        .structured_content
        .unwrap();
        assert_eq!(repeated["changed"], false);
        let listed = call(&reader, "memory_catalog", json!({"section":"scopes"}))
            .await
            .structured_content
            .unwrap();
        let rows = listed["scopes"].as_array().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["scope"], "docs");
        assert_eq!(rows[0]["description"], expected);
        assert_eq!(rows[0]["live"], 1);
    }
    tool_fault(
        &admin,
        "memory_describe_scope",
        json!({"name":"unknown","description":"New"}),
        "not_found",
    )
    .await;
    cancel(reader).await;
    cancel(admin).await;
}

#[tokio::test]
async fn scope_privacy_discovery_across_cli_mcp_and_resources() {
    let home = TestHome::new();
    fs::write(
        home.path().join("config.toml"),
        "[mcp.profiles.discovery]\nscopes = ['fixture:*']\ndefault_scope = 'fixture:closed'\nprivacy = 'private'\n",
    )
    .unwrap();
    let mut server = TestServer::start(home.clone(), &["--mcp"], &[]);
    for scope in [
        "fixture:open",
        "fixture:limited",
        "fixture:closed",
        "outside",
    ] {
        remember_in(&server, scope, "Fixture record", &["--pin"]);
    }
    let edit =
        |scope, privacy| server.ok(&["maintenance", "describe-scope", scope, "--privacy", privacy]);
    assert_eq!(edit("fixture:limited", "private")["privacy"], "private");
    assert_eq!(
        edit("fixture:closed", "confidential")["privacy"],
        "confidential"
    );
    let description = server.ok(&[
        "maintenance",
        "describe-scope",
        "fixture:closed",
        "--description",
        "Fixture detail",
    ]);
    assert_eq!(description["privacy"], "confidential");
    assert!(server.stop().success());
    let server = TestServer::start(home, &["--mcp", "--allow-scope", "fixture:*"], &[]);
    let cli = server.ok(&["catalog", "--scopes", "--privacy", "private"]);
    let rows = cli["scopes"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(
        rows[0],
        json!({"scope":"fixture:closed","privacy":"confidential"})
    );
    for (row, privacy) in rows[1..].iter().zip(["private", "normal"]) {
        assert_eq!(row["privacy"], privacy);
        assert_eq!(row["live"], 1);
        assert_eq!(row["description"], Value::Null);
        assert!(row["updated_at"].is_string());
    }
    let reader = unix(&server.home, "/mcp/discovery").await;
    let catalog = |args| async {
        call(&reader, "memory_catalog", args)
            .await
            .structured_content
            .unwrap()
    };
    assert_eq!(catalog(json!({"section":"scopes"})).await, cli);
    assert_eq!(
        catalog(json!({"section":"scopes","privacy":"private"})).await,
        cli
    );
    let hidden = catalog(json!({"section":"scopes","privacy":"normal","all":true})).await;
    assert_eq!(
        hidden["scopes"][1],
        json!({"scope":"fixture:limited","privacy":"private"})
    );
    let full = catalog(json!({"section":"scopes","privacy":"confidential"})).await;
    assert_eq!(full["scopes"][0]["description"], "Fixture detail");
    let exact = catalog(json!({"section":"scopes","scope":"fixture:closed"})).await;
    assert_eq!(exact["scopes"], json!([full["scopes"][0]]));
    assert_eq!(catalog(json!({"section":"scopes"})).await, cli);
    let (list, _) = read_resource(&reader, "memi://scopes").await;
    assert_eq!(serde_json::from_str::<Value>(&list).unwrap(), cli["scopes"]);
    let resources = timeout(BOUND, reader.list_all_resources())
        .await
        .unwrap()
        .unwrap();
    assert!(
        resources
            .iter()
            .any(|r| r.uri == "memi://scopes/fixture%3Aclosed/context")
    );
    assert!(!resources.iter().any(|r| r.uri.contains("outside")));
    assert!(
        read_resource(&reader, "memi://scopes/fixture%3Aclosed/context")
            .await
            .0
            .contains("Fixture record")
    );
    let admin = unix(&server.home, "/mcp/admin").await;
    let invalid_levels = [
        json!("unknown"),
        json!(null),
        json!({"private":null}),
        serde_json::from_str("1.0").unwrap(),
        serde_json::from_str("1e0").unwrap(),
    ];
    for privacy in invalid_levels {
        tool_fault(
            &admin,
            "memory_describe_scope",
            json!({"name":"fixture:closed","privacy":privacy}),
            "invalid_argument",
        )
        .await;
        tool_fault(
            &reader,
            "memory_catalog",
            json!({"section":"scopes","privacy":privacy}),
            "invalid_argument",
        )
        .await;
    }
    tool_fault(
        &admin,
        "memory_describe_scope",
        json!({"name":"fixture:closed"}),
        "invalid_argument",
    )
    .await;
    for (name, code) in [
        ("fixture:unknown", "not_found"),
        ("outside", "permission_denied"),
    ] {
        tool_fault(
            &admin,
            "memory_describe_scope",
            json!({"name":name,"privacy":"private"}),
            code,
        )
        .await;
    }
    let reset = call(
        &admin,
        "memory_describe_scope",
        json!({"name":"fixture:closed","privacy":"normal"}),
    )
    .await
    .structured_content
    .unwrap();
    assert_eq!(reset["changed"], true);
    assert_eq!(reset["privacy"], "normal");
    assert_eq!(reset["description"], "Fixture detail");
    let db = rusqlite::Connection::open(server.home.path().join("memi.db")).unwrap();
    let overrides: i64 = db
        .query_row("SELECT count(*) FROM scope_privacy", [], |r| r.get(0))
        .unwrap();
    assert_eq!(overrides, 1);
    cancel(reader).await;
    cancel(admin).await;
}

#[tokio::test]
async fn vocabulary_and_entity_changes_are_admin_tools() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    for (path, admin) in [("/mcp/default", false), ("/mcp/admin", true)] {
        let client = unix(&server.home, path).await;
        let listed = tools(&client).await;
        let has = |name: &str| listed.iter().any(|tool| tool.name == name);
        assert!(has("memory_catalog"), "{path}");
        assert_eq!(has("memory_package"), admin, "{path}");
        assert_eq!(has("memory_saved"), admin, "{path}");
        assert_eq!(has("memory_entity"), admin, "{path}");
        cancel(client).await;
    }
}

#[tokio::test]
async fn okf_sync_uses_existing_mcp_action() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    let client = unix(&server.home, "/mcp/admin").await;
    let folder = server.home.path().join("bundle");
    fs::create_dir(&folder).unwrap();
    fs::write(
        folder.join("My page.md"),
        "---\ntype: Metric\ndescription: Author words\n---\n# Hidden body",
    )
    .unwrap();
    let reply = call(
        &client,
        "memory_sources",
        json!({"action":"sync", "path":folder,
        "scope":"reading", "source":"docs", "format":"okf", "base_url":"https://example.org/docs"}),
    )
    .await;
    assert_ne!(reply.is_error, Some(true), "{reply:?}");
    assert_eq!(reply.structured_content.unwrap()["created"], 1);
    let rows = server.ok(&["query", "--scope", "reading"]);
    let page = &rows["items"][0];
    assert_eq!(
        page["fields"]["place"],
        "https://example.org/docs/My%20page.md"
    );
    assert_eq!(page["fields"]["author_description"], "Author words");
    assert!(page["text"].is_null());
    cancel(client).await;
}

#[tokio::test]
async fn admin_tool_annotations() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    let client = unix(&server.home, "/mcp/admin").await;
    let listed = tools(&client).await;
    for (name, destructive, idempotent) in [
        ("memory_package", true, true),
        ("memory_entity", true, true),
        ("memory_saved", true, false),
    ] {
        let tool = listed.iter().find(|tool| tool.name == name).unwrap();
        let annotation = tool.annotations.as_ref().unwrap();
        assert_eq!(annotation.read_only_hint, Some(false), "{name}");
        assert_eq!(annotation.idempotent_hint, Some(idempotent), "{name}");
        assert_eq!(annotation.destructive_hint, Some(destructive), "{name}");
    }
    for name in ["memory_catalog", "memory_query"] {
        let tool = listed.iter().find(|tool| tool.name == name).unwrap();
        let annotation = tool.annotations.as_ref().unwrap();
        assert_eq!(annotation.read_only_hint, Some(true), "{name}");
    }
    cancel(client).await;
}

#[tokio::test]
async fn recall_result() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    let ids = ["blue seagull", "silver seagull"].map(|summary| {
        server.ok(&["write", summary, "--summary", summary])["memory"]["id"]
            .as_str()
            .unwrap()
            .to_owned()
    });
    let client = unix(&server.home, "/mcp").await;
    let result = call(&client, "memory_recall", json!({"query":"seagull"})).await;
    let value = result.structured_content.unwrap();
    assert_eq!(value["results"].as_array().unwrap().len(), 2);
    assert_eq!(result.content.len(), 1);
    let text = &result.content[0].as_text().unwrap().text;
    for (id, summary) in ids.iter().zip(["blue seagull", "silver seagull"]) {
        assert!(text.contains(id) && text.contains(summary));
    }
    cancel(client).await;
}

#[tokio::test]
async fn unknown_memory() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    let client = unix(&server.home, "/mcp").await;
    tool_fault(
        &client,
        "memory_get",
        json!({"ids":["00000000-0000-7000-8000-000000000000"]}),
        "not_found",
    )
    .await;
    cancel(client).await;
}

#[tokio::test]
async fn read_only_tools_for_plan_modes() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    let client = unix(&server.home, "/mcp").await;
    for tool in tools(&client).await {
        let name = tool.name.strip_prefix("memory_").unwrap();
        let annotation = tool.annotations.unwrap();
        let readonly = ["recall", "context", "get", "query", "history", "catalog"].contains(&name);
        assert_eq!(annotation.read_only_hint, Some(readonly), "{name}");
        assert_eq!(annotation.destructive_hint, Some(name == "write"), "{name}");
        assert_eq!(annotation.idempotent_hint, Some(readonly), "{name}");
        assert_eq!(annotation.open_world_hint, Some(false));
    }
    cancel(client).await;
}

#[tokio::test]
async fn read_only_listing() {
    let server = with_config("[mcp.profiles.plan]\ntoolset = 'all'\nread_only = true\n");
    let client = unix(&server.home, "/mcp/plan").await;
    assert!(
        tools(&client)
            .await
            .iter()
            .all(|tool| tool.annotations.as_ref().unwrap().read_only_hint == Some(true))
    );
    assert!(
        !tools(&client)
            .await
            .iter()
            .any(|tool| tool.name == "memory_write")
    );
    tool_fault(
        &client,
        "memory_write",
        json!({"writes":[{"text":"first batched write"},{"text":"second batched write"}]}),
        "read_only",
    )
    .await;
    cancel(client).await;
    assert_eq!(server.ok(&["query", "--scope", "*"])["items"], json!([]));
}

#[tokio::test]
async fn purge_without_confirmation() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    let ids = ["first", "second"].map(|text| {
        server.ok(&["write", text])["memory"]["id"]
            .as_str()
            .unwrap()
            .to_owned()
    });
    server.ok(&["maintenance", "forget", &ids[0], &ids[1]]);
    let client = unix(&server.home, "/mcp/admin").await;
    tool_fault(
        &client,
        "memory_purge",
        json!({"ids":ids}),
        "confirmation_required",
    )
    .await;
    assert_eq!(
        server.ok(&["get", "--include-forgotten", &ids[0], &ids[1]])["memories"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    cancel(client).await;
}

#[tokio::test]
async fn no_embedding_endpoint() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    let client = unix(&server.home, "/mcp").await;
    assert!(
        client
            .peer_info()
            .unwrap()
            .instructions
            .as_ref()
            .unwrap()
            .contains("keyword-only because no embedding endpoint is configured")
    );
    let id = server.ok(&["write", "disabled wait"])["memory"]["id"].clone();
    cancel(client).await;
    let client = unix(&server.home, "/mcp/admin").await;
    let value = call(&client, "memory_wait", json!({"ids":[id]}))
        .await
        .structured_content
        .unwrap();
    assert_eq!(value["timed_out"], false);
    assert_eq!(value["memories"][0]["embedding"]["state"], "disabled");
    cancel(client).await;
}

#[path = "support/fake_embedder.rs"]
mod fake_embedder;

#[tokio::test]
async fn wait_gives_up() {
    let home = TestHome::new();
    let fake = fake_embedder::FakeEmbedder::start();
    fake.configure(|b| b.errors = vec![(503, "down".into()); 8].into());
    home.embedding_config(&fake.url, "");
    let server = TestServer::start(home, &["--mcp"], &[]);
    let id = server.ok(&["write", "slow wait"])["memory"]["id"].clone();
    let client = unix(&server.home, "/mcp/admin").await;
    let started = std::time::Instant::now();
    let reply = call(&client, "memory_wait", json!({"ids":[id],"timeout":"2s"}))
        .await
        .structured_content
        .unwrap();
    assert!(started.elapsed() >= Duration::from_secs(2));
    assert_eq!(reply["timed_out"], true);
    assert_eq!(reply["memories"][0]["embedding"]["state"], "pending");
    tool_fault(
        &client,
        "memory_wait",
        json!({"ids":[id],"timeout":"301s"}),
        "invalid_argument",
    )
    .await;
    cancel(client).await;
}

#[tokio::test]
async fn cancelled_wait() {
    let home = TestHome::new();
    let fake = fake_embedder::FakeEmbedder::start();
    fake.configure(|b| b.latency = Duration::from_millis(650));
    home.embedding_config(&fake.url, "");
    let server = TestServer::start(home, &["--mcp"], &[]);
    let client = unix(&server.home, "/mcp/admin").await;
    let record = server.ok(&["write", "cancel then embed"]);
    let id = record["memory"]["id"].as_str().unwrap();
    timeout(BOUND, async {
        let args = json!({"ids":[id],"timeout":"60s"});
        let request = ClientRequest::CallToolRequest(CallToolRequest::new(
            CallToolRequestParams::new("memory_wait")
                .with_arguments(args.as_object().unwrap().clone()),
        ));
        let handle = client
            .send_cancellable_request(request, rmcp::service::PeerRequestOptions::no_options())
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(100)).await;
        handle.cancel(None).await.unwrap();
    })
    .await
    .unwrap();
    server.wait_embedding(id, "embedded");
    cancel(client).await;
}

async fn read_resource(client: &Client, uri: &str) -> (String, String) {
    resource_request(client, ReadResourceRequestParams::new(uri)).await
}

async fn resource_request(client: &Client, request: ReadResourceRequestParams) -> (String, String) {
    let reply = timeout(BOUND, client.read_resource(request))
        .await
        .unwrap()
        .unwrap();
    let [
        ResourceContents::TextResourceContents {
            text, mime_type, ..
        },
    ] = reply.contents.as_slice()
    else {
        panic!("expected one text resource");
    };
    (text.clone(), mime_type.clone().unwrap())
}

#[tokio::test]
async fn read_a_context_resource() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    let id = server.ok(&[
        "write",
        "briefing for this app",
        "--scope",
        "my app",
        "--pin",
    ])["memory"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let client = unix(&server.home, "/mcp").await;
    let uri = "memi://scopes/my%20app/context";
    let resources = timeout(BOUND, client.list_all_resources())
        .await
        .unwrap()
        .unwrap();
    assert!(resources.iter().any(|resource| resource.uri == uri));
    let (text, mime) = read_resource(&client, uri).await;
    assert_eq!(mime, "text/markdown");
    let cli = server.run(&["--text", "context", "--scope", "my app"]);
    assert!(cli.status.success());
    assert_eq!(format!("{text}\n"), String::from_utf8(cli.stdout).unwrap());
    let (memory, mime) = read_resource(&client, &format!("memi://memories/{id}")).await;
    assert_eq!(mime, "application/json");
    assert_eq!(serde_json::from_str::<Value>(&memory).unwrap()["id"], id);
    let mut snapshot = server.ok(&["get", "--no-touch", &id]);
    let until = tokio::time::Instant::now() + BOUND;
    while snapshot["memories"][0]["usage"]["access_count"] != 1 {
        assert!(tokio::time::Instant::now() < until, "{snapshot}");
        tokio::time::sleep(Duration::from_millis(25)).await;
        snapshot = server.ok(&["get", "--no-touch", &id]);
    }
    let (_, mime) = read_resource(&client, "memi://scopes/my%20app/stats").await;
    assert_eq!(mime, "application/json");
    cancel(client).await;
}

#[tokio::test]
async fn disallowed_scope() {
    let server =
        with_config("[mcp.profiles.work]\nscopes = ['work:*']\ndefault_scope = 'work:inbox'\n");
    let id = server.ok(&["write", "hidden from work scope", "--scope", "global"])["memory"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let client = unix(&server.home, "/mcp/work").await;
    let listed = timeout(BOUND, client.list_all_resources())
        .await
        .unwrap()
        .unwrap();
    assert!(
        !listed
            .iter()
            .any(|resource| resource.uri.contains("global"))
    );
    for uri in [
        "memi://scopes/global/context".to_owned(),
        format!("memi://memories/{id}"),
    ] {
        let error = timeout(
            BOUND,
            client.read_resource(ReadResourceRequestParams::new(uri)),
        )
        .await
        .unwrap()
        .unwrap_err()
        .to_string();
        assert!(
            error.contains("permission_denied") && !error.contains("hidden from work scope"),
            "{error}"
        );
    }
    cancel(client).await;
}

#[tokio::test]
async fn mcp_retention_preview_and_confirmation_share_the_write_checks() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    let client = unix(&server.home, "/mcp/admin").await;
    let mut definition = json!({"name":"samples","description":"Synthetic","types":{"sample_note":{
        "kind":"note","description":"Sample","behavior":"record"}}});
    let apply = |definition: Value, dry_run: bool, confirm: bool| {
        call(
            &client,
            "memory_package",
            json!({"action":"apply","definition":definition,"dry_run":dry_run,"confirm":confirm}),
        )
    };
    assert_ne!(
        apply(definition.clone(), false, false).await.is_error,
        Some(true)
    );
    server.ok(&["package", "bind", "samples", "*"]);
    let row = server.ok(&["write", "--type", "sample_note", "Synthetic note"]);
    let id = row["memory"]["id"].as_str().unwrap();
    definition["types"]["sample_note"]["expire"] = json!({"after":"1d"});
    let preview = apply(definition.clone(), true, false)
        .await
        .structured_content
        .unwrap();
    assert_eq!(preview["preview"]["groups"][0]["expiring_later"], 1);
    assert!(server.ok(&["get", id])["memories"][0]["expires_at"].is_null());
    assert!(
        error_text(&apply(definition.clone(), false, false).await)
            .contains("confirmation_required")
    );
    assert_ne!(apply(definition, false, true).await.is_error, Some(true));
    assert_eq!(
        server.ok(&["get", id])["memories"][0]["expires_at_source"],
        "type"
    );
    cancel(client).await;
}

#[tokio::test]
async fn mcp_embedding_coverage_excludes_visible_types_only() {
    let home = TestHome::new();
    let fake = fake_embedder::FakeEmbedder::start();
    home.embedding_config(&fake.url, "");
    let server = TestServer::start(home, &["--mcp"], &[]);
    let file = server.home.path().join("embed.toml");
    fs::write(&file, "name = 'samples'\ndescription = 'Synthetic'\n[types.sample_note]\nkind = 'note'\ndescription = 'Sample'\nbehavior = 'record'\nembed = false\n").unwrap();
    server.ok(&["package", "apply", "--in", file.to_str().unwrap()]);
    server.ok(&["package", "bind", "samples", "*"]);
    for scope in ["open", "hidden"] {
        server.ok(&[
            "write",
            "--scope",
            scope,
            "--type",
            "sample_note",
            "Synthetic note",
        ]);
    }
    server.ok(&[
        "maintenance",
        "describe-scope",
        "hidden",
        "--privacy",
        "confidential",
    ]);
    let client = unix(&server.home, "/mcp").await;
    let (body, _) = read_resource(&client, "memi://health").await;
    let health: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(health["embedding"]["excluded"], 1);
    assert_eq!(health["embedding"]["eligible"], 0);
    assert_eq!(health["embedding"]["failed"], 0);
    assert_eq!(health["embedding"]["pending"], 0);
    assert!(!body.contains("hidden"));
    cancel(client).await;
}

#[tokio::test]
async fn health_resource() {
    let home = TestHome::new();
    let fake = fake_embedder::FakeEmbedder::start();
    fake.configure(|b| b.errors = vec![(503, "down".into()); 20].into());
    home.embedding_config(&fake.url, "");
    let server = TestServer::start(home, &["--mcp"], &[]);
    for text in ["one", "two", "three"] {
        server.ok(&["write", text]);
    }
    let client = unix(&server.home, "/mcp").await;
    assert!(
        timeout(BOUND, client.list_all_resources())
            .await
            .unwrap()
            .unwrap()
            .iter()
            .any(|r| r.uri == "memi://health")
    );
    timeout(BOUND, async {
        loop {
            let (body, mime) = read_resource(&client, "memi://health").await;
            assert_eq!(mime, "application/json");
            let health: Value = serde_json::from_str(&body).unwrap();
            if health["embedding"]["state"] == "degraded" {
                assert_eq!(health["version"], memi::VERSION);
                assert!(health["uptime_secs"].is_u64());
                assert_eq!(health["store"], "ok");
                let embedding = &health["embedding"];
                assert_eq!(embedding["pending"], 3);
                assert_eq!(embedding["failed"], 0);
                assert_eq!(embedding["model"], "embeddinggemma-2");
                assert_eq!(embedding["dims"], 768);
                assert!(embedding["last_error"].is_object());
                assert!(embedding["worker"].is_string());
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap();
    cancel(client).await;
}

async fn prompt(client: &Client, name: &str, args: Value) -> String {
    let request =
        GetPromptRequestParams::new(name).with_arguments(args.as_object().unwrap().clone());
    let reply = timeout(BOUND, client.get_prompt(request))
        .await
        .unwrap()
        .unwrap();
    reply
        .messages
        .iter()
        .map(|message| message.content.as_text().unwrap().text.as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

#[tokio::test]
async fn consolidate_prompt() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    let summaries = ["first candidate", "second candidate", "third candidate"];
    let ids = summaries.map(|text| {
        server.ok(&["write", text, "--scope", "notes"])["memory"]["id"]
            .as_str()
            .unwrap()
            .to_owned()
    });
    let client = unix(&server.home, "/mcp/admin").await;
    let listed = timeout(BOUND, client.list_all_prompts())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(listed.len(), 4);
    // Ordinary agents are not offered the consolidation prompt.
    let agent = unix(&server.home, "/mcp").await;
    let offered = timeout(BOUND, agent.list_all_prompts())
        .await
        .unwrap()
        .unwrap();
    assert!(offered.iter().all(|prompt| prompt.name != "consolidate"));
    cancel(agent).await;
    let text = prompt(&client, "consolidate", json!({"scope":"notes"})).await;
    assert!(text.contains("memory_consolidate"));
    for (id, summary) in ids.iter().zip(summaries) {
        assert!(text.contains(id) && text.contains(summary), "{text}");
    }
    cancel(client).await;
}

#[tokio::test]
async fn recall_answer_prompt() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    let ids = ["puffin burrows", "puffin diet"].map(|text| {
        server.ok(&["write", text])["memory"]["id"]
            .as_str()
            .unwrap()
            .to_owned()
    });
    let client = unix(&server.home, "/mcp").await;
    let text = prompt(
        &client,
        "recall_answer",
        json!({"question":"What do puffins do?"}),
    )
    .await;
    assert!(!text.contains("memory_used") && text.contains("Cite the memory IDs"));
    assert!(ids.iter().all(|id| text.contains(id)), "{text}");
    cancel(client).await;
}

#[tokio::test]
async fn outdated_reference_is_visible_in_mcp_rows_and_start_prompt() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    let id = support::server::stale_okf_reference(&server, "reading");
    let client = unix(&server.home, "/mcp").await;
    for (name, args) in [
        ("memory_query", json!({"scopes":["reading"]})),
        (
            "memory_recall",
            json!({"scopes":["reading"], "query":"quarterly checklist", "mode":"keyword"}),
        ),
    ] {
        let reply = call(&client, name, args).await;
        assert_ne!(reply.is_error, Some(true), "{reply:?}");
        let text = text_block(&reply);
        assert!(
            text.contains("Quarterly sales [outdated]") && text.contains(&id),
            "{text}"
        );
    }
    let text = prompt(&client, "session_start", json!({"scope":"reading"})).await;
    assert!(text.contains("Quarterly sales [outdated]"), "{text}");
    let reply = call(
        &client,
        "memory_write",
        json!({"id":id,"text":"Use the quarterly checklist"}),
    )
    .await;
    assert_ne!(reply.is_error, Some(true), "{reply:?}");
    assert_eq!(
        reply.structured_content.unwrap()["memory"]["fields"]["outdated"],
        false
    );
    cancel(client).await;
}

#[tokio::test]
async fn session_start_prompt() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    server.ok(&["write", "a pinned note", "--pin", "--scope", "work"]);
    server.ok(&[
        "write",
        "an unpinned note",
        "--scope",
        "work",
        "--importance",
        "high",
    ]);
    let client = unix(&server.home, "/mcp").await;
    let text = prompt(&client, "session_start", json!({"scope":"work"})).await;
    let briefing = read_resource(&client, "memi://scopes/work/context").await.0;
    assert!(text.starts_with(&briefing));
    assert!(text.find("a pinned note").unwrap() < text.find("an unpinned note").unwrap());
    cancel(client).await;
}

#[tokio::test]
async fn capture_prompt() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    server.ok(&[
        "write",
        "existing scoped evidence",
        "--pin",
        "--scope",
        "work",
    ]);
    let client = unix(&server.home, "/mcp").await;
    let text = prompt(
        &client,
        "capture",
        json!({"scope":"work","text":"A source fact"}),
    )
    .await;
    for piece in [
        "A source fact",
        "durable facts",
        "memory_write",
        "existing scoped evidence",
    ] {
        assert!(text.contains(piece));
    }
    // Suggested without forcing a type, and not offered to a reader.
    assert!(!text.contains("type is required"), "{text}");
    let reader = unix(&server.home, "/mcp/reader").await;
    let offered = timeout(BOUND, reader.list_all_prompts())
        .await
        .unwrap()
        .unwrap();
    assert!(offered.iter().all(|prompt| prompt.name != "capture"));
    cancel(reader).await;
    cancel(client).await;
}

#[tokio::test]
async fn skill_listing() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    let client = unix(&server.home, "/mcp").await;
    assert!(client.peer_info().unwrap().capabilities.supports_skills());
    let skills = timeout(BOUND, client.list_all_skills())
        .await
        .unwrap()
        .unwrap();
    let [skill] = skills.as_slice() else {
        panic!("expected one skill");
    };
    assert_eq!(skill.name(), "memi");
    skill.validate().unwrap();
    let result = timeout(
        BOUND,
        client.get_skill(GetSkillRequestParams::new(&skill.uri)),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(&result.skill, skill);
    let (text, mime) = read_resource(&client, &skill.uri).await;
    assert_eq!(mime, "text/markdown");
    assert_eq!(text, include_str!("../skills/memi/SKILL.md"));
    cancel(client).await;
}

#[tokio::test]
async fn documented_connections() {
    let docs = include_str!("../docs/reference/mcp.md");
    let profile = docs
        .split_once("```toml\n")
        .unwrap()
        .1
        .split_once("```")
        .unwrap()
        .0;
    for token in [None, Some("example-token")] {
        let home = TestHome::new();
        let auth = token.map_or_else(String::new, |token| format!("mcp_token = {token:?}\n"));
        fs::write(
            home.path().join("config.toml"),
            format!("[server]\nmcp = true\n{auth}\n{profile}"),
        )
        .unwrap();
        let server = TestServer::start(home, &[], &[]);
        let client = unix(&server.home, "/mcp").await;
        assert_eq!(tools(&client).await.len(), 7);
        cancel(client).await;
        let client = tcp(&address(&server), "/mcp", token).await;
        assert_eq!(tools(&client).await.len(), 7);
        cancel(client).await;
        let client = unix(&server.home, "/mcp/admin").await;
        assert!(
            tools(&client)
                .await
                .iter()
                .any(|tool| tool.name == "memory_purge")
        );
        cancel(client).await;
        let client = unix(&server.home, "/mcp/notes").await;
        assert!(
            client
                .peer_info()
                .unwrap()
                .instructions
                .as_ref()
                .unwrap()
                .contains("notes:inbox")
        );
        cancel(client).await;
        let mut child = bridge(&server.home, &["mcp", "--start-server"]);
        let client = stdio(&mut child).await;
        assert_eq!(tools(&client).await.len(), 7);
        cancel(client).await;
        assert!(
            timeout(BOUND, child.wait())
                .await
                .unwrap()
                .unwrap()
                .success()
        );
        let mut child = bridge(&server.home, &["mcp", "--profile", "notes"]);
        let client = stdio(&mut child).await;
        assert!(
            client
                .peer_info()
                .unwrap()
                .instructions
                .as_ref()
                .unwrap()
                .contains("notes:inbox")
        );
        cancel(client).await;
        assert!(
            timeout(BOUND, child.wait())
                .await
                .unwrap()
                .unwrap()
                .success()
        );
    }
}

#[tokio::test]
async fn mcp_query_and_catalog_do_not_discover_ineligible_views() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    remember_in(&server, "orchard:a", "invented orchard note", &[]);
    let client = unix(&server.home, "/mcp/admin").await;
    for (tool, args) in [
        (
            "memory_saved",
            json!({"action":"add","scope":"orchard:a","view":{"name":"rows","description":"orchard-view-canary","query":{}}}),
        ),
        (
            "memory_package",
            json!({"action":"apply","definition":{"name":"orchard","description":"Invented package","views":{"rows":{"description":"orchard-view-canary","query":{}}}}}),
        ),
        (
            "memory_package",
            json!({"action":"bind","package":"orchard","pattern":"orchard:*"}),
        ),
        (
            "memory_describe_scope",
            json!({"name":"orchard:a","privacy":"confidential"}),
        ),
    ] {
        let reply = call(&client, tool, args).await;
        assert_eq!(reply.is_error, Some(false), "{reply:?}");
    }
    let list = call(
        &client,
        "memory_catalog",
        json!({"search":"orchard-view-canary"}),
    )
    .await;
    assert!(!text_block(&list).contains("orchard-view-canary"));
    assert!(list.structured_content.unwrap()["views"].is_null());
    let exact = call(
        &client,
        "memory_catalog",
        json!({"scope":"orchard:a","search":"orchard-view-canary"}),
    )
    .await;
    assert_eq!(
        exact.structured_content.unwrap()["views"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    for (name, missing) in [
        ("orchard.rows", "orchard.missing"),
        ("local.rows", "local.missing"),
    ] {
        let exact = call(
            &client,
            "memory_query",
            json!({"scopes":["orchard:a"],"view":name}),
        )
        .await;
        assert_eq!(
            exact.structured_content.unwrap()["items"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        let hidden = call(
            &client,
            "memory_query",
            json!({"scopes":["absent*"],"view":name}),
        )
        .await;
        let absent = call(
            &client,
            "memory_query",
            json!({"scopes":["absent*"],"view":missing}),
        )
        .await;
        assert_eq!(hidden.is_error, Some(true), "{hidden:?}");
        let hidden = hidden.structured_content.unwrap()["error"].clone();
        let absent = absent.structured_content.unwrap()["error"].clone();
        assert_eq!(hidden["code"], "not_found");
        assert_eq!(
            hidden.to_string().replace(name, missing),
            absent.to_string()
        );
    }
    cancel(client).await;
}

#[tokio::test]
async fn memory_catalog_rejects_absent_scope_pattern_without_view_metadata() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    remember_in(&server, "orchard:a", "invented orchard note", &[]);
    let client = unix(&server.home, "/mcp/admin").await;
    for (tool, args) in [
        (
            "memory_package",
            json!({"action":"apply","definition":{"name":"orchard","description":"Invented package","views":{"rows":{"description":"orchard-view-canary","query":{}}}}}),
        ),
        (
            "memory_package",
            json!({"action":"bind","package":"orchard","pattern":"orchard:*"}),
        ),
        (
            "memory_describe_scope",
            json!({"name":"orchard:a","privacy":"confidential"}),
        ),
    ] {
        let reply = call(&client, tool, args).await;
        assert_eq!(reply.is_error, Some(false), "{reply:?}");
    }
    for name in ["orchard.rows", "orchard.missing"] {
        let result = call(
            &client,
            "memory_catalog",
            json!({"scope":"absent*","view":name}),
        )
        .await;
        assert_eq!(result.is_error, Some(true), "{result:?}");
        assert!(!text_block(&result).contains(name), "{result:?}");
        let data = result.structured_content.unwrap();
        assert_eq!(data["error"]["code"], "invalid_argument");
        assert_eq!(
            data["error"]["message"],
            "catalog takes a literal scope, not a pattern"
        );
        assert!(!data.to_string().contains(name), "{data}");
    }
    cancel(client).await;
}

#[tokio::test]
async fn outer_privacy_defaults_and_overrides_on_both_mcp_transports() {
    let server = with_config(
        "[mcp.profiles.fixture]\nscopes = ['fixture:*']\nprivacy = 'private'\nread_only = true\n\
         [mcp.profiles.editor]\ntoolset = 'admin'\nprivacy = 'confidential'\n",
    );
    for (scope, text, level) in [
        ("fixture:a", "ordinary-canary", "normal"),
        ("fixture:b", "private-canary", "private"),
        ("fixture:c", "confidential-canary", "confidential"),
        ("outside", "denied-canary", "confidential"),
    ] {
        remember_in(&server, scope, text, &["--pin"]);
        server.ok(&["maintenance", "describe-scope", scope, "--privacy", level]);
    }
    let admin = unix(&server.home, "/mcp/editor").await;
    for (tool, args) in [
        (
            "memory_saved",
            json!({"action":"add","scope":"fixture:c","view":{"name":"hidden-view","description":"Hidden view canary","query":{}}}),
        ),
        (
            "memory_package",
            json!({"action":"apply","definition":{"name":"hidden_package","description":"Hidden binding canary"}}),
        ),
        (
            "memory_package",
            json!({"action":"bind","package":"hidden_package","pattern":"fixture:c"}),
        ),
    ] {
        let result = call(&admin, tool, args).await;
        assert_eq!(result.is_error, Some(false), "{result:?}");
    }
    let revised = call(
        &admin,
        "memory_describe_scope",
        json!({"name":"fixture:c","description":"hidden-description-canary"}),
    )
    .await;
    assert_eq!(
        revised.structured_content.unwrap()["privacy"],
        "confidential"
    );
    cancel(admin).await;
    let mut child = bridge(&server.home, &["mcp", "--profile", "fixture"]);
    for client in [
        tcp(&address(&server), "/mcp/fixture", None).await,
        stdio(&mut child).await,
    ] {
        let info = client.peer_info().unwrap();
        let instructions = info.instructions.as_deref().unwrap();
        assert!(instructions.contains("Read privacy defaults to private"));
        let tool_names = tools(&client).await;
        assert!(
            tool_names
                .iter()
                .all(|tool| tool.annotations.as_ref().unwrap().read_only_hint == Some(true))
        );
        for (level, visible, counts) in [
            (None, 2, json!({"confidential":1})),
            (Some("confidential"), 3, Value::Null),
            (Some("normal"), 1, json!({"private":1,"confidential":1})),
            (None, 2, json!({"confidential":1})),
        ] {
            let mut args = json!({"scopes":["*"]});
            if let Some(level) = level {
                args["privacy"] = json!(level);
            }
            let result = call(&client, "memory_query", args).await;
            let text = text_block(&result);
            let data = result.structured_content.unwrap();
            assert_eq!(data["items"].as_array().unwrap().len(), visible, "{data}");
            assert!(!data.to_string().contains("denied-canary"));
            let warnings = data["warnings"].as_array().unwrap();
            assert_eq!(warnings.len(), usize::from(!counts.is_null()));
            if let Some(warning) = warnings.first() {
                assert_eq!(warning["code"], "privacy");
                assert_eq!(warning["counts"], counts);
                assert!(text.contains("privacy confidential") && !text.contains("--privacy"));
            }
        }
        for search in ["hidden-view", "Hidden binding canary"] {
            let response = call(&client, "memory_catalog", json!({"search":search})).await;
            assert!(!text_block(&response).contains(search));
            let data = response.structured_content.unwrap();
            for field in ["packages", "views", "operations"] {
                assert!(data[field].as_array().is_none_or(Vec::is_empty), "{data}");
            }
        }
        let briefing = prompt(&client, "session_start", json!({})).await;
        assert!(briefing.contains("ordinary-canary") && briefing.contains("private-canary"));
        assert!(!briefing.contains("confidential-canary") && !briefing.contains("denied-canary"));
        let full = prompt(&client, "session_start", json!({"privacy":"confidential"})).await;
        assert!(full.contains("confidential-canary") && !full.contains("denied-canary"));
        let normal = prompt(&client, "session_start", json!({"privacy":"normal"})).await;
        assert!(normal.contains("ordinary-canary") && !normal.contains("private-canary"));
        assert_eq!(prompt(&client, "session_start", json!({})).await, briefing);
        let (health, _) = read_resource(&client, "memi://health").await;
        assert!(!health.contains("fixture:c") && !health.contains("outside"));
        let (scopes, _) = read_resource(&client, "memi://scopes").await;
        let rows: Value = serde_json::from_str(&scopes).unwrap();
        let hidden = json!({"scope":"fixture:c","privacy":"confidential"});
        assert_eq!(rows[2], hidden);
        let mut meta = RequestMetaObject::new();
        meta.insert("privacy".to_owned(), json!("confidential"));
        let expanded = ReadResourceRequestParams::new("memi://scopes").with_meta(meta);
        let (expanded, _) = resource_request(&client, expanded).await;
        assert!(expanded.contains("hidden-description-canary") && !expanded.contains("outside"));
        assert_eq!(read_resource(&client, "memi://scopes").await.0, scopes);
        let exact = read_resource(&client, "memi://scopes/fixture%3Ac/context").await;
        assert!(exact.0.contains("confidential-canary"));
        let denied = ReadResourceRequestParams::new("memi://scopes/outside/context");
        assert!(client.read_resource(denied).await.is_err());
        for level in [r#""bad""#, "1.0", "1e0"] {
            let privacy: Value = serde_json::from_str(level).unwrap();
            tool_fault(
                &client,
                "memory_query",
                json!({"scopes":["*"],"privacy":privacy}),
                "invalid_argument",
            )
            .await;
        }
        tool_fault(
            &client,
            "memory_query",
            json!({"scopes":["outside"],"privacy":"confidential"}),
            "permission_denied",
        )
        .await;
        assert_eq!(tools(&client).await, tool_names);
        cancel(client).await;
    }
    let everything = server.ok(&["query", "--scope", "fixture:*", "--privacy", "confidential"]);
    for row in everything["items"].as_array().unwrap() {
        assert_eq!(row["usage"]["access_count"], 0);
        assert_eq!(row["usage"]["recall_count"], 0);
    }
}

#[test]
fn malformed_profile_privacy_is_invalid_config() {
    for value in ["'unknown'", "1.0", "1e0"] {
        let home = TestHome::new();
        fs::write(
            home.path().join("config.toml"),
            format!("[mcp.profiles.fixture]\nprivacy = {value}\n"),
        )
        .unwrap();
        support::server::fault(&home.run(&["serve", "--mcp"]), 1, "invalid_config");
    }
}

fn remember_in(server: &TestServer, scope: &str, text: &str, flags: &[&str]) -> String {
    let mut args = vec!["write", text, "--scope", scope];
    args.extend(flags);
    server.ok(&args)["memory"]["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn sorted_ids(rows: &Value) -> Vec<String> {
    let mut ids = rows
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["id"].as_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    ids.sort_unstable();
    ids
}

fn text_block(result: &CallToolResult) -> String {
    assert_eq!(result.content.len(), 1);
    result.content[0].as_text().unwrap().text.clone()
}

#[tokio::test]
async fn no_task_evidence() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    remember_in(
        &server,
        "demo",
        "Always check the deployment log",
        &["--pin"],
    );
    let client = unix(&server.home, "/mcp").await;
    let value = call(&client, "memory_context", json!({"query": "pizza topping"}))
        .await
        .structured_content
        .unwrap();
    assert_eq!(value["items"], json!([]));
    assert_eq!(value["text"], "");
    assert_eq!(value["used_chars"], 0);
    assert_eq!(value["truncated"], false);
    cancel(client).await;
}

#[tokio::test]
async fn discover_without_knowing_a_scope() {
    let server = with_config("[mcp.profiles.notes]\nscopes = [\"a\"]");
    let a = remember_in(&server, "a", "staging marker", &[]);
    remember_in(&server, "b", "staging marker", &[]);
    let client = unix(&server.home, "/mcp/notes").await;
    assert!(
        client
            .peer_info()
            .unwrap()
            .instructions
            .as_deref()
            .unwrap()
            .contains("discover across allowed scopes")
    );
    for (tool, field) in [("memory_recall", "results"), ("memory_context", "items")] {
        let value = call(&client, tool, json!({"query":"marker"}))
            .await
            .structured_content
            .unwrap();
        assert_eq!(value["searched_scopes"], json!(["a"]));
        assert_eq!(value["warnings"], json!([]));
        assert_eq!(sorted_ids(&value[field]), [a.as_str()]);
    }
    cancel(client).await;
}

#[tokio::test]
async fn supplied_defaults_and_explicit_scopes_over_mcp() {
    let server = with_config(concat!(
        "default_scope = \"project:/a\"\n",
        "[mcp.profiles.project]\nscopes = [\"project:*\"]\n",
        "[mcp.profiles.denied]\nscopes = [\"project:*\"]\ndefault_scope = \"global\"\n",
    ));
    let global = remember_in(&server, "global", "marker", &[]);
    let a = remember_in(&server, "project:/a", "marker", &[]);
    let b = remember_in(&server, "project:/b", "marker", &[]);
    let client = unix(&server.home, "/mcp").await;
    for (scopes, searched, mut expected) in [
        (
            json!([]),
            json!(["global", "project:/a"]),
            vec![global, a.clone()],
        ),
        (
            json!(["project:/b"]),
            json!(["project:/b"]),
            vec![b.clone()],
        ),
        (json!(["project:/b*"]), json!(["project:/b"]), vec![b]),
        (json!(["missing:*"]), json!([]), vec![]),
    ] {
        expected.sort();
        let value = call(
            &client,
            "memory_recall",
            json!({"query":"marker", "scopes": scopes}),
        )
        .await
        .structured_content
        .unwrap();
        assert_eq!(value["searched_scopes"], searched);
        assert_eq!(sorted_ids(&value["results"]), expected);
    }
    let context = call(&client, "memory_context", json!({"query":"marker"}))
        .await
        .structured_content
        .unwrap();
    assert_eq!(context["searched_scopes"], json!(["project:/a"]));
    assert_eq!(sorted_ids(&context["items"]), [a.as_str()]);
    cancel(client).await;

    let client = unix(&server.home, "/mcp/project").await;
    let value = call(&client, "memory_recall", json!({"query":"marker"}))
        .await
        .structured_content
        .unwrap();
    assert_eq!(value["searched_scopes"], json!(["project:/a"]));
    assert_eq!(sorted_ids(&value["results"]), [a.as_str()]);
    cancel(client).await;

    let client = unix(&server.home, "/mcp/denied").await;
    tool_fault(
        &client,
        "memory_recall",
        json!({"query":"marker"}),
        "permission_denied",
    )
    .await;
    tool_fault(
        &client,
        "memory_context",
        json!({"query":"marker"}),
        "permission_denied",
    )
    .await;
    cancel(client).await;
}

#[tokio::test]
async fn imported_submicrosecond_boundary() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    let client = unix(&server.home, "/mcp/admin").await;
    let long = "2025-01-01T00:00:00.123456789Z";
    let short = "2025-01-01T00:00:00.1234567Z";
    let id = |i| format!("01940000-0000-7000-8000-{i:012x}");
    let jsonl = [long, long, short]
        .into_iter()
        .enumerate()
        .map(|(i, time)| {
            json!({"type":"memory", "scope":"cursor", "text":format!("row {i}"),
            "id":id(i), "created_at":time})
            .to_string()
        })
        .collect::<Vec<_>>()
        .join("\n");
    let header = json!({"type":"header", "format":"memi-export", "version":4,
        "schema":4,"exported_at":short});
    let jsonl = format!("{header}\n{jsonl}");
    let imported = call(&client, "memory_import", json!({"jsonl":jsonl}))
        .await
        .structured_content
        .unwrap();
    assert_eq!(imported["imported"], 3, "{imported}");
    for (order, expected) in [
        ("newest", [2, 1, 0]),
        ("oldest", [0, 1, 2]),
        ("last_used", [2, 1, 0]),
    ] {
        let mut args = json!({"scopes":["cursor"], "order":order, "limit":1});
        for (index, row) in expected.into_iter().enumerate() {
            let page = call(&client, "memory_query", args.clone())
                .await
                .structured_content
                .unwrap();
            assert_eq!(page["items"].as_array().unwrap().len(), 1, "{order}");
            assert_eq!(page["items"][0]["id"], id(row), "{order}");
            if index == 2 {
                assert!(page.get("next_cursor").is_none(), "{order}");
            } else {
                assert!(page["next_cursor"].is_string(), "{order}");
                args["cursor"] = page["next_cursor"].clone();
            }
        }
    }
    cancel(client).await;
}

#[tokio::test]
async fn patterns_work_over_mcp() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    for scope in ["fleet", "fleet:a", "fleet:b", "project:x"] {
        remember_in(&server, scope, &format!("backup on {scope}"), &[]);
    }
    let client = unix(&server.home, "/mcp").await;
    let recall = call(
        &client,
        "memory_recall",
        json!({"scopes":["fleet:*"],"query":"backup"}),
    )
    .await
    .structured_content
    .unwrap();
    let list = call(&client, "memory_query", json!({"scopes":["fleet:*"]}))
        .await
        .structured_content
        .unwrap();
    let cli_recall = server.ok(&["recall", "--scope", "fleet:*", "backup"]);
    let cli_list = server.ok(&["query", "--scope", "fleet:*"]);
    assert_eq!(sorted_ids(&recall["results"]).len(), 2);
    assert_eq!(
        sorted_ids(&recall["results"]),
        sorted_ids(&cli_recall["results"])
    );
    assert_eq!(sorted_ids(&list["items"]).len(), 2);
    assert_eq!(sorted_ids(&list["items"]), sorted_ids(&cli_list["items"]));
    cancel(client).await;
}

#[tokio::test]
async fn profile_narrows_a_pattern() {
    let server = with_config("[mcp.profiles.notes]\nscopes = ['notes:*']\n");
    remember_in(&server, "notes:a", "x marker notes", &[]);
    remember_in(&server, "work:a", "x marker work", &[]);
    let client = unix(&server.home, "/mcp/notes").await;
    let result = call(
        &client,
        "memory_recall",
        json!({"scopes":["*"],"query":"marker"}),
    )
    .await;
    assert_ne!(result.is_error, Some(true));
    let results = result.structured_content.unwrap()["results"].clone();
    let results = results.as_array().unwrap();
    assert_eq!(results.len(), 1);
    assert!(results.iter().all(|row| row["scope"] == "notes:a"));
    cancel(client).await;
}

#[tokio::test]
async fn prompt_scope_is_literal() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    let id = remember_in(&server, "fleet:a", "nightly backup", &[]);
    let client = unix(&server.home, "/mcp/admin").await;
    let answer = prompt(
        &client,
        "recall_answer",
        json!({"question":"backup","scope":"fleet:*"}),
    )
    .await;
    let consolidate = prompt(&client, "consolidate", json!({"scope":"fleet:*"})).await;
    assert!(!answer.contains(&id), "{answer}");
    assert!(!consolidate.contains(&id), "{consolidate}");
    // Sanity: the same prompts with the literal scope do show the memory.
    let literal = prompt(&client, "consolidate", json!({"scope":"fleet:a"})).await;
    assert!(literal.contains(&id), "{literal}");
    cancel(client).await;
}

#[tokio::test]
async fn recall_rows_carry_scope_and_kind() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    let fact = remember_in(
        &server,
        "a",
        "x tide fact",
        &["--kind", "fact", "--summary", "Tide fact"],
    );
    let note = remember_in(&server, "b", "x tide note", &["--summary", "Tide note"]);
    let client = unix(&server.home, "/mcp").await;
    let recall = call(
        &client,
        "memory_recall",
        json!({"scopes":["a","b"],"query":"tide"}),
    )
    .await;
    let mut lines = text_block(&recall)
        .lines()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    assert_eq!(lines.pop().as_deref(), Some("searched: a, b"));
    assert_eq!(
        lines.pop().as_deref(),
        Some("degraded: semantic: not_configured")
    );
    lines.sort_unstable();
    let mut expected = vec![
        format!("{fact}\ta\tfact\tTide fact"),
        format!("{note}\tb\tnote\tTide note"),
    ];
    expected.sort_unstable();
    assert_eq!(lines, expected);
    let list = call(&client, "memory_query", json!({"scopes":["a"]})).await;
    assert_eq!(
        text_block(&list),
        format!("{fact}\ta\tfact\tTide fact\n  version: 1\nsearched: a")
    );
    cancel(client).await;
}

#[tokio::test]
async fn pin_request_was_not_applied() {
    for enabled in [false, true] {
        let server = with_config(&format!("[mcp]\noutput_schema = {enabled}"));
        let id = remember_in(&server, "global", "durable fact", &[]);
        let client = unix(&server.home, "/mcp").await;
        let result = call(
            &client,
            "memory_write",
            json!({"text":"durable fact", "pinned":true}),
        )
        .await;
        let text = text_block(&result);
        assert!(
            text.starts_with(&format!("{id}\t1\treused\tdurable fact\n")),
            "{text}"
        );
        assert!(
            text.contains(&format!(
                "reused: {id} (exact_duplicate); not applied: pinned"
            )),
            "{text}"
        );
        let value = result.structured_content.unwrap();
        assert_eq!(value["created"], false);
        assert_eq!(
            value["differences"]["pinned"],
            json!({"stored":false,"requested":true})
        );
        assert_eq!(
            server.ok(&["--no-touch", "get", &id])["memories"][0]["pinned"],
            false
        );
        cancel(client).await;
    }
}

#[tokio::test]
async fn duplicate_checks_read_the_same_path_across_modes() {
    let home = TestHome::new();
    let fake = fake_embedder::FakeEmbedder::start();
    home.embedding_config(
        &fake.url,
        "circuit_failures = 1\ncircuit_cooldown_secs = 12",
    );
    let server = TestServer::start(home, &["--mcp"], &[]);
    let id = remember_in(&server, "global", "Postgres 16", &[]);
    server.wait_embedding(&id, "embedded");
    let client = unix(&server.home, "/mcp").await;
    for (mode, query) in [
        ("keyword", "postgres"),
        ("semantic", "postgres"),
        ("hybrid", "postgres"),
        ("hybrid", "postgres 16"),
    ] {
        if query == "postgres 16" {
            fake.configure(|b| b.errors.push_back((400, "unavailable".into())));
        }
        let result = call(
            &client,
            "memory_recall",
            json!({"mode":mode,"query":query,"no_touch":true}),
        )
        .await
        .structured_content
        .unwrap();
        assert_eq!(
            result.get("degraded").is_some(),
            query == "postgres 16",
            "{result}"
        );
        let row = &result["results"][0];
        assert_eq!(row["id"], id);
        assert_eq!(row["summary"], "Postgres 16");
        assert!(row.get("memory").is_none());
    }
    let fallback = call(
        &client,
        "memory_recall",
        json!({"query":"manual","no_touch":true}),
    )
    .await;
    let text = text_block(&fallback);
    let result = fallback.structured_content.unwrap();
    assert_eq!(result["results"], json!([]));
    let outcome = &result["degraded"][0];
    assert_eq!(outcome["reason"], "circuit_open");
    let delay = outcome["retry_after_ms"].as_u64().unwrap();
    assert!((11_000..=12_000).contains(&delay), "{outcome}");
    assert!(
        text.contains(&format!(
            "semantic: circuit_open; another query can try again in {delay} ms"
        )),
        "{text}"
    );
    cancel(client).await;
}

#[tokio::test]
async fn empty_text_still_explains_omissions() {
    for enabled in [false, true] {
        let home = TestHome::new();
        let fake = fake_embedder::FakeEmbedder::start();
        home.embedding_config(
            &fake.url,
            &format!("\n[retrieval]\nsemantic_budget_ms = 25\n[mcp]\noutput_schema = {enabled}"),
        );
        let server = TestServer::start(home, &["--mcp"], &[]);
        let id = remember_in(&server, "global", "long keyword marker", &[]);
        server.wait_embedding(&id, "embedded");
        fake.configure(|b| b.latency = Duration::from_secs(1));
        let client = unix(&server.home, "/mcp").await;
        let result = call(
            &client,
            "memory_context",
            json!({"query": "keyword", "budget": 1}),
        )
        .await;
        let text = text_block(&result);
        assert!(
            text.starts_with("degraded: semantic: endpoint_timeout"),
            "{text}"
        );
        assert!(text.contains("\ntruncated:"), "{text}");
        assert!(text.ends_with("\nsearched: global"), "{text}");
        let value = result.structured_content.unwrap();
        assert_eq!(value["text"], "");
        assert_eq!(value["truncated"], true);
        assert_eq!(value["degraded"][0]["reason"], "endpoint_timeout");
        cancel(client).await;
    }
}

#[tokio::test]
async fn write_results_keep_their_one_line_text() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    let client = unix(&server.home, "/mcp").await;
    let result = call(
        &client,
        "memory_write",
        json!({"text":"kept line","summary":"Kept line","scope":"s"}),
    )
    .await;
    let id = result.structured_content.as_ref().unwrap()["memory"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(text_block(&result), format!("{id}\t1\tcreated\tKept line"));
    // A complete typed record keeps the same first line.
    let file = format!(
        "{}/docs/packages/commitments.toml",
        env!("CARGO_MANIFEST_DIR")
    );
    server.ok(&["package", "apply", "--in", &file]);
    server.ok(&["package", "bind", "commitments", "*"]);
    let typed = call(
        &client,
        "memory_write",
        json!({"scope":"s","type":"commitment","text":"Review the proposal",
            "fields":{"responsible":"person:me","beneficiary":"person:alex","due":"2027-01-08"}}),
    )
    .await;
    let structured = typed.structured_content.as_ref().unwrap();
    assert_eq!(
        structured["memory"]["validation"]["status"], "complete",
        "{structured}"
    );
    let id = structured["memory"]["id"].as_str().unwrap();
    let first = text_block(&typed).lines().next().unwrap().to_owned();
    assert!(first.starts_with(&format!("{id}\t1\tcreated\t")), "{first}");
    assert!(first.ends_with("Review the proposal"), "{first}");
    cancel(client).await;
}

#[tokio::test]
async fn prompts_show_the_same_rows() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    let rows = ["first", "second", "third"].map(|summary| {
        let id = remember_in(
            &server,
            "notes",
            &format!("{summary} entry"),
            &["--summary", summary],
        );
        format!("{id}\tnotes\tnote\t{summary}")
    });
    let client = unix(&server.home, "/mcp/admin").await;
    let text = prompt(&client, "consolidate", json!({"scope":"notes"})).await;
    for row in rows {
        assert!(text.lines().any(|line| line == row), "{row:?} in {text}");
    }
    cancel(client).await;
}

#[tokio::test]
async fn related_recall_is_opt_in_and_distinct_in_text() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    let flags = ["--entity", "host:node1"];
    let manual = remember_in(&server, "ops", "Service manual", &flags);
    let event = remember_in(&server, "maintenance", "Replaced PSU", &flags);
    let client = unix(&server.home, "/mcp").await;
    let mut args = json!({"query":"service manual","mode":"keyword","limit":1,"no_touch":true});
    let direct = call(&client, "memory_recall", args.clone()).await;
    let before = direct.structured_content.unwrap();
    assert!(before["results"][0].get("leads").is_none());
    args["related"] = json!(true);
    let related = call(&client, "memory_recall", args).await;
    assert!(text_block(&related).contains(&format!(
        "lead: {event} (maintenance; shared entity host:node1)"
    )));
    let after = related.structured_content.unwrap();
    assert_eq!(after["results"].as_array().unwrap().len(), 1);
    assert_eq!(after["results"][0]["id"], manual);
    assert_eq!(after["results"][0]["leads"][0]["id"], event);
    assert_eq!(after["results"][0]["score"], before["results"][0]["score"]);
    assert_eq!(
        after["results"][0]["neighbours"],
        before["results"][0]["neighbours"]
    );
    cancel(client).await;
}

#[tokio::test]
async fn contradiction_survives_a_tight_budget() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    let a = remember_in(
        &server,
        "global",
        "Pump status is green",
        &["--kind", "fact"],
    );
    let b = remember_in(
        &server,
        "global",
        "Control panel shows a red warning",
        &["--kind", "fact"],
    );
    for i in 0..6 {
        server.ok(&[
            "link",
            "add",
            &a,
            &format!("host:node{i}"),
            "--relation",
            "about",
        ]);
    }
    server.ok(&["link", "add", &b, &a, "--relation", "contradicts"]);
    let client = unix(&server.home, "/mcp").await;
    let warning_text = format!("{b} contradicts {a}");
    for query in ["pump status", "control panel"] {
        let res = call(
            &client,
            "memory_recall",
            json!({"query":query,"mode":"keyword","no_touch":true}),
        )
        .await;
        assert!(text_block(&res).contains(&warning_text));
        let value = res.structured_content.unwrap();
        if query == "pump status" {
            assert_eq!(value["results"][0]["neighbours"]["total"], 7);
            let first = value["results"][0]["neighbours"]["first"]
                .as_array()
                .unwrap();
            assert!(first.iter().all(|link| link["relation"] == "about"));
        }
        assert_eq!(value["warnings"][0]["relation"], "contradicts");
        assert_eq!(value["results"][0]["state"], "live");
    }
    let res = call(
        &client,
        "memory_context",
        json!({"query":"pump status","budget":70}),
    )
    .await;
    assert!(text_block(&res).contains(&warning_text));
    let value = res.structured_content.unwrap();
    assert_eq!(value["items"].as_array().unwrap().len(), 1);
    assert_eq!(value["items"][0]["id"], a);
    assert_eq!(value["truncated"], true);
    assert_eq!(value["warnings"][0]["from"], b);
    assert_eq!(value["warnings"][0]["to"], a);
    let cli = server.run(&[
        "--text",
        "context",
        "--query",
        "pump status",
        "--budget",
        "70",
    ]);
    let text = String::from_utf8(cli.stdout).unwrap();
    assert!(
        text.contains(&warning_text) && text.contains("truncated"),
        "{text}"
    );
    cancel(client).await;
}

#[tokio::test]
async fn an_exception_is_not_full_supersession() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    let rule = remember_in(
        &server,
        "global",
        "Release procedure requires two reviewers",
        &[],
    );
    let exception = remember_in(&server, "global", "Weekend hotfixes need one approver", &[]);
    server.ok(&["link", "add", &exception, &rule, "--relation", "elaborates"]);
    let client = unix(&server.home, "/mcp").await;
    let res = call(
        &client,
        "memory_context",
        json!({"query":"release procedure"}),
    )
    .await;
    let text = text_block(&res);
    assert!(
        text.contains(&format!("{exception} elaborates {rule}")),
        "{text}"
    );
    assert!(text.contains("not a replacement"), "{text}");
    let value = res.structured_content.unwrap();
    let items = value["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["id"], rule);
    assert_eq!(items[1]["id"], exception);
    assert_eq!(items[1]["section"], "qualification");
    assert_eq!(value["truncated"], false);
    let briefing = value["text"].as_str().unwrap();
    for id in [&rule, &exception] {
        assert_eq!(briefing.matches(id.as_str()).count(), 1, "{briefing}");
        assert_eq!(
            server.ok(&["get", "--no-touch", id])["memories"][0]["state"],
            "live"
        );
    }
    cancel(client).await;
}

#[tokio::test]
async fn text_only_clients_can_investigate_unsupported_insights() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    let source = remember_in(&server, "global", "Workshop temperature record", &[]);
    let insight = server.ok(&[
        "maintenance",
        "consolidate",
        "--source",
        &source,
        "--summary",
        "Pump status",
        "--insight",
        "Pump status",
        "--pin",
    ]);
    let id = insight["memory"]["id"].as_str().unwrap();
    server.ok(&["maintenance", "invalidate", &source]);
    let client = unix(&server.home, "/mcp").await;
    let recalled = call(
        &client,
        "memory_recall",
        json!({"query":"Pump status","mode":"keyword","no_touch":true}),
    )
    .await;
    let seen = text_block(&recalled);
    assert!(seen.contains(id) && seen.contains("unsupported"), "{seen}");
    let got = call(&client, "memory_get", json!({"ids":[id],"no_touch":true})).await;
    let seen = text_block(&got);
    assert!(
        seen.contains("support: unsupported") && seen.contains(&format!("{source} (invalidated)")),
        "{seen}"
    );
    let context = call(&client, "memory_context", json!({"query":"Pump status"})).await;
    assert!(text_block(&context).contains(&format!("{id}: unsupported")));
    let context = context.structured_content.unwrap();
    assert_eq!(context["items"], json!([]));
    let list = call(&client, "memory_query", json!({"needs_review":true}))
        .await
        .structured_content
        .unwrap();
    assert_eq!(list["items"].as_array().unwrap().len(), 1);
    assert_eq!(list["items"][0]["id"], id);
    cancel(client).await;
}

#[tokio::test]
async fn external_references_are_atomic_revisioned_and_never_merged() {
    let home = TestHome::new();
    let fake = fake_embedder::FakeEmbedder::start();
    home.embedding_config(&fake.url, "");
    let server = TestServer::start(home, &["--mcp"], &[]);
    let client = unix(&server.home, "/mcp").await;
    let locator = "archive://manuals/a";
    let bookmark = "Manual for the workshop pump";
    let refs =
        json!([{"locator":locator,"description":"Service manual"},{"locator":"notes/manual.md"}]);
    tool_fault(
        &client,
        "memory_write",
        json!({"text":bookmark,"references":[{"locator":locator},{"locator":" \t "}]}),
        "invalid_argument",
    )
    .await;
    let conn = rusqlite::Connection::open(server.home.path().join("memi.db")).unwrap();
    for table in ["memories", "scope_references", "memory_attachments"] {
        let count = conn
            .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| {
                r.get::<_, i64>(0)
            })
            .unwrap();
        assert_eq!(count, 0, "{table}");
    }
    drop(conn);
    let stored = server.ok(&[
        "write",
        "--references",
        &refs.to_string(),
        "--recorded-by",
        "agent:a",
        bookmark,
    ]);
    let id = stored["memory"]["id"].as_str().unwrap();
    assert_eq!(stored["memory"]["kind"], "note");
    let embedding = server.wait_embedding(id, "embedded");
    let document_requests = || {
        fake.requests()
            .iter()
            .filter(|r| r.input.iter().any(|text| text.contains(bookmark)))
            .count()
    };
    let before = document_requests();
    assert!(before > 0);
    let got = call(&client, "memory_get", json!({"ids":[id],"no_touch":true})).await;
    let text = text_block(&got);
    assert!(
        text.contains(
            "reference: archive://manuals/a (Service manual)\nreference: notes/manual.md"
        )
    );
    assert_eq!(
        got.structured_content.unwrap()["memories"][0]["references"],
        refs
    );
    let evidence = json!([{"locator":"file://new/manual","description":"A second manual"}]);
    let duplicate = call(
        &client,
        "memory_write",
        json!({"text":bookmark,"recorded_by":"agent:b","references":evidence}),
    )
    .await
    .structured_content
    .unwrap();
    assert_eq!(duplicate["reason"], "exact_duplicate");
    assert_eq!(
        duplicate["differences"]["recorded_by"],
        json!({"stored":"agent:a","requested":"agent:b"})
    );
    assert_eq!(
        duplicate["differences"]["references"],
        json!({"stored":refs,"requested":evidence})
    );
    let updated = call(
        &client,
        "memory_write",
        json!({"id":id,"recorded_by":"agent:b","references":[],"expected_version":1}),
    )
    .await
    .structured_content
    .unwrap();
    assert_eq!(updated["memory"]["version"], 2);
    assert_eq!(updated["memory"]["embedding"], embedding);
    assert!(updated["memory"].get("references").is_none());
    let old = server.ok(&["history", id]);
    assert_eq!(old["versions"][0]["snapshot"]["references"], refs);
    assert_eq!(old["versions"][0]["snapshot"]["recorded_by"], "agent:a");
    tool_fault(
        &client,
        "memory_write",
        json!({"id":id,"references":evidence,"expected_version":1}),
        "conflict",
    )
    .await;
    let listed = call(&client, "memory_query", json!({"reference":locator}))
        .await
        .structured_content
        .unwrap();
    assert_eq!(listed["items"], json!([]));
    assert_eq!(document_requests(), before);
    cancel(client).await;
}

#[tokio::test]
async fn attribution_distinguishes_a_user_statement_and_a_changed_fact() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    let client = unix(&server.home, "/mcp").await;
    for tool in tools(&client).await {
        if tool.name == "memory_write" {
            for field in ["recorded_by", "origin", "observed_at"] {
                assert!(
                    !tool.input_schema["properties"][field].is_null(),
                    "{} missing {field}",
                    tool.name
                );
            }
        }
        if tool.name == "memory_write" {
            assert!(!tool.input_schema["properties"]["change_reason"].is_null());
        }
    }
    let observed = "2024-12-01T10:00:00Z";
    let stored = call(
        &client,
        "memory_write",
        json!({
            "text":"I work from the north office", "kind":"preference", "source":"interview",
            "recorded_by":"agent:a", "origin":"user", "observed_at":observed
        }),
    )
    .await
    .structured_content
    .unwrap();
    let id = stored["memory"]["id"].as_str().unwrap();
    let created = stored["memory"]["created_at"].as_str().unwrap();
    assert_ne!(observed, created);
    let out = server.run(&["get", "--text", "--no-touch", id]);
    assert!(out.status.success());
    let text = std::str::from_utf8(&out.stdout).unwrap();
    for line in [
        "recorded_by: agent:a".to_owned(),
        "source: interview".into(),
        "origin: user".into(),
        format!("observed_at: {observed}"),
        format!("created_at: {created}"),
    ] {
        assert!(text.lines().any(|actual| actual == line), "{text}");
    }
    let got = call(&client, "memory_get", json!({"ids":[id],"no_touch":true}))
        .await
        .structured_content
        .unwrap();
    assert_eq!(got["memories"][0]["recorded_by"], "agent:a");
    assert_eq!(got["memories"][0]["origin"], "user");
    assert_eq!(got["memories"][0]["observed_at"], observed);
    assert_eq!(got["memories"][0]["created_at"], created);
    for args in [
        json!({"id":id,"origin":"invalid"}),
        json!({"id":id,"observed_at":"not a date"}),
    ] {
        tool_fault(&client, "memory_write", args, "invalid_argument").await;
    }
    let updated = call(
        &client,
        "memory_write",
        json!({
            "supersede":id,"text":"I now work from the south office","change_reason":"changed",
            "recorded_by":"agent:b","origin":"observed"
        }),
    )
    .await
    .structured_content
    .unwrap();
    assert_eq!(updated["memory"]["change_reason"], "changed");
    assert_eq!(updated["memory"]["recorded_by"], "agent:b");
    assert!(updated["memory"]["observed_at"].is_null());
    assert_eq!(updated["previous"]["state"], "superseded");
    assert_eq!(updated["previous"]["recorded_by"], "agent:a");
    cancel(client).await;
}

#[tokio::test]
async fn get_text_shows_the_whole_memory() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    let target = remember_in(&server, "s", "link target", &[]);
    let client = unix(&server.home, "/mcp").await;
    let stored = call(
        &client,
        "memory_write",
        json!({"scope":"s","text":"first line\nsecond line","summary":"Two lines",
            "kind":"fact","topics":["tides"],"entities":["place:harbour"],"metadata":{"k":"v"}}),
    )
    .await;
    let id = stored.structured_content.unwrap()["memory"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    server.ok(&["link", "add", &id, &target, "--relation", "related"]);
    let result = call(&client, "memory_get", json!({"ids":[id],"no_touch":true})).await;
    let text = text_block(&result);
    for line in [
        format!("id: {id}"),
        "scope: s".into(),
        "kind: fact".into(),
        "state: live".into(),
        "pinned: false".into(),
        "topics: tides".into(),
        "entities: place:harbour".into(),
        "summary: Two lines".into(),
        r#"metadata: {"k":"v"}"#.into(),
        format!("link: related -> {target}"),
        "first line".into(),
        "second line".into(),
    ] {
        assert!(text.lines().any(|l| l == line), "{line:?} in {text}");
    }
    assert!(
        text.lines().any(|l| l.starts_with("importance: ")),
        "{text}"
    );
    assert!(
        text.lines().any(|l| l.starts_with("created_at: ")),
        "{text}"
    );
    assert!(text.ends_with("text:\nfirst line\nsecond line"), "{text}");
    let cli = server.ok(&["get", "--no-touch", &id]);
    assert_eq!(result.structured_content.unwrap(), cli);
    cancel(client).await;
}

#[tokio::test]
async fn get_text_shows_relations_to_things() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    let software = concat!(env!("CARGO_MANIFEST_DIR"), "/docs/packages/software.toml");
    server.ok(&["package", "apply", "--in", software]);
    server.ok(&["package", "bind", "software", "s"]);
    let id = remember_in(&server, "s", "release planning", &[]);
    let session = "session:01abcdef-0000-4000-8000-000000000001";
    server.ok(&["link", "add", &id, "person:alex", "--relation", "about"]);
    server.ok(&[
        "link",
        "add",
        session,
        &id,
        "--relation",
        "worked_on",
        "--role",
        "operator",
        "--since",
        "2026-12-01",
    ]);
    let client = unix(&server.home, "/mcp").await;
    let text = text_block(&call(&client, "memory_get", json!({"ids":[id]})).await);
    for line in [
        "relation: about -> person:alex".to_owned(),
        format!("relation: worked_on <- {session} role=operator since=2026-12-01"),
    ] {
        assert!(text.lines().any(|l| l == line), "{line:?} in {text}");
    }
    assert_eq!(
        text.lines().filter(|l| l.starts_with("relation: ")).count(),
        2,
        "{text}"
    );
    cancel(client).await;
}

#[tokio::test]
async fn get_text_lists_missing_ids() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    let id = remember_in(&server, "s", "known memory", &[]);
    let unknown = "01890000-0000-7000-8000-000000000000";
    let client = unix(&server.home, "/mcp").await;
    let text = text_block(&call(&client, "memory_get", json!({"ids":[id, unknown]})).await);
    assert!(text.starts_with(&format!("id: {id}\n")), "{text}");
    assert!(text.contains("text:\nknown memory"), "{text}");
    assert_eq!(
        text.lines().last(),
        Some(format!("missing: {unknown}").as_str())
    );
    cancel(client).await;
}

#[tokio::test]
async fn vocabulary_width_errors_explain_the_pattern_without_rewriting() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    let file = server.home.path().join("width.json");
    let fixed = "^[0-9]{4}$";
    let ambiguous = "^([0-9]{3}|[0-9]{5})$";
    std::fs::write(
        &file,
        json!({"name":"workspace","description":"Workspace decisions","entities":[
            {"name":"decision","description":"Decision ID","pattern":fixed},
            {"name":"ticket","description":"Ticket ID","pattern":ambiguous}
        ]})
        .to_string(),
    )
    .unwrap();
    server.ok(&["package", "apply", "--in", file.to_str().unwrap()]);
    server.ok(&["package", "bind", "workspace", "*"]);
    let client = unix(&server.home, "/mcp").await;
    for (key, pattern, suggestion) in [
        ("decision:101", fixed, Some("decision:0101")),
        ("ticket:12", ambiguous, None),
    ] {
        let result = call(
            &client,
            "memory_write",
            json!({"text":"Check the release","entities":["project:demo",key]}),
        )
        .await;
        assert_eq!(result.is_error, Some(true));
        let text = text_block(&result);
        assert!(text.contains(pattern), "{text}");
        if let Some(form) = suggestion {
            assert!(text.contains(form), "{text}");
        }
        let value = result.structured_content.unwrap();
        assert_eq!(value["error"]["code"], "invalid_argument");
        assert_eq!(
            value["error"]["details"]["violations"][0]["rule"],
            "entity_key_invalid"
        );
        assert_eq!(
            value["error"]["details"]["violations"][0]["suggestion"],
            json!(suggestion)
        );
        assert_eq!(
            value["error"]["recovery"]["suggestions"][key],
            json!(suggestion)
        );
    }
    assert_eq!(server.ok(&["query"])["items"], json!([]));
    assert_eq!(server.ok(&["entity", "list"])["entities"], json!([]));
    let created = call(
        &client,
        "memory_write",
        json!({"text":"Check the release","entities":["decision:0101"]}),
    )
    .await;
    assert_eq!(
        created.structured_content.unwrap()["memory"]["entities"],
        json!(["decision:0101"])
    );
    cancel(client).await;
}

#[tokio::test]
async fn agents_cannot_extend_a_vocabulary() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    let before = server.ok(&["catalog"]);
    let client = unix(&server.home, "/mcp/default").await;
    let listed = tools(&client).await;
    assert!(listed.iter().all(|tool| tool.name != "memory_package"));
    assert!(listed.iter().any(|tool| tool.name == "memory_catalog"));
    let args = json!({"action":"apply","definition":{"name":"extra","description":"x"}});
    let params = CallToolRequestParams::new("memory_package")
        .with_arguments(args.as_object().unwrap().clone());
    let reply = timeout(BOUND, client.call_tool(params)).await.unwrap();
    assert!(
        reply.is_err() || reply.as_ref().unwrap().is_error == Some(true),
        "{reply:?}"
    );
    assert_eq!(server.ok(&["catalog"]), before);
    cancel(client).await;
}

#[tokio::test]
async fn split_groups_map_to_two_tools() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    let file = server.home.path().join("software.json");
    fs::write(
        &file,
        json!({"name":"software","description":"Software work","entities":[
            {"name":"mr","pattern":"^[a-z0-9][a-z0-9._-]*![0-9]+$","description":"Merge request"}]})
        .to_string(),
    )
    .unwrap();
    server.ok(&["package", "apply", "--in", file.to_str().unwrap()]);
    let client = unix(&server.home, "/mcp/admin").await;
    let listed = tools(&client).await;
    let read = listed
        .iter()
        .find(|tool| tool.name == "memory_catalog")
        .unwrap();
    let package = listed
        .iter()
        .find(|tool| tool.name == "memory_package")
        .unwrap();
    let fields = &package.input_schema["$defs"]["Definition"]["properties"];
    assert!(fields.get("views").is_some());
    assert!(fields.get("operations").is_none());
    let schema = serde_json::to_string(&*read.input_schema).unwrap();
    assert!(!schema.contains("\"bind\""), "{schema}");
    assert!(!schema.contains("\"action\""), "{schema}");
    assert!(schema.contains("\"check\""), "{schema}");
    let list = call(&client, "memory_catalog", json!({})).await;
    assert_eq!(list.structured_content.unwrap(), server.ok(&["catalog"]));
    let bind = json!({"action":"bind","package":"software","pattern":"project:*"});
    let tool = call(&client, "memory_package", bind)
        .await
        .structured_content
        .unwrap();
    assert_eq!(tool["changed"], true);
    server.ok(&["package", "unbind", "software", "project:*"]);
    assert_eq!(
        tool,
        server.ok(&["package", "bind", "software", "project:*"])
    );
    let wrong = call(
        &client,
        "memory_catalog",
        json!({"action":"bind","package":"software","pattern":"x"}),
    )
    .await;
    // The catalog reads only: the stray `bind` request changed nothing.
    assert_ne!(wrong.is_error, Some(true), "{wrong:?}");
    let bindings = server.ok(&["catalog"]);
    let software = bindings["packages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == "software")
        .unwrap();
    assert_eq!(software["bindings"], json!(["project:*"]));
    server.ok(&["write", "--scope", "work", "x"]);
    let saved = call(
        &client,
        "memory_saved",
        json!({"action":"add","scope":"work","view":{"name":"open","description":"d","query":{}}}),
    )
    .await
    .structured_content
    .unwrap();
    assert_eq!(saved["result"], "saved");
    let shown = call(&client, "memory_catalog", json!({"scope":"work"}))
        .await
        .structured_content
        .unwrap();
    assert_eq!(shown["views"][0]["name"], "local.open");
    cancel(client).await;
}

#[tokio::test]
async fn tool_schemas_have_no_top_level_combinator() {
    // Providers (Anthropic among them) reject a top-level `oneOf`/`anyOf`/`allOf` in a tool's
    // input schema, so every tool of every built-in toolset must advertise one flat object.
    let server = with_config(
        "[mcp.profiles.agent_set]\ntoolset = 'agent'\n[mcp.profiles.admin_set]\ntoolset = 'admin'\n",
    );
    let mut offenders = Vec::new();
    for profile in ["default", "admin", "agent_set", "admin_set"] {
        let client = unix(&server.home, &format!("/mcp/{profile}")).await;
        let listed = tools(&client).await;
        assert!(!listed.is_empty());
        for tool in listed {
            let schema = Value::Object((*tool.input_schema).clone());
            let combinator = ["oneOf", "anyOf", "allOf"]
                .into_iter()
                .any(|keyword| schema.get(keyword).is_some());
            if schema["type"] != json!("object") || combinator {
                offenders.push(format!("{profile}/{}", tool.name));
            }
        }
        cancel(client).await;
    }
    assert!(offenders.is_empty(), "offending tools: {offenders:?}");
}

#[tokio::test]
async fn grouped_tool_rejects_a_call_missing_an_action_argument() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    let client = unix(&server.home, "/mcp/admin").await;
    // `memory_entity`'s flat schema has no required properties of its own (`list` needs none),
    // so a missing action-specific argument (`entity`, here) must still fail clearly.
    let entity = tools(&client)
        .await
        .into_iter()
        .find(|tool| tool.name == "memory_entity")
        .unwrap();
    let action = &entity.input_schema["properties"]["action"]["description"];
    assert!(
        action
            .as_str()
            .is_some_and(|d| d.contains("add: entity") && !d.contains("list:")),
        "{action}"
    );
    let reply = call(&client, "memory_entity", json!({"action":"add"})).await;
    assert_eq!(reply.is_error, Some(true));
    let error = reply.structured_content.unwrap();
    assert_eq!(error["error"]["code"], "invalid_argument");
    assert!(
        error["error"]["message"]
            .as_str()
            .is_some_and(|m| m.contains("entity.add")),
        "{error}"
    );
    cancel(client).await;
}

#[tokio::test]
async fn type_limit_diagnostics_are_structured_and_readable_over_mcp() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    let file = server.home.path().join("limits.json");
    let definition = json!({"name":"samples","description":"Synthetic","types":{"sample_note":{
        "kind":"note","description":"Sample","behavior":"record",
        "fields":{"label":{"type":"string"}},
        "limits":{"summary":{"warn_above":100},"fields":{"label":{"refuse_above":2}}}}}});
    fs::write(&file, definition.to_string()).unwrap();
    server.ok(&["package", "apply", "--in", file.to_str().unwrap()]);
    server.ok(&["package", "bind", "samples", "test"]);
    let client = unix(&server.home, "/mcp/default").await;
    let summary = "Books to return before the library closes on Friday, including the field guide and the illustrated atlas";
    let valid = call(
        &client,
        "memory_write",
        json!({"scope":"test","type":"sample_note","text":"fixture","summary":summary}),
    )
    .await;
    let structured = valid.structured_content.as_ref().unwrap();
    assert_eq!(structured["memory"]["summary"], summary);
    assert_eq!(structured["warnings"][0]["threshold"], 100);
    assert_eq!(structured["warnings"][0]["length"], 104);
    let text = text_block(&valid);
    assert!(text.contains("summary has 104 characters; warning above 100"));
    assert_eq!(text.matches(summary).count(), 1);
    let refused = call(
        &client,
        "memory_write",
        json!({"scope":"test","type":"sample_note","fields":{"label":"three"}}),
    )
    .await;
    assert!(error_text(&refused).contains("fields.label has 5 characters; refusal above 2"));
    assert_eq!(server.ok(&["stats"])["total"], 1);
    cancel(client).await;
}

#[tokio::test]
async fn typed_writes_through_the_agent_tools() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    let file = format!(
        "{}/docs/packages/commitments.toml",
        env!("CARGO_MANIFEST_DIR")
    );
    server.ok(&["package", "apply", "--in", &file]);
    server.ok(&["package", "bind", "commitments", "*"]);
    let client = unix(&server.home, "/mcp/default").await;
    let promise = call(
        &client,
        "memory_write",
        json!({"scope":"personal","type":"commitment","text":"Review the proposal",
               "fields":{"responsible":"person:me","beneficiary":"agent:reviewer"}}),
    )
    .await
    .structured_content
    .unwrap();
    // The agent entity is unresolved in a scope without `agent`, but the capture succeeds.
    assert_eq!(promise["memory"]["fields"]["status"], "open");
    assert_eq!(promise["memory"]["validation"]["status"], "incomplete");
    // A typo is refused before anything is written and points at the catalog.
    let typo = call(
        &client,
        "memory_write",
        json!({"scope":"personal","type":"commitment","text":"x","fields":{"statuz":"open"}}),
    )
    .await;
    assert_eq!(typo.is_error, Some(true));
    let text = serde_json::to_string(&typo.content).unwrap();
    assert!(text.contains("statuz"), "{text}");
    let id = promise["memory"]["id"].as_str().unwrap();
    let patched = call(
        &client,
        "memory_write",
        json!({"id":id,"expected_version":1,"fields":{"beneficiary":"person:alex"}}),
    )
    .await
    .structured_content
    .unwrap();
    assert_eq!(patched["memory"]["validation"]["status"], "complete");
    let batch = call(
        &client,
        "memory_write",
        json!({"scope":"personal","writes":[
            {"as":"talk","kind":"event","text":"A conversation"},
            {"type":"commitment","text":"Follow up","evidence":["$talk"],
             "fields":{"responsible":"person:me","beneficiary":"person:alex"}}]}),
    )
    .await
    .structured_content
    .unwrap();
    assert_eq!(batch["items"].as_array().unwrap().len(), 2);
    assert_eq!(server.ok(&["stats"])["total"], 3);
    cancel(client).await;
}

fn error_text(reply: &CallToolResult) -> String {
    assert_eq!(reply.is_error, Some(true));
    reply
        .content
        .iter()
        .filter_map(|block| block.as_text().map(|text| text.text.clone()))
        .collect()
}

#[tokio::test]
async fn a_write_conflict_shows_the_current_version_in_its_text() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    let file = format!(
        "{}/docs/packages/commitments.toml",
        env!("CARGO_MANIFEST_DIR")
    );
    server.ok(&["package", "apply", "--in", &file]);
    server.ok(&["package", "bind", "commitments", "*"]);
    let client = unix(&server.home, "/mcp/default").await;
    let created = |reply: CallToolResult| {
        reply.structured_content.unwrap()["memory"]["id"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    // A plain memory: the text names both versions; empty fields are left out.
    let id = created(
        call(
            &client,
            "memory_write",
            json!({"scope":"personal","kind":"fact","text":"First"}),
        )
        .await,
    );
    call(
        &client,
        "memory_write",
        json!({"id":id,"expected_version":1,"text":"Second"}),
    )
    .await;
    let stale = call(
        &client,
        "memory_write",
        json!({"id":id,"expected_version":1,"text":"Third"}),
    )
    .await;
    let text = error_text(&stale);
    assert!(
        text.starts_with("conflict: memory version changed "),
        "{text}"
    );
    assert!(text.contains(r#""version":2"#), "{text}");
    assert!(text.contains(r#""expected_version":1"#), "{text}");
    assert!(!text.contains("fields"), "{text}");
    // A typed record: the text also carries the current fields, for a patch and a supersede.
    let id = created(
        call(
            &client,
            "memory_write",
            json!({"scope":"personal","type":"commitment","text":"Review the proposal",
                   "fields":{"responsible":"person:me","beneficiary":"agent:reviewer"}}),
        )
        .await,
    );
    call(
        &client,
        "memory_write",
        json!({"id":id,"expected_version":1,"fields":{"beneficiary":"person:alex"}}),
    )
    .await;
    for stale in [
        json!({"id":id,"expected_version":1,"fields":{"beneficiary":"person:sam"}}),
        json!({"supersede":id,"expected_version":1,"text":"Replacement"}),
    ] {
        let text = error_text(&call(&client, "memory_write", stale).await);
        assert!(text.starts_with("conflict: "), "{text}");
        assert!(text.contains(r#""version":2"#), "{text}");
        assert!(text.contains(r#""expected_version":1"#), "{text}");
        assert!(text.contains(r#""beneficiary":"person:alex""#), "{text}");
        assert!(text.len() < 1024, "{text}");
    }
    cancel(client).await;
}

#[tokio::test]
async fn a_second_agent_reuses_a_local_question() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    server.ok(&[
        "write",
        "--scope",
        "work",
        "--kind",
        "fact",
        "Call Sam about the audit",
    ]);
    server.ok(&[
        "write",
        "--scope",
        "work",
        "--kind",
        "note",
        "Lunch is at noon",
    ]);
    server.ok(&[
        "write",
        "--scope",
        "other",
        "--kind",
        "fact",
        "Other scope fact",
    ]);
    let admin = unix(&server.home, "/mcp/admin").await;
    let reader = unix(&server.home, "/mcp/reader").await;
    let names: Vec<_> = tools(&reader)
        .await
        .into_iter()
        .map(|t| t.name.to_string())
        .collect();
    assert!(
        !names.iter().any(|name| name == "memory_saved"),
        "{names:?}"
    );
    let save = |expected: Option<i64>| {
        let mut request = json!({
            "action": "add", "scope": "work", "view": {"name": "follow-up",
            "description": "Facts to follow up", "query": {"kind": "fact"}},
        });
        if let Some(version) = expected {
            request["expected_version"] = version.into();
        }
        request
    };
    let saved = call(&admin, "memory_saved", save(None))
        .await
        .structured_content
        .unwrap();
    assert_eq!(
        (saved["result"].as_str(), saved["version"].as_i64()),
        (Some("saved"), Some(1))
    );
    // The reader finds the definition and runs it without rebuilding the query.
    let shown = call(
        &reader,
        "memory_catalog",
        json!({"scope": "work", "view": "local.follow-up"}),
    )
    .await
    .structured_content
    .unwrap();
    assert_eq!(shown["views"][0]["name"], "local.follow-up");
    let ran = call(
        &reader,
        "memory_query",
        json!({"view": "local.follow-up", "scopes": ["work"]}),
    )
    .await
    .structured_content
    .unwrap();
    assert_eq!(ran["view"]["name"], "local.follow-up");
    assert_eq!(ran["view"]["version"], 1);
    assert_eq!(ran["searched_scopes"], json!(["work"]));
    let rows = ran["items"].as_array().unwrap();
    assert_eq!(rows.len(), 1, "{ran}");
    assert!(rows[0]["summary"].as_str().unwrap().contains("Call Sam"));
    // A stale editor is refused with the current version; the edit does not land.
    let fresh = call(&admin, "memory_saved", save(Some(1)))
        .await
        .structured_content
        .unwrap();
    assert_eq!(
        fresh["version"], 1,
        "an identical save changes nothing: {fresh}"
    );
    let mut changed = save(Some(1));
    changed["view"]["query"] = json!({"kind": "note"});
    let revised = call(&admin, "memory_saved", changed.clone())
        .await
        .structured_content
        .unwrap();
    assert_eq!(revised["version"], 2);
    let stale = error_text(&call(&admin, "memory_saved", changed).await);
    assert!(stale.starts_with("conflict: "), "{stale}");
    assert!(stale.ends_with(r#" {"version":2}"#), "{stale}");
    // Nothing outside `work` supplies results, and the other scope has no such view.
    let elsewhere = call(
        &reader,
        "memory_query",
        json!({"view": "local.follow-up", "scopes": ["other"]}),
    )
    .await;
    assert_eq!(elsewhere.is_error, Some(true), "{elsewhere:?}");
    assert_eq!(
        elsewhere.structured_content.unwrap()["error"]["code"],
        "not_found"
    );
    cancel(reader).await;
    cancel(admin).await;
}

#[tokio::test]
async fn local_names_do_not_join_unrelated_scopes() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    for scope in ["work:a", "work:b"] {
        server.ok(&[
            "write",
            "--scope",
            scope,
            "--kind",
            "fact",
            &format!("Fact in {scope}"),
        ]);
    }
    let admin = unix(&server.home, "/mcp/admin").await;
    for scope in ["work:a", "work:b"] {
        let saved = call(
            &admin,
            "memory_saved",
            json!({
                "action": "add", "scope": scope, "view": {"name": "follow-up",
                "description": "Facts", "query": {"kind": "fact"}},
            }),
        )
        .await;
        assert_ne!(saved.is_error, Some(true), "{saved:?}");
    }
    for scopes in [json!(["work:*"]), json!(["*"]), json!(["work:a", "work:b"])] {
        tool_fault(
            &admin,
            "memory_query",
            json!({"view": "local.follow-up", "scopes": scopes}),
            "invalid_argument",
        )
        .await;
    }
    let one = call(
        &admin,
        "memory_query",
        json!({"view": "local.follow-up", "scopes": ["work:b"]}),
    )
    .await
    .structured_content
    .unwrap();
    assert_eq!(one["searched_scopes"], json!(["work:b"]));
    assert_eq!(one["items"].as_array().unwrap().len(), 1);
    // `local` is reserved: no package may take the name.
    let file = server.home.path().join("local.json");
    std::fs::write(
        &file,
        json!({"name": "local", "description": "x"}).to_string(),
    )
    .unwrap();
    let refused = server.run(&["package", "apply", "--in", file.to_str().unwrap()]);
    assert!(!refused.status.success());
    cancel(admin).await;
}

/// `Narrow` and `by_change` exist for the reads of the UI. No request names them, and one that
/// tries is answered as if it had not.
#[tokio::test]
async fn additions_for_the_ui_stay_out_of_the_tools() {
    let server = with_config("[mcp.profiles.every]\ntoolset = 'all'\n");
    let first = server.ok(&["write", "--scope", "lab", "gimble one"]);
    server.ok(&["write", "--scope", "lab", "gimble two"]);
    let first = first["memory"]["id"].as_str().unwrap();
    server.ok(&["write", "--id", first, "--summary", "gimble one, changed"]);
    let client = unix(&server.home, "/mcp/every").await;

    for tool in tools(&client).await {
        let schema = serde_json::to_string(&*tool.input_schema).unwrap();
        for name in ["by_change", "narrow", "Narrow", "untyped\":{"] {
            assert!(!schema.contains(name), "{} has {name}", tool.name);
        }
    }
    let recall = tools(&client).await;
    let recall = recall.iter().find(|t| t.name == "memory_recall").unwrap();
    for name in ["type", "where", "state", "untyped"] {
        assert!(recall.input_schema["properties"][name].is_null(), "{name}");
    }

    for (tool, plain, more) in [
        (
            "memory_query",
            json!({"scopes":["lab"]}),
            json!({"by_change":true}),
        ),
        (
            "memory_recall",
            json!({"scopes":["lab"],"query":"gimble","mode":"keyword","no_touch":true}),
            json!({"type":"nope","untyped":true,"state":"forgotten"}),
        ),
    ] {
        let mut with = plain.clone();
        let more = more.as_object().unwrap().clone();
        with.as_object_mut().unwrap().extend(more);
        let order = |result: CallToolResult| {
            let value = serde_json::to_value(result).unwrap();
            assert_ne!(value["isError"], json!(true), "{value}");
            let content = &value["structuredContent"];
            let rows = content["items"]
                .as_array()
                .or(content["results"].as_array());
            let rows = rows.unwrap_or_else(|| panic!("{value}")).iter();
            rows.map(|row| row["id"].clone()).collect::<Vec<_>>()
        };
        let expected = order(call(&client, tool, plain).await);
        assert_eq!(expected.len(), 2);
        assert_eq!(order(call(&client, tool, with).await), expected, "{tool}");
    }
    cancel(client).await;
}
