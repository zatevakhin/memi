#![allow(dead_code)] // Integration test crates use different parts of the harness.

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Output, Stdio},
    time::{Duration, Instant},
};

use serde_json::Value;
use tempfile::TempDir;

#[derive(Clone)]
pub struct TestHome {
    root: std::sync::Arc<TempDir>,
    xdg: bool,
    socket: Option<PathBuf>,
    binary: Option<PathBuf>,
}

impl TestHome {
    pub fn new() -> Self {
        // Socket paths must fit macOS's 104-byte sockaddr_un even if TMPDIR is long.
        Self {
            root: tempfile::Builder::new()
                .prefix("memi-")
                .tempdir_in("/tmp")
                .unwrap()
                .into(),
            xdg: false,
            socket: None,
            binary: None,
        }
    }

    pub fn xdg() -> Self {
        let mut home = Self::new();
        home.xdg = true;
        home
    }

    pub fn with_socket(mut self, filename: &str) -> Self {
        self.socket = Some(self.path().join(filename));
        self
    }

    pub fn with_binary(mut self, binary: PathBuf) -> Self {
        self.binary = Some(binary);
        self
    }

    pub fn path(&self) -> &Path {
        self.root.path()
    }

    pub fn embedding_config(&self, url: &str, extra: &str) {
        fs::write(
            self.path().join("config.toml"),
            format!("[embedding]\npreset = 'embeddinggemma-2'\nurl = '{url}'\n{extra}"),
        )
        .unwrap();
    }

    pub fn socket(&self) -> PathBuf {
        self.socket.clone().unwrap_or_else(|| {
            self.path().join(if self.xdg {
                "runtime/memi/memi.sock"
            } else {
                "run/memi.sock"
            })
        })
    }

    pub fn command(&self, args: &[&str]) -> Command {
        let binary = self
            .binary
            .as_deref()
            .unwrap_or_else(|| Path::new(env!("CARGO_BIN_EXE_memi")));
        let mut command = Command::new(binary);
        command
            .env_clear()
            .env("HOME", self.path())
            // Tests bind an ephemeral HTTP port, never the default 3040.
            .env("MEMI_HTTP_PORT", "0")
            .current_dir(self.path())
            .args(args)
            .stdin(Stdio::null());
        if self.xdg {
            for (env, dir) in [
                ("XDG_DATA_HOME", "data"),
                ("XDG_CONFIG_HOME", "config"),
                ("XDG_STATE_HOME", "state"),
                ("XDG_RUNTIME_DIR", "runtime"),
            ] {
                command.env(env, self.path().join(dir));
            }
        } else {
            command.env("MEMI_HOME", self.path());
        }
        if let Some(socket) = &self.socket {
            command.env("MEMI_SOCKET", socket);
        }
        command
    }

    pub fn run(&self, args: &[&str]) -> Output {
        self.run_bounded(args, Duration::from_secs(12))
            .unwrap_or_else(|| panic!("command timed out: {args:?}"))
    }

    pub fn run_bounded(&self, args: &[&str], timeout: Duration) -> Option<Output> {
        self.capture(self.command(args), timeout)
    }

    pub fn run_script(&self, script: &str) -> Output {
        let mut command = Command::new("bash");
        command
            .env_clear()
            .env("HOME", self.path())
            .env("MEMI_HOME", self.path())
            .env("MEMI_HTTP_PORT", "0")
            .env("MEMI_BIN", env!("CARGO_BIN_EXE_memi"))
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .current_dir(self.path())
            .args(["-ec", script]);
        self.capture(command, Duration::from_secs(12))
            .expect("doc script timed out")
    }

    fn capture(&self, mut command: Command, timeout: Duration) -> Option<Output> {
        use std::io::{Read, Seek};

        let mut stdout = tempfile::tempfile_in(self.path()).unwrap();
        let mut stderr = tempfile::tempfile_in(self.path()).unwrap();
        let mut child = command
            .stdout(stdout.try_clone().unwrap())
            .stderr(stderr.try_clone().unwrap())
            .spawn()
            .unwrap();
        let Some(status) = wait_bounded(&mut child, timeout) else {
            terminate(&mut child);
            return None;
        };
        let mut output = Output {
            status,
            stdout: Vec::new(),
            stderr: Vec::new(),
        };
        stdout.rewind().unwrap();
        stderr.rewind().unwrap();
        stdout.read_to_end(&mut output.stdout).unwrap();
        stderr.read_to_end(&mut output.stderr).unwrap();
        Some(output)
    }
}

pub fn wait_bounded(child: &mut Child, timeout: Duration) -> Option<ExitStatus> {
    let end = Instant::now() + timeout;
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return Some(status);
        }
        if Instant::now() >= end {
            return None;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn terminate(child: &mut Child) -> Option<ExitStatus> {
    let _ = child.kill();
    wait_bounded(child, Duration::from_secs(1))
}

impl Drop for TestHome {
    fn drop(&mut self) {
        if std::sync::Arc::strong_count(&self.root) == 1 && self.socket().exists() {
            let _ = self.run_bounded(
                &["--deadline", "500ms", "server", "stop", "--timeout", "1s"],
                Duration::from_secs(2),
            );
        }
    }
}

pub struct TestServer {
    pub home: TestHome,
    child: Child,
}

impl TestServer {
    pub fn new() -> Self {
        Self::start(TestHome::new(), &[], &[])
    }

    pub fn start(home: TestHome, args: &[&str], env: &[(&str, &str)]) -> Self {
        let mut command = home.command(&["serve"]);
        command.args(args).envs(env.iter().copied());
        for (file, stdout) in [("stdout.log", true), ("stderr.log", false)] {
            let log = fs::File::create(home.path().join(file)).unwrap();
            if stdout {
                command.stdout(log);
            } else {
                command.stderr(log);
            }
        }
        let child = command.spawn().unwrap();
        let mut server = Self { home, child };
        let until = Instant::now() + Duration::from_secs(8);
        loop {
            if let Some(status) = server.child.try_wait().unwrap() {
                let stderr = server.stderr();
                // `CARGO_BIN_EXE_memi` is the shared `target/debug/memi`; a concurrent cargo
                // build with other features (e.g. `--no-default-features`) replaces it mid-run.
                let hint = if stderr.contains("requires the Cargo feature") {
                    "; was target/debug/memi rebuilt by a concurrent cargo command with other \
                     features? Give that command its own --target-dir"
                } else {
                    ""
                };
                panic!("server exited {status}: {stderr}{hint}");
            }
            if server.home.socket().exists()
                && let Some(output) = server.home.run_bounded(
                    &["--deadline", "250ms", "server", "status"],
                    Duration::from_millis(500),
                )
                && output.status.success()
                && value(&output)["pid"] == server.pid()
            {
                break;
            }
            assert!(
                Instant::now() < until,
                "server failed readiness: {}",
                server.stderr()
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        server
    }

    pub fn ui_url(&self) -> String {
        self.ok(&["server", "status"])["ui"]["url"]
            .as_str()
            .expect("enabled UI listener")
            .to_owned()
    }

    pub fn pid(&self) -> u32 {
        self.child.id()
    }
    pub fn run(&self, args: &[&str]) -> Output {
        self.home.run(args)
    }
    pub fn ok(&self, args: &[&str]) -> Value {
        ok(&self.run(args))
    }
    pub fn stderr(&self) -> String {
        fs::read_to_string(self.home.path().join("stderr.log")).unwrap()
    }
    pub fn stdout(&self) -> String {
        fs::read_to_string(self.home.path().join("stdout.log")).unwrap()
    }

    pub fn wait_embedding(&self, id: &str, state: &str) -> Value {
        let until = Instant::now() + Duration::from_secs(10);
        loop {
            let embedding = self.ok(&["--deadline", "1s", "get", "--no-touch", id])["memories"][0]
                ["embedding"]
                .clone();
            if embedding["state"] == state {
                return embedding;
            }
            assert!(
                Instant::now() < until,
                "{id} did not reach {state}: {embedding}; {}",
                self.stderr()
            );
            std::thread::sleep(Duration::from_millis(15));
        }
    }

    pub fn stop(&mut self) -> ExitStatus {
        self.ok(&["server", "stop", "--timeout", "2s"]);
        self.wait(Duration::from_secs(2))
    }

    pub fn kill(&mut self) -> ExitStatus {
        terminate(&mut self.child).expect("server did not exit after kill")
    }

    fn wait(&mut self, duration: Duration) -> ExitStatus {
        wait_bounded(&mut self.child, duration).expect("child did not exit")
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        if self.child.try_wait().ok().flatten().is_some() {
            return;
        }
        let _ = self.home.run_bounded(
            &["--deadline", "500ms", "server", "stop", "--timeout", "1s"],
            Duration::from_secs(2),
        );
        let _ = terminate(&mut self.child);
    }
}

pub fn ok(output: &Output) -> Value {
    assert!(
        output.status.success(),
        "{output:?}; stdout: {}; stderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let value = value(output);
    assert_eq!(value["ok"], true);
    value
}

pub fn stale_okf_reference(server: &TestServer, scope: &str) -> String {
    let folder = server.home.path().join("bundle");
    fs::create_dir(&folder).unwrap();
    let page = folder.join("page.md");
    let sync = || {
        server.ok(&[
            "sources",
            "sync",
            folder.to_str().unwrap(),
            "--source",
            "docs",
            "--scope",
            scope,
            "--format",
            "okf",
        ])
    };
    let header = "---\ntype: Metric\ntitle: Quarterly sales\n---\n";
    fs::write(&page, header).unwrap();
    sync();
    let rows = server.ok(&["query", "--scope", scope, "--managed-source", "docs"]);
    let id = rows["items"][0]["id"].as_str().unwrap().to_owned();
    server.ok(&["write", "--id", &id, "Use the quarterly checklist", "--pin"]);
    fs::write(page, format!("{header}changed body")).unwrap();
    assert_eq!(sync()["updated"], 1);
    id
}

pub fn value(output: &Output) -> Value {
    serde_json::from_slice::<memi::package_file::JsonValue>(&output.stdout)
        .unwrap()
        .0
}

pub fn fault(output: &Output, code: i32, error: &str) -> Value {
    assert_eq!(
        output.status.code(),
        Some(code),
        "stdout: {}; stderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let value: Value = if output.stdout.is_empty() {
        String::from_utf8_lossy(&output.stderr)
            .lines()
            .rev()
            .find_map(|line| {
                serde_json::from_str::<Value>(line)
                    .ok()
                    .filter(|v| v["ok"] == false)
            })
            .unwrap()
    } else {
        value(output)
    };
    assert_eq!(value["ok"], false);
    assert_eq!(value["error"]["code"], error);
    value["error"].clone()
}

pub struct SubsetFixture {
    pub kept: String,
    pub forgotten: String,
    pub intact: String,
    pub forget_claim: String,
    pub hidden: String,
    pub purged: String,
    pub dropped: Vec<String>,
}

impl SubsetFixture {
    pub const HIDDEN_SCOPE: &str = "work:sealcanary-scope";
    pub const MISSING: &str = "01940000-0000-7000-8000-00eeeeeeeeee";

    pub fn seed(server: &TestServer, vectors: bool) -> Self {
        let write = |scope: &str, text: &str, extra: &[&str]| {
            let mut args = vec!["write", "--scope", scope, text];
            args.extend_from_slice(extra);
            if vectors {
                args.extend(["--wait", "10s"]);
            }
            server.ok(&args)["memory"]["id"]
                .as_str()
                .unwrap()
                .to_owned()
        };
        let kept = write(
            "work:a",
            "Visible old snapshot",
            &["--entity", "host:shared"],
        );
        let hidden = write(
            Self::HIDDEN_SCOPE,
            "sealcanary-old-snapshot",
            &[
                "--entity",
                "host:sealcanary-entity",
                "--topic",
                "sealcanary-term",
                "--references",
                r#"[{"locator":"sealed/sealcanary-attachment.md"}]"#,
            ],
        );
        let mut hidden_edit = vec!["write", "--id", &hidden, "sealcanary-current"];
        if vectors {
            hidden_edit.extend(["--wait", "10s"]);
        }
        server.ok(&hidden_edit);
        server.ok(&[
            "entity",
            "alias",
            "host:sealcanary-entity",
            "host:sealcanary-alias",
        ]);
        server.ok(&["entity", "alias", "host:shared", "host:shared-alias"]);
        server.ok(&[
            "entity",
            "add",
            "host:sealcanary-curated",
            "--description",
            "sealcanary-standalone",
        ]);
        server.ok(&[
            "maintenance",
            "describe-scope",
            Self::HIDDEN_SCOPE,
            "--privacy",
            "confidential",
            "--description",
            "sealcanary-description",
        ]);
        let definition = server.home.path().join("subset-fixture.json");
        for (name, pattern) in [
            ("shared", "work:*"),
            ("sealcanary_package", Self::HIDDEN_SCOPE),
        ] {
            std::fs::write(
                &definition,
                format!(r#"{{"name":"{name}","description":"Fixture {name}"}}"#),
            )
            .unwrap();
            server.ok(&["package", "apply", "--in", definition.to_str().unwrap()]);
            server.ok(&["package", "bind", name, pattern]);
        }
        server.ok(&["package", "bind", "shared", "work:a"]);
        for (scope, name) in [
            ("work:a", "keep-view"),
            (Self::HIDDEN_SCOPE, "sealcanary-view"),
        ] {
            std::fs::write(&definition, format!(r#"{{"name":"{name}","description":"Fixture {name}","query":{{"kind":"fact"}}}}"#)).unwrap();
            server.ok(&[
                "saved",
                "add",
                definition.to_str().unwrap(),
                "--scope",
                scope,
            ]);
        }
        let forgotten = write("work:a", "Forgotten premise", &[]);
        let purged = write("work:a", "Purged premise", &[]);
        let claim = |text, evidence: &str| {
            write(
                "work:a",
                text,
                &[
                    "--type",
                    "reference",
                    "--fields",
                    &format!(r#"{{"place":"Shelf {text}"}}"#),
                    "--evidence",
                    evidence,
                ],
            )
        };
        let intact = claim("intact", &kept);
        let forget_claim = claim("forgotten-support", &forgotten);
        let purged_claim = claim("purged-support", &purged);
        let cross = write(
            "work:a",
            "Cross-boundary claim",
            &["--entity", "host:sealcanary-derived-only"],
        );
        let transitive = claim("transitive", &cross);
        let leaf = claim("leaf", &transitive);
        let missing = write("work:a", "Missing premise claim", &[]);
        server.ok(&["maintenance", "forget", &forgotten, &purged]);
        server.ok(&["maintenance", "purge", "--yes", &purged]);
        let mut edit = vec!["write", "--id", &kept, "Visible current record"];
        if vectors {
            edit.extend(["--wait", "10s"]);
        }
        server.ok(&edit);
        server.ok(&[
            "link",
            "add",
            &kept,
            "host:included-end",
            "--relation",
            "about",
        ]);
        server.ok(&["entity", "add", "host:projection-only"]);
        let conn = rusqlite::Connection::open(server.home.path().join("memi.db")).unwrap();
        conn.execute(
            "INSERT INTO memory_projections(memory_id,relation,from_entity,to_entity)
             SELECT m.id,'related',f.id,t.id FROM memories m, entities f, entities t
             WHERE m.public_id=?1 AND f.type='host' AND f.key='shared'
               AND t.type='host' AND t.key='projection-only'",
            [&intact],
        )
        .unwrap();
        // Historical or imported relationships can cross scopes; the live write API
        // deliberately does not author these cross-scope provenance pairs.
        for (owner, target, relation, evidence, scope) in [
            (
                cross.as_str(),
                hidden.as_str(),
                "derived_from",
                None,
                "work:a",
            ),
            (
                cross.as_str(),
                kept.as_str(),
                "derived_from",
                None,
                "work:a",
            ),
            (
                missing.as_str(),
                Self::MISSING,
                "derived_from",
                None,
                "work:a",
            ),
            (kept.as_str(), hidden.as_str(), "supersedes", None, "work:a"),
            (
                hidden.as_str(),
                kept.as_str(),
                "supersedes",
                None,
                Self::HIDDEN_SCOPE,
            ),
            (
                kept.as_str(),
                intact.as_str(),
                "depends_on",
                Some(hidden.as_str()),
                "work:a",
            ),
            (
                intact.as_str(),
                kept.as_str(),
                "depends_on",
                Some(kept.as_str()),
                "work:a",
            ),
            (
                intact.as_str(),
                forget_claim.as_str(),
                "contradicts",
                Some(forgotten.as_str()),
                "work:a",
            ),
            (
                kept.as_str(),
                intact.as_str(),
                "related",
                None,
                Self::HIDDEN_SCOPE,
            ),
        ] {
            conn.execute(
                "INSERT INTO relations(from_kind,from_id,to_kind,to_id,relation,scope_id,created_at,evidence_id)
                 SELECT 'memory',?1,'memory',?2,?3,id,created_at,?4 FROM scopes WHERE name=?5",
                rusqlite::params![owner,target,relation,evidence,scope],
            ).unwrap();
        }
        conn.execute(
            "UPDATE memories SET kind='insight' WHERE public_id=?1",
            [&cross],
        )
        .unwrap();
        conn.execute(
            "UPDATE memories SET status='superseded' WHERE public_id=?1",
            [&kept],
        )
        .unwrap();
        conn.execute("UPDATE events SET data_json='{\"marker\":\"sealcanary-event\"}' WHERE seq=(SELECT max(seq) FROM events)", []).unwrap();
        Self {
            kept,
            forgotten,
            intact,
            forget_claim,
            hidden,
            purged,
            dropped: vec![purged_claim, cross, transitive, leaf, missing],
        }
    }

    pub fn scan(&self, bytes: &[u8], include_forgotten: bool) {
        let text = std::str::from_utf8(bytes).unwrap();
        let mut denied = vec![
            "sealcanary",
            Self::MISSING,
            self.hidden.as_str(),
            self.purged.as_str(),
        ];
        denied.extend(self.dropped.iter().map(String::as_str));
        if !include_forgotten {
            denied.extend([self.forgotten.as_str(), self.forget_claim.as_str()]);
        }
        fn decoded_contains(value: &Value, needle: &str) -> bool {
            match value {
                Value::String(s) => {
                    s.contains(needle)
                        || s.lines().any(|line| {
                            serde_json::from_str::<Value>(line)
                                .is_ok_and(|v| decoded_contains(&v, needle))
                        })
                }
                Value::Array(values) => values.iter().any(|v| decoded_contains(v, needle)),
                Value::Object(object) => object
                    .iter()
                    .any(|(key, value)| key.contains(needle) || decoded_contains(value, needle)),
                _ => value.to_string().contains(needle),
            }
        }
        for marker in denied {
            assert!(!text.contains(marker), "raw canary {marker} in {text}");
            assert!(
                !text.lines().any(|line| serde_json::from_str::<Value>(line)
                    .is_ok_and(|v| decoded_contains(&v, marker))),
                "decoded canary {marker} in {text}"
            );
        }
    }
}
