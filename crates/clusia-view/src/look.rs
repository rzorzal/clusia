//! The words and rows of *Look here first*, the same in the window and the CLI.

use clusia_core::look::{
    CallersState, LineSpan, LookFirst, LookItem, Reason, RiskArea, SkimItem, SkimKind,
};
use clusia_core::printable::printable;

/// Ranked changes listed before *N more*.
pub const LOOK_TOP: usize = 10;
/// Changes safe to skim listed before *N more*.
pub const SKIM_TOP: usize = 12;
/// Reasons shown per change.
pub const REASONS_SHOWN: usize = 3;

fn plural(n: u32, one: &str, many: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {many}")
    }
}

pub fn area_text(area: RiskArea) -> &'static str {
    match area {
        RiskArea::Auth => "touches auth",
        RiskArea::Crypto => "touches crypto",
        RiskArea::Sql => "changes SQL",
        RiskArea::Migration => "changes a migration",
        RiskArea::Concurrency => "touches concurrency",
        RiskArea::Unsafe => "uses unsafe",
        RiskArea::Ci => "changes CI",
        RiskArea::Dependencies => "changes a dependency manifest",
        RiskArea::Config => "changes config",
    }
}

/// One reason as a short phrase a person can check.
pub fn reason_text(reason: &Reason) -> String {
    match *reason {
        Reason::SecurityFinding { count, high } => {
            let base = if count == 1 {
                "flagged by the security check".to_string()
            } else {
                format!("{count} security findings")
            };
            if high { format!("{base} (high)") } else { base }
        }
        Reason::AuditFinding { count } => {
            if count == 1 {
                "flagged by the audit".into()
            } else {
                format!("{count} audit findings")
            }
        }
        Reason::OpenComments { count } => plural(count, "open comment", "open comments"),
        Reason::Risk { area } => area_text(area).into(),
        Reason::Callers { count } => plural(count, "caller", "callers"),
        Reason::SignatureChanged => "changes a signature".into(),
        Reason::NoTestChanged => "no test changed with this file".into(),
        Reason::Large { lines } => format!("large change ({lines} lines)"),
        Reason::Lines { lines } => plural(lines, "changed line", "changed lines"),
    }
}

pub fn skim_text(why: SkimKind) -> &'static str {
    match why {
        SkimKind::Lockfile => "lockfile",
        SkimKind::Generated => "generated",
        SkimKind::Renamed => "renamed only",
        SkimKind::Docs => "docs only",
        SkimKind::Tests => "tests only",
        SkimKind::Binary => "binary file",
        SkimKind::Formatting => "formatting only",
    }
}

/// `src/a.rs:10–14`, `src/a.rs:10`, or the path for a whole file.
pub fn place(path: &str, lines: Option<LineSpan>) -> String {
    let path = printable(path);
    match lines {
        Some(s) if s.end > s.start => format!("{path}:{}–{}", s.start, s.end),
        Some(s) => format!("{path}:{}", s.start),
        None => path,
    }
}

fn minutes(n: u32) -> String {
    if n >= 60 {
        let (h, m) = (n / 60, n % 60);
        if m == 0 {
            format!("{h} h")
        } else {
            format!("{h} h {m} min")
        }
    } else {
        format!("{n} min")
    }
}

/// `About 14 min to read · 2 min of it is safe to skim`.
pub fn reading_line(page: &LookFirst) -> String {
    if page.ranked.is_empty() && page.skim.is_empty() {
        return "Nothing changed".into();
    }
    let total = if page.minutes <= 1 {
        "About a minute to read".to_string()
    } else {
        format!("About {} to read", minutes(page.minutes))
    };
    if page.skim_minutes == 0 {
        total
    } else {
        format!(
            "{total} · {} of it is safe to skim",
            minutes(page.skim_minutes)
        )
    }
}

/// What the page says about callers, when they were not counted.
pub fn callers_note(state: CallersState) -> Option<&'static str> {
    match state {
        CallersState::Counted => None,
        CallersState::Pending => Some("Callers are counted once the call graph is ready."),
        CallersState::Unavailable => None,
    }
}

/// One ranked change as a row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LookRow {
    /// 1 for the first.
    pub rank: usize,
    pub path: String,
    pub lines: Option<LineSpan>,
    /// `src/a.rs:10–14`
    pub place: String,
    /// `+12 −3`
    pub size: String,
    /// `3 small changes` when small hunks are ranked together.
    pub note: Option<String>,
    pub reasons: Vec<String>,
}

/// One change that is safe to skim as a row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkimRow {
    pub path: String,
    pub lines: Option<LineSpan>,
    pub place: String,
    pub size: String,
    pub why: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LookView {
    pub reading: String,
    /// `9 changes to look at · 5 safe to skim`
    pub counts: String,
    pub ranked: Vec<LookRow>,
    /// Ranked changes not listed.
    pub more: usize,
    pub skim: Vec<SkimRow>,
    pub skim_more: usize,
    pub callers_note: Option<&'static str>,
}

fn size(added: u32, removed: u32) -> String {
    format!("+{added} −{removed}")
}

pub fn look_row(rank: usize, item: &LookItem) -> LookRow {
    LookRow {
        rank,
        path: item.path.clone(),
        lines: item.lines,
        place: place(&item.path, item.lines),
        size: size(item.added, item.removed),
        note: (item.hunks > 1).then(|| format!("{} small changes", item.hunks)),
        reasons: item
            .reasons
            .iter()
            .take(REASONS_SHOWN)
            .map(reason_text)
            .collect(),
    }
}

pub fn skim_row(item: &SkimItem) -> SkimRow {
    SkimRow {
        path: item.path.clone(),
        lines: item.lines,
        place: place(&item.path, item.lines),
        size: size(item.added, item.removed),
        why: skim_text(item.why),
    }
}

/// The page with at most `top` ranked and `skim_top` skimmable rows.
pub fn look_view(page: &LookFirst, top: usize, skim_top: usize) -> LookView {
    let counts = match (page.ranked.len(), page.skim.len()) {
        (0, 0) => String::new(),
        (r, 0) => plural(r as u32, "change to look at", "changes to look at"),
        (0, s) => format!("{} safe to skim", plural(s as u32, "change", "changes")),
        (r, s) => format!(
            "{} · {s} safe to skim",
            plural(r as u32, "change to look at", "changes to look at")
        ),
    };
    LookView {
        reading: reading_line(page),
        counts,
        ranked: page
            .ranked
            .iter()
            .take(top)
            .enumerate()
            .map(|(i, item)| look_row(i + 1, item))
            .collect(),
        more: page.ranked.len().saturating_sub(top),
        skim: page.skim.iter().take(skim_top).map(skim_row).collect(),
        skim_more: page.skim.len().saturating_sub(skim_top),
        callers_note: callers_note(page.callers),
    }
}

/// The page as plain text lines, for the CLI.
pub fn look_lines(page: &LookFirst, top: usize, skim_top: usize) -> Vec<String> {
    let v = look_view(page, top, skim_top);
    let mut out = vec![v.reading.clone()];
    if !v.counts.is_empty() {
        out.push(v.counts.clone());
    }
    if let Some(note) = v.callers_note {
        out.push(note.into());
    }
    if !v.ranked.is_empty() {
        out.push(String::new());
        out.push("Look here first".into());
        for row in &v.ranked {
            let note = row
                .note
                .as_ref()
                .map(|n| format!(" ({n})"))
                .unwrap_or_default();
            out.push(format!(
                "{:>3}. {}  {}{note}",
                row.rank, row.place, row.size
            ));
            out.push(format!("     {}", row.reasons.join(" · ")));
        }
        if v.more > 0 {
            out.push(format!("     … {} more", v.more));
        }
    }
    if !v.skim.is_empty() {
        out.push(String::new());
        out.push("Safe to skim".into());
        for row in &v.skim {
            out.push(format!("  • {}  {}  {}", row.place, row.size, row.why));
        }
        if v.skim_more > 0 {
            out.push(format!("    … {} more", v.skim_more));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(path: &str, reasons: Vec<Reason>) -> LookItem {
        LookItem {
            path: path.into(),
            lines: Some(LineSpan { start: 10, end: 14 }),
            hunks: 1,
            added: 4,
            removed: 1,
            reasons,
        }
    }

    #[test]
    fn every_reason_reads_as_a_short_phrase() {
        let cases = [
            (
                Reason::SecurityFinding {
                    count: 1,
                    high: true,
                },
                "flagged by the security check (high)",
            ),
            (
                Reason::SecurityFinding {
                    count: 2,
                    high: false,
                },
                "2 security findings",
            ),
            (Reason::AuditFinding { count: 1 }, "flagged by the audit"),
            (Reason::OpenComments { count: 1 }, "1 open comment"),
            (Reason::OpenComments { count: 3 }, "3 open comments"),
            (
                Reason::Risk {
                    area: RiskArea::Sql,
                },
                "changes SQL",
            ),
            (Reason::Callers { count: 12 }, "12 callers"),
            (Reason::SignatureChanged, "changes a signature"),
            (Reason::NoTestChanged, "no test changed with this file"),
            (Reason::Large { lines: 120 }, "large change (120 lines)"),
            (Reason::Lines { lines: 1 }, "1 changed line"),
        ];
        for (reason, text) in cases {
            assert_eq!(reason_text(&reason), text);
        }
    }

    #[test]
    fn the_reading_line_says_minutes_and_the_skimmable_share() {
        let mut page = LookFirst {
            ranked: vec![item("src/a.rs", vec![])],
            minutes: 14,
            skim_minutes: 2,
            ..LookFirst::default()
        };
        assert_eq!(
            reading_line(&page),
            "About 14 min to read · 2 min of it is safe to skim"
        );
        page.minutes = 130;
        page.skim_minutes = 0;
        assert_eq!(reading_line(&page), "About 2 h 10 min to read");
        page.minutes = 1;
        assert_eq!(reading_line(&page), "About a minute to read");
        assert_eq!(reading_line(&LookFirst::default()), "Nothing changed");
    }

    #[test]
    fn the_view_lists_the_top_and_counts_the_rest() {
        let page = LookFirst {
            ranked: (0..12)
                .map(|i| item(&format!("src/f{i}.rs"), vec![Reason::NoTestChanged]))
                .collect(),
            skim: vec![SkimItem {
                path: "Cargo.lock".into(),
                lines: None,
                added: 40,
                removed: 2,
                why: SkimKind::Lockfile,
            }],
            minutes: 9,
            skim_minutes: 0,
            callers: CallersState::Pending,
        };
        let v = look_view(&page, LOOK_TOP, SKIM_TOP);
        assert_eq!(v.ranked.len(), 10);
        assert_eq!(v.more, 2);
        assert_eq!(v.ranked[0].rank, 1);
        assert_eq!(v.ranked[0].place, "src/f0.rs:10–14");
        assert_eq!(v.ranked[0].size, "+4 −1");
        assert_eq!(v.counts, "12 changes to look at · 1 safe to skim");
        assert_eq!(v.skim[0].place, "Cargo.lock");
        assert_eq!(v.skim[0].why, "lockfile");
        assert!(v.callers_note.is_some());
    }

    #[test]
    fn a_row_shows_three_reasons_and_its_small_changes() {
        let mut it = item(
            "src/a.rs",
            vec![
                Reason::OpenComments { count: 1 },
                Reason::Risk {
                    area: RiskArea::Auth,
                },
                Reason::Callers { count: 4 },
                Reason::NoTestChanged,
            ],
        );
        it.hunks = 3;
        let row = look_row(1, &it);
        assert_eq!(
            row.reasons,
            vec!["1 open comment", "touches auth", "4 callers"]
        );
        assert_eq!(row.note.as_deref(), Some("3 small changes"));
    }

    #[test]
    fn a_path_with_control_characters_is_made_printable() {
        assert!(!place("src/\u{1b}[31ma.rs", None).contains('\u{1b}'));
    }

    #[test]
    fn the_cli_lines_number_the_list_and_group_the_skims() {
        let page = LookFirst {
            ranked: vec![item(
                "src/a.rs",
                vec![Reason::Risk {
                    area: RiskArea::Sql,
                }],
            )],
            skim: vec![SkimItem {
                path: "README.md".into(),
                lines: None,
                added: 3,
                removed: 0,
                why: SkimKind::Docs,
            }],
            minutes: 2,
            skim_minutes: 0,
            callers: CallersState::Counted,
        };
        assert_eq!(
            look_lines(&page, LOOK_TOP, SKIM_TOP),
            vec![
                "About 2 min to read",
                "1 change to look at · 1 safe to skim",
                "",
                "Look here first",
                "  1. src/a.rs:10–14  +4 −1",
                "     changes SQL",
                "",
                "Safe to skim",
                "  • README.md  +3 −0  docs only",
            ]
        );
    }
}
