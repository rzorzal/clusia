//! Local reviews: a branch of a repository on this Mac, reviewed like a pull request that does
//! not exist. Each one is a [`PrRef`] owned by [`LOCAL_OWNER`]; this list says which repository
//! and branch it stands for.

use serde::{Deserialize, Serialize};

use crate::pr::{LOCAL_FIRST, LOCAL_OWNER, PrRef};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalReview {
    pub pr: PrRef,
    /// The repository's top-level directory, absolute.
    pub repo: String,
    /// The branch under review (`refs/heads/<branch>`).
    pub branch: String,
    /// What the branch is compared with: a local branch, or a remote-tracking one such as
    /// `origin/main`.
    pub base: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct LocalReviews {
    /// The number the next local review gets; numbers are never reused.
    #[serde(default)]
    pub next: u64,
    #[serde(default)]
    pub entries: Vec<LocalReview>,
}

impl LocalReviews {
    pub fn get(&self, pr: &PrRef) -> Option<&LocalReview> {
        self.entries.iter().find(|e| &e.pr == pr)
    }

    /// The review of `branch` in `repo`, made when there is none. One branch of one repository
    /// is one review whatever its base: a new base only replaces the old one.
    pub fn add(&mut self, repo: &str, repo_name: &str, branch: &str, base: &str) -> PrRef {
        if let Some(entry) = self
            .entries
            .iter_mut()
            .find(|e| e.repo == repo && e.branch == branch)
        {
            entry.base = base.to_string();
            return entry.pr.clone();
        }
        let taken = self.entries.iter().map(|e| e.pr.number).max().unwrap_or(0);
        let number = self.next.max(taken + 1).max(LOCAL_FIRST);
        self.next = number + 1;
        let pr = PrRef::new(LOCAL_OWNER, local_repo_name(repo_name), number)
            .expect("a sanitized name and a positive number make a valid ref");
        self.entries.push(LocalReview {
            pr: pr.clone(),
            repo: repo.to_string(),
            branch: branch.to_string(),
            base: base.to_string(),
        });
        pr
    }
}

/// The most branches [`LocalBranches::listed`] keeps; the rest are counted in `left_out`.
pub const MAX_LISTED_BRANCHES: usize = 200;

/// A local branch of a repository, as the branch picker lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalBranch {
    /// The short name (`feature/login`).
    pub name: String,
    pub sha: String,
    /// The tip's committer date, seconds since the epoch.
    pub committed: i64,
    /// The tip's subject, as written in the repository: untrusted text.
    pub subject: String,
    /// The worktree it is checked out in, absolute; `None` when no worktree has it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree: Option<String>,
    /// The worktree is the repository's main checkout rather than a linked one.
    #[serde(default)]
    pub main_checkout: bool,
    /// The worktree is one of Clúsia's own review checkouts.
    #[serde(default)]
    pub clusia: bool,
    /// The branch checked out where the repository was named.
    #[serde(default)]
    pub current: bool,
    /// Commits the branch has that the base does not; `None` when not counted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ahead: Option<u32>,
    /// Commits the base has that the branch does not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub behind: Option<u32>,
}

impl LocalBranch {
    /// Checked out in a worktree the user made: the main checkout or a linked one, not Clúsia's.
    pub fn in_user_worktree(&self) -> bool {
        self.worktree.is_some() && !self.clusia
    }
}

/// A repository's local branches, in the order the picker shows them.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct LocalBranches {
    /// The repository's top-level directory, absolute.
    pub repo: String,
    /// The branch a picked branch is compared with, and ahead/behind are counted against.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    pub branches: Vec<LocalBranch>,
    /// Branches past [`MAX_LISTED_BRANCHES`], the least recently committed.
    #[serde(default)]
    pub left_out: usize,
}

impl LocalBranches {
    /// The current branch first, then the branches checked out in the user's worktrees, then
    /// the rest; newest commit first within each, then by name. At most `cap` are kept.
    pub fn listed(
        repo: String,
        base: Option<String>,
        mut branches: Vec<LocalBranch>,
        cap: usize,
    ) -> Self {
        branches.sort_by(|a, b| {
            let rank = |b: &LocalBranch| (!b.current, !b.in_user_worktree());
            rank(a)
                .cmp(&rank(b))
                .then(b.committed.cmp(&a.committed))
                .then_with(|| a.name.cmp(&b.name))
        });
        let left_out = branches.len().saturating_sub(cap);
        branches.truncate(cap);
        Self {
            repo,
            base,
            branches,
            left_out,
        }
    }
}

/// A repository directory's name as the `repo` of a [`PrRef`]: characters a GitHub repository
/// name cannot hold become `-`, and a name with nothing left is `repo`.
pub fn local_repo_name(dir_name: &str) -> String {
    let name: String = dir_name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '-'
            }
        })
        .take(100)
        .collect();
    let name = name.trim_matches('-');
    if name.is_empty() || name.chars().all(|c| c == '.') {
        "repo".to_string()
    } else {
        name.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_branch_gets_one_number_and_numbers_are_never_reused() {
        let mut list = LocalReviews::default();
        let a = list.add("/Users/octo/widgets", "widgets", "feature/login", "main");
        assert_eq!(a.to_string(), "_local/widgets#1000000001");
        assert!(a.is_local());
        let again = list.add("/Users/octo/widgets", "widgets", "feature/login", "develop");
        assert_eq!(again, a, "the same branch is the same review");
        assert_eq!(list.get(&a).unwrap().base, "develop", "its base moved");
        let other = list.add("/Users/mona/widgets", "widgets", "feature/login", "main");
        assert_eq!(
            other.number,
            LOCAL_FIRST + 1,
            "another clone is another review"
        );
        list.entries.retain(|e| e.pr != other);
        let third = list.add("/Users/octo/widgets", "widgets", "fix", "main");
        assert_eq!(
            third.number,
            LOCAL_FIRST + 2,
            "a forgotten number stays taken"
        );
    }

    fn branch(name: &str, committed: i64) -> LocalBranch {
        LocalBranch {
            name: name.into(),
            sha: "a".repeat(40),
            committed,
            subject: String::new(),
            worktree: None,
            main_checkout: false,
            clusia: false,
            current: false,
            ahead: None,
            behind: None,
        }
    }

    #[test]
    fn the_current_branch_leads_then_worktrees_then_the_newest() {
        let mut current = branch("main", 10);
        current.current = true;
        current.worktree = Some("/Users/octo/widgets".into());
        current.main_checkout = true;
        let mut linked = branch("feature/login", 20);
        linked.worktree = Some("/Users/octo/widgets-login".into());
        let mut theirs = branch("review", 90);
        theirs.worktree = Some("/Users/octo/Library/clusia/worktrees/x".into());
        theirs.clusia = true;
        let all = vec![
            branch("old", 5),
            theirs,
            branch("fresh", 80),
            linked,
            current,
            branch("also-fresh", 80),
        ];
        let listed = LocalBranches::listed("/r".into(), Some("main".into()), all.clone(), 200);
        let names: Vec<&str> = listed.branches.iter().map(|b| b.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "main",
                "feature/login",
                "review",
                "also-fresh",
                "fresh",
                "old"
            ],
            "a branch in Clúsia's worktree is not one of the user's"
        );
        assert_eq!(listed.left_out, 0);
        let capped = LocalBranches::listed("/r".into(), None, all, 4);
        assert_eq!(capped.branches.len(), 4);
        assert_eq!(capped.left_out, 2);
        assert_eq!(capped.branches.last().unwrap().name, "also-fresh");
        let json = serde_json::to_string(&capped).unwrap();
        assert_eq!(
            serde_json::from_str::<LocalBranches>(&json).unwrap(),
            capped
        );
    }

    #[test]
    fn directory_names_become_repository_names() {
        assert_eq!(local_repo_name("widgets"), "widgets");
        assert_eq!(local_repo_name("my repo (old)"), "my-repo--old");
        assert_eq!(local_repo_name("Clúsia"), "Cl-sia");
        assert_eq!(local_repo_name(".."), "repo");
        assert_eq!(local_repo_name("  "), "repo");
        assert!(PrRef::new(LOCAL_OWNER, local_repo_name("a b/c"), LOCAL_FIRST).is_ok());
    }

    #[test]
    fn the_list_round_trips_and_an_old_file_reads() {
        let mut list = LocalReviews::default();
        list.add("/Users/octo/widgets", "widgets", "fix", "origin/main");
        let json = serde_json::to_string(&list).unwrap();
        assert_eq!(serde_json::from_str::<LocalReviews>(&json).unwrap(), list);
        assert_eq!(
            serde_json::from_str::<LocalReviews>("{}").unwrap(),
            LocalReviews::default()
        );
    }
}
