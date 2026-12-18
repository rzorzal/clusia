//! Local git repositories. Clúsia never changes the user's working tree or branches (spec §5.2).

pub mod diff;
pub mod discover;
pub mod grep;
pub mod local;
pub mod remote;
pub mod run;
pub mod show;
pub mod tree;
pub mod worktree;

pub use diff::{
    DIFF_CUT_NOTE, base_pin_ref, diagram_ref, diff_between, diff_for_prompt, fetch_branch,
    is_object_id, merge_base, pin_commit, repo_of_worktree, reviewed_ref, story_ref, unpin,
    unpin_diagrams, unpin_stories,
};
pub use discover::{
    DISCOVERY_DEPTH, LocalClone, Remote, expand_root, find_clones, find_local_clone, remotes,
};
pub use grep::{GrepCaps, GrepHit, GrepResult, grep_words};
pub use local::{
    LocalCommit, WorktreeEntry, base_tip, branch_files, branch_head, commits_between,
    current_branch, default_base, local_branches, parse_worktrees, toplevel, worktrees,
};
pub use remote::{RepoId, parse_remote};
pub use run::{GitError, git, git_with_timeout};
pub use show::file_at;
pub use tree::{TreeFile, ls_tree, read_blobs, vendored_or_generated};
pub use worktree::{clone_partial, ensure_worktree, fetch_pr, pr_ref_name, remove_worktree};
