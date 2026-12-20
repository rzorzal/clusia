use std::time::Duration;

use crate::common::git_fixture::advance_pr;
use crate::common::github_mock::{PrMock, mount_pr};
use crate::common::review_world::{open, pr7, world};
use clusia_core::{ActivityKind, DraftKind, ItemStatus, ReviewState, Side};
use clusia_protocol::{Command, Event, NewsKind, Reply, topics};
use serde_json::json;

#[tokio::test]
async fn whats_new_is_empty_until_seen_then_lists_new_commits() {
    let w = world().await;
    let mut c = w.daemon.client().await;
    open(&mut c).await;
    assert_eq!(
        c.request(Command::GetWhatsNew { pr: pr7() }).await.unwrap(),
        Reply::WhatsNew(vec![])
    );
    c.request(Command::MarkSeen { pr: pr7() }).await.unwrap();

    w.server.reset().await;
    let mut mock = PrMock::new(&w.head, &w.base, &w.origin);
    mock.commits = json!([
        { "sha": "c9", "author": { "login": "maria" }, "commit": { "message": "more", "author": { "name": "Maria", "date": "2999-01-01T00:00:00Z" } } }
    ]);
    mount_pr(&w.server, &mock).await;
    match c.request(Command::GetWhatsNew { pr: pr7() }).await.unwrap() {
        Reply::WhatsNew(items) => {
            assert_eq!(items.len(), 1);
            assert_eq!(
                (items[0].kind, items[0].summary.as_str()),
                (NewsKind::Commits, "1 new commit")
            );
        }
        other => panic!("{other:?}"),
    }
    w.daemon.stop().await;
}

#[tokio::test]
async fn saved_review_goes_outdated_and_relocates() {
    let w = world().await;
    let mut watcher = w.daemon.client().await;
    watcher
        .request(Command::Subscribe {
            topics: vec![topics::REVIEWS.into()],
        })
        .await
        .unwrap();
    let mut c = w.daemon.client().await;
    open(&mut c).await;
    let anchor = Some(clusia_protocol::AnchorInput {
        path: "feature.txt".into(),
        line: 3,
        start_line: None,
        side: Side::Right,
    });
    c.request(Command::AddDraftItem {
        pr: pr7(),
        thread: None,
        kind: DraftKind::LineComment,
        anchor,
        body: "x".into(),
    })
    .await
    .unwrap();
    c.request(Command::CloseReview { pr: pr7() }).await.unwrap();

    let new_head = advance_pr(w.tmp.path(), 7, "feature.txt", "zero\none\ntwo\nthree\n");
    w.server.reset().await;
    mount_pr(
        &w.server,
        &PrMock::new(&new_head, &w.base, &w.origin).adding_feature("zero\none\ntwo\nthree\n"),
    )
    .await;
    // The check only runs while GitHub is reachable, so the PR lists must sync too.
    wiremock::Mock::given(wiremock::matchers::method("GET"))
        .and(wiremock::matchers::path("/search/issues"))
        .respond_with(
            wiremock::ResponseTemplate::new(200)
                .set_body_json(json!({ "total_count": 0, "items": [] })),
        )
        .mount(&w.server)
        .await;
    c.request(Command::SyncNow).await.unwrap();

    match c.request(Command::GetReview { pr: pr7() }).await.unwrap() {
        Reply::ReviewFile(r) => {
            assert_eq!(r.state, ReviewState::Outdated);
            assert_eq!(r.draft.items[0].anchor.as_ref().unwrap().line, 4);
            assert!(matches!(r.draft.items[0].status, ItemStatus::Moved { .. }));
        }
        other => panic!("{other:?}"),
    }
    let mut saw_outdated = false;
    while let Ok(Ok((_, event))) =
        tokio::time::timeout(Duration::from_millis(500), watcher.next_event()).await
    {
        if let Event::ReviewOutdated {
            moved, obsolete, ..
        } = event
        {
            assert_eq!((moved, obsolete), (1, 0));
            saw_outdated = true;
        }
    }
    assert!(saw_outdated);
    let (activity, _) = clusia_store::read_activity(&w.daemon.paths).unwrap();
    assert!(
        activity
            .iter()
            .any(|a| a.kind == ActivityKind::ReviewOutdated)
    );
    w.daemon.stop().await;
}

#[tokio::test]
async fn retention_removes_orphans_and_keeps_live_reviews() {
    let dir = tempfile::tempdir().unwrap();
    let paths = clusia_core::Paths::new(dir.path());
    std::fs::create_dir_all(paths.worktrees_dir().join("acme__widgets__1")).unwrap(); // orphan worktree with legacy naming
    std::fs::create_dir_all(paths.worktrees_dir().join("acme~widgets~2")).unwrap(); // no review: orphan
    // Orphans are only removed once they are older than the retention period.
    let long_ago = std::time::SystemTime::now() - Duration::from_secs(100 * 86_400);
    for name in ["acme__widgets__1", "acme~widgets~2"] {
        std::fs::File::open(paths.worktrees_dir().join(name))
            .unwrap()
            .set_modified(long_ago)
            .unwrap();
    }
    let live: clusia_core::PrRef = "acme/widgets#3".parse().unwrap();
    std::fs::create_dir_all(paths.worktree_for(&live)).unwrap();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let review = clusia_core::Review::new(live.clone(), "t".into(), "b".into(), "h".into(), now);
    clusia_store::save_review(&paths, &review).unwrap();

    let d = crate::common::TestDaemon::start_in(dir).await;
    let gone = |p: std::path::PathBuf| async move {
        for _ in 0..200 {
            if !p.exists() {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        false
    };
    assert!(gone(d.paths.worktrees_dir().join("acme__widgets__1")).await);
    assert!(gone(d.paths.worktrees_dir().join("acme~widgets~2")).await);
    assert!(d.paths.worktree_for(&live).exists());
    d.stop().await;
}

#[tokio::test]
async fn base_only_move_keeps_a_saved_review_saved() {
    let w = world().await;
    w.server.reset().await;
    // GitHub also lists README.md so a left-side comment on it is valid.
    let files = json!([
        { "filename": "feature.txt", "status": "added", "additions": 3, "deletions": 0, "patch": "@@ -0,0 +1,3 @@\n+one\n+two\n+three" },
        { "filename": "README.md", "status": "modified", "additions": 1, "deletions": 1, "patch": "@@ -1 +1 @@\n-hello\n+hello!" }
    ]);
    let mut mock = PrMock::new(&w.head, &w.base, &w.origin);
    mock.files = files.clone();
    mount_pr(&w.server, &mock).await;
    let mut c = w.daemon.client().await;
    open(&mut c).await;
    for (path, line, side) in [
        ("feature.txt", 2, Side::Right),
        ("README.md", 1, Side::Left),
    ] {
        c.request(Command::AddDraftItem {
            pr: pr7(),
            thread: None,
            kind: DraftKind::LineComment,
            anchor: Some(clusia_protocol::AnchorInput {
                path: path.into(),
                line,
                start_line: None,
                side,
            }),
            body: "x".into(),
        })
        .await
        .unwrap();
    }
    c.request(Command::CloseReview { pr: pr7() }).await.unwrap();

    // Someone merges an unrelated change into main; the PR head stays the same.
    let seed = w.tmp.path().join("seed");
    crate::common::git_fixture::sh(&seed, &["checkout", "-q", "main"]);
    std::fs::write(seed.join("other.txt"), "unrelated\n").unwrap();
    crate::common::git_fixture::sh(&seed, &["add", "."]);
    crate::common::git_fixture::sh(&seed, &["commit", "-q", "-m", "unrelated"]);
    crate::common::git_fixture::sh(&seed, &["push", "-q", "origin", "main"]);
    let new_base = crate::common::git_fixture::sh(&seed, &["rev-parse", "HEAD"]);
    crate::common::git_fixture::sh(&seed, &["checkout", "-q", "feature"]);

    let mut watcher = w.daemon.client().await;
    watcher
        .request(Command::Subscribe {
            topics: vec![topics::REVIEWS.into()],
        })
        .await
        .unwrap();
    w.server.reset().await;
    let mut mock = PrMock::new(&w.head, &new_base, &w.origin);
    mock.files = files;
    mount_pr(&w.server, &mock).await;
    wiremock::Mock::given(wiremock::matchers::method("GET"))
        .and(wiremock::matchers::path("/search/issues"))
        .respond_with(
            wiremock::ResponseTemplate::new(200)
                .set_body_json(json!({ "total_count": 0, "items": [] })),
        )
        .mount(&w.server)
        .await;
    c.request(Command::SyncNow).await.unwrap();

    match c.request(Command::GetReview { pr: pr7() }).await.unwrap() {
        Reply::ReviewFile(r) => {
            assert_eq!(r.state, ReviewState::Saved);
            assert_eq!(r.base_sha, new_base);
            assert_eq!(r.head_sha, w.head);
            for item in &r.draft.items {
                assert_eq!(item.status, ItemStatus::Ok, "{item:?}");
            }
        }
        other => panic!("{other:?}"),
    }
    while let Ok(Ok((_, event))) =
        tokio::time::timeout(Duration::from_millis(300), watcher.next_event()).await
    {
        assert!(
            !matches!(event, Event::ReviewOutdated { .. }),
            "unexpected {event:?}"
        );
    }
    let (activity, _) = clusia_store::read_activity(&w.daemon.paths).unwrap();
    assert!(
        !activity
            .iter()
            .any(|a| a.kind == ActivityKind::ReviewOutdated)
    );
    w.daemon.stop().await;
}

/// How many requests the mock GitHub has seen so far, by path.
async fn seen(server: &wiremock::MockServer) -> std::collections::HashMap<String, usize> {
    let mut by_path = std::collections::HashMap::new();
    for request in server.received_requests().await.unwrap() {
        *by_path.entry(request.url.path().to_string()).or_default() += 1;
    }
    by_path
}

#[tokio::test]
async fn whats_new_after_an_open_reads_only_the_commits() {
    let w = world().await;
    let mut c = w.daemon.client().await;
    open(&mut c).await;
    c.request(Command::MarkSeen { pr: pr7() }).await.unwrap();
    let before = seen(&w.server).await;

    c.request(Command::GetWhatsNew { pr: pr7() }).await.unwrap();

    let after = seen(&w.server).await;
    let new_calls: Vec<_> = after
        .iter()
        .filter(|(path, n)| **n > before.get(*path).copied().unwrap_or(0))
        .map(|(path, _)| path.as_str())
        .collect();
    assert_eq!(new_calls.len(), 1, "{new_calls:?}");
    assert!(new_calls[0].ends_with("/pulls/7/commits"), "{new_calls:?}");
    w.daemon.stop().await;
}

#[tokio::test]
async fn opening_twice_asks_github_who_the_viewer_is_once() {
    let w = world().await;
    let mut c = w.daemon.client().await;
    open(&mut c).await;
    c.request(Command::CloseReview { pr: pr7() }).await.unwrap();
    open(&mut c).await;

    assert_eq!(seen(&w.server).await.get("/user"), Some(&1));
    w.daemon.stop().await;
}

#[tokio::test]
async fn a_second_whats_new_reads_the_conversation_again() {
    let w = world().await;
    let mut c = w.daemon.client().await;
    open(&mut c).await;
    c.request(Command::MarkSeen { pr: pr7() }).await.unwrap();
    c.request(Command::GetWhatsNew { pr: pr7() }).await.unwrap();
    let before = seen(&w.server).await;

    c.request(Command::GetWhatsNew { pr: pr7() }).await.unwrap();

    let after = seen(&w.server).await;
    let comments = "/repos/acme/widgets/issues/7/comments";
    assert_eq!(
        after.get(comments).copied().unwrap_or(0),
        before.get(comments).copied().unwrap_or(0) + 1,
        "the read made by the open was used up by the first news"
    );
    w.daemon.stop().await;
}
