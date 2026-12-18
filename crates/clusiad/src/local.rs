//! Local reviews: a branch of a repository on this Mac reviewed like a pull request. The diff,
//! the title and the description come from the repository itself; GitHub is never asked.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use clusia_core::{
    FileDiff, LocalBranches, LocalReview, MAX_LISTED_BRANCHES, PrConversation, PrDetail, PrRef,
    PrSummary,
};
use clusia_git::{
    LocalCommit, base_tip, branch_files, branch_head, commits_between, default_base,
    ensure_worktree, local_branches, merge_base, toplevel,
};
use clusia_protocol::{ErrorCode, LoadStepKind, Outcome, ProtocolError, Reply, StepStatus};
use clusia_store::{load_local_reviews, save_local_reviews};

use crate::reviews::{Opened, bad_request, step};
use crate::state::Shared;

fn internal(message: String) -> Outcome {
    Outcome::Err(ProtocolError::new(ErrorCode::Internal, message))
}

fn git_error(message: impl Into<String>) -> Outcome {
    Outcome::Err(ProtocolError::new(ErrorCode::Git, message))
}

/// `AddLocalReview`: checks that `branch` and the base exist in the repository at `path` and
/// answers the local review that stands for them, made when there is none.
pub(crate) async fn add(shared: &Shared, path: &str, branch: &str, base: Option<&str>) -> Outcome {
    let path = Path::new(path);
    if !path.is_absolute() {
        return bad_request(format!("{} is not an absolute path", path.display()));
    }
    let repo = match toplevel(path).await {
        Ok(top) => tokio::fs::canonicalize(&top).await.unwrap_or(top),
        Err(_) => {
            return bad_request(format!("{} is not inside a git repository", path.display()));
        }
    };
    if let Err(e) = branch_head(&repo, branch).await {
        return bad_request(e.to_string());
    }
    let base = match base {
        Some(base) => base.to_string(),
        None => match default_base(&repo).await {
            Some(base) => base,
            None => {
                return bad_request(
                    "Cannot tell which branch to compare with: name one with --base",
                );
            }
        },
    };
    if let Err(e) = base_tip(&repo, &base).await {
        return bad_request(e.to_string());
    }
    if base == branch {
        return bad_request(format!(
            "{branch} is its own base: pick another branch, or another base with --base"
        ));
    }
    let repo_text = repo.display().to_string();
    let name = repo
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    // The worktree lock also serializes the writes of the list.
    let _serialized = shared.worktree_lock.lock().await;
    let mut list = match load_local_reviews(&shared.paths) {
        Ok(list) => list,
        Err(e) => return internal(format!("cannot read the local reviews: {e}")),
    };
    let pr = list.add(&repo_text, &name, branch, &base);
    if let Err(e) = save_local_reviews(&shared.paths, &list) {
        return internal(format!("cannot save the local reviews: {e}"));
    }
    match list.get(&pr) {
        Some(entry) => Outcome::Ok(Reply::Local(entry.clone())),
        None => internal(format!("{pr} was not kept")),
    }
}

/// `ListLocalBranches`: the local branches of the repository at `path`, the current one first,
/// then those checked out in the user's worktrees, then the rest by their last commit; at most
/// [`MAX_LISTED_BRANCHES`]. Clúsia's own review checkouts are marked as such.
pub(crate) async fn branches(shared: &Shared, path: &str) -> Outcome {
    let path = Path::new(path);
    if !path.is_absolute() {
        return bad_request(format!("{} is not an absolute path", path.display()));
    }
    let repo = match toplevel(path).await {
        Ok(top) => tokio::fs::canonicalize(&top).await.unwrap_or(top),
        Err(_) => {
            return bad_request(format!("{} is not inside a git repository", path.display()));
        }
    };
    let base = default_base(&repo).await;
    let worktrees_dir = shared.paths.worktrees_dir();
    match local_branches(path, base.as_deref(), Some(&worktrees_dir)).await {
        Ok(all) => Outcome::Ok(Reply::Branches(LocalBranches::listed(
            repo.display().to_string(),
            base,
            all,
            MAX_LISTED_BRANCHES,
        ))),
        Err(e) => git_error(format!("cannot list the branches: {e}")),
    }
}

/// The repository and branch `pr` stands for.
#[allow(clippy::result_large_err)] // `Outcome` is the handlers' error currency
pub(crate) fn entry(shared: &Shared, pr: &PrRef) -> Result<LocalReview, Outcome> {
    let list = load_local_reviews(&shared.paths)
        .map_err(|e| internal(format!("cannot read the local reviews: {e}")))?;
    list.get(pr).cloned().ok_or_else(|| {
        Outcome::Err(ProtocolError::new(
            ErrorCode::NotFound,
            format!("{pr} is not a local review on this Mac; name its branch again with `clusia open --branch`"),
        ))
    })
}

/// The branch as a pull request would describe it, with its files.
pub(crate) struct Branch {
    pub(crate) repo: PathBuf,
    pub(crate) detail: PrDetail,
    pub(crate) files: Vec<FileDiff>,
}

/// One commit as the description lists it.
fn commit_line(c: &LocalCommit) -> String {
    let short: String = c.sha.chars().take(7).collect();
    format!("- {} ({short})", c.subject)
}

/// Title: the only commit's subject, else the branch name. Description: the commits.
fn describe(entry: &LocalReview, commits: &[LocalCommit]) -> (String, String) {
    let title = match commits {
        [only] => only.subject.clone(),
        _ => entry.branch.clone(),
    };
    let body = if commits.is_empty() {
        format!(
            "`{}` has no commits that `{}` does not have.",
            entry.branch, entry.base
        )
    } else {
        let lines: Vec<String> = commits.iter().map(commit_line).collect();
        format!(
            "Local branch `{}` compared with `{}`. Commits:\n\n{}",
            entry.branch,
            entry.base,
            lines.join("\n")
        )
    };
    (title, body)
}

/// Reads the branch of `pr` now: its head, its base, the merge base and the files in between.
#[allow(clippy::result_large_err)] // `Outcome` is the handlers' error currency
pub(crate) async fn read(shared: &Shared, pr: &PrRef) -> Result<Branch, Outcome> {
    let entry = entry(shared, pr)?;
    let repo = PathBuf::from(&entry.repo);
    if !repo.is_dir() {
        return Err(git_error(format!(
            "{} is gone; the local review cannot be read",
            entry.repo
        )));
    }
    let head = branch_head(&repo, &entry.branch)
        .await
        .map_err(|e| git_error(e.to_string()))?;
    let base = base_tip(&repo, &entry.base)
        .await
        .map_err(|e| git_error(e.to_string()))?;
    let mb = merge_base(&repo, &base, &head).await.map_err(|_| {
        git_error(format!(
            "{} and {} share no history",
            entry.branch, entry.base
        ))
    })?;
    let files = branch_files(&repo, &mb, &head)
        .await
        .map_err(|e| git_error(e.to_string()))?;
    let commits = commits_between(&repo, &base, &head)
        .await
        .map_err(|e| git_error(e.to_string()))?;
    let (title, body) = describe(&entry, &commits);
    let newest = commits.last();
    let detail = PrDetail {
        summary: PrSummary {
            pr: pr.clone(),
            title,
            author: newest.map(|c| c.author.clone()).unwrap_or_default(),
            url: String::new(),
            draft: false,
            updated_at: newest.map(|c| c.date.clone()).unwrap_or_default(),
            comments: 0,
            requested_at: None,
            attention: Default::default(),
        },
        base_ref: entry.base.clone(),
        head_ref: entry.branch.clone(),
        base_sha: base,
        head_sha: head,
        additions: files.iter().map(|f| f.additions).sum(),
        deletions: files.iter().map(|f| f.deletions).sum(),
        changed_files: files.len() as u64,
        clone_url: entry.repo.clone(),
        closed: false,
        merged: false,
        body,
    };
    Ok(Branch {
        repo,
        detail,
        files,
    })
}

/// The open of a local review: the branch is read from its repository and checked out
/// (detached) in Clúsia's worktree for it. The user's working tree and branches are untouched.
#[allow(clippy::result_large_err)] // `Outcome` is the handlers' error currency
pub(crate) async fn open(shared: &Shared, pr: &PrRef) -> Result<(Opened, PrDetail), Outcome> {
    step(shared, pr, LoadStepKind::Repo, StepStatus::Running, None);
    let branch = match read(shared, pr).await {
        Ok(branch) => branch,
        Err(out) => {
            let message = match &out {
                Outcome::Err(e) => Some(e.message.clone()),
                Outcome::Ok(_) => None,
            };
            step(shared, pr, LoadStepKind::Repo, StepStatus::Failed, message);
            return Err(out);
        }
    };
    shared.touch(pr);
    let worktree = shared.paths.worktree_for(pr);
    let checkout = {
        let _serialized = shared.worktree_lock.lock().await;
        ensure_worktree(&branch.repo, &worktree, &branch.detail.head_sha).await
    };
    if let Err(e) = checkout {
        step(
            shared,
            pr,
            LoadStepKind::Repo,
            StepStatus::Failed,
            Some(e.to_string()),
        );
        return Err(git_error(e.to_string()));
    }
    step(
        shared,
        pr,
        LoadStepKind::Repo,
        StepStatus::Done,
        Some(branch.repo.display().to_string()),
    );
    step(
        shared,
        pr,
        LoadStepKind::Branch,
        StepStatus::Done,
        Some(worktree.display().to_string()),
    );
    let files = Arc::new(branch.files);
    shared
        .files_cache
        .lock()
        .await
        .insert(pr.clone(), (branch.detail.head_sha.clone(), files.clone()));
    step(
        shared,
        pr,
        LoadStepKind::Pr,
        StepStatus::Done,
        Some(format!("{} files", files.len())),
    );
    Ok((
        Opened {
            worktree: worktree.display().to_string(),
            repo: branch.repo,
            files,
            conversation: PrConversation::default(),
            checks: None,
            check_runs: Vec::new(),
            viewer: None,
            cache_saved: false,
        },
        branch.detail,
    ))
}

/// The files of `pr` at `head`, read again from its repository. `Err` when the branch has moved
/// on since: the caller's head is no longer the branch's.
#[allow(clippy::result_large_err)] // `Outcome` is the handlers' error currency
pub(crate) async fn files_at(
    shared: &Shared,
    pr: &PrRef,
    head: &str,
) -> Result<Arc<Vec<FileDiff>>, Outcome> {
    let branch = read(shared, pr).await?;
    if branch.detail.head_sha != head {
        return Err(Outcome::Err(ProtocolError::new(
            ErrorCode::Conflict,
            "the branch moved since the review opened; open it again",
        )));
    }
    let files = Arc::new(branch.files);
    shared
        .files_cache
        .lock()
        .await
        .insert(pr.clone(), (head.to_string(), files.clone()));
    Ok(files)
}

/// `GetDiff` of a local review: the branch's files now.
pub(crate) async fn diff(shared: &Shared, pr: &PrRef) -> Outcome {
    match read(shared, pr).await {
        Ok(branch) => {
            shared.files_cache.lock().await.insert(
                pr.clone(),
                (
                    branch.detail.head_sha.clone(),
                    Arc::new(branch.files.clone()),
                ),
            );
            Outcome::Ok(Reply::Diff(branch.files))
        }
        Err(out) => out,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry() -> LocalReview {
        LocalReview {
            pr: "_local/widgets#1000000001".parse().unwrap(),
            repo: "/Users/octo/widgets".into(),
            branch: "feature/login".into(),
            base: "main".into(),
        }
    }

    fn commit(subject: &str) -> LocalCommit {
        LocalCommit {
            sha: "0123456789abcdef0123456789abcdef01234567".into(),
            author: "Octo".into(),
            date: "2026-12-01T10:00:00+00:00".into(),
            subject: subject.into(),
        }
    }

    #[test]
    fn one_commit_names_the_review_and_more_take_the_branch_name() {
        let (title, body) = describe(&entry(), &[commit("feat: log in")]);
        assert_eq!(title, "feat: log in");
        assert_eq!(
            body,
            "Local branch `feature/login` compared with `main`. Commits:\n\n- feat: log in (0123456)"
        );
        let (title, _) = describe(&entry(), &[commit("a"), commit("b")]);
        assert_eq!(title, "feature/login");
        let (title, body) = describe(&entry(), &[]);
        assert_eq!(title, "feature/login");
        assert_eq!(
            body,
            "`feature/login` has no commits that `main` does not have."
        );
    }
}
