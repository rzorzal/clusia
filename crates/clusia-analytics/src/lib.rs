//! Activity heatmap and review statistics. Pure functions over `activity.jsonl` entries.

use std::collections::HashMap;

use clusia_core::time::{day_number, format_day};
use clusia_core::{
    Activity, ActivityKind, ActivitySummary, DayCount, HistoryStats, PrRef, SubmittedReview,
    review_number,
};

/// About six months, filling the tray's full width (spec §7.3, user decision 2026-10-03).
pub const HEATMAP_WEEKS: u32 = 26;

/// One review on the heatmap: when it was submitted and whether Clúsia published it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Submitted {
    ts: i64,
    via_clusia: bool,
}

/// Whether the GitHub review `g` is the one Clúsia published as `published`: the review
/// number in their URLs, else the same URL, else (for a publish that kept no URL) the same
/// pull request within ten minutes.
fn is_same_review(published: &Activity, g: &SubmittedReview) -> bool {
    match published.url.as_deref() {
        Some(url) => match (review_number(url), review_number(&g.url)) {
            (Some(a), Some(b)) => a == b,
            _ => url == g.url,
        },
        None => published.pr == g.pr && (published.ts - g.submitted_unix).abs() <= 600,
    }
}

/// Every review to count: GitHub's history when there is one, each marked when Clúsia published
/// it, plus what Clúsia published that the history lacks (newer than the last fetch, or in a
/// repository GitHub leaves out). Without a history, only what Clúsia published.
fn submitted(activities: &[Activity], history: Option<&[SubmittedReview]>) -> Vec<Submitted> {
    let published = activities
        .iter()
        .filter(|a| a.kind == ActivityKind::ReviewPublished);
    let Some(history) = history else {
        return published
            .map(|a| Submitted {
                ts: a.ts,
                via_clusia: true,
            })
            .collect();
    };
    let mut claimed = vec![false; history.len()];
    let mut out = Vec::with_capacity(history.len());
    for a in published {
        match (0..history.len()).find(|&i| !claimed[i] && is_same_review(a, &history[i])) {
            Some(i) => claimed[i] = true,
            None => out.push(Submitted {
                ts: a.ts,
                via_clusia: true,
            }),
        }
    }
    out.extend(
        history
            .iter()
            .zip(claimed)
            .map(|(g, via_clusia)| Submitted {
                ts: g.submitted_unix,
                via_clusia,
            }),
    );
    out
}

fn days(reviews: &[Submitted], now: i64, offset_secs: i64, weeks: u32) -> Vec<DayCount> {
    let today = day_number(now, offset_secs);
    let first = today - i64::from(weeks) * 7 + 1;
    let mut counts: HashMap<i64, (u32, u32)> = HashMap::new();
    for r in reviews {
        let day = day_number(r.ts, offset_secs);
        if (first..=today).contains(&day) {
            let c = counts.entry(day).or_default();
            c.0 += 1;
            c.1 += u32::from(r.via_clusia);
        }
    }
    (first..=today)
        .map(|day| {
            let (count, via_clusia) = counts.get(&day).copied().unwrap_or_default();
            DayCount {
                date: format_day(day),
                count,
                via_clusia,
            }
        })
        .collect()
}

/// Reviews Clúsia published, per local day.
pub fn heatmap(activities: &[Activity], now: i64, offset_secs: i64, weeks: u32) -> Vec<DayCount> {
    days(&submitted(activities, None), now, offset_secs, weeks)
}

/// The heatmap and stats. With `history` (the user's reviews on GitHub, fetched at
/// `fetched_unix`), the heatmap counts every review and marks Clúsia's share; the average
/// time to review always comes from Clúsia's own log.
pub fn summary(
    activities: &[Activity],
    history: Option<(&[SubmittedReview], i64)>,
    now: i64,
    offset_secs: i64,
) -> ActivitySummary {
    let today = day_number(now, offset_secs);
    let mut first_open: HashMap<&PrRef, i64> = HashMap::new();
    let mut durations: Vec<u64> = Vec::new();
    let (mut total, mut this_week) = (0u32, 0u32);
    let mut ordered: Vec<&Activity> = activities.iter().collect();
    ordered.sort_by_key(|a| a.ts);
    for a in ordered {
        match a.kind {
            ActivityKind::ReviewOpened => {
                first_open.entry(&a.pr).or_insert(a.ts);
            }
            ActivityKind::ReviewPublished => {
                total += 1;
                if today - day_number(a.ts, offset_secs) < 7 {
                    this_week += 1;
                }
                if let Some(opened) = first_open.remove(&a.pr)
                    && a.ts >= opened
                {
                    durations.push((a.ts - opened) as u64);
                }
            }
            _ => {}
        }
    }
    let avg_review_secs =
        (!durations.is_empty()).then(|| durations.iter().sum::<u64>() / durations.len() as u64);
    let heatmap = days(
        &submitted(activities, history.map(|(h, _)| h)),
        now,
        offset_secs,
        HEATMAP_WEEKS,
    );
    let history = history.map(|(_, fetched_unix)| {
        let sum = |from: usize| {
            heatmap[from..]
                .iter()
                .fold((0, 0), |(n, c), d| (n + d.count, c + d.via_clusia))
        };
        let (week, week_via) = sum(heatmap.len().saturating_sub(7));
        let (all, all_via) = sum(0);
        HistoryStats {
            this_week: week,
            this_week_via_clusia: week_via,
            total: all,
            total_via_clusia: all_via,
            fetched_unix,
        }
    });
    ActivitySummary {
        heatmap,
        published_this_week: this_week,
        published_total: total,
        avg_review_secs,
        history,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: i64 = 86_400;
    // 2000-01-10T12:00:00Z
    const NOW: i64 = 946_684_800 + 9 * DAY + 12 * 3600;

    fn act(ts: i64, kind: ActivityKind, pr: &str) -> Activity {
        Activity {
            ts,
            kind,
            pr: pr.parse().unwrap(),
            client: String::new(),
            url: None,
            note: None,
        }
    }

    #[test]
    fn heatmap_counts_published_per_local_day() {
        let acts = vec![
            act(NOW, ActivityKind::ReviewPublished, "a/b#1"),
            act(NOW - 3600, ActivityKind::ReviewPublished, "a/b#2"),
            act(NOW - DAY, ActivityKind::ReviewPublished, "a/b#3"),
            act(NOW - DAY, ActivityKind::ItemAdded, "a/b#3"),
            act(NOW - 30 * DAY, ActivityKind::ReviewPublished, "a/b#4"),
        ];
        let map = heatmap(&acts, NOW, 0, 2);
        assert_eq!(map.len(), 14);
        assert_eq!(
            map.last().unwrap(),
            &DayCount {
                date: "2000-01-10".into(),
                count: 2,
                via_clusia: 2,
            }
        );
        assert_eq!(
            map[12],
            DayCount {
                date: "2000-01-09".into(),
                count: 1,
                via_clusia: 1,
            }
        );
        assert_eq!(map[0].date, "1999-12-28");
        assert_eq!(
            map.iter().map(|d| d.count).sum::<u32>(),
            3,
            "old events fall outside the window"
        );
    }

    #[test]
    fn heatmap_uses_the_local_offset() {
        let acts = vec![act(NOW - 13 * 3600, ActivityKind::ReviewPublished, "a/b#1")]; // 2000-01-09T23:00Z
        let utc = heatmap(&acts, NOW, 0, 1);
        assert_eq!(
            utc.iter().find(|d| d.count == 1).unwrap().date,
            "2000-01-09"
        );
        let tokyo = heatmap(&acts, NOW, 9 * 3600, 1);
        assert_eq!(
            tokyo.iter().find(|d| d.count == 1).unwrap().date,
            "2000-01-10"
        );
    }

    #[test]
    fn summary_stats() {
        let acts = vec![
            act(NOW - 10 * DAY, ActivityKind::ReviewOpened, "a/b#1"),
            act(NOW - 10 * DAY + 600, ActivityKind::ReviewPublished, "a/b#1"),
            act(NOW - 2 * DAY, ActivityKind::ReviewOpened, "a/b#2"),
            act(NOW - DAY, ActivityKind::ReviewOpened, "a/b#2"),
            act(NOW - 2 * DAY + 1800, ActivityKind::ReviewPublished, "a/b#2"),
            act(NOW, ActivityKind::ReviewPublished, "a/b#9"),
        ];
        let s = summary(&acts, None, NOW, 0);
        assert_eq!(s.heatmap.len(), (HEATMAP_WEEKS * 7) as usize);
        assert_eq!(s.published_total, 3);
        assert_eq!(s.published_this_week, 2);
        assert_eq!(s.avg_review_secs, Some((600 + 1800) / 2));
        assert_eq!(summary(&[], None, NOW, 0).avg_review_secs, None);
    }

    fn published(ts: i64, pr: &str, url: Option<&str>) -> Activity {
        Activity {
            url: url.map(str::to_string),
            ..act(ts, ActivityKind::ReviewPublished, pr)
        }
    }

    fn on_github(n: u64, ts: i64, pr: &str) -> SubmittedReview {
        let pr: PrRef = pr.parse().unwrap();
        SubmittedReview {
            id: format!("PRR_{n}"),
            url: format!(
                "https://github.com/{}/{}/pull/{}#pullrequestreview-{n}",
                pr.owner, pr.repo, pr.number
            ),
            pr,
            state: "COMMENTED".into(),
            submitted_unix: ts,
        }
    }

    #[test]
    fn history_counts_every_review_and_marks_clusias() {
        let acts = vec![
            // Matched by review number, though the host spelling differs.
            published(
                NOW - 60,
                "a/b#1",
                Some("https://GITHUB.com/a/b/pull/1#pullrequestreview-11"),
            ),
            // No URL kept: matched by pull request and time.
            published(NOW - DAY + 30, "a/b#2", None),
            // Published after the last fetch: not on GitHub's list yet, still counted.
            published(
                NOW,
                "a/b#3",
                Some("https://github.com/a/b/pull/3#pullrequestreview-33"),
            ),
            act(NOW - 3 * DAY, ActivityKind::ReviewOpened, "a/b#1"),
        ];
        let history = vec![
            on_github(11, NOW - 60, "a/b#1"),
            on_github(22, NOW - DAY, "a/b#2"),
            on_github(44, NOW - 3600, "a/b#4"),
            on_github(55, NOW - 10 * DAY, "a/b#5"),
            on_github(66, NOW - 400 * DAY, "a/b#6"),
        ];
        let s = summary(&acts, Some((&history, NOW - 120)), NOW, 0);
        let today = s.heatmap.last().unwrap();
        assert_eq!((today.count, today.via_clusia), (3, 2), "#1, #3 and #4");
        let yesterday = &s.heatmap[s.heatmap.len() - 2];
        assert_eq!((yesterday.count, yesterday.via_clusia), (1, 1));
        assert_eq!(
            s.history,
            Some(HistoryStats {
                this_week: 4,
                this_week_via_clusia: 3,
                total: 5,
                total_via_clusia: 3,
                fetched_unix: NOW - 120,
            }),
            "the review older than the window is left out"
        );
        assert_eq!((s.published_this_week, s.published_total), (3, 3));
        assert_eq!(s.avg_review_secs, Some(3 * DAY as u64 - 60));
    }

    #[test]
    fn a_github_review_matches_one_publish_at_most() {
        let acts = vec![
            published(NOW - 10, "a/b#1", None),
            published(NOW - 20, "a/b#1", None),
        ];
        let history = vec![on_github(1, NOW - 15, "a/b#1")];
        let s = summary(&acts, Some((&history, NOW)), NOW, 0);
        let today = s.heatmap.last().unwrap();
        assert_eq!((today.count, today.via_clusia), (2, 2));
    }

    #[test]
    fn without_history_every_count_is_clusias() {
        let acts = vec![published(NOW, "a/b#1", None)];
        let s = summary(&acts, None, NOW, 0);
        let today = s.heatmap.last().unwrap();
        assert_eq!((today.count, today.via_clusia), (1, 1));
        assert_eq!(s.history, None);
    }
}
