use gix_testtools::tempfile::tempdir;
use snapbox::cmd::Command;

#[test]
fn no_git_repo() -> gix_testtools::Result {
    let empty_dir = tempdir()?;

    Command::new(snapbox::cmd::cargo_bin!("git-tree"))
        .current_dir(empty_dir.path())
        .assert()
        .code(1)
        .stdout_eq("")
        .stderr_eq(
            "no Git repository found at \".\", you might want to try running git-tree with \
            `--depth`, see `git-tree --help` for details: [..]\n",
        );

    Ok(())
}

#[test]
fn no_git_repo_with_depth() -> gix_testtools::Result {
    let dir = tempdir()?;
    std::fs::create_dir(dir.path().join("plain"))?;

    Command::new(snapbox::cmd::cargo_bin!("git-tree"))
        .current_dir(dir.path())
        .args(["--depth", "1"])
        .assert()
        .success()
        .stdout_eq(".\n\n")
        .stderr_eq("");

    Ok(())
}
