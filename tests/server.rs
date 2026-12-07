mod support;

use std::{
    fs,
    os::unix::{fs::PermissionsExt, process::ExitStatusExt},
};

use support::{
    schema_v1::{self, V1Link, V1Memory},
    server::{TestHome, TestServer, fault},
};

#[path = "support/fake_embedder.rs"]
mod fake_embedder;

#[test]
fn embedding_does_not_block_requests() {
    use std::time::{Duration, Instant};
    let home = TestHome::new();
    let fake = fake_embedder::FakeEmbedder::start();
    fake.configure(|b| b.latency = Duration::from_secs(5));
    let mut server = TestServer::start(home.clone(), &[], &[]);
    server.ok(&["remember", "fixture"]);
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
        &["remember", "x"][..],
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
        .command(&["remember", "--wait", "60s", "client left during embedding"])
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
            prior.ok(&["remember", &format!("fixture {i}")])["memory"]["id"]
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

const V1_A: &str = "01900000-0000-7000-8000-00000000000a";
const V1_B: &str = "01900000-0000-7000-8000-00000000000b";
const V1_GONE: &str = "01900000-0000-7000-8000-0000000000ff";

/// A schema 1 store with `person:Alex` and `Node1`, a `related` link and an unreachable link.
fn v1_store(home: &TestHome) -> std::path::PathBuf {
    let db = home.path().join("memi.db");
    schema_v1::build(
        &db,
        &[
            V1Memory {
                id: V1_A,
                scope: "s",
                text: "alpha note",
                entities: &["person:Alex"],
            },
            V1Memory {
                id: V1_B,
                scope: "s",
                text: "beta note",
                entities: &["Node1"],
            },
        ],
        &[
            V1Link {
                from: V1_A,
                to: V1_B,
                relation: "related",
                created_at: "2026-01-02T03:04:06.000Z",
            },
            V1Link {
                from: V1_GONE,
                to: "01900000-0000-7000-8000-0000000000fe",
                relation: "related",
                created_at: "2026-01-02T03:04:07.000Z",
            },
        ],
    );
    db
}

fn assert_v1_data(server: &TestServer) {
    let got = server.ok(&["get", "--no-touch", V1_A, V1_B]);
    let memories = got["memories"].as_array().unwrap();
    assert_eq!(memories.len(), 2);
    assert_eq!(memories[0]["id"], V1_A);
    assert_eq!(memories[0]["text"], "alpha note");
    assert_eq!(memories[0]["entities"], serde_json::json!(["person:Alex"]));
    assert_eq!(memories[0]["created_at"], schema_v1::CREATED);
    assert_eq!(memories[1]["text"], "beta note");
    assert_eq!(memories[1]["entities"], serde_json::json!(["Node1"]));
    let link = serde_json::json!([{"from": V1_A, "to": V1_B, "relation": "related",
        "created_at": "2026-01-02T03:04:06.000Z"}]);
    assert_eq!(memories[0]["links"]["outgoing"], link);
    assert_eq!(memories[1]["links"]["incoming"], link);
}

#[test]
fn schema_1_store_is_migrated_with_a_backup() {
    let home = TestHome::new();
    let db = v1_store(&home);
    let original = fs::read(&db).unwrap();
    let mut server = TestServer::start(home.clone(), &[], &[]);
    assert_v1_data(&server);
    // D21: `person:Alex` resolves under core to one entity; `Node1` stays unresolved.
    let entity = server.ok(&["entity", "show", "person:alex"]);
    assert_eq!(entity["key"], "person:alex");
    assert_eq!(entity["memories"], 1);
    fault(&server.run(&["entity", "show", "Node1"]), 3, "not_found");
    let log = server.stderr();
    assert!(log.contains("store migrated"), "{log}");
    assert!(log.contains("relations_moved=1"), "{log}");
    assert!(log.contains("relations_dropped=1"), "{log}");
    assert!(log.contains("entities_created=1"), "{log}");
    assert!(log.contains("strings_unresolved=1"), "{log}");
    assert!(server.stop().success());
    assert_eq!(schema_v1::user_version(&db), 2);
    let backups = schema_v1::backups(&db);
    assert_eq!(backups.len(), 1, "{backups:?}");
    // The backup opens as the unchanged schema 1 store.
    assert_eq!(schema_v1::user_version(&backups[0]), 1);
    let backup = rusqlite::Connection::open(&backups[0]).unwrap();
    let dump = |conn: &rusqlite::Connection, sql: &str| -> Vec<String> {
        let mut statement = conn.prepare(sql).unwrap();
        statement
            .query_map([], |r| r.get::<_, String>(0))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    };
    let memories = "SELECT public_id||'|'||text||'|'||entities_json||'|'||created_at FROM memories ORDER BY id";
    let links =
        "SELECT from_id||'|'||to_id||'|'||relation||'|'||created_at FROM links ORDER BY rowid";
    let source = tempfile::NamedTempFile::new_in(home.path()).unwrap();
    fs::write(source.path(), &original).unwrap();
    let source = rusqlite::Connection::open(source.path()).unwrap();
    assert_eq!(dump(&backup, memories), dump(&source, memories));
    assert_eq!(dump(&backup, links), dump(&source, links));
    assert_eq!(dump(&backup, links).len(), 2);
    // Idempotence: a second start finds schema 2, migrates nothing and writes no backup.
    let server = TestServer::start(home.clone(), &[], &[]);
    assert_v1_data(&server);
    assert!(!server.stderr().contains("store migrated"));
    assert!(!server.stderr().contains("entities backfilled"));
    assert_eq!(schema_v1::backups(&db).len(), 1);
    assert_eq!(server.ok(&["entity", "show", "person:alex"])["memories"], 1);
}

/// D21 backfill: a schema 2 store written by a build without entities (V1) has the entity
/// tables but no rows and no `entities.indexed` marker; the server resolves its strings once
/// on open, under the vocabularies and bindings it holds, and a later start does nothing.
#[test]
fn schema_2_store_without_entities_is_backfilled_once() {
    let home = TestHome::new();
    let db = v1_store(&home);
    let mut server = TestServer::start(home.clone(), &[], &[]);
    let vocab = home.path().join("hosts.json");
    fs::write(
        &vocab,
        serde_json::json!({"name":"hosts","description":"Hosts","types":[
            {"name":"node","pattern":"^node[0-9]+$","description":"A node"}]})
        .to_string(),
    )
    .unwrap();
    server.ok(&["vocab", "apply", "--in", vocab.to_str().unwrap()]);
    server.ok(&["vocab", "bind", "hosts", "s"]);
    assert!(server.stop().success());
    {
        // Back to what a V1 build left: no entity rows, no marker.
        let conn = rusqlite::Connection::open(&db).unwrap();
        conn.execute_batch(
            "DELETE FROM memory_entities; DELETE FROM entity_aliases; DELETE FROM entities;
            DELETE FROM meta WHERE key='entities.indexed';",
        )
        .unwrap();
    }
    let mut server = TestServer::start(home.clone(), &[], &[]);
    let log = server.stderr();
    assert!(log.contains("entities backfilled"), "{log}");
    assert!(log.contains("entities_created=1"), "{log}");
    assert_eq!(server.ok(&["entity", "show", "person:alex"])["memories"], 1);
    // `Node1` is untyped under every vocabulary, so it stays unresolved and listed by check.
    assert_eq!(server.ok(&["vocab", "check"])["total"], 2);
    assert_eq!(
        server.ok(&["entity", "list"])["entities"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert!(server.stop().success());
    let server = TestServer::start(home.clone(), &[], &[]);
    assert!(!server.stderr().contains("entities backfilled"));
    assert_eq!(server.ok(&["entity", "show", "person:alex"])["memories"], 1);
    assert_v1_data(&server);
}

#[test]
fn failed_migration_leaves_the_store_unchanged() {
    let home = TestHome::new();
    let db = v1_store(&home);
    let original = fs::read(&db).unwrap();
    let mut command = home.command(&["serve"]);
    command
        .env("MEMI_TEST_FAULT", "fail_migration:2")
        .stdout(fs::File::create(home.path().join("failed.out")).unwrap())
        .stderr(fs::File::create(home.path().join("failed.err")).unwrap());
    let mut child = command.spawn().unwrap();
    let status = support::server::wait_bounded(&mut child, std::time::Duration::from_secs(10))
        .expect("serve did not exit");
    let stderr = fs::read_to_string(home.path().join("failed.err")).unwrap();
    assert_eq!(status.code(), Some(2), "{stderr}");
    assert!(stderr.contains("store_unavailable"), "{stderr}");
    assert!(stderr.contains("rolled back"), "{stderr}");
    assert!(!home.socket().exists());
    assert_eq!(fs::read(&db).unwrap(), original);
    assert_eq!(schema_v1::user_version(&db), 1);
    // The backup written before the failed migration is kept.
    let backups = schema_v1::backups(&db);
    assert_eq!(backups.len(), 1);
    assert_eq!(schema_v1::user_version(&backups[0]), 1);
    // A later start without the fault migrates the unchanged store.
    let server = TestServer::start(home.clone(), &[], &[]);
    assert_v1_data(&server);
    assert_eq!(schema_v1::backups(&db).len(), 2);
}

/// Review of V1: recall and the entity filter work on a migrated store (DEV-10: migrated
/// entity rows are lowercased, and the filter folds case without stemming).
#[test]
fn migrated_store_recalls_and_filters() {
    let home = TestHome::new();
    v1_store(&home);
    let server = TestServer::start(home, &[], &[]);
    let recalled = server.ok(&["recall", "--scope", "s", "--mode", "keyword", "alpha"]);
    assert_eq!(recalled["results"][0]["id"], V1_A, "{recalled}");
    for value in ["person:alex", "PERSON:ALEX", "person:Alex"] {
        let listed = server.ok(&["list", "--scope", "s", "--entity", value]);
        let ids = listed["memories"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["id"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>();
        assert_eq!(ids, vec![V1_A.to_owned()], "{value}: {listed}");
    }
    let listed = server.ok(&["list", "--scope", "s", "--entity", "node1"]);
    assert_eq!(listed["memories"][0]["id"], V1_B, "{listed}");
}

#[test]
fn fresh_store_starts_at_schema_2() {
    let home = TestHome::new();
    let db = home.path().join("memi.db");
    let mut server = TestServer::start(home.clone(), &[], &[]);
    server.ok(&["remember", "x"]);
    assert!(server.stop().success());
    assert_eq!(schema_v1::user_version(&db), 2);
    assert!(schema_v1::backups(&db).is_empty());
    let conn = rusqlite::Connection::open(&db).unwrap();
    let tables: i64 = conn
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE type='table'
            AND name IN ('relations','vocabularies','entities','links')",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(tables, 3);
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
