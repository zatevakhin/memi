mod support;

use support::server::{TestHome, TestServer};

#[path = "support/fake_embedder.rs"]
mod fake_embedder;

#[test]
fn schema_3_rehearsal_and_stopped_restore_examples() {
    use std::fs;
    use support::schema_v1::{self, V1Memory};

    let home = TestHome::new();
    let source = home.path().join("source.db");
    let id = "01900000-0000-7000-8000-000000000009";
    schema_v1::build(
        &source,
        &[V1Memory {
            id,
            scope: "s",
            text: "schema 1 fixture",
            entities: &[],
        }],
        &[],
    );
    let original = fs::read(&source).unwrap();
    let tmp = home.path().join("tmp");
    fs::create_dir(&tmp).unwrap();
    let doc = include_str!("../docs/deploy.md");
    let block = |marker: &str| {
        doc.split_once(&format!("<!-- tested: {marker} -->\n```sh\n"))
            .unwrap()
            .1
            .split_once("```")
            .unwrap()
            .0
    };
    let out = home.run_script(&format!(
        "export TMPDIR=\"$HOME/tmp\" MEMI_DB=\"$HOME/source.db\" MEMI_SOCKET=\"$HOME/live.sock\"\n\
         store=\"$MEMI_DB\"\ncandidate=\"$MEMI_BIN\"\n{}",
        block("schema-3-rehearsal"),
    ));
    assert!(out.status.success(), "{out:?}");
    assert_eq!(fs::read(&source).unwrap(), original);
    assert!(!home.path().join("live.sock").exists());

    let rehearsal = fs::read_dir(tmp).unwrap().next().unwrap().unwrap().path();
    let db = rehearsal.join("memi.db");
    let backups = schema_v1::backups(&db);
    assert_eq!(backups.len(), 1);
    assert_eq!(schema_v1::user_version(&backups[0]), 1);
    assert_eq!(schema_v1::user_version(&db), 3);
    assert!(!rehearsal.join("run/memi.sock").exists());
    let report: serde_json::Value =
        serde_json::from_slice(&fs::read(rehearsal.join("status.json")).unwrap()).unwrap();
    assert_eq!(report["store"]["schema"], 3);
    assert!(
        fs::read_to_string(rehearsal.join("after.jsonl"))
            .unwrap()
            .contains(id)
    );

    // Simulate leftover upgraded sidecars without opening the restored store on them.
    let upgraded = fs::read(&db).unwrap();
    for suffix in ["-wal", "-shm"] {
        fs::write(rehearsal.join(format!("memi.db{suffix}")), suffix).unwrap();
    }
    let out = home.run_script(&format!(
        "store='{}'\nbackup='{}'\n{}",
        db.display(),
        backups[0].display(),
        block("schema-3-restore"),
    ));
    assert!(out.status.success(), "{out:?}");
    assert_eq!(fs::read(&db).unwrap(), fs::read(&backups[0]).unwrap());
    let saved = fs::read_dir(&rehearsal)
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| {
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("memi-upgraded.")
        })
        .unwrap();
    assert_eq!(fs::read(saved.join("memi.db")).unwrap(), upgraded);
    for suffix in ["-wal", "-shm"] {
        let name = format!("memi.db{suffix}");
        assert_eq!(fs::read_to_string(saved.join(&name)).unwrap(), suffix);
        assert!(!rehearsal.join(name).exists());
    }
    assert_eq!(schema_v1::user_version(&db), 1);
}

#[test]
fn retrieval_documented_examples() {
    let home = TestHome::new();
    let fake = fake_embedder::FakeEmbedder::start();
    home.embedding_config(&fake.url, "");
    let server = TestServer::start(home, &[], &[]);
    let mut script =
        String::from("set -o pipefail\nmemi() { \"$MEMI_BIN\" --deadline 2s \"$@\"; }\n");
    let (examples, _) = include_str!("../docs/retrieval.md")
        .split_once("## Relationship follow-ups")
        .unwrap();
    for block in examples.split("```sh\n").skip(1) {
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
fn duplicate_check_selectors_are_documented() {
    let skill = include_str!("../skills/memi/SKILL.md");
    for selector in [
        ".results[].memory.summary",
        ".results[].summary",
        ".results[].id",
        ".used_chars",
        ".degraded[].retry_after_ms",
        ".degraded[].message",
    ] {
        assert!(skill.contains(selector), "missing selector {selector}");
    }
}

#[test]
fn documented_relationship_follow_ups_do_not_replace_direct_results() {
    let server = TestServer::new();
    let remember = |scope, text, entity| {
        let mut args = vec!["remember", "--scope", scope, text];
        if let Some(entity) = entity {
            args.extend(["--entity", entity]);
        }
        server.ok(&args)["memory"]["id"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let manual = remember("demo", "Service manual", Some("host:node1"));
    let event = remember("shared", "Replaced PSU", Some("host:node1"));
    let rule = remember("demo", "Release procedure requires two reviewers", None);
    let exception = remember("shared", "Weekend hotfixes need one approver", None);
    let block = |doc: &'static str, section| {
        doc.split_once(section)
            .unwrap()
            .1
            .split_once("```sh\n")
            .unwrap()
            .1
            .split_once("```")
            .unwrap()
            .0
    };
    let probes = block(
        include_str!("../docs/retrieval.md"),
        "## Relationship follow-ups",
    );
    let qualification = block(
        include_str!("../docs/vocabularies.md"),
        "The exception does not revoke the rule:",
    );
    let output = server.home.run_script(&format!(
        "set -e\nmemi() {{ \"$MEMI_BIN\" --deadline 2s \"$@\"; }}\nrule={rule}\nexception={exception}\n{probes}\n{qualification}"
    ));
    assert!(output.status.success(), "{output:?}");
    let results = std::str::from_utf8(&output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(results.len(), 4);
    let direct = &results[0]["results"][0];
    let related = &results[1]["results"][0];
    assert_eq!(direct["id"], manual);
    assert!(direct.get("leads").is_none());
    assert_eq!(related["id"], manual);
    assert_eq!(related["score"], direct["score"]);
    assert_eq!(related["leads"][0]["id"], event);
    let briefing = &results[3];
    assert_eq!(briefing["items"][0]["id"], rule);
    assert_eq!(briefing["items"][1]["id"], exception);
    assert_eq!(briefing["warnings"][0]["relation"], "elaborates");
}

#[test]
fn compare_two_builds_documented_probes() {
    let server = TestServer::new();
    let fact = server.ok(&[
        "remember",
        "--scope",
        "demo",
        "Staging database runs Postgres 16",
    ]);
    let rule = server.ok(&[
        "remember",
        "--scope",
        "shared",
        "--pin",
        "Staging deploys require approval",
    ]);
    let (_, guide) = include_str!("../docs/retrieval.md")
        .split_once("## Compare two builds")
        .unwrap();
    let probes = guide
        .split("```sh\n")
        .nth(1)
        .unwrap()
        .split("```")
        .next()
        .unwrap();
    let output = server.home.run_script(&format!(
        "memi() {{ \"$MEMI_BIN\" --deadline 2s \"$@\"; }}\n{probes}"
    ));
    assert!(output.status.success(), "{output:?}");
    let results: Vec<serde_json::Value> = std::str::from_utf8(&output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(results.len(), 4);
    for recall in &results[..2] {
        assert_eq!(
            recall["searched_scopes"],
            serde_json::json!(["demo", "shared"])
        );
        assert_eq!(recall["results"][0]["id"], fact["memory"]["id"]);
    }
    assert_eq!(results[2]["results"], serde_json::json!([]));
    assert_eq!(results[2]["degraded"][0]["reason"], "not_configured");
    let briefing = &results[3];
    let used = briefing["text"].as_str().unwrap().chars().count();
    assert!(used > 0 && used <= 160);
    assert_eq!(briefing["used_chars"], used);
    assert_eq!(briefing["truncated"], true);
    assert_eq!(briefing["degraded"][0]["reason"], "not_configured");
    for id in [&fact["memory"]["id"], &rule["memory"]["id"]] {
        let get = server.ok(&["--no-touch", "get", id.as_str().unwrap()]);
        assert_eq!(get["memories"][0]["usage"]["recall_count"], 0);
        assert_eq!(get["memories"][0]["usage"]["access_count"], 0);
        assert_eq!(get["memories"][0]["usage"]["use_count"], 0);
    }
}

#[test]
fn records_documented_examples() {
    let server = TestServer::new();
    // The batch example runs on its own in `batch_remember_documented_example`.
    let (doc, _) = include_str!("../docs/records.md")
        .split_once("<!-- tested: batch -->")
        .expect("batch example");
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
fn batch_remember_documented_example() {
    let server = TestServer::new();
    let (_, block) = include_str!("../docs/records.md")
        .split_once("<!-- tested: batch -->\n```sh\n")
        .expect("batch example");
    let (commands, _) = block.split_once("\n```").expect("unterminated example");
    let script =
        format!("set -o pipefail\nmemi() {{ \"$MEMI_BIN\" --deadline 2s \"$@\"; }}\n{commands}\n");
    let output = server.home.run_script(&script);
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let results = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(results.len(), 3, "{results:?}");
    for (result, line) in results[..2].iter().zip([2, 3]) {
        assert_eq!(result["ok"], true);
        assert_eq!(result["line"], line);
        assert_eq!(result["memory"]["scope"], "notes:batch");
    }
    assert_eq!(results[1]["memory"]["summary"], "Reviews need one approval");
    assert_eq!(results[2]["type"], "done");
    assert_eq!(results[2]["succeeded"], 2);
    assert_eq!(results[2]["failed"], 0);
    assert_eq!(
        server.ok(&["stats", "--scope", "notes:batch"])["kinds"]["fact"],
        2
    );
    // `memi exec --help` shows the same batch lines.
    let help = String::from_utf8(server.run(&["exec", "--help"]).stdout).unwrap();
    for line in commands
        .lines()
        .filter(|line| line.starts_with("remember "))
    {
        assert!(help.contains(line), "{line} in {help}");
    }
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
    let agentctl = server.home.path().join("agentctl");
    fs::write(
        &agentctl,
        "printf '%s\\n' \"$@\" > \"$MEMI_HOME/agentctl-args\"\nexit 1\n",
    )
    .unwrap();
    fs::set_permissions(&agentctl, fs::Permissions::from_mode(0o700)).unwrap();
    let doc = include_str!("../docs/events.md");
    let (_, block) = doc.split_once("```sh\n").unwrap();
    let (watcher, _) = block.split_once("```").unwrap();
    // A background writer keeps adding memories until the fake agentctl has run, so the
    // watcher sees ten new memories however late its follow subscribes.
    let writer = "for i in $(seq 1 100); do test -e \"$MEMI_HOME/agentctl-args\" && break; \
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
    let args = fs::read_to_string(server.home.path().join("agentctl-args")).unwrap();
    assert_eq!(
        args.lines().take(3).collect::<Vec<_>>(),
        ["--quiet", "prompt", "test-session"]
    );
    assert!(args.contains("consolidate prompt for scope myapp"));
}

#[test]
fn handwritten_export_format_example() {
    let server = TestServer::new();
    let doc = include_str!("../docs/export-format.md");
    let (_, block) = doc.split_once("```jsonl\n").unwrap();
    let (jsonl, tail) = block.split_once("```").unwrap();
    let (_, block) = tail.split_once("```sh\n").unwrap();
    let (command, _) = block.split_once("```").unwrap();
    std::fs::write(server.home.path().join("notes.jsonl"), jsonl).unwrap();
    let script = format!("memi() {{ \"$MEMI_BIN\" \"$@\"; }}\n{command}");
    let output = server.home.run_script(&script);
    assert_eq!(support::server::ok(&output)["imported"], 1);
    let result = server.ok(&["list", "--scope", "notes"]);
    assert_eq!(result["memories"][0]["text"], "Use short, focused commits.");
    assert_eq!(result["memories"][0]["kind"], "preference");
    let id = result["memories"][0]["id"].as_str().unwrap().to_owned();
    let got = &server.ok(&["get", &id])["memories"][0];
    let about = &got["relations"]["outgoing"][0];
    assert_eq!(about["relation"], "about", "{got}");
    assert_eq!(about["entity"]["key"], "person:alex");
    let output = server.home.run_script("\"$MEMI_BIN\" import < notes.jsonl");
    assert_eq!(support::server::ok(&output)["skipped"], 1);
}

#[test]
fn readme_quickstart() {
    let home = TestHome::new();
    let doc = include_str!("../README.md");
    let (_, block) = doc
        .split_once("<!-- tested: quickstart -->\n```sh\n")
        .unwrap();
    let (commands, _) = block.split_once("```").unwrap();
    let script = format!(
        "memi() {{ \"$MEMI_BIN\" --deadline 2s \"$@\"; }}\ntrap 'memi server stop --timeout 2s >/dev/null 2>&1 || :' EXIT\n{commands}"
    );
    let out = home.run_script(&script);
    assert!(out.status.success(), "{out:?}");
    let results = String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(results.len(), 6);
    assert_eq!(results[2]["memory"]["scope"], "myapp");
    assert_eq!(results[3]["results"][0]["id"], results[2]["memory"]["id"]);
    assert_eq!(results[4]["total"], 1);
}

#[cfg(feature = "ui")]
fn probe_ui(url: &str) {
    use std::io::{Read, Write};
    let address = url.strip_prefix("http://").expect("http URL");
    let mut stream = std::net::TcpStream::connect(address).unwrap();
    stream
        .set_read_timeout(Some(std::time::Duration::from_secs(5)))
        .unwrap();
    stream
        .write_all(b"GET / HTTP/1.0\r\nHost: localhost\r\n\r\n")
        .unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    let head = response.lines().next().unwrap_or_default();
    assert!(head.ends_with("200 OK"), "{url}: {head}");
    assert!(
        response.to_ascii_lowercase().contains("text/html"),
        "{url}: {response}"
    );
}

#[cfg(feature = "ui")]
#[test]
fn documented_ui_examples_work() {
    let doc = include_str!("../docs/ui.md");
    let section = doc
        .split_once("## Start it")
        .and_then(|(_, rest)| rest.split_once("\n## "))
        .expect("start section")
        .0;
    let blocks: Vec<&str> = section
        .split("```sh\n")
        .skip(1)
        .map(|block| block.split_once("```").expect("unterminated example").0)
        .collect();
    assert_eq!(blocks.len(), 2);

    // The documented port 3041 is replaced by an ephemeral one through the environment.
    let env = [("MEMI_UI_PORT", "0")];

    // Foreground: the first block is `memi serve --ui`.
    assert_eq!(blocks[0], "memi serve --ui\n");
    let foreground = TestServer::start(TestHome::new(), &["--ui"], &env);
    let status = foreground.ok(&["server", "status"]);
    assert_eq!(status["ui"]["enabled"], true);
    probe_ui(status["ui"]["url"].as_str().unwrap());
    drop(foreground);

    // Detached: run the commands in a temporary home, without the final stop.
    let home = TestHome::new();
    let mut script = String::from(
        "set -o pipefail\nexport MEMI_UI_PORT=0\nmemi() { \"$MEMI_BIN\" --deadline 5s \"$@\"; }\n\
         trap 'memi server stop --timeout 2s >/dev/null 2>&1 || :' EXIT\n",
    );
    let mut stops = 0;
    for line in blocks[1].lines() {
        if line.starts_with("memi server stop") {
            stops += 1;
        } else {
            script.push_str(line);
            script.push('\n');
        }
    }
    assert_eq!(stops, 1);
    // The script's trap stops the server; run it up to the last command and probe before it exits.
    script.push_str("memi server status\ntest -n \"$MEMI_PROBE\" && eval \"$MEMI_PROBE\"\n");
    let probe = "url=$(memi server status | sed -n 's/.*\"url\":\"\\([^\"]*\\)\".*/\\1/p'); \
         hostport=${url#http://}; exec 3<>/dev/tcp/${hostport%:*}/${hostport##*:}; \
         printf 'GET / HTTP/1.0\\r\\n\\r\\n' >&3; head -n 1 <&3 >&2";
    let mut command = std::process::Command::new("bash");
    command
        .env_clear()
        .env("HOME", home.path())
        .env("MEMI_HOME", home.path())
        .env("MEMI_BIN", env!("CARGO_BIN_EXE_memi"))
        .env("MEMI_PROBE", probe)
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .current_dir(home.path())
        .args(["-ec", &script])
        .stdin(std::process::Stdio::null());
    let output = command.output().unwrap();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let results: Vec<serde_json::Value> = std::str::from_utf8(&output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    // start, status, config show, restart, restart with options, final status
    assert_eq!(results.len(), 6, "{results:?}");
    assert!(results.iter().all(|result| result["ok"] == true));
    assert_eq!(results[0]["status"]["ui"]["enabled"], true);
    let url = results[1]["ui"]["url"].as_str().unwrap();
    assert!(url.starts_with("http://127.0.0.1:") && !url.ends_with(":0"));
    assert_eq!(
        results[2]["server"]["ui"],
        serde_json::json!({"value":true,"source":"flag"})
    );
    assert_eq!(
        results[2]["server"]["ui_host"],
        serde_json::json!({"value":"127.0.0.1","source":"default"})
    );
    assert_eq!(
        results[2]["server"]["ui_port"],
        serde_json::json!({"value":0,"source":"env"})
    );
    assert_eq!(results[3]["status"]["ui"]["enabled"], true);
    assert_eq!(results[4]["status"]["ui"]["enabled"], true);
    assert_eq!(
        results[4]["status"]["config"]["ui_port"],
        serde_json::json!({"value":0,"source":"flag"})
    );
    let last = results[5]["ui"]["url"].as_str().unwrap();
    assert_ne!(last, url);
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("200 OK"),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn readme_links_resolve() {
    let readme = include_str!("../README.md");
    let mut links = 0;
    for part in readme.split("](").skip(1) {
        let target = part.split(')').next().unwrap();
        if target.contains("://") || target.starts_with('#') {
            continue;
        }
        let path = target.split('#').next().unwrap();
        assert!(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join(path)
                .exists(),
            "README link {target} does not resolve"
        );
        links += 1;
    }
    assert!(links > 0);
    assert!(readme.contains("(docs/ui.md)"));
}

#[test]
fn software_vocabulary_documented_example() {
    let server = TestServer::new();
    let file: serde_json::Value =
        serde_json::from_str(include_str!("../docs/vocabularies/software.json")).unwrap();
    let docs = server.home.path().join("docs/vocabularies");
    std::fs::create_dir_all(&docs).unwrap();
    std::fs::write(
        docs.join("software.json"),
        include_str!("../docs/vocabularies/software.json"),
    )
    .unwrap();
    // The "Defining and binding" block of docs/vocabularies.md, run as written.
    let doc = include_str!("../docs/vocabularies.md");
    let (_, block) = doc.split_once("```sh\n").unwrap();
    let (commands, _) = block.split_once("```").unwrap();
    let script =
        format!("set -o pipefail\nmemi() {{ \"$MEMI_BIN\" --deadline 2s \"$@\"; }}\n{commands}");
    let output = server.home.run_script(&script);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let shown = server.ok(&["vocab", "show", "--name", "software"]);
    // apply (1), add-type (2), add-relation (3); binding keeps the version.
    assert_eq!(shown["version"], 3);
    assert_eq!(shown["bindings"], serde_json::json!(["project:*"]));
    let names = |value: &serde_json::Value, key: &str| -> Vec<String> {
        value[key]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["name"].as_str().unwrap().to_owned())
            .collect()
    };
    for ty in file["types"].as_array().unwrap() {
        let stored = shown["types"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["name"] == ty["name"])
            .unwrap();
        assert_eq!(stored, ty);
    }
    for relation in file["relations"].as_array().unwrap() {
        let stored = shown["relations"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["name"] == relation["name"])
            .unwrap();
        assert_eq!(stored, relation);
    }
    assert!(names(&shown, "types").contains(&"ticket".to_owned()));
    assert!(names(&shown, "relations").contains(&"backports".to_owned()));
    let effective = server.ok(&["vocab", "show", "--scope", "project:demo"]);
    assert!(names(&effective, "types").contains(&"mr".to_owned()));
    assert!(names(&effective, "types").contains(&"person".to_owned()));
}

#[test]
fn work_history_documented_example() {
    let server = TestServer::new();
    let vocabulary = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/docs/vocabularies/software.json"
    );
    server.ok(&["vocab", "apply", "--in", vocabulary]);
    server.ok(&["vocab", "bind", "software", "project:*"]);
    let event = server.ok(&[
        "remember",
        "--scope",
        "project:webapp",
        "--kind",
        "event",
        "Release review",
    ])["memory"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    // The work history block of docs/vocabularies.md, run as written.
    let doc = include_str!("../docs/vocabularies.md");
    let (_, section) = doc.split_once("Work history, with the").unwrap();
    let (_, block) = section.split_once("```sh\n").unwrap();
    let (commands, _) = block.split_once("```").unwrap();
    let script = format!(
        "set -o pipefail\nmemi() {{ \"$MEMI_BIN\" --deadline 2s \"$@\"; }}\nevent={event}\n{commands}"
    );
    let output = server.home.run_script(&script);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let got = &server.ok(&["get", &event])["memories"][0];
    assert_eq!(got["relations"]["incoming"][0]["role"], "reviewer", "{got}");
    let graph = server.ok(&["graph", "session:01abcdef-0000-4000-8000-000000000001"]);
    assert_eq!(graph["edges"].as_array().unwrap().len(), 2, "{graph}");
}

#[test]
fn entity_alias_documented_example() {
    let server = TestServer::new();
    // The "Entities" block of docs/vocabularies.md, run as written.
    let doc = include_str!("../docs/vocabularies.md");
    let (_, section) = doc.split_once("## Entities\n").unwrap();
    let (_, block) = section.split_once("```sh\n").unwrap();
    let (commands, _) = block.split_once("```").unwrap();
    let script =
        format!("set -o pipefail\nmemi() {{ \"$MEMI_BIN\" --deadline 2s \"$@\"; }}\n{commands}");
    let output = server.home.run_script(&script);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let entity = server.ok(&["entity", "show", "host:node1"]);
    assert_eq!(entity["name"], "Build host");
    assert_eq!(entity["aliases"], serde_json::json!(["host:node1.local"]));
    assert_eq!(entity["memories"], 2);
    let listed = server.ok(&[
        "list",
        "--scope",
        "project:demo",
        "--entity",
        "host:node1.local",
    ]);
    assert_eq!(listed["memories"].as_array().unwrap().len(), 2, "{listed}");
    assert!(
        listed["memories"]
            .as_array()
            .unwrap()
            .iter()
            .all(|m| m["entities"] == serde_json::json!(["host:node1"]))
    );
}
