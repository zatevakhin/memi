mod support;

use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

use serde_json::Value;
use support::server::{TestHome, TestServer, value};

#[path = "support/fake_embedder.rs"]
mod fake_embedder;
use fake_embedder::FakeEmbedder;

fn docs(server: &TestServer) -> PathBuf {
    let path = server.home.path().join("notes");
    fs::create_dir(&path).unwrap();
    path
}

fn write(root: &Path, path: &str, body: &str) {
    let file = root.join(path);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, body).unwrap();
}

fn sync(server: &TestServer, extra: &[&str]) -> Value {
    let mut args = vec![
        "sources",
        "sync",
        "notes",
        "--source",
        "agentdocs",
        "--scope",
        "myapp",
    ];
    args.extend_from_slice(extra);
    server.ok(&args)
}

fn listed(server: &TestServer) -> Vec<Value> {
    server.ok(&["list", "--scope", "myapp"])["memories"]
        .as_array()
        .unwrap()
        .clone()
}

#[test]
fn first_sync_creates_memories() {
    let server = TestServer::new();
    let root = docs(&server);
    write(&root, "style.md", "style");
    write(&root, "infra/db.md", "database");
    write(&root, ".hidden.md", "ignored");
    write(&root, ".hidden/foo.md", "ignored directory");
    write(&root, "not-markdown.txt", "ignored extension");
    assert_eq!(sync(&server, &[])["created"], 2);
    let mut keys: Vec<_> = listed(&server)
        .into_iter()
        .map(|m| m["managed"]["key"].as_str().unwrap().to_owned())
        .collect();
    keys.sort();
    assert_eq!(
        keys,
        ["agentdocs:workspace:infra/db", "agentdocs:workspace:style"]
    );
    let sources = server.ok(&["sources", "list", "--scope", "myapp"]);
    let source = &sources["sources"][0];
    assert_eq!(source["name"], "agentdocs");
    assert_eq!(source["layer"], "workspace");
    assert_eq!(source["scope"], "myapp");
    assert_eq!(source["counts"]["live"], 2);
    assert!(source["last_synced_at"].is_string());
}

/// DEV-21: linked documents and directories (as dotfile managers create them) are synced, and a
/// link back up the tree is walked once.
#[cfg(unix)]
#[test]
fn linked_documents_are_synced() {
    use std::os::unix::fs::symlink;
    let server = TestServer::new();
    let root = docs(&server);
    let store = server.home.path().join("store");
    write(&store, "style.md", "style");
    write(&store, "shared/db.md", "database");
    symlink(store.join("style.md"), root.join("style.md")).unwrap();
    symlink(store.join("shared"), root.join("infra")).unwrap();
    symlink(&root, root.join("infra-loop")).unwrap();
    symlink(store.join("missing.txt"), root.join("dangling.txt")).unwrap();
    let result = sync(&server, &[]);
    assert_eq!(result["created"], 2, "{result}");
    assert_eq!(result["diagnostics"], serde_json::json!([]));
    let mut keys: Vec<_> = listed(&server)
        .into_iter()
        .map(|m| m["managed"]["key"].as_str().unwrap().to_owned())
        .collect();
    keys.sort();
    assert_eq!(
        keys,
        ["agentdocs:workspace:infra/db", "agentdocs:workspace:style"]
    );
    assert_eq!(sync(&server, &[])["unchanged"], 2);
}

#[test]
fn frontmatter_id_is_normalized() {
    let server = TestServer::new();
    write(&docs(&server), "notes.md", "---\nid: ' Style '\n---\nbody");
    sync(&server, &[]);
    assert_eq!(
        listed(&server)[0]["managed"]["key"],
        "agentdocs:workspace:style"
    );
}

#[test]
fn fields_from_frontmatter() {
    let server = TestServer::new();
    let root = docs(&server);
    write(
        &root,
        "database.md",
        "---\ntitle: DB access\ntags: [db, security]\nimportance: high\nowner: ops\nkind: fact\nentities: [project:database]\npinned: true\ncontent: unused\n---\nbody",
    );
    write(
        &root,
        "fallback.md",
        "---\ncontent: '  some   text  '\nimportance: 0.6\n---\n  \n",
    );
    sync(&server, &[]);
    let list = listed(&server);
    let m = list.iter().find(|m| m["summary"] == "DB access").unwrap();
    assert_eq!(m["topics"], serde_json::json!(["db", "security"]));
    assert_eq!(m["importance"], 0.8);
    assert_eq!(m["metadata"], serde_json::json!({"owner":"ops"}));
    assert_eq!(m["text"], "body");
    assert_eq!(m["kind"], "fact");
    assert_eq!(m["entities"], serde_json::json!(["project:database"]));
    assert_eq!(m["pinned"], true);
    let m = list.iter().find(|m| m["summary"] == "some text").unwrap();
    assert_eq!(m["text"], "  some   text  ");
    assert_eq!(m["importance"], 0.6);
}

#[test]
fn unchanged_resync_writes_nothing() {
    let server = TestServer::new();
    write(&docs(&server), "one.md", "same file");
    sync(&server, &[]);
    let initial = listed(&server);
    let events = server.ok(&["events"]);
    assert_eq!(sync(&server, &[])["unchanged"], 1);
    assert_eq!(listed(&server), initial);
    assert_eq!(server.ok(&["events"]), events);
}

#[test]
fn edited_document_updates_in_place() {
    let embedder = FakeEmbedder::start();
    let home = TestHome::new();
    home.embedding_config(&embedder.url, "");
    let server = TestServer::start(home, &[], &[]);
    let root = docs(&server);
    write(&root, "style.md", "initial style");
    sync(&server, &[]);
    let before = listed(&server).pop().unwrap();
    let id = before["id"].as_str().unwrap();
    server.wait_embedding(id, "embedded");
    server.ok(&[
        "consolidate",
        "--source",
        id,
        "--summary",
        "merged",
        "--insight",
        "a combined insight",
    ]);
    embedder.configure(|behavior| behavior.latency = Duration::from_secs(2));
    write(&root, "style.md", "corrected style");
    assert_eq!(sync(&server, &[])["updated"], 1);
    let after = &server.ok(&["--no-touch", "get", id])["memories"][0];
    assert_eq!(after["id"], id);
    assert_eq!(after["version"], 2);
    assert_eq!(after["text"], "corrected style");
    assert!(after["consolidated_at"].is_null());
    assert_eq!(after["embedding"]["state"], "pending");
    assert_eq!(
        server.ok(&["history", id])["versions"][0]["snapshot"]["text"],
        "initial style"
    );
}

#[test]
fn deleted_file_is_deactivated_then_reactivated() {
    let server = TestServer::new();
    let root = docs(&server);
    write(&root, "style.md", "shared style");
    sync(&server, &[]);
    let memory = listed(&server).pop().unwrap();
    let id = memory["id"].as_str().unwrap();
    fs::remove_file(root.join("style.md")).unwrap();
    assert_eq!(
        sync(&server, &[])["deactivated"],
        serde_json::json!([{"id":id,"reason":"removed"}])
    );
    assert!(listed(&server).is_empty());
    assert_eq!(
        server.ok(&["--no-touch", "get", id])["memories"][0]["state"],
        "inactive"
    );
    write(&root, "style.md", "shared style");
    assert_eq!(sync(&server, &[])["reactivated"], serde_json::json!([id]));
    assert_eq!(listed(&server)[0]["id"], id);
    write(&root, "style.md", "---\nenabled: false\n---\nshared style");
    assert_eq!(
        sync(&server, &[])["deactivated"],
        serde_json::json!([{"id":id,"reason":"disabled"}])
    );
    let status = server.ok(&["sources", "list"]);
    assert_eq!(status["sources"][0]["counts"]["inactive"], 1);
}

#[test]
fn layers_do_not_deactivate_each_other() {
    let server = TestServer::new();
    let root = docs(&server);
    write(&root, "style.md", "global style");
    sync(&server, &["--layer", "global"]);
    let local = server.home.path().join(".agents/memories");
    write(&local, "style.md", "workspace style");
    let second = server.ok(&[
        "sources",
        "sync",
        ".agents/memories",
        "--source",
        "agentdocs",
        "--scope",
        "myapp",
    ]);
    assert_eq!(second["deactivated"], serde_json::json!([]));
    assert_eq!(listed(&server).len(), 2);
    assert_eq!(
        server.ok(&["sources", "list"])["sources"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn user_memories_survive_a_sync() {
    let server = TestServer::new();
    let root = docs(&server);
    let entry = server.ok(&["remember", "ordinary memory", "--scope", "myapp"]);
    assert_eq!(sync(&server, &[])["created"], 0);
    assert_eq!(listed(&server)[0], entry["memory"]);
    write(&root, "copy.md", "ordinary memory");
    assert_eq!(sync(&server, &[])["created"], 1);
    assert!(listed(&server).contains(&entry["memory"]));
}

#[test]
fn one_broken_file() {
    let server = TestServer::new();
    let root = docs(&server);
    write(&root, "first.md", "first memory");
    write(&root, "second.md", "second memory");
    write(&root, "bad.md", "---\nid: broken\nno closing delimiter");
    let output = server.run(&[
        "sources",
        "sync",
        "notes",
        "--source",
        "agentdocs",
        "--scope",
        "myapp",
    ]);
    assert_eq!(output.status.code(), Some(3));
    assert!(String::from_utf8_lossy(&output.stderr).contains("bad.md"));
    let report = value(&output);
    assert_eq!(report["created"], 2);
    assert_eq!(report["skipped"], 1);
    assert_eq!(report["diagnostics"][0]["level"], "error");
    assert!(
        report["diagnostics"][0]["path"]
            .as_str()
            .unwrap()
            .ends_with("bad.md")
    );
    assert_eq!(listed(&server).len(), 2);
}

#[test]
fn broken_file_defers_removals() {
    let server = TestServer::new();
    let root = docs(&server);
    write(&root, "style.md", "shared style");
    write(&root, "keep.md", "kept memory");
    sync(&server, &[]);
    let id = |key: &str| {
        listed(&server)
            .into_iter()
            .find(|m| m["managed"]["key"] == format!("agentdocs:workspace:{key}"))
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let (style, keep) = (id("style"), id("keep"));
    fs::remove_file(root.join("style.md")).unwrap();
    write(&root, "keep.md", "---\nenabled: false\n---\nkept memory");
    write(&root, "bad.md", "---\nid: style\nno closing delimiter");
    let output = server.run(&[
        "sources",
        "sync",
        "notes",
        "--source",
        "agentdocs",
        "--scope",
        "myapp",
    ]);
    assert_eq!(output.status.code(), Some(3));
    assert!(String::from_utf8_lossy(&output.stderr).contains("bad.md"));
    let report = value(&output);
    // The broken file's key is unknown, so no missing key is deactivated as `removed`; an
    // explicit disable still applies.
    assert_eq!(
        report["deactivated"],
        serde_json::json!([{"id":keep,"reason":"disabled"}])
    );
    assert_eq!(report["skipped"], 1);
    assert_eq!(report["diagnostics"][0]["level"], "error");
    assert!(
        report["diagnostics"][0]["path"]
            .as_str()
            .unwrap()
            .ends_with("bad.md")
    );
    assert_eq!(
        server.ok(&["--no-touch", "get", &style])["memories"][0]["state"],
        "live"
    );
    fs::remove_file(root.join("bad.md")).unwrap();
    assert_eq!(
        sync(&server, &[])["deactivated"],
        serde_json::json!([{"id":style,"reason":"removed"}])
    );
}

#[test]
fn unsupported_importance() {
    let server = TestServer::new();
    write(
        &docs(&server),
        "bad.md",
        "---\nimportance: sky-high\n---\nbody",
    );
    let result = sync(&server, &[]);
    assert_eq!(result["created"], 1);
    assert_eq!(result["diagnostics"][0]["level"], "warning");
    assert!(
        result["diagnostics"][0]["path"]
            .as_str()
            .unwrap()
            .ends_with("bad.md")
    );
    assert!(
        result["diagnostics"][0]["message"]
            .as_str()
            .unwrap()
            .contains("sky-high")
    );
    assert_eq!(listed(&server)[0]["importance"], 0.5);
}

#[test]
fn dry_run_writes_nothing() {
    let server = TestServer::new();
    let root = docs(&server);
    for i in 0..3 {
        write(&root, &format!("{i}.md"), "preview text");
    }
    assert_eq!(sync(&server, &["--dry-run"])["created"], 3);
    assert_eq!(server.ok(&["stats"])["total"], 0);
    assert_eq!(
        server.ok(&["sources", "list"])["sources"],
        serde_json::json!([])
    );
    assert_eq!(sync(&server, &[])["created"], 3);
    write(&root, "0.md", "edited preview");
    fs::remove_file(root.join("1.md")).unwrap();
    let before = listed(&server);
    let preview = sync(&server, &["--dry-run"]);
    assert_eq!(preview["updated"], 1);
    assert_eq!(preview["deactivated"].as_array().unwrap().len(), 1);
    assert_eq!(listed(&server), before);
}

#[test]
fn direct_edit_is_refused() {
    let server = TestServer::new();
    let root = docs(&server);
    write(&root, "style.md", "original");
    sync(&server, &[]);
    let before = listed(&server);
    let id = before[0]["id"].as_str().unwrap();
    for args in [
        vec!["update", id, "--text", "x"],
        vec!["update", id, "--pin", "--topic", "x"],
        vec!["supersede", id, "corrected"],
        vec!["invalidate", id],
        vec!["forget", id],
    ] {
        let error = support::server::fault(&server.run(&args), 3, "managed_by_source");
        assert_eq!(error["details"]["key"], "agentdocs:workspace:style");
    }
    assert_eq!(listed(&server), before);
    server.ok(&["update", id, "--text", "forced override", "--force"]);
    assert_eq!(sync(&server, &[])["unchanged"], 1);
    assert_eq!(listed(&server)[0]["text"], "forced override");
    for (command, state) in [
        ("invalidate", "invalidated"),
        ("forget", "forgotten"),
        ("supersede", "superseded"),
    ] {
        let mut args = vec![command, id, "--force"];
        if command == "supersede" {
            args.push("replacement");
        }
        server.ok(&args);
        assert_eq!(
            server.ok(&["--no-touch", "get", id, "--include-forgotten"])["memories"][0]["state"],
            state
        );
        write(&root, "style.md", command);
        assert_eq!(sync(&server, &[])["updated"], 1);
        let restored = &server.ok(&["--no-touch", "get", id])["memories"][0];
        assert_eq!(restored["text"], command);
        assert_eq!(restored["state"], "live");
    }
}

#[test]
fn pinning_is_allowed() {
    let server = TestServer::new();
    let root = docs(&server);
    write(&root, "style.md", "original");
    sync(&server, &[]);
    let memory = listed(&server).pop().unwrap();
    let id = memory["id"].as_str().unwrap();
    assert_eq!(
        server.ok(&["update", id, "--pin"])["memory"]["pinned"],
        true
    );
    write(&root, "style.md", "corrected");
    sync(&server, &[]);
    assert_eq!(listed(&server)[0]["pinned"], true);
    write(&root, "style.md", "---\npinned: false\n---\ncorrected");
    sync(&server, &[]);
    assert_eq!(listed(&server)[0]["pinned"], false);
}

fn export_records(server: &TestServer, extra: &[&str]) -> Vec<Value> {
    let mut args = vec!["export", "--scope", "myapp"];
    args.extend_from_slice(extra);
    let out = server.run(&args);
    assert!(out.status.success(), "{out:?}");
    String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn export_file(from: &TestServer, to: &TestServer, flags: &[&str]) -> PathBuf {
    let file = to.home.path().join("transfer.jsonl");
    let mut args = vec![
        "export",
        "--scope",
        "myapp",
        "--out",
        file.to_str().unwrap(),
    ];
    args.extend_from_slice(flags);
    from.ok(&args);
    file
}

#[test]
fn export_round_trips_through_import() {
    let from = TestServer::new();
    let to = TestServer::new();
    let root = docs(&from);
    write(&root, "managed.md", "original");
    sync(&from, &[]);
    let list = listed(&from);
    let id = list[0]["id"].as_str().unwrap();
    write(&root, "managed.md", "revised");
    sync(&from, &[]);
    let created = from.ok(&["remember", "secondary", "--scope", "myapp"]);
    let other = created["memory"]["id"].as_str().unwrap();
    from.ok(&["link", "add", id, other, "--relation", "related"]);
    from.ok(&["forget", other]);
    assert!(!export_records(&from, &[]).iter().any(|r| r["id"] == other));
    let file = export_file(&from, &to, &["--include-forgotten"]);
    let result = to.ok(&["import", "--in", file.to_str().unwrap()]);
    assert_eq!(result["imported"], 2);
    let a = export_records(&from, &["--include-forgotten"]);
    let b = export_records(&to, &["--include-forgotten"]);
    assert_eq!(a[1..], b[1..]);
    assert!(b.iter().any(|r| r["type"] == "link"));
    assert!(b.iter().any(|r| r["type"] == "version"));
    let events = to.ok(&["events", "--kind", "import.completed"]);
    assert_eq!(events["events"][0]["ids"].as_array().unwrap().len(), 2);
}

#[test]
fn re_import_skips_existing_memories() {
    let from = TestServer::new();
    let to = TestServer::new();
    let result = from.ok(&["remember", "movable memory", "--scope", "myapp"]);
    let id = result["memory"]["id"].as_str().unwrap();
    let file = export_file(&from, &to, &[]);
    let args = ["import", "--in", file.to_str().unwrap()];
    assert_eq!(to.ok(&args)["imported"], 1);
    assert_eq!(to.ok(&args)["skipped"], 1);
    assert_eq!(to.ok(&["stats"])["total"], 1);
    to.ok(&["update", id, "--text", "local edit"]);
    assert_eq!(
        to.ok(&[
            "import",
            "--in",
            file.to_str().unwrap(),
            "--on-conflict",
            "replace"
        ])["replaced"],
        1
    );
    assert_eq!(listed(&to)[0]["text"], "movable memory");
}

#[test]
fn different_model_re_embeds() {
    let embedder = FakeEmbedder::start();
    let home = TestHome::new();
    home.embedding_config(&embedder.url, "dims = 768");
    let from = TestServer::start(home, &[], &[]);
    let record = from.ok(&[
        "remember",
        "transfer with vectors",
        "--scope",
        "myapp",
        "--wait",
        "10s",
    ]);
    let id = record["memory"]["id"].as_str().unwrap();
    let same_home = TestHome::new();
    same_home.embedding_config(&embedder.url, "dims = 768");
    let same = TestServer::start(same_home, &[], &[]);
    let file = export_file(&from, &same, &["--include-vectors"]);
    let before = embedder.requests().len();
    assert_eq!(
        same.ok(&["import", "--in", file.to_str().unwrap(), "--wait", "10s"])["embeddings"]["embedded"],
        1
    );
    assert_eq!(embedder.requests().len(), before);
    assert_eq!(
        export_records(&from, &["--include-vectors"])[1..],
        export_records(&same, &["--include-vectors"])[1..]
    );
    let different_home = TestHome::new();
    different_home.embedding_config(&embedder.url, "dims = 256");
    let different = TestServer::start(different_home, &[], &[]);
    embedder.configure(|behavior| behavior.latency = Duration::from_secs(2));
    assert_eq!(
        different.ok(&["import", "--in", file.to_str().unwrap()])["imported"],
        1
    );
    assert_eq!(
        different.ok(&["--no-touch", "get", id])["memories"][0]["embedding"]["state"],
        "pending"
    );
    assert!(
        !export_records(&different, &["--include-vectors"])
            .iter()
            .any(|r| r["type"] == "vectors")
    );

    let waiting_home = TestHome::new();
    waiting_home.embedding_config(&embedder.url, "dims = 256");
    let waiting = TestServer::start(waiting_home, &[], &[]);
    embedder.configure(|behavior| behavior.latency = Duration::from_millis(100));
    let result = waiting.ok(&["import", "--in", file.to_str().unwrap(), "--wait", "10s"]);
    assert_eq!(result["imported"], 1);
    assert_eq!(result["embeddings"]["embedded"], 1);
    assert_eq!(
        waiting.ok(&["--no-touch", "get", id])["memories"][0]["embedding"]["state"],
        "embedded"
    );
}

/// DEV-23: an interrupted import can commit a memory without the version and vector records of a
/// later batch; a skip-mode rerun of the same export must restore them.
#[test]
fn skip_replay_restores_versions_and_vectors() {
    let embedder = FakeEmbedder::start();
    let home = TestHome::new();
    home.embedding_config(&embedder.url, "dims = 256");
    let from = TestServer::start(home, &[], &[]);
    let created = from.ok(&["remember", "first text", "--scope", "myapp"]);
    let id = created["memory"]["id"].as_str().unwrap();
    from.ok(&["update", id, "--text", "second text", "--wait", "10s"]);
    let to_home = TestHome::new();
    to_home.embedding_config(&embedder.url, "dims = 256");
    let to = TestServer::start(to_home, &[], &[]);
    let file = export_file(&from, &to, &["--include-vectors"]);
    let full = fs::read_to_string(&file).unwrap();
    assert!(full.contains(r#""type":"version""#) && full.contains(r#""type":"vectors""#));
    // The first committed batch of an interrupted run: header, scope and memory only.
    let partial = to.home.path().join("partial.jsonl");
    let head = full
        .lines()
        .filter(|line| {
            !line.contains(r#""type":"version""#) && !line.contains(r#""type":"vectors""#)
        })
        .map(|line| format!("{line}\n"))
        .collect::<String>();
    fs::write(&partial, head).unwrap();
    // Keep the worker's own request in flight so the rerun's vectors are what embed it.
    embedder.configure(|behavior| behavior.latency = Duration::from_secs(5));
    assert_eq!(
        to.ok(&["import", "--in", partial.to_str().unwrap()])["imported"],
        1
    );
    assert_eq!(
        to.ok(&["history", id])["versions"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    let rerun = to.ok(&["import", "--in", file.to_str().unwrap()]);
    assert_eq!(rerun["skipped"], 1);
    assert_eq!(
        to.ok(&["history", id])["versions"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        to.ok(&["--no-touch", "get", id])["memories"][0]["embedding"]["state"],
        "embedded"
    );
    assert_eq!(
        export_records(&from, &["--include-vectors"])[1..],
        export_records(&to, &["--include-vectors"])[1..]
    );
    // A third run changes nothing.
    assert_eq!(
        to.ok(&["import", "--in", file.to_str().unwrap()])["skipped"],
        1
    );
    assert_eq!(
        to.ok(&["history", id])["versions"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn export_to_standard_output_or_a_file() {
    let server = TestServer::new();
    server.ok(&["remember", "portable text", "--scope", "myapp"]);
    let stdout = export_records(&server, &[]);
    let path = export_file(&server, &server, &[]);
    let records: Vec<Value> = fs::read_to_string(path)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(stdout[0]["type"], "header");
    assert_eq!(stdout[1..], records[1..]);
    assert_eq!(stdout.len(), 3); // no extra `done` record
}

#[test]
fn document_with_an_invalid_entity() {
    let server = TestServer::new();
    let root = docs(&server);
    write(&root, "style.md", "shared style");
    write(&root, "keep.md", "kept memory");
    sync(&server, &[]);
    let style = || {
        listed(&server)
            .into_iter()
            .find(|m| m["managed"]["key"] == "agentdocs:workspace:style")
            .unwrap()
    };
    let before = style();
    write(
        &root,
        "style.md",
        "---\nentities: [Node1]\n---\nshared style, edited",
    );
    let output = server.run(&[
        "sources",
        "sync",
        "notes",
        "--source",
        "agentdocs",
        "--scope",
        "myapp",
    ]);
    assert_eq!(output.status.code(), Some(3));
    let report = value(&output);
    let diagnostic = report["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["path"].as_str().unwrap().ends_with("style.md"))
        .unwrap_or_else(|| panic!("{report}"))
        .clone();
    assert_eq!(diagnostic["level"], "error");
    assert!(
        diagnostic.to_string().contains("entity_untyped"),
        "{diagnostic}"
    );
    let after = style();
    assert_eq!(after["id"], before["id"]);
    assert_eq!(after["version"], before["version"]);
    assert_eq!(after["state"], "live");
    assert_eq!(after["text"], before["text"]);
    assert_eq!(listed(&server).len(), 2);
}
