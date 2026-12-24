use crate::{Checkout, DiffStat};
use anyhow::{Context, Result};
use gix::bstr::ByteSlice;
use gix::status::Item;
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
        let head = repo.head()?;
        let branch = head
            .referent_name()
            .map(|name| name.shorten().to_str().map(str::to_owned))
            .transpose()
            .context("branch name is not valid UTF-8")?;
        let head = head.try_into_peeled_id()?.map(|id| id.to_string());

        // Count untracked files when deciding whether the checkout is dirty,
        // even if the user's Git configuration hides them. Override the setting
        // in memory only.
        let mut repo = repo.clone();
        repo.config_snapshot_mut()
            .set_raw_value("status.showUntrackedFiles", "normal")?;
        let mut status = WorktreeStatus::Clean;
        let mut stats = Some(DiffStat::default());
        let changes = repo
            .status(gix::progress::Discard)?
            .index_worktree_submodules(Some(gix::status::Submodule::AsConfigured {
                check_dirty: true,
            }))
            .into_iter(None)?;

        for item in changes {
            let item = item?;
            if matches!(&item, Item::IndexWorktree(change) if change.summary().is_none()) {
                continue;
            }
            status = WorktreeStatus::Dirty;

            // A diff error invalidates the counts, but not the status. Keep
            // checking the remaining status items for errors.
            if let Some(diff) = &mut stats {
                if diff.add_change(&repo, item).is_err() {
                    stats = None;
                }
            }
        }

        Ok(Self {
            path,
            branch,
            head,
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
