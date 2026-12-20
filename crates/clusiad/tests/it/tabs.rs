//! The window's tabs, kept by the daemon: they come back with the window, and nothing runs
//! again for a review whose head did not move.

use std::time::{Duration, Instant};

use crate::common::TestDaemon;
use crate::common::agent::{calls, fake_program, ready, until, watching};
use crate::common::review_world::{open, pr7, world};
use clusia_core::{
    Activity, ActivityKind, DraftKind, OpenTab, OpenTabs, PrRef, Review, ReviewState, Side,
};
use clusia_harness::testkit::{FakeClaude, Script, Turn};
use clusia_protocol::{
    AnchorInput, Client, Command, Event, LoadStepKind, Reply, StepStatus, topics,
};

const DAY: i64 = 86_400;

fn pr(s: &str) -> PrRef {
    s.parse().unwrap()
}

fn now() -> i64 {
    clusia_store::now_unix()
}

async fn restore(c: &mut Client) -> OpenTabs {
    match c.request(Command::RestoreTabs).await.unwrap() {
        Reply::OpenTabs(tabs) => tabs,
        other => panic!("expected OpenTabs, got {other:?}"),
    }
}

fn prs(tabs: &OpenTabs) -> Vec<String> {
    tabs.tabs.iter().map(|t| t.pr.to_string()).collect()
}

#[tokio::test]
async fn the_tabs_come_back_in_order_with_the_one_shown_and_their_sections() {
    let daemon = TestDaemon::start().await;
    let mut c = daemon.client().await;
    assert_eq!(restore(&mut c).await, OpenTabs::default(), "none at first");
    let sent = OpenTabs {
        tabs: vec![
            OpenTabs::tab(pr("acme/widgets#7"), "comments"),
            OpenTabs::tab(pr("rzorzal/clusia#98"), "diff"),
            OpenTabs::tab(pr("acme/widgets#5"), "security"),
        ],
        selected: Some(pr("rzorzal/clusia#98")),
    };
    let before = now();
    c.request(Command::SetOpenTabs { tabs: sent.clone() })
        .await
        .unwrap();
    drop(c);
    let mut c = daemon.client().await;
    let back = restore(&mut c).await;
    assert_eq!(
        prs(&back),
        ["acme/widgets#7", "rzorzal/clusia#98", "acme/widgets#5"]
    );
    assert_eq!(back.selected, sent.selected);
    let sections: Vec<&str> = back.tabs.iter().map(|t| t.section.as_str()).collect();
    assert_eq!(sections, ["comments", "diff", "security"]);
    assert!(back.tabs.iter().all(|t| t.seen_at >= before), "seen now");
    assert!(daemon.paths.open_tabs_file().exists());
}

#[tokio::test]
async fn a_window_that_comes_back_reads_the_cache_and_summarizes_nothing_again() {
    let w = world().await;
    let dir = fake_program(&w, Script::one(Turn::answer("The summary."))).await;
    let mut watcher = watching(&w).await;
    let mut window = w.daemon.client().await;
    open(&mut window).await;
    until(&mut watcher, ready).await;
    calls(&dir, 1).await;
    window
        .request(Command::SetOpenTabs {
            tabs: OpenTabs {
                tabs: vec![OpenTabs::tab(pr7(), "diff")],
                selected: Some(pr7()),
            },
        })
        .await
        .unwrap();
    // The window closes without leaving the review.
    drop(window);

    let mut window = w.daemon.client().await;
    let back = restore(&mut window).await;
    assert_eq!(prs(&back), ["acme/widgets#7"]);
    assert!(
        w.daemon.paths.review_file(&pr7()).exists(),
        "the review is still open"
    );
    match window
        .request(Command::GetCachedReview { pr: pr7() })
        .await
        .unwrap()
    {
        Reply::Cached(cached) => assert_eq!(cached.view.review.pr, pr7()),
        other => panic!("expected the cached copy, got {other:?}"),
    }
    let mut steps = w.daemon.client().await;
    steps
        .request(Command::Subscribe {
            topics: vec![topics::REVIEWS.into()],
        })
        .await
        .unwrap();
    open(&mut window).await;
    // The open has decided about the agent once its step is done or skipped.
    let agent = loop {
        let (_, event) = tokio::time::timeout(Duration::from_secs(10), steps.next_event())
            .await
            .expect("the agent step arrives")
            .unwrap();
        if let Event::LoadStep(step) = event
            && step.step == LoadStepKind::Agent
        {
            break step;
        }
    };
    assert_eq!(agent.status, StepStatus::Skipped, "{agent:?}");
    assert!(
        agent
            .message
            .as_deref()
            .unwrap_or("")
            .contains("already read"),
        "{agent:?}"
    );
    assert_eq!(
        FakeClaude::calls(&dir).len(),
        1,
        "the same head is not summarized again"
    );
}

/// Writes the tabs file as a window would have left it, `days` ago for each tab.
fn left_tabs(daemon: &TestDaemon, tabs: &[(PrRef, i64)]) {
    let tabs = OpenTabs {
        tabs: tabs
            .iter()
            .map(|(pr, days)| OpenTab {
                seen_at: now() - days * DAY,
                ..OpenTabs::tab(pr.clone(), "diff")
            })
            .collect(),
        selected: None,
    };
    clusia_store::save_open_tabs(&daemon.paths, &tabs).unwrap();
}

async fn restore_until(c: &mut Client, what: &str, done: impl Fn(&OpenTabs) -> bool) -> OpenTabs {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let tabs = restore(c).await;
        if done(&tabs) {
            return tabs;
        }
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test]
async fn an_idle_tab_with_an_empty_draft_is_closed_when_the_window_starts() {
    let w = world().await;
    let mut cli = w.daemon.client().await;
    open(&mut cli).await;
    let gone = pr("acme/widgets#8");
    left_tabs(&w.daemon, &[(pr7(), 15), (gone.clone(), 30)]);
    let mut window = w.daemon.client().await;
    let tabs = restore(&mut window).await;
    assert_eq!(
        prs(&tabs),
        ["acme/widgets#7"],
        "a review another client holds stays; one with no review goes"
    );
    // Once nothing holds it, the idle review goes like an empty tab's ×.
    drop(cli);
    let tabs = restore_until(&mut window, "the idle tab to close", |t| t.tabs.is_empty()).await;
    assert_eq!(tabs, OpenTabs::default());
    assert!(!w.daemon.paths.review_file(&pr7()).exists(), "cleaned up");
    assert!(
        clusia_store::load_open_tabs(&w.daemon.paths)
            .unwrap()
            .tabs
            .is_empty(),
        "and forgotten"
    );
}

#[tokio::test]
async fn an_idle_tab_with_a_draft_or_seen_lately_stays() {
    let w = world().await;
    let mut cli = w.daemon.client().await;
    open(&mut cli).await;
    cli.request(Command::AddDraftItem {
        pr: pr7(),
        thread: None,
        kind: DraftKind::LineComment,
        anchor: Some(AnchorInput {
            path: "feature.txt".into(),
            line: 2,
            start_line: None,
            side: Side::Right,
        }),
        body: "rename".into(),
    })
    .await
    .unwrap();
    drop(cli);
    let recent = pr("acme/widgets#9");
    left_tabs(&w.daemon, &[(pr7(), 40), (recent, 13)]);
    let mut window = w.daemon.client().await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    let tabs = restore(&mut window).await;
    assert_eq!(prs(&tabs), ["acme/widgets#7", "acme/widgets#9"]);
    assert!(
        w.daemon.paths.review_file(&pr7()).exists(),
        "the draft is kept"
    );
}

/// An Active review of `n`, last touched `days` ago, with a general comment when `item`.
fn left_review(daemon: &TestDaemon, n: u64, days: i64, item: bool) -> PrRef {
    let pr = pr(&format!("acme/widgets#{n}"));
    let at = now() - days * DAY;
    let mut review = Review::new(pr.clone(), "Demo".into(), "b".into(), "h".into(), at);
    if item {
        review
            .draft
            .add(DraftKind::General, None, None, "Keep me", at)
            .unwrap();
    }
    review.updated_at = at;
    assert_eq!(review.state, ReviewState::Active);
    clusia_store::save_review(&daemon.paths, &review).unwrap();
    pr
}

#[tokio::test]
async fn an_idle_empty_review_without_a_tab_is_closed_when_the_window_starts() {
    let daemon = TestDaemon::start().await;
    // A window that crashed, or never saved its tabs, left these open.
    let orphan = left_review(&daemon, 8, 15, false);
    let recent = left_review(&daemon, 9, 13, false);
    let drafted = left_review(&daemon, 10, 30, true);
    let tabbed = left_review(&daemon, 11, 30, false);
    let held = left_review(&daemon, 12, 30, false);
    left_tabs(&daemon, &[(tabbed.clone(), 1)]);
    let mut cli = daemon.client().await;
    cli.request(Command::HoldReview {
        pr: held.clone(),
        held: true,
    })
    .await
    .unwrap();
    let mut window = daemon.client().await;
    let tabs = restore(&mut window).await;
    assert_eq!(prs(&tabs), ["acme/widgets#11"]);
    let exists = |pr: &PrRef| daemon.paths.review_file(pr).exists();
    assert!(!exists(&orphan), "idle, empty, unheld, no tab: closed");
    assert!(exists(&recent), "touched 13 days ago");
    assert!(exists(&drafted), "the draft is kept");
    assert!(exists(&tabbed), "its tab was seen yesterday");
    assert!(exists(&held), "a client has it open");
}

fn closed(daemon: &TestDaemon, pr: &PrRef, kind: ActivityKind, days: i64) {
    clusia_store::append_activity(
        &daemon.paths,
        &Activity {
            ts: now() - days * DAY,
            kind,
            pr: pr.clone(),
            client: "clusia".into(),
            url: None,
            note: None,
        },
    )
    .unwrap();
}

#[tokio::test]
async fn a_tab_whose_review_ended_after_it_was_last_seen_does_not_come_back() {
    let daemon = TestDaemon::start().await;
    let discarded = pr("acme/widgets#8");
    let published = pr("acme/widgets#9");
    let never_opened = pr("acme/widgets#10");
    let reopened = pr("acme/widgets#11");
    left_tabs(
        &daemon,
        &[
            (discarded.clone(), 3),
            (published.clone(), 3),
            (never_opened.clone(), 3),
            (reopened.clone(), 1),
        ],
    );
    closed(&daemon, &discarded, ActivityKind::ReviewDiscarded, 2);
    closed(&daemon, &published, ActivityKind::ReviewPublished, 2);
    // Ended before the tab was seen again: the tab is the newer fact.
    closed(&daemon, &reopened, ActivityKind::ReviewDiscarded, 2);
    let mut window = daemon.client().await;
    let tabs = restore(&mut window).await;
    assert_eq!(
        prs(&tabs),
        ["acme/widgets#10", "acme/widgets#11"],
        "a tab whose open never finished stays"
    );
    assert_eq!(
        prs(&clusia_store::load_open_tabs(&daemon.paths).unwrap()),
        ["acme/widgets#10", "acme/widgets#11"]
    );
}

#[tokio::test]
async fn the_tab_shown_is_never_idle() {
    let daemon = TestDaemon::start().await;
    let tabs = OpenTabs {
        tabs: vec![OpenTab {
            seen_at: now() - 30 * DAY,
            ..OpenTabs::tab(pr("acme/widgets#8"), "diff")
        }],
        selected: Some(pr("acme/widgets#8")),
    };
    clusia_store::save_open_tabs(&daemon.paths, &tabs).unwrap();
    let mut window = daemon.client().await;
    let back = restore(&mut window).await;
    assert_eq!(
        prs(&back),
        ["acme/widgets#8"],
        "on screen when the window closed"
    );
}

#[tokio::test]
async fn a_failed_save_after_tidying_still_hands_back_the_tabs() {
    use std::os::unix::fs::PermissionsExt;
    let daemon = TestDaemon::start().await;
    let discarded = pr("acme/widgets#8");
    let kept = pr("acme/widgets#9");
    left_tabs(&daemon, &[(discarded.clone(), 3), (kept.clone(), 1)]);
    closed(&daemon, &discarded, ActivityKind::ReviewDiscarded, 2);
    // The tabs read fine, but no new file can be written next to them.
    let root = daemon.paths.root().to_path_buf();
    std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o555)).unwrap();
    let mut window = daemon.client().await;
    let reply = window.request(Command::RestoreTabs).await;
    std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o755)).unwrap();
    match reply.unwrap() {
        Reply::OpenTabs(tabs) => assert_eq!(prs(&tabs), ["acme/widgets#9"]),
        other => panic!("expected the tabs, got {other:?}"),
    }
    assert_eq!(
        prs(&clusia_store::load_open_tabs(&daemon.paths).unwrap()),
        ["acme/widgets#8", "acme/widgets#9"],
        "the file is as it was"
    );
}
