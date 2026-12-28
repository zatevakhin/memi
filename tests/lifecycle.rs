mod support;

use std::{
    fs,
    io::{BufRead, BufReader},
    process::{Command, Stdio},
    time::Duration,
};

use serde_json::Value;
use support::server::{TestHome, TestServer, fault, ok};

#[path = "support/fake_embedder.rs"]
mod fake_embedder;

#[test]
fn healthy_server() {
    let home = TestHome::new();
    let fake = fake_embedder::FakeEmbedder::start();
    home.embedding_config(&fake.url, "");
    let server = TestServer::start(home, &[], &[]);
    let reply = server.ok(&["write", "postgres"]);
    server.wait_embedding(reply["memory"]["id"].as_str().unwrap(), "embedded");
    let status = server.ok(&["server", "status"]);
    assert_eq!(status["state"], "running");
    assert_eq!(status["pid"], server.pid());
    assert_eq!(status["socket"], server.home.socket().to_str().unwrap());
    for key in ["store", "embedding", "mcp"] {
        assert_eq!(status["subsystems"][key], "ok");
    }
}

#[test]
fn endpoint_down() {
    let home = TestHome::new();
    let fake = fake_embedder::FakeEmbedder::start();
    home.embedding_config(&fake.url, "");
    drop(fake);
    let server = TestServer::start(home, &[], &[]);
    let reply = server.ok(&["write", "postgres"]);
    assert_eq!(reply["memory"]["embedding"]["state"], "pending");
    let until = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        let status = server.ok(&["server", "status"]);
        if status["state"] == "degraded" {
            assert_eq!(
                status["subsystems"]["embedding"]["error"]["code"],
                "endpoint_unavailable"
            );
            break;
        }
        assert!(
            std::time::Instant::now() < until,
            "expected degraded status: {status}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        server.ok(&["recall", "--mode", "keyword", "postgres"])["results"][0]["id"],
        reply["memory"]["id"]
    );
}

#[test]
fn status_never_starts_a_server() {
    let home = TestHome::new();
    let status = home
        .command(&["server", "status"])
        .env("MEMI_START_SERVER", "1")
        .output()
        .unwrap();
    assert_eq!(ok(&status)["state"], "stopped");
    assert_eq!(fs::read_dir(home.path()).unwrap().count(), 0);
}

#[test]
fn already_running() {
    let server = TestServer::new();
    let result = server.ok(&["server", "start"]);
    assert_eq!(result["outcome"], "already_running");
    assert_eq!(result["status"]["pid"], server.pid());
    assert!(!server.home.path().join("state/server.log").exists());
}

#[test]
fn server_fails_before_readiness() {
    let home = TestHome::new();
    fs::write(home.path().join("config.toml"), "not valid TOML").unwrap();
    let output = home.run(&["server", "start", "--timeout", "3s"]);
    let error = fault(&output, 1, "invalid_config");
    assert!(output.stderr.is_empty(), "{output:?}");
    assert_eq!(error["details"]["exit_status"], 1);
    assert_eq!(
        error["details"]["log"],
        home.path().join("state/server.log").to_str().unwrap()
    );
    assert!(!home.socket().exists());
}

#[test]
fn does_not_hold_the_terminal() {
    let home = TestHome::new();
    let mut start = home
        .command(&["server", "start"])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut cat = Command::new("cat")
        .stdin(start.stdout.take().unwrap())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut output = BufReader::new(cat.stdout.take().unwrap());
    let (send, receive) = std::sync::mpsc::channel();
    let reader = std::thread::spawn(move || {
        let mut line = String::new();
        let result = output.read_line(&mut line).map(|_| line);
        let mut next = String::new();
        let eof = output.read_line(&mut next).ok() == Some(0);
        let _ = send.send((result, eof));
    });
    let result = receive.recv_timeout(Duration::from_secs(5));
    if result.is_err() {
        let _ = cat.kill();
        let _ = start.kill();
    }
    let start_exited = start.wait().unwrap();
    let cat_exited = cat.wait().unwrap();
    reader.join().unwrap();
    let (output, eof) = result.unwrap();
    assert!(start_exited.success() && cat_exited.success() && eof);
    assert_eq!(
        serde_json::from_str::<Value>(&output.unwrap()).unwrap()["outcome"],
        "started"
    );
    assert_eq!(ok(&home.run(&["server", "status"]))["state"], "running");
    ok(&home.run(&["server", "stop"]));
}

#[test]
fn stale_pid_file() {
    let home = TestHome::new();
    fs::create_dir(home.socket().parent().unwrap()).unwrap();
    let pid_path = home.socket().with_file_name("memi.pid");
    let mut unrelated = Command::new("sleep").arg("30").spawn().unwrap();
    fs::write(&pid_path, format!("{}\n", unrelated.id())).unwrap();
    let stopped = home.run(&["server", "stop"]);
    let alive = unrelated.try_wait().unwrap().is_none();
    let _ = unrelated.kill();
    let _ = unrelated.wait();
    assert!(alive);
    let stopped = ok(&stopped);
    assert_eq!(stopped["outcome"], "already_stopped");
    assert_eq!(stopped["stale"]["pid_file"], true);
    assert!(pid_path.exists());
}

#[test]
fn start_and_return() {
    let home = TestHome::new();
    let started = ok(&home.run(&["server", "start"]));
    assert_eq!(started["outcome"], "started");
    assert_eq!(started["status"]["mcp"]["enabled"], true);
    let running = ok(&home.run(&["server", "status"]));
    assert_eq!(running["pid"], started["status"]["pid"]);
    ok(&home.run(&["server", "stop"]));
}

#[cfg(feature = "ui")]
#[test]
fn server_start_hint_uses_the_bound_ui_url_even_when_already_running() {
    let home = TestHome::new();
    let output = home.run(&["server", "start", "--ui", "--http-port", "0"]);
    let started = ok(&output);
    assert_eq!(started.as_object().unwrap().len(), 3);
    assert_eq!(started["outcome"], "started");
    assert_eq!(started["status"]["ui"]["enabled"], true);
    let address: std::net::SocketAddr = started["status"]["http"]["address"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    assert!(!matches!(address.port(), 0 | 42069 | 9001));
    let url = started["status"]["ui"]["url"].as_str().unwrap();
    assert_eq!(url, format!("http://{address}"));
    let hint = format!("Web UI: {url}\n");

    let again = home.run(&["server", "start", "--ui=false"]);
    let running = ok(&again);
    assert_eq!(running.as_object().unwrap().len(), 3);
    assert_eq!(running["outcome"], "already_running");
    assert_eq!(running["status"]["pid"], started["status"]["pid"]);
    assert_eq!(running["status"]["ui"], started["status"]["ui"]);
    assert_eq!(output.stderr, hint.as_bytes());
    assert_eq!(again.stderr, hint.as_bytes());
}

#[test]
fn server_start_hint_explains_how_to_enable_the_ui_unless_quiet() {
    for quiet in [true, false] {
        let home = TestHome::new();
        let mut args = vec!["server", "start", "--ui=false"];
        if quiet {
            args.insert(0, "--quiet");
        }
        let output = home.run(&args);
        let started = ok(&output);
        assert_eq!(started.as_object().unwrap().len(), 3);
        assert_eq!(started["outcome"], "started");
        assert_eq!(
            started["status"]["ui"],
            serde_json::json!({"enabled": false, "url": null})
        );
        let expected = if quiet {
            ""
        } else {
            "Web UI is off; set [server] ui = true to enable it.\n"
        };
        assert_eq!(String::from_utf8_lossy(&output.stderr), expected);
    }
}

#[test]
fn restart_turns_mcp_off() {
    let port = free_http_port();
    let server = TestServer::start(
        TestHome::new(),
        &[
            "--http",
            "--http-host",
            "127.0.0.1",
            "--http-port",
            &port,
            "--mcp",
        ],
        &[],
    );
    let record = server.ok(&["write", "still here after restart"]);
    // The retained flag must win before settings validation (UI requires HTTP).
    fs::write(
        server.home.path().join("config.toml"),
        "[server]\nui = true\n",
    )
    .unwrap();
    let restarted = ok(&server
        .home
        .command(&["server", "restart", "--mcp=false", "--timeout", "8s"])
        .env("MEMI_HTTP", "false")
        .env("MEMI_HTTP_HOST", "127.0.0.2")
        .output()
        .unwrap());
    let status = &restarted["status"];
    assert_ne!(status["pid"], server.pid());
    assert_eq!(status["config"]["http_host"]["source"], "flag");
    assert_eq!(status["http"]["address"], format!("127.0.0.1:{port}"));
    assert_eq!(status["mcp"]["enabled"], false);
    assert_eq!(status["http"]["mcp"], false);
    assert_eq!(status["ui"]["enabled"], true);
    assert!(
        !status["options"]
            .as_array()
            .unwrap()
            .iter()
            .any(|arg| arg == "--timeout")
    );
    let result = server.ok(&[
        "--no-touch",
        "get",
        record["memory"]["id"].as_str().unwrap(),
    ]);
    assert_eq!(result["memories"][0]["text"], "still here after restart");

    let ephemeral = server.ok(&["server", "restart", "--http-port", "0"]);
    let repeated = server.ok(&["server", "restart"]);
    for result in [&ephemeral, &repeated] {
        let status = &result["status"];
        let config = &status["config"];
        assert_eq!(
            config["http_port"],
            serde_json::json!({"value":0,"source":"flag"})
        );
        assert_eq!(config["http_host"]["source"], "flag");
        assert_eq!(
            config["mcp"],
            serde_json::json!({"value":false,"source":"flag"})
        );
        let address: std::net::SocketAddr =
            status["http"]["address"].as_str().unwrap().parse().unwrap();
        assert_ne!(address.port(), 0);
    }
    server.ok(&["server", "stop"]);
}

fn free_http_port() -> String {
    loop {
        let probe = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = probe.local_addr().unwrap().port();
        if !matches!(port, 42069 | 9001) {
            return port.to_string();
        }
    }
}

#[test]
fn restart_reloads_changed_and_removed_settings() {
    let home = TestHome::new();
    let settings = home.path().join("config.toml");
    let original_port = free_http_port();
    fs::write(&settings, "[server]\nui = true\nmcp = false\n").unwrap();
    let started = ok(&home
        .command(&["server", "start"])
        .env("MEMI_HTTP_PORT", &original_port)
        .output()
        .unwrap());
    let before = &started["status"];
    assert_eq!(before["ui"]["enabled"], true);
    assert_eq!(before["mcp"]["enabled"], false);
    assert_eq!(
        before["http"]["address"],
        format!("127.0.0.1:{original_port}")
    );

    // Pick a different port while the first server still has its port bound.
    let updated_port = free_http_port();
    fs::write(&settings, "[server]\nui = false\nmcp = false\n").unwrap();
    let restarted = ok(&home
        .command(&["server", "restart"])
        .env("MEMI_HTTP_PORT", &updated_port)
        .output()
        .unwrap());
    let after = &restarted["status"];
    assert_ne!(after["pid"], before["pid"]);
    assert_eq!(after["ui"]["enabled"], false);
    assert_eq!(after["config"]["ui"]["source"], "file");
    assert_eq!(
        after["http"]["address"],
        format!("127.0.0.1:{updated_port}")
    );
    assert_eq!(after["config"]["http_port"]["source"], "env");
    assert_eq!(after["options"], serde_json::json!([]));

    fs::remove_file(settings).unwrap();
    let restarted = ok(&home
        .command(&["server", "restart"])
        .env_remove("MEMI_HTTP_PORT")
        // Observe the default port without binding to it.
        .env("MEMI_HTTP", "false")
        .output()
        .unwrap());
    let fallback = &restarted["status"];
    assert_ne!(fallback["pid"], after["pid"]);
    let config = &fallback["config"];
    assert_eq!(
        config["ui"],
        serde_json::json!({"value":false,"source":"default"})
    );
    assert_eq!(
        config["mcp"],
        serde_json::json!({"value":true,"source":"default"})
    );
    assert_eq!(
        config["http_port"],
        serde_json::json!({"value":3040,"source":"default"})
    );
    assert_eq!(fallback["http"]["enabled"], false);
    assert_eq!(fallback["options"], serde_json::json!([]));
}

#[test]
fn server_settings_are_shown() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    let config = server.ok(&["config", "show"]);
    assert_eq!(
        config["server"]["mcp"],
        serde_json::json!({"value":true,"source":"flag"})
    );
}

#[tokio::test]
async fn restart_keeps_options() {
    use rmcp::{ServiceExt, transport::StreamableHttpClientTransport};
    let probe = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = probe.local_addr().unwrap().port().to_string();
    drop(probe);
    let server = TestServer::start(TestHome::new(), &["--http-port", &port], &[]);
    let before = server.ok(&["server", "status"]);
    let restarted = server.ok(&["server", "restart"]);
    assert_ne!(before["pid"], restarted["status"]["pid"]);
    assert_eq!(before["mcp"]["url"], restarted["status"]["mcp"]["url"]);
    assert_eq!(
        restarted["status"]["mcp"]["url"],
        format!("http://127.0.0.1:{port}/mcp")
    );
    tokio::time::timeout(Duration::from_secs(8), async {
        let http = reqwest::Client::builder()
            .tls_certs_only([])
            .no_proxy()
            .build()
            .unwrap();
        let config =
            rmcp::transport::streamable_http_client::StreamableHttpClientTransportConfig::with_uri(
                format!("http://127.0.0.1:{port}/mcp"),
            );
        let client =
            ().serve(StreamableHttpClientTransport::with_client(http, config))
                .await
                .unwrap();
        assert_eq!(client.list_all_tools().await.unwrap().len(), 7);
        client.cancel().await.unwrap();
    })
    .await
    .unwrap();
    server.ok(&["server", "stop"]);
}

#[test]
fn restart_refuses_to_drop_flag_token() {
    let server = TestServer::start(TestHome::new(), &["--mcp-token", "flag-secret"], &[]);
    let before = server.ok(&["server", "status"]);
    assert_eq!(before["mcp"]["token"], true);
    assert!(!before.to_string().contains("flag-secret"));
    fault(&server.run(&["server", "restart"]), 1, "invalid_argument");
    fault(
        &server.run(&["server", "restart", "--http-port", "0"]),
        1,
        "invalid_argument",
    );
    assert_eq!(server.ok(&["server", "status"])["pid"], before["pid"]);
    let restarted = server.ok(&["server", "restart", "--mcp-token", "flag-secret"]);
    assert_ne!(restarted["status"]["pid"], before["pid"]);
    assert_eq!(restarted["status"]["mcp"]["token"], true);
    assert_eq!(mcp_status(&restarted["status"], "wrong"), 401);
    assert_ne!(mcp_status(&restarted["status"], "flag-secret"), 401);
    assert!(!restarted.to_string().contains("flag-secret"));
    server.ok(&["server", "stop"]);
}

fn command_line(pid: &Value) -> String {
    let pid = pid.as_u64().expect("status pid");
    if cfg!(target_os = "linux") {
        String::from_utf8(fs::read(format!("/proc/{pid}/cmdline")).unwrap())
            .unwrap()
            .replace('\0', " ")
    } else {
        let output = Command::new("ps")
            .args(["-o", "args=", "-p", &pid.to_string()])
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout).unwrap()
    }
}

/// HTTP status of a bearer POST to `/mcp` on the server's HTTP listener.
fn mcp_status(status: &Value, token: &str) -> u16 {
    use std::io::{Read, Write};
    let address = status["http"]["address"].as_str().expect("http address");
    let mut stream = std::net::TcpStream::connect(address).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    write!(
        stream,
        "POST /mcp HTTP/1.1\r\nHost: {address}\r\nAuthorization: Bearer {token}\r\n\
         Content-Length: 0\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut head = [0; 12];
    stream.read_exact(&mut head).unwrap();
    std::str::from_utf8(&head[9..12]).unwrap().parse().unwrap()
}

#[test]
fn detached_server_token_stays_off_the_command_line() {
    let home = TestHome::new();
    let started = ok(&home
        .command(&["server", "start", "--mcp-token", "flag-secret"])
        // An unrelated environment token must neither win nor make the flag token reusable.
        .env("MEMI_MCP_TOKEN", "env-secret")
        .output()
        .unwrap());
    let pid = started["status"]["pid"].clone();
    let args = command_line(&pid);
    assert!(args.contains("serve"), "{args}");
    assert!(!args.contains("secret"), "{args}");
    assert_eq!(started["status"]["mcp"]["token"], true);
    assert_eq!(
        started["status"]["config"]["mcp_token"],
        serde_json::json!({"value":true,"source":"flag"})
    );
    assert_eq!(mcp_status(&started["status"], "env-secret"), 401);
    assert_ne!(mcp_status(&started["status"], "flag-secret"), 401);
    let refused = home
        .command(&["server", "restart"])
        .env("MEMI_MCP_TOKEN", "env-secret")
        .output()
        .unwrap();
    fault(&refused, 1, "invalid_argument");
    assert_eq!(ok(&home.run(&["server", "status"]))["pid"], pid);
    let restarted = ok(&home.run(&["server", "restart", "--mcp-token", "flag-secret"]));
    let next = restarted["status"]["pid"].clone();
    assert_ne!(next, pid);
    let args = command_line(&next);
    assert!(args.contains("serve") && !args.contains("secret"), "{args}");
    assert_eq!(restarted["status"]["mcp"]["token"], true);
    assert_eq!(restarted["status"]["config"]["mcp_token"]["source"], "flag");
    assert_ne!(mcp_status(&restarted["status"], "flag-secret"), 401);

    let switched = ok(&home
        .command(&["server", "restart", "--http-port", "0"])
        .env("MEMI_MCP_TOKEN", "env-secret")
        .output()
        .unwrap());
    assert_eq!(switched["status"]["config"]["mcp_token"]["source"], "env");
    assert_eq!(mcp_status(&switched["status"], "flag-secret"), 401);
    assert_ne!(mcp_status(&switched["status"], "env-secret"), 401);
    fault(&home.run(&["server", "restart"]), 1, "invalid_argument");
    assert_eq!(
        ok(&home.run(&["server", "status"]))["pid"],
        switched["status"]["pid"]
    );
    ok(&home.run(&["server", "stop"]));
}

fn api_url(status: &Value) -> String {
    format!("http://{}", status["http"]["address"].as_str().unwrap())
}

fn remote_round_trip(client: &TestHome, url: &str, token: Option<&str>) {
    let mut args = vec!["--url", url];
    if let Some(token) = token {
        args.extend(["--token", token]);
    }
    let mut write = args.clone();
    write.extend(["write", "remote control round trip"]);
    let memory = ok(&client.run(&write));
    args.extend(["recall", "round trip", "--mode", "keyword"]);
    let recalled = ok(&client.run(&args));
    assert_eq!(recalled["results"][0]["id"], memory["memory"]["id"]);
}

#[test]
fn remote_api_without_token_takes_precedence_over_a_live_socket() {
    let local = TestServer::start(TestHome::new(), &["--http=false"], &[]);
    assert_eq!(local.ok(&["server", "status"])["http"]["enabled"], false);
    let remote = TestServer::start(TestHome::new(), &["--http-host", "0.0.0.0"], &[]);
    let status = remote.ok(&["server", "status"]);
    let url = api_url(&status).replace("0.0.0.0", "127.0.0.1");
    remote_round_trip(&local.home, &url, None);
    assert_eq!(
        local.ok(&["--url", &url, "server", "status"])["pid"],
        remote.pid()
    );
    assert_eq!(remote.stderr().matches("without a token").count(), 1);
}

#[test]
fn remote_api_token_is_required_and_redacted() {
    let server = TestServer::start(TestHome::new(), &["--api-token", "server-secret"], &[]);
    let status = server.ok(&["server", "status"]); // Unix requires no token.
    assert_eq!(status["api"]["token"], true);
    let url = api_url(&status);
    let client = TestHome::new().with_socket("missing.sock");
    remote_round_trip(&client, &url, Some("server-secret"));
    for args in [
        vec!["--url", &url],
        vec!["--url", &url, "--token", "wrong-secret"],
    ] {
        let output = client.run(&[args, vec!["server", "status"]].concat());
        let fault = fault(&output, 3, "unauthorized");
        assert_eq!(fault["message"], "missing or invalid API token");
        for stream in [&output.stdout, &output.stderr] {
            assert!(!String::from_utf8_lossy(stream).contains("secret"));
        }
    }
    let config = ok(&client.run(&["--url", &url, "--token", "server-secret", "config", "show"]));
    assert_eq!(
        config["url"],
        serde_json::json!({"value":url,"source":"flag"})
    );
    assert_eq!(
        config["token"],
        serde_json::json!({"value":true,"source":"flag"})
    );
    assert_eq!(
        config["server"]["api_token"],
        serde_json::json!({"value":true,"source":"flag"})
    );
    assert!(!config.to_string().contains("server-secret"));
}

#[test]
fn remote_api_detached_start_and_restart_keep_token_off_argv() {
    let home = TestHome::new();
    fs::write(
        home.path().join("config.toml"),
        "[server]\napi_token = 'file-secret'\nhttp_port = 0\n",
    )
    .unwrap();
    let started = ok(&home
        .command(&[
            "server",
            "start",
            "--api-token",
            "flag-secret",
            "--mcp=false",
        ])
        .env("MEMI_API_TOKEN", "env-secret")
        .env("MEMI_HTTP_HOST", "127.0.0.1")
        .output()
        .unwrap());
    let status = &started["status"];
    assert_eq!(
        status["config"]["http_host"],
        serde_json::json!({"value":"127.0.0.1","source":"env"})
    );
    assert_eq!(
        status["config"]["api_token"],
        serde_json::json!({"value":true,"source":"flag"})
    );
    assert!(!command_line(&status["pid"]).contains("secret"));
    fault(&home.run(&["server", "restart"]), 1, "invalid_argument");
    assert_eq!(ok(&home.run(&["server", "status"]))["pid"], status["pid"]);
    let next = ok(&home.run(&[
        "server",
        "restart",
        "--http-port",
        "0",
        "--api-token",
        "flag-secret",
    ]));
    let status = &next["status"];
    assert!(!command_line(&status["pid"]).contains("secret"));
    assert_eq!(
        status["config"]["mcp"],
        serde_json::json!({"value":false,"source":"flag"})
    );
    let url = api_url(status);
    let client = TestHome::new();
    fs::write(
        client.path().join("config.toml"),
        "[client]\nurl = 'http://invalid:12'\ntoken = 'file-secret'\n",
    )
    .unwrap();
    let got = ok(&client
        .command(&["config", "show"])
        .env("MEMI_URL", &url)
        .env("MEMI_TOKEN", "flag-secret")
        .output()
        .unwrap());
    assert_eq!(got["url"], serde_json::json!({"value":url,"source":"env"}));
    assert_eq!(
        got["token"],
        serde_json::json!({"value":true,"source":"env"})
    );
    assert_eq!(got["server"]["api_token"]["source"], "flag");

    let switched = ok(&home.run(&["server", "restart", "--http-port", "0"]));
    assert_eq!(switched["status"]["config"]["api_token"]["source"], "file");
    let url = api_url(&switched["status"]);
    fault(
        &client.run(&["--url", &url, "--token", "flag-secret", "server", "status"]),
        3,
        "unauthorized",
    );
    let got = ok(&client.run(&["--url", &url, "--token", "file-secret", "server", "status"]));
    assert_eq!(got["pid"], switched["status"]["pid"]);
}

#[test]
fn unavailable_remote_api_does_not_start_a_local_server() {
    let port = tokio::net::TcpSocket::new_v4().unwrap();
    port.bind("127.0.0.1:0".parse().unwrap()).unwrap();
    let url = format!("http://{}", port.local_addr().unwrap());
    let client = TestHome::new();
    fault(
        &client.run(&[
            "--start-server",
            "--url",
            &url,
            "write",
            "must not be written",
        ]),
        2,
        "daemon_unavailable",
    );
    assert!(!client.socket().exists());
}

#[test]
fn remote_lifecycle_refusal_explains_the_winning_url() {
    let listener = loop {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        if !matches!(listener.local_addr().unwrap().port(), 42069 | 9001) {
            break listener;
        }
    };
    listener.set_nonblocking(true).unwrap();
    let ip_port = listener.local_addr().unwrap();
    let flag_address = format!("http://{ip_port}");
    let env_address = format!("https://{ip_port}");
    let file_address = format!("http://localhost:{}", ip_port.port());
    let flag_url = format!("{flag_address}/flag-private-path");
    let env_url = format!("{env_address}/env-private-path");
    let home = TestHome::new();
    fs::write(
        home.path().join("config.toml"),
        format!(
            "[client]\nurl = '{file_address}/file-private-path'\ntoken = 'file-client-secret'\n"
        ),
    )
    .unwrap();
    for action in ["start", "stop", "restart"] {
        for (source, address) in [
            ("--url", &flag_address),
            ("MEMI_URL", &env_address),
            ("[client] url", &file_address),
        ] {
            let mut args = vec!["--token", "flag-client-secret"];
            if source == "--url" {
                args.extend(["--url", &flag_url]);
            }
            args.extend(["server", action]);
            let mut command = home.command(&args);
            command.env("MEMI_TOKEN", "env-client-secret");
            if source != "[client] url" {
                command.env("MEMI_URL", &env_url);
            }
            let output = command.output().unwrap();
            let error = fault(&output, 1, "invalid_argument");
            let message = error["message"].as_str().unwrap();
            assert!(
                message.contains(&format!("{source} selected {address}.")),
                "{message}"
            );
            assert!(
                message.contains("Ordinary client commands go to"),
                "{message}"
            );
            assert!(message.contains("on the server machine"), "{message}");
            assert!(
                message.contains("run `memi server start` locally"),
                "{message}"
            );
            assert!(message.contains("remove `[client] url`"), "{message}");
            if source != "[client] url" {
                assert!(message.contains("unset `MEMI_URL`"), "{message}");
            }
            if source == "--url" {
                assert!(message.contains("omit `--url`"), "{message}");
            }
            for stream in [&output.stdout, &output.stderr] {
                let stream = String::from_utf8_lossy(stream);
                assert!(!stream.contains("private-path"), "{stream}");
                assert!(!stream.contains("client-secret"), "{stream}");
            }
        }
    }
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    assert_eq!(fs::read_dir(home.path()).unwrap().count(), 1);
}

#[test]
fn remote_lifecycle_refusal_redacts_unsafe_urls() {
    let home = TestHome::new();
    let settings = home.path().join("config.toml");
    for (url, address) in [
        (
            "https://private-user:private-password@[::1]:443/private-path?q=private-query#private-fragment",
            Some("https://[::1]:443"),
        ),
        ("not a URL with a private-value", None),
        ("https:///private-path?q=private-query", None),
        ("https://private-user#private-password@localhost", None),
    ] {
        fs::write(&settings, format!("[client]\nurl = '{url}'\n")).unwrap();
        for action in ["start", "stop", "restart"] {
            let output = home.run(&["server", action]);
            let error = fault(&output, 1, "invalid_config");
            let message = error["message"].as_str().unwrap();
            assert!(message.contains("[client] url"), "{message}");
            if let Some(address) = address {
                assert!(message.contains(address), "{message}");
            } else {
                assert!(message.contains("address unavailable"), "{message}");
            }
            for stream in [&output.stdout, &output.stderr] {
                let stream = String::from_utf8_lossy(stream);
                assert!(!stream.contains("private-"), "{stream}");
            }
            assert_eq!(fs::read_dir(home.path()).unwrap().count(), 1);
        }
    }
}

#[test]
fn one_previous_run_is_kept() {
    let home = TestHome::new();
    let path = home.path().join("state/server.log");
    let first = ok(&home.run(&["server", "start"]));
    ok(&home.run(&["server", "stop"]));
    let initial_log = fs::read_to_string(&path).unwrap();
    let second = ok(&home.run(&["server", "start"]));
    assert_ne!(first["status"]["pid"], second["status"]["pid"]);
    let current_log = fs::read_to_string(&path).unwrap();
    let old_log = fs::read_to_string(path.with_file_name("server.log.1")).unwrap();
    assert_eq!(initial_log, old_log);
    assert_eq!(current_log.matches("ready").count(), 1);
    assert_ne!(current_log, old_log);
    ok(&home.run(&["server", "stop"]));
}
