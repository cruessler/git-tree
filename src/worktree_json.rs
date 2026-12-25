use crate::{Checkout, Summary};
use anyhow::{Context, Result};
use gix::bstr::ByteSlice;
use gix::Repository;
use serde::Serialize;
use std::io::{self, Write};
use std::path::Path;

#[derive(Serialize)]
struct WorktreeSummary<'a> {
    worktrees: Vec<Worktree<'a>>,
}

#[derive(Serialize)]
struct Worktree<'a> {
    path: Option<&'a Path>,
    branch: Option<String>,
    head: Option<String>,
    status: WorktreeStatus,
    insertions: Option<usize>,
    deletions: Option<usize>,
}

#[derive(Serialize)]
#[serde(rename_all = "lowercase")]
enum WorktreeStatus {
    Clean,
    Dirty,
    Unavailable,
}

impl<'a> Worktree<'a> {
    fn from_checkout(checkout: &'a Checkout) -> Result<Self> {
        let path = checkout.location.worktree_path();

        match &checkout.repo {
            Some(repo) => Self::from_repo(path, repo).with_context(|| {
                format!(
                    "could not read status for worktree {}",
                    checkout.location.label_path().display()
                )
            }),
            None => Ok(Self {
                path,
                branch: None,
                head: None,
                status: WorktreeStatus::Unavailable,
                insertions: None,
                deletions: None,
            }),
        }
    }

    fn from_repo(path: Option<&'a Path>, repo: &Repository) -> Result<Self> {
        let summary = Summary::from_repo(repo)?;
        let branch = summary
            .branch
            .map(|name| name.to_str().map(str::to_owned))
            .transpose()
            .context("branch name is not valid UTF-8")?;
        let stats = summary.stats.ok();
        let status = if summary.dirty {
            WorktreeStatus::Dirty
        } else {
            WorktreeStatus::Clean
        };

        Ok(Self {
            path,
            branch,
            head: summary.head.map(|id| id.to_string()),
            status,
            insertions: stats.as_ref().map(|diff| diff.insertions),
            deletions: stats.as_ref().map(|diff| diff.deletions),
        })
    }
}

pub(super) fn write(checkouts: &[Checkout]) -> Result<()> {
    let mut worktrees = checkouts
        .iter()
        .map(Worktree::from_checkout)
        .collect::<Result<Vec<_>>>()?;
    worktrees.sort_by(|a, b| a.path.cmp(&b.path));

    let output = serde_json::to_string_pretty(&WorktreeSummary { worktrees })?;
    writeln!(io::stdout().lock(), "{output}")?;
    Ok(())
}
