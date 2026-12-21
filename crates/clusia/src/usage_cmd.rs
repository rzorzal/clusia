//! `clusia usage`: what the agent spent this week and, with `--review`, in one review.

use std::path::Path;

use clusia_core::Paths;
use clusia_core::notify::local_utc_offset;
use clusia_core::usage::{UsageSummary, format_when};
use clusia_protocol::{Command as Request, Reply};

use crate::agent::printable;
use crate::review::parse_pr;
use crate::run::{CliError, Output, connect, unexpected};

pub(crate) async fn usage(
    paths: &Paths,
    home: Option<&Path>,
    review: Option<&str>,
) -> Result<Output, CliError> {
    let pr = review.map(parse_pr).transpose()?;
    match connect(paths, home)
        .await?
        .request(Request::GetUsage { pr })
        .await?
    {
        Reply::Usage(summary) => {
            let offset = local_utc_offset(crate::run::now_unix());
            Ok(Output {
                human: text(&summary, offset),
                json: serde_json::to_value(&summary).unwrap_or_default(),
            })
        }
        other => Err(unexpected(other)),
    }
}

/// The week two ways, then the review's turns, newest first.
fn text(summary: &UsageSummary, offset_secs: i64) -> String {
    let mut lines = vec![
        format!("This week:   {}", summary.this_week.line()),
        format!("Last 7 days: {}", summary.last_7_days.line()),
    ];
    if let Some(review) = &summary.review {
        lines.push(String::new());
        lines.push(format!(
            "{}: {}",
            printable(&review.pr.to_string()),
            review.totals.line()
        ));
        for turn in &review.turns {
            lines.push(format!(
                "  {}  {}",
                format_when(turn.at, offset_secs),
                turn.line()
            ));
        }
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use clusia_core::config::HarnessKind;
    use clusia_core::usage::{ReviewUsage, TokenCounts, TurnOrigin, UsageRecord, UsageTotals};

    #[test]
    fn the_review_lists_each_turn_under_the_week() {
        let turns = vec![
            UsageRecord {
                at: 1_797_422_400,
                pr: "acme/widgets#7".parse().unwrap(),
                turn: 3,
                origin: TurnOrigin::Security,
                agent: HarnessKind::ClaudeCode,
                tokens: Some(TokenCounts {
                    input: 12_400,
                    output: 2_100,
                    ..TokenCounts::default()
                }),
                cost_usd: Some(0.12),
            },
            UsageRecord {
                at: 1_797_422_000,
                pr: "acme/widgets#7".parse().unwrap(),
                turn: 2,
                origin: TurnOrigin::Chat,
                agent: HarnessKind::Custom,
                tokens: None,
                cost_usd: None,
            },
        ];
        let summary = UsageSummary {
            this_week: UsageTotals::of(&turns),
            last_7_days: UsageTotals::of(&turns),
            review: Some(ReviewUsage {
                pr: "acme/widgets#7".parse().unwrap(),
                totals: UsageTotals::of(&turns),
                turns,
            }),
        };
        let week = "2 turns · 12.4k in · 2.1k out (for 1 of 2 turns) · $0.12 (for 1 of 2 turns)";
        assert_eq!(
            text(&summary, 0),
            [
                format!("This week:   {week}"),
                format!("Last 7 days: {week}"),
                String::new(),
                format!("acme/widgets#7: {week}"),
                "  2026-12-16 12:00  Security check · 12.4k in · 2.1k out · $0.12".to_string(),
                "  2026-12-16 11:53  Chat · tokens not reported · cost not reported".to_string(),
            ]
            .join("\n")
        );
    }

    #[test]
    fn a_week_with_no_turns_says_so() {
        assert_eq!(
            text(&UsageSummary::default(), 0),
            "This week:   No agent turns\nLast 7 days: No agent turns"
        );
    }
}
