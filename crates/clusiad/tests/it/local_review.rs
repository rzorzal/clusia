use std::path::{Path, PathBuf};

use crate::common::TestDaemon;
use crate::common::git_fixture::sh;
use clusia_core::{LOCAL_FIRST, PrRef};
use clusia_protocol::{Client, ClientError, Command, ErrorCode, Reply, ReviewView};

/// A repository `widgets` on `main` with a branch `feature/login` two commits ahead, while `main`
/// moved on by one commit of its own. The checkout stays on `main`.
fn repo(root: &Path) -> PathBuf {
    let repo = root.join("widgets");
    std::fs::create_dir_all(&repo).unwrap();
    sh(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("lib.rs"), "fn a() {}\nfn b() {}\n").unwrap();
    sh(&repo, &["add", "."]);
    sh(&repo, &["commit", "-qm", "init"]);
    sh(&repo, &["checkout", "-qb", "feature/login"]);
    std::fs::write(repo.join("lib.rs"), "fn a() {}\nfn login() {}\n").unwrap();
    sh(&repo, &["commit", "-qam", "feat: log in"]);
    std::fs::write(repo.join("auth.rs"), "pub fn check() {}\n").unwrap();
    sh(&repo, &["add", "."]);
    sh(&repo, &["commit", "-qm", "feat: check the session"]);
    sh(&repo, &["checkout", "-q", "main"]);
    std::fs::write(repo.join("README.md"), "widgets\n").unwrap();
    sh(&repo, &["add", "."]);
    sh(&repo, &["commit", "-qm", "docs: readme"]);
    repo
}

fn refused(r: Result<Reply, ClientError>) -> (ErrorCode, String) {
    match r {
        Err(ClientError::Server(e)) => (e.code, e.message),
        other => panic!("expected a refusal, got {other:?}"),
    }
}

fn view_of(r: Reply) -> ReviewView {
    match r {
        Reply::Review(v) => *v,
        other => panic!("expected Review, got {other:?}"),
    }
}

async fn add(c: &mut Client, path: &Path, branch: &str, base: Option<&str>) -> PrRef {
    match c
        .request(Command::AddLocalReview {
            path: path.display().to_string(),
            branch: branch.into(),
            base: base.map(str::to_string),
        })
        .await
        .unwrap()
    {
        Reply::Local(entry) => entry.pr,
        other => panic!("expected Local, got {other:?}"),
    }
}

#[tokio::test]
async fn a_local_branch_opens_as_a_review_with_its_own_diff_and_never_publishes() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = repo(tmp.path());
    let before = (
        sh(&repo, &["rev-parse", "--abbrev-ref", "HEAD"]),
        sh(&repo, &["status", "--porcelain"]),
        sh(&repo, &["rev-parse", "feature/login"]),
    );
    // No GitHub token and no reachable GitHub: everything below must come from the repository.
    let d = TestDaemon::start().await;
    let mut c = d.client().await;

    std::fs::create_dir_all(repo.join("docs")).unwrap();
    let pr = add(&mut c, &repo.join("docs"), "feature/login", None).await;
    assert!(pr.is_local());
    assert_eq!((pr.repo.as_str(), pr.number), ("widgets", LOCAL_FIRST));
    assert_eq!(
        add(&mut c, &repo, "feature/login", None).await,
        pr,
        "the same branch is the same review"
    );

    let view = view_of(
        c.request(Command::OpenReview { pr: pr.clone() })
            .await
            .unwrap(),
    );
    assert_eq!(view.pr.head_sha, before.2);
    assert_eq!(view.pr.base_ref, "main");
    assert_eq!(view.pr.head_ref, "feature/login");
    assert_eq!(view.pr.summary.title, "feature/login");
    assert!(
        view.pr.body.contains("- feat: log in ("),
        "{}",
        view.pr.body
    );
    let mut paths: Vec<&str> = view.files.iter().map(|f| f.path.as_str()).collect();
    paths.sort_unstable();
    assert_eq!(
        paths,
        ["auth.rs", "lib.rs"],
        "README.md is main's own change"
    );
    assert_eq!((view.pr.additions, view.pr.deletions), (2, 1));
    assert!(view.diff.iter().all(|f| f.patch.is_some()));
    let worktree = PathBuf::from(view.worktree.clone().unwrap());
    assert_eq!(worktree, d.paths.worktree_for(&pr));
    assert_eq!(sh(&worktree, &["rev-parse", "HEAD"]), before.2);
    assert!(worktree.join("auth.rs").is_file());

    match c
        .request(Command::GetDiff { pr: pr.clone() })
        .await
        .unwrap()
    {
        Reply::Diff(files) => assert_eq!(files.len(), 2),
        other => panic!("expected Diff, got {other:?}"),
    }
    match c
        .request(Command::GetConversation { pr: pr.clone() })
        .await
        .unwrap()
    {
        Reply::Conversation(conv) => assert!(conv.threads.is_empty() && conv.comments.is_empty()),
        other => panic!("expected Conversation, got {other:?}"),
    }
    let (code, message) = refused(
        c.request(Command::Publish {
            pr: pr.clone(),
            verdict: clusia_core::Verdict::Approve,
            summary: "ok".into(),
        })
        .await,
    );
    assert_eq!(code, ErrorCode::InvalidState);
    assert!(
        message.contains("nothing is published to GitHub"),
        "{message}"
    );

    // The branch moves on: opening again reads the new head.
    sh(&repo, &["checkout", "-q", "feature/login"]);
    std::fs::write(repo.join("auth.rs"), "pub fn check() {}\npub fn out() {}\n").unwrap();
    sh(&repo, &["commit", "-qam", "feat: log out"]);
    sh(&repo, &["checkout", "-q", "main"]);
    let moved = sh(&repo, &["rev-parse", "feature/login"]);
    let view = view_of(
        c.request(Command::OpenReview { pr: pr.clone() })
            .await
            .unwrap(),
    );
    assert_eq!(view.pr.head_sha, moved);
    assert_eq!(view.review.head_sha, moved);
    assert_eq!(sh(&worktree, &["rev-parse", "HEAD"]), moved);

    assert_eq!(
        (
            sh(&repo, &["rev-parse", "--abbrev-ref", "HEAD"]),
            sh(&repo, &["status", "--porcelain"]),
        ),
        (before.0, before.1),
        "the user's checkout is left as it was"
    );
    d.stop().await;
}

#[tokio::test]
async fn a_branch_or_base_that_does_not_exist_is_refused() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = repo(tmp.path());
    let d = TestDaemon::start().await;
    let mut c = d.client().await;
    let ask = |path: &Path, branch: &str, base: Option<&str>| Command::AddLocalReview {
        path: path.display().to_string(),
        branch: branch.into(),
        base: base.map(str::to_string),
    };
    let (code, message) = refused(c.request(ask(&repo, "nope", None)).await);
    assert_eq!(code, ErrorCode::BadRequest);
    assert!(message.contains("no branch named \"nope\""), "{message}");
    let (_, message) = refused(
        c.request(ask(&repo, "feature/login", Some("develop")))
            .await,
    );
    assert!(
        message.contains("no base branch named \"develop\""),
        "{message}"
    );
    let (_, message) = refused(c.request(ask(&repo, "main", None)).await);
    assert!(message.contains("main is its own base"), "{message}");
    let (_, message) = refused(c.request(ask(tmp.path(), "main", None)).await);
    assert!(
        message.contains("is not inside a git repository"),
        "{message}"
    );
    let (_, message) = refused(c.request(ask(Path::new("widgets"), "main", None)).await);
    assert!(message.contains("is not an absolute path"), "{message}");

    let unknown: PrRef = format!("_local/widgets#{}", LOCAL_FIRST + 9)
        .parse()
        .unwrap();
    let (code, message) = refused(c.request(Command::OpenReview { pr: unknown }).await);
    assert_eq!(code, ErrorCode::NotFound);
    assert!(message.contains("clusia open --branch"), "{message}");
    d.stop().await;
}

#[tokio::test]
async fn the_branches_of_a_repository_list_the_current_one_first_and_say_where_they_are() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = repo(tmp.path());
    sh(&repo, &["branch", "fix/typo", "main~1"]);
    let linked = tmp.path().join("widgets-login");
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
    let d = TestDaemon::start().await;
    let mut c = d.client().await;

    let list = match c
        .request(Command::ListLocalBranches {
            path: repo.display().to_string(),
        })
        .await
        .unwrap()
    {
        Reply::Branches(list) => list,
        other => panic!("expected Branches, got {other:?}"),
    };
    let names: Vec<&str> = list.branches.iter().map(|b| b.name.as_str()).collect();
    assert_eq!(names, ["main", "feature/login", "fix/typo"]);
    assert_eq!(list.base.as_deref(), Some("main"));
    assert_eq!(list.left_out, 0);
    let main = &list.branches[0];
    assert!(main.current && main.main_checkout);
    let login = &list.branches[1];
    assert_eq!((login.ahead, login.behind), (Some(2), Some(1)));
    assert_eq!(login.subject, "feat: check the session");
    assert_eq!(
        std::fs::canonicalize(login.worktree.as_deref().unwrap()).unwrap(),
        std::fs::canonicalize(&linked).unwrap()
    );
    assert_eq!(list.branches[2].worktree, None);

    let not_a_repo = tmp.path().join("plain");
    std::fs::create_dir_all(&not_a_repo).unwrap();
    let (code, message) = refused(
        c.request(Command::ListLocalBranches {
            path: not_a_repo.display().to_string(),
        })
        .await,
    );
    assert_eq!(code, ErrorCode::BadRequest);
    assert!(
        message.contains("is not inside a git repository"),
        "{message}"
    );
    let (code, _) = refused(
        c.request(Command::ListLocalBranches {
            path: "widgets".into(),
        })
        .await,
    );
    assert_eq!(code, ErrorCode::BadRequest);
}
