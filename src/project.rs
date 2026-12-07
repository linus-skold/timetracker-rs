//! The project a caller means when it names none. One rule for every caller; the
//! skill and its activity hook state the same order.

use std::path::Path;
use std::process::Command;

/// `$TT_PROJECT` if not empty; else the main repo's directory name, which is right
/// inside a worktree; else the top-level directory name; else the working directory name.
pub fn default_project() -> Option<String> {
    let working_dir = std::env::current_dir().ok();
    project_in(std::env::var("TT_PROJECT").ok(), working_dir.as_deref())
}

/// [`default_project`] with the environment and the directory given.
pub fn project_in(env_project: Option<String>, working_dir: Option<&Path>) -> Option<String> {
    env_project
        .filter(|project| !project.is_empty())
        .or_else(|| {
            let dir = working_dir?;
            main_repo_name(dir)
                .or_else(|| top_level_name(dir))
                .or_else(|| directory_name(dir))
        })
}

/// The directory that holds the shared `.git`: the main repo, whichever worktree `dir` is in.
fn main_repo_name(dir: &Path) -> Option<String> {
    let common = git_path(dir, "--git-common-dir")?;
    // A submodule's or bare repo's common dir is not `<repo>/.git`.
    if common.file_name()? != ".git" {
        return None;
    }
    directory_name(common.parent()?)
}

fn top_level_name(dir: &Path) -> Option<String> {
    directory_name(&git_path(dir, "--show-toplevel")?)
}

fn directory_name(dir: &Path) -> Option<String> {
    let name = dir.file_name()?.to_string_lossy().into_owned();
    (!name.is_empty()).then_some(name)
}

/// The variables that point git at a repository. A caller's value (a git hook sets
/// them) would answer for the wrong repo, so no git call here inherits them.
pub const REPO_LOCATION_VARS: [&str; 6] = [
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_COMMON_DIR",
    "GIT_INDEX_FILE",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
];

/// One `git rev-parse` path answer. Any git failure is `None`: the caller falls through.
fn git_path(dir: &Path, flag: &str) -> Option<std::path::PathBuf> {
    let mut command = Command::new("git");
    for var in REPO_LOCATION_VARS {
        command.env_remove(var);
    }
    let output = command
        .args(["rev-parse", "--path-format=absolute", flag])
        .current_dir(dir)
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8(output.stdout).ok()?;
    let line = text.trim();
    (!line.is_empty()).then(|| line.into())
}

#[cfg(test)]
mod tests;
