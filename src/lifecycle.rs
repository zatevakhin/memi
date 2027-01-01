use std::{
    collections::VecDeque,
    fs::{self, File, OpenOptions},
    io::{self, BufRead, BufReader},
    os::unix::fs::OpenOptionsExt,
    path::Path,
    process::{Command, Stdio},
    time::Duration,
};

use fs2::FileExt;
use serde_json::{Value, json};
use tokio::time::{Instant, sleep};

use crate::{
    client,
    error::{Error, Result},
    paths::{Paths, create_private_dir},
    protocol,
    retrieval::Privacy,
};

pub async fn status(paths: &Paths, bound: Duration) -> Result<Value> {
    status_with_privacy(paths, bound, None).await
}

pub(crate) async fn status_with_privacy(
    paths: &Paths,
    bound: Duration,
    privacy: Option<Privacy>,
) -> Result<Value> {
    let params = privacy.map_or_else(|| json!({}), |privacy| json!({"privacy":privacy}));
    match client::call(&paths.socket, "server.status", params, bound, false, false).await {
        Ok(result) => Ok(result),
        Err(error) if error.code == "daemon_unavailable" => {
            Ok(json!({"state":"stopped","socket":paths.socket, "stale": stale_hints(paths)}))
        }
        Err(error) => Err(error),
    }
}

pub async fn start(paths: &Paths, options: &[String], bound: Duration) -> Result<Value> {
    start_with_tokens(paths, options, None, None, bound).await
}

pub(crate) async fn start_for_mcp(
    paths: &Paths,
    options: &[String],
    bound: Duration,
) -> Result<Value> {
    start_child(paths, options, None, None, true, bound).await
}

pub(crate) async fn start_with_tokens(
    paths: &Paths,
    options: &[String],
    mcp_token: Option<&str>,
    api_token: Option<&str>,
    bound: Duration,
) -> Result<Value> {
    start_child(paths, options, mcp_token, api_token, false, bound).await
}

async fn start_child(
    paths: &Paths,
    options: &[String],
    mcp_token: Option<&str>,
    api_token: Option<&str>,
    for_mcp: bool,
    bound: Duration,
) -> Result<Value> {
    let deadline = Instant::now()
        .checked_add(bound)
        .ok_or_else(|| Error::usage("timeout is too large"))?;
    let previous = status(paths, remaining(deadline)).await?;
    if previous["state"] != "stopped" {
        return Ok(json!({"outcome":"already_running","status":previous}));
    }
    create_private_dir(&paths.state).map_err(lifecycle_io)?;
    let log_path = paths.state.join("server.log");
    match fs::rename(&log_path, paths.state.join("server.log.1")) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(lifecycle_io(error)),
    }
    let log = OpenOptions::new()
        .append(true)
        .create_new(true)
        .mode(0o600)
        .open(&log_path)
        .map_err(lifecycle_io)?;
    let mut command = Command::new(std::env::current_exe().map_err(lifecycle_io)?);
    command
        .arg("serve")
        .args(options)
        .stdin(Stdio::null())
        .stdout(log.try_clone().map_err(lifecycle_io)?)
        .stderr(log);
    if for_mcp {
        // Enable the bridge for this launch without recording an explicit flag for restart.
        command.env("MEMI_MCP", "true");
    }
    // A flag token goes through the environment, never the child's command line.
    for (token, key, marker) in [
        (mcp_token, "MEMI_MCP_TOKEN", crate::config::TOKEN_FROM_FLAG),
        (
            api_token,
            "MEMI_API_TOKEN",
            crate::config::API_TOKEN_FROM_FLAG,
        ),
    ] {
        if let Some(token) = token {
            command.env(key, token).env(marker, "1");
        } else {
            command.env_remove(marker);
        }
    }
    // setsid only invokes a POSIX syscall in the child before exec.
    use std::os::unix::process::CommandExt;
    unsafe {
        command.pre_exec(|| {
            if libc::setsid() < 0 {
                Err(io::Error::last_os_error())
            } else {
                Ok(())
            }
        });
    }
    let mut child = command.spawn().map_err(lifecycle_io)?;
    loop {
        if let Some(exited) = child.try_wait().map_err(lifecycle_io)? {
            let lines = last_lines(&log_path);
            let child_error: Option<Error> = lines
                .iter()
                .rev()
                .filter_map(|line| serde_json::from_str::<Value>(line).ok())
                .find_map(|value| serde_json::from_value(value["error"].clone()).ok());
            let code = child_error
                .as_ref()
                .map_or("daemon_unavailable", |error| error.code.as_str());
            return Err(Error::new(
                code,
                format!(
                    "server exited before readiness ({exited}); see {}",
                    log_path.display()
                ),
            )
            .with_details(
                json!({"exit_status":exited.code(), "log":log_path, "last_lines":lines}),
            ));
        }
        if remaining(deadline).is_zero() {
            let _ = child.kill();
            let _ = child.wait();
            return Err(protocol::deadline_error().with_details(json!({"log":log_path})));
        }
        if let Ok(ready) = status(paths, remaining(deadline).min(Duration::from_millis(100))).await
            && ready["pid"] == child.id()
        {
            return Ok(json!({"outcome":"started","status":ready}));
        }
        sleep(remaining(deadline).min(Duration::from_millis(20))).await;
    }
}

pub async fn stop(paths: &Paths, bound: Duration) -> Result<Value> {
    let deadline = Instant::now()
        .checked_add(bound)
        .ok_or_else(|| Error::usage("timeout is too large"))?;
    let previous = status(paths, remaining(deadline)).await?;
    if previous["state"] == "stopped" {
        return Ok(json!({"outcome":"already_stopped","stale":previous["stale"]}));
    }
    let mut running = paths.clone();
    if let Some(db) = previous["store"]["path"].as_str() {
        running.db = db.into();
    }
    client::call(
        &paths.socket,
        "server.stop",
        json!({}),
        remaining(deadline),
        false,
        false,
    )
    .await?;
    loop {
        if unlocked(&running.socket_lock())? && unlocked(&running.store_lock())? {
            return Ok(json!({"outcome":"stopped"}));
        }
        if remaining(deadline).is_zero() {
            return Err(protocol::deadline_error());
        }
        sleep(remaining(deadline).min(Duration::from_millis(20))).await;
    }
}

fn unlocked(path: &Path) -> Result<bool> {
    let lock = match OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)
    {
        Ok(lock) => lock,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(true),
        Err(error) => return Err(lifecycle_io(error)),
    };
    match FileExt::try_lock_exclusive(&lock) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::WouldBlock => Ok(false),
        Err(error) => Err(lifecycle_io(error)),
    }
}

fn stale_hints(paths: &Paths) -> Value {
    let has_file = |path: &Path| fs::symlink_metadata(path).is_ok();
    json!({"socket": has_file(&paths.socket), "pid_file": has_file(&paths.pid_hint())})
}

fn last_lines(path: &Path) -> VecDeque<String> {
    let mut lines = VecDeque::new();
    if let Ok(log) = File::open(path) {
        for line in BufReader::new(log)
            .lines()
            .map_while(std::result::Result::ok)
        {
            if lines.len() == 20 {
                lines.pop_front();
            }
            lines.push_back(line);
        }
    }
    lines
}

fn lifecycle_io(error: io::Error) -> Error {
    Error::new("daemon_unavailable", format!("server lifecycle: {error}"))
}

fn remaining(deadline: Instant) -> Duration {
    deadline.saturating_duration_since(Instant::now())
}
