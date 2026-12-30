mod support;

use support::server::{TestHome, TestServer};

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

/// The file for authors of converters, imported as the page says.
#[test]
fn handwritten_export_format_example() {
    let server = TestServer::new();
    let doc = page("docs/reference/export-format.md");
    let (_, block) = doc.split_once("```jsonl\n").unwrap();
    let (jsonl, tail) = block.split_once("```").unwrap();
    let (_, block) = tail.split_once("```sh\n").unwrap();
    let (command, _) = block.split_once("```").unwrap();
    std::fs::write(server.home.path().join("notes.jsonl"), jsonl).unwrap();
    let script = format!("memi() {{ \"$MEMI_BIN\" \"$@\"; }}\n{command}");
    let output = server.home.run_script(&script);
    assert_eq!(support::server::ok(&output)["imported"], 1);
    let memory = &server.ok(&["query", "--scope", "notes"])["items"][0];
    assert_eq!(memory["text"], "Use short, focused commits.");
    assert_eq!(memory["kind"], "preference");
    let got = server.ok(&["get", memory["id"].as_str().unwrap()]);
    let about = &got["memories"][0]["relations"]["outgoing"][0];
    assert_eq!(about["relation"], "about", "{got}");
    assert_eq!(about["entity"]["key"], "person:alex");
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

/// The quick start without an agent. The memi of this build stands in for the installed one.
#[cfg(feature = "ui")]
#[test]
fn readme_quickstart() {
    let readme = page("README.md");
    let (_, step) = readme
        .split_once("**1. Install and start memi**\n\n```sh\n")
        .unwrap();
    let (commands, _) = step.split_once("```").unwrap();
    let start = commands
        .strip_prefix("cargo install memi --locked\n")
        .unwrap();
    let (_, write) = readme.split_once("No agent yet? Run `").unwrap();
    let (write, _) = write.split_once('`').unwrap();
    let out = run_page(
        &TestHome::new(),
        "",
        &format!("{start}{write}"),
        "memi server status | jq -er .ui.url\nmemi recall --text commits",
    );
    assert!(out.contains("\nhttp://127.0.0.1:"), "{out}");
    // The search shows it; the answer to `write` is JSON and has no tab.
    assert!(out.contains("\tI like small commits."), "{out}");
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

/// `agents.txt` in a store with a memory of the reader, twice.
#[test]
fn agents_list_sets_up_the_layout() {
    let commands = agents_commands();
    let command = commands.strip_prefix("cd docs/packages\n").unwrap();
    let out = run_page(
        &TestHome::new(),
        "memi server start >/dev/null\nmemi write 'Mine' >/dev/null",
        &format!("{commands}{command}"),
        "memi query --text",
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
}

/// What the guide promises, over MCP: another agent goes on where the first one stopped.
#[test]
fn guide_several_agents() {
    use serde_json::json;
    let home = TestHome::new();
    run_page(&home, START, &agents_commands(), "");
    let mut first = Agent::start(&home, &["mcp", "--start-server"]);
    let shop = "project:teashop";
    first.call(
        "memory_write",
        json!({"scope": shop, "kind": "gotcha", "text": "The payment tests fail when two of them run at the same time."}),
    );
    let machine = json!({"scope": "machine:attic", "type": "machine", "fields": {"host": "host:attic",
        "used_for": "Backups", "reach": "ssh attic", "ask_first": "A restart"}});
    let task = json!({"scope": "work", "type": "task", "text": "Add gift wrapping.",
        "fields": {"task": "task:gift-wrapping", "project": shop, "owner": "agent:codex"}});
    first.call("memory_write", machine);
    let task = first.call("memory_write", task)["memory"].clone();
    // What comes next goes into the same task, by its ID.
    let next = json!({"id": task["id"], "expected_version": task["version"], "fields": {"next": "Show it in the basket"}});
    let again = first.call("memory_write", next);
    assert_eq!(again["memory"]["id"], task["id"]);
    first.stop();

    let mut other = Agent::start(&home, &["mcp", "--start-server"]);
    let brief = other.call("memory_context", json!({"query": "run the payment tests"}));
    assert!(brief.to_string().contains("two of them run"), "{brief}");
    // A task of its own with the same name does not overwrite the first one.
    let same = json!({"name": "memory_write", "arguments": {"scope": "work", "type": "task",
        "text": "Mine.", "fields": {"task": "task:gift-wrapping", "owner": "agent:claude"}}});
    let refused = other.ask(4, "tools/call", same);
    assert_eq!(refused["result"]["isError"], true, "{refused}");
    assert!(refused.to_string().contains("conflict"), "{refused}");
    let mut only = |view: &str| {
        let found = other.call("memory_query", json!({"view": view, "scopes": ["*"]}));
        assert_eq!(found["items"].as_array().unwrap().len(), 1, "{found}");
        found["items"][0].clone()
    };
    only("knowhow.gotchas");
    for view in ["infrastructure.machines", "work.open-tasks"] {
        let found = only(view);
        assert_eq!(found["validation"]["status"], "complete", "{found}");
    }
    let kept = &only("work.open-tasks")["fields"];
    assert_eq!(kept["owner"], "agent:codex", "{kept}");
    assert_eq!(kept["next"], "Show it in the basket", "{kept}");
    other.stop();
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

/// Each documented way to start memi for a client, used as a client does: what the first session
/// saves, the later ones find.
#[test]
fn guide_connect_your_agent() {
    use serde_json::json;
    let guide = "docs/guides/connect-your-agent.md";
    let config: serde_json::Value = serde_json::from_str(&tested(guide, "client")).unwrap();
    let entry = &config["mcpServers"]["memi"];
    assert_eq!(entry["command"], "memi");
    let args = entry["args"].as_array().unwrap().iter();
    let args: Vec<&str> = args.map(|arg| arg.as_str().unwrap()).collect();
    let home = TestHome::new();
    let mut agent = Agent::start(&home, &args);
    agent.call(
        "memory_write",
        json!({"scope": "project:demo", "kind": "preference", "text": "I like small commits"}),
    );
    // A briefing for a task leaves out what is only pinned, so the agent also asks without one.
    let rule = "Answer in short sentences";
    agent.call(
        "memory_write",
        json!({"scope": "global", "pinned": true, "text": rule}),
    );
    for (arguments, there) in [
        (json!({}), true),
        (json!({"query": "prepare the commits"}), false),
    ] {
        let briefing = agent.call("memory_context", arguments).to_string();
        assert_eq!(briefing.contains(rule), there, "{briefing}");
    }
    agent.stop();
    // The commands for Claude Code and Codex.
    let pages = [page(guide), page("README.md")].concat();
    let commands: Vec<_> = pages.split(" mcp add ").skip(1).collect();
    assert!(!commands.is_empty());
    for command in commands {
        let (_, args) = command
            .lines()
            .next()
            .unwrap()
            .split_once(" -- memi ")
            .unwrap();
        let mut agent = Agent::start(&home, &args.split(' ').collect::<Vec<_>>());
        let found = agent.call("memory_context", json!({"query": "prepare the commits"}));
        assert!(found.to_string().contains("small commits"), "{found}");
        agent.stop();
    }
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
fn documented_okf_reference_workflow() {
    let records = "docs/reference/records.md";
    let out = run_page(
        &TestHome::new(),
        START,
        &tested(records, "keep-a-reference"),
        "",
    );
    let rows: Vec<serde_json::Value> = out
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(rows[0]["memory"]["id"], rows[1]["memory"]["id"]);
    assert!(rows[0]["memory"]["text"].is_null());
    assert_eq!(rows[1]["memory"]["summary"], "Field guide");
    assert_eq!(
        rows[1]["memory"]["text"],
        "Use the checklist before leaving."
    );
    let out = run_page(
        &TestHome::new(),
        START,
        &tested(records, "review-okf-reference"),
        "",
    );
    assert!(out.contains("Net sales [outdated]"), "{out}");
    let reviewed = out
        .lines()
        .rev()
        .find_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .unwrap();
    assert_eq!(reviewed["memory"]["fields"]["outdated"], false);
    assert_eq!(reviewed["memory"]["summary"], "Net sales");
    assert_eq!(
        reviewed["memory"]["text"],
        "Use this when comparing quarters."
    );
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

fn starter(server: &TestServer, name: &str, pattern: &str) {
    let file = format!("{}/docs/packages/{name}.toml", env!("CARGO_MANIFEST_DIR"));
    server.ok(&["package", "apply", "--in", &file]);
    server.ok(&["package", "bind", name, pattern]);
}

#[test]
fn documented_saved_json_view_round_trips() {
    let home = TestHome::new();
    let commands = tested("docs/reference/query.md", "saved-json-view");
    let out = run_page(
        &home,
        START,
        &commands,
        "memi saved add retrieved.json --scope personal",
    );
    assert!(out.contains("local.follow-up"), "{out}");
}

/// The way from the page of the ready-made packages to one of them, with the downloaded file alone.
#[test]
fn ready_made_packages() {
    let readme = "docs/packages/README.md";
    let packages = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/packages");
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
        "printf '[server]\\nui = true\\n' > \"$MEMI_HOME/config.toml\"",
        // The test stays on this machine.
        &tokens.replace("0.0.0.0", "127.0.0.1"),
        "memi server status | jq -r '\"page: \\(.ui.enabled)\"'\nexport MEMI_URL=$(memi server status | jq -r '\"http://\" + .http.address')\nmemi stats || echo refused\nMEMI_TOKEN=another-long-secret memi stats\nunset MEMI_URL",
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
        // `--ui=false` wins over the settings.
        assert!(out.contains("page: false\n"), "{out}");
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

#[test]
fn embedding_docs_minimal_local_setup() {
    use support::server::{fault, ok};

    let home = TestHome::new();
    let command = tested("docs/guides/search-by-meaning.md", "local-init");
    let args: Vec<_> = command
        .trim()
        .strip_prefix("memi ")
        .expect("a memi command")
        .split_whitespace()
        .collect();
    ok(&home.run(&args));
    let path = home.path().join("config.toml");
    let original = std::fs::read_to_string(&path).unwrap();
    let shown = ok(&home.run(&["config", "show"]));
    let embedding = &shown["embedding"];
    assert_eq!(embedding["provider"]["value"], "local");
    assert_eq!(
        embedding["model"]["value"],
        "ggml-org/embeddinggemma-2-GGUF"
    );
    assert_eq!(embedding["file"]["value"], "embeddinggemma-2-Q8_0.gguf");
    assert_eq!(embedding["device"]["value"], "auto");
    assert_eq!(embedding["auto_download"]["value"], true);
    assert_eq!(embedding["idle_timeout"]["value"], "10m");
    assert!(embedding.get("url").is_none());
    fault(&home.run(&args), 1, "invalid_config");
    assert_eq!(std::fs::read_to_string(path).unwrap(), original);
    assert!(!home.path().join("models").exists());
}

#[test]
fn embedding_docs_exact_file_and_cpu_only() {
    use support::server::ok;

    let home = TestHome::new();
    let config = tested("docs/reference/embeddings.md", "local-cpu-offline");
    std::fs::write(home.path().join("config.toml"), config).unwrap();
    let shown = ok(&home.run(&["config", "show"]));
    let embedding = &shown["embedding"];
    assert_eq!(embedding["provider"]["value"], "local");
    assert_eq!(
        embedding["model"]["value"],
        "ggml-org/embeddinggemma-2-GGUF"
    );
    assert_eq!(embedding["file"]["value"], "embeddinggemma-2-Q8_0.gguf");
    assert_eq!(embedding["device"]["value"], "cpu");
    assert_eq!(embedding["auto_download"]["value"], false);
    assert!(embedding.get("url").is_none());
    assert!(!home.path().join("models").exists());
}

#[cfg(feature = "llama")]
#[test]
fn embedding_docs_inspect_local_status() {
    let (home, _) = TestHome::local_gguf("cpu");
    let server = TestServer::start(home, &[], &[]);
    server.ok(&["write", "A fixture record", "--wait", "5s"]);
    let commands = tested("docs/reference/embeddings.md", "local-status");
    for (line, nested) in commands.lines().zip([false, true]) {
        let args: Vec<_> = line
            .strip_prefix("memi ")
            .unwrap()
            .split_whitespace()
            .collect();
        let shown = server.ok(&args);
        let status = if nested { &shown["embedding"] } else { &shown };
        assert_eq!(status["provider"], "local");
        assert_eq!(status["engine"], "llama.cpp");
        assert_eq!(status["model_state"], "ready");
        assert_eq!(status["requested_device"], "cpu");
        assert_eq!(status["device"], "cpu");
        assert_eq!(status["backend"], "cpu");
        assert_eq!(status["embedded"], 1);
        assert_eq!(status["reembedding"], false);
        assert!(status["fallback_reason"].is_null());
    }
    assert_eq!(commands.lines().count(), 2);
}

#[test]
fn embedding_docs_retired_presets_have_migration_guidance() {
    use support::server::{fault, ok};

    let home = TestHome::new();
    let reference = "docs/reference/embeddings.md";
    let migrated = tested(reference, "migrated-http-alias");
    let path = home.path().join("config.toml");
    std::fs::write(&path, &migrated).unwrap();
    let shown = ok(&home.run(&["config", "show"]));
    let embedding = &shown["embedding"];
    assert_eq!(embedding["provider"]["value"], "http");
    assert_eq!(embedding["model"]["value"], "my-embedder");
    assert_eq!(
        embedding["query_template"]["value"],
        "task: search result | query: {text}"
    );
    assert_eq!(
        embedding["document_template"]["value"],
        "title: {title} | text: {text}"
    );
    assert_eq!(embedding["dims"]["value"], 768);
    assert_eq!(embedding["chunk_chars"]["value"], 1500);
    assert!(embedding.get("preset").is_none());

    let flag = home.run(&["config", "init", "--preset", "embeddinggemma-2", "--force"]);
    assert!(
        fault(&flag, 1, "invalid_config")
            .to_string()
            .contains("--model")
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), migrated);
    let env = home
        .command(&["config", "show"])
        .env("MEMI_EMBEDDING_PRESET", "embeddinggemma-2")
        .output()
        .unwrap();
    assert!(
        fault(&env, 1, "invalid_config")
            .to_string()
            .contains("MEMI_EMBEDDING_MODEL")
    );
    std::fs::write(path, format!("{migrated}preset = 'embeddinggemma-2'\n")).unwrap();
    let file = fault(&home.run(&["config", "show"]), 1, "invalid_config").to_string();
    assert!(file.contains("embedding.model") && file.contains("templates"));
}

#[test]
fn documented_lua_expression_is_not_an_installation() {
    let home = TestHome::new();
    let page = "docs/reference/lua.md";
    std::fs::write(home.path().join("config.toml"), tested(page, "lua-opt-in")).unwrap();
    let mut server = TestServer::start(home.clone(), &[], &[]);
    let catalog = server.ok(&["catalog", "--scope", "demo"]);
    let stats = server.ok(&["stats", "--scope", "demo"]);
    let commands = tested(page, "lua-expression");
    let output = home.run_script(&format!(
        "set -o pipefail\nmemi() {{ \"$MEMI_BIN\" --deadline 5s \"$@\"; }}\n{commands}"
    ));
    if cfg!(feature = "lua") {
        assert_eq!(
            support::server::ok(&output),
            serde_json::json!({"ok":true,"value":42})
        );
    } else {
        support::server::fault(&output, 2, "lua_unavailable");
    }
    assert!(server.stop().success());
    let server = TestServer::start(home, &[], &[]);
    assert_eq!(server.ok(&["catalog", "--scope", "demo"]), catalog);
    assert_eq!(server.ok(&["stats", "--scope", "demo"]), stats);
    assert_eq!(server.ok(&["events"])["events"], serde_json::json!([]));
}

#[cfg(feature = "lua")]
#[test]
fn documented_saved_programs_survive_without_their_files() {
    use serde_json::json;
    use support::server::ok;

    let home = TestHome::new();
    let page = "docs/reference/lua.md";
    std::fs::write(home.path().join("config.toml"), tested(page, "lua-opt-in")).unwrap();
    let commands = tested(page, "saved-programs-publish");
    let mut server = TestServer::start(home.clone(), &[], &[]);
    let published = home.run_script(&format!(
        "set -eo pipefail\nmemi() {{ \"$MEMI_BIN\" --deadline 5s \"$@\"; }}\n{commands}"
    ));
    assert!(published.status.success(), "{published:?}");
    assert!(server.stop().success());
    let server = TestServer::start(home.clone(), &[], &[]);
    let records = || {
        server.ok(&["query", "--scope", "demo"])["items"]
            .as_array()
            .unwrap()
            .len()
    };
    assert_eq!(
        records(),
        1,
        "saving the operation did not write a second note"
    );
    for (flag, name, key, needle) in [
        ("--view", "local.note-count", "views", "memi.query"),
        ("--operation", "local.add-note", "operations", "memi.write"),
    ] {
        let detail = server.ok(&["catalog", "--scope", "demo", flag, name]);
        assert_eq!(detail[key][0]["available"], true);
        assert_eq!(detail[key][0]["version"], 1);
        assert!(detail[key][0]["lua"].as_str().unwrap().contains(needle));
    }
    let request = |marker| {
        let commands = tested(page, marker);
        home.run_script(&format!(
            "set -eo pipefail\nmemi() {{ \"$MEMI_BIN\" --deadline 5s \"$@\"; }}\n{commands}"
        ))
    };
    assert_eq!(ok(&request("saved-programs-query"))["value"], json!(1));
    let preview = ok(&request("saved-programs-preview"));
    assert_eq!(preview["committed"], false);
    assert_eq!(preview["changes"].as_array().unwrap().len(), 1);
    assert_eq!(records(), 1, "preview never adds a record");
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
    for (name, setting) in plain["server"]["lua"].as_object().unwrap() {
        let other = &documented["server"]["lua"][name];
        assert_eq!(setting["value"], other["value"], "lua.{name}");
        assert_eq!(
            other["source"], "file",
            "lua.{name} is missing in settings.md"
        );
    }
    for name in ["deadline_secs", "start_server", "default_scope"] {
        assert_eq!(plain[name]["value"], documented[name]["value"], "{name}");
    }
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
    let lua_reference = root.join("docs/reference/lua.md");
    for file in &pages {
        let text = std::fs::read_to_string(file).unwrap();
        let dialect = "Luau";
        let expected = usize::from(*file == lua_reference);
        assert_eq!(
            text.matches(dialect).count(),
            expected,
            "{}",
            file.display()
        );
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
        }
    }
}
