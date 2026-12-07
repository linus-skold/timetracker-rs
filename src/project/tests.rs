use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};

use super::{REPO_LOCATION_VARS, project_in};

/// A unique scratch directory, removed when the test ends.
struct Scratch(PathBuf);

impl Scratch {
    fn new(case: &str) -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let unique = format!(
            "tt-project-test-{case}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let root = std::env::temp_dir().join(unique);
        fs::create_dir_all(&root).unwrap();
        Scratch(root)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn git(dir: &Path, args: &[&str]) {
    let mut command = Command::new("git");
    for var in REPO_LOCATION_VARS {
        command.env_remove(var);
    }
    let status = command
        .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
        .args(args)
        .current_dir(dir)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .expect("git runs");
    assert!(status.success(), "git {args:?}");
}

/// A repo named `the-repo` with one commit, under a scratch root.
fn repo(case: &str) -> (Scratch, PathBuf) {
    let scratch = Scratch::new(case);
    let main = scratch.0.join("the-repo");
    fs::create_dir_all(&main).unwrap();
    git(&main, &["init", "-q"]);
    git(&main, &["commit", "-q", "--allow-empty", "-m", "first"]);
    (scratch, main)
}

#[test]
fn the_env_project_wins_over_the_repo() {
    let (_scratch, main) = repo("env");
    assert_eq!(
        project_in(Some("billed".into()), Some(&main)).as_deref(),
        Some("billed")
    );
}

#[test]
fn an_empty_env_project_is_unset() {
    let (_scratch, main) = repo("empty-env");
    assert_eq!(
        project_in(Some(String::new()), Some(&main)).as_deref(),
        Some("the-repo")
    );
}

#[test]
fn a_subdirectory_resolves_to_the_repo_name() {
    let (_scratch, main) = repo("subdir");
    let sub = main.join("src").join("deep");
    fs::create_dir_all(&sub).unwrap();
    assert_eq!(project_in(None, Some(&sub)).as_deref(), Some("the-repo"));
}

#[test]
fn a_worktree_resolves_to_the_main_repo_name() {
    let (scratch, main) = repo("worktree");
    let tree = scratch.0.join("feat-something");
    git(&main, &["worktree", "add", "-q", tree.to_str().unwrap()]);
    assert_eq!(project_in(None, Some(&tree)).as_deref(), Some("the-repo"));
}

#[test]
fn a_directory_outside_git_resolves_to_its_own_name() {
    let scratch = Scratch::new("plain");
    let plain = scratch.0.join("plain-dir");
    fs::create_dir_all(&plain).unwrap();
    assert_eq!(project_in(None, Some(&plain)).as_deref(), Some("plain-dir"));
}

#[test]
fn no_directory_and_no_env_is_no_project() {
    assert_eq!(project_in(None, None), None);
}
