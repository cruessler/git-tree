#!/usr/bin/env bash
set -eu -o pipefail

# Git normally writes absolute worktree links. This doesn't play well with how
# `gix-testtools` extracts archives as the extracted links would still point to
# the original fixture directory. By making the links relative and pointing
# them to targets within the fixture, we work around this issue (even if the
# target doesn't necessarily exist).
relocate_worktree() {
    local gitdir="$1" checkout="$2" to_gitdir="$3" to_checkout="$4"
    printf 'gitdir: %s\n' "$to_gitdir" > "$checkout/.git"
    printf '%s/.git\n' "$to_checkout" > "$gitdir/gitdir"
}

mkdir -p primary/src
git -C primary init -q -b main
seq 1 10 >> primary/src/tracked.txt
git -C primary add .
git -C primary commit -qm initial

for name in feature clean missing replaced; do
    git -C primary worktree add -qb "$name-branch" "../$name"
done

seq 11 11 >> primary/src/tracked.txt
seq 1 >> feature/staged.txt
git -C feature add staged.txt
seq 1 10 >> feature/untracked.txt

for name in feature clean missing replaced; do
    relocate_worktree "primary/.git/worktrees/$name" "$name" \
        "../primary/.git/worktrees/$name" "../../../../$name"
done

rm -rf missing

# Replace the checkout with an unrelated repository without unregistering it.
rm -rf replaced
git init -q -b unrelated replaced
