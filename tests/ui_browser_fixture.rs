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
    let mut args = vec!["write", "--scope", scope, "--kind", kind, text];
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
        if !spread {
            // The Recall playground needs a genuinely positive semantic match.
            behavior.vectors.insert(
                "task: search result | query: replica switchover".into(),
                vector.clone(),
            );
        }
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
        "write",
        "--supersede",
        &old,
        "The database on-call owns replica promotion",
    ]));
    let current = id(&server.ok(&[
        "write",
        "--supersede",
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
    let listed = server.ok(&["query", "--scope", SCOPE, "--managed-source", "runbooks"]);
    let managed = listed["items"][0]["id"].as_str().unwrap();
    fs::write(
        &runbook,
        format!("{RUNBOOK}\nVerify that replication lag is below 30 seconds.\n"),
    )
    .unwrap();
    assert_eq!(server.ok(&sync)["updated"], 1);
    server.ok(&["maintenance", "used", managed]);
    server.ok(&["get", managed]);
    server.ok(&["maintenance", "consolidate", "--source", managed, "--source", &current, "--summary",
        "Replica promotion requires approval and a lag check", "--insight",
        "Ask the incident lead to approve promotion after draining writes and checking replication lag."]);
    let listed = server.ok(&["query", "--scope", SCOPE, "--limit", "100"]);
    for memory in listed["items"].as_array().unwrap() {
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
            "query",
            "--scope",
            SCOPE,
            "--has-near-duplicates",
            "--limit",
            "100"
        ])["items"]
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
        server.ok(&["maintenance", "invalidate", id, "--reason", "fixture"]);
    }
    let old = made[12].clone();
    server.ok(&[
        "write",
        "--supersede",
        &old,
        "certificate vault rotation guidance updated",
    ]);
    let deadline = Instant::now() + Duration::from_secs(30);
    while server.ok(&["embeddings", "status"])["pending"] != 0 {
        assert!(Instant::now() < deadline, "map seed did not embed");
        thread::sleep(Duration::from_millis(40));
    }
}

/// Label data set (`MEMI_UI_FIXTURE_LABELS`, on top of the map data): 3 broad topics of 2 sub-topics, 30
/// memories each (design D11). A memory's text has words of its topic and of its sub-topic, two topics
/// and one entity of a core type. The vectors are fixed here, not hashed from the words: a memory sits at
/// a point of the plane of the first two basis axes around a large constant on a third axis, so the
/// first two PCA components show 3 regions of 2 blobs wherever the words fall. Opt-in, because the
/// other views count the base seed.
fn seed_labels(server: &TestServer, fake: &FakeEmbedder) {
    // (scope, entity, region words, sub-topic words, centre, offset of the two blobs from the centre; the offset
    // of an outer region is not along its radius: normalizing the vector would squeeze that)
    type Region = (
        &'static str,
        &'static str,
        [&'static str; 3],
        [[&'static str; 2]; 2],
        [f32; 2],
        [f32; 2],
    );
    let regions: [Region; 3] = [
        (
            "fleet:node1",
            "host:node1",
            ["harbor", "vessel", "mooring"],
            [["tide", "crane"], ["berth", "pilot"]],
            [-2.8, 0.8],
            [LABEL_OFFSET, LABEL_OFFSET],
        ),
        (
            "work:acme",
            "org:acme",
            ["orchard", "harvest", "cider"],
            [["pruning", "grafting"], ["pollination", "hive"]],
            [2.4, 2.0],
            [-0.16, 0.19],
        ),
        (
            "project:demo",
            "project:demo",
            ["foundry", "alloy", "casting"],
            [["furnace", "crucible"], ["mould", "sand"]],
            [0.4, -2.8],
            [LABEL_OFFSET, LABEL_OFFSET],
        ),
    ];
    let mut random = Lcg(7);
    let mut made = Vec::new();
    for (scope, entity, words, subs, centre, offset) in regions {
        for (s, sub) in subs.iter().enumerate() {
            let sign = if s == 0 { 1.0 } else { -1.0 };
            for n in 0..30 {
                let text = format!(
                    "{} {} {} {} number {}",
                    words[n % 3],
                    words[(n / 3 + 1) % 3],
                    sub[0],
                    sub[1],
                    n
                );
                let mut vector: Vec<f32> = (0..768)
                    .map(|_| (random.next() as f32 - 0.5) * LABEL_NOISE)
                    .collect();
                let spread = |random: &mut Lcg| (random.next() as f32 - 0.5) * LABEL_SPREAD;
                vector[0] += centre[0] + sign * offset[0] + spread(&mut random);
                vector[1] += centre[1] + sign * offset[1] + spread(&mut random);
                vector[2] += LABEL_CONSTANT;
                fake.configure(|behavior| {
                    behavior
                        .vectors
                        .insert(format!("title: none | text: {text}"), vector);
                });
                made.push(remember(
                    server,
                    scope,
                    "fact",
                    &text,
                    &["--topic", words[0], "--topic", sub[0], "--entity", entity],
                ));
            }
        }
    }
    let deadline = Instant::now() + Duration::from_secs(60);
    while server.ok(&["embeddings", "status"])["pending"] != 0 {
        assert!(Instant::now() < deadline, "label seed did not embed");
        thread::sleep(Duration::from_millis(40));
    }
    assert_eq!(made.len(), 180);
}

/// Label data set geometry: the constant on the third axis, the offset of each sub-blob from its
/// region centre on both axes, the spread of a blob, and the noise on every axis.
const LABEL_CONSTANT: f32 = 0.5;
const LABEL_OFFSET: f32 = 0.25;
const LABEL_SPREAD: f32 = 0.2;
const LABEL_NOISE: f32 = 0.02;

/// Deterministic pseudo-random numbers for the rework data set (the LCG of the UX audit's generator).
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> f64 {
        self.0 = (self.0 * 1_103_515_245 + 12_345) % 2_147_483_648;
        self.0 as f64 / 2_147_483_648.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() * n as f64) as usize % n
    }
    fn pick<'a>(&mut self, items: &[&'a str]) -> &'a str {
        items[self.below(items.len())]
    }
}

/// Public IDs of the hand-made records the rework specs open by ID.
const REWORK_HERO: &str = "01940000-0000-7000-8000-00000000a001";
const REWORK_MISSING: &str = "01940000-0000-7000-8000-0000000fffff";

type Domain = (
    &'static str,
    usize,
    &'static [&'static str],
    &'static [&'static str],
    &'static [&'static str],
);

const DOMAINS: [Domain; 16] = [
    (
        "global",
        14,
        &[
            "prefer", "concise", "answers", "british", "spelling", "commits", "review", "tests",
            "rust", "clippy", "timezone", "berlin",
        ],
        &["alex"],
        &["style", "workflow"],
    ),
    (
        "webapp",
        10,
        &[
            "webapp", "frontend", "routes", "forms", "login", "log", "api", "cache", "report",
            "assets", "bundle",
        ],
        &["frontend", "api"],
        &["frontend", "api"],
    ),
    (
        "fleet",
        18,
        &[
            "fleet",
            "hosts",
            "deploy",
            "colmena",
            "tailscale",
            "wireguard",
            "secrets",
            "agenix",
            "rollout",
            "flake",
            "inputs",
            "nixpkgs",
        ],
        &["colmena", "tailscale"],
        &["deploy", "network"],
    ),
    (
        "fleet:node3",
        22,
        &[
            "node3",
            "storage",
            "zfs",
            "pool",
            "scrub",
            "restic",
            "backup",
            "nightly",
            "snapshots",
            "retention",
            "disk",
        ],
        &["node3", "restic", "zfs"],
        &["backup", "storage"],
    ),
    (
        "fleet:node1",
        14,
        &[
            "node1",
            "photos",
            "immich",
            "gallery",
            "thumbnails",
            "transcode",
            "library",
            "upload",
            "album",
        ],
        &["node1", "immich"],
        &["media"],
    ),
    (
        "fleet:rig6",
        20,
        &[
            "rig6",
            "gpu",
            "llama",
            "inference",
            "vram",
            "cuda",
            "embedding",
            "server",
            "model",
            "quantized",
            "gguf",
            "batch",
        ],
        &["rig6", "llama.cpp"],
        &["inference", "gpu"],
    ),
    (
        "fleet:node2",
        12,
        &[
            "node2", "router", "firewall", "nftables", "dns", "unbound", "dhcp", "vlan", "uplink",
            "ipv6",
        ],
        &["node2", "unbound"],
        &["network"],
    ),
    (
        "fleet:node5",
        24,
        &[
            "node5",
            "module",
            "option",
            "systemd",
            "unit",
            "overlay",
            "garbage",
            "generation",
            "boot",
            "kernel",
            "rebuild",
        ],
        &["node5", "systemd"],
        &["os"],
    ),
    (
        "fleet:node4",
        9,
        &[
            "node4",
            "raspberry",
            "sensor",
            "mqtt",
            "assistant",
            "temperature",
            "zigbee",
            "card",
            "readonly",
        ],
        &["node4", "mqtt"],
        &["iot"],
    ),
    (
        "project:memi",
        40,
        &[
            "memi",
            "memory",
            "recall",
            "sqlite",
            "fts5",
            "vec",
            "embedding",
            "queue",
            "scope",
            "mcp",
            "map",
            "pca",
            "umap",
        ],
        &["memi", "sqlite"],
        &["design", "retrieval"],
    ),
    (
        "project:runner",
        22,
        &[
            "runner",
            "agent",
            "orchestrator",
            "worktree",
            "review",
            "coder",
            "session",
            "budget",
            "handoff",
            "prompt",
        ],
        &["runner"],
        &["agents"],
    ),
    (
        "project:website",
        10,
        &[
            "site",
            "astro",
            "static",
            "pages",
            "css",
            "fonts",
            "cloudflare",
            "build",
            "markdown",
        ],
        &["astro", "cloudflare"],
        &["web"],
    ),
    (
        "project:dotfiles",
        16,
        &[
            "dotfiles", "zsh", "neovim", "lua", "keymap", "tmux", "ghostty", "theme", "plugin",
            "lsp",
        ],
        &["neovim", "zsh"],
        &["editor", "shell"],
    ),
    (
        "project:homelab",
        12,
        &[
            "homelab",
            "grafana",
            "prometheus",
            "alerts",
            "dashboard",
            "loki",
            "logs",
            "exporter",
            "uptime",
        ],
        &["grafana", "prometheus"],
        &["monitoring"],
    ),
    (
        "project:blog",
        6,
        &[
            "blog", "post", "draft", "outline", "publish", "rss", "readers", "series", "tutorial",
        ],
        &["blog"],
        &["writing"],
    ),
    (
        "project:openspec",
        8,
        &[
            "openspec",
            "proposal",
            "design",
            "tasks",
            "deviations",
            "requirement",
            "scenario",
            "validate",
        ],
        &["openspec"],
        &["process"],
    ),
];
const FILLER: [&str; 18] = [
    "because", "after", "when", "then", "always", "usually", "keep", "check", "and", "with", "for",
    "every", "week", "config", "change", "issue", "fixed", "later",
];
const KINDS: [&str; 7] = [
    "note",
    "note",
    "fact",
    "fact",
    "preference",
    "procedure",
    "event",
];

/// The fixture's entity words as core-typed entities, as import requires (design D8).
fn typed(entity: &str) -> String {
    let ty = match entity {
        "alex" => "person",
        "node1" | "node2" | "node3" | "node4" | "node5" | "rig6" | "runner" => "host",
        _ => "project",
    };
    format!("{ty}:{entity}")
}

fn domain(scope: &str) -> Domain {
    *DOMAINS.iter().find(|d| d.0 == scope).unwrap_or(&DOMAINS[2])
}

/// Builds the rework export: memories and links as `memi import` JSONL records.
struct Rework {
    rng: Lcg,
    counter: u64,
    day: f64,
    memories: Vec<Value>,
    links: Vec<Value>,
    by_scope: std::collections::BTreeMap<&'static str, Vec<usize>>,
}

impl Rework {
    fn stamp(&mut self, offset: f64) -> String {
        let seconds = (offset * 86_400.0) as i64 + (self.rng.next() * 86_400.0) as i64;
        (chrono::DateTime::parse_from_rfc3339("2026-08-01T08:00:00Z").unwrap()
            + chrono::Duration::seconds(seconds))
        .to_utc()
        .format("%Y-%m-%dT%H:%M:%SZ")
        .to_string()
    }

    fn sentence(&mut self, words: &[&str], n: usize) -> String {
        let text: Vec<&str> = (0..n)
            .map(|_| {
                if self.rng.next() < 0.6 {
                    self.rng.pick(words)
                } else {
                    self.rng.pick(&FILLER)
                }
            })
            .collect();
        let text = text.join(" ");
        format!("{}{}.", text[..1].to_uppercase(), &text[1..])
    }

    fn memory(&mut self, scope: &'static str, extra: Value) -> usize {
        let (_, _, words, entities, topics) = domain(scope);
        self.counter += 1;
        let created = self.stamp(self.day);
        self.day = (self.day + self.rng.next() * 0.9) % 95.0;
        let r = self.rng.next();
        let count = if r < 0.35 {
            1
        } else if r < 0.75 {
            3
        } else if r < 0.93 {
            7
        } else {
            14
        };
        let parts: Vec<String> = (0..count)
            .map(|_| {
                let n = 6 + self.rng.below(10);
                self.sentence(words, n)
            })
            .collect();
        let text = if count >= 7 {
            format!("{}\n\n{}", parts[..3].join(" "), parts[3..].join(" "))
        } else {
            parts.join(" ")
        };
        let mut m = serde_json::json!({
            "type": "memory", "id": format!("01940000-0000-7000-8000-{:012x}", self.counter), "scope": scope,
            "kind": self.rng.pick(&KINDS), "text": text, "created_at": created,
            "importance": (self.rng.next() * 100.0).round() / 100.0,
            "topics": [topics[self.rng.below(topics.len())]],
            "entities": entities[..self.rng.below(entities.len() + 1)].iter().map(|e| typed(e)).collect::<Vec<_>>(),
        });
        if self.rng.next() < 0.25 {
            m["metadata"] = serde_json::json!({
                "original_path": format!("notes/{}/{}-{}.md", scope.replace(':', "/"), words[0], 10 + self.rng.below(90)),
                "imported_from": "obsidian",
            });
        } else if self.rng.next() < 0.1 {
            let ticket = format!("OPS-{}", 100 + self.rng.below(900));
            m["metadata"] = serde_json::json!({"ticket": ticket, "author": "alex", "reviewed": self.rng.next() < 0.5});
        }
        if self.rng.next() < 0.08 {
            m["pinned"] = true.into();
        }
        if self.rng.next() < 0.45 {
            let (a, u, c) = (self.rng.below(12), self.rng.below(6), self.rng.below(20));
            let accessed = (a > 0).then(|| self.stamp(120.0));
            let used = (u > 0).then(|| self.stamp(121.0));
            let recalled = (c > 0).then(|| self.stamp(122.0));
            m["usage"] = serde_json::json!({
                "access_count": a, "use_count": u, "recall_count": c,
                "last_accessed_at": accessed, "last_used_at": used, "last_recalled_at": recalled,
            });
        }
        if self.rng.next() < 0.5 {
            m["consolidated_at"] = self.stamp(123.0).into();
        }
        if self.rng.next() < 0.15 {
            let summary = self.sentence(words, 6);
            m["summary"] = summary.chars().take(80).collect::<String>().into();
        }
        for (key, value) in extra.as_object().unwrap() {
            m[key] = value.clone();
        }
        self.memories.push(m);
        let index = self.memories.len() - 1;
        self.by_scope.entry(scope).or_default().push(index);
        index
    }

    fn id(&self, index: usize) -> String {
        self.memories[index]["id"].as_str().unwrap().to_owned()
    }

    fn link(&mut self, from: String, to: String, relation: &str) {
        self.links.push(serde_json::json!({"type": "relation", "from": {"memory": from}, "to": {"memory": to}, "relation": relation, "created_at": "2026-11-20T10:00:00Z"}));
    }

    fn link_index(&mut self, from: usize, to: usize, relation: &str) {
        self.link(self.id(from), self.id(to), relation);
    }

    /// Live, unpinned, non-insight records of a scope, in creation order.
    fn plain(&self, scope: &str) -> Vec<usize> {
        self.by_scope[scope]
            .iter()
            .copied()
            .filter(|&i| {
                let m = &self.memories[i];
                m.get("state").is_none() && m["pinned"] != true && m["kind"] != "insight"
            })
            .collect()
    }

    fn set(&mut self, index: usize, fields: Value) {
        for (key, value) in fields.as_object().unwrap() {
            self.memories[index][key] = value.clone();
        }
    }
}

/// Public IDs of the Graph data set's centres (`seed_graph`).
const GRAPH_CAPPED: &str = "01940000-0000-7000-8000-0000000000d8";
const GRAPH_SMALL: &str = "01940000-0000-7000-8000-0000000000e9";

/// Graph data set (`MEMI_UI_FIXTURE_GRAPH`, on top of the rework data set): only links between
/// existing records, so no memory, scope, near-duplicate or embedding count changes.
/// - `GRAPH_CAPPED` in `project:dotfiles` `depends_on` 12 records, each `depends_on` 3 more in other
///   scopes: 49 memories within two hops, more than the Graph's 40.
/// - `GRAPH_SMALL` in `project:homelab`: 3 `depends_on` neighbours, two of them `monitors` one more
///   each, and one `runs_on` link to `fleet:node1` (cross-scope): 7 memories within two hops.
fn seed_graph(g: &mut Rework) {
    let dotfiles = g.plain("project:dotfiles");
    assert!(
        dotfiles.len() >= 13,
        "dotfiles has {} plain records",
        dotfiles.len()
    );
    let outer: Vec<usize> = [
        "webapp",
        "project:website",
        "project:openspec",
        "fleet:node4",
        "project:blog",
        "fleet:node2",
    ]
    .iter()
    .flat_map(|scope| g.plain(scope))
    .collect();
    assert!(outer.len() >= 36, "only {} outer records", outer.len());
    let hub = dotfiles[0];
    assert_eq!(g.id(hub), GRAPH_CAPPED);
    for (n, &near) in dotfiles[1..13].iter().enumerate() {
        g.link_index(hub, near, "depends_on");
        for &far in &outer[n * 3..n * 3 + 3] {
            g.link_index(near, far, "depends_on");
        }
    }
    let homelab = g.plain("project:homelab");
    let node1 = g.plain("fleet:node1");
    assert_eq!(g.id(homelab[0]), GRAPH_SMALL);
    for n in 1..4 {
        g.link_index(homelab[0], homelab[n], "depends_on");
    }
    g.link_index(homelab[1], homelab[4], "monitors");
    g.link_index(homelab[2], homelab[5], "monitors");
    g.link_index(homelab[3], node1[0], "runs_on");
    // The two counted centres name no things, so their node and edge counts stay memory-only.
    g.set(hub, serde_json::json!({"entities": []}));
    g.set(homelab[0], serde_json::json!({"entities": []}));

    // Things (design D20): a memory mentioning `person:alex` and `host:node1`, `about` Alex and
    // `related` to another memory; and a memory mentioning `pr:demo#1` that a session `worked_on` as
    // operator.
    let node5 = g.plain("fleet:node5");
    let [things, other, worked] = [
        node5[node5.len() - 3],
        node5[node5.len() - 2],
        node5[node5.len() - 1],
    ];
    g.set(
        things,
        serde_json::json!({"text": "Things probe: Alex checked node1 before the upgrade.",
        "summary": "Things probe: Alex checked node1", "entities": ["person:alex", "host:node1"]}),
    );
    g.link_index(things, other, "related");
    let from = g.id(things);
    g.links.push(serde_json::json!({"type": "relation", "from": {"memory": from}, "to": {"entity": "person:alex"},
        "relation": "about", "created_at": "2026-11-20T10:00:00Z"}));
    g.set(
        worked,
        serde_json::json!({"text": "Release probe: the demo pull request was merged after review.",
        "summary": "Release probe: demo pull request merged", "entities": ["pr:demo#1"]}),
    );
    let to = g.id(worked);
    g.links.push(serde_json::json!({"type": "relation", "from": {"entity": GRAPH_SESSION}, "to": {"memory": to},
        "relation": "worked_on", "role": "operator", "since": "2026-11-01", "created_at": "2026-11-20T10:00:00Z"}));
}

/// The session that worked on the release probe of the Graph data set.
const GRAPH_SESSION: &str = "session:01abcdef-0000-4000-8000-000000000001";

/// Rework data set (`MEMI_UI_FIXTURE_REWORK`): 304 imported memories in 20 scopes with
/// `fleet:` and `project:` groups and bare scopes, an empty scope, two forgotten-only scopes
/// superseded into `fleet:*`, two listed scopes without live memories (`project:legacy`
/// superseded, `inbox` expired), supersede chains, insights with `derived_from`, `split_from` and
/// `depends_on` links, near-duplicate pairs, pinned and used records, versions, metadata with an
/// original note path and nested values, a few far outlier points and one failed embedding.
fn seed_rework(server: &TestServer, fake: &FakeEmbedder, graph: bool) {
    let mut g = Rework {
        rng: Lcg(42),
        counter: 0,
        day: 0.0,
        memories: Vec::new(),
        links: Vec::new(),
        by_scope: Default::default(),
    };
    for (scope, count, ..) in DOMAINS {
        for _ in 0..count {
            g.memory(scope, serde_json::json!({}));
        }
    }
    // Supersede chains inside scopes; two of them three records long.
    for scope in [
        "fleet:node3",
        "project:memi",
        "fleet:node5",
        "global",
        "project:runner",
    ] {
        let pool = g.plain(scope);
        let (a, b, c) = (pool[1], pool[4], pool[7]);
        g.set(a, serde_json::json!({"state": "superseded", "status_reason": "superseded by a newer note"}));
        g.link_index(b, a, "supersedes");
        if scope == "project:memi" || scope == "fleet:node3" {
            g.set(
                b,
                serde_json::json!({"state": "superseded", "status_reason": "superseded"}),
            );
            g.link_index(c, b, "supersedes");
        }
    }
    // Two forgotten-only scopes, their records superseded into `fleet:*` and then forgotten.
    for (old_scope, targets) in [
        (
            "project:fleet",
            &[
                "fleet",
                "fleet:node5",
                "fleet:node2",
                "fleet",
                "fleet:node3",
            ][..],
        ),
        (
            "project:gallery",
            &["fleet:node1", "fleet:node1", "fleet:node1", "fleet:node1"][..],
        ),
    ] {
        for &target in targets {
            let old = g.memory(old_scope, serde_json::json!({
                "state": "forgotten", "status_before_forget": "superseded", "status_reason": format!("moved to {target}"),
                "forgotten_at": "2026-11-21T09:00:00Z",
            }));
            let text = format!(
                "{} Moved from {old_scope}.",
                g.memories[old]["text"].as_str().unwrap()
            );
            let new = g.memory(target, serde_json::json!({"text": text}));
            g.link_index(new, old, "supersedes");
        }
    }
    // Other lifecycle states.
    for scope in ["project:dotfiles", "fleet:node4", "project:blog"] {
        let i = g.by_scope[scope][2];
        g.set(i, serde_json::json!({"state": "forgotten", "status_before_forget": "live", "forgotten_at": "2026-11-21T09:00:00Z"}));
    }
    let i = g.by_scope["fleet:node2"][3];
    g.set(i, serde_json::json!({"state": "invalidated", "invalidated_at": "2026-11-19T12:00:00Z", "status_reason": "uplink changed"}));
    let i = g.by_scope["project:runner"][0];
    g.set(
        i,
        serde_json::json!({"state": "expired", "expires_at": "2026-10-20T00:00:00Z"}),
    );
    let i = g.by_scope["project:homelab"][0];
    g.set(i, serde_json::json!({"state": "inactive"}));
    // Insights derived from three live records each.
    for scope in ["fleet:node3", "project:runner", "fleet"] {
        let sources: Vec<usize> = g.plain(scope).into_iter().skip(10).take(3).collect();
        let text = sources
            .iter()
            .map(|&i| {
                g.memories[i]["text"]
                    .as_str()
                    .unwrap()
                    .split('.')
                    .next()
                    .unwrap()
                    .to_owned()
            })
            .collect::<Vec<_>>()
            .join("; ");
        let insight = g.memory(scope, serde_json::json!({"kind": "insight", "text": format!("Insight: {text}."), "importance": 0.8}));
        for source in sources {
            g.link_index(insight, source, "derived_from");
        }
    }
    // Custom relations: split_from and depends_on.
    for scope in ["project:memi", "fleet:node5"] {
        let pool: Vec<usize> = g.plain(scope).into_iter().skip(12).take(3).collect();
        g.link_index(pool[1], pool[0], "split_from");
        g.link_index(pool[2], pool[0], "split_from");
    }
    let (from, to) = (g.by_scope["fleet:node3"][5], g.by_scope["fleet:node5"][5]);
    g.link_index(from, to, "depends_on");
    // Near-duplicate pairs: one word of 28 differs.
    for scope in [
        "project:memi",
        "fleet:node5",
        "fleet:node3",
        "project:runner",
    ] {
        let words = domain(scope).2;
        for _ in 0..2 {
            let mut text: Vec<String> = (0..28)
                .map(|i| {
                    if i % 3 == 0 {
                        g.rng.pick(words).to_owned()
                    } else {
                        format!("{}_{i}", g.rng.pick(words))
                    }
                })
                .collect();
            let first = format!("{}.", text.join(" "));
            text[5] = "differs".into();
            let second = format!("{}.", text.join(" "));
            g.memory(scope, serde_json::json!({"text": first}));
            g.memory(scope, serde_json::json!({"text": second}));
        }
    }
    // One insight in project:memi derived from seven records and one purged source, for long groups.
    let pool: Vec<usize> = g
        .plain("project:memi")
        .into_iter()
        .skip(16)
        .take(7)
        .collect();
    let big = g.memory("project:memi", serde_json::json!({
        "kind": "insight", "summary": "Recall tuning lessons from the first month", "importance": 0.75,
        "text": "Recall tuning lessons from the first month: keep keyword and semantic ranks separate, fuse with RRF, and weight importance and activation lightly.",
    }));
    for source in pool {
        g.link_index(big, source, "derived_from");
    }
    g.link(g.id(big), REWORK_MISSING.to_owned(), "derived_from");

    // The record the detail specs open: a pinned imported insight with a defaulted summary, nested
    // metadata, lineage of every kind and one near-duplicate, all in fleet:rig6.
    let hero_text = "Rig6 GPU driver pinned to 550 after the CUDA regression in the 560 series. Llama.cpp crashed on model load with the 560 driver; keep the pin until the regression is fixed upstream and test again with the quantized gguf models and the embedding server batch size.";
    let fixed = |id: &str, scope: &str, kind: &str, text: &str, extra: Value| {
        let mut m = serde_json::json!({"type": "memory", "id": id, "scope": scope, "kind": kind, "text": text, "created_at": "2026-10-02T09:30:00Z", "importance": 0.6});
        for (key, value) in extra.as_object().unwrap() {
            m[key] = value.clone();
        }
        m
    };
    let rig6 = |n: u32| format!("01940000-0000-7000-8000-00000000a{n:03}");
    g.memories.extend([
        fixed(&rig6(2), "fleet:rig6", "fact", "Rig6 uses the 560 driver from unstable for CUDA 12.4 support.", serde_json::json!({
            "state": "superseded", "status_reason": "replaced by the pinned 550 driver", "created_at": "2026-09-12T08:00:00Z"})),
        fixed(&rig6(3), "fleet:rig6", "event", "Llama.cpp crashed on model load with the 560 driver on rig6.", serde_json::json!({"consolidated_at": "2026-11-02T10:00:00Z"})),
        fixed(&rig6(4), "fleet:rig6", "fact", "The CUDA regression in the 560 series is tracked upstream; 550 is the last good driver.", serde_json::json!({"consolidated_at": "2026-11-02T10:00:00Z"})),
        fixed(&rig6(5), "fleet:rig6", "note", "Quantized gguf models run fine on rig6 with the 550 driver and 8k context.", serde_json::json!({"consolidated_at": "2026-11-02T10:00:00Z"})),
        fixed(&rig6(6), "fleet:rig6", "note", "Rig6 host notes, part 1: GPU, driver and inference server setup.", serde_json::json!({"summary": "Rig6 host notes, part 1"})),
        fixed(REWORK_HERO, "fleet:rig6", "insight", hero_text, serde_json::json!({
            "pinned": true, "importance": 0.8, "source": "import", "topics": ["gpu", "inference"], "entities": [typed("rig6"), typed("llama.cpp")],
            "created_at": "2026-10-20T09:30:00Z",
            "metadata": {"original_path": "notes/fleet/rig6/rig6-53.md", "imported_from": "obsidian", "tags": ["#gpu", "#cuda"],
                "review": {"by": "alex", "checked": "2026-11-20", "hosts": ["rig6"]}, "attempts": 3},
            "usage": {"access_count": 7, "use_count": 3, "recall_count": 12, "last_accessed_at": "2026-11-28T10:00:00Z",
                "last_used_at": "2026-11-27T10:00:00Z", "last_recalled_at": "2026-11-29T10:00:00Z"},
        })),
        fixed(&rig6(7), "fleet:rig6", "note", &hero_text.replace("test again", "retest"), serde_json::json!({"created_at": "2026-10-25T09:30:00Z"})),
        fixed(&rig6(8), "fleet:rig6", "insight", "Insight: GPU hosts keep a known-good driver pinned and re-test inference after each driver release.", serde_json::json!({"importance": 0.7})),
        fixed(&rig6(9), "project:memi", "note", "The memi embedding endpoint runs on rig6 and depends on its pinned driver.", serde_json::json!({})),
    ]);
    // Two listed scopes without live memories (the picker and Overview fold them): one in the
    // `project:` group with superseded records, one bare scope with expired records.
    let zero = |n: u32| format!("01940000-0000-7000-8000-00000000b{n:03}");
    g.memories.extend([
        fixed(
            &zero(1),
            "project:legacy",
            "note",
            "Legacy deploy script copied the store by hand before each release.",
            serde_json::json!({
            "state": "superseded", "status_reason": "replaced by the release checklist"}),
        ),
        fixed(
            &zero(2),
            "project:legacy",
            "procedure",
            "Legacy release steps: tag, build, copy the binary to every host.",
            serde_json::json!({
            "state": "superseded", "status_reason": "replaced by the release checklist"}),
        ),
        fixed(
            &zero(3),
            "project:legacy",
            "fact",
            "The legacy project kept its notes in a single text file.",
            serde_json::json!({
            "state": "superseded", "status_reason": "moved to project:memi"}),
        ),
        fixed(
            &zero(4),
            "inbox",
            "note",
            "Inbox: read the new kernel release notes this week.",
            serde_json::json!({
            "state": "expired", "expires_at": "2026-10-10T00:00:00Z"}),
        ),
        fixed(
            &zero(5),
            "inbox",
            "event",
            "Inbox: the backup disk arrives on Friday.",
            serde_json::json!({
            "state": "expired", "expires_at": "2026-10-12T00:00:00Z"}),
        ),
    ]);
    g.link(REWORK_HERO.into(), rig6(2), "supersedes");
    for n in [3, 4, 5] {
        g.link(REWORK_HERO.into(), rig6(n), "derived_from");
    }
    g.link(REWORK_HERO.into(), rig6(6), "split_from");
    g.link(rig6(8), REWORK_HERO.into(), "derived_from");
    g.link(rig6(9), REWORK_HERO.into(), "depends_on");
    if graph {
        seed_graph(&mut g);
    }

    let scopes = DOMAINS.iter().map(|d| d.0).chain([
        "project:fleet",
        "project:gallery",
        "scratch",
        "project:archive",
        "project:legacy",
        "inbox",
    ]);
    let mut lines = vec![
        serde_json::json!({"type": "header", "format": "memi-export", "version": 4, "schema": 4, "exported_at": "2026-11-30T00:00:00Z"}),
        // The fixture's custom relations, as in an export of a store that defined them.
        serde_json::json!({"type": "package", "version": 1, "created_at": "2026-08-01T00:00:00Z", "definition": {
        "name": "fixture", "description": "Relations of the browser fixture.", "relations": [
            {"name": "monitors", "from": ["memory"], "to": ["memory"], "description": "One memory's subject monitors another's."},
            {"name": "runs_on", "from": ["memory"], "to": ["memory"], "description": "A service runs on a host."},
            {"name": "split_from", "from": ["memory"], "to": ["memory"], "description": "A memory split from a larger one."},
            {"name": "worked_on", "from": ["session", "person"], "to": ["entity", "memory"], "description": "The source worked on the thing, in a role.",
             "roles": ["operator", "worker", "reviewer"]}
        ], "entities": [
            {"name": "pr", "pattern": "^[a-z0-9][a-z0-9._-]*#[0-9]+$", "case": "lower", "description": "Pull request", "examples": ["demo#1"]},
            {"name": "session", "pattern": "^01[0-9a-f]{6}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$", "case": "lower",
             "description": "An agent session ID", "examples": []}
        ]}}),
        serde_json::json!({"type": "binding", "package": "fixture", "pattern": "*", "created_at": "2026-08-01T00:00:00Z"}),
    ];
    lines.extend(scopes.map(|name| serde_json::json!({"type": "scope", "name": name, "created_at": "2026-08-01T00:00:00Z"})));
    lines.extend(g.memories);
    lines.extend(g.links);
    let path = server.home.path().join("rework.jsonl");
    fs::write(
        &path,
        lines
            .iter()
            .map(|line| format!("{line}\n"))
            .collect::<String>(),
    )
    .unwrap();
    server.ok(&["import", "--in", path.to_str().unwrap()]);
    let wait = |what: &str| {
        let deadline = Instant::now() + Duration::from_secs(40);
        while server.ok(&["embeddings", "status"])["pending"] != 0 {
            assert!(Instant::now() < deadline, "{what} did not embed");
            thread::sleep(Duration::from_millis(40));
        }
    };
    wait("rework seed");
    // Two saved versions of the hero record (importance only, so its vector and near-duplicate stay).
    server.ok(&["write", "--id", REWORK_HERO, "--importance", "0.85"]);
    server.ok(&["write", "--id", REWORK_HERO, "--importance", "0.9"]);
    if graph {
        // A curated name, so one thing is labelled by name and the other by key.
        server.ok(&["entity", "set", "person:alex", "--name", "Alex"]);
    }
    // A few far outliers for the Map fit.
    for (n, text) in [
        "Outlier probe one far from every topic",
        "Outlier probe two far from every topic",
        "Outlier probe three far from every topic",
    ]
    .iter()
    .enumerate()
    {
        let mut vector = vec![0.0; 768];
        vector[760 + n] = 1.0;
        vector[767] = 0.6;
        fake.configure(|behavior| {
            behavior
                .vectors
                .insert(format!("title: none | text: {text}"), vector);
        });
        let id = remember(server, "global", "note", text, &[]);
        server.wait_embedding(&id, "embedded");
    }
    // One failed embedding: the endpoint rejects the next request with a non-transient error.
    fake.configure(|behavior| {
        behavior
            .errors
            .push_back((400, "input rejected by the fixture".to_owned()))
    });
    let rejected = remember(
        server,
        "project:memi",
        "note",
        "Embedding probe that the endpoint rejects",
        &[],
    );
    server.wait_embedding(&rejected, "failed");
    wait("rework seed");
}

/// Runs one command written by the browser tests into `<lease dir>/commands/<n>.cmd`.
/// `embedder down|slow|up` changes the fake endpoint; `remember <scope> <text>` makes one change;
/// `replacements` adds a correction, a change and a standalone fact to `project:memi` and returns their IDs;
/// `review` adds an unsupported and a changed-source insight to `project:memi` and returns their IDs;
/// `evidence` seeds scope `evidence:demo` with attributed records, a correction and shared-entity leads;
/// `entity` adds a thing with 48 mentions and one relation in two described scopes and returns their IDs;
/// `briefing` seeds scope `brief:demo` for the Context preview and returns its IDs;
/// `restricted` returns the IDs that `MEMI_UI_FIXTURE_RESTRICTED` seeded (see `restricted`);
/// `structured` applies the starter `commitments` package, binds it to `promises:*` and seeds `promises:demo`
/// (26 open promises to `person:alex`, one waiting, one without a beneficiary, a plain note and a local view)
/// and `promises:other`; returns their IDs;
/// `revise` changes the description of `commitments.by-person` (a new definition revision) and `drop-view` removes
/// `local.waiting`, both for the spec that pages a view while its definition changes;
/// `domain` installs and binds a package after deployment (a new kind, a type with a view and a description
/// holding HTML) and writes one machine twice (capacity 64, then 128); returns the IDs;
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
        "briefing" => briefing(server),
        "structured" => structured(server),
        // The visible IDs the restricted fixture seeded before its restart.
        "restricted" => fs::read_to_string(server.home.path().join("restricted.json")).unwrap(),
        "domain" => install_domain(server),
        "revise" => {
            let package = concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/docs/packages/commitments.json"
            );
            let mut definition: Value =
                serde_json::from_str(&fs::read_to_string(package).unwrap()).unwrap();
            definition["views"]["by-person"]["description"] =
                Value::from("Open promises to this person or agent, earliest due first (revised)");
            let file = server.home.path().join("commitments-revised.json");
            fs::write(&file, definition.to_string()).unwrap();
            server.ok(&["package", "apply", "--in", file.to_str().unwrap()])["version"].to_string()
        }
        "drop-view" => {
            server.ok(&[
                "view",
                "remove",
                "--scope",
                "promises:demo",
                "local.waiting",
                "--expected-version",
                "1",
            ]);
            "removed".to_owned()
        }
        "entity" => entity(server),
        "evidence" => evidence(server),
        "review" => review(server),
        "replacements" => replacements(server),
        "churn" => {
            let count: usize = rest.parse().unwrap();
            assert!(
                count % 2 == 0,
                "churn needs an even count to restore the pin"
            );
            let listed = server.ok(&["query", "--scope", SCOPE, "--text-contains", "audit ledger"]);
            let target = listed["items"][0]["id"].as_str().unwrap().to_owned();
            for step in 0..count {
                server.ok(&[
                    "write",
                    "--id",
                    &target,
                    if step % 2 == 0 { "--unpin" } else { "--pin" },
                ]);
            }
            target
        }
        other => panic!("unknown fixture command {other}"),
    }
}

/// Writes a typed record and returns its ID.
fn typed_record(server: &TestServer, scope: &str, kind: &str, fields: &str, text: &str) -> String {
    id(&server.ok(&[
        "write", "--scope", scope, "--type", kind, "--fields", fields, text,
    ]))
}

/// The starter `commitments` package on `promises:*`, 26 open promises to `person:alex` (the 26th is the one
/// due last), one waiting, one live promise without a beneficiary, a plain note, a local view and one promise
/// to someone else in a second scope. Returns the IDs as JSON.
fn structured(server: &TestServer) -> String {
    const DEMO: &str = "promises:demo";
    let package = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/docs/packages/commitments.json"
    );
    server.ok(&["package", "apply", "--in", package]);
    server.ok(&["package", "bind", "commitments", "promises:*"]);
    let mut open = Vec::new();
    for day in 1..=26 {
        let fields = format!(
            r#"{{"responsible":"person:me","beneficiary":"person:alex","due":"2027-03-{day:02}"}}"#
        );
        open.push(typed_record(
            server,
            DEMO,
            "commitment",
            &fields,
            &format!("Promise number {day:02}"),
        ));
    }
    let waiting = typed_record(
        server,
        DEMO,
        "commitment",
        r#"{"responsible":"person:me","beneficiary":"person:alex","due":"2027-02-01","status":"waiting"}"#,
        "Waiting on the vendor",
    );
    let incomplete = typed_record(
        server,
        DEMO,
        "commitment",
        r#"{"responsible":"person:me"}"#,
        "A promise nobody is owed",
    );
    let note = remember(server, DEMO, "note", "Plain note about promises", &[]);
    let other = typed_record(
        server,
        "promises:other",
        "commitment",
        r#"{"responsible":"person:me","beneficiary":"person:blair","due":"2027-04-01"}"#,
        "Promise to Blair",
    );
    let file = server.home.path().join("waiting.json");
    fs::write(
        &file,
        serde_json::json!({"name":"local.waiting","description":"Promises that wait on someone",
            "query":{"type":"commitment","where":[{"field":"status","op":"eq","value":"waiting"}]},
            "columns":["responsible","status","due"]})
        .to_string(),
    )
    .unwrap();
    server.ok(&[
        "view",
        "save",
        "--scope",
        DEMO,
        "--in",
        file.to_str().unwrap(),
    ]);
    // The data the browser specs rely on: one incomplete record, and the view's order and pages.
    let issues = server.ok(&[
        "query",
        "--scope",
        "promises:*",
        "--validation",
        "incomplete",
    ]);
    assert_eq!(issues["items"].as_array().unwrap().len(), 1, "{issues}");
    let view = server.ok(&[
        "query",
        "--scope",
        DEMO,
        "--view",
        "commitments.by-person",
        "--parameters",
        r#"{"person":"person:alex"}"#,
    ]);
    assert_eq!(view["items"].as_array().unwrap().len(), 20, "{view}");
    assert!(view["next_cursor"].is_string(), "{view}");
    serde_json::json!({
        "scope": DEMO, "open": open, "waiting": waiting, "incomplete": incomplete, "note": note, "other": other,
    })
    .to_string()
}

/// The data of a policy-restricted fixture (`MEMI_UI_FIXTURE_RESTRICTED`), written before the server restarts
/// with `--allow-scope work:* --allow-scope promises:*`: the `structured` data, a local view without display
/// columns in `promises:demo`, and in the hidden scope `secret:vault` a bound package, an incomplete promise, a
/// note and a local view. Returns the visible IDs of `structured`.
fn restricted(server: &TestServer) -> String {
    let visible = structured(server);
    server.ok(&["package", "bind", "commitments", "secret:*"]);
    typed_record(
        server,
        "secret:vault",
        "commitment",
        r#"{"responsible":"person:me"}"#,
        "Vault promise nobody may see",
    );
    remember(
        server,
        "secret:vault",
        "note",
        "Vault codes rotate weekly",
        &[],
    );
    for (scope, name, view) in [
        (
            "promises:demo",
            "local.all-promises",
            serde_json::json!({"name":"local.all-promises","description":"Every promise, as declared",
                "query":{"type":"commitment"}}),
        ),
        (
            "secret:vault",
            "local.vault-plan",
            serde_json::json!({"name":"local.vault-plan","description":"Vault plan wording",
                "query":{"type":"commitment"}}),
        ),
    ] {
        let file = server.home.path().join(format!("{name}.json"));
        fs::write(&file, view.to_string()).unwrap();
        server.ok(&[
            "view",
            "save",
            "--scope",
            scope,
            "--in",
            file.to_str().unwrap(),
        ]);
    }
    visible
}

/// A package installed after the UI was built: a new kind, a `current` type with an entity projection and a
/// view, and descriptions holding HTML that must stay inert. One machine is written at 64 GB, then at 128.
fn install_domain(server: &TestServer) -> String {
    const SCOPE: &str = "machines:demo";
    let file = server.home.path().join("machines.json");
    fs::write(
        &file,
        serde_json::json!({
            "name": "machines",
            "description": "Rack hardware <img src=x onerror=\"document.title='pwned'\"> and <b>bold</b>",
            "kinds": {"hardware": {"description": "A <script>document.title='pwned'</script> piece of hardware"}},
            "types": {"machine": {
                "kind": "hardware", "description": "One record per host, <i>current</i> values only",
                "behavior": "current", "identity": ["host"], "on_match": "patch",
                "fields": {
                    "host": {"type": "entity", "accepts": ["host"], "required": true},
                    "location": {"type": "entity", "accepts": ["place"]},
                    "capacity": {"type": "integer", "description": "Memory in GB"},
                },
                "derive": [{"from": "host", "relation": "located_at", "to": "location"}],
            }},
            "views": {"by-host": {
                "description": "Machines of one host",
                "parameters": {"host": {"type": "entity", "accepts": ["host"]}},
                "query": {"type": "machine", "where": [{"field": "host", "op": "eq", "value": {"param": "host"}}]},
                "columns": ["host", "location", "capacity"],
            }},
        })
        .to_string(),
    )
    .unwrap();
    server.ok(&["package", "apply", "--in", file.to_str().unwrap()]);
    server.ok(&["package", "bind", "machines", "machines:*"]);
    let note = "Rack 9 sits beside the cooling unit";
    let first = typed_record(
        server,
        SCOPE,
        "machine",
        r#"{"host":"host:rig9","location":"place:de/berlin","capacity":64}"#,
        note,
    );
    let second = typed_record(
        server,
        SCOPE,
        "machine",
        r#"{"host":"host:rig9","location":"place:de/berlin","capacity":128}"#,
        note,
    );
    // A `current` type patches the one record, so the earlier capacity is in its history.
    assert_eq!(first, second);
    let record = server.ok(&["get", "--no-touch", &second]);
    assert_eq!(record["memories"][0]["fields"]["capacity"], 128, "{record}");
    assert!(
        !record["memories"][0]["derived_relations"]
            .as_array()
            .unwrap()
            .is_empty(),
        "{record}"
    );
    serde_json::json!({"scope": SCOPE, "first": first, "second": second, "note": note}).to_string()
}

/// Scope `brief:demo` for the Context preview: two short candidates, one oversized candidate and an insight
/// whose source changed after it was derived. Returns their IDs as JSON.
fn briefing(server: &TestServer) -> String {
    const BRIEF: &str = "brief:demo";
    let first = remember(
        server,
        BRIEF,
        "fact",
        "Canary rollout covers five percent of traffic",
        &[],
    );
    let second = remember(
        server,
        BRIEF,
        "fact",
        "Canary rollback needs the previous image tag",
        &[],
    );
    let oversized = remember(
        server,
        BRIEF,
        "fact",
        &format!(
            "Canary checklist {}",
            "with a long stretch of operational detail that no short budget can hold ".repeat(5)
        ),
        &[],
    );
    let source = remember(
        server,
        BRIEF,
        "fact",
        "Canary dashboards show the error rate",
        &[],
    );
    let insight = id(&server.ok(&[
        "maintenance",
        "consolidate",
        "--source",
        &source,
        "--source",
        &first,
        "--summary",
        "Canary releases pause when the error rate climbs",
        "--insight",
        "Pause every canary release while the error rate climbs.",
    ]));
    server.ok(&[
        "write",
        "--id",
        &source,
        "Canary dashboards show the error rate and latency",
    ]);
    for memory in [&first, &second, &oversized, &source, &insight] {
        server.wait_embedding(memory, "embedded");
    }
    serde_json::json!({
        "scope": BRIEF, "first": first, "second": second, "oversized": oversized, "source": source, "insight": insight,
    })
    .to_string()
}

/// Three new records in `project:memi` for the Overview's replacements: a correction, a changed statement
/// and a standalone fact. Returns their IDs, and those they replace, as JSON.
fn replacements(server: &TestServer) -> String {
    const SCOPE: &str = "project:memi";
    let first = remember(
        server,
        SCOPE,
        "fact",
        "The staging gateway listens on port 8080",
        &[],
    );
    let corrected = id(&server.ok(&[
        "write",
        "--supersede",
        &first,
        "The staging gateway listens on port 8443",
        "--change-reason",
        "correction",
    ]));
    let second = remember(
        server,
        SCOPE,
        "fact",
        "Nightly builds run at two in the morning",
        &[],
    );
    let changed = id(&server.ok(&[
        "write",
        "--supersede",
        &second,
        "Nightly builds run at four in the morning",
        "--change-reason",
        "changed",
    ]));
    let standalone = remember(
        server,
        SCOPE,
        "fact",
        "Release notes are published on Fridays",
        &[],
    );
    serde_json::json!({
        "corrected": corrected, "corrected_from": first, "changed": changed, "changed_from": second, "standalone": standalone,
    })
    .to_string()
}

/// Two insights in `project:memi` for the Overview's review row: one whose sources were both invalidated
/// (unsupported) and one whose source changed after the insight was derived. Returns their IDs as JSON.
fn review(server: &TestServer) -> String {
    const SCOPE: &str = "project:memi";
    let mut insight = |label: &str| {
        let one = remember(server, SCOPE, "fact", &format!("{label} source one"), &[]);
        let two = remember(server, SCOPE, "fact", &format!("{label} source two"), &[]);
        let derived = id(&server.ok(&[
            "maintenance",
            "consolidate",
            "--source",
            &one,
            "--source",
            &two,
            "--summary",
            &format!("{label} insight"),
            "--insight",
            &format!("The {label} sources agree."),
        ]));
        (derived, one, two)
    };
    let (unsupported, one, two) = insight("Unsupported");
    server.ok(&[
        "maintenance",
        "invalidate",
        &one,
        &two,
        "--reason",
        "retired",
    ]);
    let (changed, source, _) = insight("Changed");
    server.ok(&["write", "--id", &source, "Changed source one, now edited"]);
    serde_json::json!({"unsupported": unsupported, "changed": changed}).to_string()
}

/// Scope `evidence:demo` for the evidence trail: an attributed fact with references, its correction, an
/// insight derived from the old fact, a bare note, and two facts that share an entity. Returns the IDs as JSON.
fn evidence(server: &TestServer) -> String {
    const SCOPE: &str = "evidence:demo";
    let old = remember(
        server,
        SCOPE,
        "fact",
        "The ingest queue retains messages for 7 days",
        &[
            "--recorded-by",
            "agent:planner",
            "--origin",
            "observed",
            "--observed-at",
            "2026-11-02T10:00:00Z",
            "--references",
            r#"[{"locator":"https://example.invalid/runbook#retention","description":"Runbook retention section"},{"locator":"ticket://OPS-4412"}]"#,
        ],
    );
    let paging = remember(
        server,
        SCOPE,
        "fact",
        "Ingest queue alerts page the platform on-call",
        &[],
    );
    let insight = id(&server.ok(&[
        "maintenance",
        "consolidate",
        "--source",
        &old,
        "--source",
        &paging,
        "--summary",
        "Ingest retention and paging belong together",
        "--insight",
        "Review ingest queue retention together with its paging policy.",
    ]));
    let new = id(&server.ok(&[
        "write",
        "--supersede",
        &old,
        "The ingest queue retains messages for 14 days",
        "--change-reason",
        "correction",
        "--recorded-by",
        "agent:reviewer",
        "--origin",
        "user",
    ]));
    let bare = remember(
        server,
        SCOPE,
        "note",
        "A note with no recorded evidence",
        &[],
    );
    let freeze = remember(
        server,
        SCOPE,
        "fact",
        "Lighthouse deploys need a freeze window",
        &["--entity", "device:lighthouse"],
    );
    let rotation = remember(
        server,
        SCOPE,
        "fact",
        "Pager rotation changes every Monday",
        &["--entity", "device:lighthouse"],
    );
    serde_json::json!({
        "scope": SCOPE, "old": old, "new": new, "paging": paging, "insight": insight, "bare": bare,
        "freeze": freeze, "rotation": rotation,
    })
    .to_string()
}

/// Thing `device:atlas`, mentioned by 45 current facts in `entity:demo` (more than the graph shows), by three
/// events in `entity:ops`, and by one more fact that is also related to it by `about`. Both scopes get a description. Returns the IDs as JSON.
fn entity(server: &TestServer) -> String {
    let mut facts = Vec::new();
    for n in 1..=45 {
        facts.push(remember(
            server,
            "entity:demo",
            "fact",
            &format!("Atlas rack note {n:02}"),
            &["--entity", "device:atlas"],
        ));
    }
    let events: Vec<String> = (1..=3)
        .map(|n| {
            remember(
                server,
                "entity:ops",
                "event",
                &format!("Atlas maintenance window {n}"),
                &["--entity", "device:atlas"],
            )
        })
        .collect();
    let related = remember(
        server,
        "entity:demo",
        "fact",
        "Atlas is tracked by the capacity plan",
        &["--entity", "device:atlas"],
    );
    server.ok(&[
        "link",
        "add",
        &related,
        "device:atlas",
        "--relation",
        "about",
    ]);
    server.ok(&[
        "maintenance",
        "describe-scope",
        "--description",
        "Capacity notes kept by the platform team",
        "entity:demo",
    ]);
    server.ok(&[
        "maintenance",
        "describe-scope",
        "--description",
        "Operations log",
        "entity:ops",
    ]);
    serde_json::json!({
        "key": "device:atlas", "facts": facts, "events": events, "related": related,
    })
    .to_string()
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
    const ARGS: [&str; 6] = ["--ui", "--ui-port", "0", "--mcp", "--mcp-port", "0"];
    let mut server = TestServer::start(home.clone(), &ARGS, &[("MEMI_SCOPE", SCOPE)]);
    let map = env::var_os("MEMI_UI_FIXTURE_MAP").is_some();
    seed(&server, &fake, map);
    if map {
        seed_map(&server);
    }
    if env::var_os("MEMI_UI_FIXTURE_LABELS").is_some() {
        seed_labels(&server, &fake);
    }
    if env::var_os("MEMI_UI_FIXTURE_REWORK").is_some() {
        seed_rework(
            &server,
            &fake,
            env::var_os("MEMI_UI_FIXTURE_GRAPH").is_some(),
        );
    }
    if env::var_os("MEMI_UI_FIXTURE_RESTRICTED").is_some() {
        // Seeded without a policy, then served with one: `secret:vault` exists but is hidden.
        let visible = restricted(&server);
        fs::write(home.path().join("restricted.json"), visible).unwrap();
        drop(server);
        let mut args = ARGS.to_vec();
        args.extend(["--allow-scope", "work:*", "--allow-scope", "promises:*"]);
        server = TestServer::start(home, &args, &[("MEMI_SCOPE", SCOPE)]);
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
