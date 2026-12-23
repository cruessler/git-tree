#!/usr/bin/env bash
set -eu -o pipefail

# This creates two worktrees, both named `checkout`, to test that the printed
# tree disambiguates their labels.
git init -q -b main checkout
seq 1 10 >> checkout/tracked.txt
git -C checkout add .
git -C checkout commit -qm initial
mkdir -p other
git -C checkout worktree add -qb feature-branch ../other/checkout

# Git normally writes absolute worktree links. This doesn't play well with how
# `gix-testtools` extracts archives as the extracted links would still point to
# the original fixture directory. By making the links relative and pointing
# them to targets within the fixture, we work around this issue.
printf 'gitdir: ../../checkout/.git/worktrees/checkout\n' > other/checkout/.git
printf '../../../../other/checkout/.git\n' > checkout/.git/worktrees/checkout/gitdir
