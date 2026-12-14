mod support;

use support::server::{TestHome, TestServer};

#[path = "support/fake_embedder.rs"]
mod fake_embedder;

#[test]
fn schema_4_rehearsal_and_stopped_restore_examples() {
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
        block("schema-4-rehearsal"),
    ));
    assert!(out.status.success(), "{out:?}");
    assert_eq!(fs::read(&source).unwrap(), original);
    assert!(!home.path().join("live.sock").exists());

    let rehearsal = fs::read_dir(tmp).unwrap().next().unwrap().unwrap().path();
    let db = rehearsal.join("memi.db");
    let backups = schema_v1::backups(&db);
    assert_eq!(backups.len(), 1);
    assert_eq!(schema_v1::user_version(&backups[0]), 1);
    assert_eq!(schema_v1::user_version(&db), 4);
    assert!(!rehearsal.join("run/memi.sock").exists());
    let report: serde_json::Value =
        serde_json::from_slice(&fs::read(rehearsal.join("status.json")).unwrap()).unwrap();
    assert_eq!(report["store"]["schema"], 4);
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
        block("schema-4-restore"),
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
        ".items[].id",
        ".items[].version",
        ".memory.id",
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
        let mut args = vec!["write", "--scope", scope, text];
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
        include_str!("../docs/packages.md"),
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
        "write",
        "--scope",
        "demo",
        "Staging database runs Postgres 16",
    ]);
    let rule = server.ok(&[
        "write",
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
    for line in commands.lines().filter(|line| line.starts_with("write ")) {
        assert!(help.contains(line), "{line} in {help}");
    }
}

#[test]
fn event_watcher_documented_example() {
    use std::{fs, os::unix::fs::PermissionsExt};
    let server = TestServer::new();
    // Memories that exist before the watcher starts must not count toward its threshold.
    for i in 0..3 {
        server.ok(&["write", "--scope", "myapp", &format!("watcher fixture {i}")]);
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
         memi --quiet write --scope myapp \"watcher new $i\" >/dev/null; sleep 0.05; done";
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
    let result = server.ok(&["query", "--scope", "notes"]);
    assert_eq!(result["items"][0]["text"], "Use short, focused commits.");
    assert_eq!(result["items"][0]["kind"], "preference");
    let id = result["items"][0]["id"].as_str().unwrap().to_owned();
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
    let file = memi::package_file::parse(
        memi::package_file::Format::Toml,
        include_str!("../docs/packages/software.toml"),
    )
    .unwrap();
    let docs = server.home.path().join("docs/packages");
    std::fs::create_dir_all(&docs).unwrap();
    std::fs::write(
        docs.join("software.toml"),
        include_str!("../docs/packages/software.toml"),
    )
    .unwrap();
    // The "Defining and binding" block of docs/packages.md, run as written.
    let doc = include_str!("../docs/packages.md");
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
    let shown = server.ok(&["catalog", "--package", "software"]);
    // One apply; binding keeps the version.
    assert_eq!(shown["packages"][0]["version"], 1);
    assert_eq!(
        shown["packages"][0]["bindings"],
        serde_json::json!(["project:*"])
    );
    let names = |value: &serde_json::Value, key: &str| -> Vec<String> {
        value[key]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["name"].as_str().unwrap().to_owned())
            .collect()
    };
    for ty in file["entities"].as_array().unwrap() {
        let stored = shown["entities"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["name"] == ty["name"])
            .unwrap();
        let mut stored = stored.clone();
        stored.as_object_mut().unwrap().remove("package");
        stored.as_object_mut().unwrap().retain(|_, v| !v.is_null());
        assert_eq!(&stored, ty);
    }
    for relation in file["relations"].as_array().unwrap() {
        let stored = shown["relations"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["name"] == relation["name"])
            .unwrap();
        let mut stored = stored.clone();
        stored.as_object_mut().unwrap().remove("package");
        stored.as_object_mut().unwrap().retain(|_, v| !v.is_null());
        let mut expected = relation.clone();
        expected
            .as_object_mut()
            .unwrap()
            .retain(|_, v| !v.is_null());
        assert_eq!(stored, expected);
    }
    assert!(names(&shown, "entities").contains(&"ticket".to_owned()));
    assert!(names(&shown, "relations").contains(&"backports".to_owned()));
    let effective = server.ok(&["catalog", "--scope", "project:demo"]);
    assert!(names(&effective, "entities").contains(&"mr".to_owned()));
    assert!(names(&effective, "entities").contains(&"person".to_owned()));
}

#[test]
fn work_history_documented_example() {
    let server = TestServer::new();
    let vocabulary = concat!(env!("CARGO_MANIFEST_DIR"), "/docs/packages/software.toml");
    server.ok(&["package", "apply", "--in", vocabulary]);
    server.ok(&["package", "bind", "software", "project:*"]);
    let event = server.ok(&[
        "write",
        "--scope",
        "project:webapp",
        "--kind",
        "event",
        "Release review",
    ])["memory"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    // The work history block of docs/packages.md, run as written.
    let doc = include_str!("../docs/packages.md");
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
    // The "Entities" block of docs/packages.md, run as written.
    let doc = include_str!("../docs/packages.md");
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
        "query",
        "--scope",
        "project:demo",
        "--entity",
        "host:node1.local",
    ]);
    assert_eq!(listed["items"].as_array().unwrap().len(), 2, "{listed}");
    assert!(
        listed["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|m| m["entities"] == serde_json::json!(["host:node1"]))
    );
}

// ─── The formalization guide on two unrelated disposable stores ──────────────

/// One approved disposition per source record, in the order of the inventory.
enum Plan<'a> {
    Promote(&'a str, serde_json::Value),
    Split(Vec<(&'a str, &'a str, serde_json::Value)>),
    Leave,
    Defer,
}

fn starter(server: &TestServer, name: &str, pattern: &str) {
    let file = format!("{}/docs/packages/{name}.toml", env!("CARGO_MANIFEST_DIR"));
    server.ok(&["package", "apply", "--in", &file]);
    server.ok(&["package", "bind", name, pattern]);
}

/// Steps 2 to 5 of `docs/formalization.md`, through the commands this build has: inventory
/// every page, record IDs and versions, apply the approved mapping with version guards and
/// retry keys, replay, verify and report. Returns the report line.
fn formalize(server: &TestServer, scope: &str, texts: &[&str], plan: Vec<Plan<'_>>) -> String {
    // Inventory: follow every cursor before editing anything.
    let mut inventory = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let mut args = vec![
            "query",
            "--scope",
            scope,
            "--validation",
            "untyped",
            "--limit",
            "2",
        ];
        if let Some(cursor) = cursor.as_deref() {
            args.extend(["--cursor", cursor]);
        }
        let page = server.ok(&args);
        for memory in page["items"].as_array().unwrap() {
            if memory["type"].is_null() {
                inventory.push((
                    memory["id"].as_str().unwrap().to_owned(),
                    memory["version"].as_i64().unwrap(),
                    memory["text"].as_str().unwrap().to_owned(),
                ));
            }
        }
        cursor = page["next_cursor"].as_str().map(str::to_owned);
        if cursor.is_none() {
            break;
        }
    }
    assert_eq!(inventory.len(), texts.len());
    let (mut promoted, mut split, mut children, mut plain, mut deferred) = (0, 0, 0, 0, 0);
    for (text, plan) in texts.iter().zip(plan) {
        let (id, version, original) = inventory
            .iter()
            .find(|(_, _, found)| found == text)
            .unwrap()
            .clone();
        match plan {
            Plan::Promote(ty, fields) => {
                let done = server.ok(&[
                    "write",
                    "--id",
                    &id,
                    "--expected-version",
                    &version.to_string(),
                    "--type",
                    ty,
                    "",
                    "--fields",
                    &fields.to_string(),
                ]);
                assert_eq!(done["memory"]["id"], id.as_str());
                // The original assertion stays in history and no stale prose remains.
                let history = server.ok(&["history", &id]);
                assert_eq!(
                    history["versions"][0]["snapshot"]["text"],
                    original.as_str()
                );
                assert!(done["memory"].get("text").is_none());
                promoted += 1;
            }
            Plan::Split(items) => {
                let writes: Vec<_> = items
                    .iter()
                    .map(|(ty, role, fields)| {
                        serde_json::json!({"type": ty, "fields": fields, "evidence": [id],
                            "idempotency_key": format!("{id}:mapping-v1:{role}")})
                    })
                    .collect();
                let request = serde_json::json!({"scope": scope, "writes": writes});
                let file = server.home.path().join("split.json");
                std::fs::write(&file, request.to_string()).unwrap();
                let first = server.ok(&["write", "--in", file.to_str().unwrap()]);
                assert!(
                    first["items"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .all(|i| i["created"] == true)
                );
                // A replay creates nothing twice.
                let again = server.ok(&["write", "--in", file.to_str().unwrap()]);
                assert!(
                    again["items"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .all(|i| i["created"] == false)
                );
                // The source is kept, untyped and unconsolidated.
                let source = &server.ok(&["--no-touch", "get", &id])["memories"][0];
                assert!(source["type"].is_null() && source["consolidated_at"].is_null());
                split += 1;
                children += items.len();
            }
            Plan::Leave => plain += 1,
            Plan::Defer => deferred += 1,
        }
    }
    // A stale version is never retried as a blind patch.
    if let Some((id, version, _)) = inventory.first() {
        let stale = server.run(&[
            "write",
            "--id",
            id,
            "--expected-version",
            &(version - 1).max(0).to_string(),
            "--pin",
        ]);
        assert!(!stale.status.success());
    }
    format!(
        "{} sources inspected = {promoted} promoted + {split} split ({children} children) + {plain} left plain + {deferred} deferred",
        inventory.len()
    )
}

#[test]
fn the_formalization_guide_works_on_two_unrelated_stores() {
    use serde_json::json;
    // Store one: a home lab inventory.
    let lab = TestServer::new();
    starter(&lab, "infrastructure", "*");
    let notes = [
        "Desk has 64 GB",
        "Rack has 32 GB of RAM",
        "Prefers quiet fans",
    ];
    for note in notes {
        lab.ok(&["write", "--scope", "lab", note]);
    }
    let before = lab.ok(&["stats"])["total"].as_i64().unwrap();
    let report = formalize(
        &lab,
        "lab",
        &notes,
        vec![
            Plan::Promote("machine", json!({"host":"host:desk","ram_gb":64})),
            Plan::Promote("machine", json!({"host":"host:rack","ram_gb":32})),
            Plan::Leave,
        ],
    );
    assert_eq!(
        report,
        "3 sources inspected = 2 promoted + 0 split (0 children) + 1 left plain + 0 deferred"
    );
    assert_eq!(
        lab.ok(&["stats"])["total"],
        before,
        "promotion adds no rows"
    );
    let machines = lab.ok(&["query", "--scope", "lab", "--kind", "fact"]);
    assert_eq!(machines["items"].as_array().unwrap().len(), 2);
    // A second typed claim for the same host is a conflict-free patch for this type.
    let again = lab.ok(&[
        "write",
        "--scope",
        "lab",
        "--type",
        "machine",
        "--fields",
        r#"{"host":"host:desk","ram_gb":128}"#,
    ]);
    assert_eq!(again["created"], false);
    assert_eq!(again["memory"]["fields"]["ram_gb"], 128);

    // Store two: personal commitments, with a note that holds two claims.
    let personal = TestServer::new();
    starter(&personal, "personal", "*");
    starter(&personal, "commitments", "*");
    let notes = [
        "Sam's birthday is April 2 and I promised to send the notes",
        "Maybe read about gardening",
        "Something about Jo, details unknown",
    ];
    for note in notes {
        personal.ok(&["write", "--scope", "home", note]);
    }
    let report = formalize(
        &personal,
        "home",
        &notes,
        vec![
            Plan::Split(vec![
                (
                    "birthday",
                    "birthday",
                    json!({"person":"person:sam","month":4,"day":2}),
                ),
                ("commitment", "promise", json!({"responsible":"person:me"})),
            ]),
            Plan::Leave,
            Plan::Defer,
        ],
    );
    assert_eq!(
        report,
        "3 sources inspected = 0 promoted + 1 split (2 children) + 1 left plain + 1 deferred"
    );
    // The promise stays findable as incomplete, and no private text leaks into the report.
    let incomplete = personal.ok(&["query", "--scope", "home", "--kind", "commitment"]);
    assert_eq!(incomplete["items"][0]["validation"]["status"], "incomplete");
    assert!(!report.contains("Sam") && !report.contains("Jo"));
}

#[test]
fn query_and_views_documented_examples() {
    let server = TestServer::new();
    let doc = include_str!("../docs/query.md");
    let mut script =
        String::from("set -o pipefail\nmemi() { \"$MEMI_BIN\" --deadline 2s \"$@\"; }\n");
    let mut blocks = 0;
    for block in doc.split("```sh\n").skip(1) {
        let (commands, _) = block.split_once("```\n").expect("unterminated example");
        script.push_str(commands);
        blocks += 1;
    }
    assert_eq!(blocks, 5);
    let script = script.replace(
        "docs/packages/",
        &format!("{}/docs/packages/", env!("CARGO_MANIFEST_DIR")),
    );
    let output = server.home.run_script(&script);
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let results: Vec<serde_json::Value> = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert!(results.iter().all(|result| result["ok"] == true));
    let by_name = |name: &str| results.iter().position(|r| r["views"][0]["name"] == name);
    assert!(by_name("commitments.by-person").is_some());
    let open = results
        .iter()
        .find(|r| r["items"].as_array().is_some_and(|items| items.len() == 3))
        .expect("the not_in query returns all three");
    assert_eq!(open["items"][0]["fields"]["due"], "2027-01-02");
    let view = results
        .iter()
        .find(|r| r["view"]["name"] == "commitments.by-person")
        .unwrap();
    assert_eq!(view["items"].as_array().unwrap().len(), 1);
    assert!(view["next_cursor"].is_string());
    let incomplete = results
        .iter()
        .find(|r| r["items"][0]["validation"]["status"] == "incomplete")
        .unwrap();
    assert_eq!(incomplete["items"].as_array().unwrap().len(), 1);
    assert!(
        results
            .iter()
            .any(|r| r["view"]["name"] == "local.follow-up")
    );
}

#[test]
fn a_client_author_can_switch_without_guesswork() {
    let doc = include_str!("../docs/migration.md");
    let home = TestHome::new();
    // Every retired CLI name is mapped, and every replacement exists and answers `--help`.
    for retired in [
        "remember",
        "update",
        "supersede",
        "list",
        "scopes",
        "used",
        "consolidate",
        "invalidate",
        "restore",
        "forget",
        "purge",
        "describe-scope",
    ] {
        assert!(doc.contains(&format!("`memi {retired}")), "{retired}");
        let output = home.run(&[retired]);
        let error = support::server::fault(&output, 1, "invalid_argument");
        assert!(
            error["message"].as_str().unwrap().contains("retired"),
            "{retired}"
        );
    }
    let mut checked = 0;
    for line in doc.lines().filter(|line| line.starts_with("| `memi ")) {
        let new = line.split('|').nth(2).unwrap();
        for command in new
            .split('`')
            .skip(1)
            .step_by(2)
            .filter(|c| c.starts_with("memi "))
        {
            let mut words: Vec<&str> = command
                .split_whitespace()
                .skip(1)
                .take_while(|word| {
                    word.chars().all(|c| c.is_ascii_lowercase() || c == '-')
                        && !word.starts_with('-')
                })
                .collect();
            words.push("--help");
            let output = home.run(&words);
            assert!(output.status.success(), "{command}: {output:?}");
            checked += 1;
        }
    }
    assert!(checked >= 10, "{checked}");
    // Every retired method and tool is named once with its replacement.
    for name in [
        "remember",
        "update",
        "supersede",
        "list",
        "scopes",
        "package.show",
        "package.list",
        "package.check",
        "used",
        "consolidate",
        "invalidate",
        "restore",
        "forget",
        "purge",
        "scope.describe",
        "memory_remember",
        "memory_update",
        "memory_supersede",
        "memory_list",
        "memory_scopes",
    ] {
        assert!(doc.contains(&format!("`{name}`")), "{name}");
    }
    // Retired names appear in no other current document.
    for (path, text) in [
        ("docs/mcp.md", include_str!("../docs/mcp.md")),
        ("docs/protocol.md", include_str!("../docs/protocol.md")),
        ("docs/packages.md", include_str!("../docs/packages.md")),
        (
            "skills/memi/SKILL.md",
            include_str!("../skills/memi/SKILL.md"),
        ),
    ] {
        for tool in [
            "memory_remember",
            "memory_update",
            "memory_supersede",
            "memory_list",
            "memory_scopes",
        ] {
            assert!(!text.contains(tool), "{tool} in {path}");
        }
    }
    assert!(include_str!("../README.md").contains("(docs/migration.md)"));
}

#[cfg(feature = "ui")]
#[test]
fn ui_views_documented_example_matches_an_agent() {
    use serde_json::{Value, json};
    let doc = include_str!("../docs/ui.md");
    let section = doc
        .split_once("## Views and structured records")
        .and_then(|(_, rest)| rest.split_once("\n## "))
        .expect("views section")
        .0;
    let blocks: Vec<&str> = section
        .split("```sh\n")
        .skip(1)
        .map(|block| block.split_once("```\n").expect("unterminated example").0)
        .collect();
    assert_eq!(blocks.len(), 1);
    let server = TestServer::start(TestHome::new(), &["--ui", "--ui-port", "0"], &[]);
    let script = format!(
        "set -o pipefail\nmemi() {{ \"$MEMI_BIN\" --deadline 2s \"$@\"; }}\n{}",
        blocks[0].replace(
            "docs/packages/",
            &format!("{}/docs/packages/", env!("CARGO_MANIFEST_DIR")),
        )
    );
    let output = server.home.run_script(&script);
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let results: Vec<Value> = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let mut agent = results.last().unwrap().clone();
    assert_eq!(agent["ok"], true, "{agent}");
    agent.as_object_mut().unwrap().remove("ok");
    // The page's request is the file the example writes; the UI answers it with the same page.
    let request = std::fs::read_to_string(server.home.path().join("request.json")).unwrap();
    let request: Value = serde_json::from_str(&request).unwrap();
    assert_eq!(request["view"], "commitments.by-person");
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let page: Value = rt.block_on(async {
        reqwest::Client::builder()
            .tls_certs_only([])
            .no_proxy()
            .build()
            .unwrap()
            .post(format!("{}/api/query", server.ui_url()))
            .json(&request)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap()
    });
    assert_eq!(page, agent);
    let dues: Vec<&Value> = page["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| &item["fields"]["due"])
        .collect();
    assert_eq!(dues, [&json!("2027-01-02"), &json!("2027-01-08")]);
    assert_eq!(page["warnings"], json!([]));
}
