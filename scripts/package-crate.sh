#!/usr/bin/env bash
set -euo pipefail
cd -- "$(dirname -- "$0")/.."
root=$PWD

require_clean_tree() {
    local status
    status=$(git status --porcelain --untracked-files=all)
    if [[ -n $status ]]; then
        echo 'Packaging requires a clean Git tree.' >&2
        exit 1
    fi
}

require_clean_tree
if [[ -n $(git ls-files -- web/ui/dist) ]]; then
    echo 'The built UI must not be tracked by Git.' >&2
    exit 1
fi

metadata=$(cargo metadata --locked --no-deps --format-version 1)
target_dir=$(jq -er '.target_directory' <<< "$metadata")
archive=$(jq -er '.packages[0] | .name + "-" + .version + ".crate"' <<< "$metadata")

# Build from the exact commit without replacing ignored files in the caller's checkout.
scratch=$(mktemp -d)
worktree=$scratch/source
trap 'if [[ -f "$worktree/.git" ]]; then git -C "$root" worktree remove --force "$worktree"; fi; rmdir "$scratch"' EXIT
git worktree add --detach "$worktree" HEAD >&2
cd -- "$worktree"
npm --prefix web/ui ci >&2
MEMI_UI_OUT_DIR=dist npm --prefix web/ui run build >&2
test -f web/ui/dist/index.html
require_clean_tree

# Cargo needs --allow-dirty to include the ignored dist, but nothing else may
# be untracked in the archive apart from the files Cargo generates itself.
files=$(cargo package --locked --allow-dirty --list)
while IFS= read -r file; do
    case "$file" in
        .cargo_vcs_info.json|Cargo.toml.orig|web/ui/dist/*) ;;
        *) git --literal-pathspecs ls-files --error-unmatch -- "$file" >/dev/null ;;
    esac
done <<< "$files"

# Verify the unpacked crate with its own UI and VCS metadata, not local overrides.
unset MEMI_UI_DIST MEMI_BUILD_SHA
cargo package --locked --allow-dirty --target-dir "$target_dir" >&2
crate=$target_dir/package/$archive
test -f "$crate"
printf '%s\n' "$crate"
