//! A branch of a repository on this Mac, read as a pull request would be: its head, the base it
//! is compared with, its commits and its files. Only reads; nothing here changes the repository.

use std::path::{Path, PathBuf};

use clusia_core::{FileDiff, LocalBranch};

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

/// A worktree of a repository, from `git worktree list --porcelain`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorktreeEntry {
    pub path: String,
    /// The branch checked out there (short name); `None` when detached or bare.
    pub branch: Option<String>,
    /// The repository's main checkout: the first entry git lists.
    pub main: bool,
}

/// Parses `git worktree list --porcelain`.
pub fn parse_worktrees(porcelain: &str) -> Vec<WorktreeEntry> {
    let mut out: Vec<WorktreeEntry> = Vec::new();
    for line in porcelain.lines() {
        if let Some(path) = line.strip_prefix("worktree ") {
            out.push(WorktreeEntry {
                path: path.to_string(),
                branch: None,
                main: out.is_empty(),
            });
        } else if let (Some(entry), Some(branch)) = (out.last_mut(), line.strip_prefix("branch ")) {
            entry.branch = Some(
                branch
                    .strip_prefix("refs/heads/")
                    .unwrap_or(branch)
                    .to_string(),
            );
        }
    }
    out
}

/// The worktrees of the repository that contains `repo`.
pub async fn worktrees(repo: &Path) -> Result<Vec<WorktreeEntry>, GitError> {
    git(repo, &["worktree", "list", "--porcelain"])
        .await
        .map(|out| parse_worktrees(&out))
}

/// The branch checked out at `path`; `None` when its HEAD is detached.
pub async fn current_branch(path: &Path) -> Option<String> {
    git(path, &["symbolic-ref", "--quiet", "--short", "HEAD"])
        .await
        .ok()
        .filter(|b| !b.is_empty())
}

/// The full ref `base` names: a local branch first, else a remote-tracking one.
async fn base_refname(repo: &Path, base: &str) -> Option<String> {
    if base.starts_with('-') {
        return None;
    }
    for full in [format!("refs/heads/{base}"), format!("refs/remotes/{base}")] {
        if verify(repo, &full).await.is_some() {
            return Some(full);
        }
    }
    None
}

const FIELD: char = '\u{1f}';

/// One `for-each-ref` line: name, sha, committer date, ahead-behind (may be empty), subject.
fn parse_branch_line(line: &str) -> Option<LocalBranch> {
    let mut parts = line.splitn(5, FIELD);
    let name = parts.next()?.to_string();
    let sha = parts.next()?.to_string();
    let committed = parts.next()?.trim().parse().unwrap_or(0);
    let mut counts = parts
        .next()?
        .split_whitespace()
        .map(|n| n.parse::<u32>().ok());
    let (ahead, behind) = (counts.next().flatten(), counts.next().flatten());
    let subject = parts.next().unwrap_or_default().to_string();
    Some(LocalBranch {
        name,
        sha,
        committed,
        subject,
        worktree: None,
        main_checkout: false,
        clusia: false,
        current: false,
        ahead,
        behind,
    })
}

/// Every local branch of the repository at `path`: its tip, the worktree that has it checked
/// out, whether it is the one checked out at `path`, and how far it is from `base` (counted
/// when git can, 2.41 and later). A worktree under `clusia_worktrees` is marked as Clúsia's.
/// Unsorted.
pub async fn local_branches(
    path: &Path,
    base: Option<&str>,
    clusia_worktrees: Option<&Path>,
) -> Result<Vec<LocalBranch>, GitError> {
    let fields = "%(refname:lstrip=2)%1f%(objectname)%1f%(committerdate:unix)%1f";
    let subject = "%1f%(contents:subject)";
    let base_ref = match base {
        Some(base) => base_refname(path, base).await,
        None => None,
    };
    let mut out = None;
    if let Some(base_ref) = &base_ref {
        let format = format!("--format={fields}%(ahead-behind:{base_ref}){subject}");
        out = git(path, &["for-each-ref", &format, "refs/heads"])
            .await
            .ok();
    }
    let out = match out {
        Some(out) => out,
        None => {
            let format = format!("--format={fields}{subject}");
            git(path, &["for-each-ref", &format, "refs/heads"]).await?
        }
    };
    let mut branches: Vec<LocalBranch> = out.lines().filter_map(parse_branch_line).collect();
    let canonical = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let clusia_dir = clusia_worktrees.map(canonical);
    let trees = worktrees(path).await.unwrap_or_default();
    let current = current_branch(path).await;
    for branch in &mut branches {
        if let Some(tree) = trees
            .iter()
            .find(|t| t.branch.as_deref() == Some(branch.name.as_str()))
        {
            branch.worktree = Some(tree.path.clone());
            branch.main_checkout = tree.main;
            branch.clusia = clusia_dir
                .as_ref()
                .is_some_and(|dir| canonical(Path::new(&tree.path)).starts_with(dir));
        }
        branch.current = current.as_deref() == Some(branch.name.as_str());
    }
    Ok(branches)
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

    #[tokio::test]
    async fn branches_say_where_they_are_checked_out() {
        let (dir, repo) = repo();
        sh(&repo, &["branch", "fix/typo", "main"]);
        let linked = dir.path().join("widgets-login");
        sh(
            &repo,
            &[
                "worktree",
                "add",
                "-q",
                linked.to_str().unwrap(),
                "feature/login",
            ],
        );
        let clusia = dir.path().join("clusia").join("worktrees");
        std::fs::create_dir_all(&clusia).unwrap();
        let theirs = clusia.join("review");
        sh(
            &repo,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                "in-clusia",
                theirs.to_str().unwrap(),
            ],
        );
        let all = local_branches(&repo, Some("main"), Some(&clusia))
            .await
            .unwrap();
        let by = |n: &str| all.iter().find(|b| b.name == n).unwrap();
        assert_eq!(all.len(), 4, "{all:?}");
        let main = by("main");
        assert!(main.current && main.main_checkout);
        assert_eq!(main.subject, "main moves on");
        assert_eq!((main.ahead, main.behind), (Some(0), Some(0)));
        let login = by("feature/login");
        assert!(!login.current && !login.main_checkout && !login.clusia);
        let at = std::fs::canonicalize(login.worktree.as_deref().unwrap()).unwrap();
        assert_eq!(at, std::fs::canonicalize(&linked).unwrap());
        assert_eq!((login.ahead, login.behind), (Some(2), Some(1)));
        assert_eq!(login.sha, sh(&repo, &["rev-parse", "feature/login"]));
        assert!(login.committed > 1_600_000_000);
        assert!(by("in-clusia").clusia, "Clúsia's checkout is marked");
        assert_eq!(by("fix/typo").worktree, None);

        let from_linked = local_branches(&linked, None, None).await.unwrap();
        let current: Vec<&str> = from_linked
            .iter()
            .filter(|b| b.current)
            .map(|b| b.name.as_str())
            .collect();
        assert_eq!(
            current,
            ["feature/login"],
            "the branch checked out where it was named"
        );
        assert!(
            from_linked.iter().all(|b| b.ahead.is_none()),
            "no base, no counts"
        );
        assert!(
            local_branches(&repo, Some("nope"), None).await.is_ok(),
            "an unknown base only drops the counts"
        );
    }

    #[test]
    fn porcelain_worktrees_parse() {
        let out = "worktree /Users/octo/widgets\nHEAD 1111\nbranch refs/heads/main\n\nworktree /Users/octo/w2\nHEAD 2222\ndetached\n\nworktree /Users/octo/w3\nHEAD 3333\nbranch refs/heads/feature/login\nlocked\n";
        let trees = parse_worktrees(out);
        assert_eq!(trees.len(), 3);
        assert!(trees[0].main && !trees[1].main);
        assert_eq!(trees[0].branch.as_deref(), Some("main"));
        assert_eq!(trees[1].branch, None);
        assert_eq!(trees[2].branch.as_deref(), Some("feature/login"));
        assert_eq!(trees[2].path, "/Users/octo/w3");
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
