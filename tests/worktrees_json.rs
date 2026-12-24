use std::env;
use std::path::Path;

use snapbox::cmd::Command;
use snapbox::{Assert, Redactions};

const JSON_ARGS: [&str; 3] = ["--worktrees", "--summary", "--json"];

fn create_redacted_snapshot_assert(
    fixture: &Path,
    head_at: Option<&str>,
) -> gix_testtools::Result<Assert> {
    let mut redactions = Redactions::new();
    redactions.insert("[FIXTURE]", std::path::absolute(fixture)?)?;

    if let Some(cwd) = head_at {
        let head = gix_testtools::git(fixture.join(cwd), "-c safe.directory=* rev-parse HEAD")?;
        redactions.insert("[HEAD]", head.trim().to_owned())?;
    }

    Ok(Assert::new()
        .action_env("SNAPSHOTS")
        .redact_with(redactions))
}

#[test]
fn worktree_summary() -> gix_testtools::Result {
    let path = gix_testtools::scripted_fixture_read_only("worktrees.sh")?;
    let config = create_redacted_snapshot_assert(&path, Some("primary"))?;

    for cwd in ["primary", "primary/src", "feature", "feature/src", "clean"] {
        Command::new(snapbox::cmd::cargo_bin!("git-tree"))
            .with_assert(config.clone())
            .current_dir(path.join(cwd))
            .args(JSON_ARGS)
            .assert()
            .success()
            .stdout_eq(snapbox::file![_: Json])
            .stderr_eq("");
    }

    Ok(())
}

#[test]
fn dirty_with_no_line_changes() -> gix_testtools::Result {
    let path = gix_testtools::scripted_fixture_read_only("worktrees_json.sh")?;
    let expected = snapbox::file![_: Json];
    let config = create_redacted_snapshot_assert(&path, Some("primary"))?;

    for cwd in ["primary", "detached"] {
        Command::new(snapbox::cmd::cargo_bin!("git-tree"))
            .with_assert(config.clone())
            .current_dir(path.join(cwd))
            .args(JSON_ARGS)
            .assert()
            .success()
            .stdout_eq(&expected)
            .stderr_eq("");
    }

    Ok(())
}

#[test]
fn unavailable_checkout_with_unknown_path() -> gix_testtools::Result {
    let path = gix_testtools::scripted_fixture_read_only("worktrees_json.sh")?;

    Command::new(snapbox::cmd::cargo_bin!("git-tree"))
        .with_assert(create_redacted_snapshot_assert(
            &path,
            Some("unknown-path-repo"),
        )?)
        .current_dir(path.join("unknown-path-repo"))
        .args(JSON_ARGS)
        .assert()
        .success()
        .stdout_eq(snapbox::file![_: Json]);

    Ok(())
}

#[test]
fn unborn_head() -> gix_testtools::Result {
    let path = gix_testtools::scripted_fixture_read_only("worktrees_json.sh")?;

    Command::new(snapbox::cmd::cargo_bin!("git-tree"))
        .with_assert(create_redacted_snapshot_assert(&path, None)?)
        .current_dir(path.join("unborn"))
        .args(JSON_ARGS)
        .assert()
        .success()
        .stdout_eq(snapbox::file![_: Json]);

    Ok(())
}

#[test]
fn status_is_reported_when_line_counts_are_unavailable() -> gix_testtools::Result {
    let path = gix_testtools::scripted_fixture_read_only("worktrees_json.sh")?;

    Command::new(snapbox::cmd::cargo_bin!("git-tree"))
        .with_assert(create_redacted_snapshot_assert(
            &path,
            Some("missing-blob"),
        )?)
        .current_dir(path.join("missing-blob"))
        .args(JSON_ARGS)
        .assert()
        .success()
        .stdout_eq(snapbox::file![_: Json]);

    Ok(())
}

#[test]
fn invalid_flag_combinations() -> gix_testtools::Result {
    let path = gix_testtools::tempfile::tempdir()?;

    for (args, expected) in [
        (&["--json", "--worktrees"][..], "--summary"),
        (&["--json", "--summary"][..], "--worktrees"),
        (
            &["--json", "--worktrees", "--summary", "--only-show-changes"][..],
            "--only-show-changes",
        ),
    ] {
        let result = Command::new(snapbox::cmd::cargo_bin!("git-tree"))
            .current_dir(path.path())
            .args(args)
            .assert()
            .code(2)
            .stdout_eq("");
        let stderr = std::str::from_utf8(&result.get_output().stderr)?;

        assert!(stderr.contains(expected), "{stderr}");
    }

    Ok(())
}

#[test]
fn status_errors_do_not_produce_partial_json() -> gix_testtools::Result {
    let fixture = gix_testtools::scripted_fixture_writable("worktrees.sh")?;
    let primary = fixture.path().join("primary");
    std::fs::write(primary.join(".git/worktrees/feature/index"), [0; 128])?;

    let result = Command::new(snapbox::cmd::cargo_bin!("git-tree"))
        .current_dir(primary)
        .args(JSON_ARGS)
        .assert()
        .code(1)
        .stdout_eq("");
    let stderr = std::str::from_utf8(&result.get_output().stderr)?;

    assert!(
        stderr.contains("could not read status for worktree"),
        "{stderr}"
    );

    Ok(())
}

#[test]
fn errors_use_stderr_and_return_a_failure_exit_code() -> gix_testtools::Result {
    let path = gix_testtools::tempfile::tempdir()?;

    let result = Command::new(snapbox::cmd::cargo_bin!("git-tree"))
        .current_dir(path.path())
        .args(JSON_ARGS)
        .assert()
        .code(1)
        .stdout_eq("");
    let stderr = std::str::from_utf8(&result.get_output().stderr)?;

    assert!(
        stderr.contains("--worktrees requires a Git repository"),
        "{stderr}"
    );

    Ok(())
}
