#![cfg(feature = "test-hooks")]

mod support;

use std::{collections::BTreeSet, fs, io::Write as _, path::Path, process::Command};

use serde_json::{Value, json};
use support::server::{TestHome, TestServer};

const NOW: &str = "2026-12-27T16:42:01Z";
const DEMO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/docs/demo/memories.jsonl");

fn server() -> TestServer {
    TestServer::start(
        TestHome::new(),
        &[],
        &[("MEMI_TEST_NOW", NOW), ("MEMI_HTTP", "false")],
    )
}

fn publish(server: &TestServer, scope: &str, path: &Path) -> Value {
    server.ok(&[
        "export",
        "--format",
        "okf",
        "--scope",
        scope,
        "--out",
        path.to_str().unwrap(),
    ])
}

fn md_paths(root: &Path) -> Vec<std::path::PathBuf> {
    let mut paths = Vec::new();
    for entry in fs::read_dir(root).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        let kind = entry.file_type().unwrap();
        if kind.is_dir() {
            paths.extend(md_paths(&path));
        } else if kind.is_file() && path.extension().is_some_and(|ext| ext == "md") {
            paths.push(path);
        }
    }
    paths.sort();
    paths
}

fn validate(tools: &Path, path: &Path) -> Value {
    let output = Command::new("python3")
        .arg(tools.join("skills/okf-generate/scripts/validate.py"))
        .arg(path)
        .args(["--strict", "--json", "--now", NOW])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let result: Value = serde_json::from_slice(&output.stdout).unwrap();
    for count in ["errors", "warnings", "info"] {
        assert_eq!(result[count], 0, "{result}");
    }
    assert_eq!(result["files_checked"], md_paths(path).len(), "{result}");
    result
}

// Turn the public examples into a larger publication corpus: one catalog note per page
// and one fact per ATX heading. This is test data, not the OKF sync implementation.
fn public_fixture(tools: &Path, out: &Path) -> usize {
    let root = tools.join("bundles");
    let mut input = fs::File::create(out).unwrap();
    writeln!(
        input,
        "{}",
        json!({"type":"header","format":"memi-export","version":4,"schema":4,"exported_at":NOW})
    )
    .unwrap();
    let mut count = 0u128;
    for (bundle, expected) in [
        ("acme_retail", 9),
        ("crypto_bitcoin", 9),
        ("ga4", 9),
        ("stackoverflow", 26),
    ] {
        let pages = md_paths(&root.join(bundle))
            .into_iter()
            .filter(|path| {
                !matches!(
                    path.file_name().unwrap().to_str().unwrap(),
                    "index.md" | "log.md"
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(pages.len(), expected, "{bundle}");
        for path in pages {
            let rel = path.strip_prefix(&root).unwrap().to_str().unwrap();
            let project = format!("project:{bundle}");
            let place = format!("place:{}", rel.replace(['_', '.'], "-"));
            let mut add = |kind, summary: String, text: String| {
                count += 1;
                let id = uuid::Uuid::from_u128(0x01940000_0000_7000_8000_000000000000 + count);
                writeln!(input, "{}", json!({"type":"memory","id":id,"scope":"public-fixture","kind":kind,"summary":summary,"text":text,"created_at":NOW,"source":"import","entities":[project,place]})).unwrap();
            };
            add(
                "note",
                format!("Page {rel}"),
                format!("Catalog entry for `{rel}`."),
            );
            for (line, heading) in fs::read_to_string(&path).unwrap().lines().enumerate() {
                let rest = heading.trim_start_matches('#');
                if (1..=6).contains(&(heading.len() - rest.len()))
                    && let Some(title) = rest.strip_prefix(' ')
                {
                    add(
                        "fact",
                        title.into(),
                        format!("Heading at line {} of `{rel}`.", line + 1),
                    );
                }
            }
        }
    }
    count.try_into().unwrap()
}

fn sync_bundle(server: &TestServer, path: &Path, source: &str, scope: &str) -> Value {
    server.ok(&[
        "sources",
        "sync",
        path.to_str().unwrap(),
        "--source",
        source,
        "--scope",
        scope,
        "--format",
        "okf",
    ])
}

fn references(server: &TestServer, scope: &str) -> Vec<Value> {
    server.ok(&[
        "query",
        "--scope",
        scope,
        "--type",
        "reference",
        "--limit",
        "100",
    ])["items"]
        .as_array()
        .unwrap()
        .clone()
}

fn places(rows: &[Value], root: &Path) -> BTreeSet<String> {
    rows.iter()
        .map(|row| {
            assert!(row["text"].is_null(), "{row}");
            Path::new(row["fields"]["place"].as_str().unwrap())
                .strip_prefix(root)
                .unwrap()
                .to_str()
                .unwrap()
                .to_owned()
        })
        .collect()
}

fn concept_paths(root: &Path) -> BTreeSet<String> {
    md_paths(root)
        .into_iter()
        .filter(|path| {
            !matches!(
                path.file_name().unwrap().to_str().unwrap(),
                "index.md" | "log.md"
            )
        })
        .map(|path| {
            path.strip_prefix(root)
                .unwrap()
                .to_str()
                .unwrap()
                .to_owned()
        })
        .collect()
}

#[test]
#[ignore = "requires the pinned official tools and Python with PyYAML; run in the OKF CI job"]
fn official_scanner_agrees_on_sync_paths() {
    let tools = std::path::PathBuf::from(
        std::env::var_os("MEMI_OKF_TOOLS").expect("set MEMI_OKF_TOOLS to the pinned OKF checkout"),
    );
    let scratch = tempfile::tempdir().unwrap();
    let server = server();
    let mut total = 0;
    let mut excluded = 0;
    for bundle in ["acme_retail", "crypto_bitcoin", "ga4", "stackoverflow"] {
        let original = tools.join("bundles").join(bundle);
        let root = scratch.path().join(bundle);
        for path in md_paths(&original) {
            let dest = root.join(path.strip_prefix(&original).unwrap());
            fs::create_dir_all(dest.parent().unwrap()).unwrap();
            fs::copy(path, dest).unwrap();
        }
        let output = Command::new("python3")
            .arg(tools.join("skills/okf-consume/scripts/scan.py"))
            .arg(&original)
            .args(["--json", "--now", NOW])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let scanned: Value = serde_json::from_slice(&output.stdout).unwrap();
        let concepts = scanned["concepts"].as_array().unwrap();
        let mut current = BTreeSet::new();
        let mut all = BTreeSet::new();
        for page in concepts {
            let path = page["path"].as_str().unwrap().to_owned();
            all.insert(path.clone());
            if page["current"] == true {
                current.insert(path);
            } else {
                assert_eq!(page["status"], "deprecated");
                excluded += 1;
            }
        }
        assert_eq!(all, concept_paths(&original), "{bundle}");
        let report = sync_bundle(&server, &root, bundle, bundle);
        assert_eq!(report["created"], current.len(), "{bundle}: {report}");
        let rows = references(&server, bundle);
        assert_eq!(places(&rows, &root), current, "{bundle}");
        assert_eq!(
            sync_bundle(&server, &root, bundle, bundle)["unchanged"],
            current.len()
        );
        assert_eq!(references(&server, bundle), rows);
        total += current.len();
        if bundle == "acme_retail" {
            let path = root.join(current.first().unwrap());
            let row = rows
                .iter()
                .find(|row| row["fields"]["place"] == path.to_str().unwrap())
                .unwrap();
            let id = row["id"].as_str().unwrap();
            let edited = format!("{}\nBody edit\n", fs::read_to_string(&path).unwrap());
            fs::write(&path, &edited).unwrap();
            assert_eq!(sync_bundle(&server, &root, bundle, bundle)["updated"], 1);
            let updated = server.ok(&["--no-touch", "get", id]);
            assert_eq!(updated["memories"][0]["version"], 2);
            assert_eq!(updated["memories"][0]["fields"]["outdated"], false);
            fs::remove_file(&path).unwrap();
            assert_eq!(
                sync_bundle(&server, &root, bundle, bundle)["deactivated"],
                json!([{"id":id,"reason":"removed"}])
            );
            fs::write(&path, edited).unwrap();
            assert_eq!(
                sync_bundle(&server, &root, bundle, bundle)["reactivated"],
                json!([id])
            );
        }
    }
    assert_eq!((total + excluded, excluded, total), (53, 2, 51));
    println!(
        "official bundles: {} paths, {excluded} deprecated, {total} references",
        total + excluded
    );
}

#[test]
fn okf_refuses_accidental_publication_without_changing_destination() {
    fn files(path: &Path) -> Vec<(std::path::PathBuf, Vec<u8>)> {
        let mut files = fs::read_dir(path)
            .unwrap()
            .flat_map(|entry| {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    files(&path)
                } else {
                    let content = fs::read(&path).unwrap();
                    vec![(path, content)]
                }
            })
            .collect::<Vec<_>>();
        files.sort();
        files
    }
    let server = TestServer::new();
    let out = server.home.path().join("published");
    let write = |text| server.ok(&["write", "--scope", "diary", text]);
    let old = write("Earlier public page");
    let run = |scope, privacy: &[&str]| {
        let mut args = vec![
            "export",
            "--format",
            "okf",
            "--scope",
            scope,
            "--out",
            out.to_str().unwrap(),
        ];
        args.extend_from_slice(privacy);
        server.run(&args)
    };
    let normal = run("diary", &[]);
    assert_eq!(support::server::ok(&normal)["memories"], 1);
    assert!(normal.stderr.is_empty());
    let original = files(&out);
    assert!(
        original
            .iter()
            .any(|(path, _)| path.ends_with(".memi-pages.json"))
    );
    server.ok(&[
        "maintenance",
        "forget",
        old["memory"]["id"].as_str().unwrap(),
    ]);
    let new = write("sealcanary-new-publication");
    server.ok(&[
        "maintenance",
        "describe-scope",
        "diary",
        "--privacy",
        "confidential",
    ]);
    server.ok(&["write", "sealcanary-other-scope", "--scope", "other"]);
    for privacy in [vec![], vec!["--privacy", "private"]] {
        let refusal = run("diary", &privacy);
        let error = support::server::fault(&refusal, 1, "invalid_argument");
        let message = error["message"].as_str().unwrap();
        assert!(message.contains("--privacy confidential") && message.contains("public copy"));
        for bytes in [&refusal.stdout, &refusal.stderr] {
            let text = std::str::from_utf8(bytes).unwrap();
            assert!(!text.contains("sealcanary"));
            assert!(!text.contains(new["memory"]["id"].as_str().unwrap()));
        }
        assert_eq!(files(&out), original);
    }
    let missing = run("absent", &["--privacy", "confidential"]);
    let error = support::server::fault(&missing, 1, "invalid_argument");
    assert!(
        error["message"]
            .as_str()
            .unwrap()
            .contains("does not exist")
    );
    support::server::fault(&run("other", &[]), 3, "conflict");
    assert_eq!(files(&out), original);
    let allowed = run("diary", &["--privacy", "confidential"]);
    assert_eq!(support::server::ok(&allowed)["memories"], 1);
    assert!(
        String::from_utf8_lossy(&allowed.stderr)
            .contains("public copy without privacy enforcement")
    );
    let pages = files(&out);
    assert!(pages.iter().any(|(_, bytes)| String::from_utf8_lossy(bytes).contains("sealcanary-new-publication")));
    assert!(!pages.iter().any(|(_, bytes)| {
        let text = String::from_utf8_lossy(bytes);
        text.contains("Earlier public page") || text.contains("sealcanary-other-scope")
    }));
}

#[test]
#[ignore = "requires the pinned official tools and Python with PyYAML; run in the OKF CI job"]
fn official_validator_accepts_real_markdown_exports() {
    let tools = std::path::PathBuf::from(
        std::env::var_os("MEMI_OKF_TOOLS").expect("set MEMI_OKF_TOOLS to the pinned OKF checkout"),
    );
    let scratch = tempfile::tempdir().unwrap();
    let demo = server();
    demo.ok(&["import", "--in", DEMO]);
    let path = scratch.path().join("demo");
    let report = publish(&demo, "project:teashop", &path);
    assert_eq!(report["memories"], 48);
    assert_eq!(report["things"], 16);
    let services = md_paths(&path.join("things/service"))
        .into_iter()
        .map(|file| file.file_name().unwrap().to_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    assert_eq!(
        services,
        [
            "index.md",
            "service-shop-api.md",
            "service-shop-db.md",
            "service-shop-web.md"
        ]
    );
    let checked = validate(&tools, &path);
    println!("demo: {report}; validator: {checked}");
    assert_eq!(checked["files_checked"], 80);
    let references_store = server();
    let synced = sync_bundle(&references_store, &path, "demo", "published");
    let rows = references(&references_store, "published");
    assert_eq!(places(&rows, &path), concept_paths(&path));
    assert_eq!(synced["created"], 64, "{synced}");
    let queried = references_store.ok(&["query", "--scope", "published", "--topic", "okf:service"]);
    let service_paths = places(queried["items"].as_array().unwrap(), &path);
    let expected_services = services
        .iter()
        .filter(|name| name.as_str() != "index.md")
        .map(|name| format!("things/service/{name}"))
        .collect();
    assert_eq!(service_paths, expected_services);
    assert_eq!(service_paths.len(), 3);

    let public = server();
    let fixture = scratch.path().join("public-fixture.jsonl");
    let expected = public_fixture(&tools, &fixture);
    let imported = public.ok(&["import", "--in", fixture.to_str().unwrap()]);
    assert_eq!(imported["imported"], expected, "{imported}");
    let path = scratch.path().join("public");
    let report = publish(&public, "public-fixture", &path);
    let checked = validate(&tools, &path);
    println!("public: {report}; validator: {checked}");
    assert_eq!(expected, 200);
    assert_eq!(report["memories"], expected);
    assert_eq!(report["things"], 54);
    assert_eq!(checked["files_checked"], 259);
    for page in [
        "memories/fact/index.md",
        "memories/note/index.md",
        "things/place/index.md",
        "things/project/index.md",
        "things/project/project-crypto-bitcoin.md",
    ] {
        assert!(path.join(page).is_file(), "{page}");
    }
}
