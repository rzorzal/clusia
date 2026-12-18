//! What the user did, for the heatmap and stats (spec §7, §4.1 `activity.jsonl`).

use serde::{Deserialize, Serialize};

use crate::PrRef;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActivityKind {
    ReviewOpened,
    ItemAdded,
    ReviewSaved,
    ReviewPublished,
    ReviewDiscarded,
    ReviewOutdated,
    ReviewRevalidated,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Activity {
    pub ts: i64,
    pub kind: ActivityKind,
    pub pr: PrRef,
    /// Which client caused it (`clusia`, `clusia-app`, …); empty for daemon-initiated events.
    #[serde(default)]
    pub client: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// Short human detail, e.g. `2 moved, 1 obsolete`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DayCount {
    /// Local date, `YYYY-MM-DD`.
    pub date: String,
    /// Reviews submitted that day: every one on GitHub when [`ActivitySummary::history`] is
    /// set, else only those published with Clúsia.
    pub count: u32,
    /// How many of `count` were published with Clúsia.
    #[serde(default)]
    pub via_clusia: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActivitySummary {
    /// Oldest first, one entry per day, zero-filled.
    pub heatmap: Vec<DayCount>,
    /// Reviews published with Clúsia in the last 7 days.
    pub published_this_week: u32,
    /// Reviews published with Clúsia, ever.
    pub published_total: u32,
    /// Mean time from first opening a PR to publishing its review, from Clúsia's own log.
    pub avg_review_secs: Option<u64>,
    /// Every review the user submitted, wherever, once GitHub's history has been fetched.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub history: Option<HistoryStats>,
}

/// Counts over the user's whole review history on GitHub, Clúsia's share included.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryStats {
    /// Reviews submitted in the last 7 days.
    pub this_week: u32,
    pub this_week_via_clusia: u32,
    /// Reviews submitted over the heatmap's window.
    pub total: u32,
    pub total_via_clusia: u32,
    /// When GitHub was last asked.
    pub fetched_unix: i64,
}

/// One review the user submitted on GitHub, as kept in `review_history.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubmittedReview {
    /// GraphQL node id (`PRR_…`).
    pub id: String,
    /// `https://HOST/OWNER/REPO/pull/N#pullrequestreview-ID`.
    pub url: String,
    pub pr: PrRef,
    /// `APPROVED`, `CHANGES_REQUESTED`, `COMMENTED`, …
    #[serde(default)]
    pub state: String,
    pub submitted_unix: i64,
}

/// The cache of the user's submitted reviews (`review_history.json`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewHistory {
    /// The GitHub host the reviews came from; another host's cache is not used.
    pub host: String,
    pub fetched_unix: i64,
    /// The start of the window that was fetched.
    pub from_unix: i64,
    pub reviews: Vec<SubmittedReview>,
}

/// The number GitHub gives a review in its URL (`…#pullrequestreview-123`), which is what
/// ties a review on GitHub to the one Clúsia published.
pub fn review_number(url: &str) -> Option<u64> {
    let (_, tail) = url.rsplit_once("pullrequestreview-")?;
    let digits: String = tail.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn review_number_from_its_url() {
        assert_eq!(
            review_number("https://github.com/acme/widgets/pull/7#pullrequestreview-123"),
            Some(123)
        );
        assert_eq!(
            review_number("https://ghe.example/acme/widgets/pull/7#pullrequestreview-9?x=1"),
            Some(9)
        );
        assert_eq!(
            review_number("https://github.com/acme/widgets/pull/7"),
            None
        );
        assert_eq!(review_number("pullrequestreview-"), None);
    }

    #[test]
    fn a_summary_without_history_keeps_its_old_shape() {
        let s = ActivitySummary {
            heatmap: vec![DayCount {
                date: "2026-10-01".into(),
                count: 1,
                via_clusia: 1,
            }],
            ..ActivitySummary::default()
        };
        let json = serde_json::to_value(&s).unwrap();
        assert!(json.get("history").is_none());
        let old: ActivitySummary = serde_json::from_str(
            r#"{"heatmap":[{"date":"2026-10-01","count":2}],"published_this_week":0,"published_total":0,"avg_review_secs":null}"#,
        )
        .unwrap();
        assert_eq!((old.heatmap[0].via_clusia, old.history), (0, None));
    }

    #[test]
    fn activity_wire_format_and_defaults() {
        let a = Activity {
            ts: 5,
            kind: ActivityKind::ReviewPublished,
            pr: "acme/widgets#7".parse().unwrap(),
            client: "clusia".into(),
            url: Some("https://github.com/acme/widgets/pull/7#pullrequestreview-1".into()),
            note: None,
        };
        assert_eq!(
            serde_json::to_string(&a).unwrap(),
            r#"{"ts":5,"kind":"review_published","pr":"acme/widgets#7","client":"clusia","url":"https://github.com/acme/widgets/pull/7#pullrequestreview-1"}"#
        );
        let old: Activity =
            serde_json::from_str(r#"{"ts":1,"kind":"item_added","pr":"acme/widgets#7"}"#).unwrap();
        assert_eq!((old.client.as_str(), old.url, old.note), ("", None, None));
    }
}
