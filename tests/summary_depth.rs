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

mktest!(
    no_changes_depth,
    "no_changes_depth",
    vec!["--summary", "--depth", "1"]
);
mktest!(
    some_changes_depth,
    "some_changes_depth",
    vec!["--summary", "--depth", "1"]
);
mktest!(
    some_staged_changes_depth,
    "some_staged_changes_depth",
    vec!["--summary", "--depth", "1"]
);
mktest!(
    additions_deletions_depth,
    "additions_deletions_depth",
    vec!["--summary", "--depth", "1"]
);

#[test]
fn open_error_in_child_fails_depth_scan() -> gix_testtools::Result {
    let fixture = gix_testtools::scripted_fixture_writable("no_changes_depth.sh")?;
    std::fs::write(fixture.path().join("second/.git/config"), "[core\n")?;

    let result = Command::new(snapbox::cmd::cargo_bin!("git-tree"))
        .current_dir(fixture.path())
        .args(["--summary", "--depth", "1"])
        .assert()
        .code(1)
        .stdout_eq("");
    let stderr = std::str::from_utf8(&result.get_output().stderr)?;

    let child = std::path::Path::new(".").join("second");
    assert!(
        stderr.contains(&format!("could not open Git repository at {child:?}")),
        "{stderr}"
    );

    Ok(())
}

#[test]
fn status_error_in_child_fails_depth_scan() -> gix_testtools::Result {
    let fixture = gix_testtools::scripted_fixture_writable("no_changes_depth.sh")?;
    std::fs::write(fixture.path().join("second/.git/index"), [0; 128])?;

    let result = Command::new(snapbox::cmd::cargo_bin!("git-tree"))
        .current_dir(fixture.path())
        .args(["--summary", "--depth", "1"])
        .assert()
        .code(1)
        .stdout_eq("");
    let stderr = std::str::from_utf8(&result.get_output().stderr)?;

    assert!(
        stderr
            .lines()
            .any(|line| line.contains("could not scan") && line.contains("second")),
        "{stderr}"
    );

    Ok(())
}
