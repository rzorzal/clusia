//! A branch of a repository on this Mac, read as a pull request would be: its head, the base it
//! is compared with, its commits and its files. Only reads; nothing here changes the repository.

use std::path::{Path, PathBuf};

use clusia_core::FileDiff;

use crate::diff::{reject_dash, require_object_id};
use crate::run::{GitError, git};

/// A file whose patch is longer than this is listed without it, as GitHub does for large files.
pub const MAX_PATCH_BYTES: usize = 512 * 1024;

/// The most commits a branch lists.
pub const MAX_COMMITS: usize = 500;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalCommit {
    pub sha: String,
    pub author: String,
    /// Author date, ISO 8601.
    pub date: String,
    pub subject: String,
}

/// The top-level directory of the repository (or linked worktree) that contains `path`.
pub async fn toplevel(path: &Path) -> Result<PathBuf, GitError> {
    git(path, &["rev-parse", "--show-toplevel"])
        .await
        .map(PathBuf::from)
}

async fn verify(repo: &Path, refname: &str) -> Option<String> {
    git(
        repo,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("{refname}^{{commit}}"),
        ],
    )
    .await
    .ok()
    .filter(|sha| !sha.is_empty())
}

fn missing(kind: &str, name: &str) -> GitError {
    GitError::Failed {
        args: String::new(),
        stderr: format!("no {kind} named {name:?} in this repository"),
    }
}

/// The commit of the local branch `branch`.
pub async fn branch_head(repo: &Path, branch: &str) -> Result<String, GitError> {
    reject_dash("branch", branch)?;
    verify(repo, &format!("refs/heads/{branch}"))
        .await
        .ok_or_else(|| missing("branch", branch))
}

/// The commit of `base`: a local branch first, else a remote-tracking branch (`origin/main`).
pub async fn base_tip(repo: &Path, base: &str) -> Result<String, GitError> {
    reject_dash("branch", base)?;
    if let Some(sha) = verify(repo, &format!("refs/heads/{base}")).await {
        return Ok(sha);
    }
    verify(repo, &format!("refs/remotes/{base}"))
        .await
        .ok_or_else(|| missing("base branch", base))
}

async fn has_branch(repo: &Path, branch: &str) -> bool {
    verify(repo, &format!("refs/heads/{branch}"))
        .await
        .is_some()
}

/// The branch a branch is compared with when none is named: the local copy of the remote's
/// default branch (`origin/HEAD`), else that remote-tracking branch, else `main`, else `master`.
pub async fn default_base(repo: &Path) -> Option<String> {
    if let Ok(remote_head) = git(
        repo,
        &[
            "symbolic-ref",
            "--quiet",
            "--short",
            "refs/remotes/origin/HEAD",
        ],
    )
    .await
        && let Some(name) = remote_head.strip_prefix("origin/")
    {
        if has_branch(repo, name).await {
            return Some(name.to_string());
        }
        return Some(remote_head);
    }
    for name in ["main", "master"] {
        if has_branch(repo, name).await {
            return Some(name.to_string());
        }
    }
    None
}

/// The commits on `head` that `base` does not have, oldest first (at most [`MAX_COMMITS`], the
/// newest ones).
pub async fn commits_between(
    repo: &Path,
    base: &str,
    head: &str,
) -> Result<Vec<LocalCommit>, GitError> {
    require_object_id(base)?;
    require_object_id(head)?;
    let max = format!("--max-count={MAX_COMMITS}");
    let range = format!("{base}..{head}");
    let out = git(
        repo,
        &[
            "log",
            "--no-color",
            &max,
            "--format=%H%x1f%an%x1f%aI%x1f%s",
            &range,
            "--",
        ],
    )
    .await?;
    let mut commits: Vec<LocalCommit> = out
        .lines()
        .filter_map(|line| {
            let mut parts = line.splitn(4, '\u{1f}');
            Some(LocalCommit {
                sha: parts.next()?.to_string(),
                author: parts.next()?.to_string(),
                date: parts.next()?.to_string(),
                subject: parts.next().unwrap_or_default().to_string(),
            })
        })
        .collect();
    commits.reverse();
    Ok(commits)
}

/// The files `head` changes since `merge_base`, as GitHub lists a pull request's files.
pub async fn branch_files(
    repo: &Path,
    merge_base: &str,
    head: &str,
) -> Result<Vec<FileDiff>, GitError> {
    require_object_id(merge_base)?;
    require_object_id(head)?;
    let diff = git(
        repo,
        &[
            "-c",
            "core.quotePath=false",
            "diff",
            "-U3",
            "-M",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "--src-prefix=a/",
            "--dst-prefix=b/",
            merge_base,
            head,
            "--",
        ],
    )
    .await?;
    Ok(parse_files(&diff))
}

/// Splits a `git diff` into files: status, paths, counts and the hunks (from the first `@@`).
pub fn parse_files(diff: &str) -> Vec<FileDiff> {
    let mut files = Vec::new();
    let mut section: Vec<&str> = Vec::new();
    for line in diff.lines() {
        if line.starts_with("diff --git ") && !section.is_empty() {
            files.extend(parse_section(&section));
            section.clear();
        }
        section.push(line);
    }
    if !section.is_empty() {
        files.extend(parse_section(&section));
    }
    files
}

fn unquote(path: &str) -> String {
    path.strip_prefix('"')
        .and_then(|p| p.strip_suffix('"'))
        .unwrap_or(path)
        .to_string()
}

/// The path after `prefix` on a `---`/`+++` line; `None` for `/dev/null`.
fn side_path(line: &str, prefix: &str) -> Option<String> {
    let path = unquote(line.trim_end_matches('\t'));
    path.strip_prefix(prefix).map(str::to_string)
}

/// `a/x b/x` → `x`, for a header with no `---`/`+++` lines (binary or mode-only changes).
fn header_path(header: &str) -> Option<String> {
    let rest = header.strip_prefix("diff --git ")?;
    let half = rest.len().checked_sub(1)? / 2;
    let (old, new) = (rest.get(..half)?, rest.get(half + 1..)?);
    match (old.strip_prefix("a/"), new.strip_prefix("b/")) {
        (Some(o), Some(n)) if o == n => Some(n.to_string()),
        _ => rest.rsplit_once(" b/").map(|(_, n)| unquote(n)),
    }
}

fn parse_section(lines: &[&str]) -> Option<FileDiff> {
    let header = *lines.first()?;
    if !header.starts_with("diff --git ") {
        return None;
    }
    let hunks_at = lines.iter().position(|l| l.starts_with("@@"));
    let head_lines = &lines[..hunks_at.unwrap_or(lines.len())];
    let (mut old, mut new) = (None, None);
    let (mut status, mut renamed_from, mut binary) = ("modified", None, false);
    for line in head_lines.iter().skip(1) {
        if line.starts_with("new file mode") {
            status = "added";
        } else if line.starts_with("deleted file mode") {
            status = "removed";
        } else if let Some(from) = line.strip_prefix("rename from ") {
            status = "renamed";
            renamed_from = Some(unquote(from));
        } else if let Some(from) = line.strip_prefix("copy from ") {
            status = "copied";
            renamed_from = Some(unquote(from));
        } else if let Some(path) = line.strip_prefix("rename to ") {
            new = Some(unquote(path));
        } else if let Some(path) = line.strip_prefix("copy to ") {
            new = Some(unquote(path));
        } else if let Some(path) = line.strip_prefix("--- ") {
            old = side_path(path, "a/");
        } else if let Some(path) = line.strip_prefix("+++ ") {
            new = side_path(path, "b/").or(new);
        } else if line.starts_with("Binary files ") {
            binary = true;
        }
    }
    let path = new
        .or_else(|| old.clone())
        .or_else(|| header_path(header))?;
    let previous_path = renamed_from.filter(|from| from != &path);
    let (mut additions, mut deletions) = (0, 0);
    let patch = hunks_at.map(|at| {
        for line in &lines[at..] {
            if line.starts_with('+') {
                additions += 1;
            } else if line.starts_with('-') {
                deletions += 1;
            }
        }
        lines[at..].join("\n")
    });
    let patch = patch.filter(|p| !binary && p.len() <= MAX_PATCH_BYTES);
    Some(FileDiff {
        path,
        previous_path,
        status: status.to_string(),
        additions,
        deletions,
        patch,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    fn sh(dir: &Path, args: &[&str]) -> String {
        let out = Command::new("git")
            .args([
                "-c",
                "user.name=Octo",
                "-c",
                "user.email=octo@example.com",
                "-c",
                "init.defaultBranch=main",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap();
        assert!(out.status.success(), "{args:?}: {out:?}");
        String::from_utf8(out.stdout).unwrap().trim().to_string()
    }

    /// `main` with two files, then `feature` changing one, adding one, renaming one; `main`
    /// moves on after the branch starts.
    fn repo() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().join("widgets");
        std::fs::create_dir(&repo).unwrap();
        sh(&repo, &["init", "-q"]);
        std::fs::write(repo.join("lib.rs"), "fn a() {}\nfn b() {}\n").unwrap();
        std::fs::write(repo.join("old.txt"), "one\ntwo\nthree\nfour\n").unwrap();
        sh(&repo, &["add", "."]);
        sh(&repo, &["commit", "-qm", "init"]);
        sh(&repo, &["checkout", "-qb", "feature/login"]);
        std::fs::write(repo.join("lib.rs"), "fn a() {}\nfn c() {}\n").unwrap();
        std::fs::write(repo.join("new.rs"), "pub fn login() {}\n").unwrap();
        sh(&repo, &["mv", "old.txt", "renamed.txt"]);
        sh(&repo, &["add", "."]);
        sh(&repo, &["commit", "-qm", "feat: log in"]);
        std::fs::write(repo.join("new.rs"), "pub fn login() {}\npub fn out() {}\n").unwrap();
        sh(&repo, &["commit", "-qam", "feat: log out"]);
        sh(&repo, &["checkout", "-q", "main"]);
        std::fs::write(repo.join("main.txt"), "later\n").unwrap();
        sh(&repo, &["add", "."]);
        sh(&repo, &["commit", "-qm", "main moves on"]);
        (dir, repo)
    }

    #[tokio::test]
    async fn a_branch_reads_like_a_pull_request() {
        let (_dir, repo) = repo();
        let head = branch_head(&repo, "feature/login").await.unwrap();
        let base = base_tip(&repo, "main").await.unwrap();
        assert_eq!(head, sh(&repo, &["rev-parse", "feature/login"]));
        assert_eq!(default_base(&repo).await.as_deref(), Some("main"));
        let mb = crate::merge_base(&repo, &base, &head).await.unwrap();
        assert_ne!(mb, base, "main moved after the branch started");

        let files = branch_files(&repo, &mb, &head).await.unwrap();
        let by = |p: &str| files.iter().find(|f| f.path == p).unwrap();
        assert_eq!(files.len(), 3, "{files:?}");
        assert!(
            files.iter().all(|f| f.path != "main.txt"),
            "base-only change"
        );
        let lib = by("lib.rs");
        assert_eq!(
            (lib.status.as_str(), lib.additions, lib.deletions),
            ("modified", 1, 1)
        );
        assert!(lib.patch.as_deref().unwrap().starts_with("@@ -1,2 +1,2 @@"));
        let new = by("new.rs");
        assert_eq!((new.status.as_str(), new.additions), ("added", 2));
        let renamed = by("renamed.txt");
        assert_eq!(renamed.status, "renamed");
        assert_eq!(renamed.previous_path.as_deref(), Some("old.txt"));
        assert_eq!(renamed.patch, None, "a pure rename has no hunks");

        let commits = commits_between(&repo, &base, &head).await.unwrap();
        let subjects: Vec<&str> = commits.iter().map(|c| c.subject.as_str()).collect();
        assert_eq!(subjects, ["feat: log in", "feat: log out"]);
        assert_eq!(commits[1].sha, head);
        assert_eq!(commits[0].author, "Octo");
    }

    #[tokio::test]
    async fn missing_branches_and_options_are_refused() {
        let (_dir, repo) = repo();
        let e = branch_head(&repo, "nope").await.unwrap_err().to_string();
        assert!(e.contains("no branch named \"nope\""), "{e}");
        assert!(branch_head(&repo, "--output=x").await.is_err());
        assert!(base_tip(&repo, "-x").await.is_err());
        let e = base_tip(&repo, "origin/main")
            .await
            .unwrap_err()
            .to_string();
        assert!(e.contains("no base branch named"), "{e}");
        let nested = repo.join("sub");
        std::fs::create_dir(&nested).unwrap();
        assert_eq!(
            toplevel(&nested).await.unwrap().canonicalize().unwrap(),
            repo.canonicalize().unwrap()
        );
    }

    #[test]
    fn binary_and_mode_changes_have_no_patch() {
        let diff = "diff --git a/img.png b/img.png\nindex 1..2 100644\nBinary files a/img.png and b/img.png differ\ndiff --git a/run.sh b/run.sh\nold mode 100644\nnew mode 100755\n";
        let files = parse_files(diff);
        assert_eq!(files.len(), 2);
        assert_eq!(
            (files[0].path.as_str(), files[0].patch.as_deref()),
            ("img.png", None)
        );
        assert_eq!(files[1].path, "run.sh");
        assert_eq!(files[1].status, "modified");
    }

    #[test]
    fn a_deleted_file_keeps_its_path() {
        let diff = "diff --git a/gone.rs b/gone.rs\ndeleted file mode 100644\nindex 1..0\n--- a/gone.rs\n+++ /dev/null\n@@ -1 +0,0 @@\n-fn gone() {}";
        let f = &parse_files(diff)[0];
        assert_eq!(
            (f.path.as_str(), f.status.as_str(), f.deletions),
            ("gone.rs", "removed", 1)
        );
        assert_eq!(f.patch.as_deref(), Some("@@ -1 +0,0 @@\n-fn gone() {}"));
    }
}
