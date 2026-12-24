#!/usr/bin/env bash
set -eu -o pipefail

# This fixture exercises five JSON summary cases:
# - primary: a staged empty file makes the checkout dirty with zero line
#   changes.
# - detached: only untracked files make the checkout dirty, even when Git hides
#   them.
# - unknown-path-repo: a clean checkout with a linked worktree whose registered
#   path cannot be read.
# - unborn: a branch with no HEAD commit yet.
# - missing-blob: a dirty checkout whose line counts cannot be computed.

git init -q -b main primary
seq 1 10 >> primary/tracked.txt
git -C primary add tracked.txt
git -C primary commit -qm initial
git -C primary worktree add -q --detach ../detached HEAD

# Git normally writes absolute worktree links. This doesn't play well with how
# `gix-testtools` extracts archives as the extracted links would still point to
# the original fixture directory. By making the links relative and pointing
# them to targets within the fixture, we work around this issue.
printf 'gitdir: ../primary/.git/worktrees/detached\n' > detached/.git
printf '../../../../detached/.git\n' > primary/.git/worktrees/detached/gitdir

# Both checkouts are dirty even though neither has line changes.
touch primary/empty.txt
git -C primary add empty.txt
seq 1 10 >> detached/untracked.txt
git -C primary config status.showUntrackedFiles no

# Keep the registration but empty its checkout path after removing the checkout.
git init -q -b main unknown-path-repo
git -C unknown-path-repo commit -qm initial --allow-empty
git -C unknown-path-repo worktree add -qb unknown-path ../unknown-path
rm -rf unknown-path
: > unknown-path-repo/.git/worktrees/unknown-path/gitdir

git init -q -b initial unborn

# The index records a staged addition, but its blob is missing.
git init -q -b main missing-blob
git -C missing-blob commit -qm initial --allow-empty
blob=$(seq 1 10 | git -C missing-blob hash-object --stdin)
git -C missing-blob update-index --add --cacheinfo "100644,$blob,missing.txt"
