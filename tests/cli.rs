mod support;

use std::fs;

use support::server::{TestHome, TestServer, fault, ok};

#[path = "support/fake_embedder.rs"]
mod fake_embedder;

#[test]
fn okf_requires_one_explicit_literal_scope_and_a_folder() {
    let home = TestHome::new();
    let out = home.path().join("publication");
    let folder = out.to_str().unwrap();
    for args in [
        vec!["--out", folder],
        vec!["--scope", "demo"],
        vec!["--scope", "demo", "--out", "-"],
        vec!["--scope", "demo", "--scope", "demo", "--out", folder],
        vec!["--scope", "demo:*", "--out", folder],
        vec!["--scope", "demo", "--out", folder, "--include-forgotten"],
        vec!["--scope", "demo", "--out", folder, "--include-vectors"],
    ] {
        let output = home
            .command(&["export", "--format", "okf"])
            .env("MEMI_DEFAULT_SCOPE", "demo")
            .args(&args)
            .output()
            .unwrap();
        let error = fault(&output, 1, "invalid_argument");
        assert!(
            error["message"].as_str().unwrap().contains("OKF export"),
            "{error}"
        );
        assert!(!out.exists(), "{args:?}");
    }
}

#[test]
fn okf_interrupted_stream_leaves_destination_untouched() {
    incomplete_export(true, false);
    incomplete_export(true, true);
    incomplete_export(false, false);
}

fn incomplete_export(supports_selection: bool, early_success: bool) {
    use std::{
        io::{BufRead, BufReader, Write},
        os::unix::net::UnixListener,
        time::Duration,
    };
    let home = TestHome::new().with_socket("export.sock");
    let folder = home.path().join("publication");
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("index.md"), "keep this").unwrap();
    let listener = UnixListener::bind(home.socket()).unwrap();
    let worker = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let mut stream = BufReader::new(stream);
        let mut line = String::new();
        stream.read_line(&mut line).unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&line).unwrap()["method"],
            "hello"
        );
        writeln!(
            stream.get_mut(),
            r#"{{"jsonrpc":"2.0","id":1,"result":{{"protocol":2,"features":{{"export_selection":{supports_selection}}}}}}}"#
        )
        .unwrap();
        line.clear();
        let read = stream.read_line(&mut line).unwrap();
        if !supports_selection {
            assert_eq!(read, 0, "legacy peer must not receive the export request");
            return;
        }
        let export: serde_json::Value = serde_json::from_str(&line).unwrap();
        assert_eq!(export["method"], "export");
        assert_eq!(export["params"]["scope"], "demo");
        assert_eq!(export["params"]["privacy"], "normal");
        writeln!(stream.get_mut(), r#"{{"jsonrpc":"2.0","method":"stream","params":{{"id":2,"item":{{"type":"memory","scope":"demo","state":"live","kind":"note","id":"01940000-0000-7000-8000-000000000001","summary":"Incomplete"}}}}}}"#).unwrap();
        if early_success {
            writeln!(
                stream.get_mut(),
                r#"{{"jsonrpc":"2.0","id":2,"result":{{"memories":2}}}}"#
            )
            .unwrap();
        }
    });
    let output = home.run(&[
        "--deadline",
        "2s",
        "export",
        "--format",
        "okf",
        "--scope",
        "demo",
        "--out",
        folder.to_str().unwrap(),
    ]);
    worker.join().unwrap();
    if !supports_selection || early_success {
        let error = fault(&output, 2, "protocol_mismatch");
        if !supports_selection {
            assert!(error["message"].as_str().unwrap().contains("upgrade"));
        }
    } else {
        fault(&output, 2, "connection_lost");
    }
    assert_eq!(fs::read(folder.join("index.md")).unwrap(), b"keep this");
    assert_eq!(fs::read_dir(folder).unwrap().count(), 1);
}

#[test]
fn write_returns_before_background_work() {
    let home = TestHome::new();
    let fake = fake_embedder::FakeEmbedder::start();
    fake.configure(|b| b.latency = std::time::Duration::from_secs(5));
    home.embedding_config(&fake.url, "");
    let server = TestServer::start(home, &[], &[]);
    let result = server.ok(&["--deadline", "1s", "write", "background work"]);
    assert_eq!(result["memory"]["embedding"]["state"], "pending");
    assert_eq!(
        server.ok(&["get", result["memory"]["id"].as_str().unwrap()])["memories"][0]["text"],
        "background work"
    );
}

#[cfg(feature = "test-hooks")]
#[test]
fn default_wait_bound() {
    let home = TestHome::new();
    let fake = fake_embedder::FakeEmbedder::start();
    fake.configure(|b| b.errors = vec![(503, "down".into()); 10].into());
    home.embedding_config(&fake.url, "");
    let server = TestServer::start(home, &[], &[("MEMI_TEST_SCALE", "0.002")]);
    let record = server.ok(&["write", "default wait timeout"]);
    let start = std::time::Instant::now();
    let result = fault(
        &server.run(&["wait", "--ids", record["memory"]["id"].as_str().unwrap()]),
        4,
        "timeout",
    );
    assert_eq!(result["details"]["pending"], 1);
    assert!(start.elapsed() < std::time::Duration::from_secs(3));
}

#[test]
fn wait_times_out_after_a_committed_write() {
    let home = TestHome::new();
    let fake = fake_embedder::FakeEmbedder::start();
    fake.configure(|b| b.errors = vec![(503, "down".into()); 10].into());
    home.embedding_config(&fake.url, "");
    let server = TestServer::start(home, &[], &[]);
    let result = fault(
        &server.run(&["write", "--wait", "2s", "write before timeout"]),
        4,
        "timeout",
    );
    let id = result["recovery"]["ids"][0].as_str().unwrap();
    assert_eq!(
        server.ok(&["get", id])["memories"][0]["text"],
        "write before timeout"
    );
}

#[test]
fn waiting_does_not_undo_an_atomic_capture() {
    let home = TestHome::new();
    let fake = fake_embedder::FakeEmbedder::start();
    fake.configure(|b| b.errors = vec![(503, "down".into()); 20].into());
    home.embedding_config(&fake.url, "");
    let server = TestServer::start(home, &[], &[]);
    let file = server.home.path().join("batch.json");
    fs::write(
        &file,
        r#"{"scope":"s","writes":[{"text":"first of two"},{"text":"second of two"}]}"#,
    )
    .unwrap();
    let error = fault(
        &server.run(&["write", "--wait", "2s", "--in", file.to_str().unwrap()]),
        4,
        "timeout",
    );
    let ids = error["recovery"]["ids"].as_array().unwrap();
    assert_eq!(ids.len(), 2, "{error}");
    for id in ids {
        let read = server.ok(&["get", id.as_str().unwrap()]);
        assert!(
            read["memories"][0]["text"]
                .as_str()
                .unwrap()
                .ends_with("of two")
        );
    }
}

#[test]
fn wait_succeeds() {
    let home = TestHome::new();
    let fake = fake_embedder::FakeEmbedder::start();
    home.embedding_config(&fake.url, "");
    let server = TestServer::start(home, &[], &[]);
    let result = server.ok(&["write", "--wait", "30s", "original"]);
    assert_eq!(result["memory"]["embedding"]["state"], "embedded");
    let id = result["memory"]["id"].as_str().unwrap();
    for result in [
        server.ok(&["write", "--id", id, "updated", "--wait", "5s"]),
        server.ok(&[
            "maintenance",
            "consolidate",
            "--source",
            id,
            "--summary",
            "summary",
            "--insight",
            "insight",
            "--wait",
            "5s",
        ]),
        server.ok(&["write", "--supersede", id, "replacement", "--wait", "5s"]),
    ] {
        assert_eq!(result["memory"]["embedding"]["state"], "embedded");
    }
    let result = server.ok(&["wait", "--ids", id, "--timeout", "1s"]);
    assert_eq!(result["memories"][0]["embedding"]["state"], "embedded");
}

#[test]
fn wait_with_embeddings_disabled() {
    let server = TestServer::start(TestHome::new(), &[], &[]);
    let start = std::time::Instant::now();
    let result = server.ok(&["write", "keyword only", "--wait", "5s"]);
    assert_eq!(result["memory"]["embedding"]["state"], "disabled");
    let id = result["memory"]["id"].as_str().unwrap();
    let result = server.ok(&["wait", "--ids", id, "--timeout", "5s"]);
    assert_eq!(result["memories"][0]["embedding"]["state"], "disabled");
    assert_eq!(result["pending"], 0);
    assert!(start.elapsed() < std::time::Duration::from_secs(5));
}

#[test]
fn wait_for_all_pending_embeddings() {
    let home = TestHome::new();
    let fake = fake_embedder::FakeEmbedder::start();
    fake.configure(|b| b.latency = std::time::Duration::from_millis(100));
    home.embedding_config(&fake.url, "batch_size = 4");
    let server = TestServer::start(home, &[], &[]);
    for i in 0..20 {
        server.ok(&["write", &format!("queued document {i}")]);
    }
    let result = server.ok(&["wait", "--pending", "--timeout", "60s"]);
    assert_eq!(result["embedded"], 20);
    assert_eq!(result["failed"], 0);
    assert_eq!(result["pending"], 0);
}

#[test]
fn interrupted_wait_for_an_embedding() {
    use std::{
        process::{Command, Stdio},
        time::{Duration, Instant},
    };
    use support::server::wait_bounded;
    let home = TestHome::new();
    let fake = fake_embedder::FakeEmbedder::start();
    fake.configure(|b| b.latency = Duration::from_secs(6));
    home.embedding_config(&fake.url, "");
    let server = TestServer::start(home, &[], &[]);
    for signal in ["-INT", "-TERM"] {
        let mut child = server
            .home
            .command(&["write", "--wait", "60s", signal.trim_start_matches('-')])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let until = Instant::now() + Duration::from_secs(3);
        while server.ok(&[
            "recall",
            "--mode",
            "keyword",
            signal.trim_start_matches('-'),
        ])["results"]
            .as_array()
            .is_none_or(Vec::is_empty)
            && Instant::now() < until
        {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(
            Command::new("kill")
                .args([signal, &child.id().to_string()])
                .status()
                .unwrap()
                .success()
        );
        if wait_bounded(&mut child, Duration::from_secs(3)).is_none() {
            let _ = child.kill();
            panic!("interrupted CLI did not exit");
        }
        let output = child.wait_with_output().unwrap();
        let result = fault(&output, 4, "interrupted");
        let id = result["recovery"]["ids"][0].as_str().unwrap();
        assert_eq!(
            server.ok(&["get", id])["memories"][0]["text"],
            signal.trim_start_matches('-')
        );
    }
}

#[test]
fn healthy_store() {
    let home = TestHome::new();
    let fake = fake_embedder::FakeEmbedder::start();
    home.embedding_config(&fake.url, "");
    let server = TestServer::start(home, &[], &[]);
    let result = server.ok(&["doctor"]);
    for key in [
        "config",
        "server",
        "store",
        "sqlite",
        "fts5",
        "sqlite_vec",
        "endpoint",
        "dimension",
        "embeddings",
    ] {
        assert_eq!(result["checks"][key]["status"], "ok", "{result}");
    }
    let path = server.home.path().join("config.toml");
    let details = serde_json::json!({"path": path, "exists": true});
    assert_eq!(result["checks"]["config"]["details"], details);
    let config_path = server.ok(&["config", "path"]);
    assert_eq!(
        config_path,
        serde_json::json!({"ok": true, "path": path, "exists": true})
    );
    assert_eq!(fake.requests().len(), 1);
}

#[test]
fn no_configuration_file() {
    let server = TestServer::new();
    let path = server.home.path().join("config.toml");
    assert!(!path.exists());
    let doctor = server.ok(&["doctor"]);
    assert_eq!(
        doctor["checks"]["config"],
        serde_json::json!({
            "status": "ok",
            "details": {
                "path": path,
                "exists": false,
                "message": "no configuration file; using built-in defaults",
            },
        })
    );
    assert_eq!(doctor["checks"]["endpoint"]["status"], "warn");

    let config_path = server.ok(&["config", "path"]);
    assert_eq!(
        config_path,
        serde_json::json!({"ok": true, "path": path, "exists": false})
    );

    let settings = server.ok(&["config", "show"]);
    assert_eq!(settings["default_scope"]["source"], "default");
    assert_eq!(settings["server"]["default_scope"]["source"], "default");
}

#[test]
fn unreachable_endpoint() {
    use std::{
        net::TcpListener,
        time::{Duration, Instant},
    };
    let home = TestHome::new();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    home.embedding_config(&format!("http://{addr}/v1"), "");
    let server = TestServer::start(home, &[], &[]);
    drop(listener);
    let start = Instant::now();
    let output = server.run(&["doctor"]);
    fault(&output, 3, "doctor_failed");
    assert!(start.elapsed() < Duration::from_secs(6));
    let result = support::server::value(&output);
    assert_eq!(result["checks"]["endpoint"]["status"], "fail");
    assert_eq!(
        result["checks"]["endpoint"]["details"]["code"],
        "endpoint_unavailable"
    );
}

#[test]
fn no_server() {
    let home = TestHome::new();
    let output = home.run(&["doctor"]);
    fault(&output, 3, "doctor_failed");
    let result = support::server::value(&output);
    assert_eq!(result["checks"]["config"]["status"], "ok");
    assert_eq!(result["checks"]["server"]["status"], "fail");
    assert_eq!(
        result["checks"]["server"]["details"]["code"],
        "daemon_unavailable"
    );
    assert!(result["checks"]["store"].is_null());
}

#[test]
fn version_in_an_empty_home() {
    let home = TestHome::new();
    let version = home.run(&["--version"]);
    assert!(version.status.success());
    let output = String::from_utf8(version.stdout).unwrap();
    let git = output
        .strip_prefix("memi 0.7.0 (")
        .unwrap()
        .strip_suffix(")\n")
        .unwrap();
    assert!(
        git.len() >= 7 && git.bytes().all(|b| b.is_ascii_hexdigit()),
        "{output}"
    );
    assert_eq!(fs::read_dir(home.path()).unwrap().count(), 0);
}

#[test]
fn socket_path_override() {
    let home = TestHome::new().with_socket("override.sock");
    let socket = home.socket();
    let server = TestServer::start(home, &["--socket", socket.to_str().unwrap()], &[]);
    assert!(socket.exists());
    assert_eq!(server.ok(&["stats"])["total"], 0);
}

#[test]
fn unknown_flag() {
    let home = TestHome::new().with_socket("watch.sock");
    let listener = std::os::unix::net::UnixListener::bind(home.socket()).unwrap();
    listener.set_nonblocking(true).unwrap();
    fault(
        &home.run(&["recall", "--bogus", "x"]),
        1,
        "invalid_argument",
    );
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}

#[test]
fn help_without_a_server() {
    let home = TestHome::new();
    fs::write(home.path().join("config.toml"), "not valid TOML").unwrap();
    for command in [
        "recall", "get", "query", "context", "catalog", "stats", "events", "graph",
    ] {
        let help = home.run(&[command, "--help"]);
        assert!(help.status.success(), "{command}");
        let help = String::from_utf8(help.stdout).unwrap();
        assert!(!help.contains("--exclude-scopes"), "{command}");
        if command == "get" {
            assert!(!help.contains("--scopes"));
        }
        if command == "query" {
            assert!(!help.split_whitespace().any(|word| word == "--pin"));
        }
    }
    let help = home.run(&["recall", "--help"]);
    assert!(help.status.success());
    assert!(
        String::from_utf8(help.stdout)
            .unwrap()
            .contains("Requires a running memi server")
    );
}

#[test]
fn privacy_help_distinguishes_scope_edits_from_reads() {
    let home = TestHome::new();
    let help = |args: &[&str]| {
        let output = home.run(&[args, &["--help"]].concat());
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout).unwrap()
    };
    let describe = help(&["maintenance", "describe-scope"]);
    let words = describe.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        words.contains("Set the scope's stored privacy level"),
        "{describe}"
    );
    assert!(words.contains("normal clears the override"), "{describe}");
    assert!(!words.contains("for this read"), "{describe}");

    let write = help(&["write"]);
    assert!(
        write.contains("Only applies to reads inside a named operation"),
        "{write}"
    );
    let lua = help(&["lua", "eval"]);
    assert!(lua.contains("for reads inside the program"), "{lua}");
    for command in [
        &["maintenance", "consolidate"][..],
        &["maintenance", "forget"],
        &["sources", "sync"],
        &["embeddings", "reindex"],
        &["package", "bind"],
        &["saved", "add"],
        &["link", "add"],
        &["entity", "set"],
    ] {
        let help = help(command);
        assert!(!help.contains("--privacy"), "{help}");
    }
    for command in [&["recall"][..], &["package", "check"], &["sources", "list"]] {
        let help = help(command);
        assert!(help.contains("for this read"), "{help}");
    }
}

#[test]
fn transfer_help_and_import_selector_rejection() {
    let home = TestHome::new();
    let help = |args: &[&str]| {
        let output = home.run(args);
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout).unwrap()
    };
    for (command, export) in [("export", true), ("import", false)] {
        let help = help(&[command, "--help"]);
        for selector in ["--scope", "--privacy"] {
            assert_eq!(
                help.lines()
                    .any(|line| line.trim_start().starts_with(selector)),
                export,
                "{help}"
            );
        }
        let words = help.split_whitespace().collect::<Vec<_>>().join(" ");
        for phrase in [
            "all allowed scopes",
            "forgotten records",
            "stored vectors",
            "partial",
            "0.5.0 and older ignore privacy",
            "empty store",
            "overwrites included records",
            "committed batches",
        ] {
            assert!(words.to_lowercase().contains(phrase), "{phrase}: {help}");
        }
        if !export {
            assert!(words.contains("memi maintenance describe-scope SCOPE --privacy normal"));
            assert!(words.contains("never lowers scope privacy"));
        }
    }
    let exec = help(&["exec", "--help"]);
    assert!(exec.contains("export selectors must be explicit"), "{exec}");
    for (flag, value) in [("--scope", "orchard"), ("--privacy", "normal")] {
        for args in [[flag, value, "import"], ["import", flag, value]] {
            let output = home.run(&args);
            let error = fault(&output, 1, "invalid_argument");
            assert!(error.to_string().contains("import takes the whole file"));
        }
    }
}

#[test]
fn flag_beats_environment() {
    let home = TestHome::new();
    fs::write(home.path().join("config.toml"), "default_scope = 'a'\n").unwrap();
    let output = home
        .command(&["config", "show", "--scope", "c"])
        .env("MEMI_SCOPE", "b")
        .output()
        .unwrap();
    let result = ok(&output);
    assert_eq!(result["default_scope"]["value"], "c");
    assert_eq!(result["default_scope"]["source"], "flag");
}

#[test]
fn init_with_the_embeddinggemma_2_preset() {
    let home = TestHome::new();
    let url = "http://127.0.0.1:8091/v1";
    let args = [
        "config",
        "init",
        "--preset",
        "embeddinggemma-2",
        "--url",
        url,
    ];
    let response = ok(&home.run(&args));
    let path = home.path().join("config.toml");
    assert_eq!(response["path"], path.to_str().unwrap());
    let original = fs::read_to_string(&path).unwrap();
    assert!(original.lines().any(|line| line.starts_with('#')));
    let shown = ok(&home.run(&["config", "show"]));
    assert_eq!(shown["embedding"]["preset"]["value"], "embeddinggemma-2");
    assert_eq!(shown["embedding"]["url"]["value"], url);
    fault(&home.run(&args), 1, "invalid_config");
    assert_eq!(fs::read_to_string(path).unwrap(), original);
}

#[test]
fn invalid_configuration() {
    let home = TestHome::new();
    let path = home.path().join("config.toml");
    let invalid = "# comment\n[server\n";
    fs::write(&path, invalid).unwrap();
    let error = fault(&home.run(&["serve"]), 1, "invalid_config");
    let message = error["message"].as_str().unwrap();
    assert!(message.contains(path.to_str().unwrap()));
    assert!(message.contains("line 2"));
    let output = home.run(&["doctor"]);
    fault(&output, 3, "doctor_failed");
    let result = support::server::value(&output);
    assert_eq!(result["checks"]["config"]["status"], "fail");
    assert_eq!(
        result["checks"]["config"]["details"]["code"],
        "invalid_config"
    );
    assert_eq!(fs::read_to_string(path).unwrap(), invalid);
    assert!(!home.socket().exists());
}

#[test]
fn template_without_placeholder() {
    let home = TestHome::new();
    fs::write(
        home.path().join("config.toml"),
        "[embedding]\nquery_template = 'search:'\n",
    )
    .unwrap();
    let error = fault(&home.run(&["stats"]), 1, "invalid_config");
    assert!(
        error["message"]
            .as_str()
            .unwrap()
            .contains("query_template")
    );
}

#[test]
fn memi_home_isolates_everything() {
    let home = TestHome::new();
    let server = TestServer::start(
        home,
        &[],
        &[
            ("XDG_DATA_HOME", "/dev/null"),
            ("XDG_RUNTIME_DIR", "/dev/null"),
        ],
    );
    server.ok(&["write", "x"]);
    let status = server.ok(&["server", "status"]);
    assert_eq!(
        status["store"]["path"],
        server.home.path().join("memi.db").to_str().unwrap()
    );
    assert_eq!(
        status["socket"],
        server.home.path().join("run/memi.sock").to_str().unwrap()
    );
    assert!(server.home.path().join("memi.db").is_file());
    assert!(server.home.socket().exists());
}

#[test]
fn not_found() {
    let server = TestServer::new();
    fault(
        &server.run(&["get", "00000000-0000-7000-8000-000000000000"]),
        3,
        "not_found",
    );
}

#[test]
fn an_empty_fallback_is_not_a_definitive_miss() {
    let home = TestHome::new();
    let fake = fake_embedder::FakeEmbedder::start();
    home.embedding_config(
        &fake.url,
        "circuit_failures = 1\ncircuit_cooldown_secs = 12",
    );
    let server = TestServer::start(home, &[], &[]);
    fake.configure(|b| b.errors.push_back((400, "unavailable".into())));
    server.ok(&["--no-touch", "recall", "prime circuit"]);
    let output = server
        .home
        .run_script("set -o pipefail\n\"$MEMI_BIN\" --no-touch recall manual | jq -c .");
    let result = support::server::ok(&output);
    assert_eq!(result["results"], serde_json::json!([]));
    let outcome = &result["degraded"][0];
    assert_eq!(outcome["signal"], "semantic");
    assert_eq!(outcome["reason"], "circuit_open");
    let delay = outcome["retry_after_ms"].as_u64().unwrap();
    assert!((11_000..=12_000).contains(&delay), "{outcome}");
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(
        stderr.contains(&format!(
            "semantic: circuit_open; another query can try again in {delay} ms"
        )),
        "{stderr}"
    );
}

#[test]
fn a_query_timeout_is_not_an_open_circuit() {
    let home = TestHome::new();
    let fake = fake_embedder::FakeEmbedder::start();
    home.embedding_config(&fake.url, "\n[retrieval]\nsemantic_budget_ms = 25");
    let server = TestServer::start(home, &[], &[]);
    fake.configure(|b| b.latency = std::time::Duration::from_secs(1));
    let output = server.run(&["--text", "recall", "manual"]);
    assert!(output.status.success());
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(
        text.contains("semantic: endpoint_timeout; semantic query budget expired (25 ms)"),
        "{text}"
    );
    assert!(!text.contains("try again"), "{text}");
    let output = server.run(&["--quiet", "recall", "another manual"]);
    assert!(output.stderr.is_empty(), "{output:?}");
    let result = support::server::ok(&output);
    assert_eq!(result["degraded"][0]["reason"], "endpoint_timeout");
    assert!(result["degraded"][0].get("retry_after_ms").is_none());
}

#[test]
fn duplicate_checks_read_the_same_path_across_modes() {
    let home = TestHome::new();
    let fake = fake_embedder::FakeEmbedder::start();
    home.embedding_config(&fake.url, "");
    let server = TestServer::start(home, &[], &[]);
    let memory = server.ok(&["write", "Postgres 16"])["memory"].clone();
    server.wait_embedding(memory["id"].as_str().unwrap(), "embedded");
    for (mode, query) in [
        ("keyword", "postgres"),
        ("semantic", "postgres"),
        ("hybrid", "postgres"),
        ("hybrid", "postgres 16"),
    ] {
        if query == "postgres 16" {
            fake.configure(|b| b.errors.push_back((400, "unavailable".into())));
        }
        let result = server.ok(&["--no-touch", "recall", "--mode", mode, query]);
        assert_eq!(
            result.get("degraded").is_some(),
            query == "postgres 16",
            "{result}"
        );
        let row = &result["results"][0];
        assert_eq!(row["id"], memory["id"]);
        assert_eq!(row["summary"], memory["summary"]);
        assert!(row.get("memory").is_none());
    }
}

#[test]
fn a_retry_used_different_text() {
    let server = TestServer::new();
    let original = server.ok(&["write", "--key", "k", "A"]);
    let id = original["memory"]["id"].as_str().unwrap();
    let output = server.run(&["--text", "write", "--key", "k", "B"]);
    assert!(output.status.success());
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.starts_with(&format!("{id}\t1\treused\tA\n")), "{text}");
    assert!(
        text.contains(&format!("reused: {id} (idempotency_key)")),
        "{text}"
    );
    assert!(text.contains("content_matches:false"), "{text}");
}

#[test]
fn empty_text_still_explains_omissions() {
    let home = TestHome::new();
    let fake = fake_embedder::FakeEmbedder::start();
    home.embedding_config(&fake.url, "\n[retrieval]\nsemantic_budget_ms = 25");
    let server = TestServer::start(home, &[], &[]);
    let memory = server.ok(&["write", "long keyword marker"]);
    server.wait_embedding(memory["memory"]["id"].as_str().unwrap(), "embedded");
    fake.configure(|b| b.latency = std::time::Duration::from_secs(1));
    let args = ["context", "--query", "keyword", "--budget", "1"];
    let result = server.ok(&args);
    assert_eq!(result["text"], "");
    assert_eq!(result["truncated"], true);
    assert_eq!(result["degraded"][0]["reason"], "endpoint_timeout");
    let output = server.run(&[&["--text"][..], &args].concat());
    assert!(output.status.success());
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(
        text.starts_with("degraded: semantic: endpoint_timeout"),
        "{text}"
    );
    assert!(text.contains("\ntruncated:"), "{text}");
    assert!(text.ends_with("\nsearched: global\n"), "{text}");
}

#[test]
fn remember_parses_metadata_as_a_json_object() {
    let server = TestServer::new();
    let result = server.ok(&["write", "with metadata", "--metadata", r#"{"k":"v","n":1}"#]);
    let id = result["memory"]["id"].as_str().unwrap();
    let memory = &server.ok(&["get", id])["memories"][0];
    assert_eq!(memory["metadata"], serde_json::json!({"k": "v", "n": 1}));
}

#[test]
fn update_and_supersede_parse_metadata_as_a_json_object() {
    let server = TestServer::new();
    let id = server.ok(&["write", "original"])["memory"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    server.ok(&["write", "--id", &id, "--metadata", r#"{"k":["a","b"]}"#]);
    let memory = &server.ok(&["get", &id])["memories"][0];
    assert_eq!(memory["metadata"], serde_json::json!({"k": ["a", "b"]}));
    let replacement = server.ok(&[
        "write",
        "--supersede",
        &id,
        "replacement",
        "--metadata",
        r#"{"r":true}"#,
    ]);
    let new_id = replacement["memory"]["id"].as_str().unwrap();
    let memory = &server.ok(&["get", new_id])["memories"][0];
    assert_eq!(memory["metadata"], serde_json::json!({"r": true}));
}

#[test]
fn invalid_metadata_json_is_a_usage_error() {
    let server = TestServer::new();
    let error = fault(
        &server.run(&["write", "x", "--metadata", "{not json"]),
        1,
        "invalid_argument",
    );
    assert!(
        error["message"]
            .as_str()
            .unwrap()
            .contains("metadata must be valid JSON")
    );
    // Valid JSON that is not an object is still rejected by validation.
    fault(
        &server.run(&["write", "x", "--metadata", r#""just a string""#]),
        1,
        "invalid_argument",
    );
}

#[test]
fn export_file_is_written_by_the_cli() {
    let server = TestServer::new();
    server.ok(&["write", "exported memory", "--scope", "s"]);
    let out = server.home.run_script(
        r#"
        set -eu
        mkdir work
        cd work
        "$MEMI_BIN" export --scope s --out ./s.jsonl
        test -f s.jsonl
        test ! -e ../s.jsonl
    "#,
    );
    assert_eq!(ok(&out)["memories"], 1);
    let content = fs::read_to_string(server.home.path().join("work/s.jsonl")).unwrap();
    assert!(content.contains("exported memory"));
}

#[test]
fn export_preserves_file_on_write_failure() {
    use std::{os::unix::process::CommandExt, process::Stdio};

    let server = TestServer::new();
    server.ok(&["write", &"fixture text ".repeat(300)]);
    let path = server.home.path().join("backup.jsonl");
    fs::write(&path, "previous backup").unwrap();
    let mut command = server.home.command(&["export", "--out", "backup.jsonl"]);
    // Set the limit in the child only. Ignore SIGXFSZ so the write returns EFBIG.
    unsafe {
        command.pre_exec(|| {
            let limit = libc::rlimit {
                rlim_cur: 512,
                rlim_max: 512,
            };
            if libc::signal(libc::SIGXFSZ, libc::SIG_IGN) == libc::SIG_ERR
                || libc::setrlimit(libc::RLIMIT_FSIZE, &limit) != 0
            {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let output = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .unwrap();
    fault(&output, 3, "io_error");
    assert_eq!(fs::read(path).unwrap(), b"previous backup");
    assert!(!export_temp_exists(&server.home));
}

fn export_temp_exists(home: &TestHome) -> bool {
    fs::read_dir(home.path()).unwrap().any(|entry| {
        entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".memi-export-")
    })
}

#[test]
fn selected_export_requires_advertised_support() {
    use std::{
        io::{BufRead, BufReader, Write},
        os::unix::net::UnixListener,
        time::Duration,
    };

    let home = TestHome::new().with_socket("legacy.sock");
    let path = home.path().join("backup.jsonl");
    fs::write(&path, "previous backup").unwrap();
    let listener = UnixListener::bind(home.socket()).unwrap();
    let worker = std::thread::spawn(move || {
        for _ in 0..2 {
            let (stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut stream = BufReader::new(stream);
            let mut line = String::new();
            stream.read_line(&mut line).unwrap();
            assert!(line.contains("hello"));
            writeln!(
                stream.get_mut(),
                r#"{{"jsonrpc":"2.0","id":1,"result":{{"protocol":2}}}}"#
            )
            .unwrap();
            line.clear();
            assert_eq!(stream.read_line(&mut line).unwrap(), 0, "{line}");
        }
    });
    for args in [
        &["export", "--privacy", "normal"][..],
        &["export", "--scope", "orchard", "--out", "backup.jsonl"],
    ] {
        let result = home.run(args);
        assert!(result.stdout.is_empty());
        let error = fault(&result, 2, "protocol_mismatch");
        assert!(error["message"].as_str().unwrap().contains("upgrade"));
    }
    assert_eq!(fs::read(path).unwrap(), b"previous backup");
    worker.join().unwrap();
}

#[test]
fn export_interrupt_removes_temporary_file() {
    use std::{
        io::{BufRead, BufReader, Write},
        os::unix::net::UnixListener,
        process::Stdio,
        time::{Duration, Instant},
    };
    use support::server::wait_bounded;

    let home = TestHome::new().with_socket("export.sock");
    let path = home.path().join("backup.jsonl");
    fs::write(&path, "previous backup").unwrap();
    let listener = UnixListener::bind(home.socket()).unwrap();
    let peer = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(8)))
            .unwrap();
        let mut stream = BufReader::new(stream);
        let mut line = String::new();
        stream.read_line(&mut line).unwrap();
        writeln!(
            stream.get_mut(),
            r#"{{"jsonrpc":"2.0","id":1,"result":{{"protocol":2}}}}"#
        )
        .unwrap();
        line.clear();
        stream.read_line(&mut line).unwrap();
        assert!(line.contains("export"));
        writeln!(stream.get_mut(), r#"{{"jsonrpc":"2.0","method":"stream","params":{{"id":2,"item":{{"type":"header"}}}}}}"#).unwrap();
        line.clear();
        assert_eq!(stream.read_line(&mut line).unwrap(), 0);
    });
    let mut child = home
        .command(&["--deadline", "6s", "export", "--out", "backup.jsonl"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let until = Instant::now() + Duration::from_secs(4);
    while !export_temp_exists(&home) && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(5));
    }
    let created = export_temp_exists(&home);
    assert_eq!(unsafe { libc::kill(child.id() as i32, libc::SIGTERM) }, 0);
    if wait_bounded(&mut child, Duration::from_secs(4)).is_none() {
        let _ = child.kill();
        panic!("interrupted export did not exit");
    }
    let output = child.wait_with_output().unwrap();
    assert!(created);
    fault(&output, 4, "interrupted");
    assert_eq!(fs::read(path).unwrap(), b"previous backup");
    assert!(!export_temp_exists(&home));
    peer.join().unwrap();
}

#[test]
fn export_preserves_file_on_frame_overflow() {
    let server = TestServer::new();
    let record = server.ok(&["write", "before edit"]);
    let id = record["memory"]["id"].as_str().unwrap();
    server.ok(&["write", "after edit", "--id", id]);
    let db = rusqlite::Connection::open(server.home.path().join("memi.db")).unwrap();
    assert_eq!(
        db.execute(
            "UPDATE memory_versions SET snapshot_json=json_set(snapshot_json, '$.text', ?1)",
            ["x".repeat(8 * 1024 * 1024)]
        )
        .unwrap(),
        1
    );
    let path = server.home.path().join("backup.jsonl");
    fs::write(&path, "previous backup").unwrap();
    let result = server.run(&["export", "--out", "backup.jsonl"]);
    let error = fault(&result, 1, "invalid_argument");
    assert!(error["message"].as_str().unwrap().contains("8 MiB"));
    assert_eq!(fs::read(path).unwrap(), b"previous backup");
    assert!(!export_temp_exists(&server.home));
}

#[cfg(feature = "test-hooks")]
#[test]
fn interrupted_import_keeps_committed_batches() {
    use serde_json::json;
    use std::{
        process::Stdio,
        thread,
        time::{Duration, Instant},
    };
    use support::server::wait_bounded;

    let server = TestServer::new();
    let file = server.home.path().join("big.jsonl");
    let header = json!({"type":"header","format":"memi-export","version":4,"schema":4,"partial":true,"exported_at":"2025-01-01T00:00:00Z"});
    let mut jsonl = format!("{header}\n");
    for i in 0..5000 {
        let record = json!({"type":"memory","id":format!("01940000-0000-7000-8000-{i:012x}"),"scope":"s","text":"x","created_at":"2025-01-01T00:00:00Z"});
        jsonl.push_str(&format!("{record}\n"));
    }
    let scope = json!({"type":"scope","name":"s","privacy":"confidential","created_at":"2025-01-01T00:00:00Z"});
    jsonl.push_str(&scope.to_string());
    fs::write(file, jsonl).unwrap();
    let mut child = server
        .home
        .command(&["import", "--in", "big.jsonl"])
        .env("MEMI_TEST_FAULT", "pause_after_first_batch:import")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let until = Instant::now() + Duration::from_secs(25);
    loop {
        let stats = server.ok(&["stats", "--privacy", "confidential"]);
        if stats["total"].as_u64().unwrap() >= 999 {
            break;
        }
        if child.try_wait().unwrap().is_some() {
            panic!(
                "import exited before committing: {:?}",
                child.wait_with_output().unwrap()
            );
        }
        if Instant::now() >= until {
            let _ = child.kill();
            panic!("the first import batch did not commit: {stats}");
        }
        thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(unsafe { libc::kill(child.id() as i32, libc::SIGINT) }, 0);
    if wait_bounded(&mut child, Duration::from_secs(4)).is_none() {
        let _ = child.kill();
        panic!("interrupted import did not exit");
    }
    let output = child.wait_with_output().unwrap();
    assert_eq!(
        fault(&output, 4, "interrupted")["recovery"]["committed"],
        1000
    );
    assert_eq!(server.ok(&["stats"])["total"], 0);
    assert_eq!(
        server.ok(&["stats", "--privacy", "confidential"])["total"],
        999
    );
    let replay = server
        .home
        .run_bounded(&["import", "--in", "big.jsonl"], Duration::from_secs(25))
        .expect("import replay timed out");
    let result = ok(&replay);
    assert_eq!(result["skipped"], 999);
    assert_eq!(result["imported"], 4001);
    assert_eq!(
        server.ok(&["stats", "--privacy", "confidential"])["total"],
        5000
    );
}

#[test]
fn sync_from_another_directory() {
    let server = TestServer::new();
    let out = server.home.run_script(
        r#"
        set -eu
        mkdir -p app/notes
        printf 'relative document' > app/notes/example.md
        cd app
        "$MEMI_BIN" sources sync ./notes --source notes
    "#,
    );
    assert_eq!(ok(&out)["created"], 1);
    assert_eq!(
        server.ok(&["query"])["items"][0]["text"],
        "relative document"
    );
}

#[test]
fn cli_type_limit_warns_but_preserves_the_full_summary() {
    let server = TestServer::new();
    let file = server.home.path().join("limits.toml");
    fs::write(&file, "name = 'samples'\ndescription = 'Synthetic'\n[types.sample_note]\nkind = 'note'\ndescription = 'Sample'\nbehavior = 'record'\n[types.sample_note.limits]\nsummary = { warn_above = 100 }\n").unwrap();
    server.ok(&["package", "apply", "--in", file.to_str().unwrap()]);
    server.ok(&["package", "bind", "samples", "*"]);
    let summary = "Books to return before the library closes on Friday, including the field guide and the illustrated atlas";
    let report = server.ok(&[
        "write",
        "--type",
        "sample_note",
        "--summary",
        summary,
        "Keep the receipt",
    ]);
    assert_eq!(report["memory"]["summary"], summary);
    assert_eq!(report["warnings"][0]["length"], 104);
    assert_eq!(report["warnings"][0]["threshold"], 100);
    let text = server.run(&[
        "--text",
        "write",
        "--type",
        "sample_note",
        "--summary",
        summary,
        "A different fixture",
    ]);
    assert!(text.status.success(), "{text:?}");
    assert!(
        String::from_utf8_lossy(&text.stdout)
            .contains("summary has 104 characters; warning above 100")
    );
}

#[test]
fn vocabulary_file_is_read_by_the_cli() {
    let server = TestServer::new();
    let out = server.home.run_script(
        r#"
        set -eu
        mkdir -p work
        printf '%s' '{"name":"software","description":"Software work","entities":[{"name":"mr","pattern":"^[a-z0-9][a-z0-9._-]*![0-9]+$","description":"Merge request"}]}' > work/software.json
        cd work
        "$MEMI_BIN" package apply --in ./software.json
    "#,
    );
    assert_eq!(ok(&out)["version"], 1);
    let shown = server.ok(&["catalog", "--package", "software"]);
    assert_eq!(shown["entities"][0]["name"], "mr");
    // The server cannot read a file the CLI was not given: a missing file fails in the CLI.
    let missing = server.run(&["package", "apply", "--in", "./absent.json"]);
    assert_eq!(missing.status.code(), Some(1));
}

#[test]
fn sync_result_inline() {
    let server = TestServer::new();
    let root = server.home.path().join("notes");
    std::fs::create_dir(&root).unwrap();
    for i in 0..3 {
        std::fs::write(root.join(format!("{i}.md")), "notes").unwrap();
    }
    let out = server.run(&["sources", "sync", "./notes", "--source", "notes"]);
    assert_eq!(ok(&out)["created"], 3);
    assert!(out.stderr.is_empty());
}

#[test]
fn saved_add_content_decides_and_show_round_trips() {
    for enabled in [false, true] {
        let home = TestHome::new();
        fs::write(
            home.path().join("config.toml"),
            format!("[lua]\nenabled = {enabled}\n"),
        )
        .unwrap();
        let server = TestServer::start(home, &[], &[]);
        server.ok(&["write", "--scope", "test", "seed"]);
        let output = server.home.run_script(r#"printf '%s' '{"name":"rows","description":"Rows","query":{}}' | "$MEMI_BIN" saved add - --scope test"#);
        assert_eq!(ok(&output)["name"], "local.rows");
        let output = server.home.run_script(r#""$MEMI_BIN" saved show local.rows --scope test | "$MEMI_BIN" saved add - --scope test --expected-version 1"#);
        assert_eq!(ok(&output)["result"], "unchanged");
        let lua = b"-- comment\r\n\r\nreturn {type='operation',name='x',description='X',run=function() return true end}";
        let file = server.home.path().join("x.txt");
        fs::write(&file, lua).unwrap();
        let output = server
            .home
            .run(&["saved", "add", file.to_str().unwrap(), "--scope", "test"]);
        if enabled && cfg!(feature = "lua") {
            assert_eq!(ok(&output)["name"], "local.x");
            let shown = server
                .home
                .run(&["saved", "show", "local.x", "--scope", "test"]);
            assert!(shown.status.success(), "{:?}", shown);
            assert_eq!(shown.stdout, lua);
            let round_trip = server.home.run_script(r#""$MEMI_BIN" saved show local.x --scope test | "$MEMI_BIN" saved add - --scope test --expected-version 1"#);
            assert_eq!(ok(&round_trip)["result"], "unchanged");
            assert_eq!(
                server.ok(&[
                    "saved",
                    "remove",
                    "local.x",
                    "--scope",
                    "test",
                    "--expected-version",
                    "1"
                ])["result"],
                "removed"
            );
        } else {
            fault(&output, 2, "lua_unavailable");
        }
        let missing = server
            .home
            .run(&["saved", "show", "local.missing", "--scope", "test"]);
        fault(&missing, 3, "not_found");
        assert!(missing.stdout.is_empty());
        for old in ["view", "operation"] {
            fault(&server.home.run(&[old, "save"]), 1, "invalid_argument");
        }
        fs::write(
            &file,
            r#"{"name":"bad","description":"Bad","query":{},"lua":"return 42"}"#,
        )
        .unwrap();
        let error = fault(
            &server
                .home
                .run(&["saved", "add", file.to_str().unwrap(), "--scope", "test"]),
            1,
            "invalid_argument",
        );
        assert!(
            error.to_string().contains("self-describing Lua file"),
            "{error}"
        );
    }
}

#[test]
fn lua_disabled_server_is_usable() {
    let server = TestServer::new();
    let output = server
        .home
        .run_script("printf 'return 42' | \"$MEMI_BIN\" lua eval --in -");
    fault(&output, 2, "lua_unavailable");
    assert!(server.ok(&["query"])["items"].is_array());
}

#[cfg(feature = "lua")]
#[test]
fn lua_expression_is_not_an_installation() {
    let home = TestHome::new();
    fs::write(home.path().join("config.toml"), "[lua]\nenabled = true\n").unwrap();
    let mut server = TestServer::start(home.clone(), &[], &[]);
    let stats = server.ok(&["--scope", "demo", "stats"]);
    let catalog = server.ok(&["--scope", "demo", "catalog"]);
    let output = home.run_script(r#"printf 'return args.n * 2' | "$MEMI_BIN" lua eval --scope demo --in - --parameters '{"n":21}'"#);
    assert_eq!(ok(&output), serde_json::json!({"ok":true,"value":42}));
    assert!(server.stop().success());
    let server = TestServer::start(home, &[], &[]);
    assert_eq!(server.ok(&["--scope", "demo", "stats"]), stats);
    assert_eq!(server.ok(&["--scope", "demo", "catalog"]), catalog);
    assert_eq!(server.ok(&["events"])["events"], serde_json::json!([]));
}

#[cfg(feature = "lua")]
#[test]
fn cli_lua_answer_size_override() {
    let home = TestHome::new();
    fs::write(home.path().join("config.toml"), "[lua]\nenabled = true\n").unwrap();
    let server = TestServer::start(home, &[], &[]);
    let file = server.home.path().join("large.lua");
    fs::write(&file, "return string.rep('x', 153600)").unwrap();
    let args = ["lua", "eval", "--in", file.to_str().unwrap()];
    let error = fault(&server.run(&args), 3, "lua_limit");
    assert!(
        error["message"]
            .as_str()
            .unwrap()
            .contains("limit is 131072."),
        "{error}"
    );
    let mut args = args.to_vec();
    args.extend(["--max-answer-bytes", "153602"]);
    assert_eq!(server.ok(&args)["value"], "x".repeat(153600));
}

#[cfg(feature = "lua")]
#[test]
fn lua_source_errors_are_actionable() {
    let home = TestHome::new();
    fs::write(home.path().join("config.toml"), "[lua]\nenabled = true\n").unwrap();
    let server = TestServer::start(home, &["-v"], &[]);
    let output = server.home.run_script(
        r#"printf '%s\n' '-- secret-source-marker' 'local =' | "$MEMI_BIN" lua eval --in -"#,
    );
    let error = fault(&output, 1, "invalid_argument");
    assert_eq!(error["details"]["line"], 2, "{error}");
    assert!(!server.stderr().contains("secret-source-marker"));
    let output = server
        .home
        .run_script(r#"printf 'return 42' | "$MEMI_BIN" lua eval --in - --parameters '[]'"#);
    fault(&output, 1, "invalid_argument");
    let output = server
        .home
        .run_script(r#"printf '\002\000' | "$MEMI_BIN" lua eval --in -"#);
    fault(&output, 1, "invalid_argument");
    assert_eq!(server.ok(&["query"])["items"], serde_json::json!([]));
}

#[test]
fn machine_readable_success() {
    let server = TestServer::new();
    let output = server.run(&["--quiet", "stats"]);
    assert!(output.stderr.is_empty());
    assert_eq!(ok(&output)["ok"], true);
}

#[test]
fn web_snapshot_fields_are_not_in_cli_output() {
    let server = TestServer::new();
    let record = server.ok(&["write", "--entity", "person:sculptor", "A clay tile"]);
    let id = record["memory"]["id"].as_str().unwrap();
    let graph = server.ok(&["graph", "person:sculptor"]);
    assert_eq!(graph.as_object().unwrap().len(), 4, "{graph}");
    assert!(graph.get("memories").is_none());
    assert_eq!(graph["nodes"][0]["memories"], 1); // The existing entity count stays.
    assert_eq!(graph["nodes"][1]["id"], id);
    assert_eq!(graph["nodes"][1]["scope"], "global"); // Existing graph node field.
    assert_eq!(graph["edges"].as_array().unwrap().len(), 1);
    assert_eq!(graph["truncated"], false);

    let stats = server.ok(&["stats"]);
    assert!(stats["scopes"]["global"].is_object());
    assert!(stats.get("record_types").is_none()); // Overview members are web-only.
}

#[test]
fn hung_server() {
    use std::{
        os::unix::net::UnixListener,
        time::{Duration, Instant},
    };
    let home = TestHome::new();
    let socket = home.socket();
    fs::create_dir_all(socket.parent().unwrap()).unwrap();
    let _listener = UnixListener::bind(&socket).unwrap();
    let started = Instant::now();
    let output = home.run(&["--deadline", "2s", "stats"]);
    fs::remove_file(socket).unwrap();
    fault(&output, 4, "timeout");
    // Far below the default deadline of 30 s, with room for waits that take twice as long.
    assert!(started.elapsed() < Duration::from_secs(8));
}

#[test]
fn external_lock_on_the_store() {
    let server = TestServer::new();
    let locker = rusqlite::Connection::open(server.home.path().join("memi.db")).unwrap();
    locker.execute_batch("BEGIN EXCLUSIVE").unwrap();
    // SQLite gives up after 5 s of waits, counted as asked for. In a Nix build on macOS they take
    // about twice as long, and the answer must still come before the deadline.
    let output = server
        .home
        .run_bounded(
            &["--deadline", "20s", "write", "x"],
            std::time::Duration::from_secs(25),
        )
        .expect("write timed out");
    assert_eq!(fault(&output, 2, "store_busy")["retryable"], true);
    locker.execute_batch("ROLLBACK").unwrap();
    assert_eq!(server.ok(&["stats"])["total"], 0);
}

#[cfg(feature = "test-hooks")]
#[test]
fn connection_lost_after_sending() {
    let store_home = TestHome::new();
    let db = store_home.path().join("memi.db");
    let args = ["--db", db.to_str().unwrap()];
    let crashed = TestServer::start(
        TestHome::new(),
        &args,
        &[("MEMI_TEST_FAULT", "crash_after_commit:write")],
    );
    let command = ["write", "--key", "k1", "x"];
    let error = fault(&crashed.run(&command), 2, "connection_lost");
    assert_eq!(error["recovery"]["outcome"], "unknown");
    drop(crashed);
    let server = TestServer::start(TestHome::new(), &args, &[]);
    let retry = server.ok(&command);
    assert_eq!(retry["created"], false);
    assert_eq!(retry["result"], "reused");
    assert_eq!(retry["content_matches"], true);
    assert_eq!(server.ok(&["stats"])["total"], 1);
    // A retry with different text reuses the original and says the content differs.
    let altered = server.ok(&["write", "--key", "k1", "y"]);
    assert_eq!(altered["memory"]["id"], retry["memory"]["id"]);
    assert_eq!(altered["result"], "reused");
    assert_eq!(altered["content_matches"], false);
}

#[test]
fn outdated_reference_is_marked_beside_its_title() {
    let server = TestServer::new();
    let id = support::server::stale_okf_reference(&server, "reading");
    let manual = server.ok(&[
        "write",
        "--scope",
        "reading",
        "--type",
        "reference",
        "--summary",
        "Manual guide",
        "--fields",
        r#"{"place":"Top shelf","outdated":true}"#,
        "Another quarterly checklist",
        "--pin",
    ]);
    let manual_id = manual["memory"]["id"].as_str().unwrap();
    assert!(manual["memory"]["managed"].is_null());
    for args in [
        vec![
            "--text",
            "recall",
            "quarterly checklist",
            "--mode",
            "keyword",
            "--scope",
            "reading",
        ],
        vec!["--text", "query", "--scope", "reading"],
        vec!["--text", "context", "--scope", "reading"],
    ] {
        let output = server.run(&args);
        assert!(output.status.success(), "{output:?}");
        let text = String::from_utf8(output.stdout).unwrap();
        assert!(
            text.contains("Quarterly sales [outdated]") && text.contains(&id),
            "{text}"
        );
        assert!(
            text.contains("Manual guide [outdated]") && text.contains(manual_id),
            "{text}"
        );
    }
    let rows = server.ok(&["query", "--scope", "reading"]);
    for (id, title) in [
        (id.as_str(), "Quarterly sales"),
        (manual_id, "Manual guide"),
    ] {
        let row = rows["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == id)
            .unwrap();
        assert_eq!(row["summary"], title);
        assert_eq!(row["fields"]["outdated"], true);
        assert_eq!(row["outdated"], true);
    }
}

#[test]
fn text_rendering_of_a_recall() {
    let server = TestServer::new();
    let saved = server.ok(&["write", "Postgres 16", "--summary", "Database choice"]);
    let output = server.run(&["--text", "recall", "postgres"]);
    assert!(output.status.success());
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(serde_json::from_str::<serde_json::Value>(&text).is_err());
    assert!(text.contains(saved["memory"]["id"].as_str().unwrap()));
    assert!(text.contains("Database choice"));
}

#[test]
fn two_stdin_arguments() {
    let server = TestServer::new();
    let source = server.ok(&["write", "fixture"]);
    let id = source["memory"]["id"].as_str().unwrap();
    fault(
        &server.run(&[
            "maintenance",
            "consolidate",
            "--source",
            id,
            "--summary",
            "-",
            "--insight",
            "-",
        ]),
        1,
        "invalid_argument",
    );
    assert_eq!(server.ok(&["stats"])["total"], 1);
}

fn lines(output: &std::process::Output) -> Vec<serde_json::Value> {
    std::str::from_utf8(&output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

#[test]
fn batch_of_reads_and_writes() {
    let server = TestServer::new();
    let output = server.home.run_script(
        r#""$MEMI_BIN" exec <<'EOF'
# a comment
write "a"

recall "a"
stats
EOF"#,
    );
    assert!(output.status.success());
    let lines = lines(&output);
    assert_eq!(lines.len(), 4);
    assert_eq!(lines[0]["memory"]["text"], "a");
    // "a" is a stop word and the query is not blank, so recall finds nothing (DEV-8).
    assert_eq!(lines[1]["results"], serde_json::json!([]));
    assert_eq!(lines[2]["total"], 1);
    assert_eq!(lines[3]["type"], "done");
    assert_eq!(lines[3]["succeeded"], 3);
}

fn hidden_orchard_view() -> TestServer {
    use serde_json::json;

    let server = TestServer::new();
    let view = json!({"description":"orchard-view-canary","query":{}});
    let definition =
        json!({"name":"orchard","description":"Invented package","views":{"rows":view}});
    fs::write(
        server.home.path().join("orchard.json"),
        definition.to_string(),
    )
    .unwrap();
    server.ok(&["write", "orchard fixture", "--scope", "trees:a"]);
    server.ok(&["write", "unbound fixture", "--scope", "fields"]);
    server.ok(&["package", "apply", "--in", "orchard.json"]);
    server.ok(&["package", "bind", "orchard", "trees:*"]);
    server.ok(&[
        "maintenance",
        "describe-scope",
        "trees:a",
        "--privacy",
        "confidential",
    ]);
    server
}

#[test]
fn cli_catalog_rejects_absent_scope_pattern_without_view_metadata() {
    let server = hidden_orchard_view();
    for name in ["orchard.rows", "orchard.missing"] {
        let error = fault(
            &server.run(&["catalog", "--scope", "absent*", "--view", name]),
            1,
            "invalid_argument",
        );
        assert_eq!(
            error["message"],
            "catalog takes a literal scope, not a pattern"
        );
        assert!(!error.to_string().contains(name), "{error}");
    }
}

#[test]
fn ineligible_declarative_views_are_not_resolved_by_query_or_exec() {
    let server = hidden_orchard_view();
    let unknown = fault(
        &server.run(&["query", "--scope", "trees:a", "--view", "orchard.missing"]),
        3,
        "not_found",
    );
    assert_eq!(
        unknown["message"],
        "view `orchard.missing` not found in the selected scopes; check --scope, or --privacy if the task needs a higher level"
    );
    for scope in ["absent*", "*", "fields"] {
        let error = fault(
            &server.run(&["query", "--scope", scope, "--view", "orchard.rows"]),
            3,
            "not_found",
        );
        let missing = fault(
            &server.run(&["query", "--scope", scope, "--view", "orchard.missing"]),
            3,
            "not_found",
        );
        assert_eq!(missing, unknown);
        assert_eq!(
            error.to_string().replace("orchard.rows", "orchard.missing"),
            missing.to_string()
        );
    }
    let exact = server.ok(&["query", "--scope", "trees:a", "--view", "orchard.rows"]);
    assert_eq!(exact["view"]["name"], "orchard.rows");
    assert_eq!(exact["view"]["version"], 1);
    let list = server.ok(&["catalog", "--search", "orchard-view-canary"]);
    assert!(list["views"].as_array().is_none_or(Vec::is_empty), "{list}");
    let exact = server.ok(&["catalog", "--scope", "trees:a", "--view", "orchard.rows"]);
    assert_eq!(exact["views"][0]["description"], "orchard-view-canary");
    let output = server.home.run_script(
        r#""$MEMI_BIN" exec <<'EOF'
query --scope 'absent*' --view orchard.rows
query --scope 'absent*' --view orchard.missing
EOF"#,
    );
    assert_eq!(output.status.code(), Some(3), "{output:?}");
    let rows = lines(&output);
    assert_eq!(
        rows[0]["error"]
            .to_string()
            .replace("orchard.rows", "orchard.missing"),
        rows[1]["error"].to_string()
    );
    assert_eq!(rows[0]["error"]["code"], "not_found");
}

#[test]
fn view_eligibility_precedes_definition_loading() {
    let server = hidden_orchard_view();
    // Invalid stored JSON would fail even generic catalog loading. A request with
    // no eligible binding must fail before loading it, not just before binding args.
    let db = rusqlite::Connection::open(server.home.path().join("memi.db")).unwrap();
    assert_eq!(
        db.execute(
            "UPDATE package_views SET definition_json='{' WHERE package='orchard' AND name='rows'",
            []
        )
        .unwrap(),
        1
    );
    for scope in ["fields", "*"] {
        let result = server.ok(&["query", "--scope", scope]);
        assert_eq!(result["items"].as_array().unwrap().len(), 1);
    }
    for name in ["orchard.rows", "orchard.missing"] {
        fault(
            &server.run(&["query", "--scope", "absent*", "--view", name]),
            3,
            "not_found",
        );
        fault(&server.run(&["catalog", "--view", name]), 3, "not_found");
    }
    let list = server.ok(&["catalog", "--search", "orchard-view-canary"]);
    assert!(list["views"].as_array().is_none_or(Vec::is_empty), "{list}");
}

#[test]
fn forbidden_line_is_rejected_up_front() {
    let server = TestServer::new();
    let output = server.home.run_script(
        r#""$MEMI_BIN" exec <<'EOF'
write "valid first line"
write -
EOF"#,
    );
    fault(&output, 1, "invalid_argument");
    assert_eq!(server.ok(&["stats"])["total"], 0);
}

#[test]
fn failure_inside_a_batch() {
    let server = TestServer::new();
    let file = server.home.path().join("batch.txt");
    fs::write(
        &file,
        "write 'first'\nget 00000000-0000-7000-8000-000000000000\nwrite 'last'\n",
    )
    .unwrap();
    let output = server.run(&["exec", "--in", "batch.txt"]);
    assert_eq!(output.status.code(), Some(3));
    let values = lines(&output);
    assert_eq!(values.len(), 4);
    assert_eq!(values[1]["error"]["code"], "not_found");
    assert_eq!(values[2]["memory"]["text"], "last");
    assert_eq!(values[3]["failed"], 1);
    let output = server.run(&["exec", "--in", "batch.txt", "--stop-on-error"]);
    assert_eq!(output.status.code(), Some(3));
    let values = lines(&output);
    assert_eq!(values.len(), 3);
    assert_eq!(values[2]["type"], "done");
    assert_eq!(values[2]["succeeded"], 1);
}

#[test]
fn text_rendering_of_a_list() {
    let server = TestServer::new();
    let saved = server.ok(&[
        "write",
        "Tides at noon",
        "--scope",
        "a",
        "--kind",
        "fact",
        "--summary",
        "Tide fact",
    ]);
    let output = server.run(&["--text", "query", "--scope", "a"]);
    assert!(output.status.success());
    let id = saved["memory"]["id"].as_str().unwrap();
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        format!("{id}\ta\tfact\tTide fact\n  version: 1\nsearched: a\n")
    );
}

/// The text block of an MCP `tools/call`, through the `memi mcp` stdio bridge.
fn mcp_text(server: &TestServer, tool: &str, arguments: serde_json::Value) -> String {
    use std::io::{BufRead, BufReader, Write};
    use std::process::Stdio;
    let mut child = server
        .home
        .command(&["mcp"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    // Read the bridge on a thread so every wait below is bounded by one deadline.
    let stdout = BufReader::new(child.stdout.take().unwrap());
    let (lines, received) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in stdout.lines() {
            let Ok(line) = line else { break };
            if lines.send(line).is_err() {
                break;
            }
        }
    });
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    let mut reply = |id: u64| loop {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        let line = match received.recv_timeout(left) {
            Ok(line) => line,
            Err(error) => {
                child.kill().ok();
                child.wait().ok();
                panic!("no reply {id} from the bridge: {error}");
            }
        };
        let message: serde_json::Value = serde_json::from_str(&line).unwrap();
        if message["id"] == id {
            return message;
        }
    };
    let initialize = serde_json::json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
        "protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test","version":"0"}}});
    writeln!(stdin, "{initialize}").unwrap();
    reply(1);
    writeln!(
        stdin,
        "{}",
        serde_json::json!({"jsonrpc":"2.0","method":"notifications/initialized"})
    )
    .unwrap();
    let call = serde_json::json!({"jsonrpc":"2.0","id":2,"method":"tools/call",
        "params":{"name":tool,"arguments":arguments}});
    writeln!(stdin, "{call}").unwrap();
    let message = reply(2);
    drop(stdin);
    child.kill().ok();
    child.wait().ok();
    message["result"]["content"][0]["text"]
        .as_str()
        .unwrap_or_else(|| panic!("no text block: {message}"))
        .to_owned()
}

#[test]
fn text_rendering_of_a_get() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    let saved = server.ok(&["write", "first line\nsecond line", "--summary", "Two lines"]);
    let id = saved["memory"]["id"].as_str().unwrap();
    let output = server.run(&["--text", "get", "--no-touch", id]);
    assert!(output.status.success());
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("text:\nfirst line\nsecond line"), "{text}");
    let block = mcp_text(
        &server,
        "memory_get",
        serde_json::json!({"ids":[id],"no_touch":true}),
    );
    assert_eq!(text, format!("{block}\n"));
}

#[test]
fn help_groups_the_primary_commands() {
    let home = TestHome::new();
    let help = home.run(&["--help"]);
    assert!(help.status.success());
    let text = String::from_utf8(help.stdout).unwrap();
    let (primary, others) = text
        .split_once("Other commands:")
        .expect("an Other commands section");
    assert!(primary.contains("Primary commands:"));
    for name in [
        "context", "recall", "get", "write", "query", "catalog", "history",
    ] {
        assert!(
            primary
                .lines()
                .any(|line| line.trim_start().starts_with(name)),
            "{name} is primary"
        );
    }
    for name in ["stats", "embeddings", "maintenance", "package", "saved"] {
        assert!(
            others
                .lines()
                .any(|line| line.trim_start().starts_with(name)),
            "{name} is not primary"
        );
        assert!(!primary.contains(&format!("\n  {name} ")), "{name}");
    }
}

#[test]
fn unknown_mcp_tool_in_a_profile_is_refused() {
    let home = TestHome::new();
    fs::write(
        home.path().join("config.toml"),
        "[mcp.profiles.old]\ntoolset = ['memory_context', 'memory_remember']\n",
    )
    .unwrap();
    let error = fault(&home.run(&["serve", "--mcp"]), 1, "invalid_config");
    let message = error["message"].as_str().unwrap();
    assert!(
        message.contains("unknown tool `memory_remember`"),
        "{message}"
    );
}

#[test]
fn catalog_and_package_check_read_without_changing_anything() {
    let server = TestServer::new();
    let file = format!(
        "{}/docs/packages/commitments.toml",
        env!("CARGO_MANIFEST_DIR")
    );
    server.ok(&["package", "apply", "--in", &file]);
    let id = server.ok(&["write", "--scope", "project:a", "A note"])["memory"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let usage = || server.ok(&["get", "--no-touch", &id])["memories"][0]["usage"].clone();
    let before = usage();
    // `package check` previews a binding: the result is under `check`, nothing is bound.
    let checked = server.ok(&[
        "package",
        "check",
        "--name",
        "commitments",
        "--scope",
        "project:*",
    ]);
    assert_eq!(checked["check"]["total"], 0, "{checked}");
    let listed = server.ok(&["catalog"]);
    assert_eq!(listed["packages"][0]["bindings"], serde_json::json!([]));
    // `catalog --scopes` lists scopes with live memories; `--prefix` narrows them.
    let scopes = server.ok(&["catalog", "--scopes"]);
    assert_eq!(scopes["scopes"][0]["scope"], "project:a");
    let none = server.ok(&["catalog", "--scopes", "--prefix", "other"]);
    assert!(none["scopes"].as_array().unwrap().is_empty());
    assert_eq!(usage(), before, "discovery records no usage");
}

fn commitment(server: &TestServer) -> String {
    let file = format!(
        "{}/docs/packages/commitments.toml",
        env!("CARGO_MANIFEST_DIR")
    );
    server.ok(&["package", "apply", "--in", &file]);
    server.ok(&["package", "bind", "commitments", "*"]);
    let written = server.ok(&[
        "write",
        "--type",
        "commitment",
        "--recorded-by",
        "agent:a",
        "--fields",
        r#"{"responsible":"person:me","beneficiary":"person:alex","due":"2027-01-08"}"#,
        "Review the proposal",
    ]);
    let id = written["memory"]["id"].as_str().unwrap().to_owned();
    server.ok(&[
        "write",
        "--id",
        &id,
        "--expected-version",
        "1",
        "--fields",
        r#"{"status":"waiting"}"#,
    ]);
    id
}

#[test]
fn flags_and_json_agree() {
    let (flags, json) = (TestServer::new(), TestServer::new());
    let (a, b) = (commitment(&flags), commitment(&json));
    let by_flags = flags.ok(&[
        "write",
        "--id",
        &a,
        "--expected-version",
        "2",
        "--fields",
        r#"{"status":"done"}"#,
    ]);
    let file = json.home.path().join("patch.json");
    fs::write(
        &file,
        serde_json::json!({"id": b, "expected_version": 2, "fields": {"status": "done"}})
            .to_string(),
    )
    .unwrap();
    let by_json = json.ok(&["write", "--in", file.to_str().unwrap()]);
    for result in [&by_flags, &by_json] {
        assert_eq!(result["memory"]["version"], 3, "{result}");
        assert_eq!(result["result"], "updated");
        assert_eq!(result["memory"]["fields"]["status"], "done");
        assert_eq!(result["memory"]["fields"]["due"], "2027-01-08");
        assert_eq!(result["memory"]["fields"]["beneficiary"], "person:alex");
    }
    assert_eq!(by_flags["memory"]["fields"], by_json["memory"]["fields"]);
    assert_eq!(
        by_flags["memory"]["recorded_by"],
        by_json["memory"]["recorded_by"]
    );
    assert_eq!(by_flags["memory"]["recorded_by"], "agent:a");
}

#[cfg(feature = "lua")]
#[test]
fn equivalent_package_lua_sources_keep_one_revision() {
    let home = TestHome::new();
    fs::write(home.path().join("config.toml"), "[lua]\nenabled = true\n").unwrap();
    let server = TestServer::start(home, &[], &[]);
    let directory = server.home.path().join("answers");
    fs::create_dir(&directory).unwrap();
    let source = directory.join("answer.lua");
    let definition = directory.join("package.json");
    let apply = || server.ok(&["package", "apply", "--in", definition.to_str().unwrap()]);
    let package =
        serde_json::json!({"name":"answers","description":"Answers","lua_files":["answer.lua"]});
    let script =
        "return {type='view',name='answer',description='Answer',run=function() return 42 end}\n";
    fs::write(&source, script).unwrap();
    fs::write(&definition, package.to_string()).unwrap();
    assert_eq!(apply()["version"], 1);
    let yaml = directory.join("vocab.yaml");
    fs::write(
        &yaml,
        "name: answers\ndescription: Answers\nlua_files: [answer.lua]\n",
    )
    .unwrap();
    let unchanged = server.ok(&["package", "apply", "--in", yaml.to_str().unwrap()]);
    assert_eq!(unchanged["version"], 1);
    assert_eq!(unchanged["changed"], false);
    fs::write(&source, script.replace("42", "43")).unwrap();
    assert_eq!(apply()["version"], 2);

    fs::write(directory.join("broken.lua"), "-- bad syntax\nlocal =\n").unwrap();
    let mut invalid = package;
    invalid["lua_files"] = serde_json::json!(["answer.lua", "./broken.lua"]);
    fs::write(&definition, invalid.to_string()).unwrap();
    let output = server.run(&["package", "apply", "--in", definition.to_str().unwrap()]);
    let error = fault(&output, 1, "invalid_argument");
    assert!(
        error["message"].as_str().unwrap().contains("./broken.lua"),
        "{error}"
    );
    assert_eq!(error["details"]["line"], 2, "{error}");
}

#[cfg(feature = "lua")]
#[test]
fn named_write_flags_and_json_agree() {
    use serde_json::json;
    let home = TestHome::new();
    fs::write(home.path().join("config.toml"), "[lua]\nenabled = true\n").unwrap();
    let server = TestServer::start(home, &[], &[]);
    let seeded = server.ok(&["write", "--scope", "work", "before"]);
    let id = &seeded["memory"]["id"];
    let definition = server.home.path().join("operation.lua");
    fs::write(&definition, "return {type='operation',name='correct',description='Correct a note',parameters={id={type='string'},text={type='string'}},run=function(args) memi.write({id=args.id,text=args.text,expected_version=1}); return args.text end}").unwrap();
    server.ok(&[
        "saved",
        "add",
        definition.to_str().unwrap(),
        "--scope",
        "work",
    ]);
    let params = json!({"id":id,"text":"after"});
    let file = server.home.path().join("write.json");
    fs::write(
        &file,
        json!({"scope":"work","operation":"local.correct","parameters":params,"dry_run":true})
            .to_string(),
    )
    .unwrap();
    let file = file.to_str().unwrap();
    let arguments = params.to_string();
    let flags = [
        "write",
        "--scope",
        "work",
        "--operation",
        "local.correct",
        "--parameters",
        &arguments,
    ];
    let preview = server.ok(&[flags.as_slice(), &["--dry-run"]].concat());
    assert_eq!(preview, server.ok(&["write", "--in", file]));
    assert_eq!(preview["value"], "after");
    assert_eq!(preview["committed"], false);
    for args in [
        vec!["write", "--in", file, "--dry-run"],
        vec!["write", "--in", file, "--operation", "local.correct"],
        [flags.as_slice(), &["--kind", "note"]].concat(),
        [flags.as_slice(), &["--scope", "other"]].concat(),
    ] {
        let error = support::server::value(&server.run(&args));
        assert_eq!(
            error["error"]["code"], "invalid_argument",
            "{args:?}: {error}"
        );
    }
    let commit = server.run(&[flags.as_slice(), &["--text"]].concat());
    assert!(commit.status.success(), "{commit:?}");
    let commit: serde_json::Value = serde_json::from_slice(&commit.stdout).unwrap();
    assert_eq!(commit["committed"], true);
    assert_eq!(commit["changes"], preview["changes"]);
    assert_eq!(
        server.ok(&["get", id.as_str().unwrap()])["memories"][0]["text"],
        "after"
    );
}

#[test]
fn ambiguous_writes_fail_before_committing() {
    let server = TestServer::new();
    let id = commitment(&server);
    let total = || server.ok(&["stats"])["total"].clone();
    let before = total();
    // One file per request: each case reads its own JSON.
    let written = std::cell::Cell::new(0);
    let json = |value: serde_json::Value| {
        written.set(written.get() + 1);
        let file = server
            .home
            .path()
            .join(format!("request-{}.json", written.get()));
        fs::write(&file, value.to_string()).unwrap();
        file.to_str().unwrap().to_owned()
    };
    let batch = json(serde_json::json!({"writes":[{"text":"x"}], "id": id}));
    let text_and_batch = json(serde_json::json!({"writes":[{"text":"x"}], "text": "y"}));
    let both = json(serde_json::json!({"id": id, "supersede": id, "text": "z"}));
    let nested = json(serde_json::json!({"writes":[{"text":"x","writes":[{"text":"y"}]}]}));
    let key_on_patch = json(serde_json::json!({"id": id, "idempotency_key": "k", "text": "z"}));
    let moved = json(serde_json::json!({"id": id, "scope": "elsewhere", "text": "z"}));
    let create = json(serde_json::json!({"text": "a creation"}));
    let patch = json(serde_json::json!({"id": id, "fields": {"status": "done"}}));
    let duplicate = server.home.path().join("duplicate.json");
    fs::write(
        &duplicate,
        r#"{"scope":"a","scope":"b","text":"ambiguous"}"#,
    )
    .unwrap();
    let cases: Vec<Vec<&str>> = vec![
        vec!["write", "--in", duplicate.to_str().unwrap()],
        vec!["write", "--id", &id, "--supersede", &id, "text"],
        vec!["write", "--expected-version", "2", "text"],
        vec!["write", "--change-reason", "correction", "text"],
        vec!["write", "--in", &batch],
        vec!["write", "--in", &text_and_batch],
        vec!["write", "--in", &both],
        vec!["write", "--in", &nested],
        vec!["write", "--in", &key_on_patch],
        vec!["write", "--id", &id, "--key", "k", "z"],
        vec!["write", "--in", &moved],
        // Input file mode mixed with inline mutation options.
        vec!["write", "--in", &create, "--kind", "fact"],
        vec!["write", "--in", &create, "inline text"],
        // A patch keeps the memory's scope: an explicit --scope is refused, not ignored (DEV-8).
        vec![
            "write",
            "--scope",
            "elsewhere",
            "--id",
            &id,
            "--fields",
            r#"{"status":"done"}"#,
        ],
        vec!["write", "--scope", "elsewhere", "--in", &patch],
    ];
    for command in cases {
        let output = server.run(&command);
        assert_eq!(output.status.code(), Some(1), "{command:?}: {output:?}");
        assert_eq!(total(), before, "{command:?}");
    }
    let read = server.ok(&["get", &id]);
    assert_eq!(read["memories"][0]["version"], 2);
    assert_eq!(read["memories"][0]["text"], "Review the proposal");
    // A scope inherited from `memi exec` applies to the batch's creations, not to its patches.
    let output = server.home.run_script(&format!(
        "\"$MEMI_BIN\" exec --scope project:b <<'EOF'\nwrite \"a batch creation\"\nwrite --id {id} --fields '{{\"status\":\"done\"}}'\nEOF"
    ));
    assert!(output.status.success(), "{output:?}");
    let lines = lines(&output);
    assert_eq!(lines[0]["memory"]["scope"], "project:b", "{lines:?}");
    assert_eq!(lines[1]["memory"]["fields"]["status"], "done", "{lines:?}");
    assert_ne!(lines[1]["memory"]["scope"], "project:b", "{lines:?}");
}
