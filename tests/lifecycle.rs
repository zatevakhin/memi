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
    let error = fault(
        &home.run(&["server", "start", "--timeout", "3s"]),
        1,
        "invalid_config",
    );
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
    let started = ok(&home.run(&["server", "start", "--mcp"]));
    assert_eq!(started["outcome"], "started");
    assert_eq!(started["status"]["mcp"]["enabled"], true);
    let running = ok(&home.run(&["server", "status"]));
    assert_eq!(running["pid"], started["status"]["pid"]);
    ok(&home.run(&["server", "stop"]));
}

#[test]
fn restart_adds_mcp() {
    let server = TestServer::new();
    let record = server.ok(&["write", "still here after restart"]);
    let restarted = server.ok(&["server", "restart", "--mcp"]);
    assert_ne!(restarted["status"]["pid"], server.pid());
    assert_eq!(restarted["status"]["mcp"]["enabled"], true);
    let result = server.ok(&[
        "--no-touch",
        "get",
        record["memory"]["id"].as_str().unwrap(),
    ]);
    assert_eq!(result["memories"][0]["text"], "still here after restart");
    server.ok(&["server", "stop"]);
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
    let server = TestServer::start(TestHome::new(), &["--mcp", "--mcp-port", &port], &[]);
    let before = server.ok(&["server", "status"]);
    let restarted = server.ok(&["server", "restart"]);
    assert_ne!(before["pid"], restarted["status"]["pid"]);
    assert_eq!(before["mcp"]["tcp"], restarted["status"]["mcp"]["tcp"]);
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
    let server = TestServer::start(
        TestHome::new(),
        &["--mcp", "--mcp-port", "0", "--mcp-token", "flag-secret"],
        &[],
    );
    let before = server.ok(&["server", "status"]);
    assert_eq!(before["mcp"]["token"], true);
    assert!(!before.to_string().contains("flag-secret"));
    fault(&server.run(&["server", "restart"]), 1, "invalid_argument");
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

/// HTTP status of an unauthenticated-or-bearer POST to `/mcp` on the server's TCP listener.
fn mcp_status(status: &Value, token: &str) -> u16 {
    use std::io::{Read, Write};
    let address = status["mcp"]["tcp"].as_str().expect("tcp address");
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
        .command(&[
            "server",
            "start",
            "--mcp",
            "--mcp-port",
            "0",
            "--mcp-token",
            "flag-secret",
        ])
        // An unrelated environment token must neither win nor make the flag token reusable.
        .env("MEMI_MCP_TOKEN", "env-secret")
        .output()
        .unwrap());
    let pid = started["status"]["pid"].clone();
    let args = command_line(&pid);
    assert!(args.contains("serve") && args.contains("--mcp"), "{args}");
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
    ok(&home.run(&["server", "stop"]));
}

fn control_url(status: &Value) -> String {
    format!("tcp://{}", status["control"]["address"].as_str().unwrap())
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
fn tcp_control_without_token_takes_precedence_over_a_live_socket() {
    let local = TestServer::new();
    assert!(local.ok(&["server", "status"])["control"]["address"].is_null());
    let remote = TestServer::start(
        TestHome::new(),
        &["--control-host", "0.0.0.0", "--control-port", "0"],
        &[],
    );
    let status = remote.ok(&["server", "status"]);
    let url = control_url(&status).replace("0.0.0.0", "127.0.0.1");
    remote_round_trip(&local.home, &url, None);
    assert_eq!(
        local.ok(&["--url", &url, "server", "status"])["pid"],
        remote.pid()
    );
    assert_eq!(remote.stderr().matches("without a token").count(), 1);
}

#[test]
fn tcp_control_token_is_required_and_redacted() {
    let server = TestServer::start(
        TestHome::new(),
        &["--control-port", "0", "--control-token", "server-secret"],
        &[],
    );
    let status = server.ok(&["server", "status"]); // Unix requires no token.
    let url = control_url(&status);
    let client = TestHome::new().with_socket("missing.sock");
    remote_round_trip(&client, &url, Some("server-secret"));
    for args in [
        vec!["--url", &url],
        vec!["--url", &url, "--token", "wrong-secret"],
    ] {
        let output = client.run(&[args, vec!["server", "status"]].concat());
        let fault = fault(&output, 3, "unauthorized");
        assert_eq!(fault["message"], "missing or invalid control token");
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
        config["server"]["control_token"],
        serde_json::json!({"value":true,"source":"flag"})
    );
    assert!(!config.to_string().contains("server-secret"));
}

#[test]
fn tcp_control_detached_start_and_restart_keep_token_off_argv() {
    let home = TestHome::new();
    fs::write(
        home.path().join("config.toml"),
        "[server]\ncontrol_token = 'file-secret'\ncontrol_port = 0\n",
    )
    .unwrap();
    let started = ok(&home
        .command(&[
            "server",
            "start",
            "--control-port",
            "0",
            "--control-token",
            "flag-secret",
        ])
        .env("MEMI_CONTROL_TOKEN", "env-secret")
        .env("MEMI_CONTROL_HOST", "127.0.0.1")
        .env("MEMI_CONTROL_PORT", "invalid")
        .output()
        .unwrap());
    let status = &started["status"];
    assert_eq!(
        status["config"]["control_host"],
        serde_json::json!({"value":"127.0.0.1","source":"env"})
    );
    assert_eq!(
        status["config"]["control_port"],
        serde_json::json!({"value":0,"source":"flag"})
    );
    assert_eq!(
        status["config"]["control_token"],
        serde_json::json!({"value":true,"source":"flag"})
    );
    assert!(!command_line(&status["pid"]).contains("secret"));
    fault(&home.run(&["server", "restart"]), 1, "invalid_argument");
    assert_eq!(ok(&home.run(&["server", "status"]))["pid"], status["pid"]);
    let next = ok(&home.run(&["server", "restart", "--control-token", "flag-secret"]));
    let status = &next["status"];
    assert!(!command_line(&status["pid"]).contains("secret"));
    let url = control_url(status);
    let client = TestHome::new();
    fs::write(
        client.path().join("config.toml"),
        "[client]\nurl = 'tcp://invalid:12'\ntoken = 'file-secret'\n",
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
    assert_eq!(got["server"]["control_token"]["source"], "flag");
}

#[test]
fn unavailable_tcp_control_does_not_start_a_local_server() {
    let port = tokio::net::TcpSocket::new_v4().unwrap();
    port.bind("127.0.0.1:0".parse().unwrap()).unwrap();
    let url = format!("tcp://{}", port.local_addr().unwrap());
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
