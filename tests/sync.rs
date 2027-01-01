mod support;

use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

use serde_json::{Value, json};
use support::server::{TestHome, TestServer, fault, value};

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

/// The listed memories, without their `neighbours` summary.
fn listed(server: &TestServer) -> Vec<Value> {
    let mut items = server.ok(&["query", "--scope", "myapp"])["items"]
        .as_array()
        .unwrap()
        .clone();
    for item in &mut items {
        item.as_object_mut().unwrap().remove("neighbours");
    }
    items
}

#[test]
fn okf_sync_is_explicit_and_keeps_only_reference_data() {
    let server = TestServer::new();
    let root = docs(&server);
    write(
        &root,
        "index.md",
        "---\nokf_version: future\ntype: ignored\n---\n",
    );
    for path in [
        "metrics/index.md",
        "log.md",
        "metrics/log.md",
        ".hidden.md",
        "asset.txt",
    ] {
        write(&root, path, "---\ntype: ignored\n---\n");
    }
    for i in 0..20 {
        write(&root, &format!("plain-{i}.md"), "# NOT A TITLE");
    }
    write(
        &root,
        "metrics/Net sales.md",
        "---\ntype: Metric\ntitle: Sales\ndescription: Sales less returns\ntags: sessions, storage\nverified: 2026-01-01\ngenerated: true\nstale_after: 3\nid: ignored\nenabled: false\npinned: true\nimportance: 0.25\ncontent: PRIVATE SETTINGS\n---\n# PRIVATE HEADING\nPRIVATE BODY",
    );
    write(
        &root,
        "Other.md",
        "\u{feff}---\ntype: Service\n---\n# PRIVATE HEADING",
    );
    let ordinary = server.run(&[
        "sources", "sync", "notes", "--source", "other", "--scope", "myapp",
    ]);
    assert_eq!(ordinary.status.code(), Some(1));
    assert!(
        value(&ordinary)["error"]["message"]
            .as_str()
            .unwrap()
            .contains("--format okf")
    );
    let preview = sync(&server, &["--format", "okf", "--dry-run"]);
    assert_eq!(preview["created"], 2);
    assert!(listed(&server).is_empty());
    let result = sync(
        &server,
        &["--format", "okf", "--base-url", "https://example.org/docs/"],
    );
    assert_eq!(result["created"], 2);
    assert_eq!(result["missing_type"], 20);
    assert!(result["diagnostics"].to_string().contains("future"));
    let rows = server.ok(&["query", "--scope", "myapp", "--topic", "okf:Metric"]);
    let page = &rows["items"][0];
    assert_eq!(page["type"], "reference");
    assert_eq!(page["summary"], "Sales");
    assert_eq!(page["topics"], json!(["sessions, storage", "okf:Metric"]));
    assert_eq!(
        page["fields"]["place"],
        "https://example.org/docs/metrics/Net%20sales.md"
    );
    assert_eq!(page["fields"]["author_description"], "Sales less returns");
    assert_eq!(page["pinned"], false);
    assert_eq!(
        page["metadata"],
        json!({"okf":{"verified":"2026-01-01","generated":true,"stale_after":3}})
    );
    assert!(page["text"].is_null());
    assert!(!page.to_string().contains("PRIVATE"));
    let local = sync(&server, &["--format", "okf"]);
    assert_eq!(local["updated"], 2);
    let rows = listed(&server);
    let other = rows.iter().find(|row| row["summary"] == "Other").unwrap();
    assert_eq!(
        other["fields"]["place"],
        root.join("Other.md").to_str().unwrap()
    );
    assert!(other["fields"]["author_description"].is_null());
    assert!(other["text"].is_null());
    for index in [
        "---\nokf_version: null\n---\n",
        "\u{feff}---\nokf_version: 0.3\n---\n",
        "---\nokf_version: 0.3\ntags: [\n---\n",
    ] {
        write(&root, "index.md", index);
        let ordinary = server.run(&[
            "sources", "sync", "notes", "--source", "other", "--scope", "myapp",
        ]);
        assert_eq!(ordinary.status.code(), Some(1), "{index}");
        assert_eq!(listed(&server), rows);
    }
}

#[test]
fn okf_sync_never_adopts_an_imported_reference() {
    let from = TestServer::new();
    let to = TestServer::new();
    from.ok(&[
        "write",
        "--scope",
        "myapp",
        "--type",
        "reference",
        "--summary",
        "Original",
        "--fields",
        r#"{"place":"https://example.org/page.md"}"#,
        "Local summary",
    ]);
    let file = export_file(&from, &to, &[]);
    to.ok(&["import", "--in", file.to_str().unwrap()]);
    let imported = listed(&to).pop().unwrap();
    let manual = to.ok(&[
        "write",
        "--scope",
        "myapp",
        "--type",
        "reference",
        "--fields",
        r#"{"place":"https://example.org/adopt.md"}"#,
        "Hand-written summary",
        "--pin",
    ]);
    let id = manual["memory"]["id"].as_str().unwrap();
    let before = listed(&to);
    let root = docs(&to);
    write(&root, "page.md", "---\ntype: Page\n---\n");
    write(&root, "adopt.md", "---\ntype: Page\ntitle: Adopted\n---\n");
    let args = [
        "sources",
        "sync",
        "notes",
        "--source",
        "docs",
        "--scope",
        "myapp",
        "--format",
        "okf",
        "--base-url",
        "https://example.org/",
    ];
    let preview = to.run(&[args.as_slice(), &["--dry-run"]].concat());
    assert_eq!(preview.status.code(), Some(3));
    assert_eq!(listed(&to), before);
    let applied = to.run(&args);
    assert_eq!(applied.status.code(), Some(3));
    for result in [value(&preview), value(&applied)] {
        assert_eq!(result["adopted"], json!([id]));
        assert_eq!(result["diagnostics"].as_array().unwrap().len(), 1);
        assert_eq!(result["diagnostics"][0]["code"], "conflict");
        let message = result["diagnostics"][0]["message"].as_str().unwrap();
        assert!(message.contains(imported["id"].as_str().unwrap()));
        assert!(
            message.contains("JSONL") && message.contains("another scope"),
            "{message}"
        );
    }
    let after = listed(&to);
    assert_eq!(after.len(), 2);
    assert!(after.contains(&imported));
    let adopted = after.iter().find(|row| row["id"] == id).unwrap();
    assert_eq!(adopted["summary"], "Adopted");
    assert_eq!(adopted["text"], "Hand-written summary");
    assert_eq!(adopted["pinned"], true);
}

#[test]
fn okf_sync_resolves_path_before_place_and_never_merges() {
    let server = TestServer::new();
    let root = docs(&server);
    let manual = server.ok(&[
        "write",
        "--scope",
        "myapp",
        "--type",
        "reference",
        "--summary",
        "My title",
        "--pin",
        "--fields",
        r#"{"place":"https://example.org/a/x.md"}"#,
        "My local summary",
    ]);
    let id = manual["memory"]["id"].as_str().unwrap();
    server.ok(&["write", "--id", id, "Reviewed local summary"]);
    write(
        &root,
        "a/x.md",
        "---\ntype: Metric\nid: same\ntitle: First\n---\n# initial",
    );
    write(
        &root,
        "x.md",
        "---\ntype: Metric\nid: same\ntitle: Second\n---\n",
    );
    write(
        &root,
        "X.md",
        "---\ntype: Metric\nid: same\ntitle: Third\n---\n",
    );
    let args = ["--format", "okf", "--base-url", "https://example.org/"];
    assert_eq!(
        sync(&server, &[args.as_slice(), &["--dry-run"]].concat())["adopted"],
        json!([id])
    );
    assert_eq!(listed(&server).len(), 1);
    let adopted = sync(&server, &args);
    assert_eq!(adopted["adopted"], json!([id]));
    assert_eq!(adopted["created"], 2);
    let before = listed(&server);
    let row = before.iter().find(|r| r["id"] == id).unwrap();
    assert_eq!(row["text"], "Reviewed local summary");
    assert_eq!(row["summary"], "First");
    assert_eq!(row["pinned"], true);
    assert_eq!(row["version"], 3);
    assert!(
        server.ok(&["history", id])["versions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["snapshot"]["summary"] == "My title")
    );
    assert_eq!(sync(&server, &args)["unchanged"], 3);
    assert_eq!(listed(&server), before);
    let edit = "---\ntype: Metric\nid: same\ntitle: First\n---\n# changed";
    write(&root, "a/x.md", edit);
    assert_eq!(sync(&server, &args)["updated"], 1);
    let edited = server.ok(&["--no-touch", "get", id]);
    assert_eq!(edited["memories"][0]["fields"]["outdated"], true);
    assert_eq!(edited["memories"][0]["version"], 4);
    let other_source = server.run(&[
        "sources",
        "sync",
        "notes",
        "--source",
        "other",
        "--scope",
        "myapp",
        "--format",
        "okf",
        "--base-url",
        "https://example.org/",
    ]);
    assert_eq!(other_source.status.code(), Some(3));
    assert_eq!(value(&other_source)["skipped"], 3);
    let moved = server.run(&[
        "sources",
        "sync",
        "notes",
        "--source",
        "agentdocs",
        "--scope",
        "myapp",
        "--format",
        "okf",
        "--base-url",
        "https://example.org/a/",
    ]);
    assert_eq!(
        moved.status.code(),
        Some(3),
        "an earlier move cannot free a place for a different key"
    );
    let result = value(&moved);
    assert_eq!(result["updated"], 2);
    assert_eq!(result["diagnostics"][0]["code"], "conflict");
    assert_eq!(result["created"], 0);
    let after = listed(&server);
    let first = after.iter().find(|r| r["id"] == id).unwrap();
    assert_eq!(first["fields"]["place"], "https://example.org/a/a/x.md");
    assert_eq!(first["text"], "Reviewed local summary");
    let second = after.iter().find(|r| r["summary"] == "Second").unwrap();
    assert_eq!(second["fields"]["place"], "https://example.org/x.md");
    assert_eq!(second["version"], 1);
    assert_eq!(second["fields"]["outdated"], false);
}

#[test]
fn okf_sync_reactivates_empty_references_and_keeps_layers_separate() {
    let server = TestServer::new();
    let root = docs(&server);
    let page = "---\ntype: Metric\n---\n";
    write(&root, "Page.md", page);
    let work = ["--format", "okf"];
    sync(&server, &work);
    let id = listed(&server)[0]["id"].as_str().unwrap().to_owned();
    let global = [
        "--format",
        "okf",
        "--layer",
        "global",
        "--base-url",
        "https://example.org/",
    ];
    assert_eq!(sync(&server, &global)["created"], 1);
    assert_eq!(listed(&server).len(), 2);
    fs::remove_file(root.join("Page.md")).unwrap();
    write(&root, "broken.md", "---\ntype: [");
    let incomplete = server.run(&[
        "sources",
        "sync",
        "notes",
        "--source",
        "agentdocs",
        "--scope",
        "myapp",
        "--format",
        "okf",
    ]);
    assert_eq!(incomplete.status.code(), Some(3));
    assert_eq!(listed(&server).len(), 2);
    fs::remove_file(root.join("broken.md")).unwrap();
    assert_eq!(
        sync(&server, &work)["deactivated"],
        json!([{"id":id,"reason":"removed"}])
    );
    assert_eq!(listed(&server).len(), 1);
    write(&root, "Page.md", page);
    assert_eq!(sync(&server, &work)["reactivated"], json!([id]));
    let restored = listed(&server).into_iter().find(|r| r["id"] == id).unwrap();
    assert_eq!(restored["fields"]["outdated"], false);
}

#[test]
fn okf_backup_preserves_current_and_historical_references() {
    let from = TestServer::new();
    let root = docs(&from);
    let to = TestServer::new();
    let page = "---\ntype: Guide\n---\n";
    for name in ["Current.md", "Forgotten.md", "Inactive.md", "Adopted.md"] {
        write(&root, name, page);
    }
    let manual = from.ok(&[
        "write",
        "--scope",
        "myapp",
        "--type",
        "reference",
        "--pin",
        "--fields",
        r#"{"place":"https://example.org/Adopted.md"}"#,
        "Our summary",
    ]);
    let adopted = manual["memory"]["id"].as_str().unwrap();
    let flags = ["--format", "okf", "--base-url", "https://example.org/"];
    assert_eq!(sync(&from, &flags)["adopted"], json!([adopted]));
    let rows = listed(&from);
    let id = |title| {
        rows.iter().find(|row| row["summary"] == title).unwrap()["id"]
            .as_str()
            .unwrap()
    };
    from.ok(&["maintenance", "forget", id("Forgotten"), "--force"]);
    fs::remove_file(root.join("Inactive.md")).unwrap();
    write(&root, "Adopted.md", &format!("{page}Changed."));
    sync(&from, &flags);

    let selection = ["--include-forgotten"];
    let backup = export_all(&from, &selection);
    let file = write_jsonl(&to, "okf-backup.jsonl", &backup);
    let imported = to.ok(&["import", "--in", file.to_str().unwrap()]);
    assert_eq!(imported["imported"], 4);
    assert_eq!(imported["historical"], 2);
    assert_eq!(export_all(&to, &selection)[1..], backup[1..]);

    let mut args = vec![
        "sources",
        "sync",
        root.to_str().unwrap(),
        "--source",
        "agentdocs",
        "--scope",
        "myapp",
    ];
    args.extend(flags);
    let again = to.ok(&args);
    assert_eq!(again["unchanged"], 3);
    let restored = export_all(&to, &selection);
    assert_eq!(restored[1..], backup[1..]);
    let record = |id| {
        restored
            .iter()
            .find(|row| row["type"] == "memory" && row["id"] == id)
            .unwrap()
    };
    assert_eq!(record(id("Forgotten"))["state"], "forgotten");
    assert_eq!(record(id("Inactive"))["state"], "inactive");
    assert_eq!(record(adopted)["fields"]["outdated"], true);
}

#[test]
fn okf_expired_place_is_available_before_and_after_backup() {
    let from = TestServer::new();
    let root = docs(&from);
    write(&root, "Page.md", "---\ntype: Guide\n---\n");
    sync(&from, &["--format", "okf"]);
    let rows = listed(&from);
    let id = rows[0]["id"].as_str().unwrap();
    let expired = from.ok(&[
        "write",
        "--id",
        id,
        "--force",
        "--expires-at",
        "2000-01-01T00:00:00Z",
    ]);
    assert_eq!(expired["memory"]["state"], "expired");
    let to = TestServer::new();
    let file = export_file(&from, &to, &["--include-forgotten"]);
    to.ok(&["import", "--in", file.to_str().unwrap()]);
    let mut args = [
        "sources",
        "sync",
        root.to_str().unwrap(),
        "--source",
        "agentdocs",
        "--scope",
        "myapp",
        "--format",
        "okf",
    ];
    // A restored expired row lacks a live identity key. Once inactive it reserves its place.
    let inactive = TestServer::new();
    inactive.ok(&["import", "--in", file.to_str().unwrap()]);
    fs::remove_file(root.join("Page.md")).unwrap();
    assert_eq!(inactive.ok(&args)["deactivated"][0]["id"], id);
    write(&root, "Page.md", "---\ntype: Guide\n---\n");
    args[4] = "other";
    for flags in [&["--dry-run"][..], &[]] {
        let output = inactive.run(&[args.as_slice(), flags].concat());
        assert_eq!(output.status.code(), Some(3));
        assert_eq!(value(&output)["diagnostics"][0]["code"], "conflict");
    }
    for server in [&to, &from] {
        let preview = server.ok(&[args.as_slice(), &["--dry-run"]].concat());
        assert_eq!(preview["created"], 1);
        assert_eq!(server.ok(&args)["created"], 1);
    }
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
        "maintenance",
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
    let entry = server.ok(&["write", "ordinary memory", "--scope", "myapp"]);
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
        vec!["write", "--id", id, "x"],
        vec!["write", "--id", id, "--pin", "--topic", "x"],
        vec!["write", "--supersede", id, "corrected"],
        vec!["maintenance", "invalidate", id],
        vec!["maintenance", "forget", id],
    ] {
        let error = support::server::fault(&server.run(&args), 3, "managed_by_source");
        assert_eq!(error["details"]["key"], "agentdocs:workspace:style");
    }
    assert_eq!(listed(&server), before);
    server.ok(&["write", "--id", id, "forced override", "--force"]);
    assert_eq!(sync(&server, &[])["unchanged"], 1);
    assert_eq!(listed(&server)[0]["text"], "forced override");
    for (command, state) in [
        ("invalidate", "invalidated"),
        ("forget", "forgotten"),
        ("supersede", "superseded"),
    ] {
        let args = if command == "supersede" {
            vec!["write", "--supersede", id, "--force", "replacement"]
        } else {
            vec!["maintenance", command, id, "--force"]
        };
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
        server.ok(&["write", "--id", id, "--pin"])["memory"]["pinned"],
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

fn install_summary_limit(server: &TestServer, limit: u32) {
    let file = server.home.path().join("summary-limit.toml");
    fs::write(&file, format!("name = 'samples'\ndescription = 'Synthetic'\n[types.sample_note]\nkind = 'note'\ndescription = 'Sample'\nbehavior = 'record'\n[types.sample_note.fields.label]\ntype = 'string'\n[types.sample_note.limits]\nsummary = {{ refuse_above = {limit} }}\n")).unwrap();
    server.ok(&["package", "apply", "--in", file.to_str().unwrap()]);
    server.ok(&["package", "bind", "samples", "myapp"]);
}

#[test]
fn scoped_skip_replays_versioned_generated_summaries_without_rewriting_history() {
    let from = TestServer::new();
    install_summary_limit(&from, 300);
    let body = format!("{} replaymarker", "synthetic ".repeat(22));
    let source = from.ok(&["write", "--scope", "myapp", "--type", "sample_note", &body]);
    let id = source["memory"]["id"].as_str().unwrap();
    from.ok(&["write", "--id", id, "--topic", "synthetic"]);
    let rows = export_all(&from, &["--scope", "myapp"]);
    let to = TestServer::new();
    install_summary_limit(&to, 100);
    support::server::ok(&restore_rows(&to, "skip", &rows));
    let before = export_all(&to, &["--scope", "myapp"]);
    let version = |row: &&Value| row["type"] == "version";
    assert_eq!(before.iter().find(version), rows.iter().find(version));
    let events = to.ok(&["events"]);
    let replay = support::server::ok(&restore_rows(&to, "skip", &rows));
    assert_eq!(replay["imported"], 0);
    assert_eq!(replay["replaced"], 0);
    assert_eq!(export_all(&to, &["--scope", "myapp"])[1..], before[1..]);
    assert_eq!(to.ok(&["events"]), events);
    let mut conflicting = rows;
    conflicting
        .iter_mut()
        .find(|row| row["type"] == "version")
        .unwrap()["snapshot"]["summary"] = json!("A different historical summary");
    let error = support::server::fault(&restore_rows(&to, "skip", &conflicting), 3, "conflict");
    assert!(
        error["message"].as_str().unwrap().contains("history"),
        "{error}"
    );
    assert_eq!(export_all(&to, &["--scope", "myapp"])[1..], before[1..]);
}

#[test]
fn historical_import_limits_only_its_current_generated_summary() {
    let from = TestServer::new();
    install_summary_limit(&from, 300);
    let to = TestServer::new();
    install_summary_limit(&to, 100);
    let long = "x".repeat(201);
    let mut ids = Vec::new();
    for (state, authored, marker) in [
        ("expired", false, "expiredmarker"),
        ("forgotten", false, "forgottenmarker"),
        ("forgotten", true, "authoredmarker"),
    ] {
        let fields = json!({"label":long}).to_string();
        let body = format!("{marker} {long}");
        let mut args = vec![
            "write",
            "--scope",
            "myapp",
            "--type",
            "sample_note",
            "--fields",
            &fields,
            &body,
        ];
        if authored {
            args.extend(["--summary", &long]);
        }
        let saved = from.ok(&args);
        let id = saved["memory"]["id"].as_str().unwrap().to_owned();
        from.ok(&["write", "--id", &id, "--topic", "fixture"]);
        let claim = from.ok(&[
            "write",
            "--scope",
            "myapp",
            "--type",
            "sample_note",
            "--evidence",
            &id,
            &format!("Claim concerning {state} {authored}"),
        ]);
        let claim_id = claim["memory"]["id"].as_str().unwrap().to_owned();
        if state == "expired" {
            from.ok(&["write", "--id", &id, "--expires-at", "2020-01-01T00:00:00Z"]);
        } else {
            from.ok(&["maintenance", "forget", &id]);
        }
        ids.push((id, claim_id, state, authored, marker));
    }
    let rows = export_all(&from, &["--scope", "myapp", "--include-forgotten"]);
    support::server::ok(&restore_rows(&to, "skip", &rows));
    for (id, claim, state, authored, marker) in ids {
        let get =
            || to.ok(&["--no-touch", "get", "--include-forgotten", &id])["memories"][0].clone();
        let row = get();
        assert_eq!(row["state"], state);
        assert_eq!(row["fields"]["label"], long);
        let limit = if authored { 201 } else { 100 };
        assert!(
            row["summary"].as_str().unwrap().chars().count() <= limit,
            "{row}"
        );
        if authored {
            assert_eq!(row["summary"], long);
        }
        let source_history = from.ok(&["history", &id]);
        assert_eq!(
            to.ok(&["history", &id])["versions"],
            source_history["versions"]
        );
        if state == "forgotten" {
            to.ok(&["maintenance", "restore", &id]);
            assert_eq!(get()["summary"], row["summary"]);
            assert_eq!(
                to.ok(&["get", &claim])["memories"][0]["support"],
                "supported"
            );
            assert!(
                to.ok(&["recall", marker, "--scope", "myapp", "--mode", "keyword"])["results"]
                    .to_string()
                    .contains(&id)
            );
        }
    }
}

#[test]
fn a_stricter_length_limit_does_not_refuse_or_trim_a_backup_record() {
    let install = |server: &TestServer, threshold: Option<u32>, description: &str| {
        let file = server.home.path().join("samples.toml");
        let mut package = format!(
            "name = 'samples'\ndescription = '{description}'\n[types.sample_note]\nkind = 'note'\ndescription = 'Sample'\nbehavior = 'record'\n[types.sample_note.fields.label]\ntype = 'string'\n"
        );
        if let Some(n) = threshold {
            package.push_str(&format!("[types.sample_note.limits]\nsummary = {{ refuse_above = {n} }}\n[types.sample_note.limits.fields]\nlabel = {{ refuse_above = {n} }}\n"));
        }
        fs::write(&file, package).unwrap();
        server.ok(&["package", "apply", "--in", file.to_str().unwrap()]);
        server.ok(&["package", "bind", "samples", "myapp"]);
    };
    for incoming in [None, Some(40)] {
        let from = TestServer::new();
        install(&from, incoming, "Synthetic");
        let original = from.ok(&[
            "write",
            "--scope",
            "myapp",
            "--type",
            "sample_note",
            "--summary",
            "Long title",
            "--fields",
            r#"{"label":"old label"}"#,
            "old body",
        ]);
        let id = original["memory"]["id"].as_str().unwrap();
        let automatic = from.ok(&[
            "write",
            "--scope",
            "myapp",
            "--type",
            "sample_note",
            "synthetic searchablemarker",
        ]);
        let automatic_id = automatic["memory"]["id"].as_str().unwrap();
        let rows = export_all(&from, &["--scope", "myapp"]);
        for mode in ["skip", "replace"] {
            for local in [None, Some(2), Some(40)] {
                let to = TestServer::new();
                install(&to, local, "Synthetic");
                let package = || to.ok(&["catalog", "--package", "samples"]);
                let before = package();
                let result = support::server::ok(&restore_rows(&to, mode, &rows));
                let different = if incoming == local {
                    json!([])
                } else {
                    json!(["samples"])
                };
                assert_eq!(
                    result.get("packages_differ").cloned().unwrap_or(json!([])),
                    different
                );
                assert_eq!(package(), before);
                let read = to.ok(&["get", id]);
                assert_eq!(read["memories"][0]["summary"], "Long title");
                assert_eq!(read["memories"][0]["fields"]["label"], "old label");
                let generated = to.ok(&["get", automatic_id]);
                if local == Some(2) {
                    assert!(
                        generated["memories"][0]["summary"]
                            .as_str()
                            .unwrap()
                            .chars()
                            .count()
                            <= 2,
                        "{generated}"
                    );
                }
                assert!(
                    to.ok(&[
                        "recall",
                        "searchablemarker",
                        "--scope",
                        "myapp",
                        "--mode",
                        "keyword"
                    ])["results"]
                        .to_string()
                        .contains(automatic_id)
                );
                to.ok(&["write", "--id", id, "--pin"]);
                let check = to.ok(&["package", "check"]);
                assert_eq!(
                    check["check"]["total"],
                    if local == Some(2) { 2 } else { 0 }
                );
            }
            let to = TestServer::new();
            install(&to, Some(2), "Structural difference");
            let row = to.ok(&["write", "--scope", "myapp", "fixture before edit"]);
            to.ok(&[
                "write",
                "--id",
                row["memory"]["id"].as_str().unwrap(),
                "fixture after edit",
            ]);
            to.ok(&["entity", "add", "host:original"]);
            to.ok(&["entity", "alias", "host:original", "host:owned"]);
            let snapshot = || (export_all(&to, &[])[1..].to_vec(), to.ok(&["events"]));
            let before = snapshot();
            let error = fault(&restore_rows(&to, mode, &rows), 3, "conflict");
            assert_eq!(error["recovery"]["committed"], 0);
            assert_eq!(snapshot(), before);
        }
    }
}

#[test]
fn restore_discards_vectors_excluded_by_the_installed_type() {
    let fake = FakeEmbedder::start();
    let create = |embed| {
        let home = TestHome::new();
        home.embedding_config(&fake.url, "");
        let server = TestServer::start(home, &[], &[]);
        let pkg = server.home.path().join("embed.toml");
        fs::write(&pkg, format!("name = 'samples'\ndescription = 'Synthetic'\n[types.sample_note]\nkind = 'note'\ndescription = 'Sample'\nbehavior = 'record'\nembed = {embed}\n")).unwrap();
        server.ok(&["package", "apply", "--in", pkg.to_str().unwrap()]);
        server.ok(&["package", "bind", "samples", "myapp"]);
        server
    };
    let from = create(true);
    let record = from.ok(&[
        "write",
        "--scope",
        "myapp",
        "--type",
        "sample_note",
        "Synthetic receipt",
    ]);
    let id = record["memory"]["id"].as_str().unwrap();
    from.wait_embedding(id, "embedded");
    let rows = export_all(&from, &["--include-vectors"]);
    assert!(rows.iter().any(|row| row["type"] == "vectors"));
    let to = create(false);
    let count = fake.requests().len();
    let outcome = restore_rows(&to, "skip", &rows);
    assert_eq!(
        support::server::ok(&outcome)["packages_differ"],
        json!(["samples"])
    );
    let got = to.ok(&["get", id]);
    assert_eq!(
        got["memories"][0]["embedding"],
        json!({"state":"disabled","reason":"type"})
    );
    assert!(
        !export_all(&to, &["--include-vectors"])
            .iter()
            .any(|row| row["type"] == "vectors")
    );
    assert_eq!(fake.requests().len(), count);
}

#[test]
fn export_preserves_literal_metadata_and_integer_tokens() {
    let from = TestServer::new();
    let to = TestServer::new();
    let input = from.home.path().join("record.json");
    fs::write(
        &input,
        r#"{"scope":"myapp","text":"before","metadata":{"nested":[{"$serde_json::private::Number":"1.5"},18446744073709551617]}}"#,
    )
    .unwrap();
    let created = from.ok(&["write", "--in", input.to_str().unwrap()]);
    let id = created["memory"]["id"].as_str().unwrap();
    let expected = &created["memory"]["metadata"];
    assert_eq!(expected["nested"][0]["$serde_json::private::Number"], "1.5");
    assert_eq!(expected["nested"][1].to_string(), "18446744073709551617");
    from.ok(&["write", "--id", id, "after"]);
    let file = export_file(&from, &to, &[]);
    to.ok(&["import", "--in", file.to_str().unwrap()]);
    assert_eq!(&to.ok(&["get", id])["memories"][0]["metadata"], expected);
    let history = to.ok(&["history", id]);
    assert_eq!(&history["versions"][0]["snapshot"]["metadata"], expected);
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
    let created = from.ok(&["write", "secondary", "--scope", "myapp"]);
    let other = created["memory"]["id"].as_str().unwrap();
    from.ok(&["link", "add", id, other, "--relation", "related"]);
    from.ok(&["maintenance", "forget", other]);
    assert!(!export_records(&from, &[]).iter().any(|r| r["id"] == other));
    let file = export_file(&from, &to, &["--include-forgotten"]);
    let result = to.ok(&["import", "--in", file.to_str().unwrap()]);
    assert_eq!(result["imported"], 2);
    let a = export_records(&from, &["--include-forgotten"]);
    let b = export_records(&to, &["--include-forgotten"]);
    assert_eq!(a[1..], b[1..]);
    assert!(b.iter().any(|r| r["type"] == "relation"));
    assert!(!b.iter().any(|r| r["type"] == "link"));
    assert!(b.iter().any(|r| r["type"] == "version"));
    let events = to.ok(&["events", "--kind", "import.completed"]);
    assert_eq!(events["events"][0]["ids"].as_array().unwrap().len(), 2);
}

#[test]
fn provenance_and_support_round_trip() {
    let from = TestServer::new();
    let to = TestServer::new();
    let source = from.ok(&[
        "write",
        "--scope",
        "myapp",
        "--recorded-by",
        "agent:a",
        "--origin",
        "user",
        "--observed-at",
        "2025-01-01T04:05:06Z",
        "--references",
        r#"[{"locator":"notes/older.md","description":"First evidence"}]"#,
        "The service runs on port 9000",
    ]);
    let id = source["memory"]["id"].as_str().unwrap();
    from.ok(&[
        "maintenance",
        "describe-scope",
        "myapp",
        "--description",
        "Service configuration",
    ]);
    let insight = from.ok(&[
        "maintenance",
        "consolidate",
        "--source",
        id,
        "--summary",
        "The setup",
        "--insight",
        "Port 9000 is configured",
    ]);
    let insight = insight["memory"]["id"].as_str().unwrap();
    from.ok(&[
        "write",
        "--id",
        id,
        "--references",
        r#"[{"locator":"notes/new.md"},{"locator":"notes/more.md"}]"#,
    ]);
    let old = from.ok(&["write", "--scope", "myapp", "Old location"]);
    let old = old["memory"]["id"].as_str().unwrap();
    let new = from.ok(&[
        "write",
        "--supersede",
        old,
        "--change-reason",
        "changed",
        "New location",
    ]);
    let new = new["memory"]["id"].as_str().unwrap();
    let file = export_file(&from, &to, &[]);
    to.ok(&["import", "--in", file.to_str().unwrap()]);
    let normalize = |mut rows: Vec<Value>| {
        rows[0].as_object_mut().unwrap().remove("exported_at");
        rows
    };
    assert_eq!(
        normalize(export_records(&from, &[])),
        normalize(export_records(&to, &[]))
    );
    let got = to.ok(&["get", "--no-touch", id, insight, new]);
    assert_eq!(
        got["memories"][0]["references"][0]["locator"],
        "notes/new.md"
    );
    assert_eq!(got["memories"][0]["recorded_by"], "agent:a");
    assert_eq!(got["memories"][1]["support"], "needs_review");
    assert_eq!(got["memories"][1]["derived_from"][0]["captured_version"], 1);
    assert_eq!(got["memories"][2]["change_reason"], "changed");
    assert_eq!(
        to.ok(&["history", id])["versions"][0]["snapshot"]["references"][0]["locator"],
        "notes/older.md"
    );
    assert_eq!(
        to.ok(&["catalog", "--scopes"])["scopes"][0]["description"],
        "Service configuration"
    );
}

#[test]
fn conflicting_import_does_not_confirm_a_different_premise() {
    let from = TestServer::new();
    let source = from.ok(&[
        "write",
        "The service runs on port 9000",
        "--scope",
        "myapp",
        "--references",
        r#"[{"locator":"notes/original.md"}]"#,
    ]);
    let id = source["memory"]["id"].as_str().unwrap();
    let insight = from.ok(&[
        "maintenance",
        "consolidate",
        "--source",
        id,
        "--summary",
        "The setup",
        "--insight",
        "Port 9000 is configured",
    ]);
    let insight = insight["memory"]["id"].as_str().unwrap();
    let original = export_all(&from, &[]);
    let mut different = original.iter().find(|r| r["id"] == id).unwrap().clone();
    // Same ID, time, text and version, but not the evidence cited in the export.
    different["references"][0]["locator"] = json!("notes/other.md");
    let get = |server: &TestServer| server.ok(&["--no-touch", "get", insight]);
    for split_batch in [false, true] {
        let to = TestServer::new();
        let file = write_jsonl(&to, "premise.jsonl", &[header(), different.clone()]);
        to.ok(&["import", "--in", file.to_str().unwrap()]);
        let mut records = original.clone();
        if split_batch {
            let scope = original.iter().find(|r| r["type"] == "scope").unwrap();
            // Force the CLI to send the relation in a later batch than the premise.
            let index = records
                .iter()
                .position(|r| r["type"] == "relation")
                .unwrap();
            records.splice(index..index, std::iter::repeat_n(scope.clone(), 1000));
        }
        let file = write_jsonl(&to, "whole.jsonl", &records);
        to.ok(&["import", "--in", file.to_str().unwrap()]);
        let got = get(&to);
        assert_eq!(got["memories"][0]["support"], "needs_review");
        assert_eq!(
            got["memories"][0]["derived_from"][0]["reason"],
            "unknown_baseline"
        );
    }

    let file = write_jsonl(&from, "replacement.jsonl", &[header(), different]);
    assert_eq!(get(&from)["memories"][0]["support"], "supported");
    from.ok(&[
        "import",
        "--on-conflict",
        "replace",
        "--in",
        file.to_str().unwrap(),
    ]);
    assert_eq!(get(&from)["memories"][0]["support"], "needs_review");
    let file = write_jsonl(&from, "whole.jsonl", &original);
    from.ok(&[
        "import",
        "--on-conflict",
        "replace",
        "--in",
        file.to_str().unwrap(),
    ]);
    assert_eq!(get(&from)["memories"][0]["support"], "supported");
}

#[test]
fn conflicting_history_does_not_confirm_a_different_premise() {
    let from = TestServer::new();
    let source = from.ok(&["write", "--scope", "myapp", "Original premise"]);
    let id = source["memory"]["id"].as_str().unwrap();
    let insight = from.ok(&[
        "maintenance",
        "consolidate",
        "--source",
        id,
        "--summary",
        "Conclusion",
        "--insight",
        "Conclusion text",
    ]);
    let insight = insight["memory"]["id"].as_str().unwrap();
    from.ok(&["write", "--id", id, "Corrected premise"]);
    let original = export_all(&from, &[]);
    let source_row = original
        .iter()
        .find(|r| r["type"] == "memory" && r["id"] == id)
        .unwrap();
    let mut different = original
        .iter()
        .find(|r| r["type"] == "version" && r["id"] == id)
        .unwrap()
        .clone();
    // The local current premise is identical, but its version 1 records different evidence.
    different["snapshot"]["text"] = source_row["text"].clone();
    different["snapshot"]["summary"] = source_row["summary"].clone();
    for split_batch in [false, true] {
        let to = TestServer::new();
        let file = write_jsonl(
            &to,
            "premise.jsonl",
            &[header(), source_row.clone(), different.clone()],
        );
        to.ok(&["import", "--in", file.to_str().unwrap()]);
        let mut records = original.clone();
        if split_batch {
            let scope = original.iter().find(|r| r["type"] == "scope").unwrap();
            let index = records
                .iter()
                .position(|r| r["type"] == "relation")
                .unwrap();
            records.splice(index..index, std::iter::repeat_n(scope.clone(), 1000));
        }
        let file = write_jsonl(&to, "whole.jsonl", &records);
        to.ok(&["import", "--in", file.to_str().unwrap()]);
        let got = to.ok(&["--no-touch", "get", insight]);
        assert_eq!(got["memories"][0]["support"], "needs_review");
        assert_eq!(
            got["memories"][0]["derived_from"][0]["reason"],
            "unknown_baseline"
        );
        assert_eq!(
            to.ok(&["history", id])["versions"][0]["snapshot"]["text"],
            "Corrected premise"
        );
    }
}

#[test]
fn export_preserves_vector_metadata_without_an_embedder() {
    let embedder = FakeEmbedder::start();
    let home = TestHome::new();
    home.embedding_config(&embedder.url, "dims = 768");
    let mut server = TestServer::start(home.clone(), &[], &[]);
    server.ok(&[
        "write",
        "Evidence with stored vectors",
        "--scope",
        "myapp",
        "--wait",
        "10s",
    ]);
    assert!(server.stop().success());
    let conn = rusqlite::Connection::open(home.path().join("memi.db")).unwrap();
    assert_eq!(
        conn.execute("UPDATE memory_embeddings SET truncated=1", [])
            .unwrap(),
        1
    );
    drop(conn);
    fs::remove_file(home.path().join("config.toml")).unwrap();
    let before = embedder.requests().len();
    let server = TestServer::start(home, &[], &[]);
    let rows = export_records(&server, &["--include-vectors"]);
    let vectors = rows.iter().find(|r| r["type"] == "vectors").unwrap();
    assert_eq!(vectors["truncated"], true);
    assert_eq!(vectors["embedding"]["dims"], 768);
    assert_eq!(embedder.requests().len(), before);
}

#[test]
fn schema_2_jsonl_is_refused_before_any_write() {
    let server = TestServer::new();
    let mut previous = header();
    previous["version"] = json!(2);
    previous["schema"] = json!(2);
    let file = write_jsonl(
        &server,
        "previous.jsonl",
        &[
            previous,
            json!({
                "type":"scope", "name":"must-not-write", "created_at":"2025-01-01T00:00:00Z"
            }),
        ],
    );
    fault(
        &server.run(&["import", "--in", file.to_str().unwrap()]),
        1,
        "invalid_argument",
    );
    assert!(
        !export_all(&server, &[])
            .iter()
            .any(|r| r["name"] == "must-not-write")
    );
}

#[test]
fn re_import_skips_existing_memories() {
    let from = TestServer::new();
    let to = TestServer::new();
    let result = from.ok(&["write", "movable memory", "--scope", "myapp"]);
    let id = result["memory"]["id"].as_str().unwrap();
    let file = write_jsonl(&to, "transfer.jsonl", &export_all(&from, &[]));
    let args = ["import", "--in", file.to_str().unwrap()];
    assert_eq!(to.ok(&args)["imported"], 1);
    assert_eq!(to.ok(&args)["skipped"], 1);
    assert_eq!(to.ok(&["stats"])["total"], 1);
    to.ok(&["write", "--id", id, "local edit"]);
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
        "write",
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
    let created = from.ok(&["write", "first text", "--scope", "myapp"]);
    let id = created["memory"]["id"].as_str().unwrap();
    from.ok(&["write", "--id", id, "second text", "--wait", "10s"]);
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
fn restricted_export_omits_hidden_programs() {
    if !cfg!(feature = "lua") {
        return;
    }
    let home = TestHome::new();
    fs::write(home.path().join("config.toml"), "[lua]\nenabled = true\n").unwrap();
    let server = TestServer::start(home, &[], &[]);
    let file = server.home.path().join("package.json");
    let lua = server.home.path().join("run.lua");
    let copied = "copied phrase stays in admitted Lua";
    let source = |text| {
        format!(
            "return {{type='operation',name='run',description='Script',run=function() return '{text}' end}}"
        )
    };
    for (name, scope, text) in [
        ("hidden", "secret", "sealed-package-source"),
        ("visible", "work", copied),
    ] {
        server.ok(&["write", "fixture", "--scope", scope]);
        fs::write(&lua, source(text)).unwrap();
        let definition = json!({"name":name,"description":"Programs","lua_files":["run.lua"]});
        fs::write(&file, definition.to_string()).unwrap();
        server.ok(&["package", "apply", "--in", file.to_str().unwrap()]);
        server.ok(&["package", "bind", name, scope]);
        fs::write(
            &lua,
            source(if scope == "secret" {
                "sealed-local-source"
            } else {
                copied
            }),
        )
        .unwrap();
        server.ok(&["saved", "add", lua.to_str().unwrap(), "--scope", scope]);
    }
    server.ok(&[
        "maintenance",
        "describe-scope",
        "secret",
        "--privacy",
        "confidential",
    ]);
    let verify = |server: &TestServer, extra: &[&str]| {
        let mut args = vec!["export"];
        args.extend_from_slice(extra);
        let output = server.run(&args);
        assert!(output.status.success(), "{output:?}");
        let text = std::str::from_utf8(&output.stdout).unwrap();
        let rows = lines(text);
        assert!(
            rows.iter()
                .any(|r| r["type"] == "package" && r.to_string().contains(&source(copied)))
        );
        assert!(
            rows.iter()
                .any(|r| r["type"] == "saved_view" && r.to_string().contains(&source(copied)))
        );
        for surface in [
            text,
            std::str::from_utf8(&output.stderr).unwrap(),
            &json!(rows).to_string(),
        ] {
            for marker in [
                "secret",
                "hidden",
                "sealed-package-source",
                "sealed-local-source",
            ] {
                assert!(!surface.contains(marker), "{surface}");
            }
        }
    };
    verify(&server, &["--privacy", "normal"]);
    let home = server.home.clone();
    drop(server);
    let server = TestServer::start(home, &["--allow-scope", "work"], &[]);
    verify(&server, &[]);
}

fn okf_export(server: &TestServer, scope: &str, path: &Path) -> std::process::Output {
    server.run(&[
        "export",
        "--format",
        "okf",
        "--scope",
        scope,
        "--out",
        path.to_str().unwrap(),
    ])
}

#[test]
fn okf_publishes_live_prose_fields_and_shared_things() {
    let server = TestServer::new();
    let file = server.home.path().join("publication.json");
    fs::write(&file, r#"{"name":"publication","description":"Publication fixtures","entities":[{"name":"decision","description":"A decision"},{"name":"service","description":"A service"}],"types":{"decision":{"kind":"note","description":"A published decision","behavior":"record","fields":{"threshold":{"type":"number"},"ratio":{"type":"number"}}}}}"#).unwrap();
    server.ok(&["package", "apply", "--in", file.to_str().unwrap()]);
    server.ok(&["package", "bind", "publication", "release"]);
    let prose = "First paragraph.\n\n- One\n- Two\n\n```sh\nprintf 'hi'\n```";
    let a = server.ok(&[
        "write",
        "--scope",
        "release",
        "--summary",
        "Publication notes",
        "--entity",
        "decision:ship",
        "--entity",
        "service:api",
        "--entity",
        "host:once",
        "--topic",
        "release, testing",
        prose,
    ]);
    let b = server.ok(&[
        "write",
        "--scope",
        "release",
        "--type",
        "decision",
        "--entity",
        "decision:ship",
        "--entity",
        "service:api",
        "--fields",
        r#"{"threshold":1.25,"ratio":2.5e-2}"#,
    ]);
    let first = a["memory"]["id"].as_str().unwrap();
    let second = b["memory"]["id"].as_str().unwrap();
    server.ok(&["link", "add", first, second, "--relation", "depends_on"]);
    server.ok(&[
        "link",
        "add",
        first,
        second,
        "--relation",
        "contradicts",
        "--until",
        "2025-01-01",
    ]);
    server.ok(&[
        "link",
        "add",
        first,
        "org:relation-only",
        "--relation",
        "about",
    ]);
    for (name, place) in [
        ("Web guide", "https://example.org/guide"),
        ("Local guide", "/manual/guide.md"),
        ("Shelf guide", "Top shelf"),
    ] {
        let fields =
            json!({"place":place,"author_description":"Source words", "outdated":true}).to_string();
        server.ok(&[
            "write",
            "--scope",
            "release",
            "--type",
            "reference",
            "--summary",
            name,
            "--fields",
            &fields,
            "Our words",
        ]);
    }
    server.ok(&[
        "write",
        "--scope",
        "release",
        "--type",
        "reference",
        "--fields",
        r#"{"place":"Bottom shelf"}"#,
    ]);
    let hidden = server.ok(&["write", "--scope", "release", "not published"]);
    server.ok(&[
        "maintenance",
        "invalidate",
        hidden["memory"]["id"].as_str().unwrap(),
    ]);
    server.ok(&["write", "--scope", "other", "out of scope"]);
    let path = server.home.path().join("published");
    let report = support::server::ok(&okf_export(&server, "release", &path));
    assert_eq!(report["memories"], 6);
    assert_eq!(report["things"], 2);
    let read = |file: &str| fs::read_to_string(path.join(file)).unwrap();
    let root = read("index.md");
    for part in [
        "okf_version: \"0.3\"",
        "Memories (6)",
        "Things (2)",
        "memories/decision/index.md",
        "things/decision/index.md",
    ] {
        assert!(root.contains(part), "{root}");
    }
    for index in ["memories/decision/index.md", "things/decision/index.md"] {
        assert!(!read(index).starts_with("---"));
    }
    let note = read("memories/note/publication-notes.md");
    for part in [
        prose,
        "release, testing",
        "host\\:once",
        "../../things/service/service-api.md",
        "depends on:",
    ] {
        assert!(note.contains(part), "{part}: {note}");
    }
    assert!(!note.contains("contradicts"));
    assert!(!note.contains("relation-only"));
    let service = read("things/service/service-api.md");
    assert!(service.contains("../../memories/note/publication-notes.md"));
    assert!(service.contains("../../memories/decision/"));
    assert!(!path.join("things/host").exists());
    let step = read("memories/decision/ratio-2-5e-2-threshold-1-25.md");
    assert_eq!(step.matches("- threshold: 1\\.25").count(), 1, "{step}");
    assert_eq!(step.matches("- ratio: 2\\.5e\\-2").count(), 1, "{step}");
    assert!(!read("memories/reference/index.md").contains("Bottom shelf"));
    let web = read("memories/reference/web-guide.md");
    assert!(web.contains("resource: \"https://example.org/guide\""));
    assert!(web.contains("[outdated]"));
    assert!(web.contains("Our words\n\nAuthor's description: Source words"));
    for (page, place) in [("local-guide", "manual"), ("shelf-guide", "Top shelf")] {
        let body = read(&format!("memories/reference/{page}.md"));
        assert!(!body.contains("resource:"));
        assert!(body.contains(place));
    }
}

#[test]
fn okf_refresh_keeps_paths_and_prunes_only_unchanged_owned_files() {
    let server = TestServer::new();
    let a = server.ok(&[
        "write",
        "--scope",
        "release",
        "--summary",
        "Release plan",
        "--entity",
        "project:app",
        "First",
    ]);
    let b = server.ok(&[
        "write",
        "--scope",
        "release",
        "--kind",
        "fact",
        "--entity",
        "project:app",
        "Second",
    ]);
    let path = server.home.path().join("published");
    support::server::ok(&okf_export(&server, "release", &path));
    write(&path, "README.md", "User readme");
    write(&path, "LICENSE", "User license");
    let frontmatter = "---\r\nokf_version: \"0.3\" # keep\r\nlicense: MIT\r\n---\r\n";
    let root = fs::read_to_string(path.join("index.md")).unwrap();
    write(
        &path,
        "index.md",
        &format!("{frontmatter}{}", root.splitn(3, "---\n").nth(2).unwrap()),
    );
    server.ok(&[
        "write",
        "--id",
        a["memory"]["id"].as_str().unwrap(),
        "--summary",
        "Changed plan",
    ]);
    server.ok(&[
        "write",
        "--scope",
        "release",
        "--summary",
        "Release plan",
        "Another note",
    ]);
    server.ok(&["maintenance", "forget", b["memory"]["id"].as_str().unwrap()]);
    let report = support::server::ok(&okf_export(&server, "release", &path));
    assert_eq!(report["removed"], 4);
    assert_eq!(report["preserved"], json!(["LICENSE", "README.md"]));
    assert!(!path.join("memories/fact/index.md").exists());
    assert!(!path.join("things/project/project-app.md").exists());
    let root = fs::read_to_string(path.join("index.md")).unwrap();
    assert!(root.starts_with(frontmatter));
    assert!(root.contains("Things (0)"));
    let note = fs::read_to_string(path.join("memories/note/release-plan.md")).unwrap();
    assert!(note.contains("Changed plan"));
    assert!(!note.contains("../../things/"));
    let index = fs::read_to_string(path.join("memories/note/index.md")).unwrap();
    assert!(index.contains("Release plan](release-plan-"));
    assert_eq!(
        fs::read_to_string(path.join("README.md")).unwrap(),
        "User readme"
    );
    assert_eq!(
        support::server::ok(&okf_export(&server, "release", &path))["written"],
        0
    );
}

#[test]
fn okf_conflicts_do_not_overwrite_or_prune() {
    use std::os::unix::fs::symlink;
    let server = TestServer::new();
    let a = server.ok(&["write", "--scope", "release", "A page"]);
    let path = server.home.path().join("published");
    let manifest = path.join(".memi-pages.json");
    let page = "memories/note/a-page.md";
    support::server::ok(&okf_export(&server, "release", &path));
    let original = fs::read(&manifest).unwrap();
    let root = fs::read(path.join("index.md")).unwrap();
    let bytes = fs::read(path.join(page)).unwrap();
    let missing = fault(
        &okf_export(&server, "wrong-scope", &path),
        1,
        "invalid_argument",
    );
    assert!(
        missing["message"]
            .as_str()
            .unwrap()
            .contains("does not exist")
    );
    assert_eq!(fs::read(&manifest).unwrap(), original);
    assert_eq!(fs::read(path.join("index.md")).unwrap(), root);
    assert_eq!(fs::read(path.join(page)).unwrap(), bytes);
    server.ok(&["write", "Another scope's page", "--scope", "wrong-scope"]);
    fault(&okf_export(&server, "wrong-scope", &path), 3, "conflict");
    let outside = server.home.path().join("outside");
    fs::create_dir(&outside).unwrap();
    write(&outside, "a-page.md", "keep outside");
    let alias = server.home.path().join("alias");
    symlink(&outside, &alias).unwrap();
    assert_eq!(
        okf_export(&server, "release", &alias).status.code(),
        Some(3)
    );
    assert_eq!(
        okf_export(&server, "release", &path.join("../outside"))
            .status
            .code(),
        Some(1)
    );
    let escaped = String::from_utf8(original.clone())
        .unwrap()
        .replace(page, "../outside/a-page.md");
    let copy = "memories/note/b-page.md";
    fs::write(path.join(copy), &bytes).unwrap();
    let redirected = String::from_utf8(original.clone())
        .unwrap()
        .replace(page, copy);
    for bad in ["{broken", &escaped, &redirected] {
        fs::write(&manifest, bad).unwrap();
        fault(&okf_export(&server, "release", &path), 3, "conflict");
        assert_eq!(fs::read(&manifest).unwrap(), bad.as_bytes());
        assert_eq!(fs::read(path.join(page)).unwrap(), bytes);
    }
    fs::remove_file(&manifest).unwrap();
    let error = fault(&okf_export(&server, "release", &path), 3, "conflict");
    assert!(
        error["details"]["preserved"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry == page)
    );
    fs::write(&manifest, &original).unwrap();
    fs::remove_file(path.join(page)).unwrap();
    symlink(outside.join("a-page.md"), path.join(page)).unwrap();
    fault(&okf_export(&server, "release", &path), 3, "conflict");
    fs::remove_file(path.join(page)).unwrap();
    fs::rename(path.join("memories/note"), path.join("saved")).unwrap();
    symlink(&outside, path.join("memories/note")).unwrap();
    fault(&okf_export(&server, "release", &path), 3, "conflict");
    fs::remove_file(path.join("memories/note")).unwrap();
    fs::rename(path.join("saved"), path.join("memories/note")).unwrap();
    write(&path, page, "User edited");
    server.ok(&["maintenance", "forget", a["memory"]["id"].as_str().unwrap()]);
    let error = fault(&okf_export(&server, "release", &path), 3, "conflict");
    assert!(
        error["details"]["obsolete"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry == page)
    );
    assert_eq!(fs::read(&manifest).unwrap(), original);
    assert_eq!(fs::read(path.join("index.md")).unwrap(), root);
    assert_eq!(fs::read_to_string(path.join(page)).unwrap(), "User edited");
    assert_eq!(
        fs::read_to_string(outside.join("a-page.md")).unwrap(),
        "keep outside"
    );
}

#[test]
fn export_to_standard_output_or_a_file() {
    let server = TestServer::new();
    server.ok(&["write", "portable text", "--scope", "myapp"]);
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
fn export_selection_and_coverage() {
    use std::os::unix::fs::PermissionsExt;
    use support::server::ok;

    let server = TestServer::new();
    let scopes = [
        ("orchard:north", "normal"),
        ("orchard:south", "normal"),
        ("annex", "private"),
        ("vault-a", "confidential"),
        ("vault-b", "confidential"),
        ("blocked", "private"),
    ];
    for (scope, privacy) in scopes {
        server.ok(&["write", "fixture text", "--scope", scope]);
        server.ok(&["maintenance", "describe-scope", scope, "--privacy", privacy]);
    }
    let home = server.home.clone();
    drop(server);
    let server = TestServer::start(
        home,
        &[
            "--allow-scope",
            "orchard:*",
            "--allow-scope",
            "annex",
            "--allow-scope",
            "vault-*",
        ],
        &[],
    );
    let run = |args: &[&str]| {
        server
            .home
            .command(args)
            .env("MEMI_SCOPE", "annex")
            .output()
            .unwrap()
    };
    let decode = |bytes: &[u8]| {
        std::str::from_utf8(bytes)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .collect::<Vec<_>>()
    };
    let records = |args: &[&str]| {
        let output = run(args);
        assert!(output.status.success(), "{output:?}");
        assert!(output.stderr.is_empty());
        decode(&output.stdout)
    };
    for (extra, included, omitted, count) in [
        (
            vec![],
            json!({"normal":2,"private":1,"confidential":2}),
            json!({}),
            5,
        ),
        (
            vec!["--privacy", "normal"],
            json!({"normal":2}),
            json!({"private":1,"confidential":2}),
            2,
        ),
        (
            vec!["--privacy", "private"],
            json!({"normal":2,"private":1}),
            json!({"confidential":2}),
            3,
        ),
        (
            vec!["--privacy", "confidential"],
            json!({"normal":2,"private":1,"confidential":2}),
            json!({}),
            5,
        ),
        (
            vec!["--scope", "annex"],
            json!({"private":1}),
            json!({"normal":2,"confidential":2}),
            1,
        ),
        (
            vec!["--scope", "annex", "--privacy", "private"],
            json!({"private":1}),
            json!({"normal":2,"confidential":2}),
            1,
        ),
    ] {
        let mut args = vec!["export"];
        args.extend(extra);
        let rows = records(&args);
        assert_eq!(rows[0]["version"], 4);
        assert_eq!(rows[0]["schema"], 4);
        assert_eq!(rows[0]["partial"], true); // policy alone is partial
        assert_eq!(rows[0]["included"], included);
        assert_eq!(rows[0]["omitted"], omitted);
        assert_eq!(rows.len(), 1 + 2 * count);
        for row in rows.iter().filter(|row| row["type"] == "scope") {
            let (_, privacy) = scopes
                .iter()
                .find(|(name, _)| row["name"] == *name)
                .unwrap();
            assert_eq!(row["privacy"], *privacy);
            assert_ne!(row["name"], "blocked");
        }
        args.extend(["--out", "backup.jsonl"]);
        let report = ok(&run(&args));
        for key in ["included", "omitted", "partial"] {
            assert_eq!(report[key], rows[0][key]);
        }
        let path = server.home.path().join("backup.jsonl");
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        let file = decode(&fs::read(path).unwrap());
        assert_eq!(file[1..], rows[1..]);
    }
    let path = server.home.path().join("backup.jsonl");
    let original = fs::read(&path).unwrap();
    for (mut args, code, error) in [
        (
            vec!["export", "--scope", "orchard:*"],
            1,
            "invalid_argument",
        ),
        (
            vec!["export", "--scope", "annex", "--privacy", "normal"],
            1,
            "invalid_argument",
        ),
        (
            vec!["export", "--scope", "orchard:north", "--scope", "annex"],
            1,
            "invalid_argument",
        ),
        (
            vec!["--scope", "annex", "export", "--scope=orchard:north"],
            1,
            "invalid_argument",
        ),
        (
            vec!["export", "--privacy", "unknown"],
            1,
            "invalid_argument",
        ),
        (vec!["export", "--scope", "blocked"], 3, "permission_denied"),
    ] {
        let output = run(&args);
        assert!(output.stdout.is_empty(), "{args:?}: {output:?}");
        fault(&output, code, error);
        args.extend(["--out", "backup.jsonl"]);
        let output = run(&args);
        assert!(output.stdout.is_empty(), "{args:?}: {output:?}");
        fault(&output, code, error);
        assert_eq!(fs::read(&path).unwrap(), original);
    }
    server.ok(&["write", "literal asterisk", "--scope", "orchard:*"]);
    let rows = records(&["export", "--scope", "orchard:*"]);
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[1]["name"], "orchard:*");
    fs::write(
        server.home.path().join("batch"),
        "export --out backup.jsonl\n",
    )
    .unwrap();
    for selector in [["--scope", "annex"], ["--privacy", "normal"]] {
        let output = run(&[selector[0], selector[1], "exec", "--in", "batch"]);
        fault(&output, 1, "invalid_argument");
        assert_eq!(fs::read(&path).unwrap(), original);
    }
    let batch = server.home.path().join("batch");
    fs::write(
        &batch,
        "export --scope annex --privacy private --out subset.jsonl\n",
    )
    .unwrap();
    assert!(run(&["exec", "--in", "batch"]).status.success());
    let subset = fs::read(server.home.path().join("subset.jsonl")).unwrap();
    assert_eq!(decode(&subset)[0]["included"], json!({"private":1}));

    let to = TestServer::new();
    fs::write(to.home.path().join("subset.jsonl"), &subset).unwrap();
    for selector in ["--scope annex", "--privacy normal"] {
        fs::write(
            to.home.path().join("batch"),
            format!("import {selector} --in subset.jsonl\n"),
        )
        .unwrap();
        let output = to.run(&["exec", "--in", "batch"]);
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        let results = decode(&output.stdout);
        assert_eq!(results[0]["error"]["code"], "invalid_argument");
        assert_eq!(results[1]["failed"], 1);
        assert_eq!(to.ok(&["query", "--scope", "annex"])["items"], json!([]));
    }
}

#[test]
fn subset_export_closes_records_and_scans_all_cli_surfaces() {
    use support::server::{SubsetFixture, ok};

    let embedder = FakeEmbedder::start();
    let home = TestHome::new();
    home.embedding_config(&embedder.url, "dims = 768");
    let server = TestServer::start(home, &[], &[]);
    let fixture = SubsetFixture::seed(&server, true);
    let full = export_all(&server, &["--include-vectors", "--include-forgotten"]);
    assert!(
        full.iter()
            .any(|r| r["type"] == "relation" && r["to"]["memory"] == fixture.purged)
    );
    assert!(
        full.iter()
            .any(|r| r["type"] == "entity" && r["key"] == "host:sealcanary-curated")
    );
    assert!(
        full.iter()
            .any(|r| r["type"] == "vectors" && r["id"] == fixture.hidden)
    );
    let path = server.home.path().join("subset.jsonl");
    for include_forgotten in [false, true] {
        let mut args = vec!["export", "--privacy", "normal", "--include-vectors"];
        if include_forgotten {
            args.push("--include-forgotten");
        }
        let output = server.run(&args);
        assert!(output.status.success(), "{output:?}");
        fixture.scan(&output.stdout, include_forgotten);
        fixture.scan(&output.stderr, include_forgotten);
        let dropped = if include_forgotten { 5 } else { 6 };
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(&format!("{dropped} derived records"))
        );
        let rows = lines(std::str::from_utf8(&output.stdout).unwrap());
        let memories = rows
            .iter()
            .filter(|r| r["type"] == "memory")
            .collect::<Vec<_>>();
        let mut owners = vec![fixture.kept.as_str(), &fixture.intact];
        if include_forgotten {
            owners.extend([fixture.forgotten.as_str(), &fixture.forget_claim]);
        }
        assert_eq!(memories.len(), owners.len());
        assert!(
            memories
                .iter()
                .all(|r| owners.contains(&r["id"].as_str().unwrap()))
        );
        assert!(
            memories
                .iter()
                .any(|r| r["id"] == fixture.kept && r["state"] == "superseded")
        );
        let of = |kind: &str| {
            rows.iter()
                .filter(|r| r["type"] == kind)
                .collect::<Vec<_>>()
        };
        for row in of("vectors") {
            assert!(owners.contains(&row["id"].as_str().unwrap()));
            assert!(full.contains(row), "wrong vector owner or payload");
        }
        assert_eq!(of("vectors").len(), owners.len());
        let versions = of("version");
        assert_eq!(versions.len(), 1);
        assert_eq!(versions[0]["id"], fixture.kept);
        assert_eq!(versions[0]["snapshot"]["id"], fixture.kept);
        assert_eq!(versions[0]["snapshot"]["scope"], "work:a");
        assert_eq!(versions[0]["snapshot"]["text"], "Visible old snapshot");
        assert_eq!(of("binding").len(), 1);
        assert_eq!(of("binding")[0]["pattern"], "work:a");
        assert_eq!(of("package").len(), 1);
        assert_eq!(of("package")[0]["definition"]["name"], "shared");
        assert_eq!(of("saved_view").len(), 1);
        assert_eq!(of("saved_view")[0]["name"], "keep-view");
        let entities = of("entity");
        assert_eq!(entities.len(), 3);
        assert!(entities.iter().any(|r| r["key"] == "host:projection-only"));
        assert!(
            entities
                .iter()
                .any(|r| r["key"] == "host:shared" && r["aliases"] == json!(["host:shared-alias"]))
        );
        assert!(entities.iter().any(|r| r["key"] == "host:included-end"));
        let relations = of("relation");
        assert_eq!(relations.len(), if include_forgotten { 6 } else { 4 });
        for edge in &relations {
            assert_eq!(edge["scope"], "work:a");
            for end in [&edge["from"], &edge["to"]] {
                if let Some(id) = end["memory"].as_str() {
                    assert!(owners.contains(&id));
                } else {
                    assert!(entities.iter().any(|r| r["key"] == end["entity"]));
                }
            }
        }
        assert!(relations.iter().any(|r| r["relation"] == "derived_from"
            && r["from"]["memory"] == fixture.intact
            && r["source_version"] == 1));
        assert!(relations.iter().any(|r| r["relation"] == "depends_on"
            && r["from"]["memory"] == fixture.kept
            && r.get("evidence").is_none()));
        assert!(relations.iter().any(|r| r["relation"] == "depends_on"
            && r["from"]["memory"] == fixture.intact
            && r["evidence"] == fixture.kept));
        assert_eq!(
            relations
                .iter()
                .any(|r| r["relation"] == "contradicts" && r["evidence"] == fixture.forgotten),
            include_forgotten
        );
        assert!(of("event").is_empty());

        args.extend(["--out", path.to_str().unwrap()]);
        let result = server.run(&args);
        fixture.scan(&result.stdout, include_forgotten);
        fixture.scan(&result.stderr, include_forgotten);
        assert_eq!(ok(&result)["dropped_derivatives"], dropped);
        let file = fs::read(&path).unwrap();
        fixture.scan(&file, include_forgotten);
        assert_eq!(rows[1..], lines(std::str::from_utf8(&file).unwrap())[1..]);
    }

    let baseline = fs::read(&path).unwrap();
    server.ok(&["write", "Literal star scope", "--scope", "work:*"]);
    for extra in [
        vec![
            "--scope",
            SubsetFixture::HIDDEN_SCOPE,
            "--privacy",
            "normal",
        ],
        vec!["--scope", "work:*"],
    ] {
        let mut args = vec!["export"];
        args.extend(extra);
        for file in [false, true] {
            if file {
                args.extend(["--out", path.to_str().unwrap()]);
            }
            let out = server.run(&args);
            assert!(out.stdout.is_empty());
            fixture.scan(&out.stdout, false);
            fixture.scan(&out.stderr, false);
            fault(&out, 1, "invalid_argument");
            assert_eq!(fs::read(&path).unwrap(), baseline);
        }
    }

    let conn = rusqlite::Connection::open(server.home.path().join("memi.db")).unwrap();
    for (field, wrong) in [
        ("$.id", fixture.hidden.as_str()),
        ("$.scope", SubsetFixture::HIDDEN_SCOPE),
    ] {
        let original: String = conn.query_row("SELECT snapshot_json FROM memory_versions v JOIN memories m ON m.id=v.memory_id WHERE m.public_id=?1", [&fixture.kept], |r| r.get(0)).unwrap();
        conn.execute("UPDATE memory_versions SET snapshot_json=json_set(snapshot_json,?1,?2) WHERE memory_id=(SELECT id FROM memories WHERE public_id=?3)", rusqlite::params![field,wrong,fixture.kept]).unwrap();
        for out in [
            server.run(&["export", "--scope", "work:a"]),
            server.run(&[
                "export",
                "--scope",
                "work:a",
                "--out",
                path.to_str().unwrap(),
            ]),
        ] {
            fixture.scan(&out.stdout, false);
            fixture.scan(&out.stderr, false);
            assert_eq!(out.status.code(), Some(2));
            assert!(
                String::from_utf8_lossy(&out.stderr)
                    .contains("version snapshot owner does not match")
            );
        }
        assert_eq!(fs::read(&path).unwrap(), baseline);
        conn.execute("UPDATE memory_versions SET snapshot_json=?1 WHERE memory_id=(SELECT id FROM memories WHERE public_id=?2)", rusqlite::params![original,fixture.kept]).unwrap();
    }
}

#[test]
fn subset_export_does_not_redact_authored_content() {
    let server = TestServer::new();
    let copied = "copied signed-off phrase / 01940000-0000-7000-8000-00eeeeeeeeee";
    server.ok(&["write", "Only a private fixture", "--scope", "other"]);
    server.ok(&[
        "maintenance",
        "describe-scope",
        "other",
        "--privacy",
        "private",
    ]);
    let metadata = json!({"copy":copied}).to_string();
    let refs = json!([{"locator":"invented/local.md","description":copied}]).to_string();
    let field = json!({"place":copied}).to_string();
    let memory = server.ok(&[
        "write",
        "--scope",
        "work:a",
        "--type",
        "reference",
        "--fields",
        &field,
        "--metadata",
        &metadata,
        "--references",
        &refs,
        copied,
    ]);
    server.ok(&[
        "write",
        "--id",
        memory["memory"]["id"].as_str().unwrap(),
        "Later wording",
    ]);
    let package = server.home.path().join("copied-definition.json");
    fs::write(
        &package,
        json!({"name":"shared","description":copied}).to_string(),
    )
    .unwrap();
    server.ok(&["package", "apply", "--in", package.to_str().unwrap()]);
    server.ok(&["package", "bind", "shared", "*"]);
    let rows = export_all(&server, &["--privacy", "normal"]);
    for (kind, path) in [
        ("package", "/definition/description"),
        ("version", "/snapshot/text"),
        ("version", "/snapshot/metadata/copy"),
        ("memory", "/metadata/copy"),
        ("memory", "/references/0/description"),
        ("memory", "/fields/place"),
    ] {
        assert_eq!(
            rows.iter()
                .find(|r| r["type"] == kind)
                .unwrap()
                .pointer(path)
                .unwrap(),
            copied
        );
    }
}

#[test]
fn export_full_and_empty_filtered_selection() {
    let server = TestServer::new();
    server.ok(&["write", "confidential fixture", "--scope", "cabinet"]);
    server.ok(&[
        "maintenance",
        "describe-scope",
        "cabinet",
        "--privacy",
        "confidential",
    ]);
    let full = export_all(&server, &[]);
    assert_eq!(full[0]["partial"], false);
    assert_eq!(full[0]["included"], json!({"confidential":1}));
    assert_eq!(full[0]["omitted"], json!({}));
    let none = server.run(&["export", "--privacy", "private"]);
    assert!(none.stdout.is_empty());
    fault(&none, 1, "invalid_argument");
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

// ─── Export format 2 and import (tasks 13.1, 13.2) ───────────────────────────

const SOFTWARE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/docs/packages/software.toml");
const SESSION: &str = "session:01abcdef-0000-4000-8000-000000000001";

fn lines(text: &str) -> Vec<Value> {
    text.lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn export_all(server: &TestServer, extra: &[&str]) -> Vec<Value> {
    let mut args = vec!["export"];
    args.extend_from_slice(extra);
    let out = server.run(&args);
    assert!(out.status.success(), "{out:?}");
    lines(&String::from_utf8(out.stdout).unwrap())
}

fn write_jsonl(server: &TestServer, name: &str, records: &[Value]) -> PathBuf {
    let path = server.home.path().join(name);
    let text = records
        .iter()
        .map(|record| format!("{record}\n"))
        .collect::<String>();
    fs::write(&path, text).unwrap();
    path
}

fn header() -> Value {
    json!({"type":"header","format":"memi-export","version":4,"schema":4,"exported_at":"2026-01-01T00:00:00Z"})
}

fn restore_scope(name: &str, level: Option<&str>) -> Value {
    let mut row = json!({"type":"scope","name":name,"created_at":"2026-01-01T00:00:00Z"});
    if let Some(level) = level {
        row["privacy"] = json!(level);
    }
    row
}

fn restore_rows(to: &TestServer, mode: &str, rows: &[Value]) -> std::process::Output {
    let file = write_jsonl(to, "restore.jsonl", rows);
    to.run(&[
        "import",
        "--on-conflict",
        mode,
        "--in",
        file.to_str().unwrap(),
    ])
}

fn fixture_memory(index: usize, scope: &str) -> Value {
    json!({"type":"memory","scope":scope,"id":format!("01940000-0000-7000-8000-{index:012x}"),
        "text":format!("Invented sample {index}"),"created_at":"2026-01-01T00:00:00Z"})
}

#[test]
fn whole_restore_validates_declarations_through_eof() {
    use std::{io::Write, process::Stdio};
    let to = TestServer::new();
    let before = export_all(&to, &[]);
    let mut rows = vec![
        header(),
        restore_scope("sample", Some("private")),
        fixture_memory(1, "sample"),
    ];
    rows.extend(std::iter::repeat_n(
        restore_scope("sample", Some("private")),
        998,
    ));
    for level in ["unknown", "normal"] {
        rows.push(restore_scope("sample", Some(level)));
        assert_eq!(
            fault(&restore_rows(&to, "skip", &rows), 1, "invalid_argument")["recovery"]["committed"],
            0
        );
        let mut child = to
            .home
            .command(&["import"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        for row in &rows[..rows.len() - 1] {
            writeln!(stdin, "{row}").unwrap();
        }
        assert_eq!(&export_all(&to, &[])[1..], &before[1..]);
        writeln!(stdin, "{}", rows.last().unwrap()).unwrap();
        drop(stdin);
        assert_eq!(
            fault(&child.wait_with_output().unwrap(), 1, "invalid_argument")["recovery"]["committed"],
            0
        );
        assert_eq!(&export_all(&to, &[])[1..], &before[1..]);
        rows.pop();
    }
    let file = write_jsonl(&to, "duplicate.jsonl", &rows);
    let mut output = fs::OpenOptions::new().append(true).open(&file).unwrap();
    writeln!(
        output,
        r#"{{"type":"scope","name":"sample","created_at":"2026-01-01T00:00:00Z","privacy":"normal","privacy":"private"}}"#
    )
    .unwrap();
    let result = to.run(&["import", "--in", file.to_str().unwrap()]);
    assert_eq!(
        fault(&result, 1, "invalid_argument")["recovery"]["committed"],
        0
    );
    assert_eq!(&export_all(&to, &[])[1..], &before[1..]);
    let file = write_jsonl(&to, "duplicate-type.jsonl", &rows);
    let mut output = fs::OpenOptions::new().append(true).open(&file).unwrap();
    writeln!(
        output,
        r#"{{"type":"scope","type":"scope","name":"sample","created_at":"2026-01-01T00:00:00Z","privacy":"unknown"}}"#
    )
    .unwrap();
    let result = to.run(&["import", "--in", file.to_str().unwrap()]);
    assert_eq!(
        fault(&result, 1, "invalid_argument")["recovery"]["committed"],
        0
    );
    assert_eq!(&export_all(&to, &[])[1..], &before[1..]);
    rows.push(json!({"type":"invalid_record"}));
    assert_eq!(
        fault(&restore_rows(&to, "skip", &rows), 1, "invalid_argument")["recovery"]["committed"],
        1000
    );
    assert_eq!(to.ok(&["stats", "--privacy", "confidential"])["total"], 1);
}

#[test]
fn late_scope_declarations_protect_file_and_stdin_batches() {
    for input in ["file", "stdin"] {
        for partial in [false, true] {
            for mode in ["skip", "replace"] {
                let case = format!("{input}, partial={partial}, mode={mode}");
                let to = TestServer::new();
                to.ok(&["write", "fixture already at normal", "--scope", "promoted"]);
                let mut h = header();
                h["partial"] = json!(partial);
                let mut rows = vec![h, fixture_memory(1, "fresh"), fixture_memory(2, "promoted")];
                rows.extend((3..=1000).map(|i| fixture_memory(i, "fresh")));
                rows.extend([
                    json!({"type":"invalid_record"}),
                    restore_scope("fresh", Some("private")),
                    restore_scope("promoted", Some("confidential")),
                ]);
                let restore = |rows: &[Value]| {
                    if input == "file" {
                        restore_rows(&to, mode, rows)
                    } else {
                        write_jsonl(&to, "restore.jsonl", rows);
                        to.home.run_script(&format!(
                            r#""$MEMI_BIN" import --on-conflict {mode} < restore.jsonl"#
                        ))
                    }
                };
                let output = restore(&rows);
                assert_eq!(
                    fault(&output, 1, "invalid_argument")["recovery"]["committed"],
                    1000,
                    "{case}"
                );
                let total = |privacy| to.ok(&["stats", "--privacy", privacy])["total"].clone();
                assert_eq!(total("normal"), 0, "{case}");
                assert_eq!(total("private"), 997, "{case}");
                assert_eq!(total("confidential"), 999, "{case}");
                rows.remove(1001);
                let replay = restore(&rows);
                assert!(replay.status.success(), "{case}: {replay:?}");
                assert_eq!(
                    value(&replay)["input_coverage"]["partial"],
                    partial,
                    "{case}"
                );
                assert_eq!(total("normal"), 0, "{case}");
                assert_eq!(total("confidential"), 1001, "{case}");
            }
        }
    }
}

#[test]
fn whole_restore_checks_coverage_and_merges_levels() {
    let to = TestServer::new();
    let file = to.home.path().join("restore.jsonl");
    for number in ["1.0", "1e0", "-1", "null"] {
        let raw = header().to_string();
        fs::write(
            &file,
            format!(
                "{},\"partial\":true,\"included\":{{\"normal\":{number}}}}}\n",
                &raw[..raw.len() - 1]
            ),
        )
        .unwrap();
        fault(
            &to.run(&["import", "--in", file.to_str().unwrap()]),
            1,
            "invalid_argument",
        );
    }
    let mut partial = header();
    partial["partial"] = json!(true);
    partial["included"] = json!({"private":1});
    partial["omitted"] = json!({"confidential":2});
    let memory = fixture_memory(1, "sample");
    let first = restore_rows(
        &to,
        "skip",
        &[
            partial,
            restore_scope("sample", Some("private")),
            memory.clone(),
        ],
    );
    assert!(first.status.success(), "{first:?}");
    assert_eq!(
        value(&first)["input_coverage"],
        json!({"partial":true,"included":{"private":1},"omitted":{"confidential":2}})
    );
    let level = || to.ok(&["catalog", "--scopes"])["scopes"][0]["privacy"].clone();
    assert_eq!(level(), "private");
    for (mode, privacy) in [
        ("skip", Some("confidential")),
        ("skip", Some("normal")),
        ("replace", None),
    ] {
        let result = restore_rows(&to, mode, &[header(), restore_scope("sample", privacy)]);
        assert!(result.status.success(), "{result:?}");
        assert!(value(&result)["input_coverage"]["partial"].is_null());
        assert_eq!(level(), "confidential");
    }
    let before = export_all(&to, &[]);
    let scope_updates = || {
        to.ok(&[
            "events",
            "--kind",
            "scope.updated",
            "--privacy",
            "confidential",
        ])["events"]
            .clone()
    };
    let before_events = scope_updates();
    assert!(!before_events.as_array().unwrap().is_empty());
    for mode in ["skip", "replace"] {
        for partial in [false, true] {
            for across_batches in [false, true] {
                let mut h = header();
                h["partial"] = json!(partial);
                let mut rows = vec![h, restore_scope("sample", Some("normal"))];
                if across_batches {
                    // A kept level in the first batch must survive result aggregation.
                    rows.extend((2..=1000).map(|i| fixture_memory(i, "filler")));
                }
                rows.push(memory.clone());
                let result = restore_rows(&to, mode, &rows);
                assert!(result.status.success(), "{result:?}");
                assert_eq!(
                    value(&result)["retained_privacy"],
                    json!({"sample":"confidential"})
                );
                assert!(export_all(&to, &["--scope", "sample"]).contains(&before[1]));
                assert_eq!(scope_updates(), before_events);
            }
        }
    }
}

#[test]
fn whole_restore_partial_cross_batch_merge_and_alias_round_trip() {
    let from = TestServer::new();
    software_store(&from);
    from.ok(&["entity", "alias", "host:node1", "host:build-node"]);
    let mut seed = vec![header()];
    seed.extend((1..=1001).map(|i| fixture_memory(i, "project:a")));
    let result = restore_rows(&from, "skip", &seed);
    assert!(result.status.success(), "{result:?}");
    let first = seed[1]["id"].as_str().unwrap();
    from.ok(&["write", "Revised invented sample", "--id", first]);
    let evidence = seed[3]["id"].as_str().unwrap();
    from.ok(&[
        "link",
        "add",
        first,
        "host:node1",
        "--relation",
        "about",
        "--evidence",
        evidence,
    ]);
    from.ok(&["write", "omitted fixture", "--scope", "project:b"]);
    from.ok(&[
        "maintenance",
        "describe-scope",
        "project:b",
        "--privacy",
        "private",
    ]);
    let subset = export_all(&from, &["--privacy", "normal"]);
    assert!(subset.len() > 1001);
    assert_eq!(subset[0]["partial"], true);
    assert!(
        subset
            .iter()
            .position(|row| row["type"] == "memory" && row["id"] == first)
            .unwrap()
            <= 1000
    );
    assert!(
        subset
            .iter()
            .position(|row| row["type"] == "relation" && row["from"]["memory"] == first)
            .unwrap()
            > 1000
    );
    for mode in ["skip", "replace"] {
        let to = TestServer::new();
        // Preinstall shared definitions, but leave the entity and its aliases for the merge.
        let shared = subset
            .iter()
            .filter(|row| {
                !matches!(
                    row["type"].as_str(),
                    Some("entity" | "memory" | "version" | "relation")
                )
            })
            .cloned()
            .collect::<Vec<_>>();
        let result = restore_rows(&to, "skip", &shared);
        assert!(result.status.success(), "{result:?}");
        to.ok(&[
            "maintenance",
            "describe-scope",
            "project:a",
            "--privacy",
            "private",
        ]);
        let local = to.ok(&[
            "write",
            "Retained local sample",
            "--scope",
            "project:b",
            "--entity",
            "host:local-node",
        ]);
        let other = to.ok(&["write", "Other retained sample", "--scope", "project:b"]);
        let local_id = local["memory"]["id"].as_str().unwrap();
        let other_id = other["memory"]["id"].as_str().unwrap();
        to.ok(&["link", "add", local_id, other_id, "--relation", "related"]);
        let retained = export_all(&to, &["--scope", "project:b"]);
        let mut prior = seed[2].clone();
        prior["text"] = json!("Locally changed record");
        let result = restore_rows(&to, "skip", &[header(), prior.clone()]);
        assert!(result.status.success(), "{result:?}");
        let result = restore_rows(&to, mode, &subset);
        assert!(result.status.success(), "{result:?}");
        assert_eq!(
            value(&result)["retained_privacy"],
            json!({"project:a":"private"})
        );
        assert_eq!(
            value(&result)[if mode == "skip" {
                "skipped"
            } else {
                "replaced"
            }],
            1
        );
        let replay = restore_rows(&to, "skip", &subset);
        assert!(replay.status.success(), "{replay:?}");
        assert_eq!(value(&replay)["skipped"], 1002);
        assert_eq!(
            &export_all(&to, &["--scope", "project:b"])[1..],
            &retained[1..]
        );
        let restored = export_all(&to, &["--scope", "project:a"]);
        for row in &subset[1..] {
            if row["type"] == "scope" {
                let scope = restored.iter().find(|r| r["type"] == "scope").unwrap();
                assert_eq!(scope["name"], row["name"]);
                assert_eq!(scope["privacy"], "private");
            } else if row["id"] != prior["id"] || mode == "replace" {
                assert!(restored.contains(row), "not restored: {row}");
            }
        }
        for alias in ["host:N1", "host:build-node"] {
            let entity = to.ok(&["entity", "show", alias, "--scope", "project:a"]);
            assert_eq!(entity["key"], "host:node1");
            assert_eq!(entity["aliases"], json!(["host:build-node", "host:n1"]));
        }
        let before = export_all(&to, &[]);
        let orphan = subset.iter().find(|row| row["type"] == "version").unwrap();
        let cross_scope = json!({"type":"memory","id":local_id,"scope":"project:a","text":"not its owner","created_at":"2026-01-01T00:00:00Z"});
        for row in [orphan, &cross_scope] {
            fault(
                &restore_rows(&to, mode, &[subset[0].clone(), row.clone()]),
                3,
                "conflict",
            );
            assert_eq!(&export_all(&to, &[])[1..], &before[1..]);
        }
    }
}

#[test]
fn partial_replace_keeps_local_history_and_links_without_rewriting_evidence() {
    use support::server::ok;

    let source = TestServer::new();
    let wrote = source.ok(&["write", "Initial fixture", "--scope", "garden"]);
    let id = wrote["memory"]["id"].as_str().unwrap();
    let peer = source.ok(&["write", "Linked fixture", "--scope", "garden"]);
    let peer_id = peer["memory"]["id"].as_str().unwrap();
    source.ok(&["write", "Second fixture", "--id", id]);
    source.ok(&["link", "add", id, peer_id, "--relation", "related"]);
    let baseline = export_all(&source, &[]);
    source.ok(&["write", "Third fixture", "--id", id]);
    let subset = export_all(&source, &["--scope", "garden"]);
    let destination = TestServer::new();
    ok(&restore_rows(&destination, "skip", &baseline));
    let omitted = destination.ok(&["write", "Omitted fixture", "--scope", "shed"]);
    let omitted_id = omitted["memory"]["id"].as_str().unwrap();
    destination.ok(&["link", "add", omitted_id, id, "--relation", "related"]);
    let before = export_all(&destination, &[]);

    let mut older = subset
        .iter()
        .find(|row| row["id"] == id && row["type"] == "memory")
        .unwrap()
        .clone();
    older["version"] = json!(1);
    fault(
        &restore_rows(&destination, "replace", &[subset[0].clone(), older]),
        3,
        "conflict",
    );
    assert_eq!(export_all(&destination, &[])[1..], before[1..]);

    // Keep a relation not selected by the backup, including its scope and endpoints.
    let unrelated = before
        .iter()
        .find(|row| row["from"]["memory"] == omitted_id)
        .unwrap();
    let mut batched = subset.clone();
    let child = batched
        .iter()
        .position(|row| row["type"] == "version")
        .unwrap();
    batched.splice(child..child, (100..1100).map(|i| fixture_memory(i, "fill")));
    let result = ok(&restore_rows(&destination, "replace", &batched));
    assert_eq!(result["replaced"], 1, "{result}");
    assert_eq!(result["skipped"], 1, "{result}");
    let restored = export_all(&destination, &[]);
    assert!(restored.contains(unrelated));
    for child in subset
        .iter()
        .filter(|row| matches!(row["type"].as_str(), Some("version" | "relation")))
    {
        assert!(restored.contains(child), "missing supplied child: {child}");
    }
    assert_eq!(
        destination.ok(&["--no-touch", "get", id])["memories"][0]["text"],
        "Third fixture"
    );

    destination.ok(&[
        "link",
        "add",
        omitted_id,
        peer_id,
        "--relation",
        "related",
        "--evidence",
        id,
    ]);
    let before = export_all(&destination, &[]);
    let mut changed = subset
        .into_iter()
        .find(|row| row["id"] == id && row["type"] == "memory")
        .unwrap();
    changed["text"] = json!("Would change unsupplied evidence");
    fault(
        &restore_rows(&destination, "replace", &[batched[0].clone(), changed]),
        3,
        "conflict",
    );
    assert_eq!(export_all(&destination, &[])[1..], before[1..]);
}

#[test]
fn whole_restore_partial_entity_alias_conflicts_are_atomic() {
    let mut partial = header();
    partial["partial"] = json!(true);
    let entity = |key: &str, aliases: &[&str]| json!({"type":"entity","key":key,"aliases":aliases});
    for mode in ["skip", "replace"] {
        let to = TestServer::new();
        let original = to.ok(&["entity", "add", "host:original"]);
        to.ok(&["entity", "alias", "host:original", "host:owned"]);
        to.ok(&["entity", "alias", "host:original", "host:extra"]);
        let mut hidden = fixture_memory(1, "hidden-fixture");
        hidden["state"] = json!("inactive");
        hidden["entities"] = json!(["host:!unresolved-hidden"]);
        let mut forgotten = fixture_memory(2, "forgotten-fixture");
        forgotten["state"] = json!("forgotten");
        forgotten["forgotten_at"] = forgotten["created_at"].clone();
        forgotten["entities"] = json!(["host:!unresolved-forgotten"]);
        let seed = restore_rows(
            &to,
            "skip",
            &[
                header(),
                restore_scope("hidden-fixture", Some("confidential")),
                hidden,
                forgotten,
            ],
        );
        assert!(seed.status.success(), "{seed:?}");
        let snapshot = || export_all(&to, &["--include-forgotten"]);
        let before = snapshot();
        let mut taken = entity("host:incoming", &["host:free"]);
        taken["id"] = original["entity"]["id"].clone();
        let mut reused = entity("host:original", &["host:owned"]);
        reused["id"] = json!("01940000-0000-7000-8000-000000000099");
        let mut reassigned = entity("host:incoming", &["host:free"]);
        reassigned["id"] = reused["id"].clone();
        let mut claims = vec![partial.clone()];
        claims.extend(std::iter::repeat_n(reused, 1000));
        claims.push(reassigned);
        fault(&restore_rows(&to, mode, &claims), 3, "conflict");
        assert_eq!(snapshot()[1..], before[1..]);
        let cases = [
            vec![entity("host:OWNED", &["host:free"])],
            vec![entity("host:incoming", &["host:free", "host:ORIGINAL"])],
            vec![entity("host:incoming", &["host:free", "host:OWNED"])],
            vec![taken],
            vec![entity(
                "host:incoming",
                &["host:free", "host:!UNRESOLVED-HIDDEN"],
            )],
            vec![entity(
                "host:incoming",
                &["host:free", "host:!unresolved-forgotten"],
            )],
            vec![
                entity("host:incoming", &["host:free"]),
                entity("host:FREE", &[]),
            ],
            vec![entity("host:original", &["host:owned", "host:new"])],
        ];
        for (index, rows) in cases.into_iter().enumerate() {
            let rows = std::iter::once(partial.clone())
                .chain(rows)
                .collect::<Vec<_>>();
            let result = restore_rows(&to, mode, &rows);
            fault(&result, 3, "conflict");
            let diagnostics = format!(
                "{}{}",
                String::from_utf8_lossy(&result.stdout),
                String::from_utf8_lossy(&result.stderr)
            );
            for private in [
                "hidden-fixture",
                "forgotten-fixture",
                "unresolved-",
                "Invented sample",
            ] {
                assert!(
                    !diagnostics.to_lowercase().contains(&private.to_lowercase()),
                    "{diagnostics}"
                );
            }
            if index == 7 {
                assert!(diagnostics.contains("memi entity alias"), "{diagnostics}");
            }
            assert_eq!(snapshot()[1..], before[1..]);
        }
        let result = restore_rows(
            &to,
            mode,
            &[partial.clone(), entity("host:ORIGINAL", &["host:OWNED"])],
        );
        assert!(result.status.success(), "{result:?}");
        assert_eq!(snapshot()[1..], before[1..]);

        // The exact-case type does not conflate an alias with a differently cased key.
        to.ok(&["package", "apply", "--in", SOFTWARE]);
        to.ok(&["entity", "add", "branch:Ops"]);
        let result = restore_rows(
            &to,
            mode,
            &[partial.clone(), entity("branch:main", &["branch:ops"])],
        );
        assert!(result.status.success(), "{result:?}");
        for (name, key) in [("branch:Ops", "branch:Ops"), ("branch:ops", "branch:main")] {
            assert_eq!(to.ok(&["entity", "show", name])["key"], key);
        }
    }
}

#[test]
fn whole_restore_all_levels_preserve_exported_rows() {
    let from = TestServer::new();
    for (scope, level) in [
        ("orchard", "normal"),
        ("shed", "private"),
        ("loft", "confidential"),
    ] {
        let wrote = from.ok(&["write", "Invented initial sample", "--scope", scope]);
        let id = wrote["memory"]["id"].as_str().unwrap();
        from.ok(&["write", "Invented revised sample", "--id", id]);
        if level == "private" {
            from.ok(&["maintenance", "forget", id]);
        }
        from.ok(&["maintenance", "describe-scope", scope, "--privacy", level]);
    }
    let backup = export_all(&from, &["--include-forgotten"]);
    assert_eq!(backup[0]["partial"], false);
    let to = TestServer::new();
    let result = restore_rows(&to, "skip", &backup);
    assert!(result.status.success(), "{result:?}");
    assert_eq!(
        value(&result)["input_coverage"]["included"],
        json!({"normal":1,"private":1,"confidential":1})
    );
    assert_eq!(
        &export_all(&to, &["--include-forgotten"])[1..],
        &backup[1..]
    );

    let subset = export_all(&from, &["--privacy", "private", "--include-forgotten"]);
    let to = TestServer::new();
    to.ok(&["write", "Unrelated invented sample", "--scope", "loft"]);
    to.ok(&["write", "Existing invented sample", "--scope", "orchard"]);
    to.ok(&[
        "maintenance",
        "describe-scope",
        "orchard",
        "--privacy",
        "confidential",
    ]);
    let before = export_all(&to, &[]);
    for mode in ["skip", "replace"] {
        let result = restore_rows(&to, mode, &subset);
        assert!(result.status.success(), "{result:?}");
        let report = value(&result);
        assert_eq!(report["input_coverage"]["partial"], true);
        assert_eq!(
            report["retained_privacy"],
            json!({"orchard":"confidential"})
        );
        let restored = export_all(&to, &["--include-forgotten"]);
        for row in subset.iter().skip(1).chain(before.iter().skip(1)) {
            if row["type"] != "scope" {
                assert!(restored.contains(row), "{mode}: missing {row}");
            }
        }
    }
}

/// The spec's store: `software` bound to `project:*`, a curated `host:node1` with an alias, and
/// a memory in `project:a` that mentions it and is `about` it.
fn software_store(server: &TestServer) -> String {
    server.ok(&["package", "apply", "--in", SOFTWARE]);
    server.ok(&["package", "bind", "software", "project:*"]);
    server.ok(&["entity", "add", "host:node1", "--name", "First node"]);
    server.ok(&["entity", "alias", "host:node1", "host:n1"]);
    let memory = server.ok(&[
        "write",
        "--scope",
        "project:a",
        "--entity",
        "host:node1",
        "The first node runs the build",
    ]);
    let id = memory["memory"]["id"].as_str().unwrap().to_owned();
    server.ok(&["link", "add", &id, "host:node1", "--relation", "about"]);
    id
}

#[test]
fn partial_restore_keeps_an_interior_asterisk_literal() {
    let from = TestServer::new();
    let to = TestServer::new();
    from.ok(&["package", "apply", "--in", SOFTWARE]);
    from.ok(&["package", "bind", "software", "project:*"]);
    from.ok(&["write", "--scope", "project:a*b", "sample"]);
    let file = to.home.path().join("transfer.jsonl");
    let path = file.to_str().unwrap();
    from.ok(&["export", "--scope", "project:a*b", "--out", path]);
    let result = to.ok(&["import", "--in", path]);
    assert_eq!(result["imported"], 1);
    let bindings: Vec<_> = export_all(&to, &[])
        .into_iter()
        .filter(|row| row["type"] == "binding")
        .map(|row| row["pattern"].clone())
        .collect();
    assert_eq!(bindings, [json!("project:a*b")]);
}

#[test]
fn partial_restore_reuses_wider_binding_on_skip() {
    partial_restore_binding_coverage("skip");
}

#[test]
fn partial_restore_reuses_wider_binding_on_replace() {
    partial_restore_binding_coverage("replace");
}

fn partial_restore_binding_coverage(mode: &str) {
    let from = TestServer::new();
    from.ok(&["package", "apply", "--in", SOFTWARE]);
    from.ok(&["package", "bind", "software", "project:*"]);
    from.ok(&["write", "Imported fixture", "--scope", "project:a"]);
    let subset = export_all(&from, &["--scope", "project:a"]);
    assert_eq!(subset[0]["partial"], true);
    let binding = subset.iter().find(|row| row["type"] == "binding").unwrap();
    assert_eq!(binding["pattern"], "project:a");

    let to = TestServer::new();
    to.ok(&["package", "apply", "--in", SOFTWARE]);
    to.ok(&["package", "bind", "software", "project:*"]);
    for scope in ["project:a", "project:b"] {
        to.ok(&["write", "Local fixture", "--scope", scope]);
    }
    let package_rows = || {
        export_all(&to, &[])
            .into_iter()
            .filter(|row| matches!(row["type"].as_str(), Some("package" | "binding")))
            .collect::<Vec<_>>()
    };
    let db = rusqlite::Connection::open(to.home.path().join("memi.db")).unwrap();
    let change_count = || {
        db.query_row(
            "SELECT count(*) FROM package_changes WHERE package='software'",
            [],
            |row| row.get::<_, i64>(0),
        )
        .unwrap()
    };
    let (before, changes) = (package_rows(), change_count());
    let result = restore_rows(&to, mode, &subset);
    assert!(result.status.success(), "{mode}: {result:?}");
    assert_eq!(value(&result)["imported"], 1);
    assert_eq!(package_rows(), before);
    assert_eq!(change_count(), changes);

    // Without a covering binding, applying the literal would configure existing local data.
    let uncovered = TestServer::new();
    uncovered.ok(&["package", "apply", "--in", SOFTWARE]);
    uncovered.ok(&["package", "bind", "software", "project:b"]);
    uncovered.ok(&["write", "Uncovered local fixture", "--scope", "project:a"]);
    let before = export_all(&uncovered, &[]);
    fault(&restore_rows(&uncovered, mode, &subset), 3, "conflict");
    assert_eq!(&export_all(&uncovered, &[])[1..], &before[1..]);
}

#[test]
fn export_holds_vocabularies_entities_and_relations() {
    let server = TestServer::new();
    let id = software_store(&server);
    let records = export_all(&server, &["--scope", "project:a"]);
    assert_eq!(records[0]["type"], "header");
    assert_eq!(records[0]["version"], 4);
    assert_eq!(records[0]["schema"], 4);
    let of = |kind: &str| {
        records
            .iter()
            .filter(|r| r["type"] == kind)
            .collect::<Vec<_>>()
    };
    let vocabularies = of("package");
    assert_eq!(vocabularies.len(), 1, "{records:?}");
    assert_eq!(vocabularies[0]["definition"]["name"], "software");
    assert_eq!(vocabularies[0]["version"], 1);
    let bindings = of("binding");
    assert_eq!(bindings.len(), 1);
    assert_eq!(bindings[0]["package"], "software");
    assert_eq!(bindings[0]["pattern"], "project:a");
    assert!(export_all(&server, &[]).iter().any(|r| {
        r["type"] == "binding" && r["package"] == "software" && r["pattern"] == "project:*"
    }));
    let entities = of("entity");
    let node = entities
        .iter()
        .find(|e| e["key"] == "host:node1")
        .unwrap_or_else(|| panic!("{records:?}"));
    assert_eq!(node["aliases"], json!(["host:n1"]));
    assert_eq!(node["name"], "First node");
    assert_eq!(node["curated"], true);
    let relations = of("relation");
    assert_eq!(relations.len(), 1);
    assert_eq!(relations[0]["from"], json!({"memory": id}));
    assert_eq!(relations[0]["to"], json!({"entity": "host:node1"}));
    assert_eq!(relations[0]["relation"], "about");
    assert_eq!(relations[0]["scope"], "project:a");
    assert!(of("link").is_empty());
    // Record order (design D18): vocabularies, bindings, scopes, entities, memories, relations.
    let order = records
        .iter()
        .map(|r| r["type"].as_str().unwrap())
        .collect::<Vec<_>>();
    let position = |kind: &str| order.iter().position(|k| *k == kind).unwrap();
    assert!(position("package") < position("binding"));
    assert!(position("binding") < position("scope"));
    assert!(position("scope") < position("entity"));
    assert!(position("entity") < position("memory"));
    assert!(position("memory") < position("relation"));
}

#[test]
fn historical_backup_preserves_records_relations_and_restore_outcomes() {
    let mut from = TestServer::new();
    let stamp = "2026-01-01T00:00:00Z";
    let fixtures = [
        ("forgotten", "Retired orchard checklist"),
        ("superseded", "Previous irrigation schedule"),
        ("invalidated", "Incorrect soil reading"),
        ("inactive", "Dormant greenhouse plan"),
        ("expired", "Temporary shed access"),
        ("live", "Current garden inventory"),
    ];
    let ids = (1..=fixtures.len())
        .map(|n| format!("01940000-0000-7000-8000-{n:012}"))
        .collect::<Vec<_>>();
    let mut seed = vec![
        header(),
        json!({"type":"entity","key":"host:orchard","curated":false,"created_at":stamp}),
        json!({"type":"entity","key":"host:greenhouse","curated":false,"created_at":stamp}),
        json!({"type":"entity","key":"host:weather-station","curated":false,"created_at":stamp}),
    ];
    for ((state, text), id) in fixtures.iter().zip(&ids) {
        let mut memory = json!({"type":"memory","id":id,"scope":"garden","text":text,
            "state":state,"created_at":stamp,"importance":0.625});
        if *state != "live" {
            memory["entities"] = json!(["host:orchard"]);
        }
        match *state {
            "forgotten" => {
                memory["forgotten_at"] = json!(stamp);
                memory["status_before_forget"] = json!("inactive");
                memory["version"] = json!(2);
            }
            "invalidated" => memory["invalidated_at"] = json!(stamp),
            "inactive" => memory["entities"] = json!(["host:greenhouse"]),
            "expired" => memory["expires_at"] = json!(stamp),
            _ => {}
        }
        seed.push(memory);
    }
    seed.extend([
        json!({"type":"version","id":ids[0],"version":1,"replaced_at":stamp,
            "snapshot":{"id":ids[0],"scope":"garden","kind":"note","summary":"First checklist",
            "text":"Original orchard checklist","source":"import","entities":["host:orchard"],
            "topics":[],"connections":[],"pinned":false,"importance":0.125,"metadata":{},
            "state":"live","version":1,"created_at":stamp,"updated_at":stamp,
            "usage":{"access_count":0,"use_count":0,"recall_count":0},"embedding":{"state":"disabled"}}}),
        json!({"type":"relation","from":{"memory":ids[0]},"to":{"entity":"host:orchard"},
            "relation":"related","created_at":stamp}),
        json!({"type":"relation","from":{"entity":"host:orchard"},"to":{"memory":ids[1]},
            "relation":"related","created_at":stamp}),
        json!({"type":"relation","from":{"memory":ids[0]},"to":{"entity":"host:weather-station"},
            "relation":"related","created_at":stamp}),
    ]);
    let seed = write_jsonl(&from, "garden-seed.jsonl", &seed);
    let text = fs::read_to_string(&seed)
        .unwrap()
        .replace("0.125", "1.25e-1");
    fs::write(&seed, text).unwrap();
    let result = from.ok(&["import", "--in", seed.to_str().unwrap()]);
    assert_eq!(result["imported"], 6, "{result}");
    assert!(from.stop().success());
    // Simulate records indexed before entity types were required. Keep the existing IDs and
    // relation rows so the backup must preserve the identity of the legacy endpoint too.
    let db = rusqlite::Connection::open(from.home.path().join("memi.db")).unwrap();
    let greenhouse = "Greenhouse annex".repeat(8);
    assert_eq!(greenhouse.len(), 128);
    db.execute_batch(&format!(
        "UPDATE entities SET type='',key='Orchard' WHERE type='host' AND key='orchard';
         UPDATE entities SET type='',key='{greenhouse}' WHERE type='host' AND key='greenhouse';
         UPDATE entities SET type='sensor' WHERE type='host' AND key='weather-station';
         UPDATE memories SET entities_json=replace(entities_json,'host:orchard','Orchard');
         UPDATE memories SET entities_json=replace(entities_json,'host:greenhouse','{greenhouse}');
         UPDATE memory_versions SET snapshot_json=replace(snapshot_json,'host:orchard','Orchard');",
    ))
    .unwrap();
    drop(db);
    let from = TestServer::start(from.home.clone(), &[], &[]);
    let selection = ["--scope", "garden", "--include-forgotten"];
    let backup = export_all(&from, &selection);
    for ((state, _), id) in fixtures.iter().zip(&ids) {
        assert!(
            backup
                .iter()
                .any(|r| r["type"] == "memory" && r["id"] == *id && r["state"] == *state)
        );
    }
    for key in [
        ":Orchard",
        &format!(":{greenhouse}"),
        "sensor:weather-station",
    ] {
        assert!(
            backup
                .iter()
                .any(|r| r["type"] == "entity" && r["key"] == key)
        );
    }
    assert!(
        backup
            .iter()
            .any(|r| r["type"] == "memory" && r["importance"] == 0.625)
    );
    assert!(
        backup
            .iter()
            .any(|r| r["type"] == "relation" && r["from"]["entity"] == ":Orchard")
    );
    assert!(
        backup
            .iter()
            .any(|r| r["type"] == "version" && r["snapshot"]["importance"] == 0.125)
    );

    let to = TestServer::new();
    let file = write_jsonl(&to, "garden-backup.jsonl", &backup);
    let result = to.ok(&["import", "--in", file.to_str().unwrap()]);
    assert_eq!(result["imported"], 6, "{result}");
    assert_eq!(result["historical"], 5, "{result}");
    assert_eq!(result["rejected"], json!([]));
    assert_eq!(backup[1..], export_all(&to, &selection)[1..]);
    let result = to.ok(&["import", "--in", file.to_str().unwrap()]);
    assert_eq!(result["skipped"], 6, "{result}");
    assert_eq!(result["historical"], 0, "{result}");
    let result = to.ok(&[
        "import",
        "--in",
        file.to_str().unwrap(),
        "--on-conflict",
        "replace",
    ]);
    // Identical owners with local history or relations are kept, not deleted and rebuilt.
    assert_eq!(result["replaced"], 4, "{result}");
    assert_eq!(result["skipped"], 2, "{result}");
    assert_eq!(result["historical"], 3, "{result}");
    assert_eq!(backup[1..], export_all(&to, &selection)[1..]);

    let invalid_relations = write_jsonl(
        &to,
        "invalid-relations.jsonl",
        &[
            header(),
            json!({"type":"relation","from":{"memory":ids[5]},"to":{"entity":":Orchard"},
                "relation":"related","created_at":stamp}),
            json!({"type":"relation","from":{"memory":ids[0]},"to":{"entity":":Orchard"},
                "relation":"related","scope":"other","created_at":stamp}),
        ],
    );
    let output = to.run(&["import", "--in", invalid_relations.to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(3));
    let rejected = value(&output)["rejected"].clone();
    assert_eq!(rejected[0]["rule"], "entity_untyped", "{rejected}");
    assert_eq!(rejected[1]["rule"], "scope_mismatch", "{rejected}");

    let malformed = write_jsonl(
        &to,
        "malformed-endpoint.jsonl",
        &[
            header(),
            json!({"type":"relation","from":{"memory":ids[0]},"to":{"entity":"bad type:orchard"},
                "relation":"related","created_at":stamp}),
        ],
    );
    fault(
        &to.run(&["import", "--in", malformed.to_str().unwrap()]),
        1,
        "invalid_argument",
    );

    for (index, state) in [(0, "inactive"), (2, "live")] {
        let restore = |server: &TestServer| {
            let mut result = server.ok(&["maintenance", "restore", &ids[index]]);
            assert_eq!(result["memories"][0]["state"], state);
            result["memories"][0]
                .as_object_mut()
                .unwrap()
                .remove("updated_at");
            result
        };
        assert_eq!(restore(&from), restore(&to));
    }
    let restore_superseded = |server: &TestServer| {
        fault(
            &server.run(&["maintenance", "restore", &ids[1]]),
            3,
            "invalid_state",
        )
    };
    assert_eq!(restore_superseded(&from), restore_superseded(&to));

    let restricted = TestServer::start(TestHome::new(), &["--allow-scope", "other"], &[]);
    let memory = backup
        .iter()
        .find(|r| r["id"] == ids[0] && r["type"] == "memory")
        .unwrap();
    let file = write_jsonl(
        &restricted,
        "out-of-scope.jsonl",
        &[header(), memory.clone()],
    );
    fault(
        &restricted.run(&["import", "--in", file.to_str().unwrap()]),
        3,
        "permission_denied",
    );
    assert_eq!(restricted.ok(&["stats"])["total"], 0);
}

#[test]
fn older_export_format_is_refused() {
    let server = TestServer::new();
    let a = "01940000-0000-7000-8000-000000000001";
    let b = "01940000-0000-7000-8000-000000000002";
    let file = write_jsonl(
        &server,
        "old.jsonl",
        &[
            json!({"type":"header","format":"memi-export","version":1,"schema":1,"exported_at":"2025-01-01T00:00:00Z"}),
            json!({"type":"memory","id":a,"scope":"notes","text":"old memory","created_at":"2025-01-01T00:00:00Z"}),
            json!({"type":"memory","id":b,"scope":"notes","text":"other memory","created_at":"2025-01-01T00:00:00Z"}),
            json!({"type":"link","from":a,"to":b,"relation":"related","created_at":"2025-01-01T00:00:00Z"}),
        ],
    );
    let output = server.run(&["import", "--in", file.to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let error = value(&output);
    assert_eq!(error["error"]["code"], "invalid_argument", "{error}");
    assert!(
        error["error"]["message"]
            .as_str()
            .unwrap()
            .contains("version 1"),
        "{error}"
    );
    assert_eq!(server.ok(&["stats"])["total"], 0);
}

#[test]
fn violating_records_are_refused() {
    let server = TestServer::new();
    let bad = "01940000-0000-7000-8000-000000000001";
    let good = "01940000-0000-7000-8000-000000000002";
    let file = write_jsonl(
        &server,
        "violating.jsonl",
        &[
            header(),
            json!({"type":"memory","id":bad,"scope":"notes","text":"untyped entity","entities":["Node1"],"created_at":"2026-01-01T00:00:00Z"}),
            json!({"type":"version","id":bad,"version":1,"replaced_at":"2026-01-01T00:00:00Z",
                "snapshot":{"id":bad,"scope":"notes","kind":"note","summary":"s","text":"older","source":"import",
                "entities":["Node1"],"topics":[],"connections":[],"pinned":false,"importance":0.5,"metadata":{},
                "state":"superseded","version":1,"created_at":"2026-01-01T00:00:00Z","updated_at":"2026-01-01T00:00:00Z",
                "usage":{"access_count":0,"use_count":0,"recall_count":0},"embedding":{"state":"disabled"}}}),
            json!({"type":"memory","id":good,"scope":"notes","text":"valid memory","entities":["host:node1"],"created_at":"2026-01-01T00:00:00Z"}),
            json!({"type":"relation","from":{"memory":bad},"to":{"memory":good},"relation":"related","created_at":"2026-01-01T00:00:00Z"}),
        ],
    );
    let output = server.run(&["import", "--in", file.to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(3), "{output:?}");
    let result = value(&output);
    assert_eq!(result["ok"], false);
    assert_eq!(result["imported"], 1, "{result}");
    let rejected = result["rejected"].as_array().unwrap();
    assert_eq!(rejected.len(), 2, "{result}");
    assert_eq!(rejected[0]["record"], "memory");
    assert_eq!(rejected[0]["id"], bad);
    assert_eq!(rejected[0]["rule"], "entity_untyped");
    assert_eq!(rejected[0]["value"], "Node1");
    assert_eq!(rejected[1]["record"], "relation");
    assert_eq!(rejected[1]["rule"], "end_rejected");
    assert_eq!(rejected[1]["value"], bad);
    assert_eq!(
        server.ok(&["get", good])["memories"][0]["text"],
        "valid memory"
    );
    assert_eq!(server.ok(&["stats"])["total"], 1);
    // A refused record can be fixed in the file and imported again (design D8).
    let text = fs::read_to_string(&file)
        .unwrap()
        .replace("\"Node1\"", "\"host:node1\"");
    fs::write(&file, text).unwrap();
    let again = server.ok(&["import", "--in", file.to_str().unwrap()]);
    assert_eq!(again["imported"], 1, "{again}");
    assert_eq!(again["rejected"], json!([]));
    let got = &server.ok(&["get", bad])["memories"][0];
    assert_eq!(got["links"]["outgoing"][0]["to"], good, "{got}");
}

#[test]
fn reserved_relations_are_refused_on_import() {
    let server = TestServer::new();
    let a = "01940000-0000-7000-8000-000000000001";
    let b = "01940000-0000-7000-8000-000000000002";
    let mut records = vec![header()];
    for name in ["supersedes", "derived_from", "mentions", "near_duplicate"] {
        records.push(
            json!({"type":"package","version":1,"definition":{"name":format!("v_{name}"),
            "description":"Defines a reserved name","relations":[{"name":name,"from":["memory"],
            "to":["memory"],"description":"reserved"}]}}),
        );
    }
    records.push(json!({"type":"memory","id":a,"scope":"notes","text":"first","created_at":"2026-01-01T00:00:00Z"}));
    records.push(json!({"type":"memory","id":b,"scope":"notes","text":"second","created_at":"2026-01-01T00:00:00Z"}));
    for name in ["mentions", "near_duplicate", "supersedes", "derived_from"] {
        records.push(json!({"type":"relation","from":{"memory":b},"to":{"memory":a},"relation":name,"created_at":"2026-01-01T00:00:00Z"}));
    }
    let file = write_jsonl(&server, "reserved.jsonl", &records);
    let output = server.run(&["import", "--in", file.to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(3), "{output:?}");
    let result = value(&output);
    let rejected = result["rejected"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            (
                r["record"].as_str().unwrap(),
                r["rule"].as_str().unwrap(),
                r["value"].as_str().unwrap(),
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        rejected,
        [
            ("package", "relation_reserved", "supersedes"),
            ("package", "relation_reserved", "derived_from"),
            ("package", "relation_reserved", "mentions"),
            ("package", "relation_reserved", "near_duplicate"),
            ("relation", "relation_reserved", "mentions"),
            ("relation", "relation_reserved", "near_duplicate"),
        ],
        "{result}"
    );
    assert_eq!(
        server.ok(&["catalog"])["packages"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    // memi's own `supersedes` and `derived_from` records are imported.
    let outgoing = server.ok(&["get", b])["memories"][0]["links"]["outgoing"].clone();
    let mut names = outgoing
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l["relation"].as_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    names.sort();
    assert_eq!(names, ["derived_from", "supersedes"]);
}

#[test]
fn stores_round_trip_with_vocabularies_entities_and_relations() {
    let from = TestServer::new();
    let id = software_store(&from);
    from.ok(&[
        "entity",
        "add",
        "pr:webapp#1286",
        "--description",
        "Release PR",
    ]);
    let event = from.ok(&[
        "write",
        "--scope",
        "project:a",
        "--kind",
        "event",
        "Reviewed the checklist",
    ]);
    let event = event["memory"]["id"].as_str().unwrap().to_owned();
    for args in [
        vec![
            SESSION,
            "pr:webapp#1286",
            "--relation",
            "worked_on",
            "--role",
            "worker",
            "--since",
            "2026-12-01",
            "--until",
            "2026-12-03",
            "--scope",
            "project:a",
            "--evidence",
            &event,
        ],
        vec![
            SESSION,
            &event,
            "--relation",
            "worked_on",
            "--role",
            "reviewer",
        ],
        vec![&id, &event, "--relation", "related"],
    ] {
        let mut all = vec!["link", "add"];
        all.extend(args);
        from.ok(&all);
    }
    let newer = from.ok(&[
        "write",
        "--supersede",
        &id,
        "The first node runs every build",
    ]);
    let newer = newer["memory"]["id"].as_str().unwrap().to_owned();
    let insight = from.ok(&[
        "maintenance",
        "consolidate",
        "--summary",
        "summary",
        "--insight",
        "Builds run on the first node",
        "--source",
        &newer,
        "--source",
        &event,
        "--scope",
        "project:a",
    ]);
    let insight = insight["memory"]["id"].as_str().unwrap().to_owned();
    let to = TestServer::new();
    let records = export_all(&from, &["--include-forgotten"]);
    let file = write_jsonl(&to, "store.jsonl", &records);
    let result = to.ok(&["import", "--in", file.to_str().unwrap()]);
    assert_eq!(result["rejected"], json!([]), "{result}");
    assert_eq!(result["packages_differ"], json!([]));
    let reads: Vec<Vec<&str>> = vec![
        vec!["get", &id, &newer, &event, &insight],
        vec!["graph", &id, "--depth", "2"],
        vec!["graph", SESSION, "--depth", "2"],
        vec!["graph", "host:node1"],
        vec!["catalog", "--scope", "project:a"],
        vec!["catalog", "--package", "software"],
        vec!["catalog"],
        vec!["entity", "show", "host:node1"],
        vec!["entity", "list"],
    ];
    for read in reads {
        let mut a = from.ok(&read);
        let mut b = to.ok(&read);
        // Usage counters are bumped by the reads themselves.
        for memory in a["memories"]
            .as_array_mut()
            .into_iter()
            .chain(b["memories"].as_array_mut())
            .flatten()
        {
            memory.as_object_mut().unwrap().remove("usage");
        }
        assert_eq!(a, b, "{read:?}");
    }
    let again = export_all(&to, &["--include-forgotten"]);
    let strip = |records: &[Value]| {
        records[1..]
            .iter()
            .map(|r| {
                let mut r = r.clone();
                if let Some(object) = r.as_object_mut() {
                    object.remove("usage");
                }
                r
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(strip(&records), strip(&again));
}

/// Review of V4: entity records keep their IDs across batches, and after the last batch no
/// uncurated entity is left that nothing references (design D13), such as the entities of a
/// refused memory or of entity records whose memories never came.
#[test]
fn import_leaves_no_unreferenced_entities() {
    let mut server = TestServer::new();
    let kept = "01940000-0000-7000-8000-0000000000e1";
    let refused = "01940000-0000-7000-8000-0000000000e2";
    let mut records = vec![
        header(),
        json!({"type":"entity","id":kept,"key":"host:node2","curated":false,"aliases":[]}),
        json!({"type":"entity","id":refused,"key":"host:node3","curated":false,"aliases":[]}),
    ];
    // Push the memories into a second batch of 1000 records.
    for i in 0..1000 {
        records.push(json!({"type":"entity","key":format!("project:filler{i}"),"curated":false}));
    }
    records.push(
        json!({"type":"memory","id":"01940000-0000-7000-8000-000000000001","scope":"notes",
        "text":"kept","entities":["host:node2"],"created_at":"2026-01-01T00:00:00Z"}),
    );
    records.push(
        json!({"type":"memory","id":"01940000-0000-7000-8000-000000000002","scope":"notes",
        "text":"refused","entities":["host:node3","Node1"],"created_at":"2026-01-01T00:00:00Z"}),
    );
    let file = write_jsonl(&server, "orphans.jsonl", &records);
    let output = server.run(&["import", "--in", file.to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(3), "{output:?}");
    let result = value(&output);
    assert_eq!(result["imported"], 1, "{result}");
    assert_eq!(result["rejected"][0]["rule"], "entity_untyped", "{result}");
    let shown = server.ok(&["entity", "show", "host:node2"]);
    assert_eq!(shown["id"], kept, "{shown}");
    assert!(server.stop().success());
    let conn = rusqlite::Connection::open_with_flags(
        server.home.path().join("memi.db"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    let keys = conn
        .prepare("SELECT type||':'||key FROM entities ORDER BY 1")
        .unwrap()
        .query_map([], |r| r.get::<_, String>(0))
        .unwrap()
        .collect::<rusqlite::Result<Vec<_>>>()
        .unwrap();
    assert_eq!(keys, ["host:node2"]);
}

/// Review of V4: a restricted session gets `permission_denied` for curated entity and binding
/// records whether or not an equal one exists out of its sight (design D15), and cannot curate
/// an entity through aliases on a record marked uncurated.
#[test]
fn restricted_import_discloses_nothing_hidden() {
    let home = TestHome::new();
    support::server::ok(&home.run(&["server", "start"]));
    support::server::ok(&home.run(&["package", "apply", "--in", SOFTWARE]));
    support::server::ok(&home.run(&["package", "bind", "software", "secret:*"]));
    support::server::ok(&home.run(&[
        "write",
        "--scope",
        "secret:x",
        "--entity",
        "host:hidden",
        "A hidden host",
    ]));
    support::server::ok(&home.run(&["server", "stop"]));
    let server = TestServer::start(home, &["--allow-scope", "work:*"], &[]);
    let file = write_jsonl(
        &server,
        "restricted.jsonl",
        &[
            header(),
            json!({"type":"binding","package":"software","pattern":"secret:*"}),
            json!({"type":"binding","package":"software","pattern":"other:*"}),
            json!({"type":"entity","key":"host:hidden","curated":true}),
            json!({"type":"entity","key":"host:absent","curated":true}),
            json!({"type":"entity","key":"host:sneaky","curated":false,"aliases":["host:s"]}),
        ],
    );
    let output = server.run(&["import", "--in", file.to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(3), "{output:?}");
    let result = value(&output);
    let rules = result["rejected"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| (r["record"].as_str().unwrap(), r["rule"].as_str().unwrap()))
        .collect::<Vec<_>>();
    assert_eq!(
        rules,
        [
            ("binding", "permission_denied"),
            ("binding", "permission_denied"),
            ("entity", "permission_denied"),
            ("entity", "permission_denied"),
            ("entity", "permission_denied"),
        ],
        "{result}"
    );
}

// ─── Typed records in export and import (change add-knowledge-packages) ───────

fn inventory_package(server: &TestServer) {
    let file = server.home.path().join("inventory.json");
    fs::write(
        &file,
        json!({"name":"inventory","description":"Assets","types":{
            "asset":{"description":"One asset per tag","kind":"fact","behavior":"current",
                "identity":["tag"],"fields":{"tag":{"type":"string","required":true},
                "note":{"type":"string"},"owner":{"type":"entity","accepts":["person"]},
                "due":{"type":"date"}}},
            "task":{"description":"A task","kind":"fact","behavior":"record",
                "fields":{"owner":{"type":"entity","accepts":["person"]},"due":{"type":"date"}}}}})
        .to_string(),
    )
    .unwrap();
    server.ok(&["package", "apply", "--in", file.to_str().unwrap()]);
    server.ok(&["package", "bind", "inventory", "*"]);
}

fn typed(server: &TestServer, ty: &str, fields: Value, extra: &[&str]) -> Value {
    let mut args = vec!["write", "--scope", "inv", "--type", ty, "--fields"];
    let fields = fields.to_string();
    args.push(&fields);
    args.extend_from_slice(extra);
    server.ok(&args)
}

#[test]
fn typed_records_round_trip_through_export_and_import() {
    let from = TestServer::new();
    inventory_package(&from);
    let asset = typed(
        &from,
        "asset",
        json!({"tag":"a1","owner":"person:alex","note":"first"}),
        &["Rack unit"],
    );
    let asset_id = asset["memory"]["id"].as_str().unwrap().to_owned();
    from.ok(&[
        "write",
        "--id",
        &asset_id,
        "--fields",
        r#"{"note":"second"}"#,
        "--expected-version",
        "1",
    ]);
    let task = typed(
        &from,
        "task",
        json!({"owner":"person:alex","due":"2027-02-31"}),
        &["Pay the invoice", "--evidence", &asset_id],
    );
    let task_id = task["memory"]["id"].as_str().unwrap().to_owned();
    assert_eq!(task["memory"]["validation"]["status"], "incomplete");
    let to = TestServer::new();
    let records = export_all(&from, &[]);
    let memory = records
        .iter()
        .find(|r| r["id"] == asset_id.as_str())
        .unwrap();
    assert_eq!(memory["type"], "memory");
    assert_eq!(memory["memory_type"], "asset");
    assert_eq!(memory["fields"]["tag"], "a1");
    assert!(memory["rendered_text"].is_string());
    assert_eq!(memory["definition_revision"], 1);
    assert!(memory["explicit_entities"].is_array());
    let file = write_jsonl(&to, "typed.jsonl", &records);
    let result = to.ok(&["import", "--in", file.to_str().unwrap()]);
    assert_eq!(result["rejected"], json!([]), "{result}");
    let again = export_all(&to, &[]);
    assert_eq!(records[1..], again[1..]);
    // Fields, issues and the rejected input survive; the key is enforced again.
    let imported = &to.ok(&["get", &task_id])["memories"][0];
    assert_eq!(imported["validation"]["status"], "incomplete");
    assert_eq!(
        imported["validation"]["issues"][0]["rejected"],
        "2027-02-31"
    );
    assert_eq!(imported["entities"], json!(["person:alex"]));
    let error = support::server::fault(
        &to.run(&[
            "write",
            "--scope",
            "inv",
            "--type",
            "asset",
            "--fields",
            r#"{"tag":"a1"}"#,
        ]),
        3,
        "conflict",
    );
    assert_eq!(error["details"]["id"], asset_id.as_str(), "{error}");
    // Typed records edit normally and keep their history.
    let patched = to.ok(&[
        "write",
        "--id",
        &asset_id,
        "--fields",
        r#"{"note":"third"}"#,
        "--expected-version",
        "2",
    ]);
    assert_eq!(patched["memory"]["version"], 3);
    assert_eq!(
        to.ok(&["history", &asset_id])["versions"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn historical_backup_preserves_restore_identity_conflicts() {
    let from = TestServer::new();
    inventory_package(&from);
    let retired = typed(
        &from,
        "asset",
        json!({"tag":"shelf-3","note":"old unit"}),
        &[],
    );
    let retired = retired["memory"]["id"].as_str().unwrap();
    from.ok(&["maintenance", "invalidate", retired]);
    let owner = typed(
        &from,
        "asset",
        json!({"tag":"shelf-3","note":"new unit"}),
        &[],
    );
    let owner = owner["memory"]["id"].as_str().unwrap();

    let to = TestServer::new();
    let file = write_jsonl(&to, "inventory-backup.jsonl", &export_all(&from, &[]));
    let result = to.ok(&["import", "--in", file.to_str().unwrap()]);
    assert_eq!(result["historical"], 1, "{result}");
    let restore = |server: &TestServer| {
        fault(
            &server.run(&["maintenance", "restore", retired]),
            3,
            "conflict",
        )
    };
    let expected = restore(&from);
    assert_eq!(expected["details"]["id"], owner);
    assert_eq!(expected, restore(&to));
}

#[test]
fn restore_does_not_reassign_an_identity() {
    let from = TestServer::new();
    inventory_package(&from);
    let imported = typed(&from, "asset", json!({"tag":"a1","note":"theirs"}), &[]);
    let theirs = imported["memory"]["id"].as_str().unwrap().to_owned();
    let to = TestServer::new();
    inventory_package(&to);
    let owner = typed(&to, "asset", json!({"tag":"a1","note":"ours"}), &[]);
    let owner = owner["memory"]["id"].as_str().unwrap().to_owned();
    let file = write_jsonl(&to, "theirs.jsonl", &export_all(&from, &[]));
    for policy in ["skip", "replace"] {
        let result = support::server::value(&to.run(&[
            "import",
            "--in",
            file.to_str().unwrap(),
            "--on-conflict",
            policy,
        ]));
        assert_eq!(result["imported"], 0, "{result}");
        assert_eq!(result["rejected"][0]["rule"], "conflict", "{result}");
        assert_eq!(result["rejected"][0]["value"], owner.as_str(), "{result}");
    }
    assert!(
        to.run(&["get", &theirs]).status.code() != Some(0),
        "the refused record must not exist"
    );
    let kept = &to.ok(&["get", &owner])["memories"][0];
    assert_eq!(kept["fields"]["note"], "ours");
    assert_eq!(kept["version"], 1);
    // The same ID may replace itself: its own key is not a competing owner.
    let own = export_all(&to, &[]);
    let file = write_jsonl(&to, "own.jsonl", &own);
    let result = to.ok(&[
        "import",
        "--in",
        file.to_str().unwrap(),
        "--on-conflict",
        "replace",
    ]);
    assert_eq!(result["rejected"], json!([]), "{result}");
}

#[cfg(feature = "test-hooks")]
#[test]
fn full_merge_uses_destination_retention_and_starts_a_new_wait() {
    let rule = |server: &TestServer, expire: &str, forget: &str| {
        let file = server.home.path().join("retention.toml");
        fs::write(&file, format!("name = 'samples'\ndescription = 'Synthetic'\n[types.sample_note]\nkind = 'note'\ndescription = 'Sample'\nbehavior = 'record'\n[types.sample_note.expire]\nafter = '{expire}'\n[types.sample_note.forget]\nafter = '{forget}'\n")).unwrap();
        server.ok(&["package", "apply", "--in", file.to_str().unwrap()]);
        server.ok(&["package", "bind", "samples", "*"]);
    };
    let from = TestServer::start(
        TestHome::new(),
        &[],
        &[("MEMI_TEST_NOW", "2026-05-01T00:00:00Z")],
    );
    rule(&from, "90d", "7d");
    let written = from.ok(&["write", "--type", "sample_note", "Synthetic note"]);
    let id = written["memory"]["id"].as_str().unwrap();
    let manual = from.ok(&[
        "write",
        "--type",
        "sample_note",
        "--expires-at",
        "none",
        "Manual choice",
    ]);
    let manual_id = manual["memory"]["id"].as_str().unwrap();
    let original = export_all(&from, &[]);

    let home = TestHome::new();
    let start = |now| TestServer::start(home.clone(), &[], &[("MEMI_TEST_NOW", now)]);
    let mut to = start("2026-06-04T00:00:00Z");
    rule(&to, "1d", "7d");
    let local = to.ok(&[
        "write",
        "--type",
        "sample_note",
        "Unrelated destination note",
    ]);
    let local_id = local["memory"]["id"].as_str().unwrap();
    let history = || to.ok(&["history", local_id]);
    let before = history();
    let file = write_jsonl(&to, "full-retention.jsonl", &original);
    let result = to.ok(&[
        "import",
        "--in",
        file.to_str().unwrap(),
        "--on-conflict",
        "replace",
    ]);
    assert_eq!(result["packages_differ"], json!(["samples"]));
    let record = |id| to.ok(&["--no-touch", "get", id])["memories"][0].clone();
    let imported = record(id);
    assert_eq!(imported["state"], "expired");
    assert_eq!(imported["expires_at_source"], "type");
    assert_eq!(imported["expires_at"], "2026-05-02T00:00:00.000000Z");
    assert_eq!(imported["updated_at"], written["memory"]["updated_at"]);
    assert_eq!(imported["forget_wait"], "delay");
    assert_eq!(record(manual_id)["expires_at_source"], "manual");
    assert!(record(manual_id)["expires_at"].is_null());
    assert_eq!(
        record(local_id)["expires_at"],
        local["memory"]["expires_at"]
    );
    assert_eq!(history(), before);
    assert!(to.stop().success());
    let mut still_waiting = start("2026-06-10T23:59:59Z");
    assert_eq!(
        still_waiting.ok(&["get", id])["memories"][0]["forget_wait"],
        "delay"
    );
    for mode in ["skip", "replace"] {
        still_waiting.ok(&[
            "import",
            "--in",
            file.to_str().unwrap(),
            "--on-conflict",
            mode,
        ]);
        assert_eq!(
            still_waiting.ok(&["get", id])["memories"][0]["forget_wait"],
            "delay"
        );
    }
    let destination_snapshot = export_all(&still_waiting, &[]);
    let copy_home = TestHome::new();
    let copy_at = |now| TestServer::start(copy_home.clone(), &[], &[("MEMI_TEST_NOW", now)]);
    let mut copy = copy_at("2026-06-10T23:59:59Z");
    let backup = write_jsonl(&copy, "destination.jsonl", &destination_snapshot);
    copy.ok(&["import", "--in", backup.to_str().unwrap()]);
    assert_eq!(copy.ok(&["get", id])["memories"][0]["forget_wait"], "delay");
    assert!(copy.stop().success());
    assert!(still_waiting.stop().success());
    let due = start("2026-06-11T00:00:00Z");
    let copy_due = copy_at("2026-06-11T00:00:00Z");
    for server in [&due, &copy_due] {
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        loop {
            let got = server.ok(&["get", "--include-forgotten", id]);
            if got["memories"][0]["forgotten_by"] == "type" {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "cleanup did not run: {got}"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    assert_eq!(due.ok(&["get", manual_id])["memories"][0]["state"], "live");
    assert_eq!(
        due.ok(&["get", local_id])["memories"][0]["state"],
        "expired"
    );
}

#[test]
fn a_synced_document_remains_authoritative_for_typed_writes() {
    let server = TestServer::new();
    inventory_package(&server);
    let root = docs(&server);
    write(&root, "inventory.md", "Desk has 64 GB");
    sync(&server, &[]);
    let id = listed(&server)[0]["id"].as_str().unwrap().to_owned();
    let error = support::server::fault(
        &server.run(&[
            "write",
            "--id",
            &id,
            "--type",
            "task",
            "--fields",
            r#"{"due":"2027-01-01"}"#,
        ]),
        3,
        "managed_by_source",
    );
    assert_eq!(error["details"]["key"], "agentdocs:workspace:inventory");
    assert_eq!(listed(&server)[0]["type"], Value::Null);
    // An independent assertion citing the original is allowed.
    let citing = server.ok(&[
        "write",
        "--scope",
        "myapp",
        "--type",
        "task",
        "--fields",
        r#"{"due":"2027-01-01"}"#,
        "--evidence",
        &id,
        "Follow up",
    ]);
    assert_eq!(citing["memory"]["type"], "task");
}

#[test]
fn a_saved_view_exported_by_0_3_0_still_runs() {
    // Exported by the 0.3.0 binary built from b82b7d7, not synthesized by this test.
    let export = include_str!("fixtures/saved-view-0.3.0.jsonl");
    let server = TestServer::new();
    let file = server.home.path().join("release.jsonl");
    std::fs::write(&file, export).unwrap();
    let imported = server.ok(&["import", "--in", file.to_str().unwrap()]);
    assert_eq!(imported["rejected"], json!([]), "{imported}");
    let result = server.ok(&["query", "--scope", "legacy", "--view", "local.compat"]);
    assert_eq!(result["view"], json!({"name":"local.compat","version":1}));
    assert_eq!(
        result["items"][0]["summary"],
        "Historical saved view marker"
    );
    let original = export
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .find(|record| record["type"] == "saved_view")
        .unwrap();
    assert!(export_all(&server, &["--scope", "legacy"]).contains(&original));
}

#[test]
fn saved_views_round_trip_with_their_scope() {
    let to = TestServer::new();
    let view = json!({"type":"saved_view","scope":"inv","name":"open","definition":{"description":"Open items","query":{"state":"live"}},
        "revision":2,"created_at":"2026-01-01T00:00:00Z","updated_at":"2026-01-02T00:00:00Z"});
    let file = write_jsonl(&to, "views.jsonl", &[header(), view.clone()]);
    let result = to.ok(&["import", "--in", file.to_str().unwrap()]);
    assert_eq!(result["rejected"], json!([]), "{result}");
    let records = export_all(&to, &["--scope", "inv"]);
    assert_eq!(
        records.iter().filter(|r| **r == view).count(),
        1,
        "{records:?}"
    );
    // A different existing scope sees none of it.
    to.ok(&["write", "unrelated fixture", "--scope", "elsewhere"]);
    let other = export_all(&to, &["--scope", "elsewhere"]);
    assert!(!other.iter().any(|r| r["type"] == "saved_view"));
    // A saved view that is not a view definition, or has a bad short name, is rejected.
    for (name, definition) in [
        ("odd", json!({"filter":"x"})),
        ("Bad Name", json!({"description":"d","query":{}})),
        ("local.open", json!({"description":"d","query":{}})),
    ] {
        let mut bad = view.clone();
        bad["name"] = name.into();
        bad["definition"] = definition;
        let file = write_jsonl(&to, "bad.jsonl", &[header(), bad]);
        let error = fault(
            &to.run(&["import", "--in", file.to_str().unwrap()]),
            1,
            "invalid_argument",
        );
        assert_eq!(error["recovery"]["committed"], 0, "{name}: {error}");
    }
}

#[test]
fn typed_import_checks_entity_fields_and_explicit_mentions() {
    let from = TestServer::new();
    inventory_package(&from);
    let asset = typed(
        &from,
        "asset",
        json!({"tag":"a1","owner":"person:alex"}),
        &["Rack unit", "--entity", "person:sam"],
    );
    let id = asset["memory"]["id"].as_str().unwrap().to_owned();
    let records = export_all(&from, &[]);
    let edited = |change: &dyn Fn(&mut Value)| {
        records
            .iter()
            .map(|r| {
                let mut r = r.clone();
                if r["type"] == "memory" && r["id"] == id.as_str() {
                    change(&mut r);
                }
                r
            })
            .collect::<Vec<_>>()
    };
    // An entity field must name an entity of an accepted type, as on a write.
    let to = TestServer::new();
    inventory_package(&to);
    let file = write_jsonl(
        &to,
        "owner.jsonl",
        &edited(&|r| r["fields"]["owner"] = json!("project:alex")),
    );
    let result = support::server::value(&to.run(&["import", "--in", file.to_str().unwrap()]));
    assert_eq!(result["rejected"][0]["rule"], "field_invalid", "{result}");
    assert_eq!(result["rejected"][0]["value"], "owner", "{result}");
    assert!(to.run(&["get", &id]).status.code() != Some(0));
    // Explicit mentions follow the entity rules of the scope.
    let file = write_jsonl(
        &to,
        "explicit.jsonl",
        &edited(&|r| r["explicit_entities"] = json!(["nosuchtype:x"])),
    );
    let result = support::server::value(&to.run(&["import", "--in", file.to_str().unwrap()]));
    assert_eq!(result["rejected"][0]["value"], "nosuchtype:x", "{result}");
    assert!(to.run(&["get", &id]).status.code() != Some(0));
    // The stored mentions are the explicit ones followed by the field mentions.
    let file = write_jsonl(&to, "ok.jsonl", &records);
    let result = to.ok(&["import", "--in", file.to_str().unwrap()]);
    assert_eq!(result["rejected"], json!([]), "{result}");
    let imported = &to.ok(&["get", &id])["memories"][0];
    assert_eq!(imported["entities"], json!(["person:sam", "person:alex"]));
}

#[test]
fn programmable_definitions_round_trip_in_schema_four() {
    if !cfg!(feature = "lua") {
        return;
    }
    let home = TestHome::new();
    let config = home.path().join("config.toml");
    fs::write(&config, "[lua]\nenabled = true\n").unwrap();
    let mut from = TestServer::start(home, &[], &[]);
    from.ok(&["write", "--scope", "work", "Seed"]);
    let file = from.home.path().join("definition.json");
    let view =
        "return {type='view',name='read',description='Read',run=function() return false end}";
    let operation = "return {type='operation',name='write',description='Write',run=function() return memi.write({text='only when invoked'}) end}";
    let package_operation = "return {type='operation',name='write',description='Write',run=function() memi.write({text='only when package invoked'}); return 42 end}";
    let read = from.home.path().join("read.lua");
    let write = from.home.path().join("write.lua");
    fs::write(&read, view).unwrap();
    fs::write(&write, package_operation).unwrap();
    fs::write(
        &file,
        json!({"name":"programs", "description":"Programs", "lua_files":["read.lua","write.lua"]})
            .to_string(),
    )
    .unwrap();
    from.ok(&["package", "apply", "--in", file.to_str().unwrap()]);
    from.ok(&["package", "bind", "programs", "work"]);
    for (path, source) in [(&read, view), (&write, operation)] {
        fs::write(path, source).unwrap();
        let add = ["saved", "add", path.to_str().unwrap(), "--scope", "work"];
        from.ok(&add);
        fs::write(path, format!("-- New version\n{source}")).unwrap();
        assert_eq!(
            from.ok(&[add.as_slice(), &["--expected-version", "1"]].concat())["version"],
            2
        );
    }
    for path in [file, read, write] {
        fs::remove_file(path).unwrap();
    }
    let original = export_all(&from, &[]);
    // In the feature matrix, reopen this same database with the non-Lua build.
    if cfg!(feature = "lua")
        && let Some(binary) = std::env::var_os("MEMI_TEST_LUA_DISABLED_BIN")
    {
        assert!(from.stop().success());
        fs::write(&config, "[lua]\nenabled = false\n").unwrap();
        let disabled = TestServer::start(from.home.clone().with_binary(binary.into()), &[], &[]);
        let detail = disabled.ok(&["catalog", "--scope", "work", "--operation", "local.write"]);
        assert_eq!(detail["operations"][0]["available"], false);
        assert_eq!(&export_all(&disabled, &[])[1..], &original[1..]);
        from = disabled;
    }
    let records = export_all(&from, &[]);
    assert_eq!(records[0]["version"], 4);
    assert_eq!(records[0]["schema"], 4);
    let scope_records = export_all(&from, &["--scope", "work"]);
    let exported = from.home.path().join("scoped.jsonl");
    from.ok(&[
        "export",
        "--scope",
        "work",
        "--out",
        exported.to_str().unwrap(),
    ]);
    let file_records = lines(&fs::read_to_string(exported).unwrap());
    assert_eq!(&file_records[1..], &scope_records[1..]);
    let home = TestHome::new();
    let mut disabled = TestServer::start(home.clone(), &[], &[]);
    let file = write_jsonl(&disabled, "programs.jsonl", &records);
    disabled.ok(&["import", "--in", file.to_str().unwrap()]);
    assert_eq!(&export_all(&disabled, &[])[1..], &records[1..]);
    let shown = disabled.run(&["saved", "show", "programs.write", "--scope", "work"]);
    assert!(shown.status.success(), "{shown:?}");
    assert_eq!(shown.stdout, package_operation.as_bytes());
    assert!(disabled.stop().success());
    fs::write(home.path().join("config.toml"), "[lua]\nenabled = true\n").unwrap();
    let to = TestServer::start(home, &[], &[]);
    let query = || {
        to.ok(&["query", "--scope", "work"])["items"]
            .as_array()
            .unwrap()
            .clone()
    };
    assert_eq!(query().len(), 1);
    let invoke = |name| to.run(&["write", "--scope", "work", "--operation", name]);
    if cfg!(feature = "lua") {
        for name in ["local.read", "programs.read"] {
            let result = to.ok(&["query", "--scope", "work", "--view", name]);
            assert_eq!(result["value"], false);
        }
        let local = support::server::ok(&invoke("local.write"));
        assert_eq!(local["committed"], true);
        assert_eq!(local["version"], 2);
        assert_eq!(local["value"]["memory"]["text"], "only when invoked");
        let package = support::server::ok(&invoke("programs.write"));
        assert_eq!(package["committed"], true);
        assert_eq!(package["version"], 1);
        assert_eq!(package["value"], 42);
        let items = query();
        assert!(items.iter().any(|item| item["text"] == "only when invoked"));
        assert!(
            items
                .iter()
                .any(|item| item["text"] == "only when package invoked")
        );
    } else {
        let response = support::server::value(&invoke("local.write"));
        assert_eq!(response["error"]["code"], "lua_unavailable", "{response}");
        assert_eq!(query().len(), 1);
    }
}

#[test]
fn a_local_view_travels_with_its_scope() {
    let from = TestServer::new();
    from.ok(&[
        "write",
        "--scope",
        "work",
        "--kind",
        "fact",
        "Call Sam about the audit",
    ]);
    let definition = from.home.path().join("view.json");
    fs::write(
        &definition,
        json!({"name":"follow-up","description":"Facts","query":{"kind":"fact"}}).to_string(),
    )
    .unwrap();
    from.ok(&[
        "saved",
        "add",
        definition.to_str().unwrap(),
        "--scope",
        "work",
    ]);
    let records = export_all(&from, &[]);
    let exported = records.iter().find(|r| r["type"] == "saved_view").unwrap();
    // The export keeps the short name next to the owning scope.
    assert_eq!(
        (exported["scope"].as_str(), exported["name"].as_str()),
        (Some("work"), Some("follow-up"))
    );
    let to = TestServer::new();
    let file = write_jsonl(&to, "all.jsonl", &records);
    to.ok(&["import", "--in", file.to_str().unwrap()]);
    let ran = to.ok(&["query", "--scope", "work", "--view", "local.follow-up"]);
    assert_eq!(ran["view"]["name"], "local.follow-up");
    assert_eq!(ran["view"]["version"], 1);
    assert_eq!(ran["items"].as_array().unwrap().len(), 1);
    // Removing it with the current revision succeeds once; the view is then gone.
    to.ok(&[
        "saved",
        "remove",
        "--scope",
        "work",
        "local.follow-up",
        "--expected-version",
        "1",
    ]);
    fault(
        &to.run(&[
            "saved",
            "remove",
            "--scope",
            "work",
            "local.follow-up",
            "--expected-version",
            "1",
        ]),
        3,
        "not_found",
    );
}
