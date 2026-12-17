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
