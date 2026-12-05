use std::{
    env, fs,
    io::{self, Write},
    os::unix::{ffi::OsStrExt, fs::OpenOptionsExt},
    path::Path,
    time::Duration,
};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    error::{Error, Result},
    paths::{Paths, absolute, create_private_dir},
};

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct FileConfig {
    default_scope: Option<String>,
    server: ServerConfig,
    client: ClientConfig,
    embedding: Option<EmbeddingConfig>,
    retrieval: RetrievalConfig,
    policy: PolicyConfig,
    events: Option<crate::ops::feed::Retention>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct ServerConfig {
    read_only: Option<bool>,
    max_text_bytes: Option<usize>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct ClientConfig {
    socket: Option<std::path::PathBuf>,
    deadline_secs: Option<u64>,
    start_server: Option<bool>,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct EmbeddingConfig {
    pub preset: Option<String>,
    pub url: Option<String>,
    pub model: Option<String>,
    pub dims: Option<u32>,
    pub api_key_env: Option<String>,
    pub batch_size: Option<usize>,
    pub query_template: Option<String>,
    pub document_template: Option<String>,
    pub chunk_chars: Option<usize>,
    pub max_attempts: Option<u32>,
    pub circuit_failures: Option<u32>,
    pub circuit_cooldown_secs: Option<u64>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct RetrievalConfig {
    semantic_budget_ms: Option<u64>,
    near_duplicate_threshold: Option<f64>,
    recall_counts_as_use: Option<bool>,
    weights: Option<crate::retrieval::Weights>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct PolicyConfig {
    allowed_scopes: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Setting<T> {
    pub value: T,
    pub source: &'static str,
}

fn choose<T>(flag: Option<T>, env: Option<T>, file: Option<T>, fallback: T) -> Setting<T> {
    let (value, source) = if let Some(v) = flag {
        (v, "flag")
    } else if let Some(v) = env {
        (v, "env")
    } else if let Some(v) = file {
        (v, "file")
    } else {
        (fallback, "default")
    };
    Setting { value, source }
}

pub struct Config {
    pub paths: Paths,
    pub default_scope: Setting<String>,
    pub deadline: Setting<Duration>,
    pub start_server: Setting<bool>,
    pub read_only: Setting<bool>,
    pub max_text_bytes: Setting<usize>,
    pub recall_counts_as_use: Setting<bool>,
    pub retrieval_weights: Setting<crate::retrieval::Weights>,
    pub semantic_budget_ms: Setting<u64>,
    pub near_duplicate_threshold: Setting<f64>,
    pub event_retention: Setting<crate::ops::feed::Retention>,
    pub allowed_scopes: Setting<Option<Vec<String>>>,
    pub embedding: Option<EmbeddingConfig>,
    socket_source: &'static str,
    db_source: &'static str,
}

#[derive(Default)]
pub struct Overrides<'a> {
    pub db: Option<&'a Path>,
    pub config: Option<&'a Path>,
    pub socket: Option<&'a Path>,
    pub scope: Option<&'a str>,
    pub deadline: Option<Duration>,
    pub start_server: bool,
    pub read_only: bool,
    pub allowed_scopes: &'a [String],
}

impl Config {
    pub fn load(flags: Overrides<'_>) -> Result<Self> {
        let mut paths = Paths::resolve(flags.db, flags.config, flags.socket)?;
        let file = load_file(&paths.config)?;
        let socket_source = path_source(flags.socket, "MEMI_SOCKET", file.client.socket.as_deref());
        if socket_source == "file"
            && let Some(path) = file.client.socket
        {
            paths.socket = absolute(path)?;
        }
        paths.validate_socket()?;
        let default_scope = choose(
            flags.scope.map(ToOwned::to_owned),
            env_string("MEMI_SCOPE")?,
            file.default_scope,
            "global".into(),
        );
        let env_deadline = env_string("MEMI_DEADLINE")?
            .map(|v| {
                parse_duration(&v)
                    .map_err(|e| Error::config(format!("MEMI_DEADLINE: {}", e.message)))
            })
            .transpose()?;
        let deadline = choose(
            flags.deadline,
            env_deadline,
            file.client.deadline_secs.map(Duration::from_secs),
            Duration::from_secs(30),
        );
        if deadline.value.is_zero() {
            return Err(Error::config("deadline must be greater than zero"));
        }
        let start_server = choose(
            flags.start_server.then_some(true),
            env_bool("MEMI_START_SERVER")?,
            file.client.start_server,
            false,
        );
        let read_only = choose(
            flags.read_only.then_some(true),
            env_bool("MEMI_READ_ONLY")?,
            file.server.read_only,
            false,
        );
        let max_text_bytes = choose(
            None,
            None,
            file.server.max_text_bytes,
            crate::model::MAX_TEXT_BYTES,
        );
        if max_text_bytes.value == 0 {
            return Err(Error::config("server.max_text_bytes must be positive"));
        }
        let recall_counts_as_use = choose(None, None, file.retrieval.recall_counts_as_use, false);
        let semantic_budget_ms = choose(None, None, file.retrieval.semantic_budget_ms, 1500);
        if semantic_budget_ms.value == 0 {
            return Err(Error::config(
                "retrieval.semantic_budget_ms must be positive",
            ));
        }
        let near_duplicate_threshold =
            choose(None, None, file.retrieval.near_duplicate_threshold, 0.92);
        if !(-1.0..=1.0).contains(&near_duplicate_threshold.value) {
            return Err(Error::config(
                "retrieval.near_duplicate_threshold must be -1 to 1",
            ));
        }
        let retrieval_weights = choose(None, None, file.retrieval.weights, Default::default());
        retrieval_weights.value.validate()?;
        let event_retention = choose(None, None, file.events, Default::default());
        if event_retention.value.max_events == 0 {
            return Err(Error::config("events.max_events must be positive"));
        }
        let allowed_scopes = choose(
            (!flags.allowed_scopes.is_empty()).then(|| Some(flags.allowed_scopes.to_vec())),
            None,
            file.policy.allowed_scopes.map(Some),
            None,
        );
        for pattern in allowed_scopes.value.iter().flatten() {
            let scope = pattern.strip_suffix('*').unwrap_or(pattern);
            if pattern != "*" {
                crate::model::validate_scope(scope).map_err(|e| Error::config(e.message))?;
            }
        }
        Ok(Self {
            paths,
            default_scope,
            deadline,
            start_server,
            read_only,
            max_text_bytes,
            recall_counts_as_use,
            retrieval_weights,
            semantic_budget_ms,
            near_duplicate_threshold,
            event_retention,
            allowed_scopes,
            embedding: file.embedding,
            socket_source,
            db_source: path_source(flags.db, "MEMI_DB", None),
        })
    }

    pub fn show_client(&self) -> Value {
        json!({"default_scope": self.default_scope, "socket": {"value":self.paths.socket,"source":self.socket_source},
            "deadline_secs":{"value":self.deadline.value.as_secs_f64(),"source":self.deadline.source}, "start_server":self.start_server,
            "embedding":self.embedding_settings()})
    }

    pub fn show_server(&self) -> Value {
        json!({"default_scope":self.default_scope, "socket":{"value":self.paths.socket,"source":self.socket_source},
            "db":{"value":self.paths.db,"source":self.db_source}, "read_only":self.read_only, "max_text_bytes":self.max_text_bytes,
            "semantic_budget_ms":self.semantic_budget_ms, "near_duplicate_threshold":self.near_duplicate_threshold, "recall_counts_as_use": self.recall_counts_as_use, "weights":self.retrieval_weights, "allowed_scopes":self.allowed_scopes, "events":self.event_retention,
            "embedding":self.embedding_settings()})
    }

    fn embedding_settings(&self) -> Value {
        let Some(config) = &self.embedding else {
            return Value::Null;
        };
        let mut value = serde_json::to_value(config).expect("serializable configuration");
        let obj = value.as_object_mut().expect("configuration object");
        obj.retain(|_, v| !v.is_null());
        if let Some(url) = obj
            .get_mut("url")
            .and_then(|v| v.as_str().map(str::to_owned))
        {
            obj.insert("url".into(), json!(redacted_url(&url)));
        }
        if obj.contains_key("api_key_env") {
            obj.insert("api_key_env".into(), json!("[redacted]"));
        }
        for v in obj.values_mut() {
            *v = json!({"value":*v, "source":"file"});
        }
        value
    }
}

pub(crate) fn redacted_url(url: &str) -> String {
    let Ok(mut url) = reqwest::Url::parse(url) else {
        return "[redacted]".into();
    };
    let _ = url.set_password(None);
    let _ = url.set_username("");
    url.set_query(None);
    url.set_fragment(None);
    url.to_string()
}

fn path_source(flag: Option<&Path>, variable: &str, file: Option<&Path>) -> &'static str {
    if flag.is_some() {
        "flag"
    } else if env::var_os(variable).is_some_and(|v| !v.as_bytes().is_empty()) {
        "env"
    } else if file.is_some() {
        "file"
    } else {
        "default"
    }
}

fn load_file(path: &Path) -> Result<FileConfig> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(FileConfig::default()),
        Err(error) => {
            return Err(Error::config(format!(
                "cannot read {}: {error}",
                path.display()
            )));
        }
    };
    let file: FileConfig = toml::from_str(&text).map_err(|error| {
        let line = error.span().map_or(1, |s| {
            text.as_bytes()[..s.start.min(text.len())]
                .iter()
                .filter(|&&b| b == b'\n')
                .count()
                + 1
        });
        // TOML diagnostics can quote the offending line, which may contain secrets.
        Error::config(format!(
            "invalid TOML configuration in {} at line {line}",
            path.display()
        ))
    })?;
    if let Some(embedding) = &file.embedding {
        crate::embed::Settings::resolve(embedding)?;
    }
    Ok(file)
}

fn env_string(key: &str) -> Result<Option<String>> {
    match env::var(key) {
        Ok(value) => Ok(Some(value)),
        Err(env::VarError::NotPresent) => Ok(None),
        Err(env::VarError::NotUnicode(_)) => {
            Err(Error::config(format!("{key} is not valid UTF-8")))
        }
    }
}

fn env_bool(key: &str) -> Result<Option<bool>> {
    env_string(key)?
        .map(|value| match value.as_str() {
            "1" | "true" => Ok(true),
            "0" | "false" => Ok(false),
            _ => Err(Error::config(format!("{key} must be 1 or 0"))),
        })
        .transpose()
}

pub fn parse_duration(text: &str) -> Result<Duration> {
    text.parse::<u64>()
        .map(Duration::from_secs)
        .or_else(|_| humantime::parse_duration(text))
        .map_err(|_| Error::usage("expected a duration such as 2s, 5m or 90d"))
}

pub fn init(path: &Path, preset: &str, url: &str, force: bool) -> Result<Value> {
    let dims = crate::embed::Preset::named(preset)?.dims;
    let valid_url = reqwest::Url::parse(url)
        .is_ok_and(|url| matches!(url.scheme(), "http" | "https") && url.host().is_some());
    if !valid_url {
        return Err(Error::usage("embedding URL must be an HTTP(S) URL"));
    }
    let document = toml::to_string(&EmbeddingConfig {
        preset: Some(preset.into()),
        url: Some(url.into()),
        model: Some(preset.into()),
        dims,
        ..Default::default()
    })
    .map_err(|_| Error::config("cannot render starter configuration"))?;
    let parent = path
        .parent()
        .ok_or_else(|| Error::config("configuration needs a parent directory"))?;
    create_private_dir(parent)
        .map_err(|error| Error::config(format!("cannot create {}: {error}", parent.display())))?;
    let mut file = fs::OpenOptions::new()
        .write(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .create(force)
        .truncate(force)
        .create_new(!force)
        .open(path)
        .map_err(|error| Error::config(format!("cannot write {}: {error}", path.display())))?;
    writeln!(file, "# memi configuration\n# default_scope = \"global\"\n\n# Omit this section for keyword-only retrieval.\n[embedding]\n{document}")
        .map_err(|error| Error::config(format!("cannot write {}: {error}", path.display())))?;
    Ok(json!({"path":path}))
}
