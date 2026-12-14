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
    assert_eq!(server.ok(&["server", "status"])["store"]["schema"], 4);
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
    assert_eq!(schema_v1::user_version(&db), 4);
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
    // Idempotence: a second start finds schema 3, migrates nothing and writes no backup.
    let server = TestServer::start(home.clone(), &[], &[]);
    assert_v1_data(&server);
    assert!(!server.stderr().contains("store migrated"));
    assert_eq!(schema_v1::backups(&db).len(), 1);
    assert_eq!(server.ok(&["entity", "show", "person:alex"])["memories"], 1);
}

/// Stops every rehearsal server under `tmp` when the rehearsal test ends, also on failure.
#[test]
fn schema_2_store_is_migrated_once_without_rebuilding() {
    use rusqlite::{Connection, OpenFlags, auto_extension, params};

    let fake = fake_embedder::FakeEmbedder::start();
    let home = TestHome::new();
    home.embedding_config(&fake.url, "dims = 4\n");
    let db = home.path().join("memi.db");
    // Register the same extension as the server so the fixture and its backup can be
    // opened directly without another memi server.
    unsafe {
        let init = std::mem::transmute::<*const (), auto_extension::RawAutoExtension>(
            sqlite_vec::sqlite3_vec_init as *const (),
        );
        auto_extension::register_auto_extension(init).unwrap();
    }
    let conn = Connection::open(&db).unwrap();
    conn.execute_batch(include_str!("../src/store/schema.sql"))
        .unwrap();
    conn.execute_batch(
        "PRAGMA user_version=2;
         INSERT INTO meta VALUES ('store_id','00000000-0000-7000-8000-000000000001'),
           ('creator_version','0.1.0'),('embedding.enabled','true'),('embedding.dims','4'),
           ('embedding.generation','schema2-fixture');
         INSERT INTO scopes VALUES (1,'s','2026-01-02T03:04:05.000Z','2026-01-02T03:04:06.000Z');
         CREATE VIRTUAL TABLE memory_vectors USING vec0(scope_id INTEGER PARTITION KEY,
           embedding FLOAT[4] distance_metric=cosine, +memory_id INTEGER, +chunk INTEGER);
         INSERT INTO memory_vectors(scope_id,embedding,memory_id,chunk) VALUES (1,'[1,0,0,0]',1,0);
         INSERT INTO sources VALUES ('docs','workspace',1,'/fixture','2026-01-02T03:04:05.000Z');
         INSERT INTO vocabularies VALUES ('fixture','Schema 2 vocabulary',1,'t','t');
         INSERT INTO vocab_bindings VALUES ('fixture','s','t');",
    )
    .unwrap();
    conn.execute(
        "INSERT INTO events VALUES (17,?1,'memory.created',1,'[]','{}')",
        [memi::model::timestamp(memi::model::now())],
    )
    .unwrap();
    let config = memi::embed::Settings::resolve(&memi::config::EmbeddingConfig {
        url: Some(fake.url.clone()),
        preset: Some("embeddinggemma-2".into()),
        dims: Some(4),
        ..Default::default()
    })
    .unwrap();
    let fingerprint = memi::embed::fingerprint(&[
        config.model.clone(),
        "4".into(),
        config.query_template.clone(),
        config.document_template.clone(),
        "l2".into(),
    ]);
    conn.execute(
        "INSERT INTO meta VALUES ('embedding.model',?1),('embedding.query_template',?2),
         ('embedding.document_template',?3),('embedding.fingerprint',?4)",
        params![
            config.model,
            config.query_template,
            config.document_template,
            fingerprint
        ],
    )
    .unwrap();
    let now = schema_v1::CREATED;
    conn.execute(
        "INSERT INTO memories(id,public_id,scope_id,kind,summary,text,text_hash,source,created_at,updated_at,
         version,idempotency_key,access_count,use_count,recall_count,managed_source,managed_layer,
         managed_key,managed_fingerprint,entities_json)
         VALUES (1,?1,1,'note','alpha note','alpha note',?2,'legacy: source verbatim ',?3,?3,
           2,'existing',7,3,11,'docs','workspace','docs:workspace:alpha','file-hash','[\"person:alex\"]'),
           (2,?4,1,'insight','beta note','beta note',?5,'legacy',?3,?3,
           1,NULL,0,0,0,NULL,NULL,NULL,NULL,'[]')",
        params![V1_A, memi::model::text_hash("alpha note"), now, V1_B, memi::model::text_hash("beta note")],
    ).unwrap();
    conn.execute_batch(
        "INSERT INTO memories_fts(rowid,summary,text,topics,entities,source)
           VALUES (1,'alpha note','alpha note','','person:alex','legacy'),(2,'beta note','beta note','','','legacy');
         INSERT INTO memory_embeddings(memory_id,state,input_fingerprint,chunk_chars,chunks,updated_at)
           VALUES (1,'embedded','alpha-hash',1500,1,'2026-01-02T03:04:05.000Z'),
                  (2,'failed','beta-hash',1500,0,'2026-01-02T03:04:05.000Z');
         INSERT INTO memory_versions VALUES (1,1,'{\"text\":\"former text\"}','2026-01-02T03:04:05.000Z');",
    ).unwrap();
    conn.execute(
        "INSERT INTO entities(id,public_id,type,key,name,curated,created_at,updated_at)
           VALUES (1,?1,'person','alex','Alex',1,?2,?2)",
        params![V1_GONE, now],
    )
    .unwrap();
    conn.execute_batch("INSERT INTO memory_entities VALUES (1,1); INSERT INTO entity_aliases VALUES (1,'person','alexander');").unwrap();
    conn.execute(
        "INSERT INTO relations(from_kind,from_id,to_kind,to_id,relation,scope_id,created_at)
           VALUES ('memory',?1,'memory',?2,'derived_from',1,?3)",
        params![V1_B, V1_A, now],
    )
    .unwrap();
    let snapshots = |conn: &Connection| {
        let snapshot = |sql: &str| {
            let mut statement = conn.prepare(sql).unwrap();
            let count = statement.column_count();
            statement
                .query_map([], |row| {
                    (0..count)
                        .map(|i| row.get::<_, rusqlite::types::Value>(i))
                        .collect::<rusqlite::Result<Vec<_>>>()
                })
                .unwrap()
                .collect::<rusqlite::Result<Vec<_>>>()
                .unwrap()
        };
        let renamed: bool = conn
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE name='packages')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let (vocabularies, bindings) = if renamed {
            ("SELECT * FROM packages", "SELECT * FROM package_bindings")
        } else {
            ("SELECT * FROM vocabularies", "SELECT * FROM vocab_bindings")
        };
        [
            "SELECT * FROM meta ORDER BY key",
            "SELECT id,name,created_at,updated_at FROM scopes",
            "SELECT id,public_id,scope_id,kind,summary,text,text_hash,source,version,created_at,updated_at,
                    status,idempotency_key,access_count,use_count,recall_count,managed_key,managed_fingerprint
                    FROM memories ORDER BY id",
            "SELECT * FROM memory_versions", vocabularies, bindings,
            "SELECT * FROM entities", "SELECT * FROM entity_aliases", "SELECT * FROM sources",
            "SELECT from_id,to_id,relation,scope_id,created_at FROM relations",
            "SELECT * FROM events", "SELECT * FROM sqlite_sequence", "SELECT * FROM memory_embeddings ORDER BY memory_id",
            "SELECT rowid,embedding,memory_id,chunk FROM memory_vectors",
        ].map(snapshot)
    };
    let expected = snapshots(&conn);
    drop(conn);

    for _ in 0..2 {
        let mut server = TestServer::start(home.clone(), &[], &[]);
        assert_eq!(server.ok(&["server", "status"])["store"]["schema"], 4);
        let got = server.ok(&["get", "--no-touch", V1_A, V1_B]);
        assert_eq!(got["memories"][0]["source"], "legacy: source verbatim ");
        assert_eq!(got["memories"][0]["version"], 2);
        assert_eq!(got["memories"][0]["links"]["incoming"][0]["from"], V1_B);
        assert_eq!(
            server.ok(&["entity", "show", "person:alex"])["name"],
            "Alex"
        );
        assert_eq!(
            server.ok(&[
                "write",
                "--scope",
                "s",
                "--key",
                "existing",
                "alpha note"
            ])["memory"]["id"],
            V1_A
        );
        assert!(!server.stderr().contains("embedding configuration changed"));
        assert!(server.stop().success());
    }
    assert!(fake.requests().is_empty());
    let backups = schema_v1::backups(&db);
    assert_eq!(backups.len(), 1, "{backups:?}");
    let open = |path: &std::path::Path| {
        Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap()
    };
    let backup = open(&backups[0]);
    assert_eq!(schema_v1::user_version(&backups[0]), 2);
    assert_eq!(
        backup
            .query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "ok"
    );
    assert_eq!(snapshots(&backup), expected);
    let migrated = open(&db);
    assert_eq!(snapshots(&migrated), expected);
    let populated: i64 = migrated.query_row(
        "SELECT (SELECT count(*) FROM memories WHERE recorded_by IS NOT NULL OR origin IS NOT NULL
                  OR observed_at IS NOT NULL OR change_reason IS NOT NULL)
                + (SELECT count(*) FROM scopes WHERE description IS NOT NULL)
                + (SELECT count(*) FROM relations WHERE source_version IS NOT NULL)
                + (SELECT count(*) FROM memory_attachments) + (SELECT count(*) FROM scope_references)",
        [], |r| r.get(0),
    ).unwrap();
    assert_eq!(populated, 0);
}

#[test]
fn fresh_and_migrated_stores_agree_on_new_provenance() {
    let mut previous = None;
    for from in [0, 1, 2] {
        let home = TestHome::new();
        if from == 1 {
            v1_store(&home);
        } else if from == 2 {
            let conn = rusqlite::Connection::open(home.path().join("memi.db")).unwrap();
            conn.execute_batch(include_str!("../src/store/schema.sql"))
                .unwrap();
            conn.pragma_update(None, "user_version", from).unwrap();
        }
        let server = TestServer::start(home, &[], &[]);
        let source = server.ok(&[
            "write",
            "--scope",
            "proof",
            "--recorded-by",
            "agent:a",
            "--origin",
            "user",
            "--observed-at",
            "2025-01-01T04:05:06Z",
            "--references",
            r#"[{"locator":"notes/manual.md"}]"#,
            "Pump manual lists three service steps",
        ]);
        let id = source["memory"]["id"].as_str().unwrap();
        server.ok(&[
            "maintenance", "describe-scope",
            "proof",
            "--description",
            "Workshop references",
        ]);
        let insight = server.ok(&[
            "maintenance", "consolidate",
            "--source",
            id,
            "--summary",
            "Workshop pump",
            "--insight",
            "Pump has three maintenance steps",
        ]);
        let insight = insight["memory"]["id"].as_str().unwrap();
        assert_eq!(
            server.ok(&["get", "--no-touch", insight])["memories"][0]["support"],
            "supported"
        );
        server.ok(&["write", "--id", id, "--recorded-by", "agent:b"]);
        let lookup = server.ok(&["query", "--scope", "proof", "--reference", "notes/manual.md"]);
        assert_eq!(lookup["items"][0]["id"], id);
        let found = server.ok(&[
            "recall",
            "--scope",
            "proof",
            "--mode",
            "keyword",
            "maintenance",
        ]);
        assert_eq!(found["results"][0]["id"], insight);
        let history = server.ok(&["history", id]);
        let scopes = server.ok(&["catalog", "--scopes", "--prefix", "proof"]);
        let measured = serde_json::json!({
            "recorder": lookup["items"][0]["recorded_by"],
            "history_recorder": history["versions"][0]["snapshot"]["recorded_by"],
            "historical_references": history["versions"][0]["snapshot"]["references"],
            "current_references": lookup["items"][0]["references"],
            "description": scopes["scopes"][0]["description"],
            "support": found["results"][0]["support"],
            "captured": found["results"][0]["derived_from"][0]["captured_version"],
        });
        if let Some(expected) = &previous {
            assert_eq!(expected, &measured, "schema {from} -> 3");
        } else {
            assert_eq!(
                measured,
                serde_json::json!({
                    "recorder":"agent:b", "history_recorder":"agent:a",
                    "historical_references":[{"locator":"notes/manual.md"}],
                    "current_references":[{"locator":"notes/manual.md"}],
                    "description":"Workshop references", "support":"needs_review", "captured":1,
                })
            );
            previous = Some(measured);
        }
    }
}

struct Rehearsals(std::path::PathBuf);

impl Drop for Rehearsals {
    fn drop(&mut self) {
        for dir in fs::read_dir(&self.0).into_iter().flatten().flatten() {
            if dir.path().join("run/memi.sock").exists()
                && let Ok(mut child) = std::process::Command::new(env!("CARGO_BIN_EXE_memi"))
                    .env_clear()
                    .env("MEMI_HOME", dir.path())
                    .args(["--deadline", "500ms", "server", "stop", "--timeout", "1s"])
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .spawn()
            {
                let _ =
                    support::server::wait_bounded(&mut child, std::time::Duration::from_secs(2));
            }
        }
    }
}

/// D21 rehearsal: the "Rehearsal on a copy" block of docs/packages.md, run as written on a
/// synthetic schema 1 store, from a shell whose `MEMI_*` variables point at a decoy live
/// installation. The block copies the store with `sqlite3 .backup`, migrates the copy in a
/// temporary `MEMI_HOME`, applies and binds the software and a workspace vocabulary, and
/// writes the check; the store and every decoy stay untouched.
#[test]
fn store_copy_rehearsal_documented_example() {
    use std::{io::Read, net::TcpListener, process::Command, time::Duration};

    let root = TestHome::new();
    let path = |p: &str| root.path().join(p);
    for dir in ["store", "decoy", "work/docs/packages", "tmp"] {
        fs::create_dir_all(path(dir)).unwrap();
    }
    // The user's store: schema 1 with case variants and strings core cannot resolve.
    let store = path("store/memi.db");
    let memory = |id, scope, text, entities: &'static [&'static str]| V1Memory {
        id,
        scope,
        text,
        entities,
    };
    const C: &str = "01900000-0000-7000-8000-00000000000c";
    const D: &str = "01900000-0000-7000-8000-00000000000d";
    const E: &str = "01900000-0000-7000-8000-00000000000e";
    schema_v1::build(
        &store,
        &[
            memory(
                V1_A,
                "project:demo",
                "review of webapp",
                &["person:Alex", "mr:WebApp!61"],
            ),
            memory(
                V1_B,
                "project:demo",
                "webapp merged",
                &["person:alex", "mr:webapp!61"],
            ),
            memory(C, "project:demo", "backups on node1", &["Node1"]),
            memory(D, "project:demo", "node1 disk", &["host:node1"]),
            memory(E, "work:acme", "first assignment", &["assignment:Demo-1"]),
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
    let original = fs::read(&store).unwrap();
    // A decoy live installation that the shell's MEMI_* variables point at.
    let decoy_db = path("decoy/live.db");
    let decoy_config = path("decoy/config.toml");
    fs::write(&decoy_db, b"decoy live store").unwrap();
    fs::write(&decoy_config, "[server]\nui = true\nmcp = true\n").unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port().to_string();
    let decoy_listing = || {
        let mut names: Vec<_> = fs::read_dir(path("decoy"))
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        names.sort();
        names
    };
    let decoys_before = decoy_listing();
    // The user's files: the documented software vocabulary and a workspace vocabulary.
    fs::write(
        path("work/docs/packages/software.json"),
        include_str!("../docs/packages/software.json"),
    )
    .unwrap();
    fs::write(
        path("work/workspace.json"),
        serde_json::json!({"name":"workspace","description":"Workspace","entities":[
            {"name":"assignment","pattern":"^[a-z0-9-]+$","case":"lower",
             "description":"An assignment"}]})
        .to_string(),
    )
    .unwrap();
    let doc = include_str!("../docs/packages.md");
    let (_, block) = doc
        .split_once("<!-- tested: rehearsal -->\n```sh\n")
        .expect("rehearsal block");
    let (commands, _) = block.split_once("```").expect("unterminated example");
    assert!(
        commands.starts_with("store=/path/to/memi.db\n"),
        "{commands}"
    );
    let commands = commands.replacen(
        "store=/path/to/memi.db",
        &format!("store='{}'", store.display()),
        1,
    );
    let bin = std::path::Path::new(env!("CARGO_BIN_EXE_memi"))
        .parent()
        .unwrap();
    let search = format!(
        "{}:{}",
        bin.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let _rehearsals = Rehearsals(path("tmp"));
    let mut child = Command::new("bash")
        .env_clear()
        .env("PATH", search)
        .env("HOME", path("decoy"))
        .env("TMPDIR", path("tmp"))
        .env("MEMI_HOME", path("decoy"))
        .env("MEMI_DB", &decoy_db)
        .env("MEMI_SOCKET", path("decoy/live.sock"))
        .env("MEMI_CONFIG", &decoy_config)
        .env("MEMI_MCP_PORT", &port)
        .env("MEMI_UI_PORT", &port)
        .env("MEMI_MCP_TOKEN", "decoy-token")
        .env("MEMI_SCOPE", "decoy:scope")
        .env("MEMI_START_SERVER", "1")
        .current_dir(path("work"))
        .args(["-c", &format!("set -eo pipefail\n{commands}")])
        .stdin(std::process::Stdio::null())
        .stdout(fs::File::create(path("script.out")).unwrap())
        .stderr(fs::File::create(path("script.err")).unwrap())
        .spawn()
        .unwrap();
    let status = support::server::wait_bounded(&mut child, Duration::from_secs(30))
        .expect("rehearsal script timed out");
    let out = fs::read_to_string(path("script.out")).unwrap();
    let err = fs::read_to_string(path("script.err")).unwrap();
    assert!(status.success(), "stdout: {out}\nstderr: {err}");
    // The rehearsal lives in one temporary directory; the server there has stopped.
    let rehearsals: Vec<_> = fs::read_dir(path("tmp"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    assert_eq!(rehearsals.len(), 1, "{rehearsals:?}");
    let rehearsal = &rehearsals[0];
    assert!(!rehearsal.join("run/memi.sock").exists());
    // The copy was migrated, with a backup beside it holding the schema 1 copy.
    let copy = rehearsal.join("memi.db");
    assert_eq!(schema_v1::user_version(&copy), 4);
    let backups = schema_v1::backups(&copy);
    assert_eq!(backups.len(), 1, "{backups:?}");
    assert_eq!(schema_v1::user_version(&backups[0]), 1);
    assert!(out.contains(&backups[0].display().to_string()), "{out}");
    // The migration log counts, as the block's grep shows them.
    let log = fs::read_to_string(rehearsal.join("state/server.log")).unwrap();
    let migrated = log
        .lines()
        .find(|l| l.contains("store migrated"))
        .unwrap_or_else(|| panic!("{log}"));
    assert!(out.contains("store migrated"), "{out}");
    for count in [
        "relations_moved=1",
        "relations_dropped=1",
        "entities_created=2",
        "strings_unresolved=4",
    ] {
        assert!(migrated.contains(count), "{count}: {migrated}");
    }
    // The check after both vocabularies are applied and bound.
    let check: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(rehearsal.join("check.json")).unwrap()).unwrap();
    assert_eq!(check["ok"], true, "{check}");
    let check = check["check"].clone();
    assert_eq!(check["total"], 4, "{check}");
    let mut items: Vec<_> = check["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| {
            (
                i["scope"].as_str().unwrap().to_owned(),
                i["value"].as_str().unwrap().to_owned(),
                i["rule"].as_str().unwrap().to_owned(),
                i["suggestion"].as_str().map(str::to_owned),
            )
        })
        .collect();
    items.sort();
    let item = |scope: &str, value: &str, rule: &str, suggestion: &str| {
        (
            scope.to_owned(),
            value.to_owned(),
            rule.to_owned(),
            Some(suggestion.to_owned()),
        )
    };
    assert_eq!(
        items,
        [
            // D5 rule 1: the untyped string suggests the one entity whose key matches it.
            item("project:demo", "Node1", "entity_untyped", "host:node1"),
            item(
                "project:demo",
                "mr:WebApp!61",
                "entity_not_canonical",
                "mr:webapp!61"
            ),
            item(
                "project:demo",
                "person:Alex",
                "entity_not_canonical",
                "person:alex"
            ),
            item(
                "work:acme",
                "assignment:Demo-1",
                "entity_not_canonical",
                "assignment:demo-1"
            ),
        ]
    );
    // The user's store and the decoys are untouched. The decoy port is still held here, so a
    // rehearsal server listening on it would have failed to start; nothing connected to it.
    assert_eq!(fs::read(&store).unwrap(), original);
    assert_eq!(fs::read(&decoy_db).unwrap(), b"decoy live store");
    assert_eq!(
        fs::read_to_string(&decoy_config).unwrap(),
        "[server]\nui = true\nmcp = true\n"
    );
    assert_eq!(decoy_listing(), decoys_before);
    assert!(!path("decoy/live.sock").exists());
    match listener.accept() {
        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
        Ok((mut stream, _)) => {
            let mut buf = Vec::new();
            let _ = stream.read_to_end(&mut buf);
            panic!("the rehearsal connected to the decoy port");
        }
        Err(e) => panic!("{e}"),
    }
}

#[cfg(feature = "test-hooks")]
#[test]
fn failed_migration_backup_does_not_open_a_listener_or_change_the_store() {
    let home = TestHome::new();
    let db = v1_store(&home);
    let original = fs::read(&db).unwrap();
    let mut command = home.command(&["serve"]);
    let err = home.path().join("failed-backup.err");
    let mut child = command
        .env("MEMI_TEST_FAULT", "fail_migration_backup")
        .stderr(fs::File::create(&err).unwrap())
        .spawn()
        .unwrap();
    let status = support::server::wait_bounded(&mut child, std::time::Duration::from_secs(10))
        .expect("serve did not exit");
    let stderr = fs::read_to_string(err).unwrap();
    assert_eq!(status.code(), Some(2), "{stderr}");
    assert!(stderr.contains("store_unavailable"), "{stderr}");
    assert!(stderr.contains("cannot write the backup"), "{stderr}");
    assert!(!home.socket().exists());
    assert_eq!(fs::read(&db).unwrap(), original);
    assert_eq!(schema_v1::user_version(&db), 1);
    assert!(schema_v1::backups(&db).is_empty());
}

#[cfg(feature = "test-hooks")]
#[test]
fn failed_migration_leaves_the_store_unchanged() {
    let home = TestHome::new();
    let db = v1_store(&home);
    // Exercise a non-WAL copy such as the operator could get from SQLite .backup.
    rusqlite::Connection::open(&db)
        .unwrap()
        .pragma_update(None, "journal_mode", "DELETE")
        .unwrap();
    let original = fs::read(&db).unwrap();
    let mut command = home.command(&["serve"]);
    command
        .env("MEMI_TEST_FAULT", "fail_migration:3")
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
    let conn = rusqlite::Connection::open(&db).unwrap();
    assert_eq!(
        conn.query_row("SELECT count(*) FROM links", [], |row| row.get::<_, i64>(0))
            .unwrap(),
        2
    );
    assert!(conn.prepare("SELECT * FROM relations").is_err());
    assert!(conn.prepare("SELECT recorded_by FROM memories").is_err());
    drop(conn);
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
        let listed = server.ok(&["query", "--scope", "s", "--entity", value]);
        let ids = listed["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["id"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>();
        assert_eq!(ids, vec![V1_A.to_owned()], "{value}: {listed}");
    }
    let listed = server.ok(&["query", "--scope", "s", "--entity", "node1"]);
    assert_eq!(listed["items"][0]["id"], V1_B, "{listed}");
}

#[test]
fn fresh_store_starts_at_schema_4() {
    let home = TestHome::new();
    let db = home.path().join("memi.db");
    let mut server = TestServer::start(home.clone(), &[], &[]);
    assert_eq!(server.ok(&["server", "status"])["store"]["schema"], 4);
    server.ok(&["write", "x"]);
    assert!(server.stop().success());
    assert_eq!(schema_v1::user_version(&db), 4);
    assert!(schema_v1::backups(&db).is_empty());
    let conn = rusqlite::Connection::open(&db).unwrap();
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

/// A schema 3 store with a customised vocabulary (two versions, a binding and history), a
/// note whose metadata looks like a typed record, a forgotten record and an insight.
fn v3_store(home: &TestHome) -> std::path::PathBuf {
    let db = home.path().join("memi.db");
    let conn = rusqlite::Connection::open(&db).unwrap();
    conn.execute_batch(include_str!("../src/store/schema.sql"))
        .unwrap();
    conn.execute_batch(include_str!("../src/store/schema_v3.sql"))
        .unwrap();
    conn.execute_batch(
        "PRAGMA user_version=3;
         INSERT INTO meta VALUES ('store_id','00000000-0000-7000-8000-000000000003'),
           ('creator_version','0.1.0');
         INSERT INTO scopes (id,name,created_at,updated_at) VALUES (1,'fleet:a','t','t');
         INSERT INTO vocabularies VALUES ('legacy','Custom vocabulary',2,'t','t');
         INSERT INTO vocab_types VALUES ('thing','legacy','^[a-z]+$','lower','A thing','[\"abc\"]',1);
         INSERT INTO vocab_relations VALUES ('holds','legacy','[\"memory\"]','[\"thing\"]','[]',NULL,'Holds',2);
         INSERT INTO vocab_bindings VALUES ('legacy','fleet:*','t');
         INSERT INTO vocab_changes VALUES ('legacy',1,1,'apply','{}','t'),('legacy',2,2,'add_type','{}','t');
         INSERT INTO memories (id,public_id,scope_id,kind,summary,text,text_hash,source,entities_json,
           metadata_json,created_at,updated_at) VALUES
           (1,'01900000-0000-7000-8000-000000000001',1,'note','Desk has 64 GB','Desk has 64 GB','h1','cli',
            '[\"thing:abc\"]','{\"type\":\"machine\",\"ram_gb\":64}','t','t'),
           (2,'01900000-0000-7000-8000-000000000002',1,'fact','Gone','Gone','h2','cli','[]','{}','t','t'),
           (3,'01900000-0000-7000-8000-000000000003',1,'insight','Insight','Insight','h3','cli','[]','{}','t','t');
         UPDATE memories SET status='forgotten',forgotten_at='t' WHERE id=2;
         INSERT INTO memory_versions VALUES (1,1,'{}','t');
         INSERT INTO relations (from_kind,from_id,to_kind,to_id,relation,scope_id,created_at,source_version)
           VALUES ('memory','01900000-0000-7000-8000-000000000003','memory','01900000-0000-7000-8000-000000000001','derived_from',1,'t',1);",
    )
    .unwrap();
    db
}

#[cfg(feature = "test-hooks")]
#[test]
fn schema_3_upgrade_failure_in_the_last_step_rolls_back_and_keeps_the_backup() {
    let home = TestHome::new();
    let db = v3_store(&home);
    let original = fs::read(&db).unwrap();
    // A failure in the last step rolls everything back and keeps the backup.
    let mut command = home.command(&["serve"]);
    command
        .env("MEMI_TEST_FAULT", "fail_migration:4")
        .stdout(fs::File::create(home.path().join("failed.out")).unwrap())
        .stderr(fs::File::create(home.path().join("failed.err")).unwrap());
    let mut child = command.spawn().unwrap();
    let status = support::server::wait_bounded(&mut child, std::time::Duration::from_secs(10))
        .expect("serve did not exit");
    let stderr = fs::read_to_string(home.path().join("failed.err")).unwrap();
    assert_eq!(status.code(), Some(2), "{stderr}");
    assert!(stderr.contains("rolled back"), "{stderr}");
    assert_eq!(fs::read(&db).unwrap(), original);
    assert_eq!(schema_v1::user_version(&db), 3);
    let backups = schema_v1::backups(&db);
    assert_eq!(backups.len(), 1);
    assert_eq!(schema_v1::user_version(&backups[0]), 3);
    // The next start upgrades once.
    let server = TestServer::start(home.clone(), &[], &[]);
    assert_eq!(server.ok(&["server", "status"])["store"]["schema"], 4);
    assert_eq!(schema_v1::backups(&db).len(), 2);
}

#[test]
fn schema_3_upgrade_keeps_custom_vocabularies_and_untyped_records() {
    let home = TestHome::new();
    let db = v3_store(&home);
    // The first start upgrades once; a restart makes no further backup.
    let mut server = TestServer::start(home.clone(), &[], &[]);
    assert_eq!(server.ok(&["server", "status"])["store"]["schema"], 4);
    let shown = server.ok(&["catalog", "--package", "legacy"]);
    assert_eq!(shown["packages"][0]["version"], 2);
    assert_eq!(shown["packages"][0]["bindings"], serde_json::json!(["fleet:*"]));
    assert_eq!(shown["entities"][0]["name"], "thing");
    assert_eq!(shown["relations"][0]["name"], "holds");
    let note = server.ok(&["get", "01900000-0000-7000-8000-000000000001"]);
    let memory = &note["memories"][0];
    assert_eq!(memory["type"], serde_json::Value::Null);
    assert_eq!(memory["validation"]["status"], "untyped");
    assert_eq!(memory["fields"], serde_json::json!({}));
    assert_eq!(memory["metadata"]["ram_gb"], 64);
    assert_eq!(memory["entities"], serde_json::json!(["thing:abc"]));
    let insight = server.ok(&["get", "01900000-0000-7000-8000-000000000003"]);
    assert_eq!(insight["memories"][0]["kind"], "insight");
    assert!(
        insight
            .to_string()
            .contains("01900000-0000-7000-8000-000000000001")
    );
    // The migrated store accepts new kinds and typed writes like a fresh one.
    let package = serde_json::json!({"name":"machines","description":"Machines","types":{"machine":{
        "kind":"fact","description":"A machine","behavior":"record",
        "fields":{"ram_gb":{"type":"integer"}}}}});
    let file = home.path().join("machines.json");
    fs::write(&file, package.to_string()).unwrap();
    server.ok(&["package", "apply", "--in", file.to_str().unwrap()]);
    server.ok(&["package", "bind", "machines", "*"]);
    let typed = server.ok(&[
        "write",
        "--scope",
        "fleet:a",
        "--type",
        "machine",
        "--fields",
        "{\"ram_gb\":128}",
    ]);
    assert_eq!(typed["memory"]["validation"]["status"], "complete");
    assert!(server.stop().success());
    assert_eq!(schema_v1::backups(&db).len(), 1);
    let server = TestServer::start(home.clone(), &[], &[]);
    assert_eq!(server.ok(&["server", "status"])["store"]["schema"], 4);
    assert_eq!(schema_v1::backups(&db).len(), 1);
}

/// Runs the same package, typed writes, correction and evidence link on a store and returns
/// what its reads report, without IDs or times.
fn typed_parity_sequence(server: &TestServer, home: &std::path::Path) -> Vec<serde_json::Value> {
    use serde_json::json;
    let package = json!({"name":"parity","description":"Parity probe","types":{"machine":{
        "kind":"fact","description":"One inventory per host","behavior":"current",
        "identity":["host"],
        "fields":{"host":{"type":"entity","accepts":["host"],"required":true},
                  "ram_gb":{"type":"integer"}}}}});
    let file = home.join("parity.json");
    fs::write(&file, package.to_string()).unwrap();
    server.ok(&["package", "apply", "--in", file.to_str().unwrap()]);
    server.ok(&["package", "bind", "parity", "parity"]);
    let note = server.ok(&[
        "write",
        "--scope",
        "parity",
        "Desk inventory conversation",
    ]);
    let note = note["memory"]["id"].as_str().unwrap().to_owned();
    let write = |request: serde_json::Value| {
        let file = home.join("parity-write.json");
        fs::write(&file, request.to_string()).unwrap();
        server.run(&["write", "--in", file.to_str().unwrap()])
    };
    let created = support::server::ok(&write(json!({"scope":"parity","type":"machine",
        "text":"Main box","fields":{"host":"host:desk","ram_gb":"lots"},"evidence":[note]})));
    let id = created["memory"]["id"].as_str().unwrap().to_owned();
    let fixed = server.ok(&[
        "write",
        "--id",
        &id,
        "--expected-version",
        "1",
        "--fields",
        "{\"ram_gb\":64}",
    ]);
    let conflict = fault(
        &write(json!({"scope":"parity","type":"machine","fields":{"host":"host:desk"}})),
        3,
        "conflict",
    );
    let history = server.ok(&["history", &id]);
    let found = server.ok(&["recall", "--scope", "parity", "--mode", "keyword", "64"]);
    let got = server.ok(&["get", &id]);
    let graph = server.ok(&["graph", "host:desk"]);
    let memory = &got["memories"][0];
    vec![
        created["memory"]["validation"].clone(),
        created["memory"]["fields"].clone(),
        fixed["memory"]["validation"].clone(),
        fixed["memory"]["fields"].clone(),
        fixed["memory"]["version"].clone(),
        fixed["memory"]["rendered_text"].clone(),
        json!(conflict["details"]["id"] == json!(id)),
        json!(history["versions"].as_array().unwrap().len()),
        history["versions"][0]["snapshot"]["validation"].clone(),
        json!(found["results"].as_array().unwrap().len()),
        json!(found.to_string().contains(&id)),
        memory["entities"].clone(),
        json!(memory.to_string().contains(&note)),
        json!(graph.to_string().contains(&id)),
    ]
}

#[test]
fn fresh_and_migrated_typed_behaviour_agree() {
    let fresh = TestServer::new();
    let expected = typed_parity_sequence(&fresh, fresh.home.path());
    let home = TestHome::new();
    v3_store(&home);
    let migrated = TestServer::start(home.clone(), &[], &[]);
    assert_eq!(migrated.ok(&["server", "status"])["store"]["schema"], 4);
    let actual = typed_parity_sequence(&migrated, home.path());
    assert_eq!(actual, expected);
    // The sequence observed what it was meant to.
    assert_eq!(expected[0]["status"], "incomplete", "{expected:?}");
    assert_eq!(expected[2]["status"], "complete", "{expected:?}");
    assert_eq!(expected[6], true, "{expected:?}");
    assert_eq!(expected[10], true, "{expected:?}");
    assert_eq!(expected[12], true, "{expected:?}");
    assert_eq!(expected[13], true, "{expected:?}");
}

/// An existing domain survives startup: a schema 3 store with a customised software
/// vocabulary bound over the custom one, a retry key, history, events and stored vectors is
/// upgraded without any embedding call and keeps every row it had.
#[test]
fn schema_3_software_overlap_and_vectors_survive_the_upgrade() {
    use rusqlite::{Connection, OpenFlags, auto_extension, params};

    let fake = fake_embedder::FakeEmbedder::start();
    let home = TestHome::new();
    home.embedding_config(&fake.url, "dims = 4\n");
    unsafe {
        let init = std::mem::transmute::<*const (), auto_extension::RawAutoExtension>(
            sqlite_vec::sqlite3_vec_init as *const (),
        );
        auto_extension::register_auto_extension(init).unwrap();
    }
    let db = v3_store(&home);
    let conn = Connection::open(&db).unwrap();
    let config = memi::embed::Settings::resolve(&memi::config::EmbeddingConfig {
        url: Some(fake.url.clone()),
        preset: Some("embeddinggemma-2".into()),
        dims: Some(4),
        ..Default::default()
    })
    .unwrap();
    let fingerprint = memi::embed::fingerprint(&[
        config.model.clone(),
        "4".into(),
        config.query_template.clone(),
        config.document_template.clone(),
        "l2".into(),
    ]);
    conn.execute(
        "INSERT INTO meta VALUES ('embedding.enabled','true'),('embedding.dims','4'),
         ('embedding.generation','schema3-fixture'),('embedding.model',?1),
         ('embedding.query_template',?2),('embedding.document_template',?3),
         ('embedding.fingerprint',?4)",
        params![
            config.model,
            config.query_template,
            config.document_template,
            fingerprint
        ],
    )
    .unwrap();
    conn.execute_batch(
        "INSERT INTO vocabularies VALUES ('software','Locally edited software',3,'t','t');
         INSERT INTO vocab_types VALUES ('mr','software','^[a-z0-9-]+![0-9]+$','lower',
           'A merge request','[\"demo!1\"]',1);
         INSERT INTO vocab_relations VALUES ('stacked_on','software','[\"mr\"]','[\"mr\"]','[]',
           NULL,'Stacked on another',3);
         INSERT INTO vocab_bindings VALUES ('software','fleet:*','t'),('legacy','fleet:a','t');
         INSERT INTO vocab_changes VALUES ('software',1,1,'apply','{}','t'),
           ('software',2,2,'add_type','{}','t'),('software',3,3,'add_relation','{}','t');
         UPDATE memories SET idempotency_key='desk-1',version=2,access_count=4,use_count=2,
           recall_count=5 WHERE id=1;
         UPDATE memory_versions SET snapshot_json=
           '{\"id\":\"01900000-0000-7000-8000-000000000001\",\"scope\":\"fleet:a\",\"kind\":\"note\",
             \"summary\":\"Desk has 32 GB\",\"text\":\"Desk has 32 GB\",\"source\":\"cli\",
             \"entities\":[\"thing:abc\"],\"topics\":[],\"connections\":[],\"importance\":0.5,
             \"pinned\":false,\"state\":\"live\",\"status_reason\":null,\"version\":1,
             \"metadata\":{},\"managed\":null,\"embedding\":{\"state\":\"embedded\",\"chunks\":1},
             \"usage\":{\"access_count\":0,\"last_accessed_at\":null,\"use_count\":0,
               \"last_used_at\":null,\"recall_count\":0,\"last_recalled_at\":null},
             \"created_at\":\"t\",\"updated_at\":\"t\",\"consolidated_at\":null,
             \"expires_at\":null,\"invalidated_at\":null,\"forgotten_at\":null}'
           WHERE memory_id=1;
         CREATE VIRTUAL TABLE memory_vectors USING vec0(scope_id INTEGER PARTITION KEY,
           embedding FLOAT[4] distance_metric=cosine, +memory_id INTEGER, +chunk INTEGER);
         INSERT INTO memory_vectors(scope_id,embedding,memory_id,chunk) VALUES (1,'[1,0,0,0]',1,0);
         INSERT INTO memory_embeddings(memory_id,state,input_fingerprint,chunk_chars,chunks,updated_at)
           VALUES (1,'embedded','desk-hash',1500,1,'t'),(2,'embedded','gone-hash',1500,0,'t'),
                  (3,'failed','insight-hash',1500,0,'t');",
    )
    .unwrap();
    // A recent event, so retention keeps it.
    conn.execute(
        "INSERT INTO events VALUES (41,?1,'memory.created',1,'[\"01900000-0000-7000-8000-000000000001\"]','{}')",
        [memi::model::timestamp(memi::model::now())],
    )
    .unwrap();
    let snapshot = |conn: &Connection| {
        let renamed: bool = conn
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE name='packages')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let prefix = |old: &str, new: &str| if renamed { new } else { old }.to_owned();
        [
            "SELECT * FROM meta ORDER BY key".to_owned(),
            "SELECT id,public_id,scope_id,kind,summary,text,text_hash,source,entities_json,
               metadata_json,status,forgotten_at,version,idempotency_key,access_count,use_count,
               recall_count,created_at,updated_at FROM memories ORDER BY id"
                .to_owned(),
            "SELECT * FROM memory_versions".to_owned(),
            format!(
                "SELECT * FROM {} ORDER BY name",
                prefix("vocabularies", "packages")
            ),
            format!(
                "SELECT * FROM {} ORDER BY name",
                prefix("vocab_types", "package_entities")
            ),
            format!(
                "SELECT * FROM {} ORDER BY name",
                prefix("vocab_relations", "package_relations")
            ),
            format!(
                "SELECT * FROM {} ORDER BY 1,2",
                prefix("vocab_bindings", "package_bindings")
            ),
            format!(
                "SELECT * FROM {} ORDER BY 1,2",
                prefix("vocab_changes", "package_changes")
            ),
            "SELECT * FROM relations".to_owned(),
            "SELECT * FROM events".to_owned(),
            "SELECT * FROM memory_embeddings".to_owned(),
            "SELECT rowid,embedding,memory_id,chunk FROM memory_vectors".to_owned(),
        ]
        .map(|sql| {
            let mut statement = conn.prepare(&sql).unwrap();
            let count = statement.column_count();
            statement
                .query_map([], |row| {
                    (0..count)
                        .map(|i| row.get::<_, rusqlite::types::Value>(i))
                        .collect::<rusqlite::Result<Vec<_>>>()
                })
                .unwrap()
                .collect::<rusqlite::Result<Vec<_>>>()
                .unwrap()
        })
    };
    let expected = snapshot(&conn);
    drop(conn);

    const DESK: &str = "01900000-0000-7000-8000-000000000001";
    let mut server = TestServer::start(home.clone(), &[], &[]);
    assert_eq!(server.ok(&["server", "status"])["store"]["schema"], 4);
    let software = server.ok(&["catalog", "--package", "software"]);
    assert_eq!(software["packages"][0]["version"], 3);
    assert_eq!(software["entities"][0]["pattern"], "^[a-z0-9-]+![0-9]+$");
    let desk = server.ok(&["get", "--no-touch", DESK]);
    assert_eq!(desk["memories"][0]["embedding"]["state"], "embedded");
    assert!(fake.requests().is_empty(), "{:?}", fake.requests());
    // The overlapping bindings form a union in fleet:a.
    server.ok(&[
        "write",
        "--scope",
        "fleet:a",
        "--entity",
        "mr:demo!2",
        "--entity",
        "thing:xyz",
        "Both packages apply",
    ]);
    // The retry key still resolves to the original record.
    let retried = server.ok(&[
        "write",
        "--scope",
        "fleet:a",
        "--key",
        "desk-1",
        "Desk has 64 GB",
    ]);
    assert_eq!(retried["memory"]["id"], DESK);
    assert_eq!(retried["created"], false);
    let history = server.ok(&["history", DESK]);
    let old = &history["versions"][0]["snapshot"];
    assert_eq!(old["text"], "Desk has 32 GB");
    assert_eq!(old["type"], serde_json::Value::Null);
    assert_eq!(old["fields"], serde_json::json!({}));
    assert_eq!(old["validation"]["status"], "untyped");
    assert!(!server.stderr().contains("embedding configuration changed"));
    assert!(server.stop().success());
    // Only the new note may be embedded: no migrated record is sent again.
    for request in fake.requests() {
        for input in &request.input {
            for old in ["Desk has", "Gone", "Insight"] {
                assert!(!input.contains(old), "{input}");
            }
        }
    }

    let backups = schema_v1::backups(&db);
    assert_eq!(backups.len(), 1, "{backups:?}");
    let open = |path: &std::path::Path| {
        Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap()
    };
    assert_eq!(schema_v1::user_version(&backups[0]), 3);
    assert_eq!(snapshot(&open(&backups[0])), expected);
    // Past meta and memories, every pre-existing row survives; the writes above only appended.
    let after = snapshot(&open(&db));
    for (table, (before, now)) in expected.iter().zip(after.iter()).enumerate().skip(2) {
        assert!(
            before.iter().all(|row| now.contains(row)),
            "table query {table} lost rows: {before:?} -> {now:?}"
        );
    }
    assert_eq!(after[1][0], expected[1][0], "the desk record is unchanged");
    assert_eq!(after[11], expected[11], "vectors are untouched");
}

/// Upgrade failure is recoverable: a stored vocabulary that no longer passes the package
/// checks stops startup before serving, and the store and its backup stay as they were.
#[test]
fn schema_3_conversion_that_cannot_keep_a_definition_fails() {
    let home = TestHome::new();
    let db = v3_store(&home);
    // A vocabulary that reuses a core entity name cannot become a package.
    rusqlite::Connection::open(&db)
        .unwrap()
        .execute_batch(
            "INSERT INTO vocabularies VALUES ('clash','Clashing vocabulary',1,'t','t');
             INSERT INTO vocab_types VALUES ('person','clash','^[a-z]+$','lower','A person',
               '[\"alex\"]',1);",
        )
        .unwrap();
    let original = fs::read(&db).unwrap();
    let mut command = home.command(&["serve"]);
    command
        .stdout(fs::File::create(home.path().join("clash.out")).unwrap())
        .stderr(fs::File::create(home.path().join("clash.err")).unwrap());
    let mut child = command.spawn().unwrap();
    let status = support::server::wait_bounded(&mut child, std::time::Duration::from_secs(10))
        .expect("serve did not exit");
    let stderr = fs::read_to_string(home.path().join("clash.err")).unwrap();
    assert_eq!(status.code(), Some(2), "{stderr}");
    assert!(stderr.contains("rolled back"), "{stderr}");
    assert!(stderr.contains("vocabulary `clash`"), "{stderr}");
    assert!(!home.socket().exists());
    assert_eq!(fs::read(&db).unwrap(), original);
    assert_eq!(schema_v1::user_version(&db), 3);
    let backups = schema_v1::backups(&db);
    assert_eq!(backups.len(), 1);
    assert_eq!(schema_v1::user_version(&backups[0]), 3);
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
