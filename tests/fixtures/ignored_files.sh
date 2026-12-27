#!/usr/bin/env bash
set -eu -o pipefail

git init -q
printf 'ignored.txt\n' > .gitignore
git add .gitignore
git commit -qm initial

seq 1 10 >> ignored.txt
seq 1 10 >> untracked.txt
