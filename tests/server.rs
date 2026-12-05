mod support;

use std::{
    fs,
    os::unix::{fs::PermissionsExt, process::ExitStatusExt},
};

use support::server::{TestHome, TestServer, fault};

#[test]
fn default_path_and_modes() {
    let server = TestServer::start(TestHome::xdg(), &[], &[]);
    let socket = server.home.path().join("runtime/memi/memi.sock");
    assert_eq!(
        server.ok(&["server", "status"])["socket"],
        socket.to_str().unwrap()
    );
    let mode = |path: &std::path::Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(socket.parent().unwrap()), 0o700);
    assert_eq!(mode(&socket), 0o600);
}

#[test]
fn path_too_long() {
    let home = TestHome::new();
    let socket = home.path().join("s".repeat(108));
    let path = socket.to_str().unwrap();
    let error = fault(&home.run(&["serve", "--socket", path]), 1, "invalid_config");
    let message = error["message"].as_str().unwrap();
    assert!(message.contains(path));
    assert!(message.contains(if cfg!(target_os = "macos") {
        "104"
    } else {
        "108"
    }));
    assert!(!home.path().join("memi.db").exists());
}

#[test]
fn second_server_refused() {
    let server = TestServer::new();
    let error = fault(&server.run(&["serve"]), 2, "daemon_running");
    assert!(error["message"].as_str().unwrap().contains("memi.db.lock"));
    let other_db = server.home.path().join("other.db");
    let error = fault(
        &server.run(&["serve", "--db", other_db.to_str().unwrap()]),
        2,
        "daemon_running",
    );
    assert!(error["message"].as_str().unwrap().contains("memi.lock"));
    assert!(!other_db.exists());
    assert_eq!(server.ok(&["server", "status"])["pid"], server.pid());
}

#[test]
fn stale_socket_after_a_crash() {
    let home = TestHome::new();
    let mut server = TestServer::start(home, &[], &[]);
    assert_eq!(server.kill().signal(), Some(libc::SIGKILL));
    assert!(server.home.socket().exists());
    // Restart over the same store/socket while the original test home still exists.
    let result = server.ok(&["server", "start"]);
    assert_eq!(result["status"]["state"], "running");
    assert_ne!(result["status"]["pid"], server.pid());
    server.ok(&["server", "stop"]);
}

#[test]
fn newer_store_is_refused() {
    let home = TestHome::new();
    let db = home.path().join("memi.db");
    {
        let conn = rusqlite::Connection::open(&db).unwrap();
        conn.pragma_update(None, "user_version", 900).unwrap();
    }
    let original = fs::read(&db).unwrap();
    fault(&home.run(&["serve"]), 2, "schema_too_new");
    assert_eq!(fs::read(&db).unwrap(), original);
    assert!(!home.socket().exists());
    assert!(!home.path().join("memi.db-wal").exists());
}

#[test]
fn runs_until_stopped() {
    let mut server = TestServer::new();
    let socket = server.home.socket();
    assert!(socket.exists());
    assert!(server.stop().success());
    assert!(!socket.exists());
    assert!(!socket.with_file_name("memi.pid").exists());
}

#[test]
fn logs_stay_off_stdout() {
    let server = TestServer::new();
    for _ in 0..10 {
        server.ok(&["server", "status"]);
    }
    assert!(server.stdout().is_empty());
    assert!(server.stderr().contains("ready"));
}

#[test]
fn json_logs() {
    let server = TestServer::start(TestHome::new(), &["--log-format", "json"], &[]);
    server.ok(&["server", "status"]);
    let logs = server.stderr();
    assert!(!logs.is_empty());
    for line in logs.lines() {
        let json = serde_json::from_str::<serde_json::Value>(line).unwrap();
        for key in ["timestamp", "level", "target", "fields"] {
            assert!(json.get(key).is_some());
        }
    }
}

#[test]
fn quiet_by_default_for_commands() {
    let server = TestServer::new();
    let output = server.run(&["stats"]);
    assert!(output.status.success());
    assert!(output.stderr.is_empty());
}

#[test]
fn no_server_running() {
    let home = TestHome::new();
    let error = fault(&home.run(&["remember", "x"]), 2, "daemon_unavailable");
    let message = error["message"].as_str().unwrap();
    assert!(message.contains("memi serve") && message.contains("memi server start"));
    assert!(!home.path().join("memi.db").exists());
    assert!(!home.socket().exists());
}

#[test]
fn opt_in_start() {
    let home = TestHome::new();
    let result = support::server::ok(&home.run(&["--start-server", "remember", "x"]));
    assert_eq!(result["memory"]["text"], "x");
    assert_eq!(
        support::server::ok(&home.run(&["server", "status"]))["state"],
        "running"
    );
}

#[test]
fn debug_request_lines() {
    let server = TestServer::start(TestHome::new(), &[], &[("MEMI_LOG", "debug")]);
    server.ok(&["remember", "zebra-canary-42"]);
    let log = server.stderr();
    assert!(log.lines().any(|line| line.contains("DEBUG")
        && line.contains("remember")
        && line.contains("duration_ms")));
    assert!(!log.contains("zebra-canary-42"));
}

#[test]
fn parallel_writers() {
    let server = TestServer::new();
    let barrier = std::sync::Barrier::new(8);
    std::thread::scope(|scope| {
        for stream in 0..8 {
            let home = &server.home;
            let barrier = &barrier;
            scope.spawn(move || {
                barrier.wait();
                for i in 0..50 {
                    let result = support::server::ok(&home.run(&[
                        "--deadline",
                        "5s",
                        "remember",
                        &format!("parallel {stream} {i}"),
                    ]));
                    assert_eq!(result["created"], true);
                }
            });
        }
    });
    assert_eq!(server.ok(&["stats"])["total"], 400);
}
