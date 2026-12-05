mod support;

use support::server::{TestHome, TestServer};

#[path = "support/fake_embedder.rs"]
mod fake_embedder;

#[test]
fn retrieval_documented_examples() {
    let home = TestHome::new();
    let fake = fake_embedder::FakeEmbedder::start();
    home.embedding_config(&fake.url, "");
    let server = TestServer::start(home, &[], &[]);
    let mut script =
        String::from("set -o pipefail\nmemi() { \"$MEMI_BIN\" --deadline 2s \"$@\"; }\n");
    for block in include_str!("../docs/retrieval.md")
        .split("```sh\n")
        .skip(1)
    {
        script.push_str(block.split_once("```").expect("unterminated example").0);
    }
    let output = server.home.run_script(&script);
    assert!(output.status.success(), "{output:?}");
    let results: Vec<serde_json::Value> = std::str::from_utf8(&output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(results.len(), 8);
    assert!(results.iter().all(|result| result["ok"] == true));
    let id = &results[0]["memory"]["id"];
    for recall in &results[1..4] {
        assert_eq!(&recall["results"][0]["id"], id);
    }
    assert_eq!(results[3]["results"][0]["explain"]["semantic"]["rank"], 1);
    assert_eq!(results[5]["embedded"], 1);
    assert_eq!(results[6]["pending"], 0);
    assert_eq!(results[7]["checks"]["endpoint"]["status"], "ok");
}

#[test]
fn records_documented_examples() {
    let server = TestServer::new();
    let doc = include_str!("../docs/records.md");
    let mut script =
        String::from("set -o pipefail\nmemi() { \"$MEMI_BIN\" --deadline 2s \"$@\"; }\n");
    let mut blocks = 0;
    for block in doc.split("```sh\n").skip(1) {
        let (commands, _) = block.split_once("```").expect("unterminated example");
        script.push_str(commands);
        blocks += 1;
    }
    assert!(blocks > 0);
    let output = server.home.run_script(&script);
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let results = String::from_utf8(output.stdout).unwrap();
    for line in results.lines() {
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(line).unwrap()["ok"],
            true
        );
    }
    assert_eq!(server.ok(&["stats", "--scope", "notes:work"])["total"], 3);
}

#[test]
fn event_watcher_documented_example() {
    use std::{fs, os::unix::fs::PermissionsExt};
    let server = TestServer::new();
    // Memories that exist before the watcher starts must not count toward its threshold.
    for i in 0..3 {
        server.ok(&[
            "remember",
            "--scope",
            "myapp",
            &format!("watcher fixture {i}"),
        ]);
    }
    let qmacp = server.home.path().join("qmacp");
    fs::write(
        &qmacp,
        "printf '%s\\n' \"$@\" > \"$MEMI_HOME/qmacp-args\"\nexit 1\n",
    )
    .unwrap();
    fs::set_permissions(&qmacp, fs::Permissions::from_mode(0o700)).unwrap();
    let doc = include_str!("../docs/events.md");
    let (_, block) = doc.split_once("```sh\n").unwrap();
    let (watcher, _) = block.split_once("```").unwrap();
    // A background writer keeps adding memories until the fake qmacp has run, so the
    // watcher sees ten new memories however late its follow subscribes.
    let writer = "for i in $(seq 1 100); do test -e \"$MEMI_HOME/qmacp-args\" && break; \
         memi --quiet remember --scope myapp \"watcher new $i\" >/dev/null; sleep 0.05; done";
    let script = format!(
        "set -o pipefail\nmemi() {{ \"$MEMI_BIN\" --deadline 2s \"$@\"; }}\nexport PATH=\"$MEMI_HOME:$PATH\" SESSION_ID=test-session\nunset cursor\n( {writer} ) &\nwriter=$!\n{watcher}\nwait \"$writer\"\ntest \"$cursor\" -ge 13\n"
    );
    let output = server.home.run_script(&script);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let args = fs::read_to_string(server.home.path().join("qmacp-args")).unwrap();
    assert_eq!(
        args.lines().take(3).collect::<Vec<_>>(),
        ["--quiet", "prompt", "test-session"]
    );
    assert!(args.contains("consolidate prompt for scope myapp"));
}
