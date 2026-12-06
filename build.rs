use std::{
    env,
    path::Path,
    process::{Command, Stdio},
};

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
    if env::var_os("CARGO_FEATURE_UI").is_some() {
        build_ui();
    }
}

fn build_ui() {
    let ui = Path::new("web/ui");
    let dist = ui.join("dist");
    if !dist.is_dir() {
        println!("cargo:warning=Building embedded UI assets with npm ci and npm run build");
        for args in [
            &["ci", "--no-audit", "--no-fund"][..],
            &["run", "build"][..],
        ] {
            let command = format!("npm {}", args.join(" "));
            let status = Command::new("npm")
                .args(args)
                .current_dir(ui)
                .stdin(Stdio::null())
                .status()
                .unwrap_or_else(|error| panic!("could not run {command} in web/ui: {error}; install Node/npm, prebuild web/ui/dist, or disable the ui feature"));
            assert!(status.success(), "{command} in web/ui failed: {status}");
        }
        assert!(dist.is_dir(), "npm run build did not create web/ui/dist");
    } else {
        println!("cargo:warning=Using prebuilt memi UI assets");
    }
    println!("cargo:rerun-if-changed={}", dist.display());
}
