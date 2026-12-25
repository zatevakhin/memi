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
    let (examples, _) = include_str!("../docs/reference/retrieval.md")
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
    for selector in [".memory.id", ".results[].id", ".items[].id"] {
        assert!(skill.contains(selector), "missing selector {selector}");
    }
    let server = TestServer::new();
    let id = server.ok(&["write", "Garage"])["memory"]["id"].clone();
    assert_eq!(server.ok(&["recall", "Garage"])["results"][0]["id"], id);
    assert_eq!(server.ok(&["query"])["items"][0]["id"], id);
}

#[test]
fn documented_relationship_follow_ups_do_not_replace_direct_results() {
    let server = TestServer::new();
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
        include_str!("../docs/reference/retrieval.md"),
        "## Relationship follow-ups",
    );
    let qualification = block(
        include_str!("../docs/reference/packages.md"),
        "The exception does not revoke the rule.",
    );
    let output = server.home.run_script(&format!(
        "set -e\nmemi() {{ \"$MEMI_BIN\" --deadline 2s \"$@\"; }}\n{probes}\n{qualification}\njq -cn '$ARGS.positional' --args \"$rule\" \"$exception\""
    ));
    assert!(output.status.success(), "{output:?}");
    let results = std::str::from_utf8(&output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(results.len(), 7);
    let manual = &results[0]["memory"]["id"];
    let event = &results[1]["memory"]["id"];
    let direct = &results[2]["results"][0];
    let related = &results[3]["results"][0];
    assert_eq!(&direct["id"], manual);
    assert!(direct.get("leads").is_none());
    assert_eq!(&related["id"], manual);
    assert_eq!(related["score"], direct["score"]);
    assert_eq!(&related["leads"][0]["id"], event);
    let briefing = &results[5];
    assert_eq!(briefing["items"][0]["id"], results[6][0]);
    assert_eq!(briefing["items"][1]["id"], results[6][1]);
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
    let (_, guide) = include_str!("../docs/development.md")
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
    let (doc, _) = include_str!("../docs/reference/records.md")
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
    let (_, block) = include_str!("../docs/reference/records.md")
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
    let server = TestServer::new();
    server.ok(&["write", "Before the watcher"]);
    let doc = include_str!("../docs/reference/events.md");
    let (_, block) = doc.split_once("```sh\n").unwrap();
    let (watcher, _) = block.split_once("```").unwrap();
    // The writer goes on until the watcher has printed something, however late it subscribes. Then
    // the server stops, and the watcher ends with it.
    let script = format!(
        "memi() {{ \"$MEMI_BIN\" --deadline 5s \"$@\"; }}\n\
         ( for i in $(seq 1 100); do test -s \"$MEMI_HOME/seen\" && break; \
         memi --quiet write --scope project:x \"Hello $i\" >/dev/null; sleep 0.05; done; \
         memi server stop >/dev/null ) &\n\
         {{\n{watcher}}} > \"$MEMI_HOME/seen\"\nwait"
    );
    let output = server.home.run_script(&script);
    let seen = std::fs::read_to_string(server.home.path().join("seen")).unwrap();
    assert!(seen.starts_with("project:x: Hello "), "{seen}\n{output:?}");
    assert!(!seen.contains("Before the watcher"), "{seen}");
}

/// The typed writes, with the package, the ID and the file the page names and nothing else.
#[test]
fn typed_writes_documented_example() {
    let doc = page("docs/reference/packages.md");
    let (_, section) = doc.split_once("## Typed writes\n").unwrap();
    let (section, _) = section.split_once("### Wrong values").unwrap();
    let blocks = |language: &str| -> String {
        let start = format!("```{language}\n");
        section
            .split(&start)
            .skip(1)
            .map(|rest| rest.split_once("```").unwrap().0)
            .collect()
    };
    let home = TestHome::new();
    std::fs::write(home.path().join("write.json"), blocks("json")).unwrap();
    let out = run_page(&home, START, &blocks("sh"), "memi query --scope fleet:home");
    let last: serde_json::Value = serde_json::from_str(out.lines().last().unwrap()).unwrap();
    let items = last["items"].as_array().unwrap();
    assert_eq!(items.len(), 2, "{out}");
    for item in items {
        assert_eq!(item["validation"]["status"], "complete", "{item}");
    }
    assert!(items.iter().any(|item| item["fields"]["ram_gb"] == 128));
}

/// The Compose file starts the service of the guide, with the model that memi is told to use.
#[test]
fn compose_documented_example() {
    let file = tested("docs/reference/server.md", "compose");
    let guide = page("docs/guides/search-by-meaning.md");
    for option in [
        "--embedding -hf ggml-org/embeddinggemma-2-GGUF:Q8_0 --no-mmproj",
        "--alias embeddinggemma-2",
        "-c 8192 -b 8192 -ub 8192",
    ] {
        assert!(file.contains(option) && guide.contains(option), "{option}");
    }
    for line in [
        "condition: service_healthy",
        "MEMI_EMBEDDING_PRESET: embeddinggemma-2",
        "MEMI_EMBEDDING_URL: http://embedder:8080/v1",
        "LLAMA_CACHE: /models",
        "- models:/models",
    ] {
        assert!(file.contains(line), "{line}");
    }
}

#[test]
fn handwritten_export_format_example() {
    let server = TestServer::new();
    let doc = include_str!("../docs/reference/export-format.md");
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

// ─── The README and the guides, run as written ───────────────────────────────

fn page(path: &str) -> String {
    std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(path)).unwrap()
}

/// The code blocks of a page that follow `<!-- tested: NAME -->`, or `<!-- tested -->` without a name.
fn tested(path: &str, name: &str) -> String {
    let marker = match name {
        "" => "<!-- tested -->\n```".to_owned(),
        name => format!("<!-- tested: {name} -->\n```"),
    };
    let blocks: String = page(path)
        .split(&marker)
        .skip(1)
        .map(|rest| {
            let (_, block) = rest.split_once('\n').unwrap();
            block.split_once("```").expect("unterminated example").0
        })
        .collect();
    assert!(!blocks.is_empty(), "no tested block {name:?} in {path}");
    blocks
}

/// Runs shell examples in `home`, on a free port. `ID` in them is the record written last.
fn run_page(home: &TestHome, before: &str, commands: &str, after: &str) -> String {
    let docs = home.path().join("docs");
    if !docs.exists() {
        std::os::unix::fs::symlink(concat!(env!("CARGO_MANIFEST_DIR"), "/docs"), docs).unwrap();
    }
    let commands = commands
        .replace(" ID ", " \"$ID\" ")
        .replace(" ID\n", " \"$ID\"\n")
        .replace("--http-port 3041", "--http-port 0");
    let script = format!(
        r#"set -eo pipefail
memi() {{
  local out code=0
  out=$("$MEMI_BIN" --deadline 5s "$@") || code=$?
  printf '%s\n' "$out"
  if [ "$1" = write ]; then ID=$(printf '%s' "$out" | jq -r '.memory.id // empty' 2>/dev/null || :); fi
  return "$code"
}}
trap 'memi server stop --timeout 2s >/dev/null 2>&1 || :' EXIT
{before}
{commands}
{after}
"#
    );
    let output = home.run_script(&script);
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(
        output.status.success(),
        "{commands}\n{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    stdout
}

const START: &str = "memi server start >/dev/null";

#[cfg(feature = "ui")]
#[test]
fn readme_quickstart() {
    let readme = page("README.md");
    assert!(readme.contains("cargo install memi --locked\nmemi server start --ui\n"));
    assert!(readme.lines().count() <= 94);
    let out = run_page(
        &TestHome::new(),
        "",
        "memi server start --ui\n",
        "memi server status | jq -er .ui.url\nmemi write 'I like small commits.'",
    );
    assert!(out.contains("http://127.0.0.1:"), "{out}");
    assert!(readme.contains("`memi write 'I like small commits.'`"));
}

#[cfg(feature = "ui")]
#[test]
fn guide_get_started() {
    let out = run_page(
        &TestHome::new(),
        "",
        &tested("docs/guides/get-started.md", ""),
        "",
    );
    assert!(
        out.starts_with("{\"ok\":true,\"outcome\":\"started\""),
        "{out}"
    );
    assert!(out.contains(
        "\tpreference\tSmall commits: one change per commit.\ndegraded: semantic: not_configured"
    ));
}

/// Runs the demo block of the guide in a shell of `home` that has the variables `vars`. Before the
/// block stops its server, it looks into the store instead of waiting for Enter.
#[cfg(feature = "ui")]
fn demo(home: &TestHome, vars: &str, port: u16) -> std::process::Output {
    std::os::unix::fs::symlink(
        concat!(env!("CARGO_MANIFEST_DIR"), "/docs"),
        home.path().join("docs"),
    )
    .unwrap();
    let block = tested("docs/guides/get-started.md", "demo");
    let commands = block
        .replace("--http-port 3041", &format!("--http-port {port}"))
        .replace(
            "read -r enter\n",
            "memi stats --scope \"*\"\n  memi recall --text payment\n",
        );
    assert_eq!(commands.matches("memi recall").count(), 1);
    home.run_script(&format!(
        "export TMPDIR=\"$PWD\" PATH=\"$(dirname \"$MEMI_BIN\"):$PATH\"\n{vars}\n{commands}"
    ))
}

/// Whatever variables point to another memory, the demo does not reach it.
#[cfg(feature = "ui")]
#[test]
fn guide_demo_data_stays_apart() {
    let other = TestServer::start(TestHome::new(), &[], &[]);
    let status = other.ok(&["server", "status"]);
    let config = other.home.path().join("other.toml");
    let url = status["http"]["url"].as_str().unwrap();
    std::fs::write(&config, format!("[client]\nurl = \"{url}\"\n")).unwrap();
    let unused = other.home.path().join("unused.db");
    for (name, value) in [
        ("MEMI_URL", url),
        ("MEMI_DB", unused.to_str().unwrap()),
        ("MEMI_CONFIG", config.to_str().unwrap()),
        ("MEMI_SOCKET", status["socket"].as_str().unwrap()),
    ] {
        let home = TestHome::new();
        let output = demo(&home, &format!("export {name}='{value}'"), 0);
        let out = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success(), "{name}: {out}");
        assert!(out.contains("\"imported\":125"), "{name}: {out}");
        assert_eq!(other.ok(&["stats", "--scope", "*"])["total"], 0, "{name}");
        assert!(!unused.exists(), "{name}");
        // Nor the memory of the shell it runs in.
        assert!(!home.path().join("memi.db").exists(), "{name}");
    }
}

/// When a line of the demo fails, the next one does not run.
#[cfg(feature = "ui")]
#[test]
fn guide_demo_data_stops_at_a_failure() {
    let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let output = demo(&TestHome::new(), "", taken.local_addr().unwrap().port());
    let out = String::from_utf8_lossy(&output.stdout);
    assert!(!output.status.success(), "{out}");
    assert!(out.contains("cannot bind the HTTP listener"), "{out}");
    // A line that ran after it would say that there is no server.
    assert!(!out.contains("no memi server;"), "{out}");
}

/// The demo world, loaded as the guide says.
#[cfg(feature = "ui")]
#[test]
fn guide_demo_data() {
    let output = demo(&TestHome::new(), "", 0);
    let out = String::from_utf8(output.stdout).unwrap();
    assert!(output.status.success(), "{out}");
    let lines: Vec<serde_json::Value> = out
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect();
    assert_eq!(lines[1]["rejected"], serde_json::json!([]));
    assert_eq!(lines[1]["packages_differ"], serde_json::json!([]));
    let done = lines.iter().find(|line| line["type"] == "done").unwrap();
    assert_eq!(done["failed"], 0, "{out}");
    let stats = lines
        .iter()
        .find(|line| line["states"].is_object())
        .unwrap();
    for state in ["live", "expired", "superseded", "invalidated"] {
        assert!(
            stats["states"][state].as_i64().unwrap() > 0,
            "{state}: {stats}"
        );
    }
    assert!(out.contains("No payment went through"), "{out}");
}

/// The packages, bindings and saved views of the demo are those that `docs/packages/demo.txt` makes.
#[test]
fn demo_has_the_structure_of_the_packages() {
    let structure = |commands: &str| {
        let server = TestServer::new();
        let docs = concat!(env!("CARGO_MANIFEST_DIR"), "/docs");
        std::os::unix::fs::symlink(docs, server.home.path().join("docs")).unwrap();
        let output = server.home.run_script(&format!(
            "set -e\nmemi() {{ \"$MEMI_BIN\" --deadline 5s \"$@\"; }}\n{commands}\nmemi export --out all.jsonl"
        ));
        assert!(output.status.success(), "{output:?}");
        let export = std::fs::read_to_string(server.home.path().join("all.jsonl")).unwrap();
        let mut found: Vec<String> = export
            .lines()
            .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
            .filter(|line| {
                ["package", "binding", "saved_view"].contains(&line["type"].as_str().unwrap())
            })
            .map(|mut line| {
                let fields = line.as_object_mut().unwrap();
                fields.retain(|name, _| name != "created_at" && name != "updated_at");
                line.to_string()
            })
            .collect();
        found.sort();
        found
    };
    let files = structure("(cd docs/packages && memi exec --in demo.txt)");
    assert_eq!(files.len(), 4 + 5);
    let demo = "memi import --in docs/demo/memories.jsonl\nmemi exec --in docs/demo/changes.txt";
    let demo = structure(demo);
    let only_there = demo.iter().find(|line| !files.contains(line));
    assert_eq!(only_there, None, "only in the demo");
    assert_eq!(demo.len(), files.len());
}

/// The command that gives the structure of the demo to the reader's own memory.
#[test]
fn guide_demo_structure() {
    let command = tested("docs/guides/get-started.md", "structure");
    let command = command.strip_prefix("cd docs/packages\n").unwrap();
    assert!(page("docs/reference/packages.md").contains(&format!("`{}`", command.trim())));
    list_explains_itself("demo.txt", command);
    let out = run_page(
        &TestHome::new(),
        "memi server start >/dev/null\nmemi write 'Mine' >/dev/null\ncd docs/packages",
        &command.repeat(2),
        "memi query --scope personal --view commitments.open-promises\nmemi stats",
    );
    let lines: Vec<serde_json::Value> = out
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let done: Vec<_> = lines.iter().filter(|line| line["type"] == "done").collect();
    assert_eq!(done.len(), 2, "{out}");
    for run in done {
        assert_eq!((&run["succeeded"], &run["failed"]), (&9.into(), &0.into()));
    }
    assert_eq!(out.matches("\"changed\":true").count(), 9, "{out}");
    assert_eq!(out.matches("\"changed\":false").count(), 9, "{out}");
    assert_eq!(lines.last().unwrap()["total"], 1, "{out}");
}

/// What the comment at the top of a list of commands says about the commands below it.
fn list_explains_itself(file: &str, command: &str) {
    let list = page(&format!("docs/packages/{file}"));
    let (comment, commands) = list.split_once("\n\n").unwrap();
    assert!(comment.lines().all(|line| line.starts_with('#')), "{file}");
    assert!(!commands.contains('#'), "{file}");
    assert!(comment.contains(&format!("\n#   {command}")), "{file}");
    let applied = commands.matches("package apply --in ").count();
    assert!(applied == 4 && comment.contains("four packages"), "{file}");
    // The files stand beside the list, and the README names them in its row.
    let readme = page("docs/packages/README.md");
    let row = format!("| [`{file}`]({file}) | ");
    let row = readme.lines().find(|line| line.starts_with(&row)).unwrap();
    for line in commands.lines().filter(|line| !line.is_empty()) {
        let words: Vec<_> = line.split(' ').collect();
        match words[..] {
            ["package", "apply", "--in", name] => {
                page(&format!("docs/packages/{name}"));
                let name = name.strip_suffix(".toml").unwrap();
                assert!(row.contains(&format!("`{name}`")), "{name}: {row}");
                assert!(commands.contains(&format!("package bind {name} ")));
            }
            ["package", "bind", _, scope] => {
                // A pattern is explained where it stands.
                assert!(
                    !scope.contains('*') || comment.contains(&format!("{scope} means every")),
                    "{file}: {scope}"
                );
            }
            _ => panic!("{file}: {line}"),
        }
    }
    // "memi cannot remove a package again."
    assert!(comment.contains("memi cannot remove a package again"));
    let help = TestHome::new().run(&["package", "--help"]);
    let help = String::from_utf8(help.stdout).unwrap();
    let known: Vec<_> = help
        .lines()
        .skip_while(|line| *line != "Commands:")
        .skip(1)
        .take_while(|line| !line.is_empty())
        .map(|line| line.split_whitespace().next().unwrap())
        .collect();
    assert_eq!(known, ["check", "apply", "bind", "unbind", "help"]);
}

/// The commands that set up one memory for several agents, as the guide and the README show them.
/// The checkout stands in for the clone.
fn agents_commands() -> String {
    let commands = tested("docs/guides/several-agents.md", "agents");
    assert_eq!(commands, tested("docs/packages/README.md", "agents"));
    commands
        .strip_prefix(concat!(
            "git clone --depth 1 ",
            env!("CARGO_PKG_REPOSITORY"),
            "\ncd memi/"
        ))
        .map(|rest| format!("cd {rest}"))
        .unwrap()
}

/// `agents.txt` in a store with a memory of the reader, twice, and what its comment promises.
#[test]
fn agents_list_sets_up_the_layout() {
    let commands = agents_commands();
    let command = commands.strip_prefix("cd docs/packages\n").unwrap();
    list_explains_itself("agents.txt", command);
    let out = run_page(
        &TestHome::new(),
        "memi server start >/dev/null\nmemi write 'Mine' >/dev/null",
        &format!("{commands}{command}"),
        "memi query --text\nmemi catalog",
    );
    let done: Vec<_> = out
        .lines()
        .filter(|l| l.contains("\"type\":\"done\""))
        .collect();
    assert_eq!(done.len(), 2, "{out}");
    for line in done {
        assert!(line.starts_with("{\"failed\":0,"), "{line}");
        assert!(line.contains("\"succeeded\":8"), "{line}");
    }
    assert_eq!(out.matches("\"changed\":true").count(), 8, "{out}");
    assert_eq!(out.matches("\"changed\":false").count(), 8, "{out}");
    assert!(out.contains("\tMine\n"), "{out}");
    // The lists the comment names are the titles of the views.
    let list = page("docs/packages/agents.txt");
    let (_, named) = list.split_once("under Views:\n#\n").unwrap();
    let (named, _) = named.split_once("\n#\n").unwrap();
    let catalog: serde_json::Value = serde_json::from_str(out.lines().last().unwrap()).unwrap();
    let views = catalog["views"].as_array().unwrap();
    for line in named.lines() {
        let title = line[1..].trim_start().split("  ").next().unwrap();
        assert!(
            views.iter().any(|view| {
                let said = view["description"].as_str().unwrap();
                said.starts_with(&format!("{title}. "))
            }),
            "{title}"
        );
    }
    assert_eq!(named.lines().count(), 6);
    assert!(page("docs/guides/several-agents.md").contains("in **Known pitfalls**"));
}

/// "A task needs all three": without one of the other two, the same task is incomplete.
#[test]
fn a_task_needs_three_packages() {
    let list = page("docs/packages/agents.txt");
    assert!(
        list.contains("Keep `software`, `knowhow` and `work` together. A task needs all three.")
    );
    for (packages, status) in [
        (vec!["software", "knowhow", "work"], "complete"),
        (vec!["knowhow", "work"], "incomplete"),
        (vec!["software", "work"], "incomplete"),
    ] {
        let server = TestServer::new();
        for package in &packages {
            starter(&server, package, "work");
        }
        let fields = r#"{"task":"task:basket","owner":"agent:codex"}"#;
        let write = [
            "write", "--scope", "work", "--type", "task", "--fields", fields,
        ];
        let task = server.ok(&write);
        assert_eq!(
            task["memory"]["validation"]["status"], status,
            "{packages:?}: {task}"
        );
    }
}

/// "If memi refuses a package": a newer file in a list, and the same list after an update.
#[test]
fn an_unknown_part_of_a_package_is_refused_alone() {
    let readme = page("docs/packages/README.md");
    assert!(readme.contains("begins with `{\"failed\":2`"));
    let server = TestServer::new();
    let folder = server.home.path().join("newer");
    std::fs::create_dir(&folder).unwrap();
    for file in [
        "agents.txt",
        "software.toml",
        "knowhow.toml",
        "work.toml",
        "infrastructure.toml",
    ] {
        std::fs::write(folder.join(file), page(&format!("docs/packages/{file}"))).unwrap();
    }
    let run = || {
        let mut command = server.home.command(&["exec", "--in", "agents.txt"]);
        let output = command.current_dir(&folder).output().unwrap();
        String::from_utf8(output.stdout).unwrap()
    };
    let work = page("docs/packages/work.toml");
    let field = "\n[types.task.fields.effort]\ntype = \"duration\"\n";
    for (newer, unknown) in [
        (format!("{work}{field}"), "unknown field type `duration`"),
        (format!("someday = true\n{work}"), "unknown field `someday`"),
    ] {
        std::fs::write(folder.join("work.toml"), newer).unwrap();
        let out = run();
        assert!(out.contains(unknown), "{out}");
        assert!(
            out.lines().last().unwrap().starts_with("{\"failed\":2,"),
            "{out}"
        );
        let packages = server.ok(&["catalog"])["packages"].clone();
        let names = packages.as_array().unwrap().iter();
        let names: Vec<_> = names.map(|one| one["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["core", "infrastructure", "knowhow", "software"]);
    }
    std::fs::write(folder.join("work.toml"), work).unwrap();
    let out = run();
    assert!(
        out.lines().last().unwrap().starts_with("{\"failed\":0,"),
        "{out}"
    );
}

/// The lists need their folder: from another one, the files are not found and nothing is hidden.
#[test]
fn agents_list_needs_its_folder() {
    let server = TestServer::new();
    let list = concat!(env!("CARGO_MANIFEST_DIR"), "/docs/packages/agents.txt");
    let output = server.run(&["exec", "--in", list]);
    let out = String::from_utf8(output.stdout).unwrap();
    assert!(!output.status.success());
    assert!(out.contains("cannot read package file software.toml"));
    assert!(!out.lines().last().unwrap().starts_with("{\"failed\":0,"));
}

/// The skill, followed over MCP in the layout of the guide, with the tools an agent has by default.
#[test]
fn guide_several_agents() {
    use serde_json::{Value, json};
    let skill = page("skills/memi/SKILL.md");
    let home = TestHome::new();
    run_page(&home, START, &agents_commands(), "");
    let mut agent = Agent::start(&home, &["mcp", "--start-server"]);
    let tools = agent.ask(2, "tools/list", json!({}))["result"]["tools"].clone();

    // The skill is for every memory: its tools exist, and it knows nothing about these packages.
    let mut named = std::collections::BTreeSet::new();
    for word in skill.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')) {
        if word.starts_with("memory_") {
            let tools = tools.as_array().unwrap();
            assert!(tools.iter().any(|tool| tool["name"] == word), "{word}");
            named.insert(word);
        }
    }
    assert_eq!(named.len(), 7, "{named:?}");
    let all = agent.call("memory_catalog", json!({}));
    let ours = |list: &str| -> Vec<String> {
        let items = all[list].as_array().unwrap().iter();
        items
            .map(|item| item["name"].as_str().unwrap().to_owned())
            .filter(|name| name != "core" && name != "procedure")
            .collect()
    };
    for name in [ours("packages"), ours("types"), ours("views")].concat() {
        assert!(!skill.contains(&format!("`{name}`")), "{name}");
        assert!(!skill.contains(&format!("\"{name}\"")), "{name}");
    }
    for text in ["machine", "ask_first", "ask_me_first", "`work`", "gotcha"] {
        assert!(!skill.contains(text), "{text}");
    }
    // The packages say the rest: where a task goes, and what waits for a yes.
    let packages = all["packages"].as_array().unwrap();
    let work = packages.iter().find(|p| p["name"] == "work").unwrap();
    assert_eq!(work["bindings"], json!(["work"]));
    for (name, field, said) in [
        ("task", "owner", "such as agent:codex"),
        ("task", "next", "before you stop"),
        ("procedure_step", "ask_me_first", "waits for a yes"),
        ("machine", "ask_first", "before the person has said yes"),
    ] {
        let types = all["types"].as_array().unwrap();
        let found = types.iter().find(|t| t["name"] == name).unwrap();
        let description = found["fields"][field]["description"].as_str().unwrap();
        assert!(description.contains(said), "{name}.{field}: {description}");
    }

    // One memory of each sort, where the packages put it. All are complete.
    let mut save = |arguments: Value| {
        let saved = agent.call("memory_write", arguments);
        let memory = &saved["memory"];
        if !memory["type"].is_null() {
            assert_eq!(memory["validation"]["status"], "complete", "{saved}");
        }
        memory.clone()
    };
    let shop = "project:teashop";
    save(
        json!({"scope": "global", "kind": "preference", "pinned": true, "text": "Never push to main."}),
    );
    save(
        json!({"scope": shop, "kind": "gotcha", "text": "The payment tests fail when two of them run at the same time.",
        "entities": [shop, "task:gift-wrapping"]}),
    );
    save(
        json!({"scope": shop, "type": "decision", "text": "Shipping is free from 45 euros, because parcels cost more now.",
        "fields": {"decided": "2026-12-18", "decided_by": "person:alex"}, "entities": [shop]}),
    );
    save(
        json!({"scope": shop, "type": "procedure", "text": "How a release is made.",
        "fields": {"procedure": "procedure:release", "use_when": "A version is ready"}}),
    );
    save(json!({"scope": shop, "type": "procedure_step",
        "fields": {"procedure": "procedure:release", "position": 10, "action": "Publish it", "ask_me_first": true}}));
    save(
        json!({"scope": "machine:attic", "type": "machine", "text": "The small server under the roof.",
        "fields": {"host": "host:attic", "used_for": "Backups", "reach": "ssh attic", "ask_first": "A restart"}}),
    );
    let task = json!({"task": "task:gift-wrapping", "project": shop, "owner": "agent:codex"});
    let first = save(
        json!({"scope": "work", "type": "task", "text": "Add gift wrapping.", "fields": task}),
    );
    save(
        json!({"scope": "work", "type": "question", "text": "Do we wrap large teas?",
        "fields": {"asked_by": "agent:codex", "about": "task:gift-wrapping", "recommendation": "No, add a ribbon"}}),
    );
    // What comes next goes into the same task, by its ID.
    let again = save(
        json!({"id": first["id"], "expected_version": first["version"],
        "fields": {"next": "Show it in the basket"}}),
    );
    assert_eq!(again["id"], first["id"]);
    assert_eq!(again["fields"]["owner"], "agent:codex", "{again}");
    // Another agent with the same name for a task does not overwrite it.
    let same = json!({"name": "memory_write", "arguments": {"scope": "work", "type": "task",
        "text": "Mine.", "fields": {"task": "task:gift-wrapping", "owner": "agent:claude"}}});
    let refused = agent.ask(4, "tools/call", same);
    assert_eq!(refused["result"]["isError"], true, "{refused}");
    assert!(refused.to_string().contains("conflict"), "{refused}");
    // Every type of these packages was written.
    let mut types = std::collections::BTreeSet::new();
    for name in ["knowhow", "work", "infrastructure"] {
        let shown = agent.call("memory_catalog", json!({"package": name}));
        types.extend(
            shown["types"]
                .as_array()
                .unwrap()
                .iter()
                .map(|t| t["name"].to_string()),
        );
    }
    assert_eq!(types.len(), 6, "{types:?}");
    let written = agent.call(
        "memory_query",
        json!({"scopes": ["*"], "validation": "complete", "limit": 100}),
    );
    let written: std::collections::BTreeSet<_> = written["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["type"].to_string())
        .collect();
    assert_eq!(written, types);

    // When an agent starts: the rules, its open tasks, and what fits the task.
    let rules = agent.call("memory_context", json!({"scopes": ["global", shop]}));
    assert!(rules.to_string().contains("Never push to main."), "{rules}");
    for (owner, count) in [("agent:codex", 1), ("agent:claude", 0)] {
        let tasks = agent.call(
            "memory_query",
            json!({"view": "work.tasks-of", "scopes": ["work"], "parameters": {"owner": owner}}),
        );
        assert_eq!(tasks["items"].as_array().unwrap().len(), count, "{tasks}");
    }
    let brief = agent.call("memory_context", json!({"query": "run the payment tests"}));
    assert!(
        brief
            .to_string()
            .contains("two of them run at the same time"),
        "{brief}"
    );
    // Without a scope, a view looks only in the default scope, as the skill says.
    assert!(skill.contains("looks only in the default scope"));
    for (scopes, count) in [(json!([shop]), 1), (Value::Null, 0)] {
        let mut steps =
            json!({"view": "knowhow.steps", "parameters": {"procedure": "procedure:release"}});
        if !scopes.is_null() {
            steps["scopes"] = scopes;
        }
        let found = agent.call("memory_query", steps);
        assert_eq!(found["items"].as_array().unwrap().len(), count, "{found}");
    }
    let scopes = agent.call("memory_catalog", json!({"section": "scopes"}));
    assert!(scopes["scopes"].to_string().contains(shop), "{scopes}");
    // The other lists of the page Views.
    for (view, parameters) in [
        ("knowhow.gotchas", json!({})),
        ("knowhow.decisions", json!({})),
        ("knowhow.procedures", json!({})),
        ("knowhow.steps", json!({"procedure": "procedure:release"})),
        ("work.open-tasks", json!({})),
        ("work.waiting-for-you", json!({})),
        ("infrastructure.machines", json!({})),
    ] {
        let found = agent.call(
            "memory_query",
            json!({"view": view, "scopes": ["*"], "parameters": parameters}),
        );
        assert_eq!(
            found["items"].as_array().unwrap().len(),
            1,
            "{view}: {found}"
        );
    }
    agent.stop();
    home.run(&["server", "stop"]);
}

/// An MCP client on standard input and output.
struct Agent {
    child: std::process::Child,
    input: std::process::ChildStdin,
    output: std::io::Lines<std::io::BufReader<std::process::ChildStdout>>,
}

impl Agent {
    fn start(home: &TestHome, args: &[&str]) -> Self {
        use std::io::{BufRead, Write};
        let mut child = home
            .command(args)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let input = child.stdin.take().unwrap();
        let output = std::io::BufReader::new(child.stdout.take().unwrap()).lines();
        let mut agent = Self {
            child,
            input,
            output,
        };
        agent.ask(
            1,
            "initialize",
            serde_json::json!({"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"docs","version":"1"}}),
        );
        let ready = serde_json::json!({"jsonrpc":"2.0","method":"notifications/initialized"});
        writeln!(agent.input, "{ready}").unwrap();
        agent
    }

    fn ask(&mut self, id: i64, method: &str, params: serde_json::Value) -> serde_json::Value {
        use std::io::Write;
        let request = serde_json::json!({"jsonrpc":"2.0","id":id,"method":method,"params":params});
        writeln!(self.input, "{request}").unwrap();
        serde_json::from_str(&self.output.next().unwrap().unwrap()).unwrap()
    }

    /// The structured result of a tool that succeeds.
    fn call(&mut self, tool: &str, arguments: serde_json::Value) -> serde_json::Value {
        let params = serde_json::json!({"name": tool, "arguments": arguments});
        let answer = self.ask(3, "tools/call", params);
        assert!(answer["result"]["isError"] != true, "{tool}: {answer}");
        answer["result"]["structuredContent"].clone()
    }

    fn stop(mut self) {
        drop(self.input);
        self.child.wait().unwrap();
    }
}

/// The documented client configuration, used as a client does: start the command and call a tool.
#[test]
fn guide_connect_your_agent() {
    let guide = "docs/guides/connect-your-agent.md";
    let config: serde_json::Value = serde_json::from_str(&tested(guide, "client")).unwrap();
    let entry = &config["mcpServers"]["memi"];
    assert_eq!(entry["command"], "memi");
    let args: Vec<&str> = entry["args"]
        .as_array()
        .unwrap()
        .iter()
        .map(|arg| arg.as_str().unwrap())
        .collect();
    let command = format!("-- memi {}\n", args.join(" "));
    assert_eq!(page(guide).matches(&command).count(), 2);
    assert!(page("README.md").contains(&command));
    // Both pages install the skill in the same way, and no page asks to copy a text. Whoever
    // copies the block runs one command.
    let skill = "```sh\nnpx skills add zatevakhin/memi -g\n```\n\nWith Bun, use `bunx skills add zatevakhin/memi -g` instead.";
    for path in [guide, "README.md", "docs/guides/several-agents.md"] {
        let text = page(path);
        assert!(!text.contains("```markdown"), "{path}");
        assert!(!text.contains("AGENTS.md") && !text.contains("CLAUDE.md"));
        assert_eq!(text.contains(skill), !path.contains("several"), "{path}");
    }
    // QueryMT comes first where agents are named, and before each command for Claude Code.
    let mut pages = vec!["README.md".to_owned(), "docs/reference/mcp.md".to_owned()];
    let guides = concat!(env!("CARGO_MANIFEST_DIR"), "/docs/guides");
    for entry in std::fs::read_dir(guides).unwrap() {
        let name = entry.unwrap().file_name().into_string().unwrap();
        pages.push(format!("docs/guides/{name}"));
    }
    let mut commands = 0;
    for path in &pages {
        let text = page(path);
        let ours = text.find("QueryMT").unwrap_or(usize::MAX);
        for other in ["Claude", "claude mcp", "Codex", "codex mcp", "Cursor"] {
            assert!(
                text.find(other).is_none_or(|at| ours < at),
                "{path}: {other}"
            );
        }
        let mut parts: Vec<_> = text.split("claude mcp add").collect();
        parts.pop();
        commands += parts.len();
        assert!(parts.iter().all(|part| part.contains("QueryMT")), "{path}");
    }
    assert_eq!(commands, 7);
    // Both clients get the same address.
    let other = "docs/guides/other-machines.md";
    let config: serde_json::Value = serde_json::from_str(&tested(other, "address")).unwrap();
    let url = config["mcpServers"]["memi"]["url"].as_str().unwrap();
    assert!(page(other).contains(&format!("--transport http memi {url}\n")));

    let home = TestHome::new();
    let mut agent = Agent::start(&home, &args);
    let tools = agent
        .ask(2, "tools/list", serde_json::json!({}))
        .to_string();
    // The skill names tools and kinds that exist, also without any package.
    let skill = page("skills/memi/SKILL.md");
    // Its description is a trigger. What to do stands in the text.
    let mut lines = skill.lines();
    let description = lines.find_map(|line| line.strip_prefix("description: "));
    let words = description.unwrap().split_whitespace().count();
    assert!(words <= 30, "{words} words");
    for tool in ["memory_context", "memory_recall", "memory_write"] {
        assert!(
            skill.contains(&format!("`{tool}`")) && tools.contains(tool),
            "{tool}"
        );
    }
    for kind in ["preference", "fact", "procedure", "note"] {
        assert!(skill.contains(&format!("`{kind}`")));
        agent.call(
            "memory_write",
            serde_json::json!({"scope": "project:demo", "kind": kind, "text": format!("A {kind} about commits")}),
        );
    }
    let task = serde_json::json!({"query": "prepare the commits"});
    let found = agent.call("memory_context", task.clone()).to_string();
    assert!(found.contains("A preference about commits"), "{found}");
    // A briefing for a task leaves out what is only pinned, so the agent also asks without one.
    let rule = "Answer in short sentences";
    agent.call(
        "memory_write",
        serde_json::json!({"scope": "global", "pinned": true, "text": rule}),
    );
    for (arguments, there) in [(serde_json::json!({}), true), (task, false)] {
        let briefing = agent.call("memory_context", arguments).to_string();
        assert_eq!(briefing.contains(rule), there, "{briefing}");
    }
    assert!(skill.contains("without a `query`"));
    // Without the package `work`, the briefing leaves out unfinished work. The skill asks for it.
    let open = "Open: choose the paper.";
    agent.call(
        "memory_write",
        serde_json::json!({"scope": "project:demo", "kind": "note", "text": open}),
    );
    let found = agent.call(
        "memory_query",
        serde_json::json!({"scopes": ["project:demo"], "kind": "note", "text_contains": "Open:"}),
    );
    assert_eq!(found["items"][0]["text"], open, "{found}");
    agent.stop();
    home.run(&["server", "stop"]);
}

#[test]
fn guide_see_what_it_remembers() {
    let out = run_page(
        &TestHome::new(),
        "memi server start >/dev/null\nmemi write --scope project:demo 'Small commits, please' >/dev/null",
        &tested("docs/guides/see-what-it-remembers.md", ""),
        "",
    );
    // The list, the search and the briefing show it; the last command names its scope.
    assert_eq!(out.matches("Small commits, please").count(), 3, "{out}");
    assert!(
        out.trim_end()
            .lines()
            .last()
            .unwrap()
            .contains("project:demo")
    );
}

#[test]
fn guide_correct_and_remove() {
    let guide = "docs/guides/correct-and-remove.md";
    let out = run_page(
        &TestHome::new(),
        START,
        &tested(guide, ""),
        "memi get \"$ID\" || :",
    );
    assert!(out.contains("\"state\":\"invalidated\"") && out.contains("\"state\":\"forgotten\""));
    let last = out.trim_end().lines().last().unwrap();
    assert!(
        last.contains("\"missing\":[\"") || last.contains("not_found"),
        "{out}"
    );
    // A password: the search finds it in the replaced memory, and what is purged is gone at once.
    let out = run_page(
        &TestHome::new(),
        "memi server start >/dev/null
memi write 'For mail, the old password is tea' >/dev/null
memi write --supersede \"$ID\" 'The new password is coffee' >/dev/null
memi server stop >/dev/null
memi server start >/dev/null
grep -q 'password is coffee' \"$MEMI_HOME\"/memi.db",
        &tested(guide, "secret"),
        // The search index keeps the word as "coffe".
        "! grep -qi 'coffe' \"$MEMI_HOME\"/memi.db* || echo 'still in the files'",
    );
    assert!(!out.contains("still in the files"), "{out}");
    assert!(out.contains("the old password is tea"), "{out}");
    // It is only in an earlier version: that is found too, and the good sentence can come back.
    let out = run_page(
        &TestHome::new(),
        "memi server start >/dev/null
memi write 'the old password is coffee' >/dev/null
memi write --id \"$ID\" --summary Mail 'Mail runs on attic.' >/dev/null",
        &tested(guide, "secret"),
        "memi write 'Mail runs on attic.'
memi server stop >/dev/null
! grep -qi 'coffe' \"$MEMI_HOME\"/memi.db* || echo 'still in the files'",
    );
    let found: serde_json::Value = serde_json::from_str(out.lines().next().unwrap()).unwrap();
    assert_eq!(found["type"], "version", "{out}");
    assert!(out.contains("\"result\":\"created\""), "{out}");
    assert!(!out.contains("still in the files"), "{out}");
}

#[test]
fn guide_back_up_and_import() {
    let guide = "docs/guides/back-up-and-import.md";
    let out = run_page(
        &TestHome::new(),
        "memi server start >/dev/null\nmemi write 'One' >/dev/null",
        &tested(guide, ""),
        "",
    );
    let lines: Vec<serde_json::Value> = out
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(
        (&lines[0]["memories"], &lines[1]["skipped"]),
        (&1.into(), &1.into())
    );
    let out = run_page(
        &TestHome::new(),
        "memi server start >/dev/null\nmkdir notes\necho 'Deploys run on Monday.' > notes/deploy.md\necho 'Two people review.' > notes/review.md",
        &tested(guide, "notes"),
        "memi query --scope project:teashop --text",
    );
    assert_eq!(out.matches("\"created\":2").count(), 2, "{out}");
    assert!(out.contains("Deploys run on Monday."));
}

#[test]
fn guide_add_structure() {
    let guide = "docs/guides/add-structure.md";
    let out = run_page(&TestHome::new(), START, &tested(guide, ""), "");
    let newspaper = out.rfind("service=Newspaper").unwrap();
    assert!(
        newspaper < out.rfind("service=Photo storage").unwrap(),
        "{out}"
    );
    assert!(out.contains("issue: euros: a value is required"), "{out}");
}

/// The way from the page of the ready-made packages to one of them, with the downloaded file alone.
#[test]
fn ready_made_packages() {
    let readme = "docs/packages/README.md";
    let packages = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/packages");
    for entry in std::fs::read_dir(&packages).unwrap() {
        let file = entry.unwrap().file_name().into_string().unwrap();
        if let Some(name) = file.strip_suffix(".toml") {
            let row = format!("| [`{name}`]({file}) | ");
            assert_eq!(page(readme).matches(&row).count(), 1, "{file}");
        }
    }
    // All of them fit into one store.
    let server = TestServer::new();
    for entry in std::fs::read_dir(&packages).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|ext| ext == "toml") {
            starter(&server, path.file_stem().unwrap().to_str().unwrap(), "*");
        }
    }
    let home = TestHome::new();
    std::fs::copy(
        packages.join("commitments.toml"),
        home.path().join("commitments.toml"),
    )
    .unwrap();
    let out = run_page(&home, START, &tested(readme, ""), "");
    let listed = out.lines().skip(3).collect::<Vec<_>>().join("\n");
    assert!(listed.contains("Send Alex the photos"), "{out}");
}

#[test]
fn guide_other_machines_and_keep_it_running() {
    let tokens = tested("docs/guides/other-machines.md", "tokens");
    let out = run_page(
        &TestHome::new(),
        "",
        // The test stays on this machine.
        &tokens.replace("0.0.0.0", "127.0.0.1"),
        "export MEMI_URL=$(memi server status | jq -r '\"http://\" + .http.address')\nmemi stats || echo refused\nMEMI_TOKEN=another-long-secret memi stats\nunset MEMI_URL",
    );
    assert!(
        out.contains("unauthorized") && out.contains("refused"),
        "{out}"
    );
    assert!(
        out.trim_end().ends_with('}') && out.contains("\"total\":0"),
        "{out}"
    );
    #[cfg(feature = "ui")]
    {
        // A server without the page, then the file, then the commands of the guide.
        let guide = page("docs/guides/keep-it-running.md");
        let (_, file) = guide.split_once("```toml\n").unwrap();
        let (file, _) = file.split_once("```").unwrap();
        let out = run_page(
            &TestHome::new(),
            &format!("{START}\nprintf '%s' '{file}' > \"$MEMI_HOME/config.toml\""),
            &tested("docs/guides/keep-it-running.md", "page"),
            "memi server status | jq -c .ui.enabled",
        );
        assert_eq!(out.trim_end().lines().last(), Some("true"), "{out}");
    }
    let home = TestHome::new();
    run_page(
        &home,
        "",
        &tested("docs/guides/keep-it-running.md", "unit"),
        "",
    );
    let unit = home.path().join(".config/systemd/user/memi.service");
    let unit = std::fs::read_to_string(unit).unwrap();
    // The same service as the one in the repository, for a memi that Cargo installed.
    for line in page("contrib/systemd/memi.service").lines() {
        if !line.starts_with('#') && !line.starts_with("ExecStart=") {
            assert!(unit.lines().any(|other| other == line), "{line}");
        }
    }
    assert!(unit.contains("ExecStart=%h/.cargo/bin/memi serve\n"));
}

#[test]
fn guide_troubleshooting() {
    let guide = "docs/guides/troubleshooting.md";
    let out = run_page(&TestHome::new(), START, &tested(guide, ""), "");
    let doctor: serde_json::Value = serde_json::from_str(out.lines().next().unwrap()).unwrap();
    for (name, check) in doctor["checks"].as_object().unwrap() {
        let expected = match name.as_str() {
            "endpoint" | "dimension" | "embeddings" => "warn",
            _ => "ok",
        };
        assert_eq!(check["status"], expected, "{name}");
    }
}

/// `settings.md` shows a file with all defaults: with it, a server has the same settings as without.
#[test]
fn documented_settings_are_the_defaults() {
    let show = |config: Option<String>| {
        let home = TestHome::new();
        if let Some(config) = config {
            std::fs::write(home.path().join("config.toml"), config).unwrap();
        }
        let server = TestServer::start(home, &[], &[]);
        server.ok(&["config", "show"])
    };
    let page = tested("docs/reference/settings.md", "defaults");
    let (plain, documented) = (show(None), show(Some(page)));
    let own = [
        "db",
        "socket",
        "embedding",
        "http_port",
        "http_host",
        "mcp_token",
        "api_token",
        "allowed_scopes",
    ];
    for (name, setting) in plain["server"].as_object().unwrap() {
        if own.contains(&name.as_str()) {
            continue;
        }
        let other = &documented["server"][name];
        assert_eq!(setting["value"], other["value"], "{name}");
        if setting["source"] == "default" {
            assert_eq!(other["source"], "file", "{name} is missing in settings.md");
        }
    }
    for name in ["deadline_secs", "start_server", "default_scope"] {
        assert_eq!(plain[name]["value"], documented[name]["value"], "{name}");
    }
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
    let doc = include_str!("../docs/reference/ui.md");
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

    // The documented port 3040 is replaced by an ephemeral one through the environment.
    let env = [("MEMI_HTTP_PORT", "0")];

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
        "set -o pipefail\nexport MEMI_HTTP_PORT=0\nmemi() { \"$MEMI_BIN\" --deadline 5s \"$@\"; }\n\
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
        results[2]["server"]["http_host"],
        serde_json::json!({"value":"127.0.0.1","source":"default"})
    );
    assert_eq!(
        results[2]["server"]["http_port"],
        serde_json::json!({"value":0,"source":"env"})
    );
    assert_eq!(results[3]["status"]["ui"]["enabled"], true);
    assert_eq!(results[4]["status"]["ui"]["enabled"], true);
    assert_eq!(
        results[4]["status"]["config"]["http_port"],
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

/// The anchor GitHub gives a heading.
fn anchor(heading: &str) -> String {
    heading
        .trim()
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_'))
        .map(|c| if c == ' ' { '-' } else { c })
        .collect()
}

/// Every link and picture in the README, in AGENTS.md and in docs leads somewhere.
#[test]
fn links_resolve() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut pages = vec![root.join("README.md"), root.join("AGENTS.md")];
    let mut folders = vec![root.join("docs")];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|ext| ext == "md") {
                pages.push(path);
            }
        }
    }
    let mut pictures = std::collections::BTreeSet::new();
    for file in &pages {
        let text = std::fs::read_to_string(file).unwrap();
        // QueryMT is new, so the first mention on a page says where to find it.
        if let Some((before, after)) = text.split_once("QueryMT") {
            let linked =
                before.ends_with('[') && after.starts_with("](https://github.com/querymt/querymt)");
            assert!(linked, "{}", file.display());
        }
        for part in text.split("](").skip(1).chain(text.split("src=\"").skip(1)) {
            let target = part.split([')', '"']).next().unwrap();
            if target.contains("://") {
                continue;
            }
            let (path, fragment) = target.split_once('#').unwrap_or((target, ""));
            let path = match path {
                "" => file.clone(),
                path => file.parent().unwrap().join(path),
            };
            assert!(path.exists(), "{}: {target}", file.display());
            if !fragment.is_empty() {
                let text = std::fs::read_to_string(&path).unwrap();
                let found = text
                    .lines()
                    .filter(|line| line.starts_with('#'))
                    .any(|line| anchor(line.trim_start_matches('#')) == fragment);
                assert!(found, "{}: {target}", file.display());
            }
            if path.extension().is_some_and(|ext| ext == "png") {
                assert!(
                    std::fs::metadata(&path).unwrap().len() < 300_000,
                    "{target}"
                );
                pictures.insert(path.canonicalize().unwrap());
            }
        }
    }
    let stored = std::fs::read_dir(root.join("docs/images")).unwrap().count();
    assert_eq!(pictures.len(), stored, "a picture is not used");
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
    // The "Defining and binding" block of docs/reference/packages.md, run as written.
    let doc = include_str!("../docs/reference/packages.md");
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
    // The work history block of docs/reference/packages.md, run as written.
    let doc = include_str!("../docs/reference/packages.md");
    let (_, section) = doc.split_once("Work history, with the").unwrap();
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
    let got: Vec<serde_json::Value> = std::str::from_utf8(&output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let got = &got[2]["memories"][0];
    assert_eq!(got["text"], "Release review");
    assert_eq!(got["relations"]["incoming"][0]["role"], "reviewer", "{got}");
    let graph = server.ok(&["graph", "session:01abcdef-0000-4000-8000-000000000001"]);
    assert_eq!(graph["edges"].as_array().unwrap().len(), 2, "{graph}");
}

#[test]
fn entity_alias_documented_example() {
    let server = TestServer::new();
    // The "Entities" block of docs/reference/packages.md, run as written.
    let doc = include_str!("../docs/reference/packages.md");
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

/// Steps 2 to 5 of `docs/reference/formalization.md`, through the commands this build has: inventory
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
    let doc = include_str!("../docs/reference/query.md");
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

#[cfg(feature = "ui")]
#[test]
fn ui_views_documented_example_matches_an_agent() {
    use serde_json::{Value, json};
    let doc = include_str!("../docs/reference/ui.md");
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
    let server = TestServer::start(TestHome::new(), &["--ui"], &[]);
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
            .post(format!("{}/ui/api/query", server.ui_url()))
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
