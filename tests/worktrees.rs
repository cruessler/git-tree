use std::env;

use snapbox::cmd::Command;

macro_rules! mktest {
    ($name:ident, $args:expr) => {
        #[test]
        fn $name() -> gix_testtools::Result {
            let path = gix_testtools::scripted_fixture_read_only("worktrees.sh")?;
            let expected = snapbox::file![_: TermSvg];

            for cwd in ["primary", "primary/src", "feature", "feature/src", "clean"] {
                Command::new(snapbox::cmd::cargo_bin!("git-tree"))
                    .current_dir(path.join(cwd))
                    .args($args)
                    .assert()
                    .success()
                    .stdout_eq(&expected);
            }

            Ok(())
        }
    };
}

mktest!(detailed, ["--worktrees"]);
mktest!(summary, ["--worktrees", "--summary"]);
mktest!(
    summary_only_show_changes,
    ["--worktrees", "--summary", "--only-show-changes"]
);
mktest!(
    summary_only_show_dirty,
    ["--worktrees", "--summary", "--only-show-dirty"]
);

#[test]
fn all_shows_ignored_files_in_linked_checkout() -> gix_testtools::Result {
    let path = gix_testtools::scripted_fixture_read_only("worktrees_ignored_files.sh")?;
    let expected = snapbox::file![_: TermSvg];

    for cwd in ["primary", "linked"] {
        Command::new(snapbox::cmd::cargo_bin!("git-tree"))
            .current_dir(path.join(cwd))
            .args(["--worktrees", "--all"])
            .assert()
            .success()
            .stdout_eq(&expected)
            .stderr_eq("");
    }

    Ok(())
}

#[test]
fn summary_shows_dirty_checkouts_without_line_changes() -> gix_testtools::Result {
    let path = gix_testtools::scripted_fixture_read_only("worktrees_json.sh")?;

    let expected = snapbox::file![_: TermSvg];

    for filter in [None, Some("--only-show-dirty")] {
        Command::new(snapbox::cmd::cargo_bin!("git-tree"))
            .current_dir(path.join("primary"))
            .args(["--worktrees", "--summary"].into_iter().chain(filter))
            .assert()
            .success()
            .stdout_eq(&expected);
    }

    Ok(())
}

#[test]
fn single_checkout() -> gix_testtools::Result {
    let path = gix_testtools::scripted_fixture_read_only("no_changes_depth.sh")?;

    Command::new(snapbox::cmd::cargo_bin!("git-tree"))
        .current_dir(path.join("first"))
        .arg("--worktrees")
        .assert()
        .success()
        .stdout_eq(snapbox::file![_: TermSvg]);

    Ok(())
}

#[test]
fn same_directory_names_are_disambiguated() -> gix_testtools::Result {
    let path = gix_testtools::scripted_fixture_read_only("worktrees_identical_folder_names.sh")?;
    let mut redactions = snapbox::Redactions::new();
    redactions.insert("[FIXTURE]", std::path::absolute(&path)?)?;
    // SVG width would depend on the unredacted path length.
    let expected = snapbox::file![_: Text];

    for cwd in ["checkout", "other/checkout"] {
        Command::new(snapbox::cmd::cargo_bin!("git-tree"))
            .with_assert(
                snapbox::Assert::new()
                    .action_env("SNAPSHOTS")
                    .redact_with(redactions.clone()),
            )
            .current_dir(path.join(cwd))
            .arg("--worktrees")
            .assert()
            .success()
            .stdout_eq(&expected);
    }

    Ok(())
}

#[test]
fn explicit_depth_conflicts_even_when_zero() -> gix_testtools::Result {
    let path = gix_testtools::scripted_fixture_read_only("worktrees.sh")?;
    let expected = snapbox::file![_: TermSvg];

    for depth in ["0", "2"] {
        Command::new(snapbox::cmd::cargo_bin!("git-tree"))
            .current_dir(path.join("primary"))
            .args(["--worktrees", "--depth", depth])
            .assert()
            .code(2)
            .stderr_eq(&expected);
    }

    Ok(())
}
