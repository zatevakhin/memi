//! Local browser fixture, invoked explicitly by web/ui/e2e/setup.ts.
#[path = "support/fake_embedder.rs"]
mod fake_embedder;
mod support;

use std::{
    env, fs,
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};

use fake_embedder::FakeEmbedder;
use serde_json::Value;
use support::server::{TestHome, TestServer};

const SCOPE: &str = "work:platform";
const RUNBOOK: &str = "---\ntitle: Database failover\nkind: procedure\nowner: platform-sre\n---\nDrain the write pool before promoting the read replica.\n";

fn remember(server: &TestServer, scope: &str, kind: &str, text: &str, extra: &[&str]) -> String {
    let mut args = vec!["remember", "--scope", scope, "--kind", kind, text];
    args.extend_from_slice(extra);
    id(&server.ok(&args))
}

fn id(result: &Value) -> String {
    result["memory"]["id"].as_str().unwrap().to_owned()
}

fn seed(server: &TestServer, fake: &FakeEmbedder, spread: bool) {
    let sites = [
        "Amsterdam",
        "Ashburn",
        "Atlanta",
        "Boston",
        "Chicago",
        "Dallas",
        "Dublin",
        "Frankfurt",
        "Helsinki",
        "Lisbon",
        "London",
        "Madrid",
        "Miami",
        "Milan",
        "Montreal",
        "Oslo",
        "Paris",
        "Phoenix",
        "Prague",
        "Seattle",
        "Stockholm",
        "Vienna",
    ];
    let tests = sites.map(|site| format!("Replica switchover verified in {site}"));
    let mut vector = vec![0.0; 768];
    vector[0] = 1.0;
    fake.configure(|behavior| {
        for (n, text) in tests.iter().enumerate() {
            let mut vector = vector.clone();
            if spread {
                // Still near duplicates (cosine above 0.99), but a cluster inside the platform topic
                // instead of one stacked point far from every other memory on the Map.
                let topic = fake_embedder::vector("kubernetes scheduler pod cluster node", 768);
                vector = topic.iter().map(|value| value * 0.8).collect();
                vector[0] += 0.6;
                vector[1 + n * 31 % 700] += 0.12;
            }
            behavior
                .vectors
                .insert(format!("title: none | text: {text}"), vector);
        }
    });
    for text in &tests {
        remember(server, SCOPE, "fact", text, &["--pin"]);
    }
    remember(
        server,
        SCOPE,
        "fact",
        "Replica switchover scheduled in Zurich",
        &[],
    );
    remember(
        server,
        SCOPE,
        "note",
        "Replica switchover drill on the calendar",
        &["--pin"],
    );
    remember(
        server,
        SCOPE,
        "fact",
        "The audit ledger retains 90 days of events",
        &["--pin"],
    );
    remember(
        server,
        "oncall/emea",
        "procedure",
        "Notify the incident lead before rotating certificates",
        &[],
    );
    remember(
        server,
        "work:security",
        "event",
        "Redis ACL rotation completed during the Tuesday maintenance window",
        &[],
    );
    let old = remember(
        server,
        SCOPE,
        "note",
        "Failover ownership sits with the storage team",
        &[],
    );
    let middle = id(&server.ok(&[
        "supersede",
        &old,
        "The database on-call owns replica promotion",
    ]));
    let current = id(&server.ok(&[
        "supersede",
        &middle,
        "The incident lead approves replica promotion",
    ]));

    let notes = server.home.path().join("notes");
    fs::create_dir(&notes).unwrap();
    let runbook = notes.join("failover.md");
    fs::write(&runbook, RUNBOOK).unwrap();
    let sync = [
        "sources", "sync", "notes", "--source", "runbooks", "--scope", SCOPE,
    ];
    assert_eq!(server.ok(&sync)["created"], 1);
    let listed = server.ok(&["list", "--scope", SCOPE, "--managed-source", "runbooks"]);
    let managed = listed["memories"][0]["id"].as_str().unwrap();
    fs::write(
        &runbook,
        format!("{RUNBOOK}\nVerify that replication lag is below 30 seconds.\n"),
    )
    .unwrap();
    assert_eq!(server.ok(&sync)["updated"], 1);
    server.ok(&["used", managed]);
    server.ok(&["get", managed]);
    server.ok(&["consolidate", "--source", managed, "--source", &current, "--summary",
        "Replica promotion requires approval and a lag check", "--insight",
        "Ask the incident lead to approve promotion after draining writes and checking replication lag."]);
    let listed = server.ok(&["list", "--scope", SCOPE, "--limit", "100"]);
    for memory in listed["memories"].as_array().unwrap() {
        server.wait_embedding(memory["id"].as_str().unwrap(), "embedded");
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let usage = &server.ok(&["--no-touch", "get", managed])["memories"][0]["usage"];
        if usage["use_count"] == 1 && usage["access_count"] == 1 {
            break;
        }
        assert!(Instant::now() < deadline, "usage did not flush: {usage}");
        thread::sleep(Duration::from_millis(40));
    }
    assert_eq!(
        server.ok(&[
            "list",
            "--scope",
            SCOPE,
            "--has-near-duplicates",
            "--limit",
            "100"
        ])["memories"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|m| m["pinned"] == true
                && m["kind"] == "fact"
                && m["summary"]
                    .as_str()
                    .unwrap()
                    .contains("switchover verified"))
            .count(),
        sites.len()
    );
}

/// Extra memories for the Map: five topics with their own vocabulary, spread over several scopes,
/// kinds and states, so clusters and colours mean something. Opt-in (`MEMI_UI_FIXTURE_MAP`) because
/// the other views count the base seed.
fn seed_map(server: &TestServer) {
    let topics: [(&str, &[&str], [&str; 2]); 5] = [
        (
            "work:platform",
            &[
                "kubernetes",
                "scheduler",
                "node",
                "pod",
                "autoscaler",
                "drain",
                "taint",
                "cluster",
            ],
            ["fact", "procedure"],
        ),
        (
            "work:security",
            &[
                "certificate",
                "rotation",
                "vault",
                "token",
                "audit",
                "policy",
                "secret",
                "expiry",
            ],
            ["procedure", "event"],
        ),
        (
            "work:billing",
            &[
                "invoice",
                "ledger",
                "refund",
                "currency",
                "tax",
                "quota",
                "payment",
                "reconcile",
            ],
            ["fact", "note"],
        ),
        (
            "oncall/emea",
            &[
                "pager",
                "escalation",
                "handover",
                "incident",
                "runbook",
                "severity",
                "rota",
                "ack",
            ],
            ["procedure", "preference"],
        ),
        (
            "global",
            &[
                "style",
                "review",
                "commit",
                "naming",
                "branch",
                "release",
                "changelog",
                "format",
            ],
            ["preference", "note"],
        ),
    ];
    let mut made = Vec::new();
    for (t, (scope, words, kinds)) in topics.iter().enumerate() {
        for n in 0..10 {
            let pick = |k: usize| words[(n * 3 + k * 5 + t) % words.len()];
            let text = format!(
                "{} {} {} guidance {} for {} number {}",
                pick(0),
                pick(1),
                pick(2),
                pick(3),
                pick(4),
                n
            );
            made.push(remember(server, scope, kinds[n % 2], &text, &[]));
        }
    }
    for id in &made[3..6] {
        server.ok(&["invalidate", id, "--reason", "fixture"]);
    }
    let old = made[12].clone();
    server.ok(&[
        "supersede",
        &old,
        "certificate vault rotation guidance updated",
    ]);
    let deadline = Instant::now() + Duration::from_secs(30);
    while server.ok(&["embeddings", "status"])["pending"] != 0 {
        assert!(Instant::now() < deadline, "map seed did not embed");
        thread::sleep(Duration::from_millis(40));
    }
}

/// Runs one command written by the browser tests into `<lease dir>/commands/<n>.cmd`.
/// `embedder down|slow|up` changes the fake endpoint; `remember <scope> <text>` makes one change;
/// `churn <n>` toggles the pin on one memory n times (n changes). The result goes to `<n>.done`.
fn command(server: &TestServer, fake: &FakeEmbedder, line: &str) -> String {
    let (name, rest) = line.trim().split_once(' ').unwrap_or((line.trim(), ""));
    match name {
        "embedder" => {
            fake.configure(|behavior| {
                behavior.errors.clear();
                behavior.latency = Duration::ZERO;
                match rest {
                    "down" => behavior
                        .errors
                        .extend((0..10_000).map(|_| (503, "endpoint down".to_owned()))),
                    "slow" => behavior.latency = Duration::from_secs(5),
                    "up" => {}
                    other => panic!("unknown embedder state {other}"),
                }
            });
            rest.to_owned()
        }
        "remember" => {
            let (scope, text) = rest.split_once(' ').unwrap();
            remember(server, scope, "note", text, &[])
        }
        "churn" => {
            let count: usize = rest.parse().unwrap();
            assert!(
                count % 2 == 0,
                "churn needs an even count to restore the pin"
            );
            let listed = server.ok(&["list", "--scope", SCOPE, "--text-contains", "audit ledger"]);
            let target = listed["memories"][0]["id"].as_str().unwrap().to_owned();
            for step in 0..count {
                server.ok(&[
                    "update",
                    &target,
                    if step % 2 == 0 { "--unpin" } else { "--pin" },
                ]);
            }
            target
        }
        other => panic!("unknown fixture command {other}"),
    }
}

fn serve(server: &TestServer, fake: &FakeEmbedder, lease: &std::path::Path) {
    let commands = lease.parent().unwrap().join("commands");
    let end = Instant::now() + Duration::from_secs(105);
    while lease.is_file() && Instant::now() < end {
        let mut pending: Vec<_> = fs::read_dir(&commands)
            .map(|dir| dir.flatten().map(|entry| entry.path()).collect())
            .unwrap_or_default();
        pending.retain(|path| path.extension().is_some_and(|ext| ext == "cmd"));
        pending.sort();
        for path in pending {
            let line = fs::read_to_string(&path).unwrap();
            let output = command(server, fake, &line);
            fs::write(path.with_extension("done"), output).unwrap();
            fs::remove_file(&path).unwrap();
        }
        thread::sleep(Duration::from_millis(40));
    }
}

fn main() {
    let Some(lease) = env::var_os("MEMI_UI_FIXTURE_LEASE").map(PathBuf::from) else {
        return;
    };
    let fake = FakeEmbedder::start();
    let home = TestHome::new();
    home.embedding_config(&fake.url, "batch_size = 1\n");
    let server = TestServer::start(
        home,
        &["--ui", "--ui-port", "0", "--mcp", "--mcp-port", "0"],
        &[("MEMI_SCOPE", SCOPE)],
    );
    let map = env::var_os("MEMI_UI_FIXTURE_MAP").is_some();
    seed(&server, &fake, map);
    if map {
        seed_map(&server);
    }
    if env::var_os("MEMI_UI_FIXTURE_REINDEX").is_some() {
        fake.configure(|behavior| behavior.latency = Duration::from_secs(2));
        let queued = server.ok(&["embeddings", "reindex"])["queued"]
            .as_u64()
            .unwrap();
        assert!(queued > 1);
        let deadline = Instant::now() + Duration::from_secs(8);
        while server.ok(&["embeddings", "status"])["embedded"] == 0 {
            assert!(Instant::now() < deadline, "re-embedding did not advance");
            thread::sleep(Duration::from_millis(40));
        }
    }
    println!("{}", server.ui_url());
    serve(&server, &fake, &lease);
}
