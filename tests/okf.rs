#![cfg(feature = "test-hooks")]

mod support;

use std::{fs, io::Write as _, path::Path, process::Command};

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
