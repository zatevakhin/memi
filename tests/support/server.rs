#![allow(dead_code)] // Integration test crates use different parts of the harness.

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Output, Stdio},
    time::{Duration, Instant},
};

use serde_json::Value;
use tempfile::TempDir;

/// Compare newly computed SQLite vectors, allowing rounding differences between inference runs.
#[cfg(feature = "llama")]
#[track_caller]
pub fn assert_computed_vectors_close(expected: &[u8], actual: &[u8], key: (i64, i64)) {
    assert_eq!(expected.len(), actual.len(), "vector length for {key:?}");
    let (expected, remainder) = expected.as_chunks::<4>();
    assert!(
        !expected.is_empty() && remainder.is_empty(),
        "invalid vector for {key:?}"
    );
    for (index, (a, b)) in expected.iter().zip(actual.as_chunks::<4>().0).enumerate() {
        let (a, b) = (f32::from_ne_bytes(*a), f32::from_ne_bytes(*b));
        assert!(
            (a - b).abs() <= 1e-6,
            "vector {key:?} component {index}: {a} differs from {b}"
        );
    }
}

/// The tensors are invented. The WordPiece vocabulary and EOS afford an offline fixture.
#[cfg(feature = "llama")]
pub fn tiny_bert_gguf() -> Vec<u8> {
    bert_gguf(4, Some(1))
}

#[cfg(feature = "llama")]
pub fn bert_gguf(dims: usize, pooling: Option<u32>) -> Vec<u8> {
    bert_gguf_part(dims, pooling, None)
}

#[cfg(feature = "llama")]
pub fn bert_gguf_part(dims: usize, pooling: Option<u32>, part: Option<u16>) -> Vec<u8> {
    enum Value {
        Short(u16),
        Signed(i32),
        Int(u32),
        Float(f32),
        Text(&'static str),
        Texts(&'static [&'static str]),
        Bool(bool),
    }
    use Value::*;
    fn string(out: &mut Vec<u8>, value: &str) {
        out.extend((value.len() as u64).to_le_bytes());
        out.extend(value.as_bytes());
    }
    let mut meta = vec![
        ("general.architecture", Text("bert")),
        ("bert.context_length", Int(32)),
        ("bert.embedding_length", Int(dims as u32)),
        ("bert.feed_forward_length", Int(dims as u32)),
        ("bert.block_count", Int(1)),
        ("bert.attention.head_count", Int(1)),
        ("bert.attention.layer_norm_epsilon", Float(1e-5)),
        ("tokenizer.ggml.model", Text("bert")),
        (
            "tokenizer.ggml.tokens",
            Texts(&[
                "[UNK]",
                "[CLS]",
                "[SEP]",
                "\u{2581}invoice",
                "\u{2581}a",
                "a",
            ]),
        ),
        ("tokenizer.ggml.token_type_count", Int(1)),
        ("tokenizer.ggml.unknown_token_id", Int(0)),
        ("tokenizer.ggml.bos_token_id", Int(1)),
        ("tokenizer.ggml.eos_token_id", Int(2)),
        ("tokenizer.ggml.seperator_token_id", Int(2)),
        ("tokenizer.ggml.add_bos_token", Bool(false)),
        ("tokenizer.ggml.add_eos_token", Bool(true)),
    ];
    if let Some(pooling) = pooling {
        meta.push(("bert.pooling_type", Int(pooling)));
    }
    let mut words = [1., 2., 4., 8.].repeat(dims / 4 * 6);
    for component in words[3 * dims..4 * dims].as_chunks_mut::<4>().0 {
        component[1] = 4.;
    }
    let mut tensors = vec![
        ("token_embd.weight", vec![dims, 6], words),
        ("position_embd.weight", vec![dims, 32], vec![0.; dims * 32]),
        ("token_embd_norm.weight", vec![dims], vec![1.; dims]),
        ("token_embd_norm.bias", vec![dims], vec![0.; dims]),
    ];
    for name in [
        "attn_q",
        "attn_k",
        "attn_v",
        "attn_output",
        "ffn_up",
        "ffn_down",
    ] {
        tensors.push((name, vec![dims, dims], vec![0.; dims * dims]));
    }
    for (weight, bias) in [
        ("attn_output_norm.weight", "attn_output_norm.bias"),
        ("layer_output_norm.weight", "layer_output_norm.bias"),
    ] {
        tensors.push((weight, vec![dims], vec![1.; dims]));
        tensors.push((bias, vec![dims], vec![0.; dims]));
    }
    if let Some(index) = part {
        meta.push(("split.no", Short(index)));
        meta.push(("split.count", Short(2)));
        meta.push(("split.tensors.count", Signed(tensors.len() as i32)));
        let second = tensors.split_off(1);
        if index == 1 {
            tensors = second;
        }
    }
    let mut out = b"GGUF".to_vec();
    out.extend(3u32.to_le_bytes());
    out.extend((tensors.len() as u64).to_le_bytes());
    out.extend((meta.len() as u64).to_le_bytes());
    for (key, value) in meta {
        string(&mut out, key);
        let kind: u32 = match value {
            Short(_) => 2,
            Signed(_) => 5,
            Int(_) => 4,
            Float(_) => 6,
            Bool(_) => 7,
            Text(_) => 8,
            Texts(_) => 9,
        };
        out.extend(kind.to_le_bytes());
        match value {
            Short(value) => out.extend(value.to_le_bytes()),
            Signed(value) => out.extend(value.to_le_bytes()),
            Int(value) => out.extend(value.to_le_bytes()),
            Float(value) => out.extend(value.to_le_bytes()),
            Text(text) => string(&mut out, text),
            Texts(texts) => {
                out.extend(8u32.to_le_bytes());
                out.extend((texts.len() as u64).to_le_bytes());
                for text in texts {
                    string(&mut out, text);
                }
            }
            Bool(value) => out.push(u8::from(value)),
        }
    }
    let mut data = Vec::new();
    for (i, (name, dimensions, values)) in tensors.into_iter().enumerate() {
        let i = i + usize::from(part == Some(1));
        let name = if i < 4 {
            name.to_owned()
        } else if name.ends_with(".bias") || name.ends_with(".weight") {
            format!("blk.0.{name}")
        } else {
            format!("blk.0.{name}.weight")
        };
        string(&mut out, &name);
        out.extend((dimensions.len() as u32).to_le_bytes());
        for dim in dimensions {
            out.extend((dim as u64).to_le_bytes());
        }
        out.extend(0u32.to_le_bytes()); // GGML_TYPE_F32
        out.extend((data.len() as u64).to_le_bytes());
        data.extend(values.into_iter().flat_map(f32::to_le_bytes));
        data.resize(data.len().next_multiple_of(32), 0);
    }
    out.resize(out.len().next_multiple_of(32), 0);
    out.extend(data);
    out
}

#[derive(Clone)]
pub struct TestHome {
    root: std::sync::Arc<TempDir>,
    xdg: bool,
    socket: Option<PathBuf>,
    binary: Option<PathBuf>,
    installed_binary: bool,
    library_path: Option<std::ffi::OsString>,
}

impl TestHome {
    #[cfg(feature = "llama")]
    pub fn write_local_gguf_config(&self, device: &str) {
        fs::write(self.path().join("config.toml"), format!("[embedding]\nprovider = 'local'\nmodel = 'fixtures/encoder'\nfile = 'weights.gguf'\ndevice = '{device}'\nauto_download = false\n")).unwrap();
    }

    #[cfg(feature = "llama")]
    pub fn local_gguf(device: &str) -> (Self, PathBuf) {
        let home = Self::new();
        home.write_local_gguf_config(device);
        let selector =
            memi::embed::fingerprint(&["fixtures/encoder".into(), "weights.gguf".into()]);
        let assets = home
            .path()
            .join("models")
            .join(selector)
            .join("fixtures/encoder");
        fs::create_dir_all(&assets).unwrap();
        let file = assets.join("weights.gguf");
        fs::write(&file, tiny_bert_gguf()).unwrap();
        (home, file)
    }

    pub fn new() -> Self {
        // Socket paths must fit macOS's 104-byte sockaddr_un even if TMPDIR is long.
        Self {
            root: tempfile::Builder::new()
                .prefix("memi-")
                .tempdir_in(fs::canonicalize("/tmp").unwrap())
                .unwrap()
                .into(),
            xdg: false,
            socket: None,
            binary: None,
            installed_binary: false,
            library_path: None,
        }
    }

    #[cfg(feature = "llama")]
    pub fn embedding_home() -> Self {
        Self::new()
    }

    #[cfg(feature = "llama")]
    pub fn with_installed_binary(mut self, binary: PathBuf) -> Self {
        assert!(binary.is_absolute() && binary.is_file(), "{binary:?}");
        self.binary = Some(binary);
        self.installed_binary = true;
        self.library_path = std::env::var_os("MEMI_LIVE_LD_LIBRARY_PATH");
        self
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
            format!("[embedding]\nmodel = 'embeddinggemma-2'\nurl = '{url}'\n{extra}"),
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
        // Offline fixtures must not depend on Metal or its first-start latency.
        if cfg!(target_os = "macos") && !self.installed_binary {
            command.env("GGML_METAL_DEVICES", "0");
        }
        if let Some(path) = &self.library_path {
            command.env("LD_LIBRARY_PATH", path);
        }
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
        #[cfg(target_os = "macos")]
        command.env("GGML_METAL_DEVICES", "0");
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

    pub fn space_fingerprint(&self) -> String {
        let conn = rusqlite::Connection::open(self.home.path().join("memi.db")).unwrap();
        conn.query_row(
            "SELECT value FROM meta WHERE key='embedding.fingerprint'",
            [],
            |row| row.get(0),
        )
        .unwrap()
    }

    // Single-chunk, untitled HTTP fixtures using the default document template.
    pub fn fixture_embedding(&self, dims: usize) -> impl Fn(&str) -> Value {
        let seed = self.run(&["export", "--scope", "seed", "--include-vectors"]);
        assert!(seed.status.success(), "{seed:?}");
        let identity = String::from_utf8(seed.stdout)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .find(|record| record["type"] == "vectors")
            .unwrap()["embedding"]
            .clone();
        assert_eq!(identity["dims"], dims);
        let probe = identity.clone();
        let space = self.space_fingerprint();
        let for_text = move |text: &str| {
            let mut embedding = identity.clone();
            embedding["fingerprint"] = Value::String(memi::embed::fingerprint(&[
                "memi-export/vector-input/v1".into(),
                space.clone(),
                dims.to_string(),
                memi::embed::fingerprint(&[format!("title: none | text: {text}")]),
            ]));
            embedding
        };
        assert_eq!(for_text("configuration probe"), probe);
        for_text
    }

    pub fn wait_embedding(&self, id: &str, state: &str) -> Value {
        let until = Instant::now() + Duration::from_secs(10);
        loop {
            let output = self.run(&["--deadline", "1s", "get", "--no-touch", id]);
            assert!(output.status.success(), "{output:?}; {}", self.stderr());
            let embedding = value(&output)["memories"][0]["embedding"].clone();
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
