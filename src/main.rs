use ansi_term::Colour::{Blue, Fixed, Green, Red, White, Yellow};
use anyhow::{Context, Result};
use clap::Parser;
use gix::bstr::{BStr, BString, ByteSlice};
use gix::dir::walk::EmissionMode;
use gix::status::Item;
use gix::{ObjectId, Repository};
use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::path::{Component, Components, Path, PathBuf};
use std::process::ExitCode;

use crate::WalkOutcome::{FilteredOut, NotFound, Render};

mod worktree_json;

#[derive(Debug)]
enum Node {
    Tree(Tree),
    Leaf(String),
}

#[derive(Debug)]
struct Tree {
    name: OsString,
    children: BTreeMap<OsString, Node>,
}

struct Summary {
    branch: Option<BString>,
    head: Option<ObjectId>,
    dirty: bool,
    stats: Result<DiffStat>,
}

// TODO:
// Either rename some variants to match `git2::Status` variants or add docs on how they are
// related.
//
// TODO:
// Decide what to do with intent-to-add and conflicts.
#[derive(Clone, Copy, Debug)]
enum Status {
    Removed,
    Added,
    Modified,
    TypeChange,
    Renamed,
    Copied,
    IntentToAdd,
    Conflict,
}

#[derive(Default)]
struct FileStatus {
    staged: Option<Status>,
    unstaged: Option<Status>,
    ignored: bool,
}

impl FileStatus {
    fn update_status(&mut self, status_update: StatusUpdate) {
        match status_update {
            StatusUpdate::Staged(status) => self.staged = Some(status),
            StatusUpdate::Unstaged(status) => self.unstaged = Some(status),
            StatusUpdate::NoChange => {}
            StatusUpdate::Ignored => self.ignored = true,
        }
    }
}

enum WalkOutcome {
    Render(Node),
    FilteredOut,
    NotFound,
}

#[derive(Copy, Clone)]
enum StatusUpdate {
    Staged(Status),
    Unstaged(Status),
    NoChange,
    Ignored,
}

impl From<&gix::status::Item> for StatusUpdate {
    fn from(item: &gix::status::Item) -> Self {
        use gix::diff::index::ChangeRef;
        use gix::status::index_worktree::iter::Summary;

        match item {
            gix::status::Item::IndexWorktree(item) => {
                if let gix::status::index_worktree::Item::DirectoryContents { entry, .. } = item {
                    if matches!(entry.status, gix::dir::entry::Status::Ignored(_)) {
                        return Self::Ignored;
                    }
                }
                match item.summary() {
                    Some(summary) => Self::Unstaged(match summary {
                        Summary::Removed => Status::Removed,
                        Summary::Added => Status::Added,
                        Summary::Modified => Status::Modified,
                        Summary::TypeChange => Status::TypeChange,
                        Summary::Renamed => Status::Renamed,
                        Summary::Copied => Status::Copied,
                        Summary::IntentToAdd => Status::IntentToAdd,
                        Summary::Conflict => Status::Conflict,
                    }),
                    None => Self::NoChange,
                }
            }
            gix::status::Item::TreeIndex(change_ref) => Self::Staged(match change_ref {
                ChangeRef::Addition { .. } => Status::Added,
                ChangeRef::Deletion { .. } => Status::Removed,
                ChangeRef::Modification { .. } => Status::Modified,
                ChangeRef::Rewrite { .. } => Status::Modified,
            }),
        }
    }
}

// TODO:
// `DiffStat` should differentiate between staged and unstaged changes.
#[derive(Debug, Default)]
struct DiffStat {
    files_changed: usize,
    insertions: usize,
    deletions: usize,
}

fn calculate_stats(
    repo: &gix::Repository,
    old_root: Option<PathBuf>,
    old_id: Option<ObjectId>,
    new_root: Option<PathBuf>,
    new_id: Option<ObjectId>,
    path: &BStr,
    diff_stat: &mut DiffStat,
) -> Result<()> {
    let worktree_roots = gix::diff::blob::pipeline::WorktreeRoots { old_root, new_root };

    let mut resource_cache = repo.diff_resource_cache(
        gix::diff::blob::pipeline::Mode::ToGitUnlessBinaryToTextIsPresent,
        worktree_roots,
    )?;

    resource_cache.set_resource(
        old_id,
        gix::object::tree::EntryKind::Blob,
        path,
        gix::diff::blob::ResourceKind::OldOrSource,
        &repo.objects,
    )?;
    resource_cache.set_resource(
        new_id,
        gix::object::tree::EntryKind::Blob,
        path,
        gix::diff::blob::ResourceKind::NewOrDestination,
        &repo.objects,
    )?;

    let outcome = resource_cache.prepare_diff()?;
    let input = gix::diff::blob::InternedInput::new(
        outcome.old.data.as_slice().unwrap_or_default(),
        outcome.new.data.as_slice().unwrap_or_default(),
    );

    let diff = gix::diff::blob::Diff::compute(gix::diff::blob::Algorithm::Histogram, &input);

    diff_stat.files_changed += 1;
    diff_stat.insertions += diff.count_additions() as usize;
    diff_stat.deletions += diff.count_removals() as usize;

    Ok(())
}

impl Summary {
    fn from_repo(repo: &Repository) -> Result<Self> {
        let head = repo.head()?;
        let branch = head.referent_name().map(|name| name.shorten().to_owned());
        let head = head.try_into_peeled_id()?.map(|id| id.detach());

        // Count untracked files when deciding whether the checkout is dirty,
        // even if the user's Git configuration hides them. Override the setting
        // in memory only.
        let mut repo = repo.clone();
        repo.config_snapshot_mut()
            .set_raw_value("status.showUntrackedFiles", "normal")?;
        let changes = repo
            .status(gix::progress::Discard)?
            .index_worktree_submodules(Some(gix::status::Submodule::AsConfigured {
                check_dirty: true,
            }))
            .into_iter(None)?;

        let mut dirty = false;
        let mut stats = Ok(DiffStat::default());
        for item in changes {
            let item = item?;
            if matches!(&item, Item::IndexWorktree(change) if change.summary().is_none()) {
                continue;
            }
            dirty = true;

            // A diff error invalidates the counts, but not the status. Keep
            // checking the remaining status items for errors.
            if let Ok(diff) = &mut stats {
                if let Err(err) = diff.add_change(&repo, item) {
                    stats = Err(err);
                }
            }
        }

        Ok(Self {
            branch,
            head,
            dirty,
            stats,
        })
    }
}

impl DiffStat {
    fn add_change(&mut self, repo: &Repository, item: gix::status::Item) -> Result<()> {
        // TODO:
        // Check the implementation of `Diff::stats` to figure out what `git` does in each of
        // the other cases. Add more tests in case some cases aren't covered yet.
        match item {
            gix::status::Item::IndexWorktree(item) => {
                // This yields changes that have not been staged yet.
                use gix::status::index_worktree::Item;

                match item {
                    Item::Modification {
                        entry, rela_path, ..
                    } => {
                        calculate_stats(
                            repo,
                            None,
                            Some(entry.id),
                            repo.workdir().map(ToOwned::to_owned),
                            None,
                            rela_path.as_ref(),
                            self,
                        )?;
                    }
                    Item::DirectoryContents { .. } => {
                        // TODO:
                        // Double-check that this is what `git2` does.
                        // Do nothing.
                    }
                    Item::Rewrite { .. } => {
                        // TODO:
                        // Double-check that this is what `git2` does.
                        // Do nothing.
                    }
                };
            }
            gix::status::Item::TreeIndex(change_ref) => {
                // This yields changes that have already been staged.
                use gix::diff::index::ChangeRef;

                match change_ref {
                    ChangeRef::Addition { location, id, .. } => {
                        calculate_stats(
                            repo,
                            None,
                            None,
                            None,
                            Some(id.into_owned()),
                            &location,
                            self,
                        )?;
                    }
                    ChangeRef::Deletion { location, id, .. } => {
                        calculate_stats(
                            repo,
                            None,
                            Some(id.into_owned()),
                            None,
                            None,
                            &location,
                            self,
                        )?;
                    }
                    ChangeRef::Modification {
                        location,
                        previous_id,
                        id,
                        ..
                    } => {
                        calculate_stats(
                            repo,
                            None,
                            Some(previous_id.into_owned()),
                            None,
                            Some(id.into_owned()),
                            &location,
                            self,
                        )?;
                    }
                    ChangeRef::Rewrite { .. } => {
                        // TODO:
                        // Double-check that this is what `git2` does.
                        // Do nothing.
                    }
                };
            }
        };

        Ok(())
    }
}

impl Tree {
    fn add_node_at_path(&mut self, node: Node, name: OsString, path: &mut Components<'_>) {
        match path.next() {
            Some(Component::Normal(dir)) => {
                if let Some(dir) = dir.to_str() {
                    let new_node = self.children.entry(dir.into()).or_insert(Node::Tree(Tree {
                        name: dir.into(),
                        children: BTreeMap::new(),
                    }));

                    if let &mut Node::Tree(ref mut new_node) = new_node {
                        new_node.add_node_at_path(node, name, path)
                    }
                };
            }

            Some(_) => unimplemented!(),

            _ => {
                self.add_node(node, name);
            }
        }
    }

    fn add_node(&mut self, node: Node, name: OsString) {
        self.children.insert(name, node);
    }
}

impl Node {
    fn to_tree(&self) -> termtree::Tree<String> {
        match self {
            Node::Tree(tree) => tree.to_tree(),
            Node::Leaf(label) => termtree::Tree::new(label.clone()),
        }
    }
}

impl Tree {
    fn to_tree(&self) -> termtree::Tree<String> {
        let mut tree = termtree::Tree::new(self.name.to_string_lossy().into_owned());

        tree.extend(self.children.values().map(|child| child.to_tree()));

        tree
    }
}

// http://www.calmar.ws/vim/256-xterm-24bit-rgb-color-chart.html
fn file_label(name: &OsStr, status: &FileStatus) -> String {
    let style = match (status.staged, status.unstaged) {
        (Some(Status::Modified), _) => Red.bold(),
        (Some(Status::Added), _) => Green.bold(),
        (None, Some(Status::Modified)) => Red.normal(),
        (None, Some(Status::Added)) => Green.normal(),
        (None, None) if status.ignored => Blue.normal(),
        _ => White.normal(),
    };

    let modifier_index = match status.staged {
        Some(Status::Modified) => "M",
        Some(Status::Added) => "N",
        Some(Status::Removed) => "D",
        _ => "-",
    };

    let modifier_worktree = match status.unstaged {
        Some(Status::Modified) => "M",
        Some(Status::Added) => "N",
        // TODO:
        // Mention "D" in help.
        Some(Status::Removed) => "D",
        _ => "-",
    };

    let gray = Fixed(244).normal();

    format!(
        "{}{} {}",
        gray.paint(modifier_index),
        gray.paint(modifier_worktree),
        style.paint(name.to_string_lossy())
    )
}

fn walk_repository(repo: &Repository, name: &OsStr, args: &Args) -> Result<Option<Node>> {
    if args.summary {
        walk_summary(repo, name, args)
    } else {
        walk_entries(repo, name, args)
    }
}

fn walk_entries(repo: &Repository, name: &OsStr, args: &Args) -> Result<Option<Node>> {
    let status = repo
        .status(gix::progress::Discard)?
        .dirwalk_options(|mut options| {
            if args.all {
                *options
                    .set_emit_ignored(Some(EmissionMode::Matching))
                    .set_emit_untracked(EmissionMode::Matching)
            } else {
                options
            }
        });

    let mut files: BTreeMap<PathBuf, FileStatus> = BTreeMap::new();

    for item in status.into_iter(Vec::new())? {
        let item = item?;
        let status_update = StatusUpdate::from(&item);

        match status_update {
            StatusUpdate::NoChange => continue,
            StatusUpdate::Ignored if !args.all => continue,
            _ => {}
        }

        let path = PathBuf::from(item.location().to_os_str()?);
        files.entry(path).or_default().update_status(status_update);
    }

    let mut root = Tree {
        name: name.into(),
        children: BTreeMap::new(),
    };

    for (path, status) in files {
        if let Some(parent_path) = path.parent() {
            let name = file_name(&path);
            root.add_node_at_path(
                Node::Leaf(file_label(name, &status)),
                name.into(),
                &mut parent_path.components(),
            );
        }
    }

    Ok(Some(Node::Tree(root)))
}

fn file_name(path: &Path) -> &OsStr {
    path.file_name().unwrap_or(path.as_os_str())
}

fn walk_summary(repo: &Repository, name: &OsStr, args: &Args) -> Result<Option<Node>> {
    let summary = Summary::from_repo(repo)?;

    if args.only_show_dirty && !summary.dirty {
        return Ok(None);
    }

    let stats = summary.stats?;
    let branch = summary
        .branch
        .map(|name| name.to_os_str().map(OsStr::to_owned))
        .transpose()
        .context("HEAD is not a direct reference")?
        .unwrap_or_else(|| "detached HEAD".into());

    if args.only_show_changes && stats.insertions == 0 && stats.deletions == 0 {
        return Ok(None);
    }

    let label = format!(
        "{} {} {} +{} -{} ({})",
        name.to_string_lossy(),
        Fixed(244).paint(format!("[{}]", branch.to_string_lossy())),
        if summary.dirty { "⚠️" } else { "✅" },
        Green.paint(format!("{}", stats.insertions)),
        Red.paint(format!("{}", stats.deletions)),
        Yellow.paint(format!("{}", stats.files_changed)),
    );
    Ok(Some(Node::Leaf(label)))
}

fn walk_directory(path: &Path, depth: usize, args: &Args) -> Result<Node> {
    let mut tree = Tree {
        name: file_name(path).into(),
        children: BTreeMap::new(),
    };

    let format_context = || format!("could not scan directory: {path:?}");

    for entry in path.read_dir().with_context(format_context)? {
        let entry = entry.with_context(format_context)?;
        let child_path = entry.path();

        if let Render(node) = walk_path(&child_path, depth - 1, args)
            .with_context(|| format!("could not scan child: {child_path:?}"))?
        {
            tree.add_node(node, entry.file_name());
        }
    }

    Ok(Node::Tree(tree))
}

fn walk_path(path: &Path, depth: usize, args: &Args) -> Result<WalkOutcome> {
    if path.is_dir() {
        match gix::open(path) {
            Ok(repo) => {
                let node =
                    walk_repository(&repo, file_name(path), args)?.map_or(FilteredOut, Render);

                Ok(node)
            }

            Err(err) if err.is_not_found() => {
                if depth > 0 {
                    let node = walk_directory(path, depth, args)?;

                    Ok(Render(node))
                } else {
                    Ok(NotFound)
                }
            }
            Err(err) => {
                Err(err).with_context(|| format!("could not open Git repository at {path:?}"))
            }
        }
    } else {
        Ok(NotFound)
    }
}

fn fallback(path: &Path, args: &Args) -> Result<Option<Node>> {
    let repo = gix::discover(path).with_context(|| {
        format!(
            "no Git repository found at {:?}, you might want to try running git-tree with \
         `--depth`, see `git-tree --help` for details",
            path
        )
    })?;

    walk_repository(&repo, file_name(path), args)
}

struct Checkout {
    location: CheckoutLocation,
    repo: Option<Repository>,
}

enum CheckoutLocation {
    /// The normalized path to the checkout.
    Worktree(PathBuf),
    /// The private Git directory used as a label when the checkout path is unknown.
    GitDir(PathBuf),
}

impl CheckoutLocation {
    fn label_path(&self) -> &Path {
        match self {
            Self::Worktree(path) | Self::GitDir(path) => path,
        }
    }

    fn worktree_path(&self) -> Option<&Path> {
        match self {
            Self::Worktree(path) => Some(path),
            Self::GitDir(_) => None,
        }
    }
}

fn collect_worktree_checkouts() -> Result<Vec<Checkout>> {
    let cwd = std::env::current_dir()?;
    let repo = gix::discover(&cwd).context("--worktrees requires a Git repository")?;
    let main = if repo.kind() == gix::repository::Kind::LinkedWorkTree {
        repo.main_repo()
            .context("could not open the main repository")?
    } else {
        repo
    };

    let mut checkouts: Vec<_> = main
        .worktrees()
        .context("could not list linked worktrees")?
        .into_iter()
        .map(|proxy| {
            let location = match proxy.base() {
                Ok(path) => CheckoutLocation::Worktree(
                    gix::path::normalize_saturating(path.into(), &cwd)?.into_owned(),
                ),
                Err(_) => CheckoutLocation::GitDir(
                    gix::path::normalize_saturating(proxy.git_dir().into(), &cwd)?.into_owned(),
                ),
            };
            let repo = proxy.into_repo().ok().filter(checkout_is_available);

            Ok(Checkout { location, repo })
        })
        .collect::<Result<_>>()?;

    if let Some(base) = main.workdir().map(Path::to_owned) {
        let repo = Some(main).filter(checkout_is_available);

        checkouts.push(Checkout {
            location: CheckoutLocation::Worktree(base),
            repo,
        });
    }

    Ok(checkouts)
}

fn walk_worktrees(args: &Args) -> Result<Node> {
    let checkouts = collect_worktree_checkouts()?;
    let mut name_counts = BTreeMap::new();

    for checkout in &checkouts {
        *name_counts
            .entry(file_name(checkout.location.label_path()))
            .or_insert(0) += 1;
    }

    let mut root = Tree {
        name: "worktrees".into(),
        children: BTreeMap::new(),
    };

    for Checkout { location, repo } in &checkouts {
        let base = location.label_path();
        let mut name = file_name(base);
        if name_counts[name] > 1 {
            name = base.as_os_str();
        }

        let node = match repo {
            Some(repo) => walk_repository(repo, name, args).with_context(|| {
                format!("could not read status for worktree {}", base.display())
            })?,
            None => Some(Node::Leaf(format!(
                "{} [unavailable]",
                name.to_string_lossy()
            ))),
        };

        if let Some(node) = node {
            root.add_node(node, name.into());
        }
    }

    Ok(Node::Tree(root))
}

fn checkout_is_available(repo: &Repository) -> bool {
    let Some(worktree) = repo.worktree() else {
        return false;
    };
    if !worktree.dot_git_exists() || worktree.base().read_dir().is_err() {
        return false;
    }

    // The checkout must still point to its registered Git directory, not
    // merely to a repository (or even another worktree of this repository).
    let Ok(opened) = gix::open(worktree.base()) else {
        return false;
    };
    opened
        .git_dir()
        .canonicalize()
        .ok()
        .zip(repo.git_dir().canonicalize().ok())
        .is_some_and(|(actual, expected)| actual == expected)
}

#[derive(Parser, Debug)]
/// tree + git status: displays git status info in a tree
///
/// git-tree searches for a Git repository the same way git does, and displays
/// a tree showing untracked and modified files. By default, the tree's root is
/// the repository's root. The tree's items are colored to indicate their status
/// (green: new, red: modified, blue: ignored). Changes to files in the index
/// are shown in bold.
///
/// A column in front of each file's name indicates changes to the index and
/// the working tree, respectively (M: modified, N: new).
#[command(author, version, about)]
struct Args {
    /// Include ignored files
    #[arg(short, long)]
    all: bool,

    /// Recursively search for repositories up to <depth> levels deep
    ///
    /// `--depth` cannot be combined with `--worktrees`.
    #[arg(long, default_value = "0")]
    depth: usize,

    /// Show the current repository's main and linked worktrees as a tree
    ///
    /// Run `git-tree --worktrees` from any checkout to see all worktrees under
    /// a virtual `worktrees` root. Changes are relative to each checkout's own
    /// root, even when you run the command from a subdirectory. Clean checkouts
    /// are shown too. Registered checkouts are labeled `[unavailable]` if they
    /// can't be opened (for example, on an unmounted drive) or no longer point
    /// to their registered Git directory.
    ///
    /// When run from a linked checkout, the main checkout may be omitted if it
    /// was created with `git init --separate-git-dir` and its location cannot
    /// be determined from the shared Git directory.
    ///
    /// Use `--summary` for per-worktree diff stats, optionally with
    /// `--only-show-dirty` to hide clean checkouts or `--only-show-changes`
    /// to hide summaries without line changes.
    /// `--worktrees` cannot be combined with `--depth`.
    #[arg(long, conflicts_with = "depth")]
    worktrees: bool,

    /// Show only a summary containing the number of additions, deletions, and
    /// changed files
    #[arg(short, long)]
    summary: bool,

    /// Only show summaries with inserted or deleted lines.
    ///
    /// Requires `--summary` and can be useful in combination with `--depth`.
    #[arg(long, requires = "summary")]
    only_show_changes: bool,

    /// Only show summaries for dirty checkouts, even when they have no inserted
    /// or deleted lines. Unavailable worktrees are shown regardless.
    ///
    /// Can only be used with `--summary`. Cannot be combined with
    /// `--only-show-changes` or `--json`.
    #[arg(long, requires = "summary", conflicts_with = "only_show_changes")]
    only_show_dirty: bool,

    /// Output the worktree summary as JSON
    ///
    /// Requires `--worktrees` and `--summary`. Status is `clean`, `dirty`, or
    /// `unavailable`. Dirty includes staged, unstaged, and untracked non-ignored
    /// changes. A checkout can be dirty even when both `insertions` and
    /// `deletions` are zero, for example if it only has untracked files. Line
    /// counts exclude untracked files and are null if unavailable.
    ///
    /// Paths are absolute (or null if unknown). `branch` is null for detached
    /// HEAD, and `head` is null for an unborn branch. Unavailable checkouts
    /// have null branch, HEAD, and line counts.
    ///
    /// Cannot be combined with `--only-show-changes` or `--only-show-dirty`.
    #[arg(long, requires_all = ["worktrees", "summary"], conflicts_with_all = ["only_show_changes", "only_show_dirty"])]
    json: bool,
}

fn run_json() -> Result<()> {
    worktree_json::write(&collect_worktree_checkouts()?)
}

fn run_text(args: &Args) -> Result<()> {
    let path = Path::new(".");

    let node = if args.worktrees {
        Some(walk_worktrees(args)?)
    } else {
        match walk_path(path, args.depth, args)? {
            Render(node) => Some(node),
            FilteredOut => None,
            NotFound => fallback(path, args)?,
        }
    };

    if let Some(root) = node {
        println!("{}", root.to_tree());
    }

    Ok(())
}

fn main() -> ExitCode {
    let args = Args::parse();

    if args.json {
        if let Err(err) = run_json() {
            eprintln!("{err:#}");

            return ExitCode::FAILURE;
        }
    } else if let Err(err) = run_text(&args) {
        eprintln!("{err:#}");

        return ExitCode::FAILURE;
    }

    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_invalid_flag_combinations() {
        use clap::error::ErrorKind::{self, ArgumentConflict, MissingRequiredArgument};

        let cases: &[(&[&str], ErrorKind)] = &[
            (&["--only-show-changes"], MissingRequiredArgument),
            (&["--only-show-dirty"], MissingRequiredArgument),
            (&["--json", "--worktrees"], MissingRequiredArgument),
            (&["--json", "--summary"], MissingRequiredArgument),
            (
                &["--summary", "--only-show-dirty", "--only-show-changes"],
                ArgumentConflict,
            ),
            (
                &["--json", "--worktrees", "--summary", "--only-show-changes"],
                ArgumentConflict,
            ),
            (
                &["--json", "--worktrees", "--summary", "--only-show-dirty"],
                ArgumentConflict,
            ),
        ];

        for &(flags, expected) in cases {
            let argv = std::iter::once("git-tree").chain(flags.iter().copied());
            let err = Args::try_parse_from(argv).expect_err("invalid flags should be rejected");

            assert_eq!(err.kind(), expected, "flags: {flags:?}");
        }
    }

    #[test]
    fn file_label_shows_staged_and_unstaged_changes_in_either_order() {
        for (staged, unstaged, index_marker, worktree_marker, style) in [
            (Status::Added, Status::Modified, "N", "M", Green.bold()),
            (Status::Removed, Status::Added, "D", "N", White.normal()),
        ] {
            let expected = format!(
                "{}{} {}",
                Fixed(244).paint(index_marker),
                Fixed(244).paint(worktree_marker),
                style.paint("5.txt"),
            );

            let staged = StatusUpdate::Staged(staged);
            let unstaged = StatusUpdate::Unstaged(unstaged);

            for updates in [[staged, unstaged], [unstaged, staged]] {
                let mut status = FileStatus::default();
                for update in updates {
                    status.update_status(update);
                }

                assert_eq!(file_label(OsStr::new("5.txt"), &status), expected);
            }
        }
    }
}
