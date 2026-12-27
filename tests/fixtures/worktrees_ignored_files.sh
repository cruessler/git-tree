#!/usr/bin/env bash
set -eu -o pipefail

git init -q -b main primary
printf 'ignored.txt\n' >> primary/.gitignore
git -C primary add .gitignore
git -C primary commit -qm initial
git -C primary worktree add -qb linked ../linked

# Git normally writes absolute worktree links. This doesn't play well with how
# `gix-testtools` extracts archives as the extracted links would still point to
# the original fixture directory. By making the links relative and pointing
# them to targets within the fixture, we work around this issue.
printf 'gitdir: ../primary/.git/worktrees/linked\n' > linked/.git
printf '../../../../linked/.git\n' > primary/.git/worktrees/linked/gitdir

seq 1 10 >> linked/ignored.txt

mkdir linked/nested

seq 1 10 >> linked/nested/ignored.txt
seq 1 10 >> linked/nested/untracked.txt
