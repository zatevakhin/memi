mod support;

use std::{
    fs,
    os::unix::{fs::PermissionsExt, process::ExitStatusExt},
};

use support::server::{TestHome, TestServer, fault};

#[path = "support/fake_embedder.rs"]
mod fake_embedder;

#[test]
fn embedding_does_not_block_requests() {
    use std::time::{Duration, Instant};
    let home = TestHome::new();
    let fake = fake_embedder::FakeEmbedder::start();
    fake.configure(|b| b.latency = Duration::from_secs(5));
    let mut server = TestServer::start(home.clone(), &[], &[]);
    server.ok(&["write", "fixture"]);
    assert!(server.stop().success());
    {
        let conn = rusqlite::Connection::open(home.path().join("memi.db")).unwrap();
        conn.execute_batch("WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<9999)
            INSERT INTO memories(public_id,scope_id,kind,summary,text,text_hash,source,created_at,updated_at)
            SELECT printf('fixture-%d',i),1,'note','fixture','fixture','fixture','test',m.created_at,m.updated_at
            FROM n CROSS JOIN memories m WHERE m.id=1").unwrap();
    }
    home.embedding_config(&fake.url, "");
    let server = TestServer::start(home, &[], &[]);
    assert_eq!(server.ok(&["stats"])["embedding"]["pending"], 10_000);
    for args in [
        &["write", "x"][..],
        &["recall", "--mode", "keyword", "x"][..],
    ] {
        let start = Instant::now();
        server.ok(args);
        assert!(start.elapsed() < Duration::from_secs(1), "{args:?}");
    }
}

#[test]
fn client_leaves_during_a_wait() {
    use std::time::{Duration, Instant};
    use support::server::wait_bounded;
    let home = TestHome::new();
    let fake = fake_embedder::FakeEmbedder::start();
    fake.configure(|b| b.latency = Duration::from_millis(750));
    home.embedding_config(&fake.url, "");
    let server = TestServer::start(home, &[], &[]);
    let mut child = server
        .home
        .command(&["write", "--wait", "60s", "client left during embedding"])
        .spawn()
        .unwrap();
    let until = Instant::now() + Duration::from_secs(3);
    while fake.requests().is_empty() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10));
    }
    child.kill().unwrap();
    let status = wait_bounded(&mut child, Duration::from_secs(2)).expect("CLI did not exit");
    assert_eq!(status.signal(), Some(9));
    assert!(!fake.requests().is_empty());
    let result = server.ok(&["wait", "--pending", "--timeout", "5s"]);
    assert_eq!(result["embedded"], 1);
    assert_eq!(result["failed"], 0);
}

#[test]
fn crash_during_embedding() {
    use std::time::{Duration, Instant};
    let home = TestHome::new();
    let fake = fake_embedder::FakeEmbedder::start();
    let mut prior = TestServer::start(home.clone(), &[], &[]);
    let ids: Vec<_> = (0..50)
        .map(|i| {
            prior.ok(&["write", &format!("fixture {i}")])["memory"]["id"]
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect();
    assert!(prior.stop().success());
    home.embedding_config(&fake.url, "");
    fake.configure(|b| b.latency = Duration::from_millis(750));
    let mut server = TestServer::start(home.clone(), &[], &[]);
    let until = Instant::now() + Duration::from_secs(5);
    // Let one document batch commit, then kill the server with another batch in flight.
    while fake.requests().len() < 3 {
        assert!(Instant::now() < until, "no second document batch");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(server.kill().signal(), Some(libc::SIGKILL));
    fake.configure(|b| b.latency = Duration::ZERO);
    let mut resumed = TestServer::start(home.clone(), &[], &[]);
    for id in ids {
        resumed.wait_embedding(&id, "embedded");
    }
    assert!(resumed.stop().success());
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let store = memi::store::Store::open(&home.path().join("memi.db")).unwrap();
        let (vectors, memories): (i64, i64) = store
            .read(|conn| {
                Ok(conn.query_row(
                    "SELECT count(*), count(DISTINCT memory_id) FROM memory_vectors",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )?)
            })
            .await
            .unwrap();
        assert_eq!((vectors, memories), (50, 50));
        store.close().await.unwrap();
    });
}

#[test]
fn default_path_and_modes() {
    let server = TestServer::start(TestHome::xdg(), &[], &[]);
    let socket = server.home.path().join("runtime/memi/memi.sock");
    let status = server.ok(&["server", "status"]);
    assert_eq!(status["lua"]["compiled"], cfg!(feature = "lua"));
    assert_eq!(status["lua"]["enabled"], false);
    assert_eq!(status["socket"], socket.to_str().unwrap());
    let mode = |path: &std::path::Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(socket.parent().unwrap()), 0o700);
    assert_eq!(mode(&socket), 0o600);
}

#[test]
fn lua_runtime_switch() {
    let home = TestHome::new();
    fs::write(home.path().join("config.toml"), "[lua]\nenabled = true\n").unwrap();
    let server = TestServer::start(home, &[], &[]);
    let status = server.ok(&["server", "status"]);
    assert_eq!(status["lua"]["compiled"], cfg!(feature = "lua"));
    assert_eq!(status["lua"]["enabled"], cfg!(feature = "lua"));
    assert!(server.ok(&["query"])["items"].is_array());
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

#[cfg(not(feature = "llama"))]
#[test]
fn distinguish_absent_support_from_unavailable_hardware() {
    let home = TestHome::new();
    fs::write(
        home.path().join("config.toml"),
        "[embedding]\nprovider = 'local'\n",
    )
    .unwrap();
    let error = fault(&home.run(&["serve"]), 1, "invalid_config");
    assert!(
        error["message"]
            .as_str()
            .unwrap()
            .contains("Cargo feature `llama`")
    );
    assert!(!home.path().join("memi.db").exists());
    assert!(!home.socket().exists());
}

#[test]
fn invalid_local_configuration_never_sends_data() {
    let fake = fake_embedder::FakeEmbedder::start();
    for (setting, value) in [
        ("url", format!("'{}'", fake.url)),
        ("api_key_env", "'TEST_HTTP_SECRET'".into()),
        ("cpu_threads", "0".into()),
        ("max_tokens", "0".into()),
        ("idle_timeout", "'-1s'".into()),
        ("file", "'../escape.gguf'\nmodel = 'fixtures/model'".into()),
    ] {
        let home = TestHome::new();
        fs::write(
            home.path().join("config.toml"),
            format!("[embedding]\nprovider = 'local'\n{setting} = {value}\n"),
        )
        .unwrap();
        let error = fault(&home.run(&["serve"]), 1, "invalid_config");
        assert!(
            error["message"]
                .as_str()
                .unwrap()
                .contains(&format!("embedding.{setting}"))
        );
        assert!(!home.path().join("memi.db").exists());
    }
    let model_only = TestHome::new();
    fs::write(
        model_only.path().join("config.toml"),
        "[embedding]\nprovider = 'local'\nmodel = 'fixtures/model'\n",
    )
    .unwrap();
    let error = fault(&model_only.run(&["serve"]), 1, "invalid_config");
    assert!(
        error["message"]
            .as_str()
            .unwrap()
            .contains("embedding.file")
    );
    assert!(!model_only.socket().exists());

    for device in ["invalid", "gpu"] {
        let home = TestHome::new();
        fs::write(
            home.path().join("config.toml"),
            format!("[embedding]\nprovider = 'local'\ndevice = '{device}'\n"),
        )
        .unwrap();
        // Validate without starting a service even if a bad preference is accepted.
        let error = fault(&home.run(&["config", "show"]), 1, "invalid_config");
        assert_eq!(error["message"], "embedding.device must be auto or cpu");
        let startup_error = fault(&home.run(&["serve"]), 1, "invalid_config");
        assert_eq!(startup_error["message"], error["message"]);
        assert!(!home.path().join("memi.db").exists());
    }
    let home = TestHome::new();
    fs::write(
        home.path().join("config.toml"),
        "[embedding]\nprovider = 'local'\n",
    )
    .unwrap();
    let output = home
        .command(&["serve"])
        .env("MEMI_EMBEDDING_API_KEY_ENV", "TEST_HTTP_SECRET")
        .env("TEST_HTTP_SECRET", "synthetic-private-key")
        .output()
        .unwrap();
    let error = fault(&output, 1, "invalid_config").to_string();
    assert!(error.contains("embedding.api_key_env"));
    assert!(!error.contains("synthetic-private-key"));
    assert!(fake.requests().is_empty());
}

#[cfg(all(feature = "llama", feature = "test-hooks"))]
#[test]
fn different_gguf_digest_rebuilds_without_device_comparison() {
    let (home, file) = TestHome::local_gguf("cpu");
    let mut before = TestServer::start(home.clone(), &[], &[]);
    let written = before.ok(&["write", "invoice"]);
    let id = written["memory"]["id"].as_str().unwrap();
    before.wait_embedding(id, "embedded");
    let vector = || -> ((i64, i64), Vec<u8>) {
        // Opening a Store registers sqlite-vec for subsequent SQLite connections.
        let _store = memi::store::Store::open(&home.path().join("memi.db")).unwrap();
        let conn = rusqlite::Connection::open(home.path().join("memi.db")).unwrap();
        conn.query_one(
            "SELECT memory_id, chunk, embedding FROM memory_vectors",
            [],
            |row| Ok(((row.get(0)?, row.get(1)?), row.get(2)?)),
        )
        .unwrap()
    };
    let (key, original) = vector();
    assert!(before.stop().success());

    // A non-semantic trailing byte changes the digest, but no tensor or tokenizer.
    use std::io::Write;
    fs::OpenOptions::new()
        .append(true)
        .open(file)
        .unwrap()
        .write_all(&[0])
        .unwrap();
    home.write_local_gguf_config("auto");
    let after = TestServer::start(
        home.clone(),
        &[],
        &[("MEMI_TEST_EMBEDDING_DEVICE_FAILURE", "runtime")],
    );
    after.wait_embedding(id, "embedded");
    assert_eq!(after.ok(&["embeddings", "status"])["backend"], "vulkan");
    let (rebuilt_key, rebuilt) = vector();
    assert_eq!(key, rebuilt_key);
    support::server::assert_computed_vectors_close(&original, &rebuilt, key);
    let logs = after.stderr();
    assert!(logs.contains("live memories queued"), "{logs}");
    assert!(!logs.contains("embedding backend comparison"), "{logs}");
}

#[test]
fn unsupported_store_schema_is_refused_untouched() {
    for schema in [3, 900] {
        let home = TestHome::new();
        let db = home.path().join("memi.db");
        {
            let conn = rusqlite::Connection::open(&db).unwrap();
            conn.pragma_update(None, "user_version", schema).unwrap();
        }
        let original = fs::read(&db).unwrap();
        let error = fault(&home.run(&["serve"]), 2, "schema_unsupported");
        let message = error["message"].as_str().unwrap();
        assert!(
            message.contains(&format!("unsupported store schema {schema}")),
            "{message}"
        );
        assert_eq!(fs::read(&db).unwrap(), original);
        assert!(!home.socket().exists());
        assert!(!home.path().join("memi.db-wal").exists());
    }
}

#[test]
fn legacy_reference_owners_are_not_shadowed() {
    for (has_kind, has_type) in [(true, false), (false, true), (true, true)] {
        let home = TestHome::new();
        let mut server = TestServer::start(home.clone(), &[], &[]);
        assert!(server.stop().success());
        let db = rusqlite::Connection::open(home.path().join("memi.db")).unwrap();
        db.execute(
            "INSERT INTO packages VALUES ('legacy','Legacy package',1,'2026-01-01','2026-01-01')",
            [],
        )
        .unwrap();
        let kind = if has_kind { "reference" } else { "fact" };
        if has_kind {
            db.execute("INSERT INTO package_kinds (name,package,description,added_in) VALUES ('reference','legacy','Legacy reference',1)", []).unwrap();
        }
        if has_type {
            db.execute("INSERT INTO package_types (name,package,definition_json,added_in) VALUES ('reference','legacy',?1,1)",
                [format!(r#"{{"kind":"{kind}","description":"Legacy reference","behavior":"record","fields":{{"place":{{"type":"string"}},"outdated":{{"type":"boolean"}}}}}}"#)]).unwrap();
        }
        drop(db);
        let server = TestServer::start(home, &[], &[]);
        assert!(
            server
                .stderr()
                .lines()
                .any(|line| line.contains("legacy") && line.contains("reference")),
            "{}",
            server.stderr()
        );
        let bundle = server.home.path().join("bundle");
        fs::create_dir(&bundle).unwrap();
        fs::write(bundle.join("page.md"), "---\ntype: Page\n---\n").unwrap();
        let error = fault(
            &server.run(&[
                "sources",
                "sync",
                bundle.to_str().unwrap(),
                "--source",
                "docs",
                "--scope",
                "unbound",
                "--format",
                "okf",
            ]),
            1,
            "invalid_argument",
        );
        assert!(error["message"].as_str().unwrap().contains("legacy"));
        let core = server.ok(&["catalog", "--package", "core"]);
        for part in ["kinds", "types"] {
            assert!(
                core[part]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .all(|entry| entry["name"] != "reference")
            );
        }
        let file = server.home.path().join("other.json");
        fs::write(&file, r#"{"name":"other","description":"Other","kinds":{"reference":{"description":"Other reference"}},"types":{"reference":{"kind":"reference","description":"Other reference","behavior":"append"}}}"#).unwrap();
        fault(
            &server.run(&["package", "apply", "--in", file.to_str().unwrap()]),
            1,
            "invalid_argument",
        );
        let missing_part = if has_kind {
            r#"{"name":"other","description":"Other","types":{"reference":{"kind":"note","description":"Other reference","behavior":"append"}}}"#
        } else {
            r#"{"name":"other","description":"Other","kinds":{"reference":{"description":"Other reference"}}}"#
        };
        fs::write(&file, missing_part).unwrap();
        fault(
            &server.run(&["package", "apply", "--in", file.to_str().unwrap()]),
            1,
            "invalid_argument",
        );
        server.ok(&["package", "bind", "legacy", "reading"]);
        let mut args = vec!["write", "--scope", "reading", "--pin"];
        if !has_type {
            args.extend(["--kind", "reference"]);
        } else {
            args.extend([
                "--type",
                "reference",
                "--fields",
                r#"{"place":"https://example.org/legacy","outdated":true}"#,
            ]);
        }
        args.push("Legacy text");
        let result = server.ok(&args);
        let id = result["memory"]["id"].as_str().unwrap();
        let record = server.ok(&["get", id]);
        assert_eq!(record["memories"][0]["kind"], kind);
        if has_type {
            assert_eq!(record["memories"][0]["fields"]["outdated"], true);
            for args in [
                vec!["--text", "query", "--scope", "reading"],
                vec!["--text", "recall", "Legacy", "--scope", "reading"],
                vec!["--text", "context", "--scope", "reading"],
            ] {
                let output = server.run(&args);
                assert!(output.status.success(), "{output:?}");
                let text = String::from_utf8(output.stdout).unwrap();
                assert!(text.contains(id) && text.contains("Legacy text"), "{text}");
                assert!(!text.contains("[outdated]"), "{text}");
            }
        }
        let out = server.home.path().join("publication");
        server.ok(&[
            "export",
            "--format",
            "okf",
            "--scope",
            "reading",
            "--out",
            out.to_str().unwrap(),
        ]);
        let page = fs::read_to_string(out.join("memories/reference/legacy-text.md")).unwrap();
        assert!(!page.contains("resource:") && !page.contains("[outdated]"));
        if has_type {
            assert!(page.contains("- outdated: true"), "{page}");
        }
    }
}

#[test]
fn fresh_store_starts_at_schema_4() {
    let home = TestHome::new();
    let db = home.path().join("memi.db");
    let mut server = TestServer::start(home.clone(), &[], &[]);
    assert_eq!(server.ok(&["server", "status"])["store"]["schema"], 4);
    server.ok(&["write", "x"]);
    assert!(server.stop().success());
    let conn = rusqlite::Connection::open(&db).unwrap();
    let version: u32 = conn
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    assert_eq!(version, 4);
    let tables: i64 = conn
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE type='table'
            AND name IN ('relations','packages','entities','links','scope_references','memory_attachments')",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(tables, 5);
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
    let error = fault(&home.run(&["write", "x"]), 2, "daemon_unavailable");
    let message = error["message"].as_str().unwrap();
    assert!(message.contains("memi serve") && message.contains("memi server start"));
    assert!(!home.path().join("memi.db").exists());
    assert!(!home.socket().exists());
}

#[test]
fn opt_in_start() {
    let home = TestHome::new();
    let result = support::server::ok(&home.run(&["--start-server", "write", "x"]));
    assert_eq!(result["memory"]["text"], "x");
    assert_eq!(
        support::server::ok(&home.run(&["server", "status"]))["state"],
        "running"
    );
}

#[test]
fn debug_request_lines() {
    let server = TestServer::start(TestHome::new(), &[], &[("MEMI_LOG", "debug")]);
    server.ok(&["write", "zebra-canary-42"]);
    let log = server.stderr();
    assert!(log.lines().any(|line| line.contains("DEBUG")
        && line.contains("write")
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
                        "write",
                        &format!("parallel {stream} {i}"),
                    ]));
                    assert_eq!(result["created"], true);
                }
            });
        }
    });
    assert_eq!(server.ok(&["stats"])["total"], 400);
}

#[test]
fn simultaneous_creates_of_one_identity_yield_one_owner() {
    let server = TestServer::new();
    let file = server.home.path().join("inventory.json");
    std::fs::write(
        &file,
        serde_json::json!({"name":"inventory","description":"Assets","types":{"asset":{
            "description":"One asset per tag","kind":"fact","behavior":"current","identity":["tag"],
            "fields":{"tag":{"type":"string","required":true}}}}})
        .to_string(),
    )
    .unwrap();
    server.ok(&["package", "apply", "--in", file.to_str().unwrap()]);
    server.ok(&["package", "bind", "inventory", "*"]);
    let barrier = std::sync::Barrier::new(6);
    let outcomes: Vec<bool> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..6)
            .map(|_| {
                let (home, barrier) = (&server.home, &barrier);
                scope.spawn(move || {
                    barrier.wait();
                    home.run(&[
                        "write",
                        "--type",
                        "asset",
                        "--fields",
                        r#"{"tag":"shared"}"#,
                    ])
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|h| {
                let output = h.join().unwrap();
                if output.status.success() {
                    true
                } else {
                    let error = support::server::fault(&output, 3, "conflict");
                    assert!(error["details"]["id"].is_string(), "{error}");
                    false
                }
            })
            .collect()
    });
    assert_eq!(
        outcomes.iter().filter(|won| **won).count(),
        1,
        "{outcomes:?}"
    );
    assert_eq!(server.ok(&["stats"])["total"], 1);
}
