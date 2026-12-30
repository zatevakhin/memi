#[path = "support/mcp_client.rs"]
mod mcp_client;
mod support;

use serde_json::{Value, json};
use std::{
    fs,
    path::PathBuf,
    process::{Child, Stdio},
    time::{Duration, Instant},
};
use support::server::{TestServer, fault};

fn remember(server: &TestServer, text: &str) -> String {
    server.ok(&["write", text])["memory"]["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn consolidate(server: &TestServer, ids: &[&str]) -> Value {
    let mut args = vec![
        "maintenance",
        "consolidate",
        "--summary",
        "summary",
        "--insight",
        "insight",
    ];
    for id in ids {
        args.extend(["--source", id]);
    }
    server.ok(&args)
}

#[test]
fn remember_emits_one_event() {
    let server = TestServer::new();
    let prev = server.ok(&["events"])["next_since"].to_string();
    let id = remember(&server, "x");
    let events = server.ok(&["events", "--since", &prev]);
    assert_eq!(events["events"].as_array().unwrap().len(), 1);
    let event = &events["events"][0];
    assert_eq!(event["kind"], "memory.created");
    assert_eq!(event["ids"], json!([id]));
    assert_eq!(event["scope"], "global");
}

#[test]
fn scope_and_evidence_events_only_carry_identifiers() {
    let server = TestServer::new();
    let id = remember(&server, "source fact");
    let result = consolidate(&server, &[&id]);
    let insight = result["memory"]["id"].as_str().unwrap();
    let since = server.ok(&["events"])["next_since"].to_string();
    let describe = [
        "maintenance",
        "describe-scope",
        "global",
        "--description",
        "Fixture description",
        "--privacy",
        "private",
    ];
    assert_eq!(server.ok(&describe)["changed"], true);
    assert_eq!(server.ok(&describe)["changed"], false);
    let level_only = [
        "maintenance",
        "describe-scope",
        "global",
        "--privacy",
        "confidential",
    ];
    assert_eq!(server.ok(&level_only)["changed"], true);
    assert_eq!(server.ok(&level_only)["changed"], false);
    server.ok(&[
        "write",
        "--id",
        &id,
        "--recorded-by",
        "agent:evidence",
        "--references",
        r#"[{"locator":"notes/evidence"}]"#,
    ]);
    let read = server.ok(&["get", "--no-touch", "--privacy", "confidential", insight]);
    assert_eq!(read["memories"][0]["support"], "needs_review");
    let result = server.ok(&["events", "--scope", "global", "--since", &since]);
    let events = result["events"].as_array().unwrap();
    assert_eq!(events.len(), 3);
    for event in &events[..2] {
        assert_eq!(event["kind"], "scope.updated");
        assert_eq!(event["scope"], "global");
        assert_eq!(event["ids"], json!([]));
        assert_eq!(event["data"], json!({}));
    }
    assert_eq!(events[2]["kind"], "memory.updated");
    assert_eq!(events[2]["ids"], json!([id]));
    assert_eq!(events[2]["data"], json!({"version":2}));
}

#[test]
fn consolidation_event() {
    let server = TestServer::new();
    let a = remember(&server, "first");
    let b = remember(&server, "second");
    let c = remember(&server, "third");
    let result = consolidate(&server, &[&a, &b, &c]);
    let events = server.ok(&["events", "--kind", "insight.created"]);
    assert_eq!(events["events"].as_array().unwrap().len(), 1);
    assert_eq!(events["events"][0]["ids"][0], result["memory"]["id"]);
    assert_eq!(
        events["events"][0]["data"]["derived_from"],
        json!([a, b, c])
    );
}

#[test]
fn rejected_write_emits_nothing() {
    let server = TestServer::new();
    let known = remember(&server, "first");
    let before = server.ok(&["events"]);
    fault(
        &server.run(&[
            "maintenance",
            "consolidate",
            "--source",
            &known,
            "--source",
            "00000000-0000-7000-8000-000000000000",
            "--summary",
            "s",
            "--insight",
            "i",
        ]),
        1,
        "invalid_argument",
    );
    assert_eq!(server.ok(&["events"]), before);
}

#[test]
fn no_content_in_events() {
    let server = TestServer::new();
    let text = "zebra-canary-42";
    let id = remember(&server, text);
    server.ok(&["write", "--id", &id, "--summary", text]);
    server.ok(&["maintenance", "forget", &id, "--reason", text]);
    let events = server.ok(&["events"]);
    assert_eq!(events["events"].as_array().unwrap().len(), 3);
    assert!(!events.to_string().contains(text));
}

#[test]
fn no_entity_keys_in_events() {
    let server = TestServer::new();
    let memory = server.ok(&["write", "--entity", "person:zebracanary", "x"]);
    let id = memory["memory"]["id"].as_str().unwrap();
    server.ok(&["entity", "alias", "person:zebracanary", "person:zc"]);
    server.ok(&["entity", "set", "person:zebracanary", "--name", "Zebra"]);
    let added = server.ok(&[
        "link",
        "add",
        id,
        "person:zebracanary",
        "--relation",
        "about",
    ]);
    assert_eq!(added["changed"], true);
    let entity = server.ok(&["entity", "show", "person:zebracanary"])["id"].clone();
    let events = server.ok(&["events"]);
    let text = events.to_string();
    for word in ["zebracanary", "\"zc\"", "person:zc", "Zebra"] {
        assert!(!text.contains(word), "{word} in {text}");
    }
    let link = events["events"]
        .as_array()
        .unwrap()
        .iter()
        .find(|event| event["kind"] == "link.added")
        .unwrap_or_else(|| panic!("no link.added in {events}"));
    assert_eq!(link["ids"], json!([id, entity]), "{link}");
    assert_eq!(link["data"]["relation"], "about");
}

#[test]
fn paging_through_the_feed() {
    let server = TestServer::new();
    for i in 1..=150 {
        remember(&server, &format!("memory {i}"));
    }
    let first = server.ok(&["events", "--since", "0"]);
    assert_eq!(first["events"].as_array().unwrap().len(), 100);
    assert_eq!(first["events"][0]["seq"], 1);
    assert_eq!(first["next_since"], 100);
    let last = server.ok(&["events", "--since", &first["next_since"].to_string()]);
    assert_eq!(last["events"].as_array().unwrap().len(), 50);
    assert_eq!(last["events"][0]["seq"], 101);
    assert_eq!(last["next_since"], 150);
}

#[test]
fn kind_filter() {
    let server = TestServer::new();
    let id = remember(&server, "first");
    server.ok(&["write", "--id", &id, "--pin"]);
    let result = server.ok(&["events", "--kind", "memory.created", "--limit", "1"]);
    assert_eq!(result["events"].as_array().unwrap().len(), 1);
    assert_eq!(result["events"][0]["kind"], "memory.created");
    assert_eq!(result["next_since"], 2);
}

struct Follower {
    child: Child,
    output: PathBuf,
}

impl Follower {
    fn start(server: &TestServer, args: &[&str]) -> Self {
        Self::named(server, "follower.out", args)
    }

    fn named(server: &TestServer, name: &str, args: &[&str]) -> Self {
        Self::with_args(server, name, Some("0"), args)
    }

    fn with_args(server: &TestServer, name: &str, since: Option<&str>, args: &[&str]) -> Self {
        let output = server.home.path().join(name);
        let mut command = server
            .home
            .command(&["events", "--follow", "--kind", "memory.created"]);
        if let Some(since) = since {
            command.args(["--since", since]);
        }
        let child = command
            .args(args)
            .stdout(fs::File::create(&output).unwrap())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        Self { child, output }
    }

    fn lines(&self) -> Vec<Value> {
        let text = fs::read_to_string(&self.output).unwrap();
        text.split_inclusive('\n')
            .filter(|line| line.ends_with('\n'))
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    fn wait_lines(&self, len: usize, timeout: Duration) -> Vec<Value> {
        let until = Instant::now() + timeout;
        loop {
            let lines = self.lines();
            if lines.len() >= len {
                return lines;
            }
            assert!(Instant::now() < until, "follower reports {lines:?}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn finish(mut self, code: i32) -> Vec<Value> {
        let until = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                assert_eq!(status.code(), Some(code), "{:?}", self.lines());
                return self.lines();
            }
            assert!(Instant::now() < until, "follower failed to exit");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

impl Drop for Follower {
    fn drop(&mut self) {
        if self.child.try_wait().ok().flatten().is_some() {
            return;
        }
        let _ = self.child.kill();
        let until = Instant::now() + Duration::from_secs(1);
        while Instant::now() < until && self.child.try_wait().ok().flatten().is_none() {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

#[test]
fn wait_for_ten_new_memories() {
    let server = TestServer::new();
    remember(&server, "first backlog event");
    let follower = Follower::start(&server, &["--timeout", "600", "--until-count", "10"]);
    follower.wait_lines(1, Duration::from_secs(2));
    for i in 1..10 {
        remember(&server, &format!("fresh memory {i}"));
    }
    let lines = follower.finish(0);
    assert_eq!(lines.len(), 11);
    for (i, event) in lines[..10].iter().enumerate() {
        assert_eq!(event["seq"], i + 1);
        assert_eq!(event["kind"], "memory.created");
    }
    assert_eq!(
        lines[10],
        json!({"type":"done","reason":"count","next_since":10,"count":10})
    );
}

#[test]
fn events_arrive_promptly() {
    let server = TestServer::new();
    remember(&server, "backlog");
    let follower = Follower::start(&server, &["--timeout", "30", "--until-count", "2"]);
    follower.wait_lines(1, Duration::from_secs(2));
    let id = remember(&server, "live");
    assert_eq!(
        follower.wait_lines(2, Duration::from_secs(1))[1]["ids"],
        json!([id])
    );
    follower.finish(0);
}

#[test]
fn count_not_reached_in_time() {
    let server = TestServer::new();
    remember(&server, "backlog");
    let follower = Follower::start(&server, &["--timeout", "1s", "--until-count", "10"]);
    follower.wait_lines(1, Duration::from_secs(1));
    remember(&server, "live a");
    remember(&server, "live b");
    let lines = follower.finish(4);
    assert_eq!(lines.len(), 4);
    assert_eq!(lines[3]["reason"], "timeout");
}

#[test]
fn time_window_without_a_count() {
    let server = TestServer::new();
    let follower = Follower::start(&server, &["--timeout", "200ms"]);
    let lines = follower.finish(0);
    assert_eq!(
        lines,
        [json!({"type":"done","reason":"timeout","next_since":0,"count":0})]
    );
}

#[test]
fn privacy_toggle_while_followers_are_connected() {
    let server = TestServer::new();
    let set = |scope, level| {
        server.ok(&["maintenance", "describe-scope", scope, "--privacy", level]);
    };
    let write = |scope, text| server.ok(&["write", "--scope", scope, text])["memory"]["id"].clone();
    let initial = write("fixture-a", "First included");
    set("fixture-a", "private");
    let neighbour = write("fixture-b", "Excluded endpoint");
    set("fixture-b", "confidential");
    let broad = Follower::start(
        &server,
        &[
            "--privacy",
            "private",
            "--kind",
            "link.added",
            "--until-count",
            "3",
            "--timeout",
            "10s",
        ],
    );
    let exact = Follower::named(
        &server,
        "literal.out",
        &[
            "--scope",
            "fixture-a",
            "--kind",
            "link.added",
            "--until-count",
            "3",
            "--timeout",
            "10s",
        ],
    );
    for follower in [&broad, &exact] {
        assert_eq!(
            follower.wait_lines(1, Duration::from_secs(2))[0]["ids"],
            json!([initial])
        );
    }
    set("fixture-a", "confidential");
    let hidden = write("fixture-a", "Intervening record");
    server.ok(&[
        "link",
        "add",
        hidden.as_str().unwrap(),
        neighbour.as_str().unwrap(),
        "--scope",
        "fixture-a",
        "--relation",
        "related",
    ]);
    let fence = write("global", "Visible cursor fence");
    assert_eq!(
        exact.wait_lines(2, Duration::from_secs(2))[1]["ids"],
        json!([hidden])
    );
    assert_eq!(
        broad.wait_lines(2, Duration::from_secs(2))[1]["ids"],
        json!([fence])
    );
    set("fixture-a", "private");
    let restored = write("fixture-a", "Subsequent record");
    let broad = broad.finish(0);
    let exact = exact.finish(0);
    for lines in [&broad, &exact] {
        assert_eq!(lines.len(), 4, "{lines:?}");
        assert_eq!(lines[2]["ids"], json!([restored]));
        assert!(lines[1]["seq"].as_i64().unwrap() > lines[0]["seq"].as_i64().unwrap() + 1);
        assert_eq!(lines[3]["next_since"], lines[2]["seq"]);
    }
    assert_eq!(broad[3]["warnings"][0]["counts"], json!({"confidential":2}));
    assert_eq!(broad[3]["warnings"].as_array().unwrap().len(), 1);
    let resumed = server.ok(&[
        "events",
        "--privacy",
        "private",
        "--since",
        &broad[3]["next_since"].to_string(),
    ]);
    assert_eq!(resumed["events"], json!([]));
    let replay = server.ok(&["events", "--kind", "memory.created", "--kind", "link.added"]);
    assert_eq!(replay["events"].as_array().unwrap().len(), 1, "{replay}");
    assert_eq!(replay["events"][0]["ids"], json!([fence]));
    assert_eq!(replay["next_since"], broad[3]["next_since"]);
    assert_eq!(
        replay["warnings"][0]["counts"],
        json!({"private":1,"confidential":1})
    );
    assert_eq!(replay["warnings"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn privacy_mcp_replay_resolves_scope_less_and_cross_scope_ids() {
    let server = TestServer::start(support::server::TestHome::new(), &["--mcp"], &[]);
    let old = remember(&server, "Original synthetic record");
    let replacement = server.ok(&[
        "write",
        "--supersede",
        &old,
        "--scope",
        "fixture-a",
        "Synthetic replacement",
    ]);
    let new = &replacement["memory"]["id"];
    server.ok(&[
        "maintenance",
        "describe-scope",
        "fixture-a",
        "--privacy",
        "private",
    ]);
    server.ok(&["entity", "add", "person:fixture"]);
    let gone = server.ok(&["entity", "show", "person:fixture"])["id"].clone();
    server.ok(&["entity", "remove", "person:fixture"]);
    server.ok(&["entity", "add", "person:other-fixture"]);
    let kept = server.ok(&["entity", "show", "person:other-fixture"])["id"].clone();
    let client = mcp_client::connect(&server.home, "/mcp/admin").await;
    let kinds = json!(["entity.changed", "memory.superseded"]);
    let call = |args| mcp_client::call(&client, "memory_events", args);
    let normal = call(json!({"kinds":kinds,"since":0,"limit":1}))
        .await
        .structured_content
        .unwrap();
    assert_eq!(normal["events"].as_array().unwrap().len(), 1, "{normal}");
    assert_eq!(normal["events"][0]["ids"], json!([kept]));
    assert_eq!(normal["next_since"], normal["events"][0]["seq"]);
    assert_eq!(normal["warnings"][0]["counts"], json!({"private":1}));
    let private = call(json!({"kinds":kinds,"privacy":"private"}))
        .await
        .structured_content
        .unwrap();
    assert_eq!(private["events"][0]["ids"], json!([old, new]));
    assert!(
        !private.to_string().contains(gone.as_str().unwrap()),
        "{private}"
    );
    let unrestricted = call(json!({"kinds":kinds,"privacy":"confidential"}))
        .await
        .structured_content
        .unwrap();
    assert!(
        unrestricted.to_string().contains(gone.as_str().unwrap()),
        "{unrestricted}"
    );
    assert_eq!(normal["next_since"], unrestricted["next_since"]);
    for number in ["1.25", "2e1"] {
        let args = serde_json::from_str(&format!(r#"{{"privacy":{number}}}"#)).unwrap();
        let error = call(args).await;
        assert_eq!(error.is_error, Some(true), "{error:?}");
        assert!(
            serde_json::to_string(&error)
                .unwrap()
                .contains("invalid_argument")
        );
    }
}

#[cfg(target_os = "linux")]
fn interrupt_follow_with_skipped_events(deliver_first: bool) {
    let server = TestServer::new();
    let hidden_write = |text| server.ok(&["write", "--scope", "fixture-private", text]);
    hidden_write("Set up the private scope");
    let set = |level| {
        server.ok(&[
            "maintenance",
            "describe-scope",
            "fixture-private",
            "--privacy",
            level,
        ]);
    };
    set("private");
    server.ok(&["wait", "--pending"]);
    let head = || server.ok(&["events"])["next_since"].as_i64().unwrap();
    let start = head();
    let delivered = deliver_first.then(|| {
        remember(&server, "Last delivered fixture");
        server.ok(&[
            "events",
            "--since",
            &start.to_string(),
            "--kind",
            "memory.created",
        ])["events"][0]["seq"]
            .as_i64()
            .unwrap()
    });
    let hidden = hidden_write("Previously skipped fixture");
    let hidden_id = &hidden["memory"]["id"];
    server.ok(&["wait", "--pending"]);
    let skipped_head = head();
    assert!(skipped_head > delivered.unwrap_or(start));

    let since = start.to_string();
    let since = Some(since.as_str());
    let follower = Follower::with_args(&server, "interrupted.out", since, &["--timeout", "0"]);
    if let Some(seq) = delivered {
        assert_eq!(
            follower.wait_lines(1, Duration::from_secs(2))[0]["seq"],
            seq
        );
    }
    let completed =
        Follower::with_args(&server, "completed.out", since, &["--timeout", "250ms"]).finish(0);
    let done = completed.last().unwrap();
    assert_eq!(done["reason"], "timeout");
    assert_eq!(done["count"], u64::from(deliver_first));
    assert_eq!(done["next_since"], skipped_head);
    assert_eq!(done["warnings"].as_array().unwrap().len(), 1);
    assert_eq!(done["warnings"][0]["code"], "privacy");
    assert_eq!(done["warnings"][0]["counts"], json!({"private":1}));

    let interrupted = interrupt(follower);
    let cursor = delivered.unwrap_or(start);
    assert_eq!(interrupted.len(), usize::from(deliver_first) + 1);
    assert_eq!(
        interrupted.last().unwrap(),
        &json!({
            "type":"done", "reason":"interrupted", "complete":false,
            "next_since":cursor, "count":u64::from(deliver_first), "omitted":null,
        })
    );

    set("normal");
    let resume = |cursor: i64| {
        server.ok(&[
            "events",
            "--since",
            &cursor.to_string(),
            "--kind",
            "memory.created",
        ])
    };
    let replayed = resume(cursor);
    assert_eq!(replayed["events"].as_array().unwrap().len(), 1);
    assert_eq!(replayed["events"][0]["ids"], json!([hidden_id]));
    assert_eq!(resume(skipped_head)["events"], json!([]));
}

#[cfg(target_os = "linux")]
fn interrupt(follower: Follower) -> Vec<Value> {
    // Wait for the CLI's actual SIGINT handler rather than guessing at startup time.
    let until = Instant::now() + Duration::from_secs(2);
    loop {
        let status = fs::read_to_string(format!("/proc/{}/status", follower.child.id())).unwrap();
        let caught = status
            .lines()
            .find_map(|line| line.strip_prefix("SigCgt:"))
            .unwrap();
        if u64::from_str_radix(caught.trim(), 16).unwrap() & (1 << (libc::SIGINT - 1)) != 0 {
            break;
        }
        assert!(
            Instant::now() < until,
            "follower did not install the signal handler"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(
        unsafe { libc::kill(follower.child.id() as i32, libc::SIGINT) },
        0
    );
    follower.finish(4)
}

#[cfg(target_os = "linux")]
#[test]
fn privacy_interrupt_without_since_keeps_the_initial_head() {
    let server = TestServer::new();
    remember(&server, "A record before follow started");
    server.ok(&["wait", "--pending"]);
    let head = server.ok(&["events"])["next_since"].as_i64().unwrap();
    assert!(head > 0);
    let follower = Follower::with_args(&server, "implicit.out", None, &["--timeout", "0"]);
    assert_eq!(
        interrupt(follower),
        [json!({
            "type":"done", "reason":"interrupted", "complete":false,
            "next_since":head, "count":0, "omitted":null,
        })]
    );
}

#[cfg(target_os = "linux")]
#[test]
fn privacy_interrupt_before_first_delivery_keeps_the_start_cursor() {
    interrupt_follow_with_skipped_events(false);
}

#[cfg(target_os = "linux")]
#[test]
fn privacy_interrupted_follow_can_replay_an_event_after_a_downgrade() {
    interrupt_follow_with_skipped_events(true);
}

#[test]
fn pretty_output_on_a_stream() {
    let server = TestServer::new();
    let output = server.run(&["--pretty", "events", "--follow", "--timeout", "1"]);
    fault(&output, 1, "invalid_argument");
    let envelope: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(envelope.get("kind").is_none());
}

#[test]
fn follower_is_told() {
    let mut server = TestServer::new();
    remember(&server, "backlog");
    let follower = Follower::start(&server, &["--timeout", "0"]);
    follower.wait_lines(1, Duration::from_secs(2));
    server.stop();
    let lines = follower.finish(2);
    assert_eq!(lines[1]["reason"], "server_stopping");
}

#[cfg(feature = "test-hooks")]
fn with_pruned_events() -> TestServer {
    let home = support::server::TestHome::new();
    fs::write(
        home.path().join("config.toml"),
        "[events]\nmax_events = 2\n",
    )
    .unwrap();
    let server = TestServer::start(home, &[], &[("MEMI_TEST_SCALE", "0.001")]);
    for n in 0..5 {
        remember(&server, &format!("event {n}"));
    }
    let bound = Instant::now() + Duration::from_secs(3);
    loop {
        if server.ok(&["events"])["events"][0]["seq"] == 4 {
            return server;
        }
        assert!(Instant::now() < bound, "event retention did not run");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(feature = "test-hooks")]
#[test]
fn expired_cursor() {
    let server = with_pruned_events();
    assert_eq!(
        fault(
            &server.run(&["events", "--since", "1"]),
            3,
            "cursor_expired"
        )["details"]["oldest_seq"],
        4
    );
}

#[cfg(feature = "test-hooks")]
#[test]
fn no_cursor_starts_at_the_oldest_kept_event() {
    let server = with_pruned_events();
    assert_eq!(server.ok(&["events"])["events"][0]["seq"], 4);
}

#[test]
fn vocabulary_and_entity_events() {
    let server = TestServer::new();
    let file = server.home.path().join("software.json");
    fs::write(
        &file,
        json!({"name":"software","description":"Software work"}).to_string(),
    )
    .unwrap();
    server.ok(&["package", "apply", "--in", file.to_str().unwrap()]);
    server.ok(&["write", "--entity", "host:node1", "x"]);
    let prev = server.ok(&["events"])["next_since"].to_string();
    std::fs::write(
        &file,
        json!({"name":"software","description":"Software work","entities":[{"name":"ci","description":"x"}]}).to_string(),
    )
    .unwrap();
    server.ok(&["package", "apply", "--in", file.to_str().unwrap()]);
    server.ok(&["package", "bind", "software", "project:*"]);
    server.ok(&["entity", "set", "host:node1", "--name", "Node1"]);
    let id = server.ok(&["entity", "show", "host:node1"])["id"].clone();
    let events = server.ok(&["events", "--since", &prev])["events"].clone();
    let events = events.as_array().unwrap();
    let vocabulary = events
        .iter()
        .filter(|e| e["kind"] == "package.changed")
        .map(|e| (e["data"]["package"].clone(), e["data"]["action"].clone()))
        .collect::<Vec<_>>();
    assert_eq!(
        vocabulary,
        vec![
            (json!("software"), json!("apply")),
            (json!("software"), json!("bind"))
        ]
    );
    let entity = events
        .iter()
        .filter(|e| e["kind"] == "entity.changed")
        .collect::<Vec<_>>();
    assert_eq!(entity.len(), 1, "{events:?}");
    assert_eq!(entity[0]["ids"], json!([id]));
    assert_eq!(entity[0]["data"]["action"], "set");
    assert_eq!(events.len(), 3, "{events:?}");
    // D16: no keys, names or definitions in events.
    let text = serde_json::to_string(events).unwrap();
    assert!(!text.contains("node1") && !text.contains("Node1"), "{text}");
}

fn commitments(server: &TestServer) {
    let file = format!(
        "{}/docs/packages/commitments.toml",
        env!("CARGO_MANIFEST_DIR")
    );
    server.ok(&["package", "apply", "--in", &file]);
    server.ok(&["package", "bind", "commitments", "*"]);
}

fn batch(server: &TestServer, request: Value) -> std::process::Output {
    let file = server.home.path().join("batch.json");
    fs::write(&file, request.to_string()).unwrap();
    server.run(&["write", "--in", file.to_str().unwrap()])
}

#[test]
fn one_call_records_an_event_and_its_effects() {
    let server = TestServer::new();
    commitments(&server);
    let since = server.ok(&["events"])["next_since"].to_string();
    let output = batch(
        &server,
        json!({"scope":"personal","writes":[
            {"as":"meeting","kind":"event","text":"Secret lunch plans with Alex."},
            {"type":"commitment","text":"Review the proposal.","evidence":["$meeting"],
             "fields":{"responsible":"person:me","beneficiary":"person:alex"}},
            {"type":"commitment","text":"Send the notes.","evidence":["$meeting"],
             "fields":{"responsible":"person:me","beneficiary":"person:alex"}}]}),
    );
    let result = support::server::ok(&output);
    let items = result["items"].as_array().unwrap();
    let ids: Vec<&str> = items
        .iter()
        .map(|item| item["memory"]["id"].as_str().unwrap())
        .collect();
    let events = server.ok(&["events", "--since", &since]);
    let committed: Vec<&Value> = events["events"].as_array().unwrap().iter().collect();
    assert_eq!(committed.len(), 3, "{events}");
    for (event, id) in committed.iter().zip(&ids) {
        assert_eq!(event["kind"], "memory.created");
        assert_eq!(event["ids"], json!([id]));
    }
    // Events carry identifiers only, and no placeholder or content leaks into them or the export.
    let text = events.to_string();
    assert!(
        !text.contains("Secret lunch") && !text.contains("$meeting"),
        "{text}"
    );
    let export = server.run(&["export"]);
    let export = String::from_utf8(export.stdout).unwrap();
    assert!(!export.contains("$meeting"));
    for child in &ids[1..] {
        assert!(export.contains(&format!("\"to\":\"{}\"", ids[0])) || export.contains(ids[0]));
        let read = server.ok(&["get", child]);
        assert_eq!(read["memories"][0]["derived_from"][0]["id"], ids[0]);
    }
}

#[test]
fn failure_rolls_back_derived_work() {
    let server = TestServer::new();
    commitments(&server);
    let before = server.ok(&["events"])["next_since"].to_string();
    let output = batch(
        &server,
        json!({"scope":"personal","writes":[
            {"as":"meeting","kind":"event","text":"A meeting","idempotency_key":"k1"},
            {"type":"commitment","text":"Do it.","idempotency_key":"k2","evidence":["$meeting"],
             "fields":{"responsible":"person:me","beneficiary":"person:alex"}},
            {"text":"Last item cites nothing known","evidence":["$nowhere"]}]}),
    );
    let error = fault(&output, 1, "invalid_argument");
    assert_eq!(error["details"]["index"], 2, "{error}");
    // No item, mention, entity, idempotency key or event survives.
    assert_eq!(
        server.ok(&["events", "--since", &before])["events"],
        json!([])
    );
    assert_eq!(server.ok(&["stats"])["total"], 0);
    assert_eq!(server.ok(&["entity", "list"])["entities"], json!([]));
    let again = server.ok(&["write", "--key", "k1", "A meeting"]);
    assert_eq!(again["created"], true);
}

#[cfg(feature = "lua")]
#[test]
fn lua_only_publishes_events_after_commit() {
    let home = support::server::TestHome::new();
    std::fs::write(home.path().join("config.toml"), "[lua]\nenabled = true\n").unwrap();
    let server = TestServer::start(home, &[], &[]);
    let path = server.home.path().join("script.lua");
    std::fs::write(&path, "local a=memi.write({text='first'}); local b=memi.write({text='second'}); return memi.link({from=b.memory.id,to=a.memory.id,relation='elaborates'}).changed").unwrap();
    let eval = |mode| {
        server.ok(&[
            "--scope",
            "global",
            "lua",
            "eval",
            mode,
            "--in",
            path.to_str().unwrap(),
        ])
    };
    assert_eq!(eval("--dry-run")["value"], true);
    assert_eq!(server.ok(&["events"])["events"], json!([]));
    assert_eq!(eval("--write")["value"], true);
    let events = server.ok(&["events"]);
    let kinds = events["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|event| event["kind"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(kinds, ["memory.created", "memory.created", "link.added"]);
    assert!(!events.to_string().contains("first"));
}

#[test]
fn local_view_events_are_content_free_and_follow_scope_policy() {
    let home = support::server::TestHome::new();
    fs::write(home.path().join("config.toml"), "[lua]\nenabled = true\n").unwrap();
    let server = TestServer::start(home.clone(), &[], &[]);
    for scope in ["work", "secret"] {
        server.ok(&["write", "--scope", scope, "--kind", "fact", "A fact"]);
    }
    let since = server.ok(&["events"])["next_since"].to_string();
    for scope in ["work", "secret"] {
        let file = server.home.path().join(format!("{scope}.json"));
        fs::write(
            &file,
            json!({"name":"hidden-plan","description":"Sensitive wording about Alex",
                "query":{"kind":"fact","topics":["merger"]}})
            .to_string(),
        )
        .unwrap();
        server.ok(&["saved", "add", file.to_str().unwrap(), "--scope", scope]);
    }
    server.ok(&[
        "saved",
        "remove",
        "--scope",
        "work",
        "local.hidden-plan",
        "--expected-version",
        "1",
    ]);
    if cfg!(feature = "lua") {
        let file = server.home.path().join("op.lua");
        fs::write(&file, "return {type='operation',name='check',description='Sensitive operation',run=function() return 'private source' end}").unwrap();
        for scope in ["work", "secret"] {
            server.ok(&["saved", "add", file.to_str().unwrap(), "--scope", scope]);
        }
    }
    let events = server.ok(&["events", "--since", &since])["events"].clone();
    for event in events
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["kind"] == "operation.changed")
    {
        assert_eq!(
            event["data"],
            json!({"name":"local.check","version":1,"action":"save"})
        );
    }
    assert_eq!(
        events
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e["kind"] == "operation.changed")
            .count(),
        if cfg!(feature = "lua") { 2 } else { 0 }
    );
    let views: Vec<&Value> = events
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["kind"] == "view.changed")
        .collect();
    assert_eq!(views.len(), 3, "{events}");
    assert_eq!(views[0]["data"]["name"], "local.hidden-plan");
    assert_eq!(views[0]["data"]["version"], 1);
    assert_eq!(views[0]["data"]["action"], "save");
    assert_eq!(views[2]["data"]["action"], "remove");
    let text = serde_json::to_string(&events).unwrap();
    assert!(
        !text.contains("Sensitive") && !text.contains("merger") && !text.contains("private source"),
        "{text}"
    );
    drop(server);
    let restricted = TestServer::start(home, &["--allow-scope", "work"], &[]);
    let seen = restricted.ok(&["events", "--since", &since])["events"].to_string();
    assert!(seen.contains("view.changed"), "{seen}");
    assert_eq!(seen.contains("operation.changed"), cfg!(feature = "lua"));
    assert!(!seen.contains("secret"), "{seen}");
}
