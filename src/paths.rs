use std::{
    env,
    ffi::OsString,
    fs::{self, DirBuilder},
    io,
    os::unix::{ffi::OsStrExt, fs::DirBuilderExt},
    path::{Path, PathBuf},
};

use crate::error::{Error, Result};

#[derive(Debug, Clone)]
pub struct Paths {
    pub db: PathBuf,
    pub config: PathBuf,
    pub state: PathBuf,
    pub socket: PathBuf,
}

impl Paths {
    /// Resolve paths without creating files or directories or contacting the server.
    pub fn resolve(
        db: Option<&Path>,
        config: Option<&Path>,
        socket: Option<&Path>,
    ) -> Result<Self> {
        let get = |key| {
            env::var_os(key)
                .filter(|s| !s.is_empty())
                .map(PathBuf::from)
        };
        let (data, configuration, state, runtime) = if let Some(home) = get("MEMI_HOME") {
            (
                home.clone(),
                home.clone(),
                home.join("state"),
                home.join("run"),
            )
        } else {
            let home = || get("HOME").ok_or_else(|| Error::config("HOME is not set"));
            let xdg = |key, fallback| match get(key).filter(|path| path.is_absolute()) {
                Some(path) => Ok(path.join("memi")),
                None => home().map(|path| path.join(fallback).join("memi")),
            };
            let (data, configuration, state) = if cfg!(target_os = "macos") {
                let base = home()?.join("Library/Application Support/memi");
                (base.clone(), base.clone(), base.join("state"))
            } else {
                (
                    xdg("XDG_DATA_HOME", ".local/share")?,
                    xdg("XDG_CONFIG_HOME", ".config")?,
                    xdg("XDG_STATE_HOME", ".local/state")?,
                )
            };
            let runtime = get("XDG_RUNTIME_DIR")
                .filter(|path| path.is_absolute())
                .map_or_else(|| state.join("run"), |path| path.join("memi"));
            (data, configuration, state, runtime)
        };
        let resolve = |flag: Option<&Path>, variable, default| {
            absolute(
                flag.map(Path::to_owned)
                    .or_else(|| get(variable))
                    .unwrap_or(default),
            )
        };
        Ok(Self {
            db: resolve(db, "MEMI_DB", data.join("memi.db"))?,
            config: resolve(config, "MEMI_CONFIG", configuration.join("config.toml"))?,
            state: absolute(state)?,
            socket: resolve(socket, "MEMI_SOCKET", runtime.join("memi.sock"))?,
        })
    }

    pub fn validate_socket(&self) -> Result<()> {
        validate_socket_path(&self.socket)
    }

    pub fn socket_lock(&self) -> PathBuf {
        if self
            .socket
            .file_name()
            .is_some_and(|name| name == "memi.sock")
        {
            self.socket.with_file_name("memi.lock")
        } else {
            suffixed(&self.socket, ".lock")
        }
    }

    pub fn store_lock(&self) -> PathBuf {
        suffixed(&self.db, ".lock")
    }

    pub fn pid_hint(&self) -> PathBuf {
        if self
            .socket
            .file_name()
            .is_some_and(|name| name == "memi.sock")
        {
            self.socket.with_file_name("memi.pid")
        } else {
            suffixed(&self.socket, ".pid")
        }
    }
}

pub(crate) fn validate_socket_path(path: &Path) -> Result<()> {
    let limit = if cfg!(target_os = "macos") { 104 } else { 108 };
    let bytes = path.as_os_str().as_bytes();
    if bytes.len() >= limit || bytes.contains(&0) || path.file_name().is_none() {
        return Err(Error::config(format!(
            "invalid socket path {}: must be under {limit} bytes and name a file",
            path.display()
        )));
    }
    Ok(())
}

pub fn absolute(path: PathBuf) -> Result<PathBuf> {
    std::path::absolute(path)
        .map_err(|error| Error::config(format!("cannot resolve path: {error}")))
}

fn suffixed(path: &Path, suffix: &str) -> PathBuf {
    let mut name = OsString::from(path.as_os_str());
    name.push(suffix);
    name.into()
}

pub fn create_private_dir(path: &Path) -> io::Result<()> {
    // Existing directories (such as /tmp for an override) belong to the caller.
    DirBuilder::new().recursive(true).mode(0o700).create(path)
}

pub fn remove_socket(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::FileTypeExt;
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_socket() => fs::remove_file(path),
        Ok(_) => Err(io::Error::new(io::ErrorKind::AlreadyExists, "not a socket")),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}
