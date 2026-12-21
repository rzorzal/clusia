//! Demo data for `--demo` and screenshots: only `rzorzal` repositories and generic people.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use clusia_calls::{
    CallIndex, ChangeKind, ChangedFunction, Function, Indexer, SourceFile, StaticStep,
};
use clusia_core::checks::{CheckKind, CheckResult, Finding, Pass, Severity, finding_id};
use clusia_core::diagram::{
    Change, CodeAnchor, DiagramEntry, DiagramKind, DiagramSpec, DiagramVersion, Edge, EntryState,
    Group, GroupKind, History, LineStyle, Message, Node, PlanEntry, Row, RowKey, Shape,
    VersionPhase,
};
use clusia_core::functions::{
    CaseOrigin, CaseRef, CaseResult, CaseScope, CaseStatus, CaseView, DriverCode, Expect,
    FunctionChange, FunctionLang, FunctionView, FunctionsActivity, FunctionsView, Param, ParamKind,
    StateCheck, Support, function_hash, function_slug, view_hash,
};
use clusia_core::hunks::HunkRef;
use clusia_core::keywords::{
    AddedLines, Axis, Family, Hit, KEYWORDS_KEY, KEYWORDS_TITLE, KeywordMap, KeywordPlacement,
    KeywordPlan, Region, Seed, UseCase, build_map,
};
use clusia_core::media::MediaKind;
use clusia_core::prdata::CheckRun;
use clusia_core::revalidation::{
    CommitLine, Decision, Proposal, Revalidation, RoundState, Verdict, fingerprint,
};
use clusia_core::story::{
    Chip, RemovedStep, Step, StepHistory, StorySpec, StoryUseCase, StoryVersion, StoryVersionState,
    Tone,
};
use clusia_core::system::{
    Endpoint, EndpointView, EndpointsView, HealthCheck, HttpMethod, LogTail, PortView, ProcessView,
    SendResult, ServiceState, ServiceView, SystemFailure, SystemPlan, SystemPort, SystemSpecView,
    SystemState, SystemSupport, SystemView, curl_command, port_url, service_text,
};
use clusia_core::tests::{
    ACTIVITY_WRITING, DiskItem, DiskKind, DiskReport, Ecosystem, Engine, EngineKind, EnvState,
    Existing, NearTest, NearWhy, PlanCommand, PlanStep, RecipeProposal, RecipeSummary, RepoSignals,
    ResultsFormat, RunOutcome, RunnerChoice, RunnerKind, STEP_FORWARDER, STEP_IMAGE, STEP_SERVICES,
    STEP_STACK, SetupPlan, StepPlace, StepState, TestCaseResult, TestEngineInfo, TestRun,
    TestScope, TestStatus, TestsPhase, TestsView, Totals,
};
use clusia_core::time::civil_from_days;
use clusia_core::{
    ActivitySummary, Anchor, Attention, ChecksSummary, Config, DayCount, Draft, DraftItem,
    DraftKind, FileDiff, HistoryStats, IssueComment, ItemStatus, MyVerdict, Origin, PrConversation,
    PrDetail, PrRef, PrSummary, Review, ReviewInfo, ReviewState, ReviewThread, Role, Side,
    ThreadPost,
};
use clusia_protocol::{
    AgentLogEntry, AuthInfo, CallsIndexState, CheckState, CheckStatus, CodeLine, DiagramCode,
    DiagramsState, FileSummary, FirstRun, FunctionHit, GifItem, GifPage, GithubLogin, Harness,
    HarnessKind, NewsItem, NewsKind, PermissionOutcome, PermissionRequest, PermissionStatus,
    ProbeResult, RepoFolder, ReviewSummary, ReviewView, StoryState, StoryVersionInfo, Suggestion,
    SyncState, SyncStatus, TokenSource,
};

use clusia_view::diff::{RowKind, parse_patch};

use crate::bridge::{CallsTell, ChecksTell, DiagramsTell, StoryTell, Tell};
use crate::screens::review::calls::CallsRequest;
use crate::snapshot::{GiphyKey, Snapshot};

pub fn demo(now: i64) -> Snapshot {
    let pr =
        |repo: &str, number: u64, title: &str, author: &str, age: i64, draft: bool| PrSummary {
            pr: PrRef::new("rzorzal", repo, number).expect("valid demo ref"),
            title: title.into(),
            author: author.into(),
            url: format!("https://github.com/rzorzal/{repo}/pull/{number}"),
            draft,
            updated_at: rfc3339(now - age),
            comments: 2,
            requested_at: None,
            attention: Default::default(),
        };
    let review = |repo: &str, number: u64, title: &str, state, items, age: i64| ReviewSummary {
        pr: PrRef::new("rzorzal", repo, number).expect("valid demo ref"),
        title: title.into(),
        state,
        items,
        updated_at: now - age,
    };
    let day = 86_400;
    Snapshot {
        notifications_permission: PermissionStatus::Allowed,
        config: Config::default(),
        assigned: vec![
            pr("clusia", 123, "feat: auth refresh", "octo", 300, false),
            pr(
                "clusia",
                98,
                "api pagination for long pull request lists",
                "mona",
                day,
                false,
            ),
            pr("blog", 36, "Write the M3 post", "hubot", 3 * day, true),
            pr("site", 12, "Dark mode for the docs", "octo", 4 * day, false),
            pr(
                "clusia",
                61,
                "fix: sync backoff on rate limits",
                "mona",
                5 * day,
                false,
            ),
            pr("site", 14, "Fix the footer links", "hubot", 6 * day, false),
            pr(
                "clusia",
                57,
                "docs: config reference",
                "octo",
                8 * day,
                false,
            ),
        ],
        related: vec![
            PrSummary {
                requested_at: Some(rfc3339(now - 2 * 3600)),
                attention: Attention::Team {
                    slug: "core".into(),
                },
                ..pr(
                    "clusia",
                    66,
                    "perf: cache the call graph",
                    "mona",
                    2 * 3600,
                    false,
                )
            },
            PrSummary {
                attention: Attention::Reviewed {
                    verdict: MyVerdict::ChangesRequested,
                    new_commits: true,
                },
                ..pr("site", 9, "Search box on the docs", "octo", 1800, false)
            },
        ],
        mine: vec![
            pr(
                "clusia",
                140,
                "feat(tray): menu bar popover",
                "rzorzal",
                600,
                false,
            ),
            pr(
                "clusia",
                131,
                "fix(git): never prune the user clone",
                "rzorzal",
                2 * day,
                false,
            ),
            pr(
                "blog",
                40,
                "New post: the autograph tree",
                "rzorzal",
                5 * day,
                true,
            ),
        ],
        reviews: vec![
            review(
                "clusia",
                77,
                "fix: cache invalidation",
                ReviewState::Outdated,
                2,
                3 * 3600,
            ),
            review("blog", 31, "New theme", ReviewState::Saved, 1, day),
        ],
        activity: Some(ActivitySummary {
            heatmap: heat(now),
            published_this_week: 12,
            published_total: 140,
            avg_review_secs: Some(45 * 60),
            history: Some(history_of(&heat(now), now)),
        }),
        sync: Some(SyncStatus {
            state: SyncState::Online,
            last_sync_unix: Some(now - 60),
            next_sync_unix: Some(now),
            ..SyncStatus::default()
        }),
        auth: Some(AuthInfo {
            source: Some(TokenSource::GhCli),
            login: Some("rzorzal".into()),
            scopes: vec!["repo".into(), "read:org".into()],
            error: None,
        }),
        giphy_key: GiphyKey::Set,
        first_run: None,
        first_run_open: false,
        harnesses: None,
        lists_loaded: true,
        daemon_version: "demo".into(),
        usage: Some(clusia_core::usage::summarize(
            &demo_usage(now),
            None,
            now,
            0,
        )),
        review_usage: [(
            demo_pr(),
            clusia_core::usage::UsageTotals::of(
                demo_usage(now).iter().filter(|r| r.pr == demo_pr()),
            ),
        )]
        .into(),
        usage_stale: Default::default(),
    }
}

/// A week of agent turns: the demo review's chat, checks and diagrams, and other reviews'.
pub fn demo_usage(now: i64) -> Vec<clusia_core::usage::UsageRecord> {
    use clusia_core::config::HarnessKind;
    use clusia_core::usage::{TokenCounts, TurnOrigin, UsageRecord};
    let other = PrRef::new("rzorzal", "clusia", 98).expect("valid demo ref");
    let turns = [
        (TurnOrigin::Chat, 600, 18_000, 1_900, 0.21),
        (TurnOrigin::Security, 1_800, 42_000, 3_400, 0.38),
        (TurnOrigin::Audit, 1_900, 39_500, 2_800, 0.33),
        (TurnOrigin::Diagrams, 2_400, 55_000, 6_100, 0.52),
        (TurnOrigin::Chat, 3_000, 21_000, 1_200, 0.17),
    ];
    let mut records: Vec<UsageRecord> = turns
        .iter()
        .enumerate()
        .map(|(i, (origin, ago, cached, output, cost))| UsageRecord {
            at: now - ago,
            pr: demo_pr(),
            turn: i as u64 + 1,
            origin: *origin,
            agent: HarnessKind::ClaudeCode,
            tokens: Some(TokenCounts {
                input: 900,
                output: *output,
                cache_read: *cached,
                cache_write: 2_000,
            }),
            cost_usd: Some(*cost),
        })
        .collect();
    records.extend((0..9).map(|i| UsageRecord {
        at: now - 86_400 - i * 7_200,
        pr: other.clone(),
        turn: i as u64 + 1,
        origin: TurnOrigin::Chat,
        agent: HarnessKind::ClaudeCode,
        tokens: Some(TokenCounts {
            input: 700,
            output: 1_500,
            cache_read: 30_000,
            cache_write: 1_000,
        }),
        cost_usd: Some(0.16),
    }));
    records
}

/// What the first-run screen shows in demo mode (mockup `FirstRun.png`).
pub fn demo_first_run() -> FirstRun {
    let folder = |path: &str, exists, repos| RepoFolder {
        path: path.into(),
        exists,
        repos,
    };
    FirstRun {
        github: GithubLogin::SignedIn {
            login: "rzorzal".into(),
            scopes: vec!["repo".into(), "read:org".into()],
        },
        folders: vec![
            folder("~/Repos", true, 12),
            folder("~/Projects", true, 3),
            folder("~/src", true, 0),
            folder("~/code", false, 0),
        ],
        harnesses: vec![
            Harness {
                kind: HarnessKind::ClaudeCode,
                path: Some("/opt/homebrew/bin/claude".into()),
                version: Some("2.1.0".into()),
            },
            Harness {
                kind: HarnessKind::Codex,
                path: None,
                version: None,
            },
        ],
    }
}

/// `(id, title)` of the GIFs the demo's Giphy search knows.
const DEMO_GIFS: [(&str, &str); 6] = [
    ("demo-party", "party turtle"),
    ("demo-thumbs", "thumbs up"),
    ("demo-mind", "mind blown"),
    ("demo-clap", "applause"),
    ("demo-ship", "ship it"),
    ("demo-coffee", "coffee time"),
];

/// The demo's answer to a Giphy search: every GIF for an empty query, else the titles that
/// contain it (ignoring case). Only the first page has results.
pub fn demo_gif_page(query: &str, offset: u32) -> GifPage {
    let query = query.trim().to_lowercase();
    let items = DEMO_GIFS
        .iter()
        .filter(|_| offset == 0)
        .filter(|(_, title)| title.contains(&query))
        .map(|(id, title)| GifItem {
            id: (*id).into(),
            title: (*title).into(),
            preview_url: format!("https://media.giphy.com/media/{id}/100w.gif"),
            url: format!("https://media.giphy.com/media/{id}/giphy.gif"),
            width: 100,
            height: 75,
        })
        .collect();
    GifPage {
        items,
        next_offset: None,
    }
}

/// A small looping animation colored by `url`, standing in for a downloaded GIF.
pub fn demo_gif_bytes(url: &str) -> Vec<u8> {
    use image::codecs::gif::{GifEncoder, Repeat};
    use image::{Delay, Frame, Rgba, RgbaImage};
    const WIDTH: u32 = 120;
    const HEIGHT: u32 = 90;
    const SIDE: u32 = 24;
    const FRAMES: u32 = 6;
    let hash = url.bytes().fold(2_166_136_261_u32, |h, b| {
        (h ^ u32::from(b)).wrapping_mul(16_777_619)
    });
    let channel = |shift: u32| 80 + ((hash >> shift) & 0x7f) as u8;
    let ink = Rgba([channel(0), channel(8), channel(16), 255]);
    let mut out = Vec::new();
    {
        let mut encoder = GifEncoder::new(&mut out);
        encoder
            .set_repeat(Repeat::Infinite)
            .expect("an in-memory encoder takes the repeat");
        for i in 0..FRAMES {
            let mut image = RgbaImage::from_pixel(WIDTH, HEIGHT, Rgba([240, 244, 240, 255]));
            let x = 8 + i * (WIDTH - SIDE - 16) / (FRAMES - 1);
            for dy in 0..SIDE {
                for dx in 0..SIDE {
                    image.put_pixel(x + dx, 33 + dy, ink);
                }
            }
            let frame = Frame::from_parts(image, 0, 0, Delay::from_numer_denom_ms(120, 1));
            encoder
                .encode_frame(frame)
                .expect("an in-memory encoder takes the frame");
        }
    }
    out
}

/// The demo's copy of a picture: Giphy URLs are animated GIFs, avatars are small round PNGs
/// colored by the login, nothing else exists.
pub fn demo_media(url: &str) -> Option<(MediaKind, Vec<u8>)> {
    if url.starts_with("https://media.giphy.com/") {
        return Some((MediaKind::Gif, demo_gif_bytes(url)));
    }
    let login = url
        .strip_prefix("https://avatars.githubusercontent.com/")?
        .split('?')
        .next()?;
    Some((MediaKind::Png, demo_avatar_bytes(login)))
}

/// A 96 px disc in a color taken from `login`, standing in for a downloaded avatar.
fn demo_avatar_bytes(login: &str) -> Vec<u8> {
    use image::{ImageFormat, Rgba, RgbaImage};
    const SIDE: u32 = 96;
    let hash = login.bytes().fold(2_166_136_261_u32, |h, b| {
        (h ^ u32::from(b)).wrapping_mul(16_777_619)
    });
    let channel = |shift: u32| 60 + ((hash >> shift) & 0x7f) as u8;
    let ink = Rgba([channel(0), channel(8), channel(16), 255]);
    let mut image = RgbaImage::from_pixel(SIDE, SIDE, Rgba([0, 0, 0, 0]));
    let centre = (SIDE as f32 - 1.0) / 2.0;
    for (x, y, pixel) in image.enumerate_pixels_mut() {
        let (dx, dy) = (x as f32 - centre, y as f32 - centre);
        if dx * dx + dy * dy <= (SIDE as f32 / 2.0).powi(2) {
            *pixel = ink;
        }
    }
    let mut out = std::io::Cursor::new(Vec::new());
    image
        .write_to(&mut out, ImageFormat::Png)
        .expect("an in-memory encoder takes the picture");
    out.into_inner()
}

/// The profile the demo shows for `login`; only the demo people have one.
pub fn demo_profile(login: &str) -> Option<clusia_core::Profile> {
    let (name, company, bio) = match login {
        "octo" => (
            "Octo Cat",
            Some("@acme"),
            Some("Maintains acme/widgets. Reviews slowly, merges carefully."),
        ),
        "mona" => ("Mona Lisa", Some("Acme Widgets"), None),
        "hubot" => ("Hubot", None, Some("Automation for acme/widgets.")),
        _ => return None,
    };
    Some(clusia_core::Profile {
        login: login.to_string(),
        name: Some(name.to_string()),
        company: company.map(str::to_string),
        bio: bio.map(str::to_string),
        avatar_url: None,
    })
}

/// The branches of the demo repository at `path`, as the daemon lists them for the palette:
/// the checkout on `main`, a branch in a linked worktree beside it, the rest by last commit.
pub fn demo_branches(path: &str, now: i64) -> clusia_core::LocalBranches {
    let repo = path.trim_end_matches('/').to_string();
    let beside = |name: &str| match repo.rsplit_once('/') {
        Some((parent, _)) => format!("{parent}/{name}"),
        None => name.to_string(),
    };
    let branch =
        |name: &str, hours: i64, subject: &str, ahead: u32, behind: u32| clusia_core::LocalBranch {
            name: name.into(),
            sha: format!("{:0>40}", hours),
            committed: now - hours * 3600,
            subject: subject.into(),
            worktree: None,
            main_checkout: false,
            clusia: false,
            current: false,
            ahead: Some(ahead),
            behind: Some(behind),
        };
    let mut main = branch(
        "main",
        5,
        "Merge pull request #41 from octo/fix-cache",
        0,
        0,
    );
    main.current = true;
    main.main_checkout = true;
    main.worktree = Some(repo.clone());
    let mut login = branch(
        "feature/login",
        2,
        "feat: keep the session across restarts",
        3,
        1,
    );
    login.worktree = Some(beside("widgets-login"));
    let mut hotfix = branch(
        "hotfix/2.4.1",
        30,
        "fix: the cache key ignores the locale",
        1,
        6,
    );
    hotfix.worktree = Some(beside("widgets-hotfix"));
    let all = vec![
        main,
        login,
        hotfix,
        branch("feature/search", 20, "feat: search widgets by tag", 7, 2),
        branch("chore/deps", 74, "chore: bump serde to 1.0.229", 1, 12),
        branch(
            "spike/new-renderer",
            400,
            "wip: try a retained renderer",
            14,
            58,
        ),
    ];
    let mut list = clusia_core::LocalBranches::listed(repo, Some("main".into()), all, 200);
    list.left_out = 9;
    list
}

/// The review every demo scene shows (mockup `Review.png`).
pub fn demo_pr() -> PrRef {
    PrRef::new("rzorzal", "clusia", 123).expect("valid demo ref")
}

/// The code a demo diagram box shows: the lines of `patch`'s new side from three above `lines`
/// to three below, the ones the patch adds marked changed when the drawing is of the head. A
/// file the patch does not cover is "no longer available", as the daemon says it.
pub fn demo_diagram_code(
    path: &str,
    commit: &str,
    patch: Option<&str>,
    lines: (u32, u32),
    at_head: bool,
) -> DiagramCode {
    // As the daemon reads it: from the box's first line to two lines past its last, with only
    // the box's own added lines tinted.
    let from = lines.0.max(1);
    let to = lines.1.saturating_add(2);
    let shown: Vec<CodeLine> = patch
        .map(parse_patch)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|row| {
            let number = row.new?;
            (row.kind != RowKind::Removed && (from..=to).contains(&number)).then(|| CodeLine {
                number,
                text: row.text,
                changed: at_head && row.kind == RowKind::Added && number <= lines.1,
            })
        })
        .take(200)
        .collect();
    DiagramCode {
        path: path.into(),
        commit: commit.into(),
        start_line: shown.first().map_or(lines.0, |l| l.number),
        unavailable: shown.is_empty().then(|| {
            format!(
                "The code at {} is no longer available.",
                commit.get(..7).unwrap_or(commit)
            )
        }),
        lines: shown,
    }
}

/// The commit the first story of the outdated scene was written for (the mockup's "3f2a91c").
pub const DEMO_OLD_SHA: &str = "3f2a91c0d8e7b6a5f4e3d2c1b0a9f8e7d6c5b4a3";
const BASE_SHA: &str = "4f2a9c1e8d7b6a5f4e3d2c1b0a9f8e7d6c5b4a39";
const HEAD_SHA: &str = "9be1d07c3a2f4e5d6c7b8a9f0e1d2c3b4a5f6e7d";

/// `rzorzal/clusia#123 feat: auth refresh` by `octo`, opened by `rzorzal` as a reviewer: seven
/// files (+120 −34) with real patches in `view.diff`, checks passing, a conversation (one open
/// thread on `src/auth/refresh.rs:41`, one resolved thread, hubot's approval, two comments),
/// a draft of three items (ok, moved, obsolete), and the What's new rows of `WhatsNew.png`.
pub fn demo_review(now: i64) -> (ReviewView, Vec<NewsItem>) {
    let pr = demo_pr();
    let diff = demo_diff();
    let title = "feat: auth refresh";
    let detail = PrDetail {
        summary: PrSummary {
            pr: pr.clone(),
            title: title.into(),
            author: "octo".into(),
            url: "https://github.com/rzorzal/clusia/pull/123".into(),
            draft: false,
            updated_at: rfc3339(now - 300),
            comments: 5,
            requested_at: None,
            attention: Default::default(),
        },
        base_ref: "main".into(),
        head_ref: "octo:auth-refresh".into(),
        base_sha: BASE_SHA.into(),
        head_sha: HEAD_SHA.into(),
        additions: diff.iter().map(|f| f.additions).sum(),
        deletions: diff.iter().map(|f| f.deletions).sum(),
        changed_files: diff.len() as u64,
        clone_url: "https://github.com/rzorzal/clusia.git".into(),
        closed: false,
        merged: false,
        body: "Refreshes the access token a minute before it expires, so a long review never meets an expired one.".into(),
    };
    let mut review = Review::new(
        pr.clone(),
        title.into(),
        BASE_SHA.into(),
        HEAD_SHA.into(),
        now - 2 * 86_400,
    );
    review.updated_at = now - 600;
    review.last_seen_at = Some(now - 20 * 3600);
    review.last_checks = Some("pending".into());
    review.draft = demo_draft(now);
    let view = ReviewView {
        review,
        pr: detail,
        files: diff.iter().map(FileSummary::from).collect(),
        role: Role::Reviewer,
        worktree: Some("~/.clusia/worktrees/rzorzal/clusia/123".into()),
        viewer: Some("rzorzal".into()),
        checks: Some(ChecksSummary {
            total: 3,
            passed: 3,
            failed: 0,
            pending: 0,
        }),
        conversation: Some(demo_conversation(now)),
        diff,
    };
    (view, demo_news(now))
}

fn demo_draft(now: i64) -> Draft {
    let item = |id: &str, path: &str, line: u32, body: &str, status: ItemStatus| DraftItem {
        id: id.into(),
        kind: DraftKind::LineComment,
        origin: Origin::Human,
        anchor: Some(Anchor {
            path: path.into(),
            line,
            start_line: None,
            side: Side::Right,
            commit: HEAD_SHA.into(),
        }),
        body: body.into(),
        status,
        accepted: true,
        created_at: now - 3600,
        thread: None,
    };
    Draft {
        items: vec![
            item(
                "i1",
                "src/auth/refresh.rs",
                44,
                "Holding the lock across the network call means a slow exchange blocks every \
                 request. Could we re-check the expiry after taking the lock instead, and drop \
                 it before `exchange`?",
                ItemStatus::Ok,
            ),
            item(
                "i2",
                "src/auth/store.rs",
                88,
                "save() should write to a temp file and rename, so a crash never leaves half a \
                 token on disk.",
                ItemStatus::Moved {
                    from_path: "src/auth/store.rs".into(),
                    from_line: 81,
                },
            ),
            item(
                "i3",
                "src/client/http.rs",
                20,
                "This retry loop is gone in the new version. Remove or re-add this comment on \
                 the new code.",
                ItemStatus::Obsolete {
                    reason: "the line changed".into(),
                },
            ),
        ],
        next_id: 3,
    }
}

fn demo_conversation(now: i64) -> PrConversation {
    let url = |id: u64| format!("https://github.com/rzorzal/clusia/pull/123#discussion_r{id}");
    let post = |id: u64, author: &str, body: &str, age: i64| ThreadPost {
        database_id: Some(id),
        author: author.into(),
        body: body.into(),
        created_at: rfc3339(now - age),
        url: url(id),
    };
    PrConversation {
        threads: Vec::new(),
        comments: vec![
            IssueComment {
                id: 2001,
                author: "joao".into(),
                body: "Tested against the staging token server: the **refresh works** :white_check_mark:\n\nThe retry waits `30s` before it asks again, as the CLI does:\n\n```rust\nlet delay = Duration::from_secs(30);\n```".into(),
                created_at: rfc3339(now - 5 * 3600),
                url: "https://github.com/rzorzal/clusia/pull/123#issuecomment-2001".into(),
            },
            IssueComment {
                id: 2002,
                author: "octo".into(),
                body: "Thanks! _Rebased on main_ :tada: Here is the run on my machine:\n\n![party](https://media.giphy.com/media/demo-party/giphy.gif)\n\nNotes in the [auth guide](https://github.com/rzorzal/clusia/pull/98) 🐢".into(),
                created_at: rfc3339(now - 4 * 3600),
                url: "https://github.com/rzorzal/clusia/pull/123#issuecomment-2002".into(),
            },
        ],
        reviews: vec![ReviewInfo {
            id: 3001,
            author: "hubot".into(),
            state: "APPROVED".into(),
            body: "Looks good once the lock change lands.".into(),
            submitted_at: Some(rfc3339(now - 3 * 3600)),
            url: "https://github.com/rzorzal/clusia/pull/123#pullrequestreview-3001".into(),
            commit_id: None,
        }],
        review_threads: vec![
            ReviewThread {
                id: "PRRT_demo_refresh_41".into(),
                is_resolved: false,
                is_outdated: false,
                path: "src/auth/refresh.rs".into(),
                line: Some(41),
                start_line: None,
                side: Side::Right,
                viewer_can_reply: true,
                viewer_can_resolve: true,
                comments: vec![
                    post(
                        1001,
                        "mona",
                        "Why one minute? The CLI uses 30 seconds.",
                        6 * 3600,
                    ),
                    post(
                        1002,
                        "octo",
                        "Clock skew on the CI runners. 30 seconds would work too.",
                        2 * 3600,
                    ),
                    post(
                        1005,
                        "hubot",
                        "A minute is safer while the runners drift.",
                        3600,
                    ),
                ],
            },
            ReviewThread {
                id: "PRRT_demo_mod_3".into(),
                is_resolved: true,
                is_outdated: false,
                path: "src/auth/mod.rs".into(),
                line: Some(3),
                start_line: None,
                side: Side::Right,
                viewer_can_reply: true,
                viewer_can_resolve: true,
                comments: vec![
                    post(1003, "ana", "Does the store need to be public?", 26 * 3600),
                    post(1004, "octo", "No: it is pub(crate) now.", 25 * 3600),
                ],
            },
        ],
    }
}

/// What the demo agent suggests (mockup `AgentChat.png`).
pub fn demo_suggestion() -> Suggestion {
    Suggestion {
        id: "sug-5f0c1d2e3a4b".into(),
        file: "src/auth/refresh.rs".into(),
        line: Some(44),
        start_line: None,
        end_line: None,
        body: "Re-check `expires_at` after taking the lock, so callers that waited reuse the token the first one fetched.".into(),
    }
}

/// What the demo agent asks to run (mockup `Permission.png`): 1:52 left when it is asked.
pub fn demo_permission_request(now_ms: i64) -> PermissionRequest {
    PermissionRequest {
        id: "perm-7c1e5a90".into(),
        pr: demo_pr(),
        turn: 3,
        tool: "Bash".into(),
        summary: "cargo test -p clusia-auth refresh_race -- --nocapture".into(),
        reason: Some("To check that two refreshes at once don't exchange the token twice.".into()),
        prefix: Some("cargo test".into()),
        sandbox: true,
        deadline: now_ms + 112_000,
        detail: None,
        origin: clusia_protocol::TurnOrigin::Chat,
    }
}

/// The rule "Allow for this review" grants in the demo.
pub fn demo_permission_rules() -> Vec<String> {
    vec!["Bash(cargo test:*)".into()]
}

/// Every suggestion the demo agent can make (`--demo` accepts them by id).
pub fn demo_suggestions() -> Vec<Suggestion> {
    vec![demo_suggestion()]
}

/// The machine the demo's Config › Tests and Tests tab describe: Colima, running, 10 cores.
pub fn demo_test_engine() -> TestEngineInfo {
    TestEngineInfo {
        engine: Some(Engine {
            kind: EngineKind::Colima,
            cli: "/opt/homebrew/bin/docker".into(),
            endpoint: "unix:///Users/octo/.colima/default/docker.sock".into(),
            context: Some("colima".into()),
            running: true,
            start: Some("colima start".into()),
            compose: Some("2.29.1".into()),
        }),
        sandbox_ok: true,
        note: None,
        cores: 10,
    }
}

/// What the demo's test environments keep: 3 images 4.1 GB, caches 2.3 GB, outputs 0.8 GB.
pub fn demo_test_disk() -> DiskReport {
    let item = |kind, name: &str, bytes| DiskItem {
        kind,
        name: name.into(),
        repo: Some("rzorzal/clusia".into()),
        bytes,
    };
    DiskReport {
        items: vec![
            item(
                DiskKind::Image,
                "clusia/rzorzal-clusia:4f2a91c",
                1_500_000_000,
            ),
            item(
                DiskKind::Image,
                "clusia/rzorzal-clusia:b17e03d",
                1_400_000_000,
            ),
            item(
                DiskKind::Image,
                "clusia/rzorzal-blog:9c40a12",
                1_200_000_000,
            ),
            item(
                DiskKind::Volume,
                "clusia-cache-rzorzal-clusia-cargo",
                1_600_000_000,
            ),
            item(DiskKind::Cache, "rzorzal~clusia", 700_000_000),
            item(DiskKind::WorktreeDir, "node_modules", 800_000_000),
        ],
        total_bytes: 7_200_000_000,
        note: None,
    }
}

/// The states of the Tests tab the demo can stage; a scene is one of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DemoTests {
    Empty,
    Generating,
    Auto,
    Running,
    Failed,
    Refused,
    Stale,
    Proposal,
    Setup,
    /// `Setup` after the image build failed.
    SetupFailed,
    Functions,
    Config,
    /// `Functions` with a system in the recipe, approved, its forwarder built.
    System,
    /// `Functions` with a system the reviewer has not approved yet, and a step to set up.
    SystemSetup,
}

/// The image the demo recipe builds (the mockup's tag).
const TESTS_IMAGE: &str = "clusia/rzorzal-clusia:4f2a91c";
/// A commit the demo review has been past: what a stale run was made at.
const TESTS_OLD_HEAD: &str = "3a9c1e7b5d2f4a6c8e0b1d3f5a7c9e2b4d6f8a0c";
const TESTS_RECIPE_HASH: &str = "5d1c0f3a9b7e";
const TESTS_FAILING: &str = "store::refresh::failed_exchange_keeps_old_token";
/// The failure's message: libtest's panic line names the place, as `failure_place` reads it.
const TESTS_FAILURE: &str = "thread 'refresh::failed_exchange_keeps_old_token' panicked at src/auth/refresh.rs:44:9:\nassertion `left == right` failed\n  left: Token { value: \"\", .. }\n right: Token { value: \"old\", .. }";

/// The state of the demo's image step after a failed build.
pub fn demo_image_failure() -> StepState {
    StepState::Failed {
        message: "It exited with code 1".into(),
    }
}

/// The end of the output of that failed build.
pub fn demo_image_failure_tail() -> String {
    [
        "#8 [4/6] RUN cargo fetch",
        "#8 12.4 error: failed to download `widgets-core v0.9.2`",
        "#8 12.4 Caused by: failed to get `widgets-core` as a dependency of package `acme-widgets`",
        "#8 12.4 Caused by: network unreachable",
        "ERROR: failed to solve: process \"/bin/sh -c cargo fetch\" did not complete successfully: exit code: 101",
    ]
    .join("\n")
}

fn demo_tests_env(now: i64) -> EnvState {
    EnvState {
        head: HEAD_SHA.into(),
        probed_at: now - 600,
        engine: demo_test_engine().engine,
        runner: RunnerKind::Container,
        note: None,
        sandbox_ok: true,
        signals: RepoSignals {
            dockerfiles: vec!["Dockerfile".into()],
            lockfiles: vec!["Cargo.lock".into()],
            toolchains: vec!["rust 1.99".into()],
            ecosystems: vec![Ecosystem::Cargo],
            ..RepoSignals::default()
        },
        existing: Existing {
            images: vec![TESTS_IMAGE.into()],
            ..Existing::default()
        },
        inputs_hash: "c41f7a02".into(),
    }
}

fn demo_tests_recipe(by_hand: bool, services: &[&str]) -> RecipeSummary {
    RecipeSummary {
        hash: TESTS_RECIPE_HASH.into(),
        by_hand,
        runner: RunnerChoice::Auto,
        image: Some(TESTS_IMAGE.into()),
        setup: vec!["cargo fetch --locked".into()],
        all: "cargo test --workspace".into(),
        one: Some("cargo test -p store -- --exact {name}".into()),
        some: None,
        list: Some("cargo test --workspace -- --list".into()),
        results: ResultsFormat::Libtest,
        env: [
            (
                "DATABASE_URL".to_string(),
                "postgres://test:test@postgres/clusia".to_string(),
            ),
            ("API_KEY".to_string(), "fake_k3y_9a1".to_string()),
        ]
        .into(),
        functions: BTreeMap::new(),
        services: services.iter().map(|s| s.to_string()).collect(),
        problems: Vec::new(),
    }
}

/// The 38 results of the demo's near-the-change run: the failure first, then the four the mockup
/// lists, then thirty-three more that pass.
fn demo_test_results() -> Vec<TestCaseResult> {
    let result = |name: String, status, ms, file: &str, message: Option<&str>| TestCaseResult {
        name,
        file: Some(file.into()),
        status,
        duration_ms: Some(ms),
        message: message.map(String::from),
    };
    let mut results = vec![result(
        TESTS_FAILING.into(),
        TestStatus::Failed,
        210,
        "src/auth/refresh.rs",
        Some(TESTS_FAILURE),
    )];
    for (name, ms) in [
        ("store::refresh::two_callers_share_one_exchange", 1_840),
        ("http::retries_back_off", 9_800),
        ("store::save_round_trip", 1_200),
        ("config::reads_token_path", 20),
    ] {
        results.push(result(
            name.into(),
            TestStatus::Passed,
            ms,
            "tests/refresh.rs",
            None,
        ));
    }
    for i in 6..=38u64 {
        results.push(result(
            format!("store::cases::case_{i:02}"),
            TestStatus::Passed,
            30 + i,
            "tests/refresh.rs",
            None,
        ));
    }
    results
}

fn demo_test_run(now: i64, head: &str, age: i64) -> TestRun {
    TestRun {
        id: "run-3".into(),
        head: head.into(),
        scope: TestScope::NearChange,
        runner: RunnerKind::Container,
        command: "cargo test -p store refresh".into(),
        started_at: now - age,
        duration_ms: 48_200,
        exit_code: Some(101),
        outcome: RunOutcome::Failed,
        totals: Totals {
            passed: 37,
            failed: 1,
            skipped: 0,
        },
        results: demo_test_results(),
        log: Some(
            "/Users/hubot/Library/Application Support/Clusia/tests/logs/rzorzal~clusia~123/run-3.log"
                .into(),
        ),
        tail: format!("running 38 tests\ntest {TESTS_FAILING} ... FAILED\n\ntest result: FAILED. 37 passed; 1 failed; 0 ignored"),
    }
}

fn demo_github_checks() -> Vec<CheckRun> {
    ["build", "clippy", "test (macOS)", "test (linux)"]
        .into_iter()
        .map(|name| CheckRun {
            name: name.into(),
            status: "completed".into(),
            conclusion: Some("success".into()),
            started_at: None,
            completed_at: None,
            details_url: None,
        })
        .collect()
}

fn demo_tests_plan(steps: Vec<PlanStep>, done: bool) -> SetupPlan {
    let command = |key: &str, command: &str| PlanCommand {
        key: key.into(),
        command: command.into(),
    };
    SetupPlan {
        recipe_hash: TESTS_RECIPE_HASH.into(),
        steps,
        commands: vec![
            command("all", "cargo test --workspace"),
            command("one", "cargo test -p store -- --exact {name}"),
            command("list", "cargo test --workspace -- --list"),
        ],
        commands_approved: done,
        ready: done,
        blocked: None,
        system: None,
    }
}

/// The setup plan of the mockup: build, fetch, pull a service and start Clúsia's own copy of it
/// on the host.
fn demo_setup_steps(state: StepState, approved: bool) -> Vec<PlanStep> {
    let step =
        |id: &str, title: &str, command: &str, place, network, hint: Option<&str>| PlanStep {
            id: id.into(),
            title: title.into(),
            command: command.into(),
            place,
            network,
            hint: hint.map(String::from),
            state: state.clone(),
            approved,
            tail: None,
        };
    vec![
        step(
            STEP_IMAGE,
            "Build the image",
            "docker build --target test -t clusia/rzorzal-clusia:4f2a91c .",
            StepPlace::Container,
            true,
            Some("Builds on top of rust:1.99; a few minutes the first time"),
        ),
        step(
            "work:0",
            "Fetch the dependencies",
            "cargo fetch --locked",
            StepPlace::Container,
            true,
            None,
        ),
        step(
            STEP_SERVICES,
            "Pull the postgres service",
            "docker compose pull postgres",
            StepPlace::Container,
            true,
            None,
        ),
        step(
            STEP_STACK,
            "Start Clúsia's own postgres",
            "docker compose -p clusia-rzorzal-clusia-123 up -d postgres",
            StepPlace::Host,
            false,
            None,
        ),
    ]
}

/// What the daemon would answer `GetTests` with for the demo review in `state`; `now` is the
/// clock the ages are counted from.
pub fn demo_tests(now: i64, state: DemoTests) -> TestsView {
    let mut view = TestsView::new(HEAD_SHA);
    match state {
        DemoTests::Empty => view.env = Some(demo_tests_env(now)),
        DemoTests::Generating => {
            view.phase = TestsPhase::Generating {
                activity: Some(ACTIVITY_WRITING.into()),
            };
            view.env = Some(demo_tests_env(now));
        }
        DemoTests::Setup | DemoTests::SetupFailed => {
            view.phase = TestsPhase::NeedsSetup;
            let mut env = demo_tests_env(now);
            env.existing.images.clear();
            env.existing.reviewer_services = vec!["postgres".into()];
            view.env = Some(env);
            view.recipe = Some(demo_tests_recipe(false, &["postgres"]));
            let mut steps = demo_setup_steps(StepState::Missing, false);
            if state == DemoTests::SetupFailed {
                steps[0].state = demo_image_failure();
            }
            view.plan = Some(demo_tests_plan(steps, false));
        }
        DemoTests::Failed => {
            view.phase = TestsPhase::Failed {
                message: "The recipe is not valid: `all` is missing, so there is nothing to run."
                    .into(),
            };
            view.env = Some(demo_tests_env(now));
        }
        DemoTests::Refused => {
            view.phase = TestsPhase::NeedsSetup;
            view.env = Some(demo_tests_env(now));
            view.plan = Some(SetupPlan {
                recipe_hash: String::new(),
                steps: Vec::new(),
                commands: Vec::new(),
                commands_approved: false,
                ready: false,
                blocked: Some(
                    "This pull request ships its own .clusia folder. Clúsia will not run a recipe that comes with the code it tests."
                        .into(),
                ), system: None,
            });
        }
        DemoTests::Auto
        | DemoTests::Running
        | DemoTests::Stale
        | DemoTests::Proposal
        | DemoTests::Functions
        | DemoTests::Config
        | DemoTests::System
        | DemoTests::SystemSetup => {
            view.phase = TestsPhase::Ready;
            view.env = Some(demo_tests_env(now));
            view.recipe = Some(demo_tests_recipe(state == DemoTests::Proposal, &[]));
            view.plan = Some(demo_tests_plan(
                demo_setup_steps(StepState::Done, true)
                    .into_iter()
                    .filter(|s| s.id == STEP_IMAGE || s.id == "work:0")
                    .collect(),
                true,
            ));
            view.listed = Some(412);
            view.near = demo_test_results()
                .into_iter()
                .map(|r| NearTest {
                    name: r.name,
                    why: NearWhy::File,
                })
                .collect();
            view.github_checks = demo_github_checks();
            view.runs = vec![if state == DemoTests::Stale {
                demo_test_run(now, TESTS_OLD_HEAD, 5 * 3600)
            } else {
                demo_test_run(now, HEAD_SHA, 240)
            }];
            if state == DemoTests::Running {
                view.phase = TestsPhase::Running {
                    run: "run-4".into(),
                };
                view.runs[0].started_at = now - 3600;
            }
            if state == DemoTests::Proposal {
                view.proposal = Some(RecipeProposal {
                    text: "[tests]\nrunner = \"container\"\nall = \"cargo nextest run --workspace\"\nresults = \"junit:target/nextest/ci/junit.xml\"\n".into(),
                    hash: "b7e2a41c88d0".into(),
                    at: now - 120,
                });
            }
            if let (DemoTests::System | DemoTests::SystemSetup, Some(plan)) =
                (state, view.plan.as_mut())
            {
                let setup = state == DemoTests::SystemSetup;
                plan.system = Some(demo_system_plan(!setup));
                if setup {
                    plan.steps.push(
                        demo_setup_steps(StepState::Missing, false)
                            .into_iter()
                            .find(|s| s.id == STEP_STACK)
                            .expect("the stack step"),
                    );
                    plan.ready = false;
                }
            }
            if let (DemoTests::System | DemoTests::SystemSetup, Some(recipe)) =
                (state, view.recipe.as_mut())
            {
                recipe.runner = RunnerChoice::Container;
                recipe.services = vec!["postgres".into()];
            }
        }
    }
    view
}

/// The states of the System sub-tab the demo can stage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DemoSystem {
    Idle,
    Running,
    Unhealthy,
    /// Not approved yet: the setup plan asks first.
    Setup,
}

const SYSTEM_START: &str = "cargo run -q --bin auth-api -- --port 8080";
const SYSTEM_HEALTH: &str = "GET /health on api";
const SYSTEM_HOST_PORTS: [u16; 2] = [49152, 49153];

fn demo_system_ports() -> Vec<SystemPort> {
    vec![
        SystemPort {
            name: "api".into(),
            port: 8080,
            path: "/".into(),
        },
        SystemPort {
            name: "admin".into(),
            port: 9090,
            path: "/admin".into(),
        },
    ]
}

fn demo_system_env() -> BTreeMap<String, String> {
    [
        (
            "DATABASE_URL".to_string(),
            "postgres://test:test@postgres/auth".to_string(),
        ),
        ("RUST_LOG".to_string(), "info".to_string()),
    ]
    .into()
}

/// The endpoints the demo pull request changes, as the agent read them from the diff.
fn demo_endpoints() -> Vec<Endpoint> {
    vec![
        Endpoint {
            method: HttpMethod::Post,
            path: "/oauth/token".into(),
            port: "api".into(),
            why: "Refresh now goes through the shared queue; concurrent callers wait for one exchange.".into(),
            new: false,
            headers: BTreeMap::from([(
                "content-type".to_string(),
                "application/x-www-form-urlencoded".to_string(),
            )]),
            body: Some("grant_type=refresh_token&refresh_token=fake_rt_7c2e".into()),
            params: BTreeMap::new(),
        },
        Endpoint {
            method: HttpMethod::Get,
            path: "/oauth/status".into(),
            port: "api".into(),
            why: "New: reports the queue length and the last exchange.".into(),
            new: true,
            headers: BTreeMap::new(),
            body: None,
            params: BTreeMap::new(),
        },
        Endpoint {
            method: HttpMethod::Delete,
            path: "/oauth/token/{id}".into(),
            port: "api".into(),
            why: "Revoking now also drops queued waiters for that token.".into(),
            new: false,
            headers: BTreeMap::new(),
            body: None,
            params: BTreeMap::from([("id".to_string(), "fake_tok_1".to_string())]),
        },
    ]
}

/// The SYSTEM section of the demo recipe's setup plan, approved or not; its forwarder is built.
fn demo_system_plan(approved: bool) -> SystemPlan {
    SystemPlan {
        steps: vec![PlanStep {
            id: STEP_FORWARDER.into(),
            title: "Build Clúsia's port forwarder".into(),
            command: "docker build -t clusia/forwarder:1 -".into(),
            place: StepPlace::Host,
            network: false,
            hint: None,
            state: StepState::Done,
            approved: true,
            tail: None,
        }],
        start: SYSTEM_START.into(),
        health: Some("GET /health on api, every 1 s, 60 s at most".into()),
        ports: demo_system_ports(),
        env: demo_system_env(),
        services: vec!["postgres".into()],
        network: false,
        endpoints: demo_endpoints().iter().map(Endpoint::id).collect(),
        approved,
        blocked: None,
    }
}

/// The system of the demo review in one of the mockups' states, at `HEAD_SHA`; `now` is Unix
/// seconds.
pub fn demo_system(now: i64, state: DemoSystem) -> SystemView {
    let mut view = SystemView::new(HEAD_SHA);
    view.support = match state {
        DemoSystem::Setup => SystemSupport::NeedsApproval,
        _ => SystemSupport::Ready,
    };
    view.spec = Some(SystemSpecView {
        start: SYSTEM_START.into(),
        note: Some("First start builds the app in the container: about 2 min.".into()),
        ports: demo_system_ports(),
        health: Some(SYSTEM_HEALTH.into()),
        health_timeout_secs: Some(60),
        services: vec!["postgres".into()],
        env: demo_system_env(),
    });
    let live = matches!(state, DemoSystem::Running | DemoSystem::Unhealthy);
    view.ports = demo_system_ports()
        .into_iter()
        .zip(SYSTEM_HOST_PORTS)
        .map(|(p, host)| {
            let host_port = live.then_some(host);
            let mut port = PortView {
                name: p.name,
                port: p.port,
                path: p.path,
                host_port,
                url: None,
            };
            port.url = port_url(&port);
            port
        })
        .collect();
    view.services = vec![ServiceView {
        name: "postgres".into(),
        state: match state {
            DemoSystem::Running => ServiceState::Up,
            DemoSystem::Unhealthy => ServiceState::Exited { code: Some(1) },
            DemoSystem::Idle | DemoSystem::Setup => ServiceState::NotStarted,
        },
    }];
    view.endpoints = EndpointsView {
        list: demo_endpoints()
            .into_iter()
            .map(|e| EndpointView {
                id: e.id(),
                curl: live.then(|| curl_command(&e, SYSTEM_HOST_PORTS[0])),
                last: None,
                endpoint: e,
            })
            .collect(),
        written_head: Some(HEAD_SHA.into()),
        ..EndpointsView::default()
    };
    if live {
        view.started_head = Some(HEAD_SHA.into());
        view.processes = vec![
            ProcessView {
                id: "start".into(),
                label: "api".into(),
                last: 6,
                log: None,
            },
            ProcessView {
                id: "service:postgres".into(),
                label: "postgres".into(),
                last: 6,
                log: None,
            },
        ];
    }
    match state {
        DemoSystem::Idle | DemoSystem::Setup => {}
        DemoSystem::Running => {
            view.state = SystemState::Running;
            view.running_since = Some(now - 150);
            view.health = Some(HealthCheck {
                ok: true,
                result: "200".into(),
                at: now - 1,
                failing_since: None,
            });
            view.endpoints.list[0].last = Some(demo_send_result("POST /oauth/token", now - 5));
        }
        DemoSystem::Unhealthy => {
            view.state = SystemState::Unhealthy;
            view.running_since = Some(now - 90);
            view.health = Some(HealthCheck {
                ok: false,
                result: "503".into(),
                at: now - 1,
                failing_since: Some(now - 60),
            });
            view.failure = Some(SystemFailure {
                command: "docker compose -p clusia-clusia-123 up -d postgres".into(),
                place: StepPlace::Host,
                exit_code: Some(1),
                message: format!(
                    "postgres {}",
                    service_text(&ServiceState::Exited { code: Some(1) })
                ),
                process: Some("service:postgres".into()),
                tail: demo_postgres_lines().join("\n"),
            });
        }
    }
    view
}

fn demo_postgres_lines() -> Vec<String> {
    [
        "The files belonging to this database system will be owned by user \"postgres\".",
        "initdb: error: directory \"/var/lib/postgresql/data\" exists but is not empty",
        "initdb: hint: If you want to create a new database system, either remove or empty",
        "the directory \"/var/lib/postgresql/data\" or run initdb with an argument other than",
        "\"/var/lib/postgresql/data\".",
        "postgres exited with code 1",
    ]
    .map(String::from)
    .to_vec()
}

/// The log of one process of the demo system, numbered from 1: the app's start, or postgres
/// failing; an unknown process has no lines.
pub fn demo_system_logs(process: &str) -> LogTail {
    let lines = match process {
        "start" => [
            "12:01:04 INFO auth_api: connected to postgres",
            "12:01:04 INFO auth_api: listening on 0.0.0.0:8080",
            "12:01:05 INFO health: GET /health 200 1ms",
            "12:02:41 INFO token: POST /oauth/token grant=refresh_token",
            "12:02:41 INFO queue: 1 waiter, starting exchange",
            "12:02:41 INFO token: exchange done in 34ms, 200",
        ]
        .map(String::from)
        .to_vec(),
        "service:postgres" => demo_postgres_lines(),
        _ => Vec::new(),
    };
    LogTail {
        process: process.into(),
        first: 1,
        lines,
    }
}

/// What a Send of `endpoint` (`<METHOD> <path>`) to the demo system answers, at `at`.
pub fn demo_send_result(endpoint: &str, at: i64) -> SendResult {
    let found = demo_endpoints().into_iter().find(|e| e.id() == endpoint);
    let method = found.as_ref().map_or(HttpMethod::Get, |e| e.method);
    let path = found
        .as_ref()
        .map_or_else(|| "/".to_string(), clusia_core::system::endpoint_target);
    let body = if method == HttpMethod::Post {
        r#"{"access_token":"fake_at_91d0","expires_in":3600}"#
    } else {
        r#"{"queue":0}"#
    };
    SendResult {
        endpoint: endpoint.into(),
        method,
        url: format!("http://127.0.0.1:{}{path}", SYSTEM_HOST_PORTS[0]),
        status: Some(200),
        reason: Some("OK".into()),
        took_ms: 38,
        headers: vec![("content-type".into(), "application/json".into())],
        body: body.into(),
        body_bytes: 214,
        truncated: false,
        error: None,
        at,
    }
}

/// The twelve results the demo's running scene has so far.
pub fn demo_live_results() -> Vec<TestCaseResult> {
    (1..=12u64)
        .map(|i| TestCaseResult {
            name: format!("store::cases::case_{i:02}"),
            file: Some("tests/refresh.rs".into()),
            status: TestStatus::Passed,
            duration_ms: Some(20 + i),
            message: None,
        })
        .collect()
}

/// The end of the output of the demo's running scene.
pub fn demo_live_tail() -> String {
    (9..=12)
        .map(|i| format!("test store::cases::case_{i:02} ... ok\n"))
        .collect()
}

/// The states of the Run Function tests sub-tab the scenes need.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DemoFunctions {
    /// The mockup's data: `TokenStore::refresh` with a failed case.
    Mockup,
    /// A run of every case, six of fourteen done.
    Running,
    /// `Config::token_path` has cases written for another signature.
    Stale,
    /// The mockup's data, for the scene that opens the driver.
    Driver,
}

fn demo_param(name: &str, label: &str, kind: ParamKind) -> Param {
    Param {
        name: name.into(),
        label: label.into(),
        kind,
    }
}

/// One case of a demo function. The case's hash and its result's are `<slug>:<id>`, and a
/// result belongs to the view's head, so a result is current.
fn demo_case(
    slug: &str,
    id: &str,
    name: &str,
    values: &[(&str, &str)],
    expect: Expect,
    result: Option<(CaseStatus, u64)>,
    now: i64,
) -> CaseView {
    let hash = format!("{slug}:{id}");
    let result = result.map(|(status, took_ms)| CaseResult {
        case: id.into(),
        head: HEAD_SHA.into(),
        hash: hash.clone(),
        status,
        returned: Some(expect.returned.clone().unwrap_or_else(|| "Ok(())".into())),
        returned_expected: expect.returned.clone(),
        error: None,
        state: expect
            .state
            .iter()
            .map(|(name, value)| StateCheck {
                name: name.clone(),
                got: Some(value.clone()),
                expected: Some(value.clone()),
            })
            .collect(),
        output: String::new(),
        took_ms,
        runner: RunnerKind::Container,
        exit_code: Some(if status == CaseStatus::Passed { 0 } else { 1 }),
        message: None,
        at: now,
    });
    CaseView {
        id: id.into(),
        name: name.into(),
        origin: CaseOrigin::Agent,
        edited: false,
        values: values
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
        expect,
        hash,
        result,
    }
}

/// What a case expects: the text it returns and the state it leaves.
fn demo_expect(returned: &str, state: &[(&str, &str)]) -> Expect {
    Expect {
        returned: Some(returned.into()),
        state: state
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
    }
}

struct DemoFunctionSpec<'a> {
    file: &'a str,
    qualified: &'a str,
    change: FunctionChange,
    start_line: u32,
    diff_lines: Option<(u32, u32)>,
    signature: &'a str,
    state_label: Option<&'a str>,
    params: Vec<Param>,
}

/// A demo function with its cases; the hash is set by `demo_finish`.
fn demo_fn_view(spec: DemoFunctionSpec, cases: impl FnOnce(&str) -> Vec<CaseView>) -> FunctionView {
    let slug = function_slug(spec.file, spec.qualified);
    let name = spec
        .qualified
        .rsplit("::")
        .next()
        .unwrap_or(spec.qualified)
        .to_string();
    let cases = cases(&slug);
    FunctionView {
        driver: Some(format!(".clusia/functions/{slug}/driver.rs")),
        slug,
        qualified: spec.qualified.into(),
        name,
        file: spec.file.into(),
        lang: Some(FunctionLang::Rust),
        change: spec.change,
        signature: spec.signature.into(),
        start_line: spec.start_line,
        diff_lines: spec.diff_lines,
        params: spec.params,
        state_label: spec.state_label.map(Into::into),
        support: Support::Ready,
        cases,
        hash: String::new(),
    }
}

/// Recomputes every hash of a view after its state changed.
fn demo_finish(mut view: FunctionsView) -> FunctionsView {
    for f in &mut view.functions {
        let cases: Vec<(String, String)> = f
            .cases
            .iter()
            .map(|c| (c.id.clone(), c.hash.clone()))
            .collect();
        f.hash = function_hash(&f.slug, &f.signature, &f.params, &f.support, &cases);
    }
    view.hash = view_hash(&view.functions);
    view
}

/// What the daemon would answer `GetFunctions` with for the demo review in `state`; `now` is the
/// clock the results' times are counted from.
pub fn demo_functions(now: i64, state: DemoFunctions) -> FunctionsView {
    use CaseStatus::Passed;
    let refresh = demo_fn_view(
        DemoFunctionSpec {
            file: "store/refresh.rs",
            qualified: "TokenStore::refresh",
            change: FunctionChange::Changed,
            start_line: 40,
            diff_lines: Some((44, 52)),
            signature: "pub async fn refresh(&self, now: Instant) -> Result<Token, RefreshError>",
            state_label: Some("Store"),
            params: vec![
                demo_param("stored_token", "stored token", ParamKind::Text),
                demo_param("now", "now", ParamKind::Text),
                demo_param("endpoint_status", "endpoint status", ParamKind::Int),
                demo_param("endpoint_latency", "endpoint latency", ParamKind::Text),
                demo_param("endpoint_body", "endpoint body", ParamKind::Json),
            ],
        },
        |slug| {
            let case = |id, name, values: &[(&str, &str)], expect, took| {
                demo_case(slug, id, name, values, expect, Some((Passed, took)), now)
            };
            let mut a1 = case(
                "a1",
                "Endpoint fails, old token kept",
                &[
                    ("stored_token", "\"old\", expires +10 s"),
                    ("now", "+15 s"),
                    ("endpoint_status", "500"),
                    ("endpoint_latency", "200 ms"),
                    ("endpoint_body", r#"{"error": "server_error"}"#),
                ],
                demo_expect("Err(RefreshError::Http(500))", &[("token", "\"old\"")]),
                210,
            );
            // The mockup shows the reviewer's change to this agent case, and its Reset.
            a1.edited = true;
            if let Some(r) = a1.result.as_mut() {
                r.status = CaseStatus::Failed;
                r.state = vec![StateCheck {
                    name: "token".into(),
                    got: Some("\"\"".into()),
                    expected: Some("\"old\"".into()),
                }];
                r.output = "WARN refresh failed: 500\nstore cleared before retry".into();
            }
            vec![
                a1,
                case(
                    "a2",
                    "Valid token, no exchange",
                    &[
                        ("stored_token", "\"fresh\", expires +50 s"),
                        ("now", "+15 s"),
                        ("endpoint_status", "200"),
                        ("endpoint_latency", "20 ms"),
                        ("endpoint_body", r#"{"token": "new"}"#),
                    ],
                    demo_expect("Ok(Token(\"fresh\"))", &[("token", "\"fresh\"")]),
                    10,
                ),
                case(
                    "a3",
                    "Expired token, one exchange",
                    &[
                        ("stored_token", "\"stale\", expires -5 s"),
                        ("now", "+15 s"),
                        ("endpoint_status", "200"),
                        ("endpoint_latency", "120 ms"),
                        ("endpoint_body", r#"{"token": "new"}"#),
                    ],
                    demo_expect("Ok(Token(\"new\"))", &[("token", "\"new\"")]),
                    320,
                ),
                case(
                    "a4",
                    "Two callers at once share one exchange",
                    &[
                        ("stored_token", "\"stale\", expires -5 s"),
                        ("now", "+15 s"),
                        ("endpoint_status", "200"),
                        ("endpoint_latency", "900 ms"),
                        ("endpoint_body", r#"{"token": "new"}"#),
                    ],
                    demo_expect("Ok(Token(\"new\"))", &[("exchanges", "1")]),
                    1840,
                ),
            ]
        },
    );
    let not_run = |slug: &str, names: &[&str], values: &[(&str, &str)]| -> Vec<CaseView> {
        names
            .iter()
            .enumerate()
            .map(|(i, name)| {
                demo_case(
                    slug,
                    &format!("a{}", i + 1),
                    name,
                    values,
                    Expect::default(),
                    None,
                    now,
                )
            })
            .collect()
    };
    let exchange = demo_fn_view(
        DemoFunctionSpec {
            file: "store/refresh.rs",
            qualified: "TokenStore::exchange",
            change: FunctionChange::New,
            start_line: 88,
            diff_lines: Some((88, 112)),
            signature: "async fn exchange(&self, refresh_token: &str) -> Result<Token, RefreshError>",
            state_label: Some("Store"),
            params: vec![
                demo_param("refresh_token", "refresh token", ParamKind::Text),
                demo_param("endpoint_status", "endpoint status", ParamKind::Int),
            ],
        },
        |slug| {
            not_run(
                slug,
                &["Accepted token", "Rejected token", "Endpoint unreachable"],
                &[("refresh_token", "\"r-1\""), ("endpoint_status", "200")],
            )
        },
    );
    let backoff = demo_fn_view(
        DemoFunctionSpec {
            file: "http/retry.rs",
            qualified: "backoff_delay",
            change: FunctionChange::Signature,
            start_line: 12,
            diff_lines: Some((12, 20)),
            signature: "pub fn backoff_delay(attempt: u32, base_ms: u64) -> Duration",
            state_label: None,
            params: vec![
                demo_param("attempt", "attempt", ParamKind::Int),
                demo_param("base_ms", "base ms", ParamKind::Int),
            ],
        },
        |slug| {
            let rows: [(&str, &str, u64); 5] = [
                ("First attempt", "0", 3),
                ("Second attempt", "1", 4),
                ("Doubles each time", "2", 2),
                ("Capped at the maximum", "10", 5),
                ("Very large attempt", "64", 6),
            ];
            rows.iter()
                .enumerate()
                .map(|(i, (name, attempt, took))| {
                    demo_case(
                        slug,
                        &format!("a{}", i + 1),
                        name,
                        &[("attempt", attempt), ("base_ms", "100")],
                        Expect::default(),
                        Some((Passed, *took)),
                        now,
                    )
                })
                .collect()
        },
    );
    let token_path = demo_fn_view(
        DemoFunctionSpec {
            file: "config.rs",
            qualified: "Config::token_path",
            change: FunctionChange::Changed,
            start_line: 30,
            diff_lines: Some((31, 36)),
            signature: "pub fn token_path(&self) -> PathBuf",
            state_label: None,
            params: vec![demo_param("home", "home folder", ParamKind::Text)],
        },
        |slug| {
            not_run(
                slug,
                &["Home folder is set", "Home folder is empty"],
                &[("home", "/home/mona")],
            )
        },
    );
    let mut view = FunctionsView::new(HEAD_SHA);
    view.functions = vec![refresh, exchange, backoff, token_path];
    view.unsupported = vec!["ui/badge.swift".into()];
    match state {
        DemoFunctions::Mockup | DemoFunctions::Driver => {}
        DemoFunctions::Running => {
            let current = CaseRef {
                function: view.functions[1].slug.clone(),
                case: "a1".into(),
            };
            view.activity = Some(FunctionsActivity::Running {
                run: "run-demo".into(),
                scope: CaseScope::All,
                total: 14,
                done: 6,
                current: Some(current),
            });
        }
        DemoFunctions::Stale => {
            view.functions[3].support = Support::Stale {
                reason: "The signature changed since these cases were written".into(),
            };
        }
    }
    demo_finish(view)
}

/// The driver the demo shows for `TokenStore::refresh`.
pub fn demo_driver() -> DriverCode {
    let slug = function_slug("store/refresh.rs", "TokenStore::refresh");
    DriverCode {
        path: format!(".clusia/functions/{slug}/driver.rs"),
        function: slug,
        hash: "9f2c4e6a8b0d1f3a5c7e9b1d3f5a7c9e0b2d4f6a8c0e1b3d5f7a9c1e3b5d7f90".into(),
        text: r#"use rzorzal_auth::store::TokenStore;
use std::time::{Duration, Instant};

fn arg(name: &str) -> String {
    std::env::var(format!("CLUSIA_ARG_{}", name.to_uppercase())).unwrap_or_default()
}

fn line(text: &str) {
    println!("{} {}", std::env::var("CLUSIA_MARK").unwrap_or_default(), text);
}

#[test]
fn clusia_case() {
    let store = TokenStore::with_token(&arg("stored_token"));
    let status: u16 = arg("endpoint_status").parse().unwrap_or(200);
    store.serve_endpoint(status, &arg("endpoint_body"));
    let started = Instant::now();
    let outcome = futures::executor::block_on(store.refresh(Instant::now() + Duration::from_secs(15)));
    line(&format!("returned {outcome:?}"));
    line(&format!("state token {:?}", store.token()));
    line(&format!("took {}", started.elapsed().as_millis()));
    line("done");
}
"#
        .into(),
    }
}

/// A good harness test: Claude Code answered in 1.8 s.
pub fn demo_probe() -> ProbeResult {
    ProbeResult {
        ok: true,
        version: Some("2.1.294".into()),
        program: "/opt/homebrew/bin/claude".into(),
        elapsed_ms: 1800,
        error: None,
        harness: "Claude Code".into(),
        signed_in: None,
        account: None,
    }
}

/// The settings that make the demo use Codex.
pub const CODEX_DEMO_SETTINGS: [(&str, &str); 2] = [
    ("harness.kind", "codex"),
    ("harness.program", "/opt/homebrew/bin/codex"),
];

/// The demo with Codex chosen as the agent.
pub fn demo_codex(now: i64) -> Snapshot {
    let mut snap = demo(now);
    for (key, value) in CODEX_DEMO_SETTINGS {
        crate::snapshot::apply_config_locally(&mut snap.config, key, value)
            .expect("the demo setting is valid");
    }
    snap
}

/// A good Codex test: it answered in 0.4 s and is signed in with ChatGPT.
pub fn demo_codex_probe() -> ProbeResult {
    ProbeResult {
        ok: true,
        version: Some("0.162.1".into()),
        program: "/opt/homebrew/bin/codex".into(),
        elapsed_ms: 400,
        error: None,
        harness: "Codex".into(),
        signed_in: Some(true),
        account: Some("Logged in using ChatGPT".into()),
    }
}

/// The settings that make the demo use a custom command called Echo. The program is only a
/// string to show: the demo never starts it.
pub const CUSTOM_DEMO_SETTINGS: [(&str, &str); 3] = [
    ("harness.kind", "custom"),
    ("harness.program", "/usr/local/bin/echo-harness"),
    ("harness.custom_name", "Echo"),
];

/// The demo with a custom command chosen as the agent.
pub fn demo_custom(now: i64) -> Snapshot {
    let mut snap = demo(now);
    for (key, value) in CUSTOM_DEMO_SETTINGS {
        crate::snapshot::apply_config_locally(&mut snap.config, key, value)
            .expect("the demo setting is valid");
    }
    snap
}

/// A good custom-command test: Echo answered the probe in 0.2 s.
pub fn demo_custom_probe() -> ProbeResult {
    ProbeResult {
        ok: true,
        version: Some("1.0".into()),
        program: "/usr/local/bin/echo-harness".into(),
        elapsed_ms: 200,
        error: None,
        harness: "Echo".into(),
        signed_in: None,
        account: None,
    }
}

/// A request of kind `other`: it names no command or path, so it has no rule to grant.
pub fn demo_permission_other(now_ms: i64) -> PermissionRequest {
    PermissionRequest {
        id: "perm-other-1".into(),
        pr: demo_pr(),
        turn: 3,
        tool: "Other".into(),
        summary: "Remove the build cache".into(),
        reason: Some("To rebuild from a clean state before running the tests.".into()),
        prefix: None,
        sandbox: false,
        deadline: now_ms + 112_000,
        detail: None,
        origin: clusia_protocol::TurnOrigin::Chat,
    }
}

/// The first-run scan when both harnesses are installed.
pub fn demo_first_run_both() -> FirstRun {
    let mut first_run = demo_first_run();
    for h in &mut first_run.harnesses {
        if h.kind == HarnessKind::Codex {
            h.path = Some("/opt/homebrew/bin/codex".into());
            h.version = Some("0.162.1".into());
        }
    }
    first_run
}

/// The demo review's chat, one inner list per turn: the summary the agent wrote when the
/// review opened (with a denied command), then the question and answer of `AgentChat.png`.
pub fn demo_agent_turns(now: i64) -> Vec<Vec<AgentLogEntry>> {
    let at = |ago: i64| now - ago;
    let first = vec![
        AgentLogEntry::ToolUse {
            at: at(3_600),
            turn: 1,
            summary: "Read src/auth/refresh.rs".into(),
        },
        AgentLogEntry::Permission {
            at: at(3_599),
            turn: 1,
            tool: "Bash".into(),
            summary: "cargo test".into(),
            outcome: PermissionOutcome::Denied,
        },
        AgentLogEntry::Text {
            at: at(3_598),
            turn: 1,
            text: "**Summary.** This pull request makes `TokenStore::refresh` safe to call from several tasks at once.\n\n- the token is refreshed one minute before it expires\n- a lock stops two callers from exchanging the same refresh token\n\nI could not run the tests: you denied the command.".into(),
        },
        AgentLogEntry::Done {
            at: at(3_596),
            turn: 1,
            duration_ms: 4_200,
        },
    ];
    let second = vec![
        AgentLogEntry::User {
            at: at(120),
            turn: 2,
            text: "Is the new lock needed at all, or would re-checking the expiry be enough?".into(),
        },
        AgentLogEntry::ToolUse {
            at: at(119),
            turn: 2,
            summary: "Read src/auth/store.rs and client/http.rs".into(),
        },
        AgentLogEntry::ToolUse {
            at: at(118),
            turn: 2,
            summary: "Searched for refresh_lock · 3 uses".into(),
        },
        AgentLogEntry::Text {
            at: at(117),
            turn: 2,
            text: "The lock is needed: two requests that both see an expired token would otherwise exchange the same refresh token twice, and GitHub rejects the second one.\n\nWhat's not needed is holding it during the network call. Re-check the expiry right after taking the lock; most callers will find a fresh token and leave at once.".into(),
        },
        AgentLogEntry::Suggestion {
            at: at(116),
            turn: 2,
            suggestion: demo_suggestion(),
        },
        AgentLogEntry::Done {
            at: at(115),
            turn: 2,
            duration_ms: 1_800,
        },
    ];
    vec![first, second]
}

/// The whole demo chat, oldest first, as the daemon's log would give it.
pub fn demo_agent_log(now: i64) -> Vec<AgentLogEntry> {
    demo_agent_turns(now).concat()
}

/// The ids of the findings `draft` already holds: an item a check wrote (origin Security or
/// Audit) on the finding's file and line.
pub fn demo_accepted(results: &[CheckResult], draft: &Draft) -> Vec<String> {
    results
        .iter()
        .flat_map(|r| &r.findings)
        .filter(|f| {
            draft.items.iter().any(|i| {
                matches!(i.origin, Origin::Security | Origin::Audit)
                    && i.anchor
                        .as_ref()
                        .is_some_and(|a| a.path == f.file && Some(a.line) == f.line)
            })
        })
        .map(|f| f.id.clone())
        .collect()
}

/// `demo_checks` as the tell a scene sends through the outbox. The findings `draft` already
/// holds are accepted; nothing is dismissed.
pub fn demo_checks_tell(pr: &PrRef, now: i64, draft: &Draft) -> Tell {
    let (results, states) = demo_checks(now);
    let accepted = demo_accepted(&results, draft);
    Tell::Checks(ChecksTell::Loaded {
        pr: pr.clone(),
        results,
        states,
        accepted,
        dismissed: Vec::new(),
    })
}

const DIAGRAMS_V1_COMMIT: &str = "3f2a1c0e8d7b6a5f4e3d2c1b0a9f8e7d6c5b4a39";

fn dg_node(id: &str, label: &str, sub: Option<&str>, shape: Shape, change: Change) -> Node {
    Node {
        id: id.into(),
        label: label.into(),
        sub: sub.map(Into::into),
        shape,
        rows: Vec::new(),
        divider_after: None,
        anchor: None,
        change,
        note: None,
        history: None,
    }
}

fn dg_at(mut node: Node, path: &str, start_line: u32, end_line: u32) -> Node {
    node.anchor = Some(CodeAnchor {
        path: path.into(),
        start_line,
        end_line,
    });
    node
}

fn dg_rows(mut node: Node, rows: &[(&str, Option<RowKey>, Option<Change>)]) -> Node {
    node.rows = rows
        .iter()
        .map(|(text, key, change)| Row {
            text: (*text).into(),
            key: *key,
            change: *change,
        })
        .collect();
    node
}

fn dg_edge(from: &str, to: &str, label: Option<&str>, change: Change) -> Edge {
    Edge {
        from: from.into(),
        to: to.into(),
        label: label.map(Into::into),
        style: LineStyle::Solid,
        ends: [None, None],
        change,
        history: None,
    }
}

fn dg_ends(mut edge: Edge, from: &str, to: &str) -> Edge {
    edge.ends = [Some(from.into()), Some(to.into())];
    edge
}

fn dg_message(from: &str, to: &str, label: &str, reply: bool, change: Change) -> Message {
    Message {
        from: from.into(),
        to: to.into(),
        label: label.into(),
        reply,
        change,
        history: None,
    }
}

fn dg_spec(key: &str, kind: DiagramKind, title: &str, caption: &str) -> DiagramSpec {
    DiagramSpec {
        key: key.into(),
        kind,
        title: title.into(),
        caption: caption.into(),
        nodes: Vec::new(),
        edges: Vec::new(),
        groups: Vec::new(),
        messages: Vec::new(),
    }
}

/// Marks every node, edge and message of `spec` as `Same`, then applies `marks`: the ids of
/// nodes (`"id"`), edges (`"from>to"`) or messages (`"#n"`, one-based) and what changed.
fn dg_history(mut spec: DiagramSpec, marks: &[(&str, History)]) -> DiagramSpec {
    let mark = |name: &str| {
        marks
            .iter()
            .find(|(n, _)| *n == name)
            .map_or(History::Same, |m| m.1)
    };
    for node in &mut spec.nodes {
        node.history = Some(mark(&node.id));
    }
    for edge in &mut spec.edges {
        edge.history = Some(mark(&format!("{}>{}", edge.from, edge.to)));
    }
    for (i, message) in spec.messages.iter_mut().enumerate() {
        message.history = Some(mark(&format!("#{}", i + 1)));
    }
    spec
}

fn dg_flow() -> DiagramSpec {
    let mut s = dg_spec(
        "flow",
        DiagramKind::Flow,
        "Token refresh flow",
        "Click a box to comment on its code",
    );
    s.nodes = vec![
        dg_at(
            dg_node(
                "http",
                "HTTP client",
                Some("client/http.rs"),
                Shape::Box,
                Change::Unchanged,
            ),
            "src/client/http.rs",
            12,
            36,
        ),
        dg_at(
            dg_node(
                "refresh",
                "TokenStore::refresh",
                Some("+9 −2 · 1 draft comment"),
                Shape::Box,
                Change::Changed,
            ),
            "src/auth/refresh.rs",
            38,
            48,
        ),
        dg_node(
            "oauth",
            "OAuth token endpoint",
            Some("github.com · external"),
            Shape::External,
            Change::Unchanged,
        ),
        dg_at(
            dg_node(
                "lock",
                "refresh_lock",
                Some("Mutex<()> · new"),
                Shape::Box,
                Change::New,
            ),
            "src/auth/store.rs",
            12,
            14,
        ),
        dg_at(
            dg_node(
                "save",
                "TokenStore::save",
                Some("Risk: not atomic"),
                Shape::Box,
                Change::Risk,
            ),
            "src/auth/store.rs",
            40,
            44,
        ),
    ];
    s.edges = vec![
        dg_edge("http", "refresh", Some("token()"), Change::Unchanged),
        dg_edge("refresh", "oauth", Some("exchange()"), Change::Unchanged),
        dg_edge("refresh", "lock", Some("new"), Change::New),
        dg_edge("oauth", "save", None, Change::Unchanged),
        dg_edge("http", "save", Some("save()"), Change::Unchanged),
    ];
    dg_history(
        s,
        &[
            ("refresh", History::Changed),
            ("lock", History::Added),
            ("refresh>lock", History::Added),
            ("http>save", History::Removed),
        ],
    )
}

fn dg_deps() -> DiagramSpec {
    let mut s = dg_spec(
        "deps",
        DiagramKind::Graph,
        "Module dependencies",
        "Arrows point to the module being used",
    );
    s.nodes = vec![
        dg_node(
            "cli",
            "cli",
            Some("unchanged"),
            Shape::Box,
            Change::Unchanged,
        ),
        dg_node(
            "handlers",
            "clusiad::handlers",
            Some("unchanged"),
            Shape::Box,
            Change::Unchanged,
        ),
        dg_node(
            "auth",
            "auth",
            Some("+53 −13 · 3 files"),
            Shape::Box,
            Change::Changed,
        ),
        dg_node(
            "client",
            "client",
            Some("+28 −9 · retries"),
            Shape::Box,
            Change::Changed,
        ),
        dg_node(
            "config",
            "config",
            Some("+6 · token margin"),
            Shape::Box,
            Change::Changed,
        ),
        dg_node(
            "tracing",
            "tracing",
            Some("external crate"),
            Shape::External,
            Change::Unchanged,
        ),
    ];
    s.edges = vec![
        dg_edge("cli", "auth", None, Change::Unchanged),
        dg_edge("handlers", "auth", None, Change::Unchanged),
        dg_edge("handlers", "client", None, Change::Unchanged),
        dg_edge("auth", "client", Some("new dependency"), Change::New),
        dg_edge(
            "auth",
            "config",
            Some("reads refresh margin"),
            Change::Unchanged,
        ),
        dg_edge(
            "client",
            "tracing",
            Some("logs requests"),
            Change::Unchanged,
        ),
    ];
    s
}

fn dg_sequence() -> DiagramSpec {
    let mut s = dg_spec(
        "sequence",
        DiagramKind::Sequence,
        "Refresh call, step by step",
        "Two requests arrive while the token is about to expire",
    );
    s.nodes = vec![
        dg_node("a", "Request A", None, Shape::Actor, Change::Unchanged),
        dg_node("b", "Request B", None, Shape::Actor, Change::Unchanged),
        dg_at(
            dg_node("store", "TokenStore", None, Shape::Box, Change::Changed),
            "src/auth/refresh.rs",
            38,
            48,
        ),
        dg_at(
            dg_node("lock", "refresh_lock", None, Shape::Box, Change::New),
            "src/auth/store.rs",
            12,
            14,
        ),
        dg_node(
            "oauth",
            "OAuth endpoint",
            None,
            Shape::Box,
            Change::Unchanged,
        ),
    ];
    s.messages = vec![
        dg_message("a", "store", "token()", false, Change::Unchanged),
        dg_message("store", "lock", "lock()", false, Change::New),
        dg_message("b", "store", "token()", false, Change::Unchanged),
        dg_message("store", "lock", "lock() · waits for A", false, Change::Risk),
        dg_message(
            "store",
            "oauth",
            "exchange(refresh)",
            false,
            Change::Unchanged,
        ),
        dg_message("oauth", "store", "new token", true, Change::Unchanged),
        dg_message("store", "a", "Ok(token)", true, Change::Unchanged),
        dg_message(
            "store",
            "b",
            "Ok(same token) · no second exchange",
            true,
            Change::New,
        ),
    ];
    dg_history(
        s,
        &[
            ("store", History::Changed),
            ("lock", History::Added),
            ("#2", History::Added),
            ("#4", History::Added),
            ("#8", History::Changed),
        ],
    )
}

fn dg_er() -> DiagramSpec {
    let pk = Some(RowKey::Pk);
    let fk = Some(RowKey::Fk);
    let mut s = dg_spec(
        "er",
        DiagramKind::EntityRelationship,
        "Token data model",
        "What is stored and how it relates",
    );
    s.nodes = vec![
        dg_rows(
            dg_node("account", "Account", None, Shape::Table, Change::Unchanged),
            &[
                ("id", pk, None),
                ("login", None, None),
                ("host", None, None),
            ],
        ),
        dg_rows(
            dg_node(
                "token",
                "Token",
                Some("changed"),
                Shape::Table,
                Change::Changed,
            ),
            &[
                ("id", pk, None),
                ("access_token", None, None),
                ("refresh_token", None, None),
                ("expires_at", None, None),
                ("account_id", fk, None),
                ("refreshed_at · new", None, Some(Change::New)),
            ],
        ),
        dg_rows(
            dg_node(
                "attempt",
                "RefreshAttempt",
                Some("new table"),
                Shape::Table,
                Change::New,
            ),
            &[
                ("id", pk, None),
                ("token_id", fk, None),
                ("started_at", None, None),
                ("outcome", None, None),
            ],
        ),
        dg_rows(
            dg_node(
                "file",
                "TokenFile",
                Some("risk: permissions"),
                Shape::Table,
                Change::Risk,
            ),
            &[
                ("path", None, None),
                ("mode  0644 → 0600", None, Some(Change::Risk)),
                ("written_at", None, None),
            ],
        ),
    ];
    s.edges = vec![
        dg_ends(
            dg_edge("account", "token", Some("has"), Change::Unchanged),
            "1",
            "0..N",
        ),
        dg_ends(
            dg_edge("token", "attempt", Some("records"), Change::New),
            "1",
            "0..N",
        ),
        dg_ends(
            dg_edge("token", "file", Some("saved as"), Change::Unchanged),
            "1",
            "1",
        ),
    ];
    s
}

fn dg_usecase() -> DiagramSpec {
    let pill = |id: &str, label: &str, sub: Option<&str>, change| {
        dg_node(id, label, sub, Shape::Pill, change)
    };
    let mut s = dg_spec(
        "usecase",
        DiagramKind::UseCases,
        "What people can do",
        "Actors on the sides, Clúsia in the middle",
    );
    s.nodes = vec![
        dg_node(
            "reviewer",
            "«actor» Reviewer",
            None,
            Shape::Actor,
            Change::Unchanged,
        ),
        dg_node(
            "agent",
            "«actor» Agent",
            Some("Claude Code"),
            Shape::Actor,
            Change::Unchanged,
        ),
        dg_node(
            "github",
            "«system» GitHub",
            None,
            Shape::External,
            Change::Unchanged,
        ),
        pill("open", "Open a review", None, Change::Unchanged),
        pill("news", "See what's new", None, Change::Unchanged),
        pill("comment", "Comment on code", None, Change::Unchanged),
        pill("ask", "Ask the agent", None, Change::Unchanged),
        pill("publish", "Publish the review", None, Change::Unchanged),
        pill(
            "token",
            "Keep the GitHub token fresh",
            Some("this PR"),
            Change::Changed,
        ),
        pill(
            "recheck",
            "Re-check after new commits",
            None,
            Change::Unchanged,
        ),
    ];
    s.groups = vec![Group {
        id: "clusia".into(),
        label: "Clúsia".into(),
        members: [
            "open", "news", "comment", "ask", "publish", "token", "recheck",
        ]
        .map(String::from)
        .to_vec(),
        kind: GroupKind::Boundary,
    }];
    // A link is a plain line; its direction only picks the side its actor stands on.
    s.edges = vec![
        dg_edge("reviewer", "open", None, Change::Unchanged),
        dg_edge("reviewer", "comment", None, Change::Unchanged),
        dg_edge("reviewer", "publish", None, Change::Unchanged),
        dg_edge("ask", "agent", None, Change::Unchanged),
        dg_edge("token", "github", None, Change::Unchanged),
        dg_edge("recheck", "github", None, Change::Unchanged),
    ];
    s
}

fn dg_dataflow() -> DiagramSpec {
    let mut s = dg_spec(
        "dataflow",
        DiagramKind::DataFlow,
        "Where the token goes",
        "Circles transform data, open boxes store it",
    );
    s.nodes = vec![
        dg_node(
            "client",
            "API client",
            Some("external"),
            Shape::External,
            Change::Unchanged,
        ),
        dg_node(
            "refresh",
            "1 Refresh",
            Some("margin 60 s"),
            Shape::Circle,
            Change::Changed,
        ),
        dg_node(
            "exchange",
            "2 Exchange",
            Some("retries"),
            Shape::Circle,
            Change::Changed,
        ),
        dg_node(
            "oauth",
            "GitHub OAuth",
            Some("external"),
            Shape::External,
            Change::Unchanged,
        ),
        dg_node(
            "file",
            "D1 | Token file",
            Some("written atomically"),
            Shape::Store,
            Change::Unchanged,
        ),
    ];
    s.edges = vec![
        dg_edge(
            "client",
            "refresh",
            Some("token request"),
            Change::Unchanged,
        ),
        dg_edge(
            "refresh",
            "exchange",
            Some("refresh token"),
            Change::Unchanged,
        ),
        dg_edge(
            "exchange",
            "oauth",
            Some("grant request"),
            Change::Unchanged,
        ),
        dg_edge(
            "oauth",
            "exchange",
            Some("access + refresh token"),
            Change::Unchanged,
        ),
        dg_edge(
            "exchange",
            "file",
            Some("write (temp file + rename)"),
            Change::New,
        ),
        dg_edge("file", "refresh", Some("read"), Change::Unchanged),
    ];
    s
}

fn dg_states() -> DiagramSpec {
    let mut s = dg_spec(
        "states",
        DiagramKind::States,
        "Token life cycle",
        "Each arrow is the event that moves the token on",
    );
    s.nodes = vec![
        dg_node("start", "Start", None, Shape::Start, Change::Unchanged),
        dg_node("fresh", "Fresh", None, Shape::Pill, Change::Unchanged),
        dg_node(
            "expiring",
            "Expiring",
            Some("within 60 s · new"),
            Shape::Pill,
            Change::New,
        ),
        dg_node(
            "refreshing",
            "Refreshing",
            Some("one caller, others wait"),
            Shape::Pill,
            Change::Changed,
        ),
        dg_node(
            "failed",
            "Failed",
            Some("retries: max 3"),
            Shape::Pill,
            Change::Risk,
        ),
    ];
    s.edges = vec![
        dg_edge("start", "fresh", None, Change::Unchanged),
        dg_edge("fresh", "expiring", Some("time passes"), Change::Unchanged),
        dg_edge(
            "expiring",
            "refreshing",
            Some("first caller locks"),
            Change::Unchanged,
        ),
        dg_edge(
            "refreshing",
            "fresh",
            Some("new token saved"),
            Change::Unchanged,
        ),
        dg_edge(
            "refreshing",
            "failed",
            Some("exchange failed"),
            Change::Risk,
        ),
        dg_edge("failed", "expiring", Some("retry"), Change::Risk),
    ];
    s
}

fn dg_classes() -> DiagramSpec {
    let new = Some(Change::New);
    let changed = Some(Change::Changed);
    let mut s = dg_spec(
        "classes",
        DiagramKind::Classes,
        "Types involved",
        "Fields on top, methods below",
    );
    let mut token = dg_rows(
        dg_node("token", "Token", None, Shape::Class, Change::Unchanged),
        &[
            ("access: String", None, None),
            ("refresh: String", None, None),
            ("expires_at: Instant", None, None),
            ("is_fresh(margin) · new", None, new),
        ],
    );
    token.divider_after = Some(3);
    let mut store = dg_rows(
        dg_node("store", "TokenStore", None, Shape::Class, Change::Changed),
        &[
            ("path: PathBuf", None, None),
            ("client: HttpClient · new", None, new),
            ("refresh_lock: Mutex<()> · new", None, new),
            ("token() -> Token", None, None),
            ("refresh() · changed", None, changed),
            ("save(&Token) · changed", None, changed),
            ("load() -> Token", None, None),
        ],
    );
    store.divider_after = Some(3);
    let mut client = dg_rows(
        dg_node("client", "HttpClient", None, Shape::Class, Change::Changed),
        &[
            ("base: Url", None, None),
            ("retries: u8 · new", None, new),
            ("exchange(&str) · changed", None, changed),
            ("send(&Request)", None, None),
        ],
    );
    client.divider_after = Some(2);
    s.nodes = vec![
        dg_at(token, "src/auth/mod.rs", 8, 24),
        dg_at(store, "src/auth/store.rs", 10, 60),
        dg_at(client, "src/client/http.rs", 8, 40),
    ];
    s.edges = vec![
        dg_edge("store", "token", Some("returns"), Change::Unchanged),
        dg_edge("store", "client", Some("owns 1"), Change::Unchanged),
    ];
    dg_history(
        s,
        &[
            ("store", History::Changed),
            ("client", History::Changed),
            ("store>client", History::Added),
        ],
    )
}

/// What the first drawing (version 1, at an older commit) showed of `spec`: nothing that the
/// second drawing marks as added, and no marks.
fn dg_before(spec: &DiagramSpec) -> DiagramSpec {
    let gone = |h: Option<History>| h == Some(History::Added);
    let mut before = spec.clone();
    before.nodes.retain(|n| !gone(n.history));
    before.edges.retain(|e| !gone(e.history));
    before.messages.retain(|m| !gone(m.history));
    for node in &mut before.nodes {
        node.history = None;
    }
    for edge in &mut before.edges {
        edge.history = None;
    }
    for message in &mut before.messages {
        message.history = None;
    }
    before
}

fn dg_entry(spec: DiagramSpec) -> DiagramEntry {
    DiagramEntry {
        plan: PlanEntry {
            key: spec.key.clone(),
            kind: spec.kind,
            title: spec.title.clone(),
            purpose: spec.caption.clone(),
        },
        state: EntryState::Ready {
            spec,
            notes: Vec::new(),
        },
    }
}

/// The review's drawings, oldest first: version 1 at an older commit with the flow, the
/// sequence and the classes, and version 2 at the demo head with the eight diagrams of
/// the demo review and the 3D keyword entry (the three of version 1 carry their history).
/// They do not depend on the review; `_pr` names the demo review they belong to.
pub fn demo_diagrams(now: i64, _pr: &PrRef) -> Vec<DiagramVersion> {
    let specs = vec![
        dg_flow(),
        dg_deps(),
        dg_sequence(),
        dg_er(),
        dg_usecase(),
        dg_dataflow(),
        dg_states(),
        dg_classes(),
    ];
    let first = specs
        .iter()
        .filter(|s| ["flow", "sequence", "classes"].contains(&s.key.as_str()))
        .map(|s| dg_entry(dg_before(s)))
        .collect();
    with_keywords(vec![
        DiagramVersion {
            number: 1,
            commit: DIAGRAMS_V1_COMMIT.into(),
            harness: "Claude Code".into(),
            drawn_at: now - 86_400,
            phase: VersionPhase::Done,
            entries: first,
        },
        DiagramVersion {
            number: 2,
            commit: HEAD_SHA.into(),
            harness: "Claude Code".into(),
            drawn_at: now - 3_600,
            phase: VersionPhase::Done,
            entries: specs.into_iter().map(dg_entry).collect(),
        },
    ])
}

/// `demo_diagrams` as the tell a scene sends through the outbox: both versions listed, the
/// second one whole, nothing running, and no new commit.
pub fn demo_diagrams_tell(pr: &PrRef, now: i64) -> Tell {
    diagrams_tell_of(pr, demo_diagrams(now, pr))
}

/// The mockups' two results (`Security.png`, `Audits.png`): three security findings, and an
/// audit with one finding in Correctness, Concurrency and Tests, the other areas ok. Every
/// finding sits on a new-side line of the demo diff.
pub fn demo_checks(now: i64) -> (Vec<CheckResult>, Vec<CheckStatus>) {
    fn finding(
        kind: CheckKind,
        area: &str,
        severity: Option<Severity>,
        (file, line): (&str, u32),
        (title, body, comment): (&str, &str, &str),
        code: Option<&str>,
    ) -> Finding {
        Finding {
            id: finding_id(area, file, Some(line), title),
            kind,
            area: area.into(),
            severity,
            title: title.into(),
            file: file.into(),
            line: Some(line),
            start_line: None,
            end_line: None,
            body: body.into(),
            comment: comment.into(),
            code: code.map(Into::into),
            anchored: true,
        }
    }
    fn pass(area: &str, text: &str, place: &str) -> Pass {
        Pass {
            area: area.into(),
            text: text.into(),
            place: Some(place.into()),
        }
    }
    let security = |severity, place, text, code| {
        finding(
            CheckKind::Security,
            "security",
            Some(severity),
            place,
            text,
            code,
        )
    };
    let audit = |area, place, text| finding(CheckKind::Audit, area, None, place, text, None);
    let security_result = CheckResult {
        kind: CheckKind::Security,
        head: HEAD_SHA.into(),
        files: 7,
        findings: vec![
            security(
                Severity::High,
                ("src/client/http.rs", 17),
                (
                    "Refresh token written to the debug log",
                    "With RUST_LOG=debug, the client logs this request in full, and its body includes the refresh token. Anyone who can read the logs can sign in as the user.",
                    "This logs the whole request body, refresh token included. Could we log the request without its body?",
                ),
                Some(
                    "-            .execute(request.clone())\n+            .execute(request.redacted_for_logs())",
                ),
            ),
            security(
                Severity::Medium,
                ("src/client/http.rs", 24),
                (
                    "No limit on refresh retries",
                    "A token endpoint that keeps failing makes the client retry forever, which can lock the account by rate limit.",
                    "Could we stop after a few refresh attempts and report the error?",
                ),
                None,
            ),
            security(
                Severity::Low,
                ("src/auth/store.rs", 88),
                (
                    "Token file created with default permissions",
                    "The token file is created with the default umask (usually 0644), so other local users can read it. Create it with 0600.",
                    "Could we create the token file with mode 0600 so other users cannot read it?",
                ),
                None,
            ),
        ],
        passes: Vec::new(),
        unreadable: 0,
        areas: Vec::new(),
        at: now - 120,
    };
    let audit_result = CheckResult {
        kind: CheckKind::Audit,
        head: HEAD_SHA.into(),
        files: 7,
        findings: vec![
            audit(
                "correctness",
                ("src/auth/refresh.rs", 41),
                (
                    "The expiry is checked before the lock is taken",
                    "The token is judged fresh before the refresh lock is held, so two tasks can both decide it is expired and both exchange it.",
                    "Could we check the expiry again after taking the lock, so only one task exchanges the token?",
                ),
            ),
            audit(
                "concurrency",
                ("src/auth/refresh.rs", 44),
                (
                    "The refresh lock is held across a network call",
                    "Every request that needs a token waits on `refresh_lock` while one task talks to GitHub. With a slow endpoint, the whole client stalls for the length of the exchange.",
                    "Could we re-check the expiry after taking the lock, and release it before calling `exchange`? Other tasks would then reuse the fresh token instead of queueing.",
                ),
            ),
            audit(
                "tests",
                ("tests/refresh.rs", 28),
                (
                    "The retry after a revoked token has no test",
                    "The new tests cover the early refresh and two refreshes at once, but not the second attempt after a 401.",
                    "Could we add a test where the first request answers 401 and the retry succeeds?",
                ),
            ),
        ],
        passes: vec![
            pass(
                "concurrency",
                "No shared state written outside the lock",
                "checked 4 call sites",
            ),
            pass(
                "concurrency",
                "The new test covers two tasks refreshing at once",
                "tests/refresh.rs:12",
            ),
            pass(
                "error-handling",
                "Every exchange error reaches the caller",
                "checked 3 call sites",
            ),
            pass(
                "performance",
                "The cached token avoids a disk read per request",
                "src/auth/store.rs:76",
            ),
            pass(
                "docs",
                "The changelog names the early refresh",
                "CHANGELOG.md",
            ),
        ],
        unreadable: 0,
        areas: [
            "correctness",
            "concurrency",
            "error-handling",
            "performance",
            "tests",
            "docs",
        ]
        .map(String::from)
        .to_vec(),
        at: now - 120,
    };
    (
        vec![security_result, audit_result],
        vec![
            CheckStatus {
                kind: CheckKind::Security,
                state: CheckState::Done,
            },
            CheckStatus {
                kind: CheckKind::Audit,
                state: CheckState::Done,
            },
        ],
    )
}

/// The rows of `WhatsNew.png` ("Since you last looked, yesterday …").
/// The draft of the revalidation scenes and the finished round over it: the demo draft grown to
/// five items, and one proposal for each kind of row (kept, moved, obsolete, new wording and
/// not checked). The round only proposes; the draft is exactly what the demo draft says.
pub fn demo_revalidation(now: i64) -> (Draft, Revalidation) {
    let anchor = |path: &str, line: u32| Anchor {
        path: path.into(),
        line,
        start_line: None,
        side: Side::Right,
        commit: HEAD_SHA.into(),
    };
    let mut draft = demo_draft(now);
    for (id, path, line, body) in [
        (
            "i4",
            "tests/refresh.rs",
            18,
            "Missing a test for concurrent refreshes.",
        ),
        (
            "i5",
            "src/auth/store.rs",
            96,
            "Name the temp file after the process id so two reviews never share one.",
        ),
    ] {
        draft.items.push(DraftItem {
            id: id.into(),
            kind: DraftKind::LineComment,
            origin: Origin::Human,
            anchor: Some(anchor(path, line)),
            body: body.into(),
            status: ItemStatus::Ok,
            accepted: true,
            created_at: now - 3000,
            thread: None,
        });
    }
    draft.next_id = 5;
    let mut before: BTreeMap<String, Option<Anchor>> = draft
        .items
        .iter()
        .map(|item| (item.id.clone(), item.anchor.clone()))
        .collect();
    // The deterministic relocation already moved i2 from line 81 before the agent looked.
    before.insert("i2".into(), Some(anchor("src/auth/store.rs", 81)));
    let proposal = |id: &str, verdict: Verdict| {
        let item = draft
            .items
            .iter()
            .find(|item| item.id == id)
            .expect("the demo draft has this item");
        Proposal {
            item: id.into(),
            before: before[id].clone(),
            verdict,
            decision: Decision::Pending,
            fingerprint: fingerprint(item),
        }
    };
    let proposals = vec![
        proposal("i1", Verdict::Kept),
        proposal(
            "i2",
            Verdict::Moved {
                anchor: anchor("src/auth/store.rs", 88),
                reason: "save() moved down 7 lines when the temp-file helper was added; the comment follows the same code.".into(),
            },
        ),
        proposal(
            "i3",
            Verdict::Obsolete {
                reason: "The retry loop was removed in \"refactor: one retry path\".".into(),
            },
        ),
        proposal(
            "i4",
            Verdict::Reword {
                text: "The new test covers two refreshes at once; a refresh racing invalidate() is still missing.".into(),
                reason: None,
            },
        ),
        proposal("i5", Verdict::NotChecked),
    ];
    let round = Revalidation {
        from_head: "7d3c5a1e9b2f4a6c8e0d1f3b5a7c9e2d4f6a8b0c".into(),
        to_head: HEAD_SHA.into(),
        commits: vec![
            CommitLine {
                sha: "c41d2e7".into(),
                title: "refactor: one retry path".into(),
            },
            CommitLine {
                sha: "a98f03b".into(),
                title: "fix: write the token through a temp file".into(),
            },
        ],
        before,
        sp1_moved: 1,
        sp1_obsolete: 1,
        state: RoundState::Done,
        proposals,
        unreadable: 0,
        asked: 5,
        finished_at: Some(now - 120),
        notified: false,
        diagrams_stale: None,
    };
    (draft, round)
}

fn demo_news(now: i64) -> Vec<NewsItem> {
    let item = |kind, source: &str, who: Option<&str>, age: i64, summary: &str| NewsItem {
        kind,
        source: source.into(),
        who: who.map(String::from),
        at: now - age,
        summary: summary.into(),
        url: None,
    };
    vec![
        item(
            NewsKind::Commits,
            "GitHub",
            Some("octo"),
            8 * 3600,
            "2 new commits: fix: re-check the expiry under the lock · test: refresh races",
        ),
        item(
            NewsKind::Comment,
            "GitHub",
            Some("mona, hubot"),
            6 * 3600,
            "3 new comments: Why one minute? The CLI uses 30 seconds.",
        ),
        item(
            NewsKind::Checks,
            "GitHub Actions",
            None,
            5 * 3600,
            "Checks passed: build · clippy · test (macOS)",
        ),
        item(
            NewsKind::Moved,
            "Clúsia",
            None,
            4 * 3600,
            "Your draft followed the code: 1 moved, 1 obsolete — store.rs:81 → 88 · http.rs:20 \
             no longer in the diff",
        ),
        item(
            NewsKind::Local,
            "You via CLI",
            None,
            3600,
            "Note added: Ask about the token cache size",
        ),
    ]
}

/// One file of the demo diff; the counts come from the patch.
fn file(path: &str, status: &str, lines: &[&str]) -> FileDiff {
    let patch = format!("{}\n", lines.join("\n"));
    let count = |marker: char| {
        lines
            .iter()
            .filter(|l| l.starts_with(marker) && !l.starts_with("@@"))
            .count() as u64
    };
    FileDiff {
        path: path.into(),
        previous_path: None,
        status: status.into(),
        additions: count('+'),
        deletions: count('-'),
        patch: Some(patch),
    }
}

/// *Look here first* for the demo review, ranked from its diff, its conversation, the demo
/// checks' findings and the callers the demo call graph would count.
pub fn demo_look(view: &ReviewView, now: i64) -> clusia_core::look::LookFirst {
    use clusia_core::look::{CallersState, ChangedSpan, LookInput, look_first};
    let span = |path: &str, start_line, end_line, callers, signature_changed| ChangedSpan {
        path: path.into(),
        start_line,
        end_line,
        callers,
        signature_changed,
    };
    let functions = [
        span("src/auth/refresh.rs", 39, 51, 7, false),
        span("src/auth/store.rs", 73, 120, 4, true),
        span("src/client/http.rs", 13, 40, 12, false),
    ];
    let (results, _) = demo_checks(now);
    let findings: Vec<Finding> = results.into_iter().flat_map(|r| r.findings).collect();
    let threads = view
        .conversation
        .as_ref()
        .map(|c| c.review_threads.as_slice())
        .unwrap_or_default();
    look_first(&LookInput {
        files: &view.diff,
        threads,
        findings: &findings,
        functions: &functions,
        callers: CallersState::Counted,
    })
}

fn demo_diff() -> Vec<FileDiff> {
    vec![
        file(
            "src/auth/refresh.rs",
            "modified",
            &[
                "@@ -38,9 +38,11 @@ impl TokenStore {",
                "     pub async fn refresh(&self) -> Result<Token, AuthError> {",
                "-        let token = self.load()?;",
                "-        if token.expires_at > now() {",
                "+        let token = self.load().await?;",
                "+        // Refresh one minute early so a request never races the expiry: the exchange can take seconds on a slow network, and a token that lapses mid-flight would fail the whole call.",
                "+        if token.expires_at > now() + Duration::from_secs(60) {",
                "             return Ok(token);",
                "         }",
                "+        let _guard = self.refresh_lock.lock().await;",
                "         let fresh = self.client.exchange(&token.refresh).await?;",
                "         self.save(&fresh)?;",
                "         Ok(fresh)",
                "     }",
                "@@ -60,4 +62,9 @@ impl TokenStore {",
                "     fn expired(&self, token: &Token) -> bool {",
                "         token.expires_at <= now()",
                "     }",
                "+",
                "+    /// Drops the cached token so the next call refreshes it.",
                "+    pub fn invalidate(&self) {",
                "+        self.cache.lock().take();",
                "+    }",
                " }",
            ],
        ),
        file(
            "src/auth/store.rs",
            "modified",
            &[
                "@@ -70,22 +70,51 @@ impl TokenStore {",
                "     pub fn new(path: PathBuf) -> Self {",
                "         Self { path, cache: Mutex::new(None) }",
                "     }",
                " ",
                "-    pub fn load(&self) -> Result<Token, AuthError> {",
                "-        let data = fs::read(&self.path).map_err(AuthError::Read)?;",
                "-        serde_json::from_slice(&data).map_err(AuthError::Decode)",
                "-    }",
                "-",
                "-    pub fn save(&self, token: &Token) -> Result<(), AuthError> {",
                "-        let data = serde_json::to_vec(token).map_err(AuthError::Encode)?;",
                "-        let mut file = File::create(&self.path).map_err(AuthError::Write)?;",
                "-        file.write_all(&data).map_err(AuthError::Write)?;",
                "-        Ok(())",
                "-    }",
                "-",
                "+    /// Reads the token, from memory when it is still cached.",
                "+    pub fn load(&self) -> Result<Token, AuthError> {",
                "+        if let Some(token) = self.cache.lock().clone() {",
                "+            return Ok(token);",
                "+        }",
                "+        let data = fs::read(&self.path).map_err(AuthError::Read)?;",
                "+        let token: Token = serde_json::from_slice(&data).map_err(AuthError::Decode)?;",
                "+        *self.cache.lock() = Some(token.clone());",
                "+        Ok(token)",
                "+    }",
                "+",
                "+    /// Writes the token and updates the cache.",
                "+    pub fn save(&self, token: &Token) -> Result<(), AuthError> {",
                "+        let data = serde_json::to_vec_pretty(token).map_err(AuthError::Encode)?;",
                "+        fs::write(&self.path, data).map_err(AuthError::Write)?;",
                "+        *self.cache.lock() = Some(token.clone());",
                "+        Ok(())",
                "+    }",
                "+",
                "+    /// Removes the stored token and forgets the cached one.",
                "+    pub fn clear(&self) -> Result<(), AuthError> {",
                "+        match fs::remove_file(&self.path) {",
                "+            Ok(()) => {}",
                "+            Err(e) if e.kind() == io::ErrorKind::NotFound => {}",
                "+            Err(e) => return Err(AuthError::Write(e)),",
                "+        }",
                "+        self.cache.lock().take();",
                "+        Ok(())",
                "+    }",
                "+",
                "+    /// Whether a token file exists, without reading it.",
                "+    pub fn exists(&self) -> bool {",
                "+        self.path.is_file()",
                "+    }",
                "+",
                "+    /// The token's expiry, if one is stored.",
                "+    pub fn expires_at(&self) -> Option<Instant> {",
                "+        self.load().ok().map(|t| t.expires_at)",
                "+    }",
                "+",
                "+    // Callers hold the refresh lock while they save.",
                "     pub fn path(&self) -> &Path {",
                "         &self.path",
                "     }",
                " }",
                " ",
                " #[cfg(test)]",
            ],
        ),
        file(
            "src/auth/mod.rs",
            "modified",
            &[
                "@@ -1,6 +1,8 @@",
                " //! Authentication: tokens, their storage and refresh.",
                " ",
                "-pub mod store;",
                "+pub(crate) mod store;",
                "+mod lock;",
                " pub mod refresh;",
                "+",
                " pub use refresh::Refresher;",
                " pub use store::TokenStore;",
            ],
        ),
        file(
            "src/client/http.rs",
            "modified",
            &[
                "@@ -12,15 +12,34 @@ impl HttpClient {",
                "     pub async fn send(&self, request: Request) -> Result<Response, HttpError> {",
                "         let token = self.auth.refresh().await?;",
                "         let request = request.bearer(&token.access);",
                "-        let mut attempt = 0;",
                "-        loop {",
                "-            match self.inner.execute(request.clone()).await {",
                "-                Ok(response) => return Ok(response),",
                "-                Err(e) if attempt < 3 => attempt += 1,",
                "-                Err(e) => return Err(HttpError::Send(e)),",
                "-            }",
                "-            sleep(Duration::from_millis(200 * attempt)).await;",
                "-        }",
                "+        let response = self",
                "+            .inner",
                "+            .execute(request.clone())",
                "+            .await",
                "+            .map_err(HttpError::Send)?;",
                "+        if response.status() != StatusCode::UNAUTHORIZED {",
                "+            return Ok(response);",
                "+        }",
                "+        // The token was revoked early: refresh once and retry.",
                "+        self.auth.invalidate();",
                "+        let token = self.auth.refresh().await?;",
                "+        let retry = request.bearer(&token.access);",
                "+        let response = self",
                "+            .inner",
                "+            .execute(retry)",
                "+            .await",
                "+            .map_err(HttpError::Send)?;",
                "+        if response.status() == StatusCode::UNAUTHORIZED {",
                "+            return Err(HttpError::Unauthorized);",
                "+        }",
                "+        Ok(response)",
                "     }",
                " ",
                "+    /// The base URL every request is relative to.",
                "+    #[must_use]",
                "+    pub fn base(&self) -> &Url {",
                "+        &self.base",
                "+    }",
                "+",
                "+    /// Headers sent with every request.",
                "     fn headers(&self) -> HeaderMap {",
            ],
        ),
        file(
            "src/config.rs",
            "modified",
            &[
                "@@ -20,4 +20,10 @@ impl Default for Config {",
                " pub struct Config {",
                "     pub api: Url,",
                "     pub timeout: Duration,",
                "+    /// Refresh this long before the token expires.",
                "+    #[serde(default = \"default_refresh_margin\")]",
                "+    pub refresh_margin: Duration,",
                "+    /// Where the token is stored.",
                "+    pub token_path: PathBuf,",
                "+    pub user_agent: String,",
                " }",
            ],
        ),
        file(
            "tests/refresh.rs",
            "added",
            &[
                "@@ -0,0 +1,30 @@",
                "+use std::time::Duration;",
                "+",
                "+use auth::{Token, TokenStore};",
                "+",
                "+mod common;",
                "+",
                "+#[tokio::test]",
                "+async fn refreshes_one_minute_early() {",
                "+    let server = common::token_server().await;",
                "+    let store = TokenStore::new(server.dir().join(\"token.json\"));",
                "+    store.save(&Token::expiring_in(Duration::from_secs(30))).unwrap();",
                "+    let token = server.client(&store).refresh().await.unwrap();",
                "+    assert_eq!(server.exchanges(), 1);",
                "+    assert!(token.expires_at > Token::now() + Duration::from_secs(60));",
                "+}",
                "+",
                "+#[tokio::test]",
                "+async fn concurrent_refreshes_exchange_once() {",
                "+    let server = common::token_server().await;",
                "+    let store = TokenStore::new(server.dir().join(\"token.json\"));",
                "+    store.save(&Token::expired()).unwrap();",
                "+    let client = server.client(&store);",
                "+    let (a, b) = tokio::join!(client.refresh(), client.refresh());",
                "+    assert_eq!(a.unwrap(), b.unwrap());",
                "+    assert_eq!(server.exchanges(), 1);",
                "+}",
                "+",
                "+// A revoked token is refreshed once by the HTTP client, then the request",
                "+// is sent again; see `client::http` for the retry.",
                "+// Clock skew on CI runners is why the margin is one minute.",
            ],
        ),
        file(
            "CHANGELOG.md",
            "modified",
            &[
                "@@ -1,14 +1,7 @@",
                " # Changelog",
                " ",
                " ## Unreleased",
                "-",
                "-## 0.4.0",
                "-",
                "-- Token store keeps the token in memory.",
                "-- `clusia auth status` shows the token source.",
                "-",
                "-## 0.3.0",
                "-",
                "-- First release with GitHub sign-in.",
                "-- Pull request lists in the tray.",
                "+",
                "+- Tokens refresh one minute before they expire, under a lock.",
                "+- Older entries moved to `docs/HISTORY.md`.",
                " ",
            ],
        ),
    ]
}

fn rfc3339(unix: i64) -> String {
    let (y, m, d) = civil_from_days(unix.div_euclid(86_400));
    let s = unix.rem_euclid(86_400);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        s / 3600,
        s / 60 % 60,
        s % 60
    )
}

/// 182 days ending today: busy weekdays, quiet weekends. Clúsia arrives over time: in the first
/// months most days' reviews were done elsewhere, lately most were published with it.
fn heat(now: i64) -> Vec<DayCount> {
    let today = now.div_euclid(86_400);
    (0..182)
        .map(|i| {
            let day = today - 181 + i;
            let (y, m, d) = civil_from_days(day);
            let weekday = (day + 4).rem_euclid(7); // 1970-01-01 was a Thursday; 0 = Sunday
            let count = if weekday == 0 || weekday == 6 {
                0
            } else {
                (day * 7919).rem_euclid(5) as u32
            };
            let elsewhere_only = if i < 80 {
                (day * 31).rem_euclid(4) != 0
            } else {
                (day * 31).rem_euclid(3) == 0
            };
            let via_clusia = if elsewhere_only || count == 0 {
                0
            } else {
                count.saturating_sub((day * 13).rem_euclid(2) as u32).max(1)
            };
            DayCount {
                date: format!("{y:04}-{m:02}-{d:02}"),
                count,
                via_clusia,
            }
        })
        .collect()
}

/// The totals GitHub's history gives for `days`, as the daemon sums them.
fn history_of(days: &[DayCount], now: i64) -> HistoryStats {
    let sum = |days: &[DayCount]| {
        days.iter()
            .fold((0, 0), |(n, c), d| (n + d.count, c + d.via_clusia))
    };
    let (this_week, this_week_via_clusia) = sum(&days[days.len().saturating_sub(7)..]);
    let (total, total_via_clusia) = sum(days);
    HistoryStats {
        this_week,
        this_week_via_clusia,
        total,
        total_via_clusia,
        fetched_unix: now - 60,
    }
}

// ---- the 3D keyword view

/// One run of the demo's search results: `count` lines of `path`, each holding `text`, the first
/// `changed` of them lines the pull request adds.
struct KeywordHits {
    path: &'static str,
    text: &'static str,
    count: u32,
    changed: u32,
}

const KW_STORE: &str = "src/token/store.rs";
const KW_HTTP: &str = "src/client/http.rs";
const KW_SESSION: &str = "src/session.rs";
const KW_LOGIN: &str = "src/auth/login.rs";
const KW_REFRESH_DECL: &str = "    pub fn refresh(&self) -> Token {";
const KW_LOCK_DECL: &str = "    refresh_lock: Mutex<()>,";
const KW_TOKEN_USE: &str = "        let t = self.access_token();";
const KW_EXPIRES_DECL: &str = "    pub fn expires_at(&self) -> i64 {";

#[rustfmt::skip]
const KW_HITS: &[KeywordHits] = &[
    KeywordHits { path: KW_STORE, text: "pub struct TokenStore {", count: 1, changed: 0 },
    KeywordHits { path: KW_STORE, text: KW_LOCK_DECL, count: 1, changed: 1 },
    KeywordHits { path: KW_STORE, text: "pub struct RefreshError;", count: 1, changed: 1 },
    KeywordHits { path: KW_STORE, text: KW_REFRESH_DECL, count: 1, changed: 1 },
    KeywordHits { path: KW_STORE, text: "    pub fn refresh_token(&self) -> String {", count: 1, changed: 1 },
    KeywordHits { path: KW_STORE, text: "        self.refresh();", count: 4, changed: 1 },
    KeywordHits { path: KW_STORE, text: "        let _g = self.lock();", count: 4, changed: 3 },
    KeywordHits { path: KW_STORE, text: KW_TOKEN_USE, count: 3, changed: 1 },
    KeywordHits { path: KW_STORE, text: "        if self.expires_at() < now {", count: 3, changed: 2 },
    KeywordHits { path: KW_HTTP, text: "    pub fn token(&self) -> Token {", count: 1, changed: 0 },
    KeywordHits { path: KW_HTTP, text: "        self.refresh();", count: 3, changed: 1 },
    KeywordHits { path: KW_HTTP, text: "        let _g = self.lock();", count: 1, changed: 0 },
    KeywordHits { path: KW_HTTP, text: "        let t = self.token();", count: 38, changed: 1 },
    KeywordHits { path: KW_LOGIN, text: KW_TOKEN_USE, count: 18, changed: 0 },
    KeywordHits { path: KW_LOGIN, text: "        if self.expires_at() < now {", count: 3, changed: 0 },
    KeywordHits { path: KW_SESSION, text: KW_EXPIRES_DECL, count: 1, changed: 1 },
    KeywordHits { path: KW_SESSION, text: "    pub fn is_expired(&self) -> bool {", count: 1, changed: 0 },
    KeywordHits { path: KW_SESSION, text: "        if self.is_expired() {", count: 6, changed: 1 },
    KeywordHits { path: KW_SESSION, text: "        self.refresh_token();", count: 3, changed: 0 },
    KeywordHits { path: KW_SESSION, text: "        let t = self.expiry();", count: 14, changed: 0 },
];

/// The hits the rows stand for, one per line (each file's lines count up from 10 in threes), and
/// the lines the pull request adds.
fn keyword_hits(rows: &[KeywordHits]) -> (Vec<Hit>, AddedLines) {
    let mut next: BTreeMap<&str, u32> = BTreeMap::new();
    let mut hits = Vec::new();
    let mut added = AddedLines::new();
    for row in rows {
        for i in 0..row.count {
            let line = next.entry(row.path).or_insert(10);
            hits.push(Hit {
                path: row.path.into(),
                line: *line,
                text: row.text.into(),
                words: None,
            });
            if i < row.changed {
                added.entry(row.path.into()).or_default().insert(*line);
            }
            *line += 3;
        }
    }
    (hits, added)
}

fn keyword_axes() -> [Axis; 3] {
    let axis = |name: &str, low: &str, high: &str| Axis {
        name: name.into(),
        low: low.into(),
        high: high.into(),
    };
    [
        axis("Layer", "client", "storage"),
        axis("Moment", "before send", "after reply"),
        axis("Distance", "near", "far"),
    ]
}

fn keyword_region(path: &str, use_case: &str, at: [f32; 3]) -> Region {
    Region {
        path: path.into(),
        start_line: None,
        end_line: None,
        use_case: use_case.into(),
        at,
    }
}

/// The map of `rzorzal/clusia#123` the mockups show: four families, four use cases, three
/// bundles (×37, ×18, ×14), declarations, changed places, and 212 more places counted but not
/// listed.
pub fn keywords_map() -> KeywordMap {
    let (hits, added) = keyword_hits(KW_HITS);
    let seed = |word: &str, path: &str, text: &str| Seed {
        word: word.into(),
        path: path.into(),
        line: hits
            .iter()
            .find(|h| h.path == path && h.text == text)
            .map(|h| h.line)
            .expect("a row with that text"),
    };
    let family = |id: &str, seed: Seed, words: &[&str]| Family {
        id: id.into(),
        label: id.into(),
        seed,
        words: words.iter().map(|w| w.to_string()).collect(),
        history: None,
    };
    let use_case = |id: &str, name: &str| UseCase {
        id: id.into(),
        name: name.into(),
        note: None,
        history: None,
    };
    let plan = KeywordPlan {
        title: KEYWORDS_TITLE.into(),
        caption: "Where the words of this change appear in the repository.".into(),
        axes: keyword_axes(),
        families: vec![
            family(
                "refresh",
                seed("refresh", KW_STORE, KW_REFRESH_DECL),
                &["refresh", "refresh_token", "RefreshError"],
            ),
            family(
                "lock",
                seed("refresh_lock", KW_STORE, KW_LOCK_DECL),
                &["refresh_lock", "lock"],
            ),
            family(
                "token",
                seed("access_token", KW_STORE, KW_TOKEN_USE),
                &["token", "TokenStore", "access_token"],
            ),
            family(
                "expiry",
                seed("expires_at", KW_SESSION, KW_EXPIRES_DECL),
                &["expires_at", "is_expired", "expiry"],
            ),
        ],
        use_cases: vec![
            use_case("refresh", "Token refresh"),
            use_case("signing", "Request signing"),
            use_case("expiry", "Session expiry"),
            use_case("login", "Login"),
        ],
    };
    let placement = KeywordPlacement {
        regions: vec![
            keyword_region(KW_STORE, "refresh", [0.775, 0.725, 0.45]),
            keyword_region(KW_HTTP, "signing", [0.2, 0.575, 0.675]),
            keyword_region(KW_SESSION, "expiry", [0.625, 0.225, 0.75]),
            keyword_region(KW_LOGIN, "login", [0.25, 0.25, 0.225]),
        ],
    };
    // Eleven words: ten with 19 more places each and one with 22.
    let mut overflow = vec![19; 10];
    overflow.push(22);
    build_map(plan, placement, &hits, overflow, false, &added)
}

/// A map of one family and one use case with `places` changed places in one file: for the
/// extremes (none, exactly the point cap, past it).
pub fn keywords_map_of(places: u32) -> KeywordMap {
    let hits: Vec<Hit> = (1..=places)
        .map(|line| Hit {
            path: "src/lib.rs".into(),
            line,
            text: "token();".into(),
            words: None,
        })
        .collect();
    let mut added = AddedLines::new();
    added.insert("src/lib.rs".into(), (1..=places).collect());
    let plan = KeywordPlan {
        title: KEYWORDS_TITLE.into(),
        caption: String::new(),
        axes: keyword_axes(),
        families: vec![Family {
            id: "token".into(),
            label: "token".into(),
            seed: Seed {
                word: "token".into(),
                path: "src/lib.rs".into(),
                line: 1,
            },
            words: vec!["token".into()],
            history: None,
        }],
        use_cases: vec![UseCase {
            id: "all".into(),
            name: "Everything".into(),
            note: None,
            history: None,
        }],
    };
    let placement = KeywordPlacement {
        regions: vec![keyword_region("src/lib.rs", "all", [0.5, 0.5, 0.5])],
    };
    build_map(plan, placement, &hits, vec![0], false, &added)
}

/// A map with one place: `line` of `path`, a line the pull request adds when `added`.
pub fn keywords_map_at(path: &str, line: u32, added: bool) -> KeywordMap {
    let hits = vec![Hit {
        path: path.into(),
        line,
        text: "        let t = self.token();".into(),
        words: None,
    }];
    let mut lines = AddedLines::new();
    if added {
        lines.entry(path.into()).or_default().insert(line);
    }
    let plan = KeywordPlan {
        title: KEYWORDS_TITLE.into(),
        caption: String::new(),
        axes: keyword_axes(),
        families: vec![Family {
            id: "token".into(),
            label: "token".into(),
            seed: Seed {
                word: "token".into(),
                path: path.into(),
                line,
            },
            words: vec!["token".into()],
            history: None,
        }],
        use_cases: vec![UseCase {
            id: "all".into(),
            name: "Everything".into(),
            note: None,
            history: None,
        }],
    };
    let placement = KeywordPlacement {
        regions: vec![keyword_region(path, "all", [0.5, 0.5, 0.5])],
    };
    build_map(plan, placement, &hits, vec![0], false, &lines)
}

/// What the demo daemon reads for a keyword place in a file the demo review holds no patch of:
/// one line before it and two after (the daemon's window for a place).
pub fn demo_place_code(path: &str, commit: &str, line: u32) -> DiagramCode {
    let texts = [
        "        let _g = self.lock();",
        "        let t = self.token();",
        "        t.refresh(&client)?;",
        "    }",
    ];
    DiagramCode {
        path: path.into(),
        commit: commit.into(),
        start_line: line.saturating_sub(1).max(1),
        lines: texts
            .iter()
            .zip(line.saturating_sub(1).max(1)..)
            .map(|(text, number)| CodeLine {
                number,
                text: (*text).into(),
                changed: false,
            })
            .collect(),
        unavailable: None,
    }
}

/// The Keywords entry of a version: ready, holding `map`.
pub fn keywords_entry_of(map: KeywordMap) -> DiagramEntry {
    DiagramEntry {
        plan: clusia_core::diagram::keywords_entry(),
        state: EntryState::ReadyMap {
            map: Box::new(map),
            notes: Vec::new(),
        },
    }
}

pub fn keywords_entry() -> DiagramEntry {
    keywords_entry_of(keywords_map())
}

/// `versions` with `map` as the last one's Keywords entry (replacing the one it has).
pub fn with_keywords_map(
    mut versions: Vec<DiagramVersion>,
    map: KeywordMap,
) -> Vec<DiagramVersion> {
    if let Some(last) = versions.last_mut() {
        last.entries.retain(|e| e.plan.key != KEYWORDS_KEY);
        last.entries.push(keywords_entry_of(map));
    }
    versions
}

/// `versions` with the demo's Keywords entry at the end of the last one, unless it has one.
pub fn with_keywords(versions: Vec<DiagramVersion>) -> Vec<DiagramVersion> {
    let has = versions
        .last()
        .is_some_and(|v| v.entries.iter().any(|e| e.plan.key == KEYWORDS_KEY));
    if has {
        versions
    } else {
        with_keywords_map(versions, keywords_map())
    }
}

/// `versions` as the tell a scene sends through the outbox: all of them listed, the last one
/// whole, nothing running, and no new commit.
pub fn diagrams_tell_of(pr: &PrRef, versions: Vec<DiagramVersion>) -> Tell {
    Tell::Diagrams(DiagramsTell::Loaded {
        pr: pr.clone(),
        versions: versions.iter().map(DiagramVersion::info).collect(),
        latest: versions.last().cloned().map(Box::new),
        state: DiagramsState::Idle,
        head: HEAD_SHA.into(),
        stale: false,
        stale_reason: None,
    })
}

// ---- the Story and Calls views

pub struct DemoStory {
    pub static_steps: Vec<StaticStep>,
    /// Version 1, written for the head, five steps.
    pub first: StoryVersion,
    /// Version 2, written for the head, six steps: one added, one changed, one removed.
    pub second: StoryVersion,
    /// The step ids read in the latest version.
    pub read: Vec<String>,
    pub head: String,
}

fn hunk(path: &str, start_line: u32, end_line: u32) -> HunkRef {
    HunkRef {
        path: path.into(),
        start_line,
        end_line,
    }
}

fn chips(texts: &[(&str, Tone)]) -> Vec<Chip> {
    texts
        .iter()
        .map(|(text, tone)| Chip {
            text: (*text).into(),
            tone: *tone,
        })
        .collect()
}

/// The Story of `DiffStory.png` and its siblings. Every hunk of `demo_diff` is in at least one
/// step of each version and of the static order.
pub fn demo_story(now: i64) -> DemoStory {
    const REFRESH: &str = "src/auth/refresh.rs";
    const STORE: &str = "src/auth/store.rs";
    const HTTP: &str = "src/client/http.rs";
    const TESTS: &str = "tests/refresh.rs";
    let step = |id: &str,
                title: &str,
                subtitle: &str,
                explanation: &str,
                hunks: Vec<HunkRef>,
                use_cases: &[&str]| Step {
        id: id.into(),
        title: title.into(),
        subtitle: subtitle.into(),
        explanation: explanation.into(),
        hunks,
        use_cases: use_cases.iter().map(|u| (*u).into()).collect(),
        mechanical: false,
        history: None,
        since_previous: None,
    };
    let mechanical = || {
        let mut s = step(
            "mechanical",
            "Small and mechanical",
            "renames, imports, changelog · 4 files",
            "Renames, a visibility change, a new config field and the changelog: nothing to decide.",
            vec![
                hunk(REFRESH, 62, 70),
                hunk(STORE, 70, 73),
                hunk(STORE, 93, 120),
                hunk("src/auth/mod.rs", 1, 2),
                hunk("src/auth/mod.rs", 5, 8),
                hunk(HTTP, 12, 17),
                hunk("src/config.rs", 20, 29),
                hunk("CHANGELOG.md", 1, 7),
            ],
            &[],
        );
        s.mechanical = true;
        s
    };
    let refresh_early = || {
        step(
            "refresh-early",
            "Refresh one minute early",
            "refresh.rs · 3 lines · 1 thread",
            "The token is refreshed a minute before it expires, so a request never races the expiry.",
            vec![hunk(REFRESH, 39, 41)],
            &["expired-token"],
        )
    };
    let safer_saves = || {
        step(
            "safer-saves",
            "Safer saves",
            "store.rs · moved block",
            "save() moved from store.rs:20 to :88 and now writes to a temp file first.",
            vec![hunk(STORE, 85, 91)],
            &["restart"],
        )
    };
    let race_tests = || {
        step(
            "race-tests",
            "Tests for the race",
            "tests/refresh.rs · new",
            "Two requests refresh at once and the token is exchanged a single time.",
            vec![hunk(TESTS, 1, 30)],
            &["refresh-once"],
        )
    };
    let one_at_a_time = || {
        step(
            "one-at-a-time",
            "One refresh at a time",
            "refresh.rs, store.rs · 1 draft comment",
            "A new lock makes concurrent callers queue behind the first one. From the commit \u{201c}serialize refreshes so the token is exchanged once\u{201d}.",
            vec![hunk(REFRESH, 43, 45), hunk("src/auth/mod.rs", 3, 4)],
            &["refresh-once", "expired-token"],
        )
    };
    let spec = |steps: Vec<Step>, removed: Vec<RemovedStep>| {
        StorySpec {
        sentence: "tokens are now refreshed a minute before they expire, and only one request refreshes at a time; the others wait and reuse the new token.".into(),
        before: chips(&[
            ("request A", Tone::Plain),
            ("exchange", Tone::Plain),
            ("request B", Tone::Plain),
            ("exchange again · rejected", Tone::Bad),
        ]),
        after: chips(&[
            ("request A", Tone::Plain),
            ("lock", Tone::Good),
            ("exchange", Tone::Plain),
            ("request B", Tone::Plain),
            ("waits", Tone::Plain),
            ("reuses the new token", Tone::Good),
        ]),
        use_cases: vec![
            StoryUseCase { id: "expired-token".into(), name: "Request with an expired token".into() },
            StoryUseCase { id: "refresh-once".into(), name: "Two requests refresh at once".into() },
            StoryUseCase { id: "restart".into(), name: "Restart keeps the login".into() },
        ],
        steps,
        removed,
    }
    };
    let version = |number: u32, spec: StorySpec| StoryVersion {
        number,
        commit: HEAD_SHA.into(),
        harness: "Claude Code".into(),
        started_at: rfc3339(now - 3600 * (3 - i64::from(number))),
        state: StoryVersionState::Written,
        spec: Some(spec),
        notes: Vec::new(),
    };
    let first = version(
        1,
        spec(
            vec![
                refresh_early(),
                one_at_a_time(),
                safer_saves(),
                race_tests(),
                mechanical(),
            ],
            Vec::new(),
        ),
    );
    let with_history = |mut s: Step, history: StepHistory, since: Option<&str>| {
        s.history = Some(history);
        s.since_previous = since.map(Into::into);
        s
    };
    let mut retry = step(
        "retry-limit",
        "Retry with a limit",
        "client/http.rs",
        "The exchange retries server errors a few times, with a pause, instead of looping forever.",
        vec![hunk(HTTP, 18, 45)],
        &["expired-token"],
    );
    retry.mechanical = false;
    let second = version(
        2,
        spec(
            vec![
                with_history(refresh_early(), StepHistory::Same, None),
                with_history(
                    one_at_a_time(),
                    StepHistory::Changed,
                    Some(
                        "the lock is released before the token is saved, so a slow disk no longer blocks requests.",
                    ),
                ),
                with_history(safer_saves(), StepHistory::Same, None),
                with_history(retry, StepHistory::Added, None),
                with_history(race_tests(), StepHistory::Same, None),
                with_history(mechanical(), StepHistory::Same, None),
            ],
            vec![RemovedStep {
                id: "retry-forever".into(),
                title: "Retry forever on 5xx".into(),
                subtitle: "client/http.rs".into(),
            }],
        ),
    );
    let statics = |id: &str,
                   title: &str,
                   subtitle: &str,
                   explanation: &str,
                   hunks: Vec<HunkRef>,
                   other: bool| StaticStep {
        id: id.into(),
        title: title.into(),
        subtitle: subtitle.into(),
        explanation: explanation.into(),
        hunks,
        other,
    };
    DemoStory {
        static_steps: vec![
            statics(
                "HttpClient::exchange",
                "HttpClient::exchange",
                "client/http.rs · +4 −1",
                "Changed body · called by TokenStore::refresh · comes first because nothing it calls changed",
                vec![hunk(HTTP, 18, 22)],
                false,
            ),
            statics(
                "TokenStore::save",
                "TokenStore::save",
                "auth/store.rs · moved, +6 −1",
                "Moved from src/auth/store.rs:20 · called by TokenStore::refresh · comes first because nothing it calls changed",
                vec![hunk(STORE, 85, 91)],
                false,
            ),
            statics(
                "TokenStore::new",
                "TokenStore::new",
                "auth/store.rs · signature",
                "Signature changed · called by tests::refresh_race (+3) · comes first because nothing it calls changed",
                vec![hunk(STORE, 70, 72)],
                false,
            ),
            statics(
                "TokenStore::refresh",
                "TokenStore::refresh",
                "auth/refresh.rs · +9 −2",
                "Changed body · called by TokenStore::token (+2) · after TokenStore::save",
                vec![hunk(REFRESH, 38, 48), hunk(REFRESH, 62, 70)],
                false,
            ),
            statics(
                "tests::refresh_race",
                "tests::refresh_race",
                "tests/refresh.rs · new",
                "New · after TokenStore::refresh",
                vec![hunk(TESTS, 1, 30)],
                false,
            ),
            statics(
                "other-files",
                "Other files",
                "CHANGELOG.md, mod.rs, config.rs, http.rs, store.rs · 5 files",
                "95 lines changed",
                vec![
                    hunk("CHANGELOG.md", 1, 7),
                    hunk("src/auth/mod.rs", 1, 8),
                    hunk("src/config.rs", 20, 29),
                    hunk(HTTP, 12, 17),
                    hunk(HTTP, 23, 45),
                    hunk(STORE, 73, 84),
                    hunk(STORE, 92, 120),
                ],
                true,
            ),
        ],
        first,
        second,
        read: vec!["refresh-early".into()],
        head: HEAD_SHA.into(),
    }
}

pub fn demo_story_version(now: i64, number: u32) -> Option<StoryVersion> {
    let story = demo_story(now);
    [story.first, story.second]
        .into_iter()
        .find(|v| v.number == number)
}

/// What the demo daemon says about the Story of the demo review: both versions, the second whole
/// and written for the head, one step read.
pub fn demo_story_tell(pr: &PrRef, now: i64) -> Tell {
    let story = demo_story(now);
    let info = |v: &StoryVersion| StoryVersionInfo {
        number: v.number,
        commit: v.commit.clone(),
        state: v.state.clone(),
    };
    Tell::Story(StoryTell::Loaded {
        pr: pr.clone(),
        versions: vec![info(&story.first), info(&story.second)],
        latest: Some(Box::new(story.second)),
        state: StoryState::Idle,
        static_steps: story.static_steps,
        read: story.read,
        head: story.head,
        new_commits: 0,
    })
}

/// Source text with each part at its line number, the lines between them blank, so a function
/// starts on the line the demo patches name.
fn at_lines(parts: &[(u32, &str)]) -> String {
    let mut out = String::new();
    let mut line = 1u32;
    for (start, text) in parts {
        assert!(
            *start >= line,
            "the part at line {start} overlaps the text above it"
        );
        while line < *start {
            out.push('\n');
            line += 1;
        }
        out.push_str(text);
        out.push('\n');
        line += text.lines().count() as u32;
    }
    out
}

/// The demo repository's Rust files at the head: the PR's files and the code around them that it
/// does not touch (the callers of `TokenStore::token`, the CLI, the tests).
fn demo_sources() -> Vec<(&'static str, String)> {
    vec![
        (
            "src/auth/refresh.rs",
            at_lines(&[
                (37, "impl TokenStore {"),
                (
                    38,
                    "    pub async fn refresh(&self) -> Result<Token, AuthError> {\n        let token = self.load().await?;\n        // Refresh one minute early so a request never races the expiry.\n        if token.expires_at > now() + Duration::from_secs(60) {\n            return Ok(token);\n        }\n        let _guard = self.refresh_lock.lock().await;\n        let fresh = self.client.exchange(&token.refresh).await?;\n        self.save(&fresh)?;\n        Ok(fresh)\n    }",
                ),
                (
                    62,
                    "    fn expired(&self, token: &Token) -> bool {\n        token.expires_at <= now()\n    }",
                ),
                (
                    66,
                    "    /// Drops the cached token so the next call refreshes it.\n    pub fn invalidate(&self) {\n        self.cache.lock().take();\n    }\n}",
                ),
            ]),
        ),
        (
            "src/auth/store.rs",
            at_lines(&[
                (
                    19,
                    "impl TokenStore {\n    /// The token, refreshed when it is about to expire.\n    pub async fn token(&self) -> Result<Token, AuthError> {\n        if let Some(t) = self.cached() {\n            return Ok(t);\n        }\n        self.refresh().await\n    }\n\n    fn cached(&self) -> Option<Token> {\n        self.cache.lock().clone()\n    }\n}",
                ),
                (
                    69,
                    "impl TokenStore {\n    pub fn new(path: PathBuf, client: HttpClient) -> Self {\n        Self { path, client, cache: Mutex::new(None) }\n    }",
                ),
                (
                    74,
                    "    /// Reads the token, from memory when it is still cached.\n    pub fn load(&self) -> Result<Token, AuthError> {\n        if let Some(token) = self.cache.lock().clone() {\n            return Ok(token);\n        }\n        let data = fs::read(&self.path).map_err(AuthError::Read)?;\n        let token: Token = serde_json::from_slice(&data).map_err(AuthError::Decode)?;\n        Ok(token)\n    }",
                ),
                (
                    85,
                    "    /// Writes the token and updates the cache.\n    pub fn save(&self, token: &Token) -> Result<(), AuthError> {\n        let data = serde_json::to_vec_pretty(token).map_err(AuthError::Encode)?;\n        write_atomic(&self.path, &data)?;\n        Ok(())\n    }",
                ),
                (
                    93,
                    "    pub fn path(&self) -> &Path {\n        &self.path\n    }\n}",
                ),
                (
                    100,
                    "fn write_atomic(path: &Path, data: &[u8]) -> Result<(), AuthError> {\n    let tmp = path.with_extension(\"tmp\");\n    fs::write(&tmp, data).map_err(AuthError::Write)?;\n    fs::rename(&tmp, path).map_err(AuthError::Write)\n}",
                ),
            ]),
        ),
        (
            "src/client/http.rs",
            at_lines(&[
                (16, "impl HttpClient {"),
                (
                    18,
                    "    pub async fn exchange(&self, refresh: &str) -> Result<Token, AuthError> {\n        let request = self.exchange_request(refresh);\n        loop {\n            match self.send(request.clone()).await {\n                Ok(response) => return Ok(response.token()),\n                Err(e) if e.is_server() => sleep(BACKOFF).await,\n                Err(e) => return Err(AuthError::Exchange(e)),\n            }\n        }\n    }",
                ),
                (
                    36,
                    "    pub async fn send(&self, request: Request) -> Result<Response, HttpError> {\n        let request = request.bearer(&self.token);\n        self.inner.execute(request).await.map_err(HttpError::Send)\n    }\n\n    fn exchange_request(&self, refresh: &str) -> Request {\n        Request::post(&self.base, refresh)\n    }\n}",
                ),
            ]),
        ),
        (
            "src/api.rs",
            at_lines(&[
                (28, "impl ApiClient {"),
                (
                    30,
                    "    pub async fn send(&self, request: Request) -> Result<Response, ApiError> {\n        let token = self.store.token().await?;\n        self.http.dispatch(request.bearer(&token.access)).await\n    }\n\n    pub async fn stream(&self, request: Request) -> Result<Body, ApiError> {\n        let token = self.store.token().await?;\n        self.http.dispatch_stream(request.bearer(&token.access)).await\n    }\n}",
                ),
            ]),
        ),
        (
            "src/auth/middleware.rs",
            at_lines(&[(
                1,
                "pub async fn auth_middleware(api: &ApiClient, request: Request) -> Result<Response, ApiError> {\n    ApiClient::send(api, request).await\n}",
            )]),
        ),
        (
            "src/cli.rs",
            at_lines(&[(
                1,
                "fn main() {\n    run();\n}\n\nfn run() {\n    let token = store().token();\n}\n\nfn auth_status() {\n    let fresh = store().refresh();\n}",
            )]),
        ),
        (
            "tests/refresh.rs",
            at_lines(&[(
                17,
                "async fn refresh_race() {\n    let token = store().refresh().await;\n}",
            )]),
        ),
    ]
}

/// The call index of the demo repository at the head, built by the real `Indexer`.
pub fn demo_calls() -> CallIndex {
    let mut indexer = Indexer::new(
        HEAD_SHA,
        vec!["tokio".into(), "serde_json".into(), "reqwest".into()],
        Instant::now() + Duration::from_secs(10),
    );
    for (path, text) in demo_sources() {
        indexer.add(SourceFile { path, text: &text });
    }
    indexer.finish()
}

fn demo_function<'a>(index: &'a CallIndex, path: &str, name: &str) -> &'a Function {
    index
        .functions
        .iter()
        .find(|f| f.path == path && f.name == name)
        .unwrap_or_else(|| panic!("the demo index has no {name} in {path}"))
}

/// What the demo PR changed, as `DiffCalls.png` lists it: `refresh` and `exchange` changed,
/// `new` with a signature change, `save` moved, and a new test.
pub fn demo_changed(index: &CallIndex) -> Vec<ChangedFunction> {
    let change = |path: &str,
                  name: &str,
                  kind: ChangeKind,
                  added: u32,
                  removed: u32,
                  moved_from: Option<(&str, u32)>| {
        ChangedFunction {
            id: demo_function(index, path, name).id.clone(),
            kind,
            added,
            removed,
            moved_from: moved_from.map(|(p, l)| (p.to_string(), l)),
        }
    };
    vec![
        change(
            "src/auth/refresh.rs",
            "refresh",
            ChangeKind::Changed,
            9,
            2,
            None,
        ),
        change(
            "src/auth/store.rs",
            "new",
            ChangeKind::Signature,
            1,
            1,
            None,
        ),
        change(
            "src/auth/store.rs",
            "save",
            ChangeKind::Moved,
            6,
            1,
            Some(("src/auth/store.rs", 20)),
        ),
        change(
            "src/client/http.rs",
            "exchange",
            ChangeKind::Changed,
            4,
            1,
            None,
        ),
        change(
            "tests/refresh.rs",
            "refresh_race",
            ChangeKind::New,
            12,
            0,
            None,
        ),
    ]
}

/// What the demo daemon answers `GetCalls` with: the real `subgraph` of the demo index around
/// `center` (`FunctionId.0`; `None`: `TokenStore::refresh`, the first changed function).
pub fn demo_calls_graph(center: Option<&str>, depth: u8, expand: &[i8]) -> Tell {
    let index = demo_calls();
    let resolved = clusia_calls::resolve(&index);
    let changed = demo_changed(&index);
    let first = changed[0].id.clone();
    let chosen = center
        .and_then(|c| index.functions.iter().find(|f| f.id.0 == c))
        .map_or(first, |f| f.id.clone());
    let graph = clusia_calls::subgraph(&index, &resolved, &changed, &chosen, depth, expand);
    Tell::Calls(CallsTell::Graph {
        pr: demo_pr(),
        request: CallsRequest {
            center: center.map(str::to_string),
            depth,
            expand: expand.to_vec(),
        },
        graph: Some(Box::new(graph)),
        index: CallsIndexState::Ready {
            commit: HEAD_SHA.into(),
            cut: false,
        },
        unsupported: Vec::new(),
    })
}

/// What the demo daemon answers `FindFunction` with: the functions whose qualified name holds
/// `query`, changed ones first, at most 20. The empty query, as the daemon answers it, gives
/// every function the PR changed but did not remove, by path then line.
pub fn demo_find(query: &str) -> Vec<FunctionHit> {
    let index = demo_calls();
    let changed = demo_changed(&index);
    let needle = query.trim().to_lowercase();
    let hit = |f: &Function| FunctionHit {
        id: f.id.0.clone(),
        qualified: f.qualified.clone(),
        path: f.path.clone(),
        line: f.start_line,
        kind: changed.iter().find(|c| c.id == f.id).map(|c| c.kind),
        changed: changed.iter().any(|c| c.id == f.id),
    };
    if needle.is_empty() {
        let mut hits: Vec<FunctionHit> = index
            .functions
            .iter()
            .filter(|f| {
                changed
                    .iter()
                    .any(|c| c.id == f.id && c.kind != ChangeKind::Removed)
            })
            .map(hit)
            .collect();
        hits.sort_by(|a, b| (&a.path, a.line).cmp(&(&b.path, b.line)));
        return hits;
    }
    let mut hits: Vec<FunctionHit> = index
        .functions
        .iter()
        .filter(|f| f.qualified.to_lowercase().contains(&needle))
        .map(hit)
        .collect();
    hits.sort_by(|a, b| {
        b.changed
            .cmp(&a.changed)
            .then(a.qualified.cmp(&b.qualified))
    });
    hits.truncate(20);
    hits
}

/// What the demo daemon answers `ReadFunctionCode` with: the function's lines of the demo source,
/// the ones its patch adds marked changed; a function that is not in the index is "no longer
/// available".
pub fn demo_function_code(function: &str) -> DiagramCode {
    let index = demo_calls();
    let Some(f) = index.functions.iter().find(|f| f.id.0 == function) else {
        return DiagramCode {
            path: String::new(),
            commit: HEAD_SHA.into(),
            start_line: 0,
            lines: Vec::new(),
            unavailable: Some("The function is no longer available.".into()),
        };
    };
    let text = demo_sources()
        .into_iter()
        .find(|(p, _)| *p == f.path)
        .map(|(_, t)| t)
        .unwrap_or_default();
    let patch = demo_diff()
        .into_iter()
        .find(|d| d.path == f.path)
        .and_then(|d| d.patch);
    let added: Vec<u32> = patch
        .as_deref()
        .map(parse_patch)
        .unwrap_or_default()
        .iter()
        .filter(|r| r.kind == RowKind::Added)
        .filter_map(|r| r.new)
        .collect();
    let lines: Vec<CodeLine> = text
        .lines()
        .enumerate()
        .map(|(i, t)| (i as u32 + 1, t))
        .filter(|(n, _)| (f.start_line..=f.end_line).contains(n))
        .map(|(number, t)| CodeLine {
            number,
            text: t.to_string(),
            changed: added.contains(&number),
        })
        .collect();
    DiagramCode {
        path: f.path.clone(),
        commit: HEAD_SHA.into(),
        start_line: f.start_line,
        lines,
        unavailable: None,
    }
}

// The QA cockpit's demo views.

use clusia_core::cockpit::{
    BenchView, CockpitActivity, CockpitView, CompareOutcome, ComparisonView, CopilotFrom,
    CopilotMessage, CopilotView, Delta, DeltaLabel, ErrorLine, Freshness, Input, InputKind,
    InputView, ItemKind, ItemRef, ItemSupport, MainPhase, MainView, Metric, MetricRow, PassCount,
    RunSide, Sample, ScenarioApproval, ScenarioScript, ScenarioView, ScriptMeta, Series, SideStat,
    SideView, Suggestion as CopilotSuggestion, Verdict as CompareVerdict, approval_hash,
    bench_hash, bench_input_hash, bench_status, scenario_hash, scenario_input_hash,
    scenario_status, scenarios_hash, script_sha, verdict_line,
};
use clusia_core::load::LoadView;

/// What the cockpit's demo shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DemoCockpit {
    /// A review with nothing written yet.
    Empty,
    /// Three scenarios and two benchmarks, with results.
    Scenario,
    /// `Scenario`, with a benchmark running on main's side of its third round.
    BenchRunning,
    /// `Scenario`: the approval modal opens on its third scenario.
    Approve,
    /// `Scenario`, with main waiting for its setup to be approved.
    Main,
    /// `Scenario` and two load tests, the first compared with main.
    Load,
}

const DEMO_MAIN_AT: &str = "4e1f2a0c9b8d7e6f5a4b3c2d1e0f9a8b7c6d5e4f";
const DEMO_RECIPE_HASH: &str = "9c2e41a0f8d7b6c5e4d3a2b1c0f9e8d7a6b5c4d3e2f1a0b9c8d7e6f5a4b3c2d1";

fn demo_input(name: &str, label: &str, kind: InputKind, value: &str) -> InputView {
    InputView {
        input: Input {
            name: name.into(),
            label: label.into(),
            kind,
            choices: Vec::new(),
            default: value.into(),
        },
        value: value.into(),
        edited: false,
    }
}

fn demo_stat(median: u64, spread: u64, n: u32) -> Option<SideStat> {
    Some(SideStat { median, spread, n })
}

fn demo_row(
    metric: Metric,
    main: (u64, u64),
    pr: (u64, u64),
    n: u32,
    label: DeltaLabel,
    percent: i64,
) -> MetricRow {
    MetricRow {
        metric,
        main: demo_stat(main.0, main.1, n),
        pr: demo_stat(pr.0, pr.1, n),
        delta: Delta {
            label,
            percent: Some(percent),
        },
    }
}

fn demo_side(
    sha: &str,
    rounds: u32,
    passed: u32,
    points: Vec<Sample>,
    errors: Vec<ErrorLine>,
) -> SideView {
    SideView {
        freshness: Freshness::Current,
        sha: sha.into(),
        rounds,
        pass: Some(PassCount { passed, rounds }),
        series: Series { points },
        errors,
        outputs: BTreeMap::new(),
        stopped: false,
    }
}

/// `count` samples every `SAMPLE_EVERY_MS`, memory going from `from_mb` to `to_mb` in a line.
fn demo_series(count: u32, from_mb: u64, to_mb: u64, cpu_milli: u32) -> Vec<Sample> {
    (0..count)
        .map(|i| {
            let mb = from_mb + (to_mb - from_mb) * u64::from(i) / u64::from(count.max(2) - 1);
            Sample {
                t_ms: i * 250,
                rss_kb: Some(mb * 1024),
                cpu_milli: Some(cpu_milli),
            }
        })
        .collect()
}

/// The files of a demo scenario by its slug, as `(name, text)`.
fn demo_script_files(slug: &str) -> Option<Vec<(String, String)>> {
    let oauth = "import sys\nfrom http.server import BaseHTTPRequestHandler, HTTPServer\n\n\
        class Handler(BaseHTTPRequestHandler):\n    def do_POST(self):\n        \
        self.send_response(200)\n        self.end_headers()\n        \
        self.wfile.write(b'{\"access_token\": \"fake\"}')\n\nHTTPServer((\"127.0.0.1\", 8099), Handler).serve_forever()\n";
    let files = match slug {
        "two-requests-refresh-at-once" => vec![
            (
                "once.sh",
                "#!/bin/sh\npython3 fake_oauth.py &\nsrv=$!\ntrap 'kill $srv' EXIT\ncargo run -q --example two_callers\necho \"output exchanges $(cat .exchanges)\"\ntest \"$(cat .exchanges)\" -eq 1\n",
            ),
            ("fake_oauth.py", oauth),
        ],
        "refresh-under-steady-traffic" => vec![
            (
                "refresh.sh",
                "python3 fake_oauth.py --latency \"$CLUSIA_ARG_ENDPOINT_LATENCY\" &\ncargo run -q --example callers -- --n \"$1\" --for \"$CLUSIA_ARG_DURATION\"\necho \"output exchanges $(cat .exchanges)\"\n",
            ),
            ("fake_oauth.py", oauth),
        ],
        "token-endpoint-is-down" => vec![
            (
                "down.sh",
                "#!/bin/sh\npython3 fake_oauth.py --status 503 &\nsrv=$!\ntrap 'kill $srv' EXIT\ncargo run -q --example refresh_once -- --retries \"$1\" --timeout \"$2\"\ncode=$?\necho \"output exit_code $code\"\necho \"output exchanges $(cat .exchanges)\"\n# the refresh must give up and keep the old token\ntest \"$code\" -eq 3\n",
            ),
            ("fake_oauth.py", oauth),
        ],
        _ => return None,
    };
    Some(
        files
            .into_iter()
            .map(|(name, text)| (name.to_string(), text.to_string()))
            .collect(),
    )
}

fn demo_command(slug: &str) -> &'static str {
    match slug {
        "two-requests-refresh-at-once" => "sh once.sh",
        "refresh-under-steady-traffic" => "sh refresh.sh \"$CLUSIA_ARG_CALLERS\"",
        _ => "sh down.sh \"$CLUSIA_ARG_RETRIES\" \"$CLUSIA_ARG_TIMEOUT\"",
    }
}

/// The script a demo scenario's approval is for.
pub fn demo_cockpit_script(scenario: &str) -> Option<ScenarioScript> {
    let files = demo_script_files(scenario)?;
    let hash = approval_hash(demo_command(scenario), &files.iter().cloned().collect());
    Some(ScenarioScript {
        scenario: scenario.into(),
        files,
        approval_hash: hash,
    })
}

/// The script of the third demo scenario, the one the approval modal reads.
pub fn demo_scenario_script() -> ScenarioScript {
    demo_cockpit_script("token-endpoint-is-down").expect("a demo scenario")
}

struct DemoScenarioSpec {
    slug: &'static str,
    title: &'static str,
    purpose: &'static str,
    steps: &'static [&'static str],
    inputs: Vec<InputView>,
    approved: bool,
    bytes: &'static [u32],
}

fn demo_scenario(spec: DemoScenarioSpec, comparison: Option<ComparisonView>) -> ScenarioView {
    let script = demo_cockpit_script(spec.slug).expect("a demo scenario");
    let values: BTreeMap<String, String> = spec
        .inputs
        .iter()
        .map(|i| (i.input.name.clone(), i.value.clone()))
        .collect();
    let input_hash = scenario_input_hash(&script.approval_hash, &values);
    let support = if spec.approved {
        ItemSupport::Ready
    } else {
        ItemSupport::NeedsApproval
    };
    let mut view = ScenarioView {
        slug: spec.slug.into(),
        title: spec.title.into(),
        purpose: spec.purpose.into(),
        steps: spec.steps.iter().map(|s| (*s).to_string()).collect(),
        inputs: spec.inputs,
        run: demo_command(spec.slug).into(),
        command: Some(demo_command(spec.slug).into()),
        scripts: script
            .files
            .iter()
            .zip(spec.bytes)
            .map(|((name, text), bytes)| ScriptMeta {
                name: name.clone(),
                bytes: *bytes,
                sha: script_sha(text.as_bytes()),
                edited: false,
            })
            .collect(),
        rounds: 3,
        timeout_secs: 120,
        edited: false,
        approval: if spec.approved {
            ScenarioApproval::Approved
        } else {
            ScenarioApproval::NotApproved
        },
        approval_hash: script.approval_hash,
        input_hash: input_hash.clone(),
        support: support.clone(),
        last: comparison.as_ref().map(|c| c.pr.clone()),
        comparison,
        status: String::new(),
        hash: scenario_hash(&input_hash, spec.approved, 3, 120, &support),
    };
    view.status = scenario_status(&view, false);
    view
}

fn demo_comparison(
    run: &str,
    pr: SideView,
    main: SideView,
    rows: Vec<MetricRow>,
    verdict: CompareVerdict,
    outcome: CompareOutcome,
    now: i64,
) -> ComparisonView {
    ComparisonView {
        run: run.into(),
        pr,
        main,
        rows,
        line: verdict_line(&verdict),
        verdict,
        exercises: Some(true),
        outcome,
        at: now - 600,
    }
}

fn demo_scenarios(now: i64) -> Vec<ScenarioView> {
    let two = demo_comparison(
        "demo-run-1",
        demo_side(HEAD_SHA, 3, 3, Vec::new(), Vec::new()),
        demo_side(DEMO_MAIN_AT, 3, 0, Vec::new(), Vec::new()),
        Vec::new(),
        CompareVerdict::PassDiffers {
            pr: true,
            main: false,
        },
        CompareOutcome::Done,
        now,
    );
    let mut pr_side = demo_side(
        HEAD_SHA,
        3,
        3,
        demo_series(81, 180, 410, 410),
        vec![ErrorLine {
            text: "token store busy".into(),
            count: 12,
            first_ms: 1800,
        }],
    );
    pr_side.outputs.insert("exchanges".into(), "412".into());
    let main_side = demo_side(
        DEMO_MAIN_AT,
        3,
        3,
        demo_series(81, 190, 191, 380),
        Vec::new(),
    );
    let steady = demo_comparison(
        "demo-run-2",
        pr_side,
        main_side,
        vec![
            demo_row(
                Metric::Duration,
                (20_400, 200),
                (20_500, 300),
                3,
                DeltaLabel::Same,
                0,
            ),
            demo_row(
                Metric::PeakMemory,
                (194_560, 6_144),
                (419_840, 14_336),
                3,
                DeltaLabel::Worse,
                116,
            ),
            demo_row(Metric::AvgCpu, (380, 30), (410, 40), 3, DeltaLabel::Same, 8),
        ],
        CompareVerdict::Worse {
            metrics: vec![Metric::PeakMemory],
        },
        CompareOutcome::Done,
        now,
    );
    vec![
        demo_scenario(
            DemoScenarioSpec {
                slug: "two-requests-refresh-at-once",
                title: "Two requests refresh at once",
                purpose: "Two callers find the token expired in the same instant.",
                steps: &[
                    "Store a token that has just expired",
                    "Call token() from two callers together",
                    "Count the exchanges",
                ],
                inputs: vec![demo_input("callers", "callers", InputKind::Integer, "2")],
                approved: true,
                bytes: &[310, 1946],
            },
            Some(two),
        ),
        demo_scenario(
            DemoScenarioSpec {
                slug: "refresh-under-steady-traffic",
                title: "Refresh under steady traffic",
                purpose: "Many callers ask for a token while it expires every few seconds.",
                steps: &[
                    "Store a token that expires soon",
                    "Call token() from every caller",
                    "Count exchanges and errors",
                ],
                inputs: vec![
                    demo_input("callers", "callers", InputKind::Integer, "40"),
                    demo_input(
                        "token_lifetime",
                        "token lifetime",
                        InputKind::Duration,
                        "3 s",
                    ),
                    demo_input(
                        "endpoint_latency",
                        "endpoint latency",
                        InputKind::Duration,
                        "200 ms",
                    ),
                    demo_input("duration", "duration", InputKind::Duration, "20 s"),
                ],
                approved: true,
                bytes: &[236, 1946],
            },
            Some(steady),
        ),
        demo_scenario(
            DemoScenarioSpec {
                slug: "token-endpoint-is-down",
                title: "Token endpoint is down",
                purpose: "The endpoint answers 503; the refresh must give up and keep the old token.",
                steps: &[
                    "Start a fake endpoint that answers 503",
                    "Refresh with a short timeout",
                    "Check the old token is kept",
                ],
                inputs: vec![
                    demo_input("retries", "retries", InputKind::Integer, "5"),
                    demo_input("timeout", "timeout", InputKind::Duration, "2 s"),
                ],
                approved: false,
                bytes: &[412, 1946],
            },
            None,
        ),
    ]
}

fn demo_bench(
    file: &str,
    qualified: &str,
    change: FunctionChange,
    params: Vec<Param>,
    values: &[(&str, &str)],
    comparison: Option<ComparisonView>,
    running: bool,
) -> BenchView {
    let slug = function_slug(file, qualified);
    let values: BTreeMap<String, String> = values
        .iter()
        .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
        .collect();
    let input_hash = bench_input_hash(
        &format!("demo-bench:{slug}"),
        "cargo bench",
        &values,
        1000,
        6,
    );
    let support = ItemSupport::Ready;
    let mut view = BenchView {
        path: format!(".clusia/functions/{slug}/bench.rs"),
        slug,
        qualified: qualified.into(),
        file: file.into(),
        lang: FunctionLang::Rust,
        change,
        params,
        values,
        warmup: 1000,
        secs: 6,
        rounds: 5,
        edited: false,
        hash: bench_hash(&input_hash, 5, &support),
        support,
        input_hash,
        last: comparison.as_ref().map(|c| c.pr.clone()),
        comparison,
        status: String::new(),
    };
    view.status = bench_status(&view, running);
    view
}

fn demo_backoff_rows() -> Vec<MetricRow> {
    vec![
        demo_row(Metric::P50, (41, 2), (43, 2), 5, DeltaLabel::Same, 3),
        demo_row(Metric::P95, (58, 4), (61, 3), 5, DeltaLabel::Same, 2),
        demo_row(
            Metric::CallsPerSec,
            (21_900_000_000, 0),
            (21_100_000_000, 0),
            5,
            DeltaLabel::Same,
            1,
        ),
        demo_row(
            Metric::PeakMemory,
            (3_072, 0),
            (3_174, 0),
            5,
            DeltaLabel::Same,
            1,
        ),
        demo_row(Metric::AvgCpu, (990, 0), (990, 0), 5, DeltaLabel::Same, 0),
    ]
}

fn demo_benches(now: i64, running: bool) -> Vec<BenchView> {
    let params = vec![
        demo_param("attempt", "attempt", ParamKind::Int),
        demo_param("base", "base", ParamKind::Text),
    ];
    let values = [("attempt", "7"), ("base", "Duration::from_millis(200)")];
    let comparison = if running {
        let mut pr = demo_side(HEAD_SHA, 3, 3, demo_series(8, 3, 3, 990), Vec::new());
        pr.pass = None;
        let mut main = demo_side(DEMO_MAIN_AT, 2, 2, demo_series(8, 3, 3, 990), Vec::new());
        main.pass = None;
        demo_comparison(
            "demo-bench-run",
            pr,
            main,
            demo_backoff_rows()
                .into_iter()
                .map(|mut r| {
                    r.delta = Delta {
                        label: DeltaLabel::NoVerdict,
                        percent: None,
                    };
                    r
                })
                .collect(),
            CompareVerdict::Running,
            CompareOutcome::Running,
            now,
        )
    } else {
        let mut pr = demo_side(HEAD_SHA, 5, 5, demo_series(24, 3, 3, 990), Vec::new());
        pr.pass = None;
        let mut main = demo_side(DEMO_MAIN_AT, 5, 5, demo_series(24, 3, 3, 990), Vec::new());
        main.pass = None;
        demo_comparison(
            "demo-run-3",
            pr,
            main,
            demo_backoff_rows(),
            CompareVerdict::NoDifference,
            CompareOutcome::Done,
            now,
        )
    };
    vec![
        demo_bench(
            "http/retry.rs",
            "backoff_delay",
            FunctionChange::Signature,
            params,
            &values,
            Some(comparison),
            running,
        ),
        demo_bench(
            "store/refresh.rs",
            "TokenStore::refresh",
            FunctionChange::Changed,
            vec![demo_param("max_waiters", "max waiters", ParamKind::Int)],
            &[("max_waiters", "8")],
            None,
            false,
        ),
    ]
}

/// Main's setup plan: waiting for its approval, or done with its SYSTEM section approved.
pub fn demo_main_plan(done: bool) -> SetupPlan {
    let state = if done {
        StepState::Done
    } else {
        StepState::Missing
    };
    let step = |id: &str, title: &str, command: &str, network: bool| PlanStep {
        id: id.into(),
        title: title.into(),
        command: command.into(),
        place: StepPlace::Container,
        network,
        hint: None,
        state: state.clone(),
        approved: done,
        tail: None,
    };
    SetupPlan {
        recipe_hash: DEMO_RECIPE_HASH.into(),
        steps: vec![
            step(
                STEP_STACK,
                "Fetch dependencies",
                "cargo fetch --locked",
                true,
            ),
            step(
                clusia_core::tests::STEP_TESTS,
                "Build the tests",
                "cargo test --no-run --workspace",
                false,
            ),
        ],
        commands: vec![PlanCommand {
            key: "all".into(),
            command: "cargo test --workspace".into(),
        }],
        commands_approved: done,
        ready: done,
        blocked: None,
        system: done.then(|| demo_system_plan(true)),
    }
}

/// The demo's load tests: `POST /oauth/token` compared with main, worse on p95, errors and
/// memory; `GET /oauth/status` not run yet.
pub fn demo_loads(now: i64) -> Vec<LoadView> {
    use clusia_core::load::{LoadMode, load_hash, load_status};
    let ms = |n: u64| n * 1_000_000;
    let rows = vec![
        demo_row(
            Metric::P50,
            (ms(11), ms(1)),
            (ms(12), ms(1)),
            3,
            DeltaLabel::Same,
            9,
        ),
        demo_row(
            Metric::P95,
            (ms(29), ms(3)),
            (ms(47), ms(4)),
            3,
            DeltaLabel::Worse,
            62,
        ),
        demo_row(
            Metric::P99,
            (ms(44), ms(6)),
            (ms(88), ms(9)),
            3,
            DeltaLabel::Same,
            100,
        ),
        demo_row(
            Metric::RequestsPerSec,
            (842_000, 20_000),
            (801_000, 25_000),
            3,
            DeltaLabel::Same,
            -5,
        ),
        MetricRow {
            delta: Delta {
                label: DeltaLabel::Worse,
                percent: None,
            },
            ..demo_row(Metric::ErrorRate, (0, 0), (30, 10), 3, DeltaLabel::Worse, 0)
        },
        demo_row(
            Metric::PeakMemory,
            (81 * 1024, 2 * 1024),
            (96 * 1024, 3 * 1024),
            3,
            DeltaLabel::Worse,
            19,
        ),
        demo_row(Metric::AvgCpu, (620, 40), (640, 50), 3, DeltaLabel::Same, 3),
    ];
    let outcome = CompareOutcome::Done;
    let verdict = clusia_core::cockpit::verdict(&rows, &outcome, None);
    let mut pr = demo_side(
        HEAD_SHA,
        3,
        3,
        demo_series(60, 84, 96, 640),
        vec![ErrorLine {
            text: "503 token store busy".into(),
            count: 41,
            first_ms: 2_100,
        }],
    );
    pr.pass = None;
    let mut main = demo_side(DEMO_MAIN_AT, 3, 3, demo_series(60, 80, 81, 620), Vec::new());
    main.pass = None;
    let comparison = demo_comparison("demo-load-run", pr, main, rows, verdict, outcome, now);
    let item = |slug: &str,
                title: &str,
                endpoint: &Endpoint,
                inputs: Vec<InputView>,
                body: Option<&str>,
                comparison: Option<ComparisonView>| {
        let support = ItemSupport::Ready;
        let input_hash = format!("demo-load-{slug}");
        let mut view = LoadView {
            slug: slug.into(),
            title: title.into(),
            endpoint: format!(
                "{} {}",
                clusia_core::load::method_text(endpoint.method),
                endpoint.path
            ),
            method: endpoint.method,
            path: endpoint.path.clone(),
            port: endpoint.port.clone(),
            headers: endpoint.headers.clone(),
            body: body.map(str::to_string),
            params: endpoint.params.clone(),
            inputs,
            mode: LoadMode::Closed,
            connections: clusia_core::load::LOAD_CONNECTIONS_DEFAULT,
            secs: clusia_core::load::LOAD_SECS_DEFAULT,
            warmup_secs: clusia_core::load::LOAD_WARMUP_DEFAULT,
            rounds: clusia_core::load::LOAD_ROUNDS_DEFAULT,
            edited: false,
            hash: load_hash(
                &input_hash,
                clusia_core::load::LOAD_ROUNDS_DEFAULT,
                &support,
            ),
            support,
            input_hash,
            last: None,
            comparison,
            status: String::new(),
        };
        view.status = load_status(&view, false);
        view
    };
    let endpoints = demo_endpoints();
    let mut token = demo_input(
        "refresh_token",
        "refresh token",
        InputKind::String,
        "fake_rt_7c2e",
    );
    token.edited = true;
    vec![
        item(
            "oauth-token",
            "Refresh grants under concurrent callers",
            &endpoints[0],
            vec![
                token,
                demo_input(
                    "grant_type",
                    "grant type",
                    InputKind::String,
                    "refresh_token",
                ),
            ],
            Some("grant_type={{grant_type}}&refresh_token={{refresh_token}}"),
            Some(comparison),
        ),
        item(
            "oauth-status",
            "Status under polling",
            &endpoints[1],
            Vec::new(),
            None,
            None,
        ),
    ]
}

fn demo_copilot(now: i64, running: bool) -> CopilotView {
    let messages = if running {
        vec![CopilotMessage {
            id: 1,
            at: now - 60,
            from: CopilotFrom::Agent,
            item: None,
            text: "I wrote a benchmark for backoff_delay at attempt 7, where the new cap applies. Run it when you're ready; nothing runs on its own.".into(),
            suggestions: Vec::new(),
        }]
    } else {
        vec![
            CopilotMessage {
                id: 1,
                at: now - 120,
                from: CopilotFrom::Reviewer,
                item: Some(ItemRef {
                    kind: ItemKind::Scenario,
                    id: "refresh-under-steady-traffic".into(),
                }),
                text: "Why does memory grow?".into(),
                suggestions: Vec::new(),
            },
            CopilotMessage {
                id: 2,
                at: now - 100,
                from: CopilotFrom::Agent,
                item: Some(ItemRef {
                    kind: ItemKind::Scenario,
                    id: "refresh-under-steady-traffic".into(),
                }),
                text: "Memory grows for the whole run on this PR and stays flat on main. The new refresh queue keeps every waiter that timed out, so it never shrinks. The 12 \"token store busy\" errors come from the same queue.".into(),
                suggestions: vec![CopilotSuggestion {
                    kind: ItemKind::Scenario,
                    title: "Waiters that time out are dropped".into(),
                    why: "A caller that gives up must leave the refresh queue".into(),
                    function: None,
                }],
            },
        ]
    };
    CopilotView {
        messages,
        busy: false,
        failed: None,
    }
}

/// The cockpit of the demo review in one of the mockups' states: `HEAD_SHA`, every hash computed
/// from the item's own data.
pub fn demo_cockpit(now: i64, state: DemoCockpit) -> CockpitView {
    let mut view = CockpitView::new(HEAD_SHA);
    view.base = Some(DEMO_MAIN_AT.into());
    view.runner = Some(RunnerKind::Container);
    if state == DemoCockpit::Empty {
        return view;
    }
    let running = state == DemoCockpit::BenchRunning;
    view.scenarios = demo_scenarios(now);
    view.benches = demo_benches(now, running);
    view.hash = scenarios_hash(&view.scenarios);
    view.main = MainView {
        phase: MainPhase::Ready,
        base: Some(DEMO_MAIN_AT.into()),
        at: Some(DEMO_MAIN_AT.into()),
        plan: None,
        image: Some("clusia/rzorzal-clusia:4f2a91c".into()),
        first_build: false,
    };
    view.copilot = demo_copilot(now, running);
    if state == DemoCockpit::Load {
        view.loads = demo_loads(now);
    }
    if running {
        let item = ItemRef {
            kind: ItemKind::Bench,
            id: view.benches[0].slug.clone(),
        };
        view.activity = Some(CockpitActivity::Running {
            run: "demo-bench-run".into(),
            item,
            side: RunSide::Main,
            round: 3,
            rounds: 5,
            done_items: 0,
            total_items: 1,
        });
    }
    if state == DemoCockpit::Main {
        view.main.phase = MainPhase::NeedsSetup;
        view.main.first_build = true;
        view.main.plan = Some(demo_main_plan(false));
    }
    if state == DemoCockpit::Load {
        view.main.plan = Some(demo_main_plan(true));
    }
    view
}

#[cfg(test)]
mod tests {

    #[test]
    fn the_cockpit_demo_has_one_base_everywhere() {
        for state in [DemoCockpit::Empty, DemoCockpit::Scenario, DemoCockpit::Main] {
            let view = demo_cockpit(1_790_000_000, state);
            assert_eq!(view.base.as_deref(), Some(DEMO_MAIN_AT), "{state:?}");
            if state != DemoCockpit::Empty {
                assert_eq!(view.main.base.as_deref(), Some(DEMO_MAIN_AT), "{state:?}");
                assert_eq!(view.main.at.as_deref(), Some(DEMO_MAIN_AT), "{state:?}");
            }
        }
    }

    #[test]
    fn the_functions_mockup_is_the_mockups_data() {
        let view = demo_functions(1_790_000_000, DemoFunctions::Mockup);
        let names: Vec<&str> = view
            .functions
            .iter()
            .map(|f| f.qualified.as_str())
            .collect();
        assert_eq!(
            names,
            [
                "TokenStore::refresh",
                "TokenStore::exchange",
                "backoff_delay",
                "Config::token_path"
            ]
        );
        assert_eq!(view.unsupported, ["ui/badge.swift"]);
        let counts: Vec<usize> = view.functions.iter().map(|f| f.cases.len()).collect();
        assert_eq!(counts, [4, 3, 5, 2]);
        let refresh = &view.functions[0];
        assert_eq!(
            refresh.signature,
            "pub async fn refresh(&self, now: Instant) -> Result<Token, RefreshError>"
        );
        assert_eq!(refresh.state_label.as_deref(), Some("Store"));
        assert_eq!(
            refresh
                .params
                .iter()
                .map(|p| p.name.as_str())
                .collect::<Vec<_>>(),
            [
                "stored_token",
                "now",
                "endpoint_status",
                "endpoint_latency",
                "endpoint_body"
            ]
        );
        let a1 = &refresh.cases[0];
        assert_eq!(a1.name, "Endpoint fails, old token kept");
        assert_eq!(a1.values["endpoint_status"], "500");
        assert_eq!(a1.values["endpoint_body"], r#"{"error": "server_error"}"#);
        let r = a1.result.as_ref().unwrap();
        assert_eq!(
            (r.status, r.took_ms),
            (clusia_core::functions::CaseStatus::Failed, 210)
        );
        assert_eq!(r.returned.as_deref(), Some("Err(RefreshError::Http(500))"));
        assert_eq!(
            (
                r.state[0].name.as_str(),
                r.state[0].got.as_deref(),
                r.state[0].expected.as_deref()
            ),
            ("token", Some("\"\""), Some("\"old\""))
        );
        assert_eq!(
            r.output,
            "WARN refresh failed: 500\nstore cleared before retry"
        );
        let times: Vec<u64> = refresh.cases[1..]
            .iter()
            .map(|c| c.result.as_ref().unwrap().took_ms)
            .collect();
        assert_eq!(times, [10, 320, 1840]);
        assert!(view.functions[1].cases.iter().all(|c| c.result.is_none()));
        assert!(view.functions[2].cases.iter().all(|c| {
            c.result
                .as_ref()
                .is_some_and(|r| r.status == clusia_core::functions::CaseStatus::Passed)
        }));
        assert!(
            view.functions
                .iter()
                .all(|f| f.support == clusia_core::functions::Support::Ready)
        );
        assert!(
            view.functions
                .iter()
                .all(|f| clusia_core::functions::valid_slug(&f.slug))
        );
        assert!(
            view.activity.is_none()
                && !view.reading
                && view.note.is_none()
                && view.failed.is_none()
        );
        // Every result is current: the case's hash and the view's head.
        for f in &view.functions {
            for c in &f.cases {
                if let Some(r) = &c.result {
                    assert_eq!(
                        (r.hash.as_str(), r.head.as_str()),
                        (c.hash.as_str(), view.head.as_str())
                    );
                }
            }
        }
        assert_eq!(
            view.hash,
            clusia_core::functions::view_hash(&view.functions)
        );
    }

    #[test]
    fn the_other_functions_states_differ_where_the_scenes_need_them() {
        let running = demo_functions(1_790_000_000, DemoFunctions::Running);
        assert!(matches!(
            running.activity,
            Some(clusia_core::functions::FunctionsActivity::Running { total: 14, .. })
        ));
        let stale = demo_functions(1_790_000_000, DemoFunctions::Stale);
        assert!(matches!(
            stale.functions[3].support,
            clusia_core::functions::Support::Stale { .. }
        ));
        assert_eq!(stale.functions[3].qualified, "Config::token_path");
        let driver = demo_functions(1_790_000_000, DemoFunctions::Driver);
        assert!(
            driver.functions[0]
                .driver
                .as_deref()
                .is_some_and(|p| p.starts_with(".clusia/functions/"))
        );
        let code = demo_driver();
        assert_eq!(code.function, driver.functions[0].slug);
        assert_eq!(
            Some(code.path.as_str()),
            driver.functions[0].driver.as_deref()
        );
        assert!(code.text.contains("fn clusia_case()"));
        assert!(code.text.len() <= clusia_core::functions::DRIVER_MAX_BYTES);
    }
    use super::*;

    #[test]
    fn the_demo_system_holds_together() {
        use clusia_core::system::{ServiceState, SystemState, SystemSupport};
        let now = 1_790_000_000;
        for state in [
            DemoSystem::Idle,
            DemoSystem::Running,
            DemoSystem::Unhealthy,
            DemoSystem::Setup,
        ] {
            let v = demo_system(now, state);
            assert_eq!(v.head, HEAD_SHA);
            let text = format!("{v:?}");
            for owner in text.split("github.com/").skip(1) {
                assert!(owner.starts_with("rzorzal/") || owner.starts_with("acme/"));
            }
            assert!(!text.contains("http://") || text.contains("127.0.0.1"));
        }
        let idle = demo_system(now, DemoSystem::Idle);
        assert_eq!(idle.state, SystemState::NotStarted);
        assert!(idle.ports.iter().all(|p| p.host_port.is_none()));
        assert!(idle.endpoints.list.iter().all(|e| e.curl.is_none()));
        let running = demo_system(now, DemoSystem::Running);
        assert_eq!(running.running_since, Some(now - 150));
        assert_eq!(
            running
                .ports
                .iter()
                .map(|p| p.host_port)
                .collect::<Vec<_>>(),
            [Some(49152), Some(49153)]
        );
        assert!(
            running
                .endpoints
                .list
                .iter()
                .all(|e| e.curl.as_deref().is_some_and(|c| c.starts_with("curl ")))
        );
        let post = &running.endpoints.list[0];
        assert_eq!(post.id, "POST /oauth/token");
        assert_eq!(
            post.last.as_ref().map(|l| l.body.as_str()),
            Some(r#"{"access_token":"fake_at_91d0","expires_in":3600}"#)
        );
        let unhealthy = demo_system(now, DemoSystem::Unhealthy);
        assert_eq!(
            unhealthy.services[0].state,
            ServiceState::Exited { code: Some(1) }
        );
        let failure = unhealthy.failure.as_ref().unwrap();
        assert_eq!(failure.place, StepPlace::Host);
        assert_eq!(failure.exit_code, Some(1));
        assert_eq!(failure.process.as_deref(), Some("service:postgres"));
        assert_eq!(
            unhealthy.health.as_ref().and_then(|h| h.failing_since),
            Some(now - 60)
        );
        let setup = demo_system(now, DemoSystem::Setup);
        assert_eq!(setup.support, SystemSupport::NeedsApproval);
        assert_eq!(
            setup
                .endpoints
                .list
                .iter()
                .map(|e| e.id.as_str())
                .collect::<Vec<_>>(),
            [
                "POST /oauth/token",
                "GET /oauth/status",
                "DELETE /oauth/token/{id}"
            ]
        );
        let system = demo_tests(now, DemoTests::System);
        let plan = system.plan.as_ref().unwrap();
        let section = plan.system.as_ref().unwrap();
        assert!(section.approved && plan.ready);
        assert_eq!(section.steps[0].id, STEP_FORWARDER);
        assert_eq!(section.steps[0].state, StepState::Done);
        let setup = demo_tests(now, DemoTests::SystemSetup);
        let plan = setup.plan.as_ref().unwrap();
        let section = plan.system.as_ref().unwrap();
        assert!(!section.approved);
        assert_eq!(section.steps[0].state, StepState::Done);
        assert!(
            plan.steps
                .iter()
                .any(|s| s.id == STEP_STACK && s.state == StepState::Missing)
        );
        assert_eq!(section.endpoints.len(), 3);
        assert_eq!(demo_system_logs("start").lines.len(), 6);
        assert_eq!(
            demo_system_logs("service:postgres")
                .lines
                .last()
                .map(String::as_str),
            Some("postgres exited with code 1")
        );
        assert!(demo_system_logs("other").lines.is_empty());
    }
    use crate::testing::NOW;
    use clusia_core::checks::anchor_in_diff;

    #[test]
    fn the_demo_drawings_end_with_the_keywords_entry() {
        let versions = demo_diagrams(NOW, &demo_pr());
        let keys: Vec<&str> = versions[1]
            .entries
            .iter()
            .map(|e| e.plan.key.as_str())
            .collect();
        assert_eq!(keys.len(), 9);
        assert_eq!(keys.last(), Some(&"keywords"));
        assert_eq!(keys.iter().filter(|k| **k == "keywords").count(), 1);
        assert_eq!(
            versions[0].entries.len(),
            3,
            "a version from before has none"
        );
        assert!(versions[0].entries.iter().all(|e| e.plan.key != "keywords"));
        let last = versions[1].entries.last().unwrap();
        assert_eq!(last.plan.kind, DiagramKind::Keywords);
        assert_eq!(last.plan.title, "Where the words live");
        let EntryState::ReadyMap { map, .. } = &last.state else {
            panic!("a map: {:?}", last.state)
        };
        assert_eq!((map.plan.families.len(), map.plan.use_cases.len()), (4, 4));
        let info = versions[1].info();
        let entry = info.entries.last().unwrap();
        assert_eq!(entry.state, clusia_core::diagram::EntryStateName::Ready);
        assert_eq!(entry.count as usize, map.plan.families.len());
        assert_eq!(entry.places, map.total_places());
    }

    #[test]
    fn the_codex_demo_is_the_demo_with_codex_chosen() {
        use clusia_core::config::HarnessKind as Kind;
        let snap = demo_codex(1_700_000_000);
        assert_eq!(snap.config.harness.kind, Kind::Codex);
        assert_eq!(
            snap.config.harness.program.as_deref(),
            Some("/opt/homebrew/bin/codex")
        );
        assert_eq!(
            demo(1_700_000_000).config.harness.kind,
            Kind::ClaudeCode,
            "the plain demo stays on Claude Code"
        );
    }

    #[test]
    fn the_codex_probe_names_codex_and_its_login() {
        let p = demo_codex_probe();
        assert!(p.ok);
        assert_eq!(p.harness, "Codex");
        assert_eq!(p.version.as_deref(), Some("0.162.1"));
        assert_eq!(p.account.as_deref(), Some("Logged in using ChatGPT"));
        assert_eq!(p.signed_in, Some(true));
    }

    #[test]
    fn the_custom_demo_is_the_demo_with_a_custom_command_chosen() {
        use clusia_core::config::HarnessKind as Kind;
        let snap = demo_custom(1_700_000_000);
        assert_eq!(snap.config.harness.kind, Kind::Custom);
        assert_eq!(
            snap.config.harness.program.as_deref(),
            Some("/usr/local/bin/echo-harness")
        );
        assert_eq!(snap.config.harness.custom_name, "Echo");
        assert_eq!(snap.config.harness.display_name(), "Echo");
        assert_eq!(
            demo(1_700_000_000).config.harness.kind,
            Kind::ClaudeCode,
            "the plain demo stays on Claude Code"
        );
    }

    #[test]
    fn the_custom_probe_names_echo_and_has_no_account() {
        let p = demo_custom_probe();
        assert!(p.ok);
        assert_eq!(p.harness, "Echo");
        assert_eq!(p.version.as_deref(), Some("1.0"));
        assert_eq!(p.elapsed_ms, 200);
        assert_eq!((p.signed_in, p.account), (None, None));
    }

    #[test]
    fn the_other_request_has_no_rule_to_grant() {
        let r = demo_permission_other(1_000);
        assert_eq!(r.tool, "Other");
        assert_eq!(r.summary, "Remove the build cache");
        assert_eq!(r.prefix, None);
        assert!(r.reason.is_some());
        assert_eq!(r.deadline, 113_000);
    }

    #[test]
    fn first_run_can_find_both_harnesses() {
        let f = demo_first_run_both();
        assert!(f.harnesses.iter().all(|h| h.path.is_some()));
        assert_eq!(f.folders, demo_first_run().folders);
    }

    #[test]
    fn the_demo_permission_request_is_the_mockups() {
        let r = demo_permission_request(1_790_000_000_000);
        assert_eq!(r.pr, demo_pr());
        assert_eq!(r.tool, "Bash");
        assert_eq!(
            r.summary,
            "cargo test -p clusia-auth refresh_race -- --nocapture"
        );
        assert_eq!(
            r.reason.as_deref(),
            Some("To check that two refreshes at once don't exchange the token twice.")
        );
        assert_eq!(r.prefix.as_deref(), Some("cargo test"));
        assert!(r.sandbox);
        assert_eq!(r.deadline, 1_790_000_112_000, "1:52 left when it is asked");
        assert_eq!(r.detail, None, "a command has no diff");
        assert_eq!(demo_permission_rules(), ["Bash(cargo test:*)"]);
    }

    #[test]
    fn the_demo_agent_log_has_the_mockup_chat() {
        use clusia_protocol::{AgentLogEntry, PermissionOutcome};
        let turns = demo_agent_turns(1_790_000_000);
        assert_eq!(turns.len(), 2);
        let all = demo_agent_log(1_790_000_000);
        assert_eq!(all.len(), turns.iter().map(Vec::len).sum::<usize>());
        let (first, second) = (&turns[0], &turns[1]);
        assert!(first.iter().any(|e| matches!(
            e,
            AgentLogEntry::Permission { tool, summary, outcome: PermissionOutcome::Denied, .. }
                if tool == "Bash" && summary == "cargo test"
        )));
        assert!(
            first
                .iter()
                .any(|e| matches!(e, AgentLogEntry::Text { text, .. } if text.contains("Summary")))
        );
        assert!(matches!(
            &second[0],
            AgentLogEntry::User { text, .. } if text == "Is the new lock needed at all, or would re-checking the expiry be enough?"
        ));
        let tools: Vec<&str> = second
            .iter()
            .filter_map(|e| match e {
                AgentLogEntry::ToolUse { summary, .. } => Some(summary.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(
            tools,
            [
                "Read src/auth/store.rs and client/http.rs",
                "Searched for refresh_lock · 3 uses"
            ]
        );
        let suggestion = demo_suggestion();
        assert!(second.iter().any(
            |e| matches!(e, AgentLogEntry::Suggestion { suggestion: s, .. } if *s == suggestion)
        ));
        assert_eq!(demo_suggestions(), std::slice::from_ref(&suggestion));
        assert_eq!(suggestion.file, "src/auth/refresh.rs");
        assert_eq!(suggestion.line, Some(44));
        assert!(suggestion.id.starts_with("sug-") && suggestion.id.len() == 16);
        // Every turn ends the way the daemon's log does.
        for turn in &turns {
            assert!(matches!(turn.last(), Some(AgentLogEntry::Done { .. })));
        }
    }

    #[test]
    fn the_demo_suggestion_is_on_a_commentable_line() {
        let patch = demo_diff()
            .into_iter()
            .find(|f| f.path == demo_suggestion().file)
            .and_then(|f| f.patch)
            .expect("the file is in the demo diff");
        assert!(clusia_core::can_comment(&patch, Side::Right, 44));
    }

    #[test]
    fn the_demo_probe_is_a_good_answer() {
        let p = demo_probe();
        assert!(p.ok && p.error.is_none());
        assert_eq!(p.version.as_deref(), Some("2.1.294"));
        assert_eq!(p.elapsed_ms, 1800);
    }

    #[test]
    fn demo_uses_only_generic_data() {
        let s = demo(1_790_000_000);
        let owners = s
            .assigned
            .iter()
            .chain(&s.mine)
            .map(|p| &p.pr)
            .chain(s.reviews.iter().map(|r| &r.pr));
        for pr in owners {
            assert_eq!(pr.owner, "rzorzal");
        }
        for p in s.assigned.iter().chain(&s.mine) {
            assert!(["octo", "mona", "hubot", "rzorzal"].contains(&p.author.as_str()));
        }
        assert_eq!(s.activity.as_ref().unwrap().heatmap.len(), 182);
        assert!(s.lists_loaded);
        assert_eq!(s.config, Config::default());
    }

    #[test]
    fn demo_review_matches_the_mockup() {
        let (view, news) = demo_review(NOW);
        assert_eq!(view.review.pr, demo_pr());
        assert_eq!(view.pr.summary.title, "feat: auth refresh");
        assert_eq!(view.pr.summary.author, "octo");
        assert_eq!(
            (view.pr.head_ref.as_str(), view.pr.base_ref.as_str()),
            ("octo:auth-refresh", "main")
        );
        assert_eq!(
            (view.pr.additions, view.pr.deletions, view.pr.changed_files),
            (120, 34, 7)
        );
        let stats: Vec<(&str, u64, u64)> = view
            .files
            .iter()
            .map(|f| (f.path.as_str(), f.additions, f.deletions))
            .collect();
        assert_eq!(
            stats,
            [
                ("src/auth/refresh.rs", 9, 2),
                ("src/auth/store.rs", 41, 12),
                ("src/auth/mod.rs", 3, 1),
                ("src/client/http.rs", 28, 9),
                ("src/config.rs", 6, 0),
                ("tests/refresh.rs", 30, 0),
                ("CHANGELOG.md", 3, 10),
            ]
        );
        assert_eq!(view.checks.unwrap().label(), "passed");
        assert_eq!(view.role, Role::Reviewer);
        let conversation = view.conversation.as_ref().unwrap();
        let open: Vec<&ReviewThread> = conversation
            .review_threads
            .iter()
            .filter(|t| !t.is_resolved)
            .collect();
        assert_eq!(open.len(), 1);
        assert_eq!(
            (open[0].path.as_str(), open[0].line),
            ("src/auth/refresh.rs", Some(41))
        );
        assert_eq!(open[0].comments[0].author, "mona");
        assert_eq!(
            open[0].comments[0].body,
            "Why one minute? The CLI uses 30 seconds."
        );
        assert_eq!(
            conversation.review_threads.len()
                + conversation.comments.len()
                + conversation
                    .reviews
                    .iter()
                    .filter(|r| !r.body.is_empty())
                    .count(),
            5,
            "the Comments tab count of the mockup"
        );
        assert_eq!(
            conversation.reviews[0].body,
            "Looks good once the lock change lands."
        );
        let items: Vec<(String, u32, &ItemStatus)> = view
            .review
            .draft
            .items
            .iter()
            .map(|i| {
                let a = i.anchor.as_ref().unwrap();
                (a.path.clone(), a.line, &i.status)
            })
            .collect();
        assert_eq!(items.len(), 3);
        assert_eq!(
            (items[0].0.as_str(), items[0].1),
            ("src/auth/refresh.rs", 44)
        );
        assert!(matches!(
            items[1].2,
            ItemStatus::Moved { from_line: 81, .. }
        ));
        assert!(matches!(items[2].2, ItemStatus::Obsolete { .. }));
        assert_eq!(news.len(), 5);
        assert!(
            news.iter()
                .all(|n| n.at > view.review.last_seen_at.unwrap())
        );
    }

    #[test]
    fn demo_patches_agree_with_their_counts_and_anchors() {
        use clusia_core::can_comment;
        use clusia_view::diff::{RowKind, parse_patch};

        let (view, _) = demo_review(NOW);
        for f in &view.diff {
            let rows = parse_patch(f.patch.as_deref().unwrap());
            let count = |kind| rows.iter().filter(|r| r.kind == kind).count() as u64;
            assert_eq!(
                (count(RowKind::Added), count(RowKind::Removed)),
                (f.additions, f.deletions),
                "{}",
                f.path
            );
        }
        let patch = |path: &str| {
            view.diff
                .iter()
                .find(|f| f.path == path)
                .and_then(|f| f.patch.clone())
                .unwrap()
        };
        assert!(can_comment(&patch("src/auth/refresh.rs"), Side::Right, 44));
        assert!(can_comment(&patch("src/auth/refresh.rs"), Side::Right, 41));
        assert!(can_comment(&patch("src/auth/store.rs"), Side::Right, 88));
        assert!(can_comment(&patch("src/auth/mod.rs"), Side::Right, 3));
    }

    #[test]
    fn demo_gif_is_a_real_animated_gif() {
        use image::AnimationDecoder;
        let bytes = demo_gif_bytes("https://media.giphy.com/media/demo-party/giphy.gif");
        assert!(bytes.starts_with(b"GIF8"));
        let decoder = image::codecs::gif::GifDecoder::new(std::io::Cursor::new(bytes)).unwrap();
        let frames = decoder.into_frames().collect_frames().unwrap();
        assert_eq!(frames.len(), 6);
        assert_eq!(frames[0].buffer().dimensions(), (120, 90));
        assert_ne!(
            demo_gif_bytes("https://media.giphy.com/media/demo-thumbs/giphy.gif"),
            demo_gif_bytes("https://media.giphy.com/media/demo-party/giphy.gif"),
            "each GIF has its own color"
        );
    }

    #[test]
    fn demo_media_only_serves_giphy() {
        let (kind, bytes) =
            demo_media("https://media.giphy.com/media/demo-clap/giphy.gif").unwrap();
        assert_eq!(kind, MediaKind::Gif);
        assert!(!bytes.is_empty());
        assert!(demo_media("https://example.org/pic.png").is_none());
        assert!(demo_media("http://media.giphy.com/media/a/giphy.gif").is_none());
    }

    #[test]
    fn demo_gif_search_filters_by_title() {
        let titles = |q: &str, offset| -> Vec<String> {
            demo_gif_page(q, offset)
                .items
                .into_iter()
                .map(|i| i.title)
                .collect()
        };
        assert_eq!(titles("", 0).len(), 6, "trending");
        assert_eq!(titles(" TURTLE ", 0), ["party turtle"]);
        assert!(titles("nothing like it", 0).is_empty());
        assert!(titles("", 24).is_empty(), "only the first page has results");
        let item = &demo_gif_page("ship", 0).items[0];
        assert_eq!(
            item.preview_url,
            "https://media.giphy.com/media/demo-ship/100w.gif"
        );
        assert_eq!(
            item.url,
            "https://media.giphy.com/media/demo-ship/giphy.gif"
        );
    }

    #[test]
    fn demo_comments_show_rich_text() {
        let comments = demo_review(NOW).0.conversation.unwrap().comments;
        let bodies: Vec<&str> = comments.iter().map(|c| c.body.as_str()).collect();
        assert!(bodies[0].contains("**refresh works**") && bodies[0].contains("```rust"));
        assert!(bodies[0].contains(":white_check_mark:"));
        assert!(bodies[1].contains(":tada:") && bodies[1].contains("🐢"));
        assert!(bodies[1].contains("![party](https://media.giphy.com/media/demo-party/giphy.gif)"));
        assert!(bodies[1].contains("[auth guide](https://github.com/rzorzal/clusia/pull/98)"));
    }

    #[test]
    fn demo_first_run_matches_the_mockup() {
        let f = demo_first_run();
        assert!(matches!(&f.github, GithubLogin::SignedIn { login, .. } if login == "rzorzal"));
        let chips: Vec<(&str, bool, u32)> = f
            .folders
            .iter()
            .map(|d| (d.path.as_str(), d.exists, d.repos))
            .collect();
        assert_eq!(
            chips,
            [
                ("~/Repos", true, 12),
                ("~/Projects", true, 3),
                ("~/src", true, 0),
                ("~/code", false, 0)
            ]
        );
        assert_eq!(f.harnesses.len(), 2, "the daemon reports both kinds");
        assert_eq!(f.harnesses[0].kind, HarnessKind::ClaudeCode);
        assert!(f.harnesses[0].path.is_some() && f.harnesses[1].path.is_none());
    }

    #[test]
    fn demo_checks_match_the_mockups() {
        let (results, states) = demo_checks(NOW);
        let security = results
            .iter()
            .find(|r| r.kind == CheckKind::Security)
            .expect("a security result");
        let titles: Vec<&str> = security.findings.iter().map(|f| f.title.as_str()).collect();
        assert_eq!(
            titles,
            [
                "Refresh token written to the debug log",
                "No limit on refresh retries",
                "Token file created with default permissions",
            ]
        );
        assert_eq!(security.files, 7);
        let audit = results
            .iter()
            .find(|r| r.kind == CheckKind::Audit)
            .expect("an audit result");
        assert_eq!(
            audit.areas,
            [
                "correctness",
                "concurrency",
                "error-handling",
                "performance",
                "tests",
                "docs"
            ]
        );
        let per_area = |area: &str| audit.findings.iter().filter(|f| f.area == area).count();
        assert_eq!(
            [
                per_area("correctness"),
                per_area("concurrency"),
                per_area("error-handling"),
                per_area("performance"),
                per_area("tests"),
                per_area("docs"),
            ],
            [1, 1, 0, 0, 1, 0]
        );
        assert_eq!(
            audit
                .passes
                .iter()
                .filter(|p| p.area == "concurrency")
                .count(),
            2
        );
        assert_eq!(states.len(), 2);
        assert!(matches!(
            demo_checks_tell(&demo_pr(), NOW, &demo_review(NOW).0.review.draft),
            Tell::Checks(ChecksTell::Loaded { .. })
        ));
    }

    #[test]
    fn the_demo_drawings_are_two_versions_of_the_mockup_diagrams() {
        let versions = demo_diagrams(NOW, &demo_pr());
        assert_eq!(
            versions.iter().map(|v| v.number).collect::<Vec<_>>(),
            [1, 2]
        );
        assert_eq!(versions[1].commit, HEAD_SHA);
        assert_ne!(versions[0].commit, HEAD_SHA);
        let keys = |v: &DiagramVersion| -> Vec<String> {
            v.entries.iter().map(|e| e.plan.key.clone()).collect()
        };
        assert_eq!(
            keys(&versions[1]),
            [
                "flow", "deps", "sequence", "er", "usecase", "dataflow", "states", "classes",
                "keywords"
            ]
        );
        assert_eq!(keys(&versions[0]), ["flow", "sequence", "classes"]);
        let kinds: Vec<DiagramKind> = versions[1].entries.iter().map(|e| e.plan.kind).collect();
        assert_eq!(kinds[..8], DiagramKind::ALL);
        assert_eq!(kinds[8], DiagramKind::Keywords);
        assert!(versions.iter().all(|v| v.harness == "Claude Code"));
    }

    #[test]
    fn the_demo_drawings_hold_together() {
        let files: Vec<String> = demo_diff().into_iter().map(|f| f.path).collect();
        for version in demo_diagrams(NOW, &demo_pr()) {
            for entry in version.entries.iter().filter(|e| e.plan.key != "keywords") {
                let EntryState::Ready { spec, .. } = &entry.state else {
                    panic!("every demo entry is ready");
                };
                let ids: Vec<&str> = spec.nodes.iter().map(|n| n.id.as_str()).collect();
                let mut unique = ids.clone();
                unique.sort_unstable();
                unique.dedup();
                assert_eq!(unique.len(), ids.len(), "{}: unique node ids", spec.key);
                for e in &spec.edges {
                    assert!(
                        ids.contains(&e.from.as_str()) && ids.contains(&e.to.as_str()),
                        "{}: edge {}>{}",
                        spec.key,
                        e.from,
                        e.to
                    );
                }
                for m in &spec.messages {
                    assert!(ids.contains(&m.from.as_str()) && ids.contains(&m.to.as_str()));
                }
                for g in &spec.groups {
                    assert!(g.members.iter().all(|m| ids.contains(&m.as_str())));
                }
                for a in spec.nodes.iter().filter_map(|n| n.anchor.as_ref()) {
                    assert!(
                        files.contains(&a.path),
                        "{} is a file of the demo diff",
                        a.path
                    );
                    assert!(0 < a.start_line && a.start_line <= a.end_line);
                }
                assert_eq!(
                    spec.messages.is_empty(),
                    spec.kind != DiagramKind::Sequence,
                    "{}: only a sequence has messages",
                    spec.key
                );
            }
        }
    }

    #[test]
    fn version_two_marks_what_changed_against_version_one() {
        let versions = demo_diagrams(NOW, &demo_pr());
        let spec = |v: usize, key: &str| match &versions[v].entry(key).unwrap().state {
            EntryState::Ready { spec, .. } => spec.clone(),
            _ => panic!("ready"),
        };
        let flow = spec(1, "flow");
        let history = |id: &str| flow.nodes.iter().find(|n| n.id == id).unwrap().history;
        assert_eq!(history("lock"), Some(History::Added));
        assert_eq!(history("refresh"), Some(History::Changed));
        assert_eq!(history("http"), Some(History::Same));
        assert!(
            flow.edges
                .iter()
                .any(|e| e.history == Some(History::Removed)),
            "a removed arrow stays in the spec"
        );
        let before = spec(0, "flow");
        assert!(
            before
                .nodes
                .iter()
                .all(|n| n.id != "lock" && n.history.is_none())
        );
        assert_eq!(before.nodes.len(), flow.nodes.len() - 1);
        assert_eq!(spec(1, "sequence").messages.len(), 8);
        assert_eq!(spec(0, "sequence").messages.len(), 6);
        let deps = spec(1, "deps");
        assert!(
            deps.nodes.iter().all(|n| n.history.is_none()),
            "new in version 2"
        );
    }

    #[test]
    fn the_diagrams_tell_lists_both_versions_and_holds_the_latest() {
        let Tell::Diagrams(DiagramsTell::Loaded {
            versions,
            latest,
            state,
            head,
            stale,
            ..
        }) = demo_diagrams_tell(&demo_pr(), NOW)
        else {
            panic!("a loaded tell");
        };
        assert_eq!(versions.len(), 2);
        assert_eq!(latest.map(|v| v.number), Some(2));
        assert_eq!(
            (state, head.as_str(), stale),
            (DiagramsState::Idle, HEAD_SHA, false)
        );
    }

    #[test]
    fn the_draft_marks_the_findings_it_holds_as_accepted() {
        let (view, _) = demo_review(NOW);
        let (results, _) = demo_checks(NOW);
        let medium = results[0].findings[1].clone();
        let mut draft = view.review.draft.clone();
        assert!(demo_accepted(&results, &draft).is_empty());
        draft
            .add_as(
                Origin::Security,
                DraftKind::LineComment,
                Some(Anchor {
                    commit: HEAD_SHA.into(),
                    path: medium.file.clone(),
                    line: medium.line.unwrap(),
                    start_line: None,
                    side: Side::Right,
                }),
                None,
                &medium.comment,
                NOW,
            )
            .unwrap();
        assert_eq!(demo_accepted(&results, &draft), [medium.id.as_str()]);
        let Tell::Checks(ChecksTell::Loaded { accepted, .. }) =
            demo_checks_tell(&demo_pr(), NOW, &draft)
        else {
            panic!("a loaded tell");
        };
        assert_eq!(accepted, [medium.id]);
    }

    #[test]
    fn demo_findings_sit_on_lines_of_the_demo_diff() {
        let (view, _) = demo_review(NOW);
        let (results, _) = demo_checks(NOW);
        for f in results.iter().flat_map(|r| &r.findings) {
            let line = f.line.expect("demo findings name one line");
            assert!(f.anchored, "{} is anchored", f.title);
            assert!(
                anchor_in_diff(&view.diff, &f.file, line, line),
                "{} points into the diff",
                f.title
            );
            assert_eq!(
                f.id,
                clusia_core::checks::finding_id(&f.area, &f.file, Some(line), &f.title)
            );
        }
    }

    #[test]
    fn the_demo_round_has_one_proposal_per_row_kind() {
        use clusia_core::revalidation::{Decision, RoundState, RowKind, pending, row_kind};
        let (draft, round) = demo_revalidation(NOW);
        let ids: Vec<&str> = draft.items.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, ["i1", "i2", "i3", "i4", "i5"]);
        assert_eq!(draft.next_id, 5);
        assert_eq!(round.state, RoundState::Done);
        assert_eq!((round.asked, round.unreadable), (5, 0));
        assert_eq!((round.sp1_moved, round.sp1_obsolete), (1, 1));
        assert_eq!(round.commits.len(), 2);
        assert_eq!(round.to_head, HEAD_SHA);
        assert_ne!(round.from_head, round.to_head);
        let kinds: Vec<RowKind> = round
            .proposals
            .iter()
            .map(|p| {
                let item = draft.items.iter().find(|i| i.id == p.item).unwrap();
                row_kind(p, item)
            })
            .collect();
        assert_eq!(
            kinds,
            [
                RowKind::Kept,
                RowKind::Moved,
                RowKind::Obsolete,
                RowKind::NewWording,
                RowKind::NotChecked,
            ]
        );
        assert!(
            round
                .proposals
                .iter()
                .all(|p| p.decision == Decision::Pending)
        );
        assert_eq!(pending(&round, &draft), 3);
        for p in &round.proposals {
            let item = draft.items.iter().find(|i| i.id == p.item).unwrap();
            assert_eq!(p.fingerprint, clusia_core::revalidation::fingerprint(item));
            assert_eq!(p.before, round.before[&p.item], "{}", p.item);
        }
    }

    #[test]
    fn the_demo_round_changes_nothing_in_the_draft_and_sits_on_the_diff() {
        let (view, _) = demo_review(NOW);
        let (draft, round) = demo_revalidation(NOW);
        assert_eq!(
            draft.items[..3],
            view.review.draft.items[..],
            "the first three items are the demo draft's"
        );
        for item in &draft.items {
            if let (Some(a), true) = (&item.anchor, item.status == ItemStatus::Ok) {
                assert!(
                    anchor_in_diff(&view.diff, &a.path, a.line, a.line),
                    "{} points into the diff",
                    item.id
                );
            }
        }
        // Put it back needs the old line to be commentable at the new head.
        let back = round.before["i2"].as_ref().expect("i2 had an anchor");
        assert_eq!((back.path.as_str(), back.line), ("src/auth/store.rs", 81));
        assert!(anchor_in_diff(&view.diff, &back.path, back.line, back.line));
        let moved = round
            .proposals
            .iter()
            .find(|p| p.item == "i2")
            .expect("i2 has a proposal");
        let clusia_core::revalidation::Verdict::Moved { anchor, reason } = &moved.verdict else {
            panic!("i2 is the moved row")
        };
        assert_eq!(
            (anchor.path.as_str(), anchor.line),
            ("src/auth/store.rs", 88)
        );
        assert!(anchor_in_diff(
            &view.diff,
            &anchor.path,
            anchor.line,
            anchor.line
        ));
        assert!(!reason.is_empty());
    }

    #[test]
    fn the_demo_story_is_the_one_the_mockups_show() {
        let s = demo_story(NOW);
        let ids = |v: &StoryVersion| -> Vec<String> {
            v.spec
                .as_ref()
                .expect("a spec")
                .steps
                .iter()
                .map(|x| x.id.clone())
                .collect()
        };
        assert_eq!(
            ids(&s.first),
            [
                "refresh-early",
                "one-at-a-time",
                "safer-saves",
                "race-tests",
                "mechanical"
            ]
        );
        assert_eq!(
            ids(&s.second),
            [
                "refresh-early",
                "one-at-a-time",
                "safer-saves",
                "retry-limit",
                "race-tests",
                "mechanical"
            ]
        );
        let spec = s.second.spec.as_ref().unwrap();
        let hist = |id: &str| spec.steps.iter().find(|x| x.id == id).unwrap().history;
        assert_eq!(hist("retry-limit"), Some(StepHistory::Added));
        assert_eq!(hist("one-at-a-time"), Some(StepHistory::Changed));
        assert_eq!(hist("safer-saves"), Some(StepHistory::Same));
        assert!(
            spec.steps
                .iter()
                .find(|x| x.id == "one-at-a-time")
                .unwrap()
                .since_previous
                .is_some()
        );
        assert_eq!(spec.removed.len(), 1);
        assert_eq!(spec.removed[0].title, "Retry forever on 5xx");
        assert!(
            s.first
                .spec
                .as_ref()
                .unwrap()
                .steps
                .iter()
                .all(|x| x.history.is_none())
        );
        assert!(spec.steps.last().unwrap().mechanical);
        assert_eq!((s.first.number, s.second.number), (1, 2));
        assert_eq!(s.second.commit, HEAD_SHA);
        assert_eq!(s.head, HEAD_SHA);
        assert_eq!(s.read, ["refresh-early"]);
        let names: Vec<&str> = s.static_steps.iter().map(|x| x.title.as_str()).collect();
        assert_eq!(
            names,
            [
                "HttpClient::exchange",
                "TokenStore::save",
                "TokenStore::new",
                "TokenStore::refresh",
                "tests::refresh_race",
                "Other files"
            ]
        );
        assert!(s.static_steps.last().unwrap().other);
        assert!(
            s.static_steps.iter().all(|x| !x.explanation.is_empty()),
            "every static step carries its explanation"
        );
        assert_eq!(
            s.static_steps[0].explanation,
            "Changed body · called by TokenStore::refresh · comes first because nothing it calls changed"
        );
        assert_eq!(s.static_steps[5].explanation, "95 lines changed");
    }

    /// The head-side `(start, end)` of every hunk header of `patch`.
    fn hunk_ranges(patch: &str) -> Vec<(u32, u32)> {
        patch
            .lines()
            .filter(|l| l.starts_with("@@"))
            .map(|l| {
                let plus = l.split('+').nth(1).expect("a new range");
                let range = plus.split_whitespace().next().expect("a range");
                let (start, len) = range.split_once(',').unwrap_or((range, "1"));
                let start: u32 = start.parse().expect("a start");
                (
                    start,
                    start + len.parse::<u32>().expect("a length").max(1) - 1,
                )
            })
            .collect()
    }

    #[test]
    fn every_hunk_of_the_demo_diff_is_in_a_step_of_every_story() {
        let s = demo_story(NOW);
        let reach = |steps: Vec<&HunkRef>| {
            for file in demo_diff() {
                for (a, b) in hunk_ranges(file.patch.as_deref().unwrap()) {
                    assert!(
                        steps
                            .iter()
                            .any(|h| h.path == file.path && h.start_line <= b && a <= h.end_line),
                        "{} {a}-{b} is in no step",
                        file.path
                    );
                }
            }
        };
        for v in [&s.first, &s.second] {
            reach(
                v.spec
                    .as_ref()
                    .unwrap()
                    .steps
                    .iter()
                    .flat_map(|x| &x.hunks)
                    .collect(),
            );
        }
        reach(s.static_steps.iter().flat_map(|x| &x.hunks).collect());
    }

    #[test]
    fn the_demo_story_tell_lists_both_versions_with_the_second_whole() {
        let Tell::Story(StoryTell::Loaded {
            versions,
            latest,
            state,
            read,
            head,
            ..
        }) = demo_story_tell(&demo_pr(), NOW)
        else {
            panic!("a loaded story");
        };
        assert_eq!(
            versions.iter().map(|v| v.number).collect::<Vec<_>>(),
            [1, 2]
        );
        assert_eq!(latest.expect("latest").number, 2);
        assert_eq!(
            (state, read, head),
            (
                StoryState::Idle,
                vec!["refresh-early".to_string()],
                HEAD_SHA.to_string()
            )
        );
        assert_eq!(demo_story_version(NOW, 1).map(|v| v.number), Some(1));
        assert!(demo_story_version(NOW, 3).is_none());
    }

    fn find_function<'a>(index: &'a CallIndex, path: &str, name: &str) -> &'a Function {
        index
            .functions
            .iter()
            .find(|f| f.path == path && f.name == name)
            .unwrap_or_else(|| panic!("{path} {name}"))
    }

    #[test]
    fn the_demo_index_puts_the_functions_on_the_lines_the_patches_name() {
        let index = demo_calls();
        assert!(
            !index.cut && index.skipped.is_empty(),
            "{:?}",
            index.skipped
        );
        assert_eq!(index.commit, HEAD_SHA);
        let refresh = find_function(&index, "src/auth/refresh.rs", "refresh");
        assert_eq!((refresh.start_line, refresh.end_line), (38, 48));
        let token = find_function(&index, "src/auth/store.rs", "token");
        assert_eq!(token.start_line, 21);
        let save = find_function(&index, "src/auth/store.rs", "save");
        assert!(
            save.start_line <= 88 && 88 <= save.end_line,
            "the draft comment's line"
        );
        let exchange = find_function(&index, "src/client/http.rs", "exchange");
        assert_eq!(exchange.start_line, 18);
        assert_eq!(demo_calls().functions, index.functions, "deterministic");
    }

    #[test]
    fn the_demo_changes_are_the_ones_the_calls_mockup_lists() {
        let index = demo_calls();
        let changed = demo_changed(&index);
        let kinds: Vec<(String, ChangeKind)> = changed
            .iter()
            .map(|c| {
                let f = index
                    .functions
                    .iter()
                    .find(|f| f.id == c.id)
                    .expect("indexed");
                (f.name.clone(), c.kind)
            })
            .collect();
        assert_eq!(
            kinds,
            [
                ("refresh".to_string(), ChangeKind::Changed),
                ("new".to_string(), ChangeKind::Signature),
                ("save".to_string(), ChangeKind::Moved),
                ("exchange".to_string(), ChangeKind::Changed),
                ("refresh_race".to_string(), ChangeKind::New),
            ]
        );
    }

    #[test]
    fn the_demo_graph_runs_the_real_subgraph_around_refresh() {
        use clusia_calls::NodeKind;
        let index = demo_calls();
        let Tell::Calls(CallsTell::Graph {
            request,
            graph,
            index: state,
            unsupported,
            ..
        }) = demo_calls_graph(None, 3, &[])
        else {
            panic!("a graph");
        };
        let graph = graph.expect("a graph");
        assert_eq!(request.depth, 3);
        assert_eq!(graph.depth, 3);
        let refresh = find_function(&index, "src/auth/refresh.rs", "refresh");
        assert_eq!(graph.center, refresh.id.0);
        let name_of = |key: &str| {
            index
                .functions
                .iter()
                .find(|f| f.id.0 == key)
                .map(|f| f.name.as_str())
                .unwrap_or("")
        };
        let at = |level: i8| -> Vec<&str> {
            graph
                .nodes
                .iter()
                .filter(|n| n.level == level)
                .map(|n| name_of(&n.key))
                .collect()
        };
        assert!(at(-1).contains(&"token"), "{:?}", at(-1));
        assert!(
            at(1).contains(&"exchange") && at(1).contains(&"save"),
            "{:?}",
            at(1)
        );
        assert!(
            graph.nodes.iter().any(|n| n.level <= -2) && graph.nodes.iter().any(|n| n.level >= 2),
            "callers and callees go past the first level"
        );
        assert!(
            graph.nodes.iter().any(|n| n.kind == NodeKind::Untouched),
            "untouched code is in the graph"
        );
        assert!(graph.changed >= 3);
        assert!(matches!(state, CallsIndexState::Ready { cut: false, .. }));
        assert!(unsupported.is_empty());
    }

    #[test]
    fn the_demo_graph_follows_the_centre_depth_and_expansion() {
        let index = demo_calls();
        let token = find_function(&index, "src/auth/store.rs", "token")
            .id
            .0
            .clone();
        let Tell::Calls(CallsTell::Graph { request, graph, .. }) =
            demo_calls_graph(Some(&token), 1, &[-1])
        else {
            panic!("a graph");
        };
        assert_eq!(request.center.as_deref(), Some(token.as_str()));
        assert_eq!(request.expand, [-1]);
        let graph = graph.expect("a graph");
        assert_eq!(graph.center, token);
        assert!(graph.nodes.iter().all(|n| n.level.abs() <= 1));
    }

    #[test]
    fn the_demo_finds_functions_by_a_substring_changed_ones_first() {
        let hits = demo_find("TOKEN");
        assert!(!hits.is_empty() && hits.len() <= 20);
        assert!(
            hits.iter()
                .all(|h| h.qualified.to_lowercase().contains("token"))
        );
        let first_unchanged = hits.iter().position(|h| !h.changed).unwrap_or(hits.len());
        assert!(
            hits[first_unchanged..].iter().all(|h| !h.changed),
            "changed first"
        );
        assert!(hits.iter().any(|h| h.changed));
        assert!(demo_find("no such function").is_empty());
    }

    #[test]
    fn the_empty_demo_search_lists_every_change_but_a_removal_by_place() {
        let index = demo_calls();
        let hits = demo_find("");
        let ids: Vec<&str> = hits.iter().map(|h| h.id.as_str()).collect();
        let mut want: Vec<&Function> = demo_changed(&index)
            .iter()
            .filter(|c| c.kind != ChangeKind::Removed)
            .map(|c| {
                index
                    .functions
                    .iter()
                    .find(|f| f.id == c.id)
                    .expect("indexed")
            })
            .collect();
        want.sort_by(|a, b| (&a.path, a.start_line).cmp(&(&b.path, b.start_line)));
        let want: Vec<&str> = want.iter().map(|f| f.id.0.as_str()).collect();
        assert_eq!(ids, want);
        assert!(hits.iter().all(|h| h.changed && h.kind.is_some()));
    }

    #[test]
    fn the_demo_reads_a_functions_code_and_tints_the_lines_the_patch_adds() {
        let code = demo_function_code("src/auth/refresh.rs#TokenStore::refresh#38");
        assert_eq!(code.path, "src/auth/refresh.rs");
        assert_eq!(code.commit, HEAD_SHA);
        assert_eq!(code.unavailable, None);
        assert_eq!(code.start_line, 38);
        assert!(code.lines.iter().any(|l| l.number == 44 && l.changed));
        assert!(code.lines.iter().any(|l| l.number == 38 && !l.changed));
        let gone = demo_function_code("nowhere.rs#nothing#1");
        assert!(gone.unavailable.is_some() && gone.lines.is_empty());
    }

    const ALL_TESTS_STATES: [DemoTests; 12] = [
        DemoTests::Empty,
        DemoTests::Generating,
        DemoTests::Auto,
        DemoTests::Running,
        DemoTests::Failed,
        DemoTests::Refused,
        DemoTests::Stale,
        DemoTests::Proposal,
        DemoTests::Setup,
        DemoTests::SetupFailed,
        DemoTests::Functions,
        DemoTests::Config,
    ];

    #[test]
    fn every_demo_tests_view_is_of_the_demo_head() {
        for state in ALL_TESTS_STATES {
            assert_eq!(demo_tests(NOW, state).head, HEAD_SHA, "{state:?}");
        }
    }

    #[test]
    fn the_auto_view_is_the_mockups_done_run() {
        let view = demo_tests(NOW, DemoTests::Auto);
        assert_eq!(view.phase, TestsPhase::Ready);
        assert_eq!(view.listed, Some(412));
        assert_eq!(view.near.len(), 38);
        let run = &view.runs[0];
        assert_eq!(run.head, view.head, "the run is of the view's head");
        assert_eq!(run.scope, TestScope::NearChange);
        assert_eq!(
            run.totals,
            Totals {
                passed: 37,
                failed: 1,
                skipped: 0
            }
        );
        assert_eq!((run.duration_ms, run.exit_code), (48_200, Some(101)));
        assert_eq!(run.outcome, RunOutcome::Failed);
        assert_eq!(NOW - run.started_at, 240, "four minutes ago");
        assert_eq!(run.results.len(), 38);
        let failed: Vec<&str> = run
            .results
            .iter()
            .filter(|r| r.status == TestStatus::Failed)
            .map(|r| r.name.as_str())
            .collect();
        assert_eq!(failed, ["store::refresh::failed_exchange_keeps_old_token"]);
        assert!(
            view.near
                .iter()
                .all(|n| run.results.iter().any(|r| r.name == n.name)),
            "every near test has a result"
        );
        let checks: Vec<(&str, Option<&str>)> = view
            .github_checks
            .iter()
            .map(|c| (c.name.as_str(), c.conclusion.as_deref()))
            .collect();
        assert_eq!(
            checks,
            [
                ("build", Some("success")),
                ("clippy", Some("success")),
                ("test (macOS)", Some("success")),
                ("test (linux)", Some("success")),
            ]
        );
        let recipe = view.recipe.as_ref().unwrap();
        assert!(!recipe.by_hand);
        assert_eq!(recipe.runner, RunnerChoice::Auto);
        assert!(
            recipe.one.is_some(),
            "the ▶ per row needs a one-test command"
        );
        assert!(
            recipe.services.is_empty(),
            "the card says services: none needed"
        );
        assert_eq!(
            recipe.env.get("API_KEY").map(String::as_str),
            Some("fake_k3y_9a1")
        );
        assert!(view.plan.as_ref().unwrap().ready);
    }

    #[test]
    fn the_failure_names_a_place_in_the_demo_diff() {
        let view = demo_tests(NOW, DemoTests::Auto);
        let failure = &view.runs[0].results[0];
        assert_eq!(failure.file.as_deref(), Some("src/auth/refresh.rs"));
        assert_eq!(
            crate::screens::review::tests_tab::failure_place(failure),
            Some(("src/auth/refresh.rs".to_string(), Some(44)))
        );
        // The line is on the new side of the demo patch, so the comment goes to the diff.
        let (review, _) = demo_review(NOW);
        let patch = review
            .diff
            .iter()
            .find(|f| f.path == "src/auth/refresh.rs")
            .and_then(|f| f.patch.as_deref())
            .expect("the demo diff has the file");
        assert!(
            clusia_core::can_comment(patch, clusia_core::Side::Right, 44),
            "line 44 of src/auth/refresh.rs is in the demo patch"
        );
    }

    #[test]
    fn each_state_has_what_its_scene_draws() {
        let phase = |s| demo_tests(NOW, s).phase;
        assert_eq!(phase(DemoTests::Empty), TestsPhase::NotGenerated);
        assert_eq!(
            phase(DemoTests::Generating),
            TestsPhase::Generating {
                activity: Some(ACTIVITY_WRITING.into())
            }
        );
        assert_eq!(
            phase(DemoTests::Running),
            TestsPhase::Running {
                run: "run-4".into()
            }
        );
        assert!(matches!(
            phase(DemoTests::Failed),
            TestsPhase::Failed { .. }
        ));

        let refused = demo_tests(NOW, DemoTests::Refused);
        let blocked = refused.plan.as_ref().and_then(|p| p.blocked.clone());
        assert!(blocked.is_some_and(|b| b.contains(".clusia")));

        let stale = demo_tests(NOW, DemoTests::Stale);
        assert_eq!(stale.phase, TestsPhase::Ready);
        assert_ne!(stale.runs[0].head, stale.head, "a run of another head");

        let proposal = demo_tests(NOW, DemoTests::Proposal);
        assert!(proposal.recipe.as_ref().unwrap().by_hand);
        assert!(
            proposal
                .proposal
                .as_ref()
                .is_some_and(|p| !p.text.is_empty())
        );

        for same in [DemoTests::Functions, DemoTests::Config] {
            assert_eq!(
                demo_tests(NOW, same),
                demo_tests(NOW, DemoTests::Auto),
                "{same:?}"
            );
        }
    }

    #[test]
    fn the_setup_view_has_the_mockups_four_steps_and_a_host_stack() {
        let view = demo_tests(NOW, DemoTests::Setup);
        assert_eq!(view.phase, TestsPhase::NeedsSetup);
        let plan = view.plan.as_ref().unwrap();
        assert!(plan.blocked.is_none() && !plan.ready && !plan.commands_approved);
        let ids: Vec<&str> = plan.steps.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, [STEP_IMAGE, "work:0", STEP_SERVICES, STEP_STACK]);
        assert!(
            plan.steps
                .iter()
                .all(|s| s.state == StepState::Missing && !s.approved)
        );
        let stack = plan.steps.last().unwrap();
        assert_eq!(stack.place, StepPlace::Host);
        assert!(!stack.network);
        assert!(
            plan.steps[..3]
                .iter()
                .all(|s| s.place == StepPlace::Container && s.network)
        );
        let keys: Vec<&str> = plan.commands.iter().map(|c| c.key.as_str()).collect();
        assert_eq!(keys, ["all", "one", "list"]);
        assert_eq!(plan.recipe_hash, view.recipe.as_ref().unwrap().hash);
        assert_eq!(view.recipe.as_ref().unwrap().services, ["postgres"]);
        let existing = &view.env.as_ref().unwrap().existing;
        assert_eq!(existing.reviewer_services, ["postgres"]);
    }

    #[test]
    fn the_live_run_has_twelve_results_and_a_short_tail() {
        let results = demo_live_results();
        assert_eq!(results.len(), 12);
        assert!(results.iter().all(|r| r.status == TestStatus::Passed));
        let tail = demo_live_tail();
        assert!(tail.len() < clusia_core::tests::TAIL_MAX);
        assert!(tail.contains("store::cases::case_12"));
    }

    #[test]
    fn the_engine_and_disk_are_the_config_mockups() {
        let info = demo_test_engine();
        let engine = info.engine.as_ref().unwrap();
        assert_eq!((engine.kind, engine.running), (EngineKind::Colima, true));
        assert_eq!(
            engine.endpoint,
            "unix:///Users/octo/.colima/default/docker.sock"
        );
        assert_eq!((info.sandbox_ok, info.cores), (true, 10));

        let disk = demo_test_disk();
        let sum = |kinds: &[DiskKind]| -> u64 {
            disk.items
                .iter()
                .filter(|i| kinds.contains(&i.kind))
                .map(|i| i.bytes)
                .sum()
        };
        assert_eq!(
            disk.items
                .iter()
                .filter(|i| i.kind == DiskKind::Image)
                .count(),
            3
        );
        assert_eq!(sum(&[DiskKind::Image]), 4_100_000_000);
        assert_eq!(sum(&[DiskKind::Volume, DiskKind::Cache]), 2_300_000_000);
        assert_eq!(sum(&[DiskKind::WorktreeDir]), 800_000_000);
        assert_eq!(disk.total_bytes, 7_200_000_000);
        assert_eq!(
            crate::screens::review::tests_tab::size_label(disk.total_bytes),
            "7.2 GB"
        );
    }

    #[test]
    fn the_demo_tests_data_names_only_demo_owners() {
        let mut text = String::new();
        let mut images: Vec<String> = Vec::new();
        for state in ALL_TESTS_STATES {
            let view = demo_tests(NOW, state);
            if let Some(env) = &view.env {
                images.extend(env.existing.images.iter().cloned());
            }
            text.push_str(&serde_json::to_string(&view).unwrap());
        }
        let disk = demo_test_disk();
        for item in &disk.items {
            assert!(
                item.repo
                    .as_deref()
                    .is_none_or(|r| r.starts_with("rzorzal/")),
                "{item:?}"
            );
            if item.kind == DiskKind::Image {
                images.push(item.name.clone());
            }
        }
        text.push_str(&serde_json::to_string(&disk).unwrap());
        assert!(!images.is_empty());
        for image in &images {
            assert!(image.starts_with("clusia/rzorzal-"), "{image}");
        }
        assert!(!text.contains("github.com/") && !text.contains("https://"));
        assert!(text.contains("rzorzal/"));
    }

    #[test]
    fn the_demo_cockpit_holds_together() {
        use clusia_core::cockpit::{
            CockpitActivity, MainPhase, RunSide, approval_hash, scenario_hash, scenarios_hash,
            verdict_line,
        };
        for state in [
            DemoCockpit::Empty,
            DemoCockpit::Scenario,
            DemoCockpit::BenchRunning,
            DemoCockpit::Approve,
            DemoCockpit::Main,
        ] {
            let v = demo_cockpit(NOW, state);
            assert_eq!(v.head, HEAD_SHA);
            assert_eq!(v.hash, scenarios_hash(&v.scenarios), "{state:?}");
            for s in &v.scenarios {
                assert_eq!(
                    s.hash,
                    scenario_hash(
                        &s.input_hash,
                        s.approval == clusia_core::cockpit::ScenarioApproval::Approved,
                        s.rounds,
                        s.timeout_secs,
                        &s.support
                    ),
                    "{}",
                    s.slug
                );
            }
        }
        let v = demo_cockpit(NOW, DemoCockpit::Scenario);
        let c = v.scenarios[1].comparison.as_ref().expect("comparison");
        assert_eq!(verdict_line(&c.verdict), "Worse than main: memory");
        assert_eq!(c.line, "Worse than main: memory");
        let script = demo_scenario_script();
        assert_eq!(script.approval_hash, v.scenarios[2].approval_hash);
        assert_eq!(
            script.approval_hash,
            approval_hash(
                v.scenarios[2].command.as_deref().expect("command"),
                &script.files.clone().into_iter().collect()
            )
        );
        for s in &v.scenarios {
            assert!(demo_cockpit_script(&s.slug).is_some(), "{}", s.slug);
        }
        assert!(demo_cockpit_script("nope").is_none());
        let main = demo_cockpit(NOW, DemoCockpit::Main);
        assert!(main.main.first_build);
        assert!(matches!(main.main.phase, MainPhase::NeedsSetup));
        assert!(
            main.main
                .plan
                .as_ref()
                .expect("plan")
                .recipe_hash
                .starts_with("9c2e41a")
        );
        let running = demo_cockpit(NOW, DemoCockpit::BenchRunning);
        match running.activity {
            Some(CockpitActivity::Running {
                ref item,
                side,
                round,
                rounds,
                ..
            }) => {
                assert_eq!((side, round, rounds), (RunSide::Main, 3, 5));
                assert_eq!(item.id, running.benches[0].slug);
            }
            ref other => panic!("{other:?}"),
        }
        let all = format!("{v:?}{running:?}{main:?}");
        assert!(!all.contains("github.com/") && !all.contains("https://"));
        // The demo review is rzorzal's: its image is named after the repository.
        assert!(all.contains("clusia/rzorzal-clusia:"));
        // The image tag is Clúsia's own naming, not a repository.
        let text = all.replace("clusia/rzorzal-clusia:", "image:");
        for token in text.split(|c: char| !(c.is_ascii_alphanumeric() || "/-_.".contains(c))) {
            let repo_shaped = token.matches('/').count() == 1
                && !token.contains('.')
                && token.split('/').all(|part| {
                    part.chars()
                        .next()
                        .is_some_and(|c| c.is_ascii_alphanumeric())
                });
            if repo_shaped {
                assert!(
                    token.starts_with("rzorzal/") || token.starts_with("acme/"),
                    "{token}"
                );
            }
        }
    }
}
