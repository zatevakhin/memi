use std::{env, path::Path, process::Command};

#[cfg(feature = "ui")]
#[path = "build_support/ui.rs"]
mod ui;

fn git(args: &[&str]) -> Option<String> {
    let output = Command::new("git").args(args).output().ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

fn main() {
    println!("cargo:rerun-if-env-changed=MEMI_BUILD_SHA");
    // Watch HEAD and its ref, including when .git points out of a worktree.
    if let Some(head) = git(&["rev-parse", "--git-path", "HEAD"]) {
        println!("cargo:rerun-if-changed={head}");
    }
    if let Some(reference) = git(&["symbolic-ref", "-q", "HEAD"])
        && let Some(path) = git(&["rev-parse", "--git-path", &reference])
        && Path::new(&path).exists()
    {
        println!("cargo:rerun-if-changed={path}");
    }
    let sha = env::var("MEMI_BUILD_SHA")
        .ok()
        .or_else(|| git(&["rev-parse", "--short=7", "HEAD"]))
        .unwrap_or_else(|| "unknown".into());
    println!("cargo:rustc-env=MEMI_BUILD_SHA={sha}");
    #[cfg(feature = "ui")]
    build_ui();
}

#[cfg(feature = "ui")]
fn build_ui() {
    println!("cargo:rerun-if-changed=build_support");
    println!("cargo:rerun-if-env-changed=MEMI_UI_DIST");
    let out_dir = std::path::PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR"));
    let ui_dir = Path::new("web/ui");
    let prebuilt = env::var_os("MEMI_UI_DIST")
        .filter(|value| !value.is_empty())
        .map(std::path::PathBuf::from);
    match &prebuilt {
        Some(dist) => println!("cargo:rerun-if-changed={}", dist.display()),
        None => {
            for input in ui::watched_inputs(ui_dir) {
                println!("cargo:rerun-if-changed={}", input.display());
            }
        }
    }
    match ui::stage(&out_dir, ui_dir, prebuilt.as_deref()) {
        Ok((target, built)) => {
            println!(
                "cargo:warning=memi UI from {}: gzipped {} files, {} -> {} bytes ({} bytes embedded)",
                built.source,
                built.summary.files,
                built.summary.before,
                built.summary.after,
                built.size
            );
            println!("cargo:rustc-env=MEMI_UI_EMBED_DIR={}", target.display());
        }
        Err(message) => {
            eprintln!("error: cannot build the memi UI: {message}");
            std::process::exit(1);
        }
    }
}
