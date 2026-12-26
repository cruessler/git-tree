use std::env;

use snapbox::cmd::Command;

macro_rules! mktest {
    ($name:ident, $case:expr, $args:expr) => {
        #[test]
        fn $name() -> gix_testtools::Result {
            let path = gix_testtools::scripted_fixture_read_only(format!("{}.sh", $case))?;

            Command::new(snapbox::cmd::cargo_bin!("git-tree"))
                .current_dir(path)
                .args($args)
                .assert()
                .success()
                .stdout_eq(snapbox::file![_: TermSvg]);

            Ok(())
        }
    };
}

mktest!(no_changes, "no_changes", vec!["--summary"]);
mktest!(some_changes, "some_changes", vec!["--summary"]);
mktest!(
    some_staged_changes,
    "some_staged_changes",
    vec!["--summary"]
);
mktest!(
    additions_deletions,
    "additions_deletions",
    vec!["--summary"]
);

#[test]
fn filtered_summary_is_silent() -> gix_testtools::Result {
    let path = gix_testtools::scripted_fixture_read_only("worktrees.sh")?;

    for cwd in ["clean", "clean/src"] {
        for filter in ["--only-show-changes", "--only-show-dirty"] {
            Command::new(snapbox::cmd::cargo_bin!("git-tree"))
                .current_dir(path.join(cwd))
                .args(["--summary", filter])
                .assert()
                .success()
                .stdout_eq("")
                .stderr_eq("");
        }
    }

    Ok(())
}
