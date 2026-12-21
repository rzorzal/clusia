//! Demo data for `--render` (generic and `rzorzal/*` only).

use clusia_core::config::{EventKind, HarnessKind};
use clusia_core::usage::{TokenCounts, TurnOrigin, UsageRecord, summarize};
use clusia_core::{
    ActivitySummary, Attention, DayCount, Lists, MyVerdict, PrRef, PrSummary, ReviewState,
};
use clusia_protocol::message::InboxItem;
use clusia_protocol::{ReviewSummary, SyncState, SyncStatus};

use crate::model::Snapshot;

fn rfc3339(unix: i64) -> String {
    let (y, m, d) = clusia_core::time::civil_from_days(unix.div_euclid(86_400));
    let s = unix.rem_euclid(86_400);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        s / 3600,
        s / 60 % 60,
        s % 60
    )
}

fn pr(repo: &str, n: u64, title: &str, updated: i64, draft: bool) -> PrSummary {
    PrSummary {
        pr: PrRef {
            owner: "rzorzal".into(),
            repo: repo.into(),
            number: n,
        },
        title: title.into(),
        author: "octo".into(),
        url: format!("https://github.com/rzorzal/{repo}/pull/{n}"),
        draft,
        updated_at: rfc3339(updated),
        comments: 2,
        requested_at: None,
        attention: Default::default(),
    }
}

/// The demo state: `#123` has a new-activity dot (an unseen inbox item).
pub fn demo(now: i64) -> Snapshot {
    Snapshot {
        assigned: vec![
            pr("clusia", 123, "feat: auth refresh", now - 300, false),
            pr(
                "clusia",
                98,
                "api pagination for long pull request lists",
                now - 86_400,
                false,
            ),
            pr("blog", 36, "Write the M3 post", now - 3 * 86_400, true),
            pr(
                "site",
                12,
                "Dark mode for the docs",
                now - 4 * 86_400,
                false,
            ),
            pr(
                "clusia",
                91,
                "refactor: split the protocol codec",
                now - 6 * 86_400,
                false,
            ),
            pr("blog", 30, "Fix broken RSS links", now - 9 * 86_400, false),
        ],
        related: vec![
            PrSummary {
                attention: Attention::Team { slug: "web".into() },
                ..pr("site", 14, "Search box on the docs", now - 2 * 3600, false)
            },
            PrSummary {
                attention: Attention::Reviewed {
                    verdict: MyVerdict::ChangesRequested,
                    new_commits: true,
                },
                ..pr(
                    "clusia",
                    88,
                    "fix: retry the sync after sleep",
                    now - 3600,
                    false,
                )
            },
        ],
        mine: vec![pr(
            "clusia",
            140,
            "feat(tray): menu bar popover",
            now - 600,
            false,
        )],
        reviews: vec![
            ReviewSummary {
                pr: PrRef {
                    owner: "rzorzal".into(),
                    repo: "clusia".into(),
                    number: 77,
                },
                title: "fix: cache invalidation".into(),
                state: ReviewState::Outdated,
                items: 2,
                updated_at: now - 3 * 3600,
            },
            ReviewSummary {
                pr: PrRef {
                    owner: "rzorzal".into(),
                    repo: "blog".into(),
                    number: 31,
                },
                title: "New theme".into(),
                state: ReviewState::Saved,
                items: 1,
                updated_at: now - 86_400,
            },
        ],
        activity: Some(ActivitySummary {
            heatmap: (0..182)
                .map(|i: u32| DayCount {
                    date: String::new(),
                    count: (i * 7 + i / 5) % 6 * u32::from(i % 7 < 5),
                    ..Default::default()
                })
                .collect(),
            published_this_week: 12,
            published_total: 140,
            avg_review_secs: Some(2700),
            history: None,
        }),
        sync: Some(SyncStatus {
            state: SyncState::Online,
            last_sync_unix: Some(now - 60),
            next_sync_unix: Some(now),
            message: None,
            paused: false,
        }),
        host: "github.com".into(),
        lists_loaded: true,
        lists: Lists {
            filter: String::new(),
            ..Lists::default()
        },
        inbox: vec![InboxItem {
            id: "demo-1".into(),
            kind: EventKind::ReviewRequested,
            pr: Some(PrRef {
                owner: "rzorzal".into(),
                repo: "clusia".into(),
                number: 123,
            }),
            title: "Review requested".into(),
            body: "@octo asked for your review".into(),
            at: now - 300,
            seen: false,
        }],
        usage: Some(demo_usage(now)),
    }
}

/// A week of agent turns: a few reviews' chats, checks and diagrams.
fn demo_usage(now: i64) -> clusia_core::usage::UsageSummary {
    let pr = PrRef {
        owner: "rzorzal".into(),
        repo: "clusia".into(),
        number: 123,
    };
    let records: Vec<UsageRecord> = (0..14u64)
        .map(|i| UsageRecord {
            at: now - 600 - i as i64 * 3_600,
            pr: pr.clone(),
            turn: i + 1,
            origin: [TurnOrigin::Chat, TurnOrigin::Security, TurnOrigin::Diagrams][i as usize % 3],
            agent: HarnessKind::ClaudeCode,
            tokens: Some(TokenCounts {
                input: 1_200,
                output: 2_400,
                cache_read: 80_000,
                cache_write: 4_000,
            }),
            cost_usd: Some(0.22),
        })
        .collect();
    summarize(&records, None, now, 0)
}
