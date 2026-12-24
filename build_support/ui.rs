//! Build-time staging of the web UI: build or copy it, gzip what compresses, publish atomically.
//!
//! Included from `build.rs` and also compiled as the `ui_build_support` test target.
#![allow(dead_code)]

use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use flate2::{Compression, GzBuilder};

/// Extensions worth compressing.
pub const COMPRESSIBLE: &[&str] = &[
    "js", "mjs", "css", "html", "json", "svg", "map", "txt", "wasm",
];
/// Smaller files are left as they are.
pub const MIN_GZIP_BYTES: u64 = 1024;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub files: usize,
    pub before: u64,
    pub after: u64,
}

pub fn is_compressible(path: &Path, len: u64) -> bool {
    len >= MIN_GZIP_BYTES
        && path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| COMPRESSIBLE.contains(&extension))
}

/// Reproducible gzip: best compression, modification time 0, no file name.
pub fn gzip(data: &[u8]) -> io::Result<Vec<u8>> {
    let mut encoder = GzBuilder::new()
        .mtime(0)
        .write(Vec::new(), Compression::best());
    encoder.write_all(data)?;
    encoder.finish()
}

fn walk(dir: &Path, files: &mut Vec<PathBuf>) -> io::Result<()> {
    let mut entries = fs::read_dir(dir)?.collect::<io::Result<Vec<_>>>()?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            walk(&path, files)?;
        } else {
            files.push(path);
        }
    }
    Ok(())
}

/// Replace each compressible file with `<name>.gz` when that is smaller. Returns the totals over
/// the replaced files.
pub fn compress_tree(dir: &Path) -> io::Result<Summary> {
    let mut files = Vec::new();
    walk(dir, &mut files)?;
    let mut summary = Summary::default();
    for path in files {
        let data = fs::read(&path)?;
        if !is_compressible(&path, data.len() as u64) {
            continue;
        }
        let packed = gzip(&data)?;
        if packed.len() >= data.len() {
            continue;
        }
        let mut name = path.clone().into_os_string();
        name.push(".gz");
        fs::write(&name, &packed)?;
        fs::remove_file(&path)?;
        summary.files += 1;
        summary.before += data.len() as u64;
        summary.after += packed.len() as u64;
    }
    Ok(summary)
}

/// Total size of all files below `dir`.
pub fn tree_size(dir: &Path) -> io::Result<u64> {
    let mut files = Vec::new();
    walk(dir, &mut files)?;
    files
        .iter()
        .try_fold(0, |total, path| Ok(total + fs::metadata(path)?.len()))
}

pub fn copy_tree(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

/// Copy a prebuilt UI directory into `staging`; it must contain `index.html`.
pub fn stage_prebuilt(dist: &Path, staging: &Path, source: &str) -> Result<(), String> {
    if !dist.join("index.html").is_file() {
        return Err(format!(
            "{source} ({}) must be a directory containing index.html",
            dist.display()
        ));
    }
    copy_tree(dist, staging).map_err(|error| format!("cannot copy {}: {error}", dist.display()))
}

/// Replace `target` with `staging` (a rename within one directory tree).
pub fn publish(staging: &Path, target: &Path) -> io::Result<()> {
    if target.exists() {
        fs::remove_dir_all(target)?;
    }
    fs::rename(staging, target)
}

/// The UI inputs that exist below `ui`, for `rerun-if-changed`. Never build outputs or
/// installed packages.
pub fn watched_inputs(ui: &Path) -> Vec<PathBuf> {
    let mut inputs = Vec::new();
    for name in ["src", "static", "package.json", "package-lock.json"] {
        inputs.push(ui.join(name));
    }
    if let Ok(entries) = fs::read_dir(ui) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let config = name.starts_with("vite.config.");
            let tsconfig = name.starts_with("tsconfig") && name.ends_with(".json");
            if config || tsconfig {
                inputs.push(entry.path());
            }
        }
    }
    inputs.retain(|path| path.exists());
    inputs.sort();
    inputs.dedup();
    inputs
}

/// Where a successful `npm ci` records the lock file it installed.
pub fn install_stamp(ui: &Path) -> PathBuf {
    ui.join("node_modules").join(".memi-package-lock.json")
}

/// `npm ci` is needed when dependencies were never installed here or the lock file changed since.
pub fn npm_ci_needed(ui: &Path) -> bool {
    if !ui.join("node_modules").is_dir() {
        return true;
    }
    match (
        fs::read(ui.join("package-lock.json")),
        fs::read(install_stamp(ui)),
    ) {
        (Ok(lock), Ok(stamp)) => lock != stamp,
        _ => true,
    }
}

/// `out_dir` is where `npm run build` writes; web/ui/vite.config.ts reads the variable.
fn npm(ui: &Path, args: &[&str], out_dir: Option<&Path>) -> Result<(), String> {
    let command = format!("npm {}", args.join(" "));
    let status = Command::new("npm")
        .args(args)
        .envs(out_dir.map(|dir| ("MEMI_UI_OUT_DIR", dir)))
        .current_dir(ui)
        .stdin(Stdio::null())
        // npm's output must not reach the build script's stdout, where Cargo reads directives.
        .stdout(io::stderr())
        .status()
        .map_err(|error| {
            format!(
                "could not run `{command}` in {}: {error}. Install Node and npm, set MEMI_UI_DIST to a prebuilt UI directory, or build with --no-default-features",
                ui.display()
            )
        })?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("`{command}` in {} failed: {status}", ui.display()))
    }
}

/// Install dependencies when needed and build the UI into `staging`. Holds an exclusive lock so
/// concurrent Cargo builds do not run npm at the same time.
pub fn build_with_npm(ui: &Path, staging: &Path) -> Result<(), String> {
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(ui.join(".build.lock"))
        .map_err(|error| format!("cannot open the UI build lock: {error}"))?;
    lock.lock()
        .map_err(|error| format!("cannot take the UI build lock: {error}"))?;
    let result = (|| {
        if npm_ci_needed(ui) {
            npm(ui, &["ci", "--no-audit", "--no-fund"], None)?;
            fs::copy(ui.join("package-lock.json"), install_stamp(ui))
                .map_err(|error| format!("cannot record the installed lock file: {error}"))?;
        }
        npm(ui, &["run", "build"], Some(staging))?;
        if !staging.join("index.html").is_file() {
            return Err("npm run build did not produce index.html".into());
        }
        Ok(())
    })();
    let _ = File::unlock(&lock);
    result
}

pub struct Built {
    pub source: String,
    pub summary: Summary,
    pub size: u64,
}

/// Stage the UI under `out_dir/.memi-ui-staging`, compress it and publish it as
/// `out_dir/memi-ui`. The staging directory is removed on error.
pub fn stage(
    out_dir: &Path,
    ui: &Path,
    prebuilt: Option<(&Path, &str)>,
) -> Result<(PathBuf, Built), String> {
    let staging = out_dir.join(".memi-ui-staging");
    let target = out_dir.join("memi-ui");
    let _ = fs::remove_dir_all(&staging);
    let result = (|| {
        let source = match prebuilt {
            Some((dist, source)) => {
                stage_prebuilt(dist, &staging, source)?;
                source.to_owned()
            }
            None => {
                build_with_npm(ui, &staging)?;
                "npm build".to_owned()
            }
        };
        let summary =
            compress_tree(&staging).map_err(|error| format!("cannot compress the UI: {error}"))?;
        let size = tree_size(&staging).map_err(|error| format!("cannot size the UI: {error}"))?;
        publish(&staging, &target).map_err(|error| format!("cannot publish the UI: {error}"))?;
        Ok(Built {
            source,
            summary,
            size,
        })
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(&staging);
    }
    result.map(|built| (target, built))
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use super::*;

    fn write(path: &Path, bytes: &[u8]) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    fn gunzip(bytes: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        flate2::read::GzDecoder::new(bytes)
            .read_to_end(&mut out)
            .unwrap();
        out
    }

    #[test]
    fn gzip_is_reproducible_and_selective() {
        let dir = tempfile::tempdir().unwrap();
        let big = "const memi = 1;\n".repeat(200).into_bytes();
        write(&dir.path().join("assets/app.js"), &big);
        write(&dir.path().join("assets/small.js"), b"1");
        write(&dir.path().join("logo.png"), &big);
        write(
            &dir.path().join("index.html"),
            "<p>memi</p>".repeat(200).as_bytes(),
        );
        // Random-looking data does not shrink, so it keeps its name.
        let mut state = 0x9e37_79b9_7f4a_7c15_u64;
        let noise: Vec<u8> = (0..4096)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                (state >> 24) as u8
            })
            .collect();
        write(&dir.path().join("noise.json"), &noise);
        assert_eq!(gzip(&big).unwrap(), gzip(&big).unwrap());
        let summary = compress_tree(dir.path()).unwrap();
        assert_eq!(summary.files, 2);
        assert!(summary.after < summary.before);
        assert_eq!(
            gunzip(&fs::read(dir.path().join("assets/app.js.gz")).unwrap()),
            big
        );
        assert!(!dir.path().join("assets/app.js").exists());
        assert!(dir.path().join("index.html.gz").exists());
        assert!(dir.path().join("assets/small.js").exists());
        assert!(dir.path().join("logo.png").exists());
        assert!(dir.path().join("noise.json").exists());
        assert!(!dir.path().join("noise.json.gz").exists());
    }

    #[test]
    fn prebuilt_ui_directory_is_embedded() {
        let root = tempfile::tempdir().unwrap();
        let dist = root.path().join("dist");
        write(
            &dist.join("index.html"),
            "<p>memi</p>".repeat(200).as_bytes(),
        );
        write(&dist.join("assets/a.css"), b"a{}");
        let out = root.path().join("out");
        fs::create_dir_all(&out).unwrap();
        let (target, built) = stage(
            &out,
            &root.path().join("no-ui"),
            Some((&dist, "MEMI_UI_DIST")),
        )
        .unwrap();
        assert_eq!(target, out.join("memi-ui"));
        assert_eq!(built.source, "MEMI_UI_DIST");
        assert_eq!(built.summary.files, 1);
        assert!(target.join("index.html.gz").is_file());
        assert!(target.join("assets/a.css").is_file());
        assert!(!out.join(".memi-ui-staging").exists());
        // A second run replaces the published directory.
        write(&dist.join("extra.txt"), b"x");
        stage(
            &out,
            &root.path().join("no-ui"),
            Some((&dist, "MEMI_UI_DIST")),
        )
        .unwrap();
        assert!(out.join("memi-ui/extra.txt").is_file());
    }

    #[test]
    fn prebuilt_directory_without_index_fails_and_cleans_up() {
        let root = tempfile::tempdir().unwrap();
        let dist = root.path().join("dist");
        write(&dist.join("assets/a.css"), b"a{}");
        let out = root.path().join("out");
        fs::create_dir_all(&out).unwrap();
        let error = stage(&out, root.path(), Some((&dist, "MEMI_UI_DIST")))
            .err()
            .unwrap();
        assert!(error.contains("index.html"), "{error}");
        assert!(error.contains("MEMI_UI_DIST"), "{error}");
        assert!(!out.join(".memi-ui-staging").exists());
        assert!(!out.join("memi-ui").exists());
    }

    #[test]
    fn watched_inputs_are_sources_only() {
        let ui = tempfile::tempdir().unwrap();
        for file in [
            "src/app.html",
            "static/assets/memi.svg",
            "package.json",
            "package-lock.json",
            "vite.config.ts",
            "tsconfig.json",
            "tsconfig.node.json",
            "node_modules/x/index.js",
            "dist/index.html",
            "e2e/setup.ts",
            "artifacts/shot.png",
            "playwright.config.ts",
        ] {
            write(&ui.path().join(file), b"x");
        }
        let names: Vec<String> = watched_inputs(ui.path())
            .iter()
            .map(|path| {
                path.strip_prefix(ui.path())
                    .unwrap()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        assert_eq!(
            names,
            [
                "package-lock.json",
                "package.json",
                "src",
                "static",
                "tsconfig.json",
                "tsconfig.node.json",
                "vite.config.ts"
            ]
        );
    }

    #[test]
    fn changed_ui_sources_are_rebuilt() {
        // The real UI tree: every input of `npm run build` is watched, so editing it reruns the
        // build script, and nothing npm writes is watched, so a build does not trigger the next.
        let ui = Path::new(env!("CARGO_MANIFEST_DIR")).join("web/ui");
        let watched = watched_inputs(&ui);
        for input in [
            "src",
            "static",
            "package.json",
            "package-lock.json",
            "tsconfig.json",
            "vite.config.ts",
        ] {
            assert!(watched.contains(&ui.join(input)), "{input} is not watched");
        }
        for output in [
            "node_modules",
            ".svelte-kit",
            "dist",
            "e2e",
            "artifacts",
            ".build.lock",
        ] {
            let output = ui.join(output);
            assert!(
                watched.iter().all(|path| !path.starts_with(&output)),
                "{} is watched",
                output.display()
            );
        }
        assert!(watched.iter().all(|path| path.exists()));
    }

    #[test]
    fn npm_ci_runs_only_when_the_lock_file_changed() {
        let ui = tempfile::tempdir().unwrap();
        write(&ui.path().join("package-lock.json"), b"{\"a\":1}");
        assert!(npm_ci_needed(ui.path()), "no node_modules");
        fs::create_dir_all(ui.path().join("node_modules")).unwrap();
        assert!(npm_ci_needed(ui.path()), "no install record");
        fs::copy(
            ui.path().join("package-lock.json"),
            install_stamp(ui.path()),
        )
        .unwrap();
        assert!(!npm_ci_needed(ui.path()));
        write(&ui.path().join("package-lock.json"), b"{\"a\":2}");
        assert!(npm_ci_needed(ui.path()), "lock file changed");
    }
}
