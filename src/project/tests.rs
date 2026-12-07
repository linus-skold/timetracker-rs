use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::project_in;

fn git(dir: &Path, args: &[&str]) {
    let status = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
        .args(args)
        .current_dir(dir)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .expect("git runs");
    assert!(status.success(), "git {args:?}");
}

/// A scratch directory holding a repo named `name` with one commit.
fn repo(case: &str, name: &str) -> (PathBuf, PathBuf) {
    let root = std::env::temp_dir().join(format!("tt-project-test-{case}"));
    let _ = fs::remove_dir_all(&root);
    let main = root.join(name);
    fs::create_dir_all(&main).unwrap();
    git(&main, &["init", "-q"]);
    git(&main, &["commit", "-q", "--allow-empty", "-m", "first"]);
    (root, main)
}

#[test]
fn the_env_project_wins_over_the_repo() {
    let (_root, main) = repo("env", "the-repo");
    assert_eq!(
        project_in(Some("billed".into()), Some(&main)).as_deref(),
        Some("billed")
    );
}

#[test]
fn an_empty_env_project_is_unset() {
    let (_root, main) = repo("empty-env", "the-repo");
    assert_eq!(
        project_in(Some(String::new()), Some(&main)).as_deref(),
        Some("the-repo")
    );
}

#[test]
fn a_subdirectory_resolves_to_the_repo_name() {
    let (_root, main) = repo("subdir", "the-repo");
    let sub = main.join("src").join("deep");
    fs::create_dir_all(&sub).unwrap();
    assert_eq!(project_in(None, Some(&sub)).as_deref(), Some("the-repo"));
}

#[test]
fn a_worktree_resolves_to_the_main_repo_name() {
    let (root, main) = repo("worktree", "the-repo");
    let tree = root.join("feat-something");
    git(&main, &["worktree", "add", "-q", tree.to_str().unwrap()]);
    assert_eq!(project_in(None, Some(&tree)).as_deref(), Some("the-repo"));
}

#[test]
fn a_directory_outside_git_resolves_to_its_own_name() {
    let root = std::env::temp_dir()
        .join("tt-project-test-plain")
        .join("plain-dir");
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    assert_eq!(project_in(None, Some(&root)).as_deref(), Some("plain-dir"));
}

#[test]
fn no_directory_and_no_env_is_no_project() {
    assert_eq!(project_in(None, None), None);
}
