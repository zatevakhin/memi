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
    let reply = server.ok(&["remember", "postgres"]);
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
    let reply = server.ok(&["remember", "postgres"]);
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
