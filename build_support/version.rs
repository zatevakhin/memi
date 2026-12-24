use std::{fs, path::Path};

pub const VCS_INFO: &str = ".cargo_vcs_info.json";

pub fn build_sha(
    manifest_dir: &Path,
    override_sha: Option<&str>,
    git_head: impl FnOnce() -> Option<String>,
) -> String {
    let vcs_info = manifest_dir.join(VCS_INFO);
    let sha = if let Some(sha) = override_sha.filter(|sha| !sha.is_empty()) {
        Some(sha.to_owned())
    } else if vcs_info.exists() {
        // Never consult an enclosing Git repository for an unpacked crate.
        package_sha(&vcs_info)
    } else if manifest_dir.join(".git").exists() {
        git_head()
    } else {
        None
    };
    let mut sha = sha.unwrap_or_else(|| "unknown".to_owned());
    if matches!(sha.len(), 40 | 64) && sha.bytes().all(|b| b.is_ascii_hexdigit()) {
        sha.truncate(7);
    }
    sha
}

fn package_sha(path: &Path) -> Option<String> {
    let info: serde_json::Value = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
    Some(info["git"]["sha1"].as_str()?.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    const HASH: &str = "0123456789abcdef0123456789abcdef01234567";
    const OTHER_HASH: &str = "abcdef0123456789abcdef0123456789abcdef01";

    #[test]
    fn overrides_take_precedence_and_only_full_hashes_are_shortened() {
        let root = tempfile::tempdir().unwrap();
        fs::write(
            root.path().join(VCS_INFO),
            format!(r#"{{"git":{{"sha1":"{OTHER_HASH}"}}}}"#),
        )
        .unwrap();
        for (sha, expected) in [
            (HASH, "0123456"),
            ("abcd123", "abcd123"),
            ("abcd123-dirty", "abcd123-dirty"),
        ] {
            assert_eq!(
                build_sha(root.path(), Some(sha), || panic!("called git")),
                expected
            );
        }
    }

    #[test]
    fn crate_metadata_takes_precedence_over_git() {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir(root.path().join(".git")).unwrap();
        fs::write(
            root.path().join(VCS_INFO),
            format!(r#"{{"git":{{"sha1":"{HASH}"}},"path_in_vcs":""}}"#),
        )
        .unwrap();
        assert_eq!(
            build_sha(root.path(), Some(""), || panic!("called git")),
            "0123456"
        );
    }

    #[test]
    fn checkout_and_worktree_use_git() {
        let checkout = tempfile::tempdir().unwrap();
        fs::create_dir(checkout.path().join(".git")).unwrap();
        let worktree = tempfile::tempdir().unwrap();
        fs::write(worktree.path().join(".git"), "gitdir: ../worktrees/example").unwrap();
        for root in [&checkout, &worktree] {
            assert_eq!(
                build_sha(root.path(), None, || Some(HASH.to_owned())),
                "0123456"
            );
            assert_eq!(build_sha(root.path(), None, || None), "unknown");
        }
    }

    #[test]
    fn absent_or_unusable_metadata_reports_unknown() {
        let root = tempfile::tempdir().unwrap();
        assert_eq!(
            build_sha(root.path(), None, || panic!("called git")),
            "unknown"
        );
        fs::write(root.path().join(VCS_INFO), "not JSON").unwrap();
        assert_eq!(
            build_sha(root.path(), None, || panic!("called git")),
            "unknown"
        );
    }
}
