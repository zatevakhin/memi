use std::{
    env, fs,
    io::{self, Write},
    net::Ipv6Addr,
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

/// Set to `1` by `server start` and `server restart` in the detached server's environment when
/// `MEMI_MCP_TOKEN` carries a token given with `--mcp-token`.
pub(crate) const TOKEN_FROM_FLAG: &str = "MEMI_MCP_TOKEN_FROM_FLAG";
pub(crate) const API_TOKEN_FROM_FLAG: &str = "MEMI_API_TOKEN_FROM_FLAG";

/// The default port of the shared HTTP listener.
pub const DEFAULT_HTTP_PORT: u16 = 3040;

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
    mcp: McpConfig,
    lua: LuaConfig,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct LuaConfig {
    enabled: Option<bool>,
    max_rows: Option<u32>,
    max_answer_bytes: Option<u32>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct McpConfig {
    output_schema: Option<bool>,
    profiles: crate::mcp::Profiles,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct ServerConfig {
    read_only: Option<bool>,
    max_text_bytes: Option<usize>,
    http: Option<bool>,
    http_host: Option<String>,
    http_port: Option<u16>,
    mcp: Option<bool>,
    api: Option<bool>,
    ui: Option<bool>,
    ui_hosts: Option<Vec<String>>,
    mcp_token: Option<String>,
    api_token: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct ClientConfig {
    socket: Option<std::path::PathBuf>,
    url: Option<String>,
    token: Option<String>,
    deadline_secs: Option<u64>,
    start_server: Option<bool>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct EmbeddingConfig {
    #[doc(hidden)]
    #[serde(skip_serializing)]
    pub preset: Option<toml::Value>,
    pub provider: Option<String>,
    pub file: Option<String>,
    pub device: Option<String>,
    pub auto_download: Option<bool>,
    pub idle_timeout: Option<String>,
    pub cpu_threads: Option<usize>,
    pub max_tokens: Option<usize>,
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

pub(crate) const DEFAULT_LOCAL_MODEL: &str = "ggml-org/embeddinggemma-2-GGUF";
pub(crate) const DEFAULT_LOCAL_FILE: &str = "embeddinggemma-2-Q8_0.gguf";
const PRESET_MIGRATION: &str =
    "Keep a custom HTTP model alias and set explicit templates for its previous prompts.";

pub(crate) fn preset_flag_migration(preset: &str) -> String {
    let model = match preset {
        "embeddinggemma-2" | "embeddinggemma" | "nomic-embed-text" | "qwen3-embedding"
        | "plain" => preset,
        _ => "<model>",
    };
    format!("--preset was removed; use --model {model}. {PRESET_MIGRATION}")
}

impl EmbeddingConfig {
    pub(crate) fn is_local(&self) -> bool {
        self.provider.as_deref() == Some("local")
    }

    pub(crate) fn model_name(&self) -> Option<&str> {
        self.model
            .as_deref()
            .or_else(|| self.is_local().then_some(DEFAULT_LOCAL_MODEL))
    }

    #[cfg(feature = "llama")]
    pub(crate) fn file_name(&self) -> &str {
        self.file.as_deref().unwrap_or(DEFAULT_LOCAL_FILE)
    }

    fn validate(&self) -> Result<()> {
        if self.preset.is_some() {
            return Err(Error::config(format!(
                "[embedding] preset was removed; use embedding.model. {PRESET_MIGRATION}"
            )));
        }
        if !matches!(self.provider.as_deref(), None | Some("http" | "local")) {
            return Err(Error::config("embedding.provider must be http or local"));
        }
        if self.is_local() {
            for (field, present) in [
                ("url", self.url.is_some()),
                ("api_key_env", self.api_key_env.is_some()),
            ] {
                if present {
                    return Err(Error::config(format!(
                        "embedding.{field} is not allowed with local"
                    )));
                }
            }
            match (&self.model, &self.file) {
                (Some(_), None) => {
                    return Err(Error::config(
                        "embedding.model requires embedding.file with the exact .gguf filename",
                    ));
                }
                (None, Some(_)) => {
                    return Err(Error::config(
                        "embedding.file requires embedding.model with the Hugging Face repository ID",
                    ));
                }
                _ => {}
            }
            if self
                .model_name()
                .is_some_and(|repo| !safe_asset_path(repo) || repo.split('/').count() != 2)
            {
                return Err(Error::config(
                    "embedding.model must be a Hugging Face repository ID (owner/repo)",
                ));
            }
            if self
                .file
                .as_deref()
                .is_some_and(|file| !safe_asset_path(file) || !file.ends_with(".gguf"))
            {
                return Err(Error::config(
                    "embedding.file must be a repository-relative .gguf filename",
                ));
            }
            if !matches!(self.device.as_deref(), None | Some("auto" | "cpu")) {
                return Err(Error::config("embedding.device must be auto or cpu"));
            }
            if self
                .idle_timeout
                .as_deref()
                .is_some_and(|value| value != "0" && humantime::parse_duration(value).is_err())
            {
                return Err(Error::config(
                    "embedding.idle_timeout must be a nonnegative duration",
                ));
            }
            for (field, value) in [
                ("cpu_threads", self.cpu_threads),
                ("max_tokens", self.max_tokens),
            ] {
                if value == Some(0) {
                    return Err(Error::config(format!("embedding.{field} must be positive")));
                }
            }
        } else {
            for (field, present) in [
                ("file", self.file.is_some()),
                ("device", self.device.is_some()),
                ("auto_download", self.auto_download.is_some()),
                ("idle_timeout", self.idle_timeout.is_some()),
                ("cpu_threads", self.cpu_threads.is_some()),
                ("max_tokens", self.max_tokens.is_some()),
            ] {
                if present {
                    return Err(Error::config(format!(
                        "embedding.{field} requires provider local"
                    )));
                }
            }
        }
        crate::embed::Settings::resolve(self)?;
        Ok(())
    }
}

pub(crate) fn safe_asset_path(path: &str) -> bool {
    path.split('/').all(|segment| {
        !matches!(segment, "" | "." | "..")
            && segment
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-' | b'_'))
    })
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
    pub(crate) config_file_exists: bool,
    pub default_scope: Setting<String>,
    pub deadline: Setting<Duration>,
    pub start_server: Setting<bool>,
    pub(crate) url: Setting<Option<String>>,
    pub(crate) token: Setting<Option<String>>,
    pub read_only: Setting<bool>,
    pub max_text_bytes: Setting<usize>,
    pub recall_counts_as_use: Setting<bool>,
    pub retrieval_weights: Setting<crate::retrieval::Weights>,
    pub semantic_budget_ms: Setting<u64>,
    pub near_duplicate_threshold: Setting<f64>,
    pub event_retention: Setting<crate::ops::feed::Retention>,
    pub allowed_scopes: Setting<Option<Vec<String>>>,
    pub embedding: Option<EmbeddingConfig>,
    embedding_sources: std::collections::BTreeMap<&'static str, &'static str>,
    pub(crate) http: Setting<bool>,
    pub(crate) http_host: Setting<String>,
    pub(crate) http_port: Setting<u16>,
    pub(crate) mcp: Setting<bool>,
    pub(crate) api: Setting<bool>,
    pub(crate) ui: Setting<bool>,
    pub(crate) ui_hosts: Setting<Vec<String>>,
    pub(crate) lua_enabled: Setting<bool>,
    pub(crate) lua_max_rows: Setting<u32>,
    pub(crate) lua_max_answer_bytes: Setting<u32>,
    pub(crate) mcp_token: Setting<Option<String>>,
    pub(crate) api_token: Setting<Option<String>>,
    pub(crate) mcp_output_schema: Setting<bool>,
    pub(crate) mcp_profiles: crate::mcp::Profiles,
    socket_source: &'static str,
    db_source: &'static str,
}

#[derive(Default)]
pub struct Overrides<'a> {
    pub db: Option<&'a Path>,
    pub config: Option<&'a Path>,
    pub socket: Option<&'a Path>,
    pub url: Option<&'a str>,
    pub token: Option<&'a str>,
    pub scope: Option<&'a str>,
    pub deadline: Option<Duration>,
    pub start_server: bool,
    pub read_only: bool,
    pub allowed_scopes: &'a [String],
    pub http: Option<bool>,
    pub http_host: Option<&'a str>,
    pub http_port: Option<u16>,
    pub mcp: Option<bool>,
    pub api: Option<bool>,
    pub ui: Option<bool>,
    pub mcp_token: Option<&'a str>,
    pub api_token: Option<&'a str>,
}

pub(crate) struct LifecycleTarget {
    pub paths: Paths,
    pub url: Setting<Option<String>>,
    pub deadline: Setting<Duration>,
    socket_source: &'static str,
}

impl LifecycleTarget {
    pub(crate) fn load_local(flags: Overrides<'_>, action: &str) -> Result<(Paths, Duration)> {
        if let Some(url) = flags.url {
            return Err(remote_lifecycle_error(action, "--url", Some(url)));
        }
        if let Some(url) = env::var_os("MEMI_URL") {
            return Err(remote_lifecycle_error(action, "MEMI_URL", url.to_str()));
        }

        let paths = Paths::resolve(flags.db, flags.config, flags.socket)?;
        let file = read_file(&paths.config);
        if let Ok(Some(file)) = &file
            && let Some(url) = &file.client.url
        {
            return Err(remote_lifecycle_error(action, "[client] url", Some(url)));
        }

        let load = || {
            let file = file?;
            if action == "restart" {
                // Retained flags may override server settings once we find the old server.
                let mut file = file.unwrap_or_default();
                let target = Self::from_file(&flags, paths.clone(), &mut file.client)?;
                Ok((target.paths, target.deadline.value))
            } else {
                let config = Config::from_file(&flags, paths.clone(), file)?;
                Ok((config.paths, config.deadline.value))
            }
        };
        match load() {
            // Let the child report local config errors with its exit status and log.
            Err(_) if action == "start" => Ok((paths, Duration::ZERO)),
            result => result,
        }
    }

    fn from_file(flags: &Overrides<'_>, mut paths: Paths, file: &mut ClientConfig) -> Result<Self> {
        let socket_source = path_source(flags.socket, "MEMI_SOCKET", file.socket.as_deref());
        if socket_source == "file"
            && let Some(path) = file.socket.take()
        {
            paths.socket = absolute(path)?;
        }
        let url = optional_string(flags.url, "MEMI_URL", file.url.take(), None)?;
        if let Some(url) = &url.value {
            crate::client::api_url(url)?;
        } else {
            paths.validate_socket()?;
        }
        let env_deadline = env_string("MEMI_DEADLINE")?
            .map(|v| {
                parse_duration(&v)
                    .map_err(|e| Error::config(format!("MEMI_DEADLINE: {}", e.message)))
            })
            .transpose()?;
        let deadline = choose(
            flags.deadline,
            env_deadline,
            file.deadline_secs.map(Duration::from_secs),
            Duration::from_secs(30),
        );
        if deadline.value.is_zero() {
            return Err(Error::config("deadline must be greater than zero"));
        }
        Ok(Self {
            paths,
            socket_source,
            url,
            deadline,
        })
    }
}

impl Config {
    pub fn load(flags: Overrides<'_>) -> Result<Self> {
        let paths = Paths::resolve(flags.db, flags.config, flags.socket)?;
        let file = read_file(&paths.config)?;
        Self::from_file(&flags, paths, file)
    }

    fn from_file(flags: &Overrides<'_>, paths: Paths, file: Option<FileConfig>) -> Result<Self> {
        let config_file_exists = file.is_some();
        let mut file = file.unwrap_or_default();
        let (embedding, embedding_sources) = embedding_with_env(file.embedding.take())?;
        let LifecycleTarget {
            paths,
            socket_source,
            url,
            deadline,
        } = LifecycleTarget::from_file(flags, paths, &mut file.client)?;
        let token = optional_string(flags.token, "MEMI_TOKEN", file.client.token, None)?;
        let default_scope = choose(
            flags.scope.map(ToOwned::to_owned),
            env_string("MEMI_SCOPE")?,
            file.default_scope,
            "global".into(),
        );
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
        let semantic_budget_ms = choose(None, None, file.retrieval.semantic_budget_ms, 3000);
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
            crate::model::validate_scope_pattern(pattern).map_err(|e| Error::config(e.message))?;
        }
        let switch = |flag: Option<bool>, key: &str, file: Option<bool>, fallback: bool| {
            Ok::<_, Error>(choose(
                flag,
                if flag.is_none() { env_bool(key)? } else { None },
                file,
                fallback,
            ))
        };
        let http = switch(flags.http, "MEMI_HTTP", file.server.http, true)?;
        let mcp = switch(flags.mcp, "MEMI_MCP", file.server.mcp, true)?;
        let api = switch(flags.api, "MEMI_API", file.server.api, true)?;
        let ui = switch(flags.ui, "MEMI_UI", file.server.ui, false)?;
        if ui.value && !http.value {
            return Err(Error::config(
                "the UI needs the HTTP listener; turn on server.http (MEMI_HTTP, --http) or turn off server.ui",
            ));
        }
        let http_host = choose(
            flags.http_host.map(str::to_owned),
            if flags.http_host.is_none() {
                env_string("MEMI_HTTP_HOST")?
            } else {
                None
            },
            file.server.http_host,
            "127.0.0.1".into(),
        );
        let http_port = choose(
            flags.http_port,
            env_port("MEMI_HTTP_PORT", flags.http_port)?,
            file.server.http_port,
            DEFAULT_HTTP_PORT,
        );
        let mcp_token = optional_string(
            flags.mcp_token,
            "MEMI_MCP_TOKEN",
            file.server.mcp_token,
            Some(TOKEN_FROM_FLAG),
        )?;
        let api_token = optional_string(
            flags.api_token,
            "MEMI_API_TOKEN",
            file.server.api_token,
            Some(API_TOKEN_FROM_FLAG),
        )?;
        crate::ops::lua::validate_max_answer_bytes(file.lua.max_answer_bytes)
            .map_err(|error| Error::new("invalid_config", format!("[lua] {}", error.message)))?;
        let lua_max_answer_bytes = choose(None, None, file.lua.max_answer_bytes, 128 * 1024);
        let lua_max_rows = choose(None, None, file.lua.max_rows, 10_000);
        if lua_max_rows.value == 0 {
            return Err(Error::new(
                "invalid_config",
                "[lua] max_rows must be positive",
            ));
        }
        Ok(Self {
            paths,
            config_file_exists,
            http,
            http_host,
            http_port,
            mcp,
            api,
            ui,
            ui_hosts: choose(None, None, file.server.ui_hosts, Vec::new()),
            lua_enabled: choose(None, None, file.lua.enabled, false),
            lua_max_rows,
            lua_max_answer_bytes,
            mcp_token,
            api_token,
            url,
            token,
            mcp_output_schema: choose(None, None, file.mcp.output_schema, false),
            mcp_profiles: file.mcp.profiles,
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
            embedding,
            embedding_sources,
            socket_source,
            db_source: path_source(flags.db, "MEMI_DB", None),
        })
    }

    pub fn show_client(&self) -> Value {
        json!({"default_scope": self.default_scope, "socket": {"value":self.paths.socket,"source":self.socket_source},
            "deadline_secs":{"value":self.deadline.value.as_secs_f64(),"source":self.deadline.source}, "start_server":self.start_server,
            "url":self.url, "token":token_presence(&self.token), "embedding":self.embedding_settings()})
    }

    pub fn show_server(&self) -> Value {
        json!({"default_scope":self.default_scope, "socket":{"value":self.paths.socket,"source":self.socket_source},
            "db":{"value":self.paths.db,"source":self.db_source}, "read_only":self.read_only, "max_text_bytes":self.max_text_bytes,
            "semantic_budget_ms":self.semantic_budget_ms, "near_duplicate_threshold":self.near_duplicate_threshold, "recall_counts_as_use": self.recall_counts_as_use, "weights":self.retrieval_weights, "allowed_scopes":self.allowed_scopes, "events":self.event_retention,
            "embedding":self.embedding_settings(), "http":self.http, "http_host":self.http_host, "http_port":self.http_port,
            "mcp":self.mcp, "api":self.api, "ui":self.ui, "ui_hosts":self.ui_hosts, "lua":{"enabled":self.lua_enabled,"max_rows":self.lua_max_rows,"max_answer_bytes":self.lua_max_answer_bytes},
            "mcp_token":token_presence(&self.mcp_token), "api_token":token_presence(&self.api_token),
            "mcp_output_schema":self.mcp_output_schema})
    }

    /// The address to bind, if the HTTP listener is on and serves at least one path.
    pub(crate) fn http_address(&self) -> Option<(&str, u16)> {
        (self.http.value && (self.mcp.value || self.api.value || self.ui.value))
            .then_some((self.http_host.value.as_str(), self.http_port.value))
    }

    fn embedding_settings(&self) -> Value {
        let Some(config) = &self.embedding else {
            return json!({"provider": {"value": "disabled", "source": "default"}});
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
        for (key, v) in obj.iter_mut() {
            let source = self
                .embedding_sources
                .get(key.as_str())
                .copied()
                .unwrap_or("file");
            *v = json!({"value":*v, "source":source});
        }
        let mut default = |key: &str, value: Value| {
            obj.entry(key.to_owned())
                .or_insert_with(|| json!({"value": value, "source": "default"}));
        };
        if config.is_local() {
            default("model", json!(DEFAULT_LOCAL_MODEL));
            default("file", json!(DEFAULT_LOCAL_FILE));
            default("device", json!("auto"));
            default("auto_download", json!(true));
            default("idle_timeout", json!("10m"));
        } else {
            default("provider", json!("http"));
        }
        value
    }
}

/// Apply overrides before validating the effective embedding configuration.
fn embedding_with_env(
    mut embedding: Option<EmbeddingConfig>,
) -> Result<(
    Option<EmbeddingConfig>,
    std::collections::BTreeMap<&'static str, &'static str>,
)> {
    if env_string("MEMI_EMBEDDING_PRESET")?.is_some() {
        return Err(Error::config(format!(
            "MEMI_EMBEDDING_PRESET was removed; use MEMI_EMBEDDING_MODEL. {PRESET_MIGRATION}"
        )));
    }
    let mut sources = std::collections::BTreeMap::new();
    let mut set =
        |key: &'static str, apply: &mut dyn FnMut(&mut EmbeddingConfig, String) -> Result<()>| {
            let variable = format!("MEMI_EMBEDDING_{}", key.to_ascii_uppercase());
            if let Some(value) = env_string(&variable)?.filter(|value| !value.is_empty()) {
                apply(embedding.get_or_insert_with(Default::default), value)?;
                sources.insert(key, "env");
            }
            Ok::<_, Error>(())
        };
    set("provider", &mut |config, value| {
        config.provider = Some(value);
        Ok(())
    })?;
    set("url", &mut |config, value| {
        config.url = Some(value);
        Ok(())
    })?;
    set("model", &mut |config, value| {
        config.model = Some(value);
        Ok(())
    })?;
    set("dims", &mut |config, value| {
        config.dims = Some(
            value
                .parse()
                .map_err(|_| Error::config("MEMI_EMBEDDING_DIMS must be a positive integer"))?,
        );
        Ok(())
    })?;
    if let Some(config) = &mut embedding {
        if let Some(value) =
            env_string("MEMI_EMBEDDING_API_KEY_ENV")?.filter(|value| !value.is_empty())
        {
            config.api_key_env = Some(value);
            sources.insert("api_key_env", "env");
        }
        config.validate()?;
    }
    Ok((embedding, sources))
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

fn remote_lifecycle_error(action: &str, source: &str, url: Option<&str>) -> Error {
    let address = url.and_then(lifecycle_address);
    let address = address
        .as_deref()
        .unwrap_or("a remote URL (address unavailable)");
    let valid = url.is_some_and(|url| crate::client::api_url(url).is_ok());
    let routing = if valid {
        "Ordinary client commands go to that address."
    } else {
        "Ordinary client commands use the configured URL, but it is invalid."
    };
    let clear = match source {
        "--url" => "omit `--url`, unset `MEMI_URL` if set, and remove `[client] url` if set",
        "MEMI_URL" => "unset `MEMI_URL` and remove `[client] url` if set",
        _ => "remove `[client] url` from the settings file",
    };
    let message = format!(
        "server {action} requires a local socket: {source} selected {address}. {routing} \
         Run lifecycle commands on the server machine. To run `memi server start` locally, {clear}."
    );
    if valid || (action == "start" && source != "[client] url") {
        Error::usage(message)
    } else {
        Error::config(message)
    }
}

fn lifecycle_address(raw: &str) -> Option<String> {
    // URL recovery can promote a path to the host or mistake the start of
    // malformed credentials for a host. Don't display ambiguous authorities.
    let (_, suffix) = raw.split_once(':')?;
    let rest = suffix.strip_prefix("//")?;
    let authority = rest.split(['/', '?', '#', '\\']).next()?;
    if authority.is_empty()
        || authority.chars().any(char::is_control)
        || (rest.contains('@') && !authority.contains('@'))
    {
        return None;
    }
    let url = reqwest::Url::parse(raw).ok()?;
    let (other_scheme, default_port) = match url.scheme() {
        "http" => ("https", 80),
        "https" => ("http", 443),
        _ => return None,
    };
    let host = url.host_str()?;
    // The URL parser drops an explicit default port. Parse with the other HTTP
    // scheme to recover it without extracting any part of the authority by hand.
    let port = url.port().or_else(|| {
        reqwest::Url::parse(&format!("{other_scheme}:{suffix}"))
            .ok()?
            .port()
            .filter(|&port| port == default_port)
    });
    let mut address = format!("{}://{host}", url.scheme());
    if let Some(port) = port {
        address.push_str(&format!(":{port}"));
    }
    Some(address)
}

fn read_file(path: &Path) -> Result<Option<FileConfig>> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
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
    if let Some(hosts) = &file.server.ui_hosts
        && hosts.iter().any(|host| bare_host(host).is_none())
    {
        return Err(Error::config(
            "server.ui_hosts must contain only host names or IP addresses without a scheme or port",
        ));
    }
    Ok(Some(file))
}

/// Validates a host without a port, removing optional IPv6 brackets.
pub(crate) fn bare_host(host: &str) -> Option<&str> {
    if host.contains(':') {
        let address = host
            .strip_prefix('[')
            .and_then(|host| host.strip_suffix(']'))
            .unwrap_or(host);
        return address.parse::<Ipv6Addr>().ok().map(|_| address);
    }
    let name = host.strip_suffix('.').unwrap_or(host);
    (name.len() <= 253
        && name.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        }))
    .then_some(host)
}

fn env_port(key: &str, flag: Option<u16>) -> Result<Option<u16>> {
    if flag.is_some() {
        return Ok(None);
    }
    env_string(key)?
        .map(|value| {
            value
                .parse()
                .map_err(|_| Error::config(format!("{key} must be a port number")))
        })
        .transpose()
}

/// The profile of `memi mcp`: `--profile`, then `MEMI_MCP_PROFILE`, then `default`.
pub(crate) fn mcp_profile(flag: Option<&str>) -> Result<String> {
    if let Some(profile) = flag {
        return Ok(profile.to_owned());
    }
    Ok(env_string("MEMI_MCP_PROFILE")?
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "default".to_owned()))
}

fn optional_string(
    flag: Option<&str>,
    key: &str,
    file: Option<String>,
    flag_marker: Option<&str>,
) -> Result<Setting<Option<String>>> {
    let (flag, env) = if let Some(flag) = flag {
        (Some(flag.to_owned()), None)
    } else {
        let value = env_string(key)?;
        // Detached servers receive flag tokens via the environment, not their argv.
        if flag_marker.is_some_and(|key| env::var_os(key).is_some_and(|v| v == "1")) {
            (value, None)
        } else {
            (None, value)
        }
    };
    Ok(choose(flag.map(Some), env.map(Some), file.map(Some), None))
}

fn token_presence(token: &Setting<Option<String>>) -> Value {
    json!({"value":token.value.is_some(), "source":token.source})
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
            _ => Err(Error::config(format!("{key} must be true, false, 1 or 0"))),
        })
        .transpose()
}

pub fn parse_duration(text: &str) -> Result<Duration> {
    text.parse::<u64>()
        .map(Duration::from_secs)
        .or_else(|_| humantime::parse_duration(text))
        .map_err(|_| Error::usage("expected a duration such as 2s, 5m or 90d"))
}

pub fn init(
    path: &Path,
    provider: Option<&str>,
    model: Option<&str>,
    url: Option<&str>,
    force: bool,
) -> Result<Value> {
    let embedding = if provider.is_some() || model.is_some() || url.is_some() {
        let settings = EmbeddingConfig {
            provider: provider.map(str::to_owned),
            model: model.map(str::to_owned),
            url: url.map(str::to_owned),
            ..Default::default()
        };
        settings.validate()?;
        let document = toml::to_string(&settings)
            .map_err(|_| Error::config("cannot render starter configuration"))?;
        format!("[embedding]\n{document}")
    } else {
        "# [embedding]\n# provider = \"http\"\n# model = \"embeddinggemma-2\"\n# url = \"http://127.0.0.1:8091/v1\"\n".to_owned()
    };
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
    writeln!(file, "# memi configuration\n# default_scope = \"global\"\n\n# Omit this section for keyword-only retrieval.\n{embedding}")
        .map_err(|error| Error::config(format!("cannot write {}: {error}", path.display())))?;
    Ok(json!({"path":path}))
}
