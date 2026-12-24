use std::{env, path::PathBuf, process::Command};

#[path = "build_support/version.rs"]
mod version;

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

fn git_head() -> Option<String> {
    // The per-worktree HEAD reflog changes when HEAD moves, even with packed refs.
    if let Some(path) = git(&["rev-parse", "--git-path", "logs/HEAD"])
        && std::path::Path::new(&path).is_file()
    {
        println!("cargo:rerun-if-changed={path}");
    }
    git(&["rev-parse", "HEAD"])
}

fn main() {
    println!("cargo:rerun-if-env-changed=MEMI_BUILD_SHA");
    let manifest_dir =
        PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let vcs_info = manifest_dir.join(version::VCS_INFO);
    let packaged = vcs_info.exists();
    if packaged {
        println!("cargo:rerun-if-changed={}", vcs_info.display());
    }
    let sha = version::build_sha(
        &manifest_dir,
        env::var("MEMI_BUILD_SHA").ok().as_deref(),
        git_head,
    );
    println!("cargo:rustc-env=MEMI_BUILD_SHA={sha}");
    #[cfg(feature = "ui")]
    build_ui(packaged);
}

#[cfg(feature = "ui")]
fn build_ui(packaged: bool) {
    use std::path::Path;

    println!("cargo:rerun-if-changed=build_support");
    println!("cargo:rerun-if-env-changed=MEMI_UI_DIST");
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR"));
    let ui_dir = Path::new("web/ui");
    let override_dist = env::var_os("MEMI_UI_DIST")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from);
    let source = if override_dist.is_some() {
        "MEMI_UI_DIST"
    } else {
        "crate assets"
    };
    let prebuilt = override_dist.or_else(|| packaged.then(|| ui_dir.join("dist")));
    match &prebuilt {
        Some(dist) => println!("cargo:rerun-if-changed={}", dist.display()),
        None => {
            for input in ui::watched_inputs(ui_dir) {
                println!("cargo:rerun-if-changed={}", input.display());
            }
        }
    }
    match ui::stage(
        &out_dir,
        ui_dir,
        prebuilt.as_deref().map(|dist| (dist, source)),
    ) {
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
