mod support;

#[path = "support/fake_embedder.rs"]
mod fake_embedder;
#[path = "support/mcp_client.rs"]
mod mcp_client;
#[cfg(feature = "ui")]
#[path = "support/sse.rs"]
mod sse;

use std::{
    io::{BufRead, BufReader, Write},
    net::{Shutdown, TcpStream},
    os::unix::net::{UnixListener, UnixStream},
    process::Stdio,
    time::Duration,
};

use serde_json::Value;
use support::server::{TestHome, TestServer, fault};

fn connect(server: &TestServer) -> BufReader<UnixStream> {
    let stream = UnixStream::connect(server.home.socket()).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    stream
        .set_write_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    BufReader::new(stream)
}

fn read(stream: &mut impl BufRead) -> Value {
    let mut line = String::new();
    assert!(stream.read_line(&mut line).unwrap() > 0);
    serde_json::from_str(&line).unwrap()
}

#[test]
fn old_server_after_an_upgrade() {
    let server = TestServer::new();
    let mut stream = connect(&server);
    writeln!(stream.get_mut(), r#"{{"jsonrpc":"2.0","id":1,"method":"hello","params":{{"protocol":1,"client":{{"name":"raw","version":"1"}}}}}}"#).unwrap();
    let reply = read(&mut stream);
    assert_eq!(reply["error"]["data"]["code"], "protocol_mismatch");
    assert_eq!(reply["error"]["data"]["details"]["peer"], 1);
    assert_eq!(stream.read_line(&mut String::new()).unwrap(), 0);

    // Exercise the real CLI's half of the same version check without changing its build version.
    let home = TestHome::new().with_socket("other.sock");
    let listener = UnixListener::bind(home.socket()).unwrap();
    let handle = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let mut stream = BufReader::new(stream);
        assert_eq!(read(&mut stream)["params"]["protocol"], 2);
        writeln!(
            stream.get_mut(),
            r#"{{"jsonrpc":"2.0","id":1,"result":{{"protocol":1}}}}"#
        )
        .unwrap();
    });
    let error = fault(
        &home.run(&["--deadline", "2s", "stats"]),
        2,
        "protocol_mismatch",
    );
    let message = error["message"].as_str().unwrap();
    assert!(message.contains("local 2, peer 1"));
    assert!(message.contains("memi server restart"));
    handle.join().unwrap();
}

#[test]
fn whole_restore_does_not_send_partial_file_to_old_peer() {
    let home = TestHome::new().with_socket("legacy-import.sock");
    let path = home.path().join("backup.jsonl");
    std::fs::write(&path, concat!(
        "{\"type\":\"header\",\"format\":\"memi-export\",\"version\":4,\"schema\":4,\"exported_at\":\"2026-01-01T00:00:00Z\",\"partial\":true}\n",
        "{\"type\":\"scope\",\"name\":\"fixture\",\"privacy\":\"private\",\"created_at\":\"2026-01-01T00:00:00Z\"}\n"
    )).unwrap();
    let listener = UnixListener::bind(home.socket()).unwrap();
    let peer = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let mut stream = BufReader::new(stream);
        assert_eq!(read(&mut stream)["method"], "hello");
        writeln!(stream.get_mut(), r#"{{"jsonrpc":"2.0","id":1,"result":{{"protocol":2,"features":{{"export_selection":true}}}}}}"#).unwrap();
        assert_eq!(stream.read_line(&mut String::new()).unwrap(), 0);
    });
    let error = fault(
        &home.run(&["import", "--in", path.to_str().unwrap()]),
        2,
        "protocol_mismatch",
    );
    assert!(error["message"].as_str().unwrap().contains("upgrade"));
    peer.join().unwrap();
}

#[test]
fn whole_restore_rechecks_owner_after_another_connection_writes() {
    use serde_json::json;
    let server = TestServer::new();
    let mut stream = connect(&server);
    writeln!(
        stream.get_mut(),
        r#"{{"jsonrpc":"2.0","id":1,"method":"hello","params":{{"protocol":2}}}}"#
    )
    .unwrap();
    assert_eq!(
        read(&mut stream)["result"]["features"]["partial_import"],
        true
    );
    let header = json!({"type":"header","format":"memi-export","version":4,"schema":4,"exported_at":"2026-01-01T00:00:00Z","partial":true});
    let id = "01940000-0000-7000-8000-000000000001";
    let memory = json!({"type":"memory","scope":"fixture","id":id,"text":"Original fixture","created_at":"2026-01-01T00:00:00Z"});
    let request = |stream: &mut BufReader<UnixStream>, first, last, records| {
        writeln!(stream.get_mut(), "{}", json!({"jsonrpc":"2.0","id":2,"method":"import","params":{"header":header,"first":first,"last":last,"records":records}})).unwrap();
        read(stream)
    };
    assert_eq!(
        request(&mut stream, true, false, json!([memory]))["result"]["imported"],
        1
    );
    server.ok(&["write", "Changed fixture", "--id", id]);
    let before = server.ok(&["events"]);
    let attempted = json!({"type":"relation","from":{"memory":id},"to":{"entity":"person:example"},"relation":"about","created_at":"2026-01-01T00:00:00Z"});
    assert_eq!(
        request(&mut stream, false, true, json!([attempted]))["error"]["data"]["code"],
        "conflict"
    );
    assert_eq!(
        request(&mut stream, true, false, json!([memory]))["result"]["skipped"],
        1
    );
    assert_eq!(
        request(&mut stream, false, true, json!([attempted]))["error"]["data"]["code"],
        "conflict"
    );
    assert_eq!(server.ok(&["events"]), before);
}

#[test]
fn request_before_hello() {
    let server = TestServer::new();
    let mut stream = connect(&server);
    writeln!(
        stream.get_mut(),
        r#"{{"jsonrpc":"2.0","id":1,"method":"stats","params":{{}}}}"#
    )
    .unwrap();
    assert_eq!(read(&mut stream)["error"]["data"]["code"], "hello_required");
    assert_eq!(stream.read_line(&mut String::new()).unwrap(), 0);
}

#[test]
fn oversized_line() {
    let server = TestServer::new();
    let mut stream = connect(&server);
    let mut writer = stream.get_ref().try_clone().unwrap();
    let write = std::thread::spawn(move || {
        let bytes = vec![b'x'; 9 * 1024 * 1024];
        let _ = writer
            .write_all(&bytes)
            .and_then(|()| writer.write_all(b"\n"));
        let _ = writer.shutdown(Shutdown::Write);
    });
    assert_eq!(
        read(&mut stream)["error"]["data"]["code"],
        "frame_too_large"
    );
    assert!(match stream.read_line(&mut String::new()) {
        Ok(value) => value == 0,
        Err(error) => error.kind() == std::io::ErrorKind::ConnectionReset,
    });
    write.join().unwrap();
    assert_eq!(server.ok(&["server", "status"])["state"], "running");
}

#[tokio::test]
async fn privacy_read_inventory() {
    use std::collections::{BTreeMap, BTreeSet};

    use memi::retrieval::Privacy::{Confidential, Normal, Private};

    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    enum Rule {
        Filter(memi::retrieval::Privacy),
        Discover(memi::retrieval::Privacy),
        Direct(memi::retrieval::Privacy),
        ScopeUri,
        Transfer,
        Exempt,
    }
    use Rule::*;

    // Direct IDs bypass the ceiling for the root only. Discover exposes allowed names and
    // levels even when details are filtered. Transfer does not inherit the read ceiling.
    // Columns: catalog methods (also MCP actions), UI operations, prompts, listed resources,
    // and resource templates. Each row has a rule for normal, private, and confidential.
    let matrix: [([&str; 5], [Rule; 3]); 6] = [
        ([
            "stats query recall similar context entity.list entity.show graph events events.follow
             sources.list embeddings.status wait doctor lua.eval",
            "stats query recall context entity.list entity.show graph embeddings.status server.status
             activity changes entities failed map overview records relations search tally",
            "capture consolidate recall_answer session_start",
            "memi://health",
            "",
        ], [Filter(Normal), Filter(Private), Filter(Confidential)]),
        (["catalog", "catalog", "", "memi://scopes", ""],
         [Discover(Normal), Discover(Private), Discover(Confidential)]),
        (["get history", "get history", "", "", "memi://memories/{id}"],
         [Direct(Normal), Direct(Private), Direct(Confidential)]),
        (["", "", "", "memi://scopes/global/context memi://scopes/ambervault/context memi://scopes/indigovault/context",
          "memi://scopes/{scope}/context memi://scopes/{scope}/stats"], [ScopeUri; 3]),
        (["export import", "", "", "", ""], [Transfer; 3]),
        ([
            "write maintenance.used maintenance.describe_scope maintenance.invalidate
             maintenance.restore maintenance.forget maintenance.purge link.add link.remove
             maintenance.consolidate sources.sync embeddings.retry embeddings.reindex saved.add
             saved.remove package.apply package.bind package.unbind entity.add entity.set
             entity.alias entity.unalias entity.remove lua.write",
            "", "", "skill://memi/SKILL.md", "",
        ], [Exempt; 3]),
    ];

    let check = |surface: usize, actual: BTreeSet<&str>| {
        let mut classified = BTreeMap::new();
        for (names, rules) in matrix {
            for name in names[surface].split_whitespace() {
                assert!(classified.insert(name, rules).is_none(), "duplicate {name}");
            }
        }
        assert_eq!(classified.keys().copied().collect::<BTreeSet<_>>(), actual);
        classified
    };
    let catalog = check(0, memi::ops::CATALOG.iter().map(|op| op.method).collect());
    for op in memi::ops::CATALOG {
        for rule in catalog[op.method] {
            match rule {
                Filter(_) | Discover(_) | Direct(_) => assert!(op.read_only, "{}", op.method),
                Exempt if op.method != "maintenance.used" => {
                    assert!(!op.read_only, "unjustified exemption: {}", op.method);
                }
                _ => {}
            }
        }
    }
    #[cfg(feature = "ui")]
    check(1, memi::ui_api_operations().collect());

    let (_embedder, server, rows) = privacy_fixture();
    let client = mcp_client::connect(&server.home, "/mcp/normal").await;
    let tools = mcp_client::tools(&client).await;
    let mut expected = BTreeMap::<_, Vec<_>>::new();
    for op in memi::ops::CATALOG {
        match op.method {
            "events.follow" => continue, // Control streaming only.
            "lua.eval" | "lua.write" if !cfg!(feature = "lua") => continue,
            _ => expected.entry(op.tool).or_default().push(op.method),
        }
    }
    assert_eq!(tools.len(), expected.len());
    for tool in &tools {
        let methods = expected
            .remove(tool.name.as_ref())
            .expect("unclassified MCP tool");
        let action = tool
            .input_schema
            .get("properties")
            .and_then(|p| p.get("action"));
        if methods.len() == 1 {
            assert!(action.is_none(), "unexpected action on {}", tool.name);
        } else {
            let advertised = action.unwrap()["enum"].as_array().unwrap();
            assert_eq!(advertised.len(), methods.len());
            assert_eq!(
                advertised
                    .iter()
                    .map(|v| v.as_str().unwrap())
                    .collect::<BTreeSet<_>>(),
                methods
                    .iter()
                    .map(|m| m.split_once('.').unwrap().1)
                    .collect(),
                "{}",
                tool.name,
            );
        }
    }
    assert!(expected.is_empty());

    let prompts = tokio::time::timeout(Duration::from_secs(8), client.list_all_prompts())
        .await
        .unwrap()
        .unwrap();
    check(2, prompts.iter().map(|p| p.name.as_str()).collect());
    let resources = tokio::time::timeout(Duration::from_secs(8), client.list_all_resources())
        .await
        .unwrap()
        .unwrap();
    let templates =
        tokio::time::timeout(Duration::from_secs(8), client.list_all_resource_templates())
            .await
            .unwrap()
            .unwrap();
    let skills = tokio::time::timeout(Duration::from_secs(8), client.list_all_skills())
        .await
        .unwrap()
        .unwrap();
    check(
        3,
        resources
            .iter()
            .map(|r| r.uri.as_str())
            .chain(skills.iter().map(|s| s.uri.as_str()))
            .collect(),
    );
    check(
        4,
        templates.iter().map(|r| r.uri_template.as_str()).collect(),
    );
    mcp_client::cancel(client).await;

    for (level, privacy) in PRIVACY_LEVELS.into_iter().enumerate() {
        let address = server.ok(&["server", "status"])["http"]["address"]
            .as_str()
            .unwrap()
            .to_owned();
        let unix = mcp_client::connect(&server.home, &format!("/mcp/{privacy}")).await;
        let tcp = privacy_mcp_http(&address, privacy).await;
        let (stdio, mut child) = privacy_mcp_stdio(&server.home, privacy).await;
        let mut control = connect(&server);
        let mut upgraded = privacy_http_upgrade(&address);
        for reply in [
            privacy_rpc(&mut control, "hello", serde_json::json!({"protocol":2})),
            privacy_rpc(&mut upgraded, "hello", serde_json::json!({"protocol":2})),
        ] {
            assert_eq!(reply.0["protocol"], 2);
        }
        for (surface, label, mcp) in [
            (0, "control socket", None),
            (0, "control HTTP", None),
            (1, "web", None),
            (2, "Unix MCP prompt", Some(&unix)),
            (3, "Unix MCP resource", Some(&unix)),
            (4, "Unix MCP template", Some(&unix)),
            (5, "Unix MCP tool", Some(&unix)),
            (2, "HTTP MCP prompt", Some(&tcp)),
            (3, "HTTP MCP resource", Some(&tcp)),
            (4, "HTTP MCP template", Some(&tcp)),
            (5, "HTTP MCP tool", Some(&tcp)),
            (2, "stdio MCP prompt", Some(&stdio)),
            (3, "stdio MCP resource", Some(&stdio)),
            (4, "stdio MCP template", Some(&stdio)),
            (5, "stdio MCP tool", Some(&stdio)),
        ] {
            if surface == 1 && !cfg!(feature = "ui") {
                continue;
            }
            let expected: BTreeSet<_> = matrix
                .iter()
                .filter(|(_, rules)| !matches!(rules[level], Transfer | Exempt))
                .flat_map(|(names, _)| {
                    names[if surface == 5 { 0 } else { surface }].split_whitespace()
                })
                .filter(|name| *name != "lua.eval" || cfg!(feature = "lua"))
                .filter(|name| surface != 5 || *name != "events.follow")
                // The built-in status method is outside the operation catalog, not outside the protocol.
                .chain((surface == 0).then_some("server.status"))
                .collect();
            let mut covered = BTreeSet::new();
            for &name in &expected {
                let case = match surface {
                    2..=4 => privacy_workflow(mcp.unwrap(), name, &rows, level).await,
                    _ => {
                        let (mut args, witness) = privacy_call(name, &rows, level);
                        args["privacy"] = serde_json::json!(privacy);
                        let (body, raw) = match surface {
                            0 => {
                                let (body, pushed) = if label == "control HTTP" {
                                    privacy_rpc(&mut upgraded, name, args)
                                } else {
                                    privacy_rpc(&mut control, name, args)
                                };
                                let raw = format!("{body}{pushed:?}");
                                (
                                    if name == "events.follow" {
                                        serde_json::json!(pushed)
                                    } else {
                                        body
                                    },
                                    raw,
                                )
                            }
                            1 => privacy_web(&server, name, args).await,
                            5 => {
                                let op = memi::ops::CATALOG
                                    .iter()
                                    .find(|op| op.method == name)
                                    .unwrap();
                                if tools
                                    .iter()
                                    .find(|tool| tool.name == op.tool)
                                    .unwrap()
                                    .input_schema["properties"]
                                    .get("action")
                                    .is_some()
                                {
                                    args["action"] =
                                        serde_json::json!(name.split_once('.').unwrap().1);
                                }
                                let reply = mcp_client::call(mcp.unwrap(), op.tool, args).await;
                                assert_ne!(
                                    reply.is_error,
                                    Some(true),
                                    "{name}/{privacy}: {reply:?}"
                                );
                                let raw = serde_json::to_string(&reply).unwrap();
                                (reply.structured_content.expect(name), raw)
                            }
                            _ => unreachable!(),
                        };
                        (body, raw, witness)
                    }
                };
                assert_privacy_response(label, name, &rows, level, case);
                assert!(covered.insert(name));
            }
            assert_eq!(
                covered, expected,
                "{label}/{privacy}: missing successful privacy call"
            );
        }
        for client in [unix, tcp, stdio] {
            mcp_client::cancel(client).await;
        }
        assert!(
            tokio::time::timeout(Duration::from_secs(8), child.wait())
                .await
                .unwrap()
                .unwrap()
                .success()
        );
    }
}

const PRIVACY_LEVELS: [&str; 3] = ["normal", "private", "confidential"];
const PRIVACY_SCOPES: [&str; 4] = ["global", "ambervault", "indigovault", "lockedvault"];
const PRIVACY_MARKERS: [&str; 4] = ["quillwren", "quilltern", "quillfinch", "quillibis"];
const SHARED_THING: &str = "person:watchmaker";

struct PrivacyRow {
    id: String,
    failed: String,
}

fn privacy_fixture() -> (fake_embedder::FakeEmbedder, TestServer, [PrivacyRow; 4]) {
    let fake = fake_embedder::FakeEmbedder::start();
    let home = TestHome::new();
    home.embedding_config(&fake.url, "[lua]\nenabled = true\n");
    let seed = TestServer::start(home.clone(), &[], &[]);
    let mut rows: Vec<PrivacyRow> = Vec::new();
    for (index, (scope, marker)) in PRIVACY_SCOPES.into_iter().zip(PRIVACY_MARKERS).enumerate() {
        let text = format!("mosaic {marker}");
        let note = seed.ok(&[
            "write",
            "--scope",
            scope,
            "--entity",
            SHARED_THING,
            "--pin",
            &text,
        ]);
        let id = note["memory"]["id"].as_str().unwrap().to_owned();
        seed.ok(&["write", "--id", &id, &format!("{text} restored")]);
        seed.wait_embedding(&id, "embedded");
        if let Some(first) = rows.first() {
            seed.ok(&["link", "add", &first.id, &id, "--relation", "related"]);
        }
        seed.ok(&[
            "link",
            "add",
            SHARED_THING,
            &format!("person:{marker}"),
            "--relation",
            "related",
            "--scope",
            scope,
        ]);
        let folder = home.path().join(marker);
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(
            folder.join("note.md"),
            format!("# Managed {marker}\n\nManaged diagnostic fixture"),
        )
        .unwrap();
        fake.configure(|behavior| {
            behavior
                .errors
                .push_back((400, format!("input refused: {marker}")))
        });
        seed.ok(&[
            "sources",
            "sync",
            folder.to_str().unwrap(),
            "--source",
            marker,
            "--scope",
            scope,
        ]);
        let failed = seed.ok(&["query", "--scope", scope, "--managed-source", marker])["items"][0]
            ["id"]
            .as_str()
            .unwrap()
            .to_owned();
        seed.wait_embedding(&failed, "failed");
        if index != 0 {
            seed.ok(&[
                "maintenance",
                "describe-scope",
                scope,
                "--description",
                &format!("details-{marker}"),
                "--privacy",
                PRIVACY_LEVELS[index.min(2)],
            ]);
        } else {
            seed.ok(&[
                "maintenance",
                "describe-scope",
                scope,
                "--description",
                &format!("details-{marker}"),
            ]);
        }
        rows.push(PrivacyRow { id, failed });
    }
    for neighbour in [1, 3] {
        seed.ok(&[
            "link",
            "add",
            &rows[neighbour].id,
            &rows[2].id,
            "--relation",
            "related",
        ]);
    }
    drop(seed);
    let config = PRIVACY_LEVELS
        .map(|level| format!("[mcp.profiles.{level}]\ntoolset = 'all'\nprivacy = '{level}'\n"))
        .join("");
    home.embedding_config(&fake.url, &format!("[lua]\nenabled = true\n{config}"));
    let mut args = vec!["--mcp"];
    if cfg!(feature = "ui") {
        args.push("--ui");
    }
    // Status can echo configuration, so the policy itself must not contain record canaries.
    for scope in ["global", "amber*", "indigo*"] {
        args.extend(["--allow-scope", scope]);
    }
    (
        fake,
        TestServer::start(home, &args, &[]),
        rows.try_into().ok().unwrap(),
    )
}

fn privacy_http_upgrade(address: &str) -> BufReader<TcpStream> {
    let stream = TcpStream::connect(address).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    stream
        .set_write_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    let mut stream = BufReader::new(stream);
    write!(stream.get_mut(), "GET /api HTTP/1.1\r\nHost: {address}\r\nConnection: upgrade\r\nUpgrade: memi-control\r\n\r\n").unwrap();
    let mut line = String::new();
    stream.read_line(&mut line).unwrap();
    assert!(line.starts_with("HTTP/1.1 101 "), "{line}");
    loop {
        line.clear();
        assert!(stream.read_line(&mut line).unwrap() > 0);
        if line == "\r\n" {
            break;
        }
    }
    stream
}

async fn privacy_mcp_http(address: &str, privacy: &str) -> mcp_client::Client {
    use rmcp::{
        ServiceExt,
        transport::{
            StreamableHttpClientTransport,
            streamable_http_client::StreamableHttpClientTransportConfig,
        },
    };
    let config =
        StreamableHttpClientTransportConfig::with_uri(format!("http://{address}/mcp/{privacy}"));
    let http = reqwest::Client::builder()
        .tls_certs_only([])
        .no_proxy()
        .build()
        .unwrap();
    let transport = StreamableHttpClientTransport::with_client(http, config);
    tokio::time::timeout(Duration::from_secs(8), ().serve(transport))
        .await
        .unwrap()
        .unwrap()
}

async fn privacy_mcp_stdio(
    home: &TestHome,
    privacy: &str,
) -> (mcp_client::Client, tokio::process::Child) {
    use rmcp::{ServiceExt, transport::async_rw::AsyncRwTransport};
    let mut child = tokio::process::Command::from(home.command(&["mcp", "--profile", privacy]))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let transport =
        AsyncRwTransport::new(child.stdout.take().unwrap(), child.stdin.take().unwrap());
    let client = tokio::time::timeout(Duration::from_secs(8), ().serve(transport))
        .await
        .unwrap()
        .unwrap();
    (client, child)
}

fn privacy_rpc(
    stream: &mut BufReader<impl std::io::Read + Write>,
    method: &str,
    params: Value,
) -> (Value, Vec<Value>) {
    writeln!(
        stream.get_mut(),
        "{}",
        serde_json::json!({"jsonrpc":"2.0","id":1,"method":method,"params":params})
    )
    .unwrap();
    let mut items = Vec::new();
    loop {
        let reply = read(stream);
        if reply["id"] == 1 {
            assert!(reply.get("error").is_none(), "{method}: {reply}");
            return (reply["result"].clone(), items);
        }
        assert_eq!(reply["method"], "stream", "{method}: {reply}");
        assert_eq!(reply["params"]["id"], 1, "{method}: {reply}");
        items.push(reply["params"]["item"].clone());
    }
}

#[derive(Clone, Copy)]
enum PrivacyWitness {
    Records,
    FailedIds,
    Scopes,
    Sources,
    Direct(usize),
    Get { root: usize, diagnostic: bool },
    Literal(usize),
    Count(&'static str, usize),
    ArrayLen(&'static str, usize),
}

fn privacy_call(name: &str, rows: &[PrivacyRow; 4], level: usize) -> (Value, PrivacyWitness) {
    use PrivacyWitness::*;
    use serde_json::json;
    let count = level + 1;
    match name {
        "stats" => (json!({}), Count("/total", 2 * count)),
        "query" | "context" | "records" => (json!({"scopes":["*"]}), Records),
        "recall" | "search" => (
            json!({"scopes":["*"],"query":"mosaic","mode":"keyword"}),
            Records,
        ),
        "similar" => (
            json!({"scopes":["*"],"text":"mosaic","min_similarity":-1}),
            Records,
        ),
        "entity.list" => (json!({"scopes":["*"]}), ArrayLen("/entities", count + 1)),
        "entities" => (json!({"scopes":["*"]}), Count("/total", count + 1)),
        "entity.show" => (json!({"entity":SHARED_THING}), Count("/memories", count)),
        "graph" => (json!({"node":SHARED_THING,"scopes":["*"]}), Records),
        "events" | "activity" => (json!({}), Records),
        "events.follow" => (json!({"since":0,"timeout_ms":100}), Records),
        "changes" => (json!({"entity":SHARED_THING}), Records),
        "relations" => (json!({"entity":SHARED_THING}), Count("/total", count)),
        "map" => (json!({"scopes":["*"]}), Records),
        "overview" | "tally" => (json!({"scopes":["*"]}), Count("/records", 2 * count)),
        "sources.list" => (json!({}), Sources),
        "embeddings.status" | "wait" => (
            if name == "wait" {
                json!({"pending":true,"timeout_ms":500})
            } else {
                json!({})
            },
            Count("/failed", count),
        ),
        "doctor" => (json!({}), Count("/checks/embeddings/details/failed", count)),
        "server.status" => (json!({}), Count("/embedding/failed", count)),
        "failed" => (json!({}), FailedIds),
        "lua.eval" => (
            json!({"scopes":["*"],"lua":"local ids = {} for row in memi.query({}) do table.insert(ids, row.id) end return ids"}),
            Records,
        ),
        "catalog" => (json!({"section":"scopes"}), Scopes),
        "get" => (
            json!({"ids":[rows[0].id,rows[0].failed],"_meta":{"no_touch":true}}),
            Get {
                root: 0,
                diagnostic: true,
            },
        ),
        "history" => (json!({"id": rows[2].id}), Direct(2)),
        _ => panic!("missing dispatched privacy case for {name}"),
    }
}

async fn privacy_web(server: &TestServer, name: &str, args: Value) -> (Value, String) {
    let url = format!("{}/ui/api/{name}", server.ui_url());
    #[cfg(feature = "ui")]
    if name == "activity" {
        let url = format!("{url}?privacy={}", args["privacy"].as_str().unwrap());
        let mut stream = sse::TestSse::open(&url, None).await;
        let frame = stream.recv().await.expect("Activity opening frame");
        assert_eq!(frame.name, "recent");
        assert!(frame.id.is_some());
        let raw = frame.data.to_string();
        return (frame.data, raw);
    }
    let http = reqwest::Client::builder()
        .tls_certs_only([])
        .no_proxy()
        .timeout(Duration::from_secs(8))
        .build()
        .unwrap();
    let response = http.post(&url).json(&args).send().await.unwrap();
    let status = response.status();
    let raw = response.text().await.unwrap();
    assert_eq!(status, reqwest::StatusCode::OK, "{name}: {raw}");
    (serde_json::from_str(&raw).expect(name), raw)
}

async fn privacy_workflow(
    client: &mcp_client::Client,
    name: &str,
    rows: &[PrivacyRow; 4],
    level: usize,
) -> (Value, String, PrivacyWitness) {
    use rmcp::model::{GetPromptRequestParams, ReadResourceRequestParams, ResourceContents};
    use serde_json::json;
    let (uri, witness) = match name {
        "memi://health" => (
            name.to_owned(),
            PrivacyWitness::Count("/embedding/failed", level + 1),
        ),
        "memi://scopes" => (name.to_owned(), PrivacyWitness::Scopes),
        "memi://scopes/global/context" => (name.to_owned(), PrivacyWitness::Literal(0)),
        "memi://scopes/ambervault/context" => (name.to_owned(), PrivacyWitness::Literal(1)),
        "memi://scopes/indigovault/context" => (name.to_owned(), PrivacyWitness::Literal(2)),
        "memi://scopes/{scope}/context" => (
            format!("memi://scopes/{}/context", PRIVACY_SCOPES[2]),
            PrivacyWitness::Literal(2),
        ),
        "memi://scopes/{scope}/stats" => (
            format!("memi://scopes/{}/stats", PRIVACY_SCOPES[2]),
            PrivacyWitness::Count("/total", 2),
        ),
        "memi://memories/{id}" => (
            format!("memi://memories/{}", rows[2].id),
            PrivacyWitness::Get {
                root: 2,
                diagnostic: false,
            },
        ),
        "capture" | "consolidate" | "recall_answer" | "session_start" => {
            // The briefing prompts search broadly by default; the other two use a literal scope.
            let args = match name {
                "capture" => json!({"text":"An invented observation"}),
                "recall_answer" => json!({"question":"What about mosaic?"}),
                _ => json!({}),
            };
            let request =
                GetPromptRequestParams::new(name).with_arguments(args.as_object().unwrap().clone());
            let result = tokio::time::timeout(Duration::from_secs(8), client.get_prompt(request))
                .await
                .unwrap()
                .unwrap();
            assert!(!result.messages.is_empty(), "{name}");
            let text = result
                .messages
                .iter()
                .map(|message| message.content.as_text().unwrap().text.as_str())
                .collect::<Vec<_>>()
                .join("\n");
            let witness = if matches!(name, "capture" | "session_start") {
                PrivacyWitness::Records
            } else {
                PrivacyWitness::Literal(0)
            };
            return (Value::Null, text, witness);
        }
        _ => panic!("missing dispatched privacy workflow for {name}"),
    };
    let result = tokio::time::timeout(
        Duration::from_secs(8),
        client.read_resource(ReadResourceRequestParams::new(&uri)),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(result.contents.len(), 1, "{uri}");
    let ResourceContents::TextResourceContents {
        text, uri: actual, ..
    } = &result.contents[0]
    else {
        panic!("expected a text resource for {uri}")
    };
    assert_eq!(actual, &uri);
    let body = if name.ends_with("/context") {
        Value::Null
    } else {
        serde_json::from_str(text).expect(name)
    };
    (body, text.to_owned(), witness)
}

fn assert_privacy_response(
    label: &str,
    name: &str,
    rows: &[PrivacyRow; 4],
    level: usize,
    (body, raw, witness): (Value, String, PrivacyWitness),
) {
    use PrivacyWitness::*;
    let context = format!("{label}/{name}/{}", PRIVACY_LEVELS[level]);
    for (index, row) in rows.iter().enumerate() {
        let admitted = match witness {
            Literal(root) => index == root,
            Direct(root) | Get { root, .. } => index == root || index <= level,
            _ if name == "memi://scopes/{scope}/stats" => index == 2,
            _ => index <= level,
        };
        if !admitted {
            for marker in [&row.id, &row.failed, PRIVACY_MARKERS[index]] {
                assert!(!raw.contains(marker), "{context} leaked {marker}: {raw}");
            }
        }
        if index == 3 || (!admitted && !matches!(witness, Scopes)) {
            assert!(
                !raw.contains(PRIVACY_SCOPES[index]),
                "{context} leaked a scope: {raw}"
            );
        }
    }
    match witness {
        Records | FailedIds | Sources => {
            for (index, row) in rows.iter().enumerate().take(level + 1) {
                let marker = match witness {
                    FailedIds => &row.failed,
                    Sources => PRIVACY_MARKERS[index],
                    _ => &row.id,
                };
                assert!(
                    raw.contains(marker),
                    "{context} omitted eligible {marker}: {raw}"
                );
            }
        }
        Count(path, count) => assert_eq!(
            body.pointer(path).and_then(Value::as_u64),
            Some(count as u64),
            "{context}: {body}"
        ),
        ArrayLen(path, count) => assert_eq!(
            body.pointer(path).and_then(Value::as_array).map(Vec::len),
            Some(count),
            "{context}: {body}"
        ),
        Direct(index) => {
            assert_eq!(body["id"], rows[index].id, "{context}");
            assert_eq!(
                body["versions"][0]["snapshot"]["summary"],
                format!("mosaic {}", PRIVACY_MARKERS[index]),
                "{context}: {body}"
            );
        }
        Get { root, diagnostic } => {
            let record = if diagnostic {
                &body["memories"][0]
            } else {
                &body
            };
            assert_eq!(record["id"], rows[root].id, "{context}: {raw}");
            let links = &record["links"];
            let endpoints = links["incoming"]
                .as_array()
                .unwrap()
                .iter()
                .map(|link| &link["from"])
                .chain(
                    links["outgoing"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|link| &link["to"]),
                )
                .collect::<Vec<_>>();
            assert_eq!(
                endpoints.len(),
                level + usize::from(root > level),
                "{context}: {links}"
            );
            for (index, row) in rows.iter().enumerate().take(level + 1) {
                if index != root {
                    assert!(
                        endpoints.iter().any(|id| **id == row.id),
                        "{context} omitted eligible neighbour: {links}"
                    );
                }
            }
            if diagnostic {
                let embedding = &body["memories"][1]["embedding"];
                assert_eq!(embedding["state"], "failed", "{context}: {body}");
                assert!(
                    embedding["error"]["message"]
                        .as_str()
                        .unwrap()
                        .contains(PRIVACY_MARKERS[0]),
                    "{context}: {embedding}"
                );
            }
            assert!(!raw.contains("not searched"), "{context}: {raw}");
            assert!(
                !body["warnings"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|warning| warning["code"] == "privacy"),
                "{context}: {body}"
            );
        }
        Literal(index) => assert!(raw.contains(&rows[index].id), "{context}: {raw}"),
        Scopes => {
            let scopes = if body.is_array() {
                &body
            } else {
                &body["scopes"]
            };
            let scopes = scopes.as_array().unwrap();
            assert_eq!(scopes.len(), 3, "{context}: {body}");
            for (index, scope) in PRIVACY_SCOPES[..3].iter().enumerate() {
                let row = scopes.iter().find(|r| r["scope"] == *scope).unwrap();
                assert_eq!(row["privacy"], PRIVACY_LEVELS[index], "{context}: {row}");
                if index <= level {
                    assert_eq!(
                        row["description"],
                        format!("details-{}", PRIVACY_MARKERS[index]),
                        "{context}: {row}"
                    );
                } else {
                    assert_eq!(row.as_object().unwrap().len(), 2, "{context}: {row}");
                }
            }
        }
    }
}

#[test]
fn privacy_named_view_distinguishes_ineligible_scopes_from_no_matches() {
    use serde_json::json;
    let server = TestServer::new();
    server.ok(&["write", "ordinary view owner"]);
    std::fs::write(
        server.home.path().join("view.json"),
        json!({"name":"fixture","description":"Invented package","views":{"empty":{"description":"Invented filter","query":{"topics":["absent-needle"]}}}}).to_string(),
    ).unwrap();
    server.ok(&["package", "apply", "--in", "view.json"]);
    server.ok(&["package", "bind", "fixture", "global"]);

    let check = |scopes: &str| {
        let miss = |view| {
            let reply = fault(
                &server.run(&["query", "--scope", scopes, "--view", view]),
                3,
                "not_found",
            );
            assert!(
                reply["message"].as_str().unwrap().contains("--privacy"),
                "{reply}"
            );
            reply
        };
        let ineligible = miss("fixture.empty");
        let nonexistent = miss("fixture.missing");
        assert_eq!(
            ineligible
                .to_string()
                .replace("fixture.empty", "fixture.missing"),
            nonexistent.to_string()
        );
    };
    check("no-eligible-*"); // A normal-only store also rejects a named view with no eligible scope.
    let empty = server.ok(&["query", "--scope", "*", "--view", "fixture.empty"]);
    assert_eq!(empty["items"], json!([]));
    assert_eq!(empty["view"]["name"], "fixture.empty");
    server.ok(&[
        "maintenance",
        "describe-scope",
        "global",
        "--privacy",
        "private",
    ]);
    check("*");
    assert_eq!(
        server.ok(&[
            "query",
            "--scope",
            "*",
            "--privacy",
            "private",
            "--view",
            "fixture.empty"
        ])["items"],
        json!([])
    );
}

#[test]
fn catalog_protocol_and_cli_parity() {
    let home = TestHome::new();
    std::fs::write(home.path().join("config.toml"), "[lua]\nenabled = true\n").unwrap();
    let lua_source = "return false";
    std::fs::write(home.path().join("parity.lua"), lua_source).unwrap();
    let server = TestServer::start(home, &[], &[]);
    let mut stream = connect(&server);
    writeln!(
        stream.get_mut(),
        r#"{{"jsonrpc":"2.0","id":1,"method":"hello","params":{{"protocol":2}}}}"#
    )
    .unwrap();
    assert_eq!(read(&mut stream)["result"]["protocol"], 2);
    let remembered = server.ok(&["write", "fixture for get"]);
    let memory_id = remembered["memory"]["id"].as_str().unwrap();
    let source = server.home.path().join("parity-notes");
    std::fs::create_dir(&source).unwrap();
    let header = serde_json::json!({"type":"header","format":"memi-export","version":4,"schema":4,"exported_at":"2025-01-01T00:00:00Z"});
    std::fs::write(
        server.home.path().join("parity-import.jsonl"),
        format!("{header}\n"),
    )
    .unwrap();
    for (index, operation) in memi::ops::CATALOG.iter().enumerate() {
        let (args, params) = match operation.method {
            "stats" => (vec!["stats"], serde_json::json!({})),
            "sources.list" => (vec!["sources", "list"], serde_json::json!({})),
            "sources.sync" => (
                vec![
                    "sources",
                    "sync",
                    "parity-notes",
                    "--source",
                    "fixture",
                    "--dry-run",
                ],
                serde_json::json!({"path":source,"source":"fixture","dry_run":true}),
            ),
            "export" => (
                vec!["export", "--out", "parity-export.jsonl"],
                serde_json::json!({}),
            ),
            "import" => (
                vec!["import", "--in", "parity-import.jsonl"],
                serde_json::json!({"header":header,"records":[]}),
            ),
            "embeddings.retry" => (
                vec!["embeddings", "retry", "--failed"],
                serde_json::json!({}),
            ),
            "embeddings.reindex" => (vec!["embeddings", "reindex"], serde_json::json!({})),
            "embeddings.status" => (vec!["embeddings", "status"], serde_json::json!({})),
            "wait" => (
                vec!["wait", "--pending", "--timeout", "1s"],
                serde_json::json!({"pending":true,"timeout_ms":1000}),
            ),
            "doctor" => (vec!["doctor"], serde_json::json!({})),
            "similar" => (
                vec!["similar", memory_id],
                serde_json::json!({"id":memory_id}),
            ),
            "query" => (vec!["query"], serde_json::json!({})),
            "recall" => (
                vec!["recall", "unmatched-query"],
                serde_json::json!({"query":"unmatched-query"}),
            ),
            "context" => (vec!["context"], serde_json::json!({})),
            "events" => (vec!["events"], serde_json::json!({})),
            "events.follow" => (
                vec!["events", "--follow", "--timeout", "10ms"],
                serde_json::json!({"timeout_ms":10}),
            ),
            "get" => (
                vec!["get", "--no-touch", memory_id],
                serde_json::json!({"ids":[memory_id], "_meta":{"no_touch":true}}),
            ),
            "maintenance.used" => (
                vec!["maintenance", "used", "--no-touch", memory_id],
                serde_json::json!({"ids":[memory_id], "_meta":{"no_touch":true}}),
            ),
            "history" => (
                vec!["history", memory_id],
                serde_json::json!({"id":memory_id}),
            ),
            "write" => {
                let args = vec!["write", "--key", "parity", "test parity"];
                server.ok(&args); // Seed the replay so the two outputs are identical.
                (
                    args,
                    serde_json::json!({"text":"test parity", "idempotency_key":"parity"}),
                )
            }
            "maintenance.consolidate" => {
                let args = vec![
                    "maintenance",
                    "consolidate",
                    "--source",
                    memory_id,
                    "--summary",
                    "s",
                    "--insight",
                    "i",
                    "--key",
                    "parity-insight",
                ];
                server.ok(&args);
                (
                    args,
                    serde_json::json!({"source_ids":[memory_id], "summary":"s", "insight":"i", "idempotency_key":"parity-insight"}),
                )
            }
            "maintenance.describe_scope" => (
                vec![
                    "maintenance",
                    "describe-scope",
                    "parity-missing",
                    "--description",
                    "d",
                ],
                serde_json::json!({"name":"parity-missing","description":"d"}),
            ),
            "maintenance.purge" => (
                vec![
                    "maintenance",
                    "purge",
                    "--yes",
                    "00000000-0000-7000-8000-000000000000",
                ],
                serde_json::json!({"ids":["00000000-0000-7000-8000-000000000000"],"confirm":true}),
            ),
            method @ ("maintenance.invalidate" | "maintenance.restore" | "maintenance.forget") => {
                let missing = "00000000-0000-7000-8000-000000000000";
                let (_, action) = method.split_once('.').unwrap();
                (
                    vec!["maintenance", action, missing],
                    serde_json::json!({"ids":[missing]}),
                )
            }
            method @ ("link.add" | "link.remove") => {
                let missing = "00000000-0000-7000-8000-000000000000";
                let (_, action) = method.split_once('.').unwrap();
                (
                    vec!["link", action, memory_id, missing, "--relation", "related"],
                    serde_json::json!({"from":memory_id,"to":missing,"relation":"related"}),
                )
            }
            "catalog" => (
                vec!["catalog", "--scope", "parity"],
                serde_json::json!({"scope":"parity"}),
            ),
            "saved.add" => {
                server.ok(&["write", "--scope", "parity", "definition owner"]);
                let definition = serde_json::json!({"name":"read","description":"d","query":{}});
                std::fs::write(
                    server.home.path().join("parity-view.json"),
                    definition.to_string(),
                )
                .unwrap();
                let args = vec!["saved", "add", "parity-view.json", "--scope", "parity"];
                server.ok(&args); // Seed it; the repeat without a version is a conflict.
                (
                    args,
                    serde_json::json!({"scope":"parity","view":definition}),
                )
            }
            "saved.remove" => (
                vec![
                    "saved",
                    "remove",
                    "local.missing",
                    "--expected-version",
                    "1",
                    "--scope",
                    "parity",
                ],
                serde_json::json!({"scope":"parity","name":"local.missing","expected_version":1}),
            ),
            "package.apply" => {
                let definition =
                    serde_json::json!({"name":"parity","description":"Parity fixture"});
                std::fs::write(
                    server.home.path().join("parity-vocab.json"),
                    definition.to_string(),
                )
                .unwrap();
                let args = vec!["package", "apply", "--in", "parity-vocab.json"];
                server.ok(&args); // Seed it so both outputs are the same no-op.
                (args, serde_json::json!({"definition":definition}))
            }
            method @ ("package.bind" | "package.unbind") => {
                let (_, action) = method.split_once('.').unwrap();
                let args = vec!["package", action, "parity", "parity:*"];
                server.ok(&args);
                (
                    args,
                    serde_json::json!({"package":"parity","pattern":"parity:*"}),
                )
            }
            "entity.list" => (vec!["entity", "list"], serde_json::json!({})),
            "entity.show" => {
                server.ok(&["entity", "add", "host:parity", "--name", "Parity"]);
                (
                    vec!["entity", "show", "host:parity"],
                    serde_json::json!({"entity":"host:parity"}),
                )
            }
            method @ ("entity.add" | "entity.set") => {
                let (_, action) = method.split_once('.').unwrap();
                let args = vec!["entity", action, "host:parity", "--name", "Parity"];
                (
                    args,
                    serde_json::json!({"entity":"host:parity","name":"Parity"}),
                )
            }
            method @ ("entity.alias" | "entity.unalias") => {
                let (_, action) = method.split_once('.').unwrap();
                let alias = if action == "alias" {
                    "host:parity-alias"
                } else {
                    "host:parity-none"
                };
                let args = vec!["entity", action, "host:parity", alias];
                server.ok(&args);
                (
                    args,
                    serde_json::json!({"entity":"host:parity","alias":alias}),
                )
            }
            "entity.remove" => (
                vec!["entity", "remove", "host:parity-missing"],
                serde_json::json!({"entity":"host:parity-missing"}),
            ),
            "graph" => (
                vec!["graph", memory_id, "--depth", "2"],
                serde_json::json!({"node":memory_id,"depth":2}),
            ),
            "lua.eval" => (
                vec!["lua", "eval", "--in", "parity.lua"],
                serde_json::json!({"lua":lua_source}),
            ),
            "lua.write" => (
                vec![
                    "lua",
                    "eval",
                    "--in",
                    "parity.lua",
                    "--scope",
                    "global",
                    "--dry-run",
                ],
                serde_json::json!({"lua":lua_source,"scopes":["global"],"dry_run":true}),
            ),
            _ => panic!("missing parity fixture for {}", operation.method),
        };
        assert!(args.starts_with(operation.cli_path), "{}", operation.method);
        let fault_fixture = match operation.method {
            "maintenance.invalidate"
            | "maintenance.restore"
            | "maintenance.forget"
            | "maintenance.describe_scope"
            | "maintenance.purge"
            | "link.add"
            | "link.remove"
            | "saved.remove"
            | "entity.remove" => Some((3, "not_found")),
            "saved.add" => Some((3, "conflict")),
            "embeddings.retry" | "embeddings.reindex" => Some((2, "embedding_unavailable")),
            "similar" => Some((3, "embedding_pending")),
            "lua.eval" | "lua.write" if !cfg!(feature = "lua") => Some((2, "lua_unavailable")),
            _ => None,
        };
        let mut cli = if let Some((exit, code)) = fault_fixture {
            fault(&server.run(&args), exit, code)
        } else if operation.method == "events.follow" {
            let output = server.run(&args);
            assert!(output.status.success());
            serde_json::from_slice(&output.stdout).unwrap()
        } else {
            let mut value = server.ok(&args);
            value.as_object_mut().unwrap().remove("ok");
            value
        };
        let id = index + 2;
        writeln!(
            stream.get_mut(),
            "{}",
            serde_json::json!({"jsonrpc":"2.0", "id":id, "method":operation.method,"params":params})
        )
        .unwrap();
        let mut answer = read(&mut stream);
        if operation.method == "export" {
            for _ in 0..100 {
                if answer["method"] != "stream" {
                    break;
                }
                assert_eq!(answer["params"]["id"], id);
                answer = read(&mut stream);
            }
        }
        assert_eq!(answer["id"], id);
        if fault_fixture.is_some() {
            let mut error = answer["error"]["data"].clone();
            error["message"] = answer["error"]["message"].clone();
            assert_eq!(cli, error);
            continue;
        }
        if operation.method == "doctor" {
            // These checks use the client's config and handshake, not the operation handler.
            assert_eq!(cli["checks"]["config"]["status"], "ok");
            assert_eq!(cli["checks"]["server"]["status"], "ok");
            let checks = cli["checks"].as_object_mut().unwrap();
            checks.remove("config");
            checks.remove("server");
        }
        assert_eq!(answer["result"], cli);
    }
}

#[test]
fn persisted_privacy_is_validated_without_reencoding_numeric_arguments() {
    let server = TestServer::new();
    let row = server.ok(&[
        "write",
        "--scope",
        "hidden",
        "--importance",
        "0.6",
        "fixture marker",
    ]);
    let id = row["memory"]["id"].as_str().unwrap();
    server.ok(&[
        "maintenance",
        "describe-scope",
        "hidden",
        "--privacy",
        "confidential",
    ]);
    let mut stream = connect(&server);
    writeln!(
        stream.get_mut(),
        r#"{{"jsonrpc":"2.0","id":1,"method":"hello","params":{{"protocol":2}}}}"#
    )
    .unwrap();
    read(&mut stream);
    let mut recall = |level: &str, number: &str| {
        writeln!(stream.get_mut(), r#"{{"jsonrpc":"2.0","id":2,"method":"recall","params":{{"scopes":["*"],"mode":"keyword","query":"marker","privacy":"{level}","min_importance":{number}}}}}"#).unwrap();
        read(&mut stream)
    };
    for number in ["0.6", "6e-1"] {
        assert_eq!(
            recall("confidential", number)["result"]["results"][0]["id"],
            id
        );
        assert_eq!(
            recall("private", number)["result"]["results"],
            serde_json::json!([])
        );
    }
    assert_eq!(
        recall("unknown", "0.6")["error"]["data"]["code"],
        "invalid_argument"
    );
}

#[test]
fn errors_use_json_rpc_error_objects() {
    let server = TestServer::new();
    let unknown = "00000000-0000-7000-8000-000000000000";
    let mut stream = connect(&server);
    writeln!(
        stream.get_mut(),
        r#"{{"jsonrpc":"2.0","id":1,"method":"hello","params":{{"protocol":2}}}}"#
    )
    .unwrap();
    read(&mut stream);
    writeln!(
        stream.get_mut(),
        "{}",
        serde_json::json!({"jsonrpc":"2.0","id":2,"method":"get","params":{"ids":[unknown]}})
    )
    .unwrap();
    let reply = read(&mut stream);
    let cli = fault(&server.run(&["get", unknown]), 3, "not_found");
    assert_eq!(reply["id"], 2);
    assert_eq!(reply["error"]["code"], -32000);
    assert_eq!(reply["error"]["data"]["code"], "not_found");
    assert_eq!(reply["error"]["message"], cli["message"]);
}

#[cfg(feature = "lua")]
fn assert_lua_control_source_error(params: Value, line: Option<usize>) {
    let home = TestHome::new();
    std::fs::write(home.path().join("config.toml"), "[lua]\nenabled = true\n").unwrap();
    let server = TestServer::start(home, &["-v"], &[]);
    let mut stream = connect(&server);
    writeln!(
        stream.get_mut(),
        r#"{{"jsonrpc":"2.0","id":1,"method":"hello","params":{{"protocol":2}}}}"#
    )
    .unwrap();
    read(&mut stream);
    writeln!(
        stream.get_mut(),
        "{}",
        serde_json::json!({"jsonrpc":"2.0","id":2,"method":"lua.eval","params":params})
    )
    .unwrap();
    let reply = read(&mut stream);
    assert_eq!(
        reply["error"]["data"]["code"], "invalid_argument",
        "{reply}"
    );
    if let Some(line) = line {
        assert_eq!(reply["error"]["data"]["details"]["line"], line, "{reply}");
    }
    assert!(!reply.to_string().contains("private "), "{reply}");
    assert!(!server.stderr().contains("private "));
}

#[cfg(feature = "lua")]
#[test]
fn lua_control_reports_syntax_line_without_source() {
    assert_lua_control_source_error(
        serde_json::json!({"lua":"-- private script marker\nlocal ="}),
        Some(2),
    );
}

#[cfg(feature = "lua")]
#[test]
fn lua_control_rejects_malformed_parameters() {
    assert_lua_control_source_error(
        serde_json::json!({"lua":"return 42","parameters":["private parameter marker"]}),
        None,
    );
}

#[cfg(feature = "lua")]
#[test]
fn lua_control_rejects_bytecode() {
    let bytecode = mlua::Compiler::new().compile("return 42").unwrap();
    assert_lua_control_source_error(
        serde_json::json!({"lua":String::from_utf8_lossy(&bytecode)}),
        None,
    );
}

#[cfg(feature = "lua")]
#[test]
fn lua_control_rejects_server_paths() {
    assert_lua_control_source_error(serde_json::json!({"path":"server-owned-path.lua"}), None);
}

#[cfg(feature = "lua")]
#[test]
fn lua_control_write_uses_dry_run_and_rejects_mode() {
    let home = TestHome::new();
    std::fs::write(home.path().join("config.toml"), "[lua]\nenabled = true\n").unwrap();
    let server = TestServer::start(home, &[], &[]);
    let mut stream = connect(&server);
    writeln!(
        stream.get_mut(),
        "{}",
        serde_json::json!({
            "jsonrpc":"2.0","id":1,"method":"hello","params":{"protocol":2}
        })
    )
    .unwrap();
    assert_eq!(read(&mut stream)["result"]["protocol"], 2);
    writeln!(
        stream.get_mut(),
        "{}",
        serde_json::json!({
            "jsonrpc":"2.0","id":2,"method":"lua.write","params":{
                "scopes":["demo"],"lua":"return memi.write({text='preview'})","dry_run":true
            }
        })
    )
    .unwrap();
    let reply = read(&mut stream);
    assert_eq!(reply["result"]["committed"], false, "{reply}");
    assert_eq!(
        server.ok(&["query", "--scope", "demo"])["items"],
        serde_json::json!([])
    );
    for (id, params, expected) in [
        (
            3,
            serde_json::json!({"scopes":["demo"],"lua":"return memi.write({text='committed'})"}),
            true,
        ),
        (
            4,
            serde_json::json!({"scopes":["demo"],"lua":"return true","mode":"preview"}),
            false,
        ),
        (
            5,
            serde_json::json!({"scopes":["demo"],"script":"return true"}),
            false,
        ),
    ] {
        writeln!(
            stream.get_mut(),
            "{}",
            serde_json::json!({"jsonrpc":"2.0","id":id,"method":"lua.write","params":params})
        )
        .unwrap();
        let reply = read(&mut stream);
        if expected {
            assert_eq!(reply["result"]["committed"], true, "{reply}");
        } else {
            assert_eq!(
                reply["error"]["data"]["code"], "invalid_argument",
                "{reply}"
            );
        }
    }
}

#[cfg(feature = "lua")]
#[test]
fn lua_control_rejects_explicit_null_parameters() {
    assert_lua_control_source_error(
        serde_json::json!({"lua":"return args","parameters":null}),
        None,
    );
}

#[test]
fn export_stream() {
    let server = TestServer::new();
    let ids = (0..3)
        .map(|i| {
            server.ok(&["write", "--scope", "s", &format!("stream fixture {i}")])["memory"]["id"]
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect::<Vec<_>>();
    server.ok(&["link", "add", &ids[0], &ids[1], "--relation", "related"]);
    let mut stream = connect(&server);
    writeln!(
        stream.get_mut(),
        r#"{{"jsonrpc":"2.0","id":1,"method":"hello","params":{{"protocol":2}}}}"#
    )
    .unwrap();
    let hello = read(&mut stream);
    assert_eq!(hello["result"]["protocol"], 2);
    assert_eq!(hello["result"]["features"]["export_selection"], true);
    writeln!(
        stream.get_mut(),
        r#"{{"jsonrpc":"2.0","id":2,"method":"export","params":{{"scope":"s"}}}}"#
    )
    .unwrap();
    for kind in ["header", "scope", "memory", "memory", "memory", "relation"] {
        let notice = read(&mut stream);
        assert_eq!(notice["method"], "stream");
        assert_eq!(notice["params"]["id"], 2);
        assert_eq!(notice["params"]["item"]["type"], kind);
    }
    let reply = read(&mut stream);
    assert_eq!(reply["id"], 2);
    assert_eq!(
        reply["result"],
        serde_json::json!({"packages":0,"bindings":0,"scopes":1,"saved_views":0,"entities":0,"memories":3,"versions":0,"relations":1,"vectors":0,"dropped_derivatives":0,"partial":true,"included":{"normal":1},"omitted":{}})
    );
    writeln!(
        stream.get_mut(),
        r#"{{"jsonrpc":"2.0","id":3,"method":"stats","params":{{}}}}"#
    )
    .unwrap();
    assert_eq!(read(&mut stream)["id"], 3);
}

#[test]
fn import_rejects_transfer_selectors() {
    use serde_json::json;

    let server = TestServer::new();
    let mut stream = connect(&server);
    let mut request = |id, method, params| {
        let call = json!({"jsonrpc":"2.0","id":id,"method":method,"params":params});
        writeln!(stream.get_mut(), "{call}").unwrap();
        read(&mut stream)
    };
    assert_eq!(request(1, "hello", json!({"protocol":2}))["id"], 1);
    let params = json!({
        "header":{"type":"header","format":"memi-export","version":4,"schema":4,"exported_at":"2026-01-01T00:00:00Z"},
        "records":[{
            "type":"memory","scope":"orchard","id":"01940000-0000-7000-8000-000000000001",
            "text":"Invented fixture","created_at":"2026-01-01T00:00:00Z"
        }]
    });
    for (field, value) in [
        ("scope", json!("orchard")),
        ("scopes", json!(["orchard"])),
        ("privacy", json!("normal")),
    ] {
        let mut selected = params.clone();
        selected[field] = value;
        let reply = request(2, "import", selected);
        assert_eq!(
            reply["error"]["data"]["code"], "invalid_argument",
            "{reply}"
        );
    }
    assert_eq!(request(3, "import", params)["result"]["imported"], 1);
}

#[test]
fn export_rejects_malformed_selectors_before_streaming() {
    let server = TestServer::new();
    server.ok(&["write", "fixture", "--scope", "orchard"]);
    let mut stream = connect(&server);
    writeln!(
        stream.get_mut(),
        r#"{{"jsonrpc":"2.0","id":1,"method":"hello","params":{{"protocol":2}}}}"#
    )
    .unwrap();
    assert_eq!(read(&mut stream)["id"], 1);
    for params in [
        r#"{"scope":null}"#,
        r#"{"scope":["orchard"]}"#,
        r#"{"scopes":["orchard"]}"#,
        r#"{"scope":"orchard","sc\u006fpe":"orchard"}"#,
        r#"{"privacy":"private","privacy":"normal"}"#,
        r#"{"privacy":1.0}"#,
        r#"{"privacy":1e0}"#,
        r#"{"privacy":{"$serde_json::private::Number":"1e0"}}"#,
        r#"{"privacy":{"normal":null}}"#,
        r#"{"include_vectors":0e0}"#,
        r#"{"scope":"orchard","_meta":{"timeout_ms":1.0}}"#,
        r#"{"scope":"orchard","_meta":{"timeout_ms":1e3}}"#,
    ] {
        writeln!(
            stream.get_mut(),
            r#"{{"jsonrpc":"2.0","id":2,"method":"export","params":{params}}}"#
        )
        .unwrap();
        let reply = read(&mut stream);
        assert_eq!(reply["id"], 2, "{params}: {reply}");
        assert_eq!(
            reply["error"]["data"]["code"], "invalid_argument",
            "{params}"
        );
    }
}

#[test]
fn third_party_client() {
    let server = TestServer::new();
    server.ok(&["write", "fixture"]);
    let mut stream = connect(&server);
    writeln!(
        stream.get_mut(),
        r#"{{"jsonrpc":"2.0","id":1,"method":"hello","params":{{"protocol":2}}}}"#
    )
    .unwrap();
    assert_eq!(read(&mut stream)["result"]["protocol"], 2);
    writeln!(
        stream.get_mut(),
        r#"{{"jsonrpc":"2.0","id":2,"method":"stats","params":{{}}}}"#
    )
    .unwrap();
    let reply = read(&mut stream);
    let mut cli = server.ok(&["--quiet", "stats"]);
    cli.as_object_mut().unwrap().remove("ok");
    assert_eq!(reply["id"], 2);
    assert_eq!(reply["result"], cli);
}

#[test]
fn protocol_documented_examples() {
    let server = TestServer::new();
    let mut stream = connect(&server);
    let doc = include_str!("../docs/reference/protocol.md");
    let blocks: Vec<_> = doc
        .split("```json\n")
        .skip(1)
        .map(|block| block.split_once("```").unwrap().0)
        .collect();
    assert_eq!(blocks.len(), 2);
    let mut lines = blocks[0].lines();
    let send = |stream: &mut BufReader<UnixStream>, line: &str| {
        writeln!(stream.get_mut(), "{line}").unwrap()
    };
    send(&mut stream, lines.next().unwrap());
    assert_eq!(read(&mut stream)["result"]["protocol"], 2);
    send(&mut stream, lines.next().unwrap());
    let created = read(&mut stream);
    assert_eq!(created["result"]["created"], true);
    send(&mut stream, lines.next().unwrap());
    assert!(lines.next().is_none());
    let event = read(&mut stream);
    assert_eq!(event["method"], "stream");
    assert_eq!(event["params"]["id"], 3);
    assert_eq!(
        event["params"]["item"]["ids"][0],
        created["result"]["memory"]["id"]
    );
    let done = read(&mut stream);
    assert_eq!(done["id"], 3);
    assert_eq!(done["result"]["reason"], "count");
    assert_eq!(done["result"]["next_since"], event["params"]["item"]["seq"]);
    stream.get_mut().write_all(blocks[1].as_bytes()).unwrap();
    let interrupted = read(&mut stream);
    assert_eq!(interrupted["id"], 4);
    assert_eq!(interrupted["error"]["data"]["code"], "interrupted");
}

#[tokio::test]
async fn cli_and_mcp_report_the_same_violation() {
    let server = TestServer::start(TestHome::new(), &["--mcp"], &[]);
    let file = server.home.path().join("software.json");
    std::fs::write(
        &file,
        serde_json::json!({"name":"software","description":"Software work","entities":[
            {"name":"mr","pattern":"^[a-z0-9][a-z0-9._-]*![0-9]+$","case":"lower",
             "description":"Merge request","examples":["webapp!61"]}]})
        .to_string(),
    )
    .unwrap();
    server.ok(&["package", "apply", "--in", file.to_str().unwrap()]);
    server.ok(&["package", "bind", "software", "project:*"]);
    let cli = fault(
        &server.run(&[
            "write",
            "--scope",
            "project:a",
            "--entity",
            "mr:WebApp !61",
            "x",
        ]),
        1,
        "invalid_argument",
    );
    let client = mcp_client::connect(&server.home, "/mcp").await;
    let reply = mcp_client::call(
        &client,
        "memory_write",
        serde_json::json!({"text":"x","scope":"project:a","entities":["mr:WebApp !61"]}),
    )
    .await;
    mcp_client::cancel(client).await;
    assert_eq!(reply.is_error, Some(true));
    let tool = reply.structured_content.unwrap()["error"].clone();
    assert_eq!(tool["code"], "invalid_argument");
    assert_eq!(tool["message"], cli["message"]);
    assert_eq!(tool["details"], cli["details"]);
    assert_eq!(
        cli["details"]["violations"][0]["rule"],
        "entity_key_invalid"
    );
}

#[cfg(feature = "lua")]
#[test]
fn named_operation_control_rejects_ambiguous_intent_and_unbound_names() {
    use serde_json::json;
    let home = TestHome::new();
    std::fs::write(home.path().join("config.toml"), "[lua]\nenabled = true\n").unwrap();
    let server = TestServer::start(home, &[], &[]);
    let mut stream = connect(&server);
    let mut id = 0;
    let mut call = |method, params| {
        id += 1;
        writeln!(
            stream.get_mut(),
            "{}",
            json!({"jsonrpc":"2.0","id":id,"method":method,"params":params})
        )
        .unwrap();
        read(&mut stream)
    };
    assert!(
        call("hello", json!({"protocol":memi::protocol::VERSION}))
            .get("result")
            .is_some()
    );
    for scope in ["work", "other"] {
        server.ok(&["write", "--scope", scope, "seed"]);
    }
    let package = call(
        "package.apply",
        json!({"definition":{
            "name":"corrections", "description":"Corrections",
            "views":{"read":{"description":"Read", "query":{}}}},
            "lua":["return {type='operation',name='add',description='Add a note',parameters={n={type='integer'}},run=function(args) memi.write({text='added'}); return args.n end}"]
        }),
    );
    assert_eq!(package["result"]["version"], 1, "{package}");
    server.ok(&["package", "bind", "corrections", "work"]);

    let before = server.ok(&["stats"])["total"].clone();
    let name = "corrections.add";
    let valid = json!({"scope":"work","operation":name,"parameters":{"n":7}});
    for (field, value) in [
        ("script", json!("return memi.write({text='inline'})")),
        ("writes", json!([{"text":"batch"}])),
        ("text", json!("record")),
        ("parameters", json!({"n":"1"})),
        ("scope", json!(["work", "other"])),
        ("scope", json!("*")),
    ] {
        let mut params = valid.clone();
        params[field] = value;
        let error = call("write", params);
        assert_eq!(
            error["error"]["data"]["code"], "invalid_argument",
            "{error}"
        );
    }
    for (field, value) in [("operation", "corrections.read"), ("scope", "other")] {
        let mut params = valid.clone();
        params[field] = json!(value);
        let error = call("write", params);
        assert_eq!(error["error"]["data"]["code"], "not_found", "{error}");
    }
    assert_eq!(server.ok(&["stats"])["total"], before);
    let commit = call("write", valid);
    assert_eq!(commit["result"]["operation"], name, "{commit}");
    assert_eq!(commit["result"]["version"], 1);
    assert_eq!(commit["result"]["value"], 7);
    assert_eq!(commit["result"]["committed"], true);
    let added = server.ok(&["query", "--scope", "work", "--text-contains", "added"]);
    assert_eq!(added["items"][0]["text"], "added");
}

#[test]
fn batch_write_over_the_socket() {
    let server = TestServer::new();
    let mut stream = connect(&server);
    writeln!(
        stream.get_mut(),
        r#"{{"jsonrpc":"2.0","id":1,"method":"hello","params":{{"protocol":2}}}}"#
    )
    .unwrap();
    read(&mut stream);
    let send = |stream: &mut BufReader<UnixStream>, id: i64, params: serde_json::Value| {
        writeln!(
            stream.get_mut(),
            "{}",
            serde_json::json!({"jsonrpc":"2.0","id":id,"method":"write","params":params})
        )
        .unwrap();
        read(stream)
    };
    let ok = send(
        &mut stream,
        2,
        serde_json::json!({"scope":"s","writes":[
            {"as":"a","text":"first"},{"text":"second","evidence":["$a"]}]}),
    );
    let items = ok["result"]["items"].as_array().unwrap();
    assert_eq!(items.len(), 2, "{ok}");
    assert_eq!(ok["result"]["memory"]["id"], items[0]["memory"]["id"]);
    let failed = send(
        &mut stream,
        3,
        serde_json::json!({"scope":"s","writes":[{"text":"third"},{"text":"x","evidence":["$b"]}]}),
    );
    assert_eq!(
        failed["error"]["data"]["code"], "invalid_argument",
        "{failed}"
    );
    assert_eq!(failed["error"]["data"]["details"]["index"], 1, "{failed}");
    assert_eq!(server.ok(&["stats"])["total"], 2);
    // Never guess intent: a batch inside a batch, or a target inside an item, writes nothing.
    for (n, item) in [
        serde_json::json!({"text":"outer","writes":[{"text":"inner"}]}),
        serde_json::json!({"text":"outer","id":"mem_x"}),
        serde_json::json!({"text":"outer","supersede":"mem_x"}),
        serde_json::json!({"text":"outer","operation":"local.write"}),
    ]
    .into_iter()
    .enumerate()
    {
        let refused = send(
            &mut stream,
            10 + n as i64,
            serde_json::json!({"scope":"s","writes":[item]}),
        );
        assert_eq!(
            refused["error"]["data"]["code"], "invalid_argument",
            "{refused}"
        );
        assert_eq!(refused["error"]["data"]["details"]["index"], 0, "{refused}");
    }
    assert_eq!(server.ok(&["stats"])["total"], 2);
}
