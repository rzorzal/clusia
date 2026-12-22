//! What the reviewer's own agent spent: the turns, tokens and cost of each turn as its harness
//! reported them, the totals per review and per week, and the words the window, the tray and
//! the CLI all show for them. A number the harness did not report is "not reported", never zero,
//! and no price is ever guessed.

use serde::{Deserialize, Serialize};

use crate::config::HarnessKind;
use crate::time::{day_number, format_day};
use crate::{CheckKind, PrRef};

/// Who runs a turn of the agent: the review chat, one of the two checks, the revalidation, the
/// drawing of diagrams, the writing of the Story, the recipe or the cases of the tests, or the
/// scenarios, the benchmark or the QA copilot of the cockpit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TurnOrigin {
    #[default]
    Chat,
    Security,
    Audit,
    Revalidation,
    Diagrams,
    Story,
    Recipe,
    Cases,
    Scenarios,
    Bench,
    Copilot,
    /// The endpoints turn of the system.
    System,
    /// The load tests turn of the cockpit.
    Load,
}

impl TurnOrigin {
    pub fn is_chat(&self) -> bool {
        *self == TurnOrigin::Chat
    }

    /// Whether this turn writes a batch of material from the review (diagrams, scenarios, a
    /// benchmark, the test recipe, function cases), the turns Faster generation runs at low
    /// effort. A turn that answers the reviewer or judges the change keeps the agent's default.
    pub fn is_bulk_generation(self) -> bool {
        match self {
            TurnOrigin::Diagrams
            | TurnOrigin::Scenarios
            | TurnOrigin::Bench
            | TurnOrigin::Recipe
            | TurnOrigin::Cases => true,
            TurnOrigin::Chat
            | TurnOrigin::Security
            | TurnOrigin::Audit
            | TurnOrigin::Revalidation
            | TurnOrigin::Story
            | TurnOrigin::Copilot
            | TurnOrigin::System
            | TurnOrigin::Load => false,
        }
    }

    /// What a list of turns calls the work this turn did.
    pub fn label(self) -> &'static str {
        match self {
            TurnOrigin::Chat => "Chat",
            TurnOrigin::Security => "Security check",
            TurnOrigin::Audit => "Audit check",
            TurnOrigin::Revalidation => "Revalidation",
            TurnOrigin::Diagrams => "Diagrams",
            TurnOrigin::Story => "Story",
            TurnOrigin::Recipe => "Test recipe",
            TurnOrigin::Cases => "Test cases",
            TurnOrigin::Scenarios => "Test scenarios",
            TurnOrigin::Bench => "Benchmark",
            TurnOrigin::Copilot => "QA copilot",
            TurnOrigin::System => "System endpoints",
            TurnOrigin::Load => "Load tests",
        }
    }
}

impl From<CheckKind> for TurnOrigin {
    fn from(kind: CheckKind) -> Self {
        match kind {
            CheckKind::Security => TurnOrigin::Security,
            CheckKind::Audit => TurnOrigin::Audit,
        }
    }
}

/// The tokens of one turn, or of many added up. Input is split the way Claude Code reports it:
/// `input` is what was read fresh, `cache_read` what came from the prompt cache and
/// `cache_write` what was written to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TokenCounts {
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
}

impl TokenCounts {
    /// Every input token, fresh or cached.
    pub fn all_input(&self) -> u64 {
        self.input
            .saturating_add(self.cache_read)
            .saturating_add(self.cache_write)
    }

    /// Every token, in and out.
    pub fn total(&self) -> u64 {
        self.all_input().saturating_add(self.output)
    }

    pub fn add(&mut self, other: &TokenCounts) {
        self.input = self.input.saturating_add(other.input);
        self.output = self.output.saturating_add(other.output);
        self.cache_read = self.cache_read.saturating_add(other.cache_read);
        self.cache_write = self.cache_write.saturating_add(other.cache_write);
    }
}

/// What a harness reported about one turn. `None` is a number it did not report.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct TurnUsage {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tokens: Option<TokenCounts>,
    /// In US dollars, as the harness computed it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_usd: Option<f64>,
}

/// One turn of the agent, as `usage.jsonl` keeps it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UsageRecord {
    /// Unix seconds when the turn ended.
    pub at: i64,
    pub pr: PrRef,
    /// The turn id, unique in the review.
    pub turn: u64,
    #[serde(default)]
    pub origin: TurnOrigin,
    #[serde(default)]
    pub agent: HarnessKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tokens: Option<TokenCounts>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_usd: Option<f64>,
}

impl UsageRecord {
    /// One line for this turn: `Security check · 12.4k in · 2.1k out · $0.12`.
    pub fn line(&self) -> String {
        let mut parts = vec![self.origin.label().to_string()];
        match self.tokens {
            Some(tokens) => parts.extend(token_parts(&tokens)),
            None => parts.push("tokens not reported".to_string()),
        }
        match self.cost_usd {
            Some(cost) => parts.push(format_cost(cost)),
            None => parts.push("cost not reported".to_string()),
        }
        parts.join(" · ")
    }
}

/// Turns added up. Tokens and cost add up only over the turns that reported them, and say how
/// many those were.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UsageTotals {
    pub turns: u32,
    /// How many of the turns reported their tokens.
    pub tokens_reported: u32,
    pub tokens: TokenCounts,
    /// How many of the turns reported their cost.
    pub cost_reported: u32,
    pub cost_usd: f64,
}

impl UsageTotals {
    pub fn add(&mut self, record: &UsageRecord) {
        self.turns += 1;
        if let Some(tokens) = &record.tokens {
            self.tokens_reported += 1;
            self.tokens.add(tokens);
        }
        if let Some(cost) = record.cost_usd {
            self.cost_reported += 1;
            self.cost_usd += cost;
        }
    }

    pub fn of<'a>(records: impl IntoIterator<Item = &'a UsageRecord>) -> Self {
        let mut totals = Self::default();
        for record in records {
            totals.add(record);
        }
        totals
    }

    /// `4 turns · 120.5k in (96k cached) · 8.2k out · $1.24`. A part only some turns reported
    /// says for how many.
    pub fn line(&self) -> String {
        if self.turns == 0 {
            return "No agent turns".to_string();
        }
        let mut parts = vec![turns(self.turns)];
        if self.tokens_reported == 0 {
            parts.push("tokens not reported".to_string());
        } else {
            let mut said = token_parts(&self.tokens).join(" · ");
            said.push_str(&self.partly(self.tokens_reported));
            parts.push(said);
        }
        if self.cost_reported == 0 {
            parts.push("cost not reported".to_string());
        } else {
            parts.push(format!(
                "{}{}",
                format_cost(self.cost_usd),
                self.partly(self.cost_reported)
            ));
        }
        parts.join(" · ")
    }

    /// The short form for a single line: `14 turns · 1.2M tokens · $3.10`.
    pub fn short(&self) -> String {
        if self.turns == 0 {
            return "No agent turns".to_string();
        }
        let mut parts = vec![turns(self.turns)];
        if self.tokens_reported > 0 {
            parts.push(format!("{} tokens", compact(self.tokens.total())));
        }
        if self.cost_reported > 0 {
            parts.push(format_cost(self.cost_usd));
        }
        if self.tokens_reported == 0 && self.cost_reported == 0 {
            parts.push("usage not reported".to_string());
        }
        parts.join(" · ")
    }

    /// The line a review shows: `This review: 5 turns · 120k tokens · $0.80`; none before the
    /// review's first turn.
    pub fn review_line(&self) -> Option<String> {
        (self.turns > 0).then(|| format!("This review: {}", self.short()))
    }

    fn partly(&self, reported: u32) -> String {
        if reported < self.turns {
            format!(" (for {reported} of {} turns)", self.turns)
        } else {
            String::new()
        }
    }
}

/// One review's turns, newest first, and their totals.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReviewUsage {
    pub pr: PrRef,
    pub totals: UsageTotals,
    pub turns: Vec<UsageRecord>,
}

/// What the meter shows: the week two ways and, when asked for, one review.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UsageSummary {
    /// The last seven days, up to now.
    pub last_7_days: UsageTotals,
    /// Since Monday 00:00, local time.
    pub this_week: UsageTotals,
    pub review: Option<ReviewUsage>,
}

impl UsageSummary {
    /// The tray's line: `This week: 14 turns · 1.2M tokens · $3.10`.
    pub fn tray_line(&self) -> String {
        if self.this_week.turns == 0 {
            return "No agent turns this week".to_string();
        }
        format!("Agent this week: {}", self.this_week.short())
    }
}

/// The meter for `records` at `now` (Unix seconds), in a zone `offset_secs` east of UTC; with
/// `pr`, that review's turns too.
pub fn summarize(
    records: &[UsageRecord],
    pr: Option<&PrRef>,
    now: i64,
    offset_secs: i64,
) -> UsageSummary {
    let seven_days_ago = now - 7 * 86_400;
    let week_start = week_start(now, offset_secs);
    let review = pr.map(|pr| {
        let mut turns: Vec<UsageRecord> = records.iter().filter(|r| &r.pr == pr).cloned().collect();
        turns.sort_by(|a, b| b.at.cmp(&a.at).then(b.turn.cmp(&a.turn)));
        ReviewUsage {
            pr: pr.clone(),
            totals: UsageTotals::of(&turns),
            turns,
        }
    });
    UsageSummary {
        last_7_days: UsageTotals::of(
            records
                .iter()
                .filter(|r| r.at > seven_days_ago && r.at <= now),
        ),
        this_week: UsageTotals::of(records.iter().filter(|r| r.at >= week_start && r.at <= now)),
        review,
    }
}

/// Monday 00:00 of the local week that holds `now`, in Unix seconds.
pub fn week_start(now: i64, offset_secs: i64) -> i64 {
    let day = day_number(now, offset_secs);
    // 1970-01-01 was a Thursday: three days after a Monday.
    let monday = day - (day + 3).rem_euclid(7);
    monday * 86_400 - offset_secs
}

/// `2026-12-21 14:03` for `at` (Unix seconds) in a zone `offset_secs` east of UTC.
pub fn format_when(at: i64, offset_secs: i64) -> String {
    let local = at + offset_secs;
    let minutes = local.rem_euclid(86_400) / 60;
    format!(
        "{} {:02}:{:02}",
        format_day(day_number(at, offset_secs)),
        minutes / 60,
        minutes % 60
    )
}

/// `950`, `12.4k`, `1.2M`.
pub fn compact(n: u64) -> String {
    match n {
        0..1_000 => n.to_string(),
        1_000..1_000_000 => trim_point(n as f64 / 1_000.0, "k"),
        _ => trim_point(n as f64 / 1_000_000.0, "M"),
    }
}

fn trim_point(value: f64, unit: &str) -> String {
    let shown = format!("{value:.1}");
    let shown = shown.strip_suffix(".0").unwrap_or(&shown);
    format!("{shown}{unit}")
}

/// `$0.42`; a cost under a cent that is not zero is `<$0.01`.
pub fn format_cost(usd: f64) -> String {
    if usd > 0.0 && usd < 0.005 {
        "<$0.01".to_string()
    } else {
        format!("${usd:.2}")
    }
}

fn turns(n: u32) -> String {
    if n == 1 {
        "1 turn".to_string()
    } else {
        format!("{n} turns")
    }
}

fn token_parts(tokens: &TokenCounts) -> Vec<String> {
    let input = if tokens.cache_read > 0 {
        format!(
            "{} in ({} cached)",
            compact(tokens.all_input()),
            compact(tokens.cache_read)
        )
    } else {
        format!("{} in", compact(tokens.all_input()))
    };
    vec![input, format!("{} out", compact(tokens.output))]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pr(n: u64) -> PrRef {
        format!("acme/widgets#{n}").parse().unwrap()
    }

    fn record(at: i64, pr_n: u64, tokens: Option<TokenCounts>, cost: Option<f64>) -> UsageRecord {
        UsageRecord {
            at,
            pr: pr(pr_n),
            turn: at as u64,
            origin: TurnOrigin::Chat,
            agent: HarnessKind::ClaudeCode,
            tokens,
            cost_usd: cost,
        }
    }

    fn tokens(input: u64, output: u64) -> TokenCounts {
        TokenCounts {
            input,
            output,
            ..TokenCounts::default()
        }
    }

    // 2026-12-16 is a Wednesday; noon UTC.
    const WEDNESDAY_NOON: i64 = 1_797_422_400;

    #[test]
    fn the_week_starts_on_monday_at_local_midnight() {
        assert_eq!(
            week_start(WEDNESDAY_NOON, 0),
            WEDNESDAY_NOON - 2 * 86_400 - 12 * 3_600
        );
        // Three hours west of UTC, Monday midnight is three hours later in UTC.
        assert_eq!(
            week_start(WEDNESDAY_NOON, -3 * 3_600),
            WEDNESDAY_NOON - 2 * 86_400 - 12 * 3_600 + 3 * 3_600
        );
    }

    #[test]
    fn the_week_counts_the_last_seven_days_and_the_calendar_week_apart() {
        let now = WEDNESDAY_NOON;
        let records = vec![
            record(now - 3_600, 7, Some(tokens(1_000, 200)), Some(0.10)),
            // Sunday: in the last seven days, not in this calendar week.
            record(now - 3 * 86_400, 7, Some(tokens(500, 100)), None),
            // Eight days ago: in neither.
            record(now - 8 * 86_400, 8, None, Some(1.0)),
        ];
        let summary = summarize(&records, None, now, 0);
        assert_eq!(summary.this_week.turns, 1);
        assert_eq!(summary.last_7_days.turns, 2);
        assert_eq!(summary.last_7_days.tokens.input, 1_500);
        assert_eq!(summary.last_7_days.cost_reported, 1);
        assert_eq!(summary.review, None);
    }

    #[test]
    fn a_review_lists_its_own_turns_newest_first() {
        let records = vec![
            record(10, 7, None, None),
            record(30, 8, None, None),
            record(20, 7, Some(tokens(5, 5)), Some(0.5)),
        ];
        let review = summarize(&records, Some(&pr(7)), 100, 0).review.unwrap();
        assert_eq!(
            review.turns.iter().map(|r| r.at).collect::<Vec<_>>(),
            vec![20, 10]
        );
        assert_eq!(review.totals.turns, 2);
        assert_eq!(review.totals.tokens_reported, 1);
    }

    #[test]
    fn a_number_nobody_reported_reads_as_not_reported_never_zero() {
        let totals = UsageTotals::of(&[record(1, 7, None, None)]);
        assert_eq!(
            totals.line(),
            "1 turn · tokens not reported · cost not reported"
        );
        assert_eq!(totals.short(), "1 turn · usage not reported");
        assert_eq!(
            record(1, 7, None, None).line(),
            "Chat · tokens not reported · cost not reported"
        );
    }

    #[test]
    fn totals_say_when_only_some_turns_reported() {
        let totals = UsageTotals::of(&[
            record(1, 7, Some(tokens(12_400, 2_100)), Some(0.42)),
            record(2, 7, None, None),
        ]);
        assert_eq!(
            totals.line(),
            "2 turns · 12.4k in · 2.1k out (for 1 of 2 turns) · $0.42 (for 1 of 2 turns)"
        );
    }

    #[test]
    fn cached_input_is_shown_inside_the_input() {
        let used = TokenCounts {
            input: 1_000,
            output: 500,
            cache_read: 96_000,
            cache_write: 3_000,
        };
        let totals = UsageTotals::of(&[record(1, 7, Some(used), Some(1.237))]);
        assert_eq!(
            totals.line(),
            "1 turn · 100k in (96k cached) · 500 out · $1.24"
        );
        assert_eq!(totals.short(), "1 turn · 100.5k tokens · $1.24");
    }

    #[test]
    fn numbers_are_short_and_costs_have_cents() {
        assert_eq!(compact(950), "950");
        assert_eq!(compact(12_400), "12.4k");
        assert_eq!(compact(1_234_567), "1.2M");
        assert_eq!(compact(2_000_000), "2M");
        assert_eq!(format_cost(0.0), "$0.00");
        assert_eq!(format_cost(0.001), "<$0.01");
        assert_eq!(format_cost(3.1), "$3.10");
    }

    #[test]
    fn a_time_is_shown_in_the_local_zone() {
        assert_eq!(format_when(WEDNESDAY_NOON, 0), "2026-12-16 12:00");
        assert_eq!(
            format_when(WEDNESDAY_NOON, -3 * 3_600 - 30 * 60),
            "2026-12-16 08:30"
        );
    }

    #[test]
    fn a_review_says_what_it_spent_once_it_has_a_turn() {
        assert_eq!(UsageTotals::default().review_line(), None);
        let totals = UsageTotals::of(&[record(1, 7, Some(tokens(9_000, 1_000)), Some(0.8))]);
        assert_eq!(
            totals.review_line().as_deref(),
            Some("This review: 1 turn · 10k tokens · $0.80")
        );
    }

    #[test]
    fn no_turns_say_so() {
        let summary = UsageSummary::default();
        assert_eq!(summary.tray_line(), "No agent turns this week");
        assert_eq!(summary.last_7_days.line(), "No agent turns");
    }

    #[test]
    fn an_old_record_without_the_new_fields_still_loads() {
        let record: UsageRecord =
            serde_json::from_str(r#"{"at":5,"pr":"acme/widgets#7","turn":2}"#).unwrap();
        assert_eq!(record.origin, TurnOrigin::Chat);
        assert_eq!(record.tokens, None);
        assert_eq!(record.cost_usd, None);
    }
}
