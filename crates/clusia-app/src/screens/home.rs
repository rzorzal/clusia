//! Home (spec §7.2, mockup `Main.png`):
//! - the activity heatmap, quick stats, the filter field and repository chips;
//! - the Assigned / Mine / Saved lists with sort and pages.
//!
//! Filter, chip and sorts are saved in the daemon config (`lists.*`), shared with the tray.

use std::collections::HashMap;

use bevy::ecs::hierarchy::ChildSpawnerCommands;
use bevy::input_focus::tab_navigation::TabIndex;
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::text::EditableText;
use bevy::ui_widgets::{Activate, Button as WidgetButton, ScrollArea, observe};
use clusia_core::time::{days_from_civil, parse_rfc3339};
use clusia_core::{DayCount, ListSort, PrRef, ReviewState};
use clusia_protocol::{ReviewSummary, SyncState, SyncStatus, WindowTarget};
use clusia_view::heatmap::levels;
use clusia_view::lists::{
    Entry, RepoChip, active_repo, arrange_assigned, attention_note, clamp_page, has_new_commits,
    is_saved, narrow, page_count, repo_chips, step_page,
};
use clusia_view::status::{Tone, format_age, status_line};

use crate::bridge::{Asks, Model, set_config};
use crate::clock::Clock;
use crate::fonts::UiFonts;
use crate::nav::{HomeScreen, Nav, NavSystems};
use crate::snapshot::Snapshot;
use crate::theme::Swatch;
use crate::ui::kit::{
    Field, FieldCommitted, Fill, HoverFill, Stroke, Type, Variant, button, card, chip, panel, text,
    text_field, wrapped_text,
};

pub const PAGE_SIZE: usize = 4;
pub const WEEKS: usize = 26;

#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ListId {
    Assigned,
    Mine,
    Saved,
}

/// Home's local state.
#[derive(Resource, Debug, Default)]
pub struct HomeState {
    /// The filter as typed (saved to `lists.filter` on Enter or blur).
    pub query: String,
    /// `query` was taken from the config once a snapshot arrived.
    pub seeded: bool,
    pub pages: HashMap<ListId, usize>,
    /// The saved repository was checked against the first loaded lists.
    pub repo_checked: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Stat {
    pub value: String,
    pub unit: &'static str,
    pub label: &'static str,
    pub detail: String,
    pub accent: bool,
}

/// One day of the heatmap.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeatCell {
    /// 0–4, by the day's reviews against the busiest day.
    pub level: u8,
    /// A review that day was published with Clúsia; else every one was done elsewhere.
    pub via_clusia: bool,
    /// What hovering the day shows, e.g. `Dec 12 · 3 reviews · 2 via Clúsia`; empty for the
    /// cells before the history starts and after today.
    pub label: String,
}

impl HeatCell {
    const BLANK: HeatCell = HeatCell {
        level: 0,
        via_clusia: false,
        label: String::new(),
    };
}

#[derive(Debug, Clone, PartialEq)]
pub struct RowView {
    pub pr: PrRef,
    pub number: String,
    pub title: String,
    pub meta: String,
    /// Updated within the last hour.
    pub dot: bool,
    /// Text and whether it is a warning.
    pub badge: Option<(&'static str, bool)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ListView {
    pub id: ListId,
    pub title: &'static str,
    /// Rows after filtering, across pages.
    pub total: usize,
    /// Under the title: `8 of 21 · blog` while the chip or the filter narrows the list, or
    /// what Assigned holds besides the requests (`7 requested · 2 to follow up`).
    pub note: Option<String>,
    /// The chip or the filter narrows the list, so the header offers **Show all**.
    pub narrowed: bool,
    pub sort: ListSort,
    pub rows: Vec<RowView>,
    pub page: usize,
    pub pages: usize,
    pub empty: &'static str,
}

#[derive(Debug, Clone, PartialEq)]
pub struct HomeView {
    pub headline: String,
    /// Text and whether it is a warning.
    pub sync: (String, bool),
    /// `WEEKS * 7` days, oldest first, one column per week.
    pub heat: Vec<HeatCell>,
    /// Under the heatmap once GitHub's history is in: Clúsia's share of every review.
    pub share: Option<String>,
    /// Week column and month name where a month starts.
    pub months: Vec<(usize, &'static str)>,
    pub stats: Vec<Stat>,
    pub chips: Vec<RepoChip>,
    pub lists: Vec<ListView>,
    /// The agent the settings name, for the footer.
    pub agent: String,
}

/// The footer's **Config** button: opens Config › Harness.
#[derive(Component)]
pub struct AgentConfigButton;

/// The footer line under the lists; `0` is the agent it was built for.
#[derive(Component, Default)]
pub(crate) struct FooterPart(Option<String>);

/// "1 minute", "5 hours", "8 days".
pub fn long_age(secs: i64) -> String {
    let s = secs.max(0);
    let (n, unit) = if s < 3600 {
        ((s / 60).max(1), "minute")
    } else if s < 86_400 {
        (s / 3600, "hour")
    } else {
        (s / 86_400, "day")
    };
    if n == 1 {
        format!("1 {unit}")
    } else {
        format!("{n} {unit}s")
    }
}

pub fn home_view(snap: &Snapshot, state: &HomeState, now: i64) -> HomeView {
    let prefs = &snap.config.lists;
    let query = if state.seeded {
        state.query.as_str()
    } else {
        prefs.filter.as_str()
    };
    let saved: Vec<&ReviewSummary> = snap.reviews.iter().filter(|r| is_saved(r.state)).collect();
    let listed = || {
        snap.assigned
            .iter()
            .chain(&snap.related)
            .chain(&snap.mine)
            .map(|p| &p.pr)
            .chain(saved.iter().map(|r| &r.pr))
    };
    let repo = active_repo(listed(), &prefs.repository);
    let oldest = snap
        .assigned
        .iter()
        .filter_map(|p| parse_rfc3339(&p.updated_at))
        .min();
    let waiting = snap.assigned.len();
    let headline = if !snap.lists_loaded {
        "Loading your pull requests…".to_string()
    } else {
        match (waiting, oldest) {
            (0, _) => "Nothing is waiting for your review.".to_string(),
            (1, Some(t)) => format!(
                "1 pull request is waiting for you. It has waited {}.",
                long_age(now - t)
            ),
            (1, None) => "1 pull request is waiting for you.".to_string(),
            (n, Some(t)) => format!(
                "{n} pull requests are waiting for you. The oldest has waited {}.",
                long_age(now - t)
            ),
            (n, None) => format!("{n} pull requests are waiting for you."),
        }
    };

    let days = WEEKS * 7;
    let history = snap.activity.as_ref().and_then(|a| a.history.as_ref());
    let (heat, months) = match &snap.activity {
        Some(a) => {
            let (recent, pad) = week_aligned(&a.heatmap);
            let mut heat = vec![HeatCell::BLANK; pad];
            heat.extend(
                recent
                    .iter()
                    .zip(levels(recent))
                    .map(|(d, level)| heat_cell(d, level, history.is_some())),
            );
            heat.resize(days, HeatCell::BLANK); // the rest of today's week
            (heat, month_labels(recent, pad))
        }
        None => (vec![HeatCell::BLANK; days], Vec::new()),
    };
    let share = history.map(|h| match h.total {
        0 => "No reviews in the last 6 months".to_string(),
        total => format!(
            "{}% via Clúsia · {} of {total} reviews in 6 months",
            h.total_via_clusia * 100 / total,
            h.total_via_clusia
        ),
    });

    let avg = snap.activity.as_ref().and_then(|a| a.avg_review_secs);
    // Only Clúsia knows when a review was first opened, so this one is Clúsia's alone.
    const AVG_DETAIL: &str = "first open to publish, in Clúsia";
    let (avg_value, avg_unit, avg_detail) = match avg {
        Some(s) if s < 3600 => ((s / 60).max(1).to_string(), "m", AVG_DETAIL),
        Some(s) if s < 86_400 => ((s / 3600).to_string(), "h", AVG_DETAIL),
        Some(s) => ((s / 86_400).to_string(), "d", AVG_DETAIL),
        None => ("–".to_string(), "", "no reviews published yet"),
    };
    let (week_value, week_detail) = match (history, &snap.activity) {
        (Some(h), _) => (
            h.this_week,
            format!("{} via Clúsia", h.this_week_via_clusia),
        ),
        (None, Some(a)) => (
            a.published_this_week,
            format!("{} in total", a.published_total),
        ),
        (None, None) => (0, "no activity yet".to_string()),
    };
    let stats = vec![
        Stat {
            value: waiting.to_string(),
            unit: "",
            label: "Waiting for you",
            detail: match oldest {
                Some(t) if waiting > 0 => format!("oldest {}", long_age(now - t)),
                _ => "nothing pending".to_string(),
            },
            accent: false,
        },
        Stat {
            value: avg_value,
            unit: avg_unit,
            label: "Average time to review",
            detail: avg_detail.to_string(),
            accent: false,
        },
        Stat {
            value: week_value.to_string(),
            unit: "",
            label: "Reviews this week",
            detail: week_detail,
            accent: true,
        },
    ];

    let chips = repo_chips(listed(), repo);
    let filtering = !query.trim().is_empty() || !repo.is_empty();
    let scope: Vec<String> = [
        repo.split_once('/').map(|(_, name)| name.to_string()),
        Some(query.trim())
            .filter(|q| !q.is_empty())
            .map(|q| format!("“{q}”")),
    ]
    .into_iter()
    .flatten()
    .collect();
    let list = |id: ListId, title, sort, entries: Vec<Entry>, empty, loaded: bool| {
        let all = entries.len();
        let mut narrowed = narrow(entries, query, repo, sort);
        if id == ListId::Assigned {
            arrange_assigned(&mut narrowed);
        }
        let total = narrowed.len();
        let page = clamp_page(state.pages.get(&id).copied().unwrap_or(0), total, PAGE_SIZE);
        ListView {
            id,
            title,
            total,
            note: if filtering {
                Some(format!("{total} of {all} · {}", scope.join(" · ")))
            } else if id == ListId::Assigned && !snap.related.is_empty() {
                // The headline counts the requests only; the rest are not waiting on the user.
                Some(format!(
                    "{} requested · {} to follow up",
                    snap.assigned.len(),
                    snap.related.len()
                ))
            } else {
                None
            },
            narrowed: filtering,
            sort,
            rows: narrowed
                .iter()
                .skip(page * PAGE_SIZE)
                .take(PAGE_SIZE)
                .map(|e| row(e, now))
                .collect(),
            page,
            pages: page_count(total, PAGE_SIZE),
            empty: if !loaded {
                "Loading…"
            } else if filtering {
                "No matches"
            } else {
                empty
            },
        }
    };
    let lists = vec![
        list(
            ListId::Assigned,
            "Assigned to me",
            prefs.assigned_sort,
            snap.assigned
                .iter()
                .chain(&snap.related)
                .map(Entry::Pr)
                .collect(),
            "Nothing waiting for your review",
            snap.lists_loaded,
        ),
        list(
            ListId::Mine,
            "Mine",
            prefs.mine_sort,
            snap.mine.iter().map(Entry::Pr).collect(),
            "You have no open pull requests",
            snap.lists_loaded,
        ),
        list(
            ListId::Saved,
            "Saved reviews",
            prefs.saved_sort,
            saved.iter().map(|r| Entry::Review(r)).collect(),
            "No saved reviews",
            true,
        ),
    ];
    HomeView {
        headline,
        sync: sync_pill(snap.sync.as_ref(), &snap.config.github.host, now),
        heat,
        share,
        months,
        stats,
        chips,
        lists,
        agent: crate::agent_name::active(snap),
    }
}

fn sync_pill(sync: Option<&SyncStatus>, host: &str, now: i64) -> (String, bool) {
    if let Some(s) = sync
        && s.state == SyncState::Online
    {
        return match s.last_sync_unix {
            Some(t) if now - t < 60 => (format!("Synced just now · {host}"), false),
            Some(t) => (format!("Synced {} ago · {host}", format_age(now, t)), false),
            None => (format!("Online · {host}"), false),
        };
    }
    match status_line(sync, now) {
        Some(line) => (line.text, line.tone == Tone::Warning),
        None => (format!("Online · {host}"), false),
    }
}

fn row(e: &Entry, now: i64) -> RowView {
    match e {
        Entry::Pr(p) => {
            let updated = e.updated();
            let note = attention_note(p)
                .map(|n| format!(" · {n}"))
                .unwrap_or_default();
            let mut meta = format!(
                "{}{note} · @{} · {}",
                p.pr.repo,
                p.author,
                format_age(now, updated)
            );
            if p.draft {
                meta.push_str(" · draft");
            }
            RowView {
                pr: p.pr.clone(),
                number: format!("#{}", p.pr.number),
                title: p.title.clone(),
                meta,
                dot: updated > 0 && now - updated < 3600,
                badge: has_new_commits(p).then_some(("new commits", true)),
            }
        }
        Entry::Review(r) => {
            let comments = if r.items == 1 {
                "1 comment".to_string()
            } else {
                format!("{} comments", r.items)
            };
            RowView {
                pr: r.pr.clone(),
                number: format!("#{}", r.pr.number),
                title: r.title.clone(),
                meta: format!(
                    "{} · {comments} · {}",
                    r.pr.repo,
                    format_age(now, r.updated_at)
                ),
                dot: false,
                badge: match r.state {
                    ReviewState::Outdated => Some(("outdated", true)),
                    ReviewState::Revalidated => Some(("revalidated", false)),
                    _ => None,
                },
            }
        }
    }
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// `Dec 12` from `2026-12-12`.
fn short_date(date: &str) -> String {
    let month = date
        .get(5..7)
        .and_then(|m| m.parse::<usize>().ok())
        .filter(|m| (1..=12).contains(m));
    let day = date.get(8..10).and_then(|d| d.parse::<u32>().ok());
    match (month, day) {
        (Some(m), Some(d)) => format!("{} {d}", MONTHS[m - 1]),
        _ => date.to_string(),
    }
}

/// A day's cell. Without GitHub's history every count is Clúsia's own.
fn heat_cell(day: &DayCount, level: u8, history: bool) -> HeatCell {
    let reviews = match day.count {
        0 => "no reviews".to_string(),
        1 => "1 review".to_string(),
        n => format!("{n} reviews"),
    };
    let mut label = format!("{} · {reviews}", short_date(&day.date));
    if history && day.via_clusia > 0 {
        label.push_str(&format!(" · {} via Clúsia", day.via_clusia));
    }
    HeatCell {
        level,
        via_clusia: !history || day.via_clusia > 0,
        label,
    }
}

/// 0 = Sunday … 6 = Saturday, from a `YYYY-MM-DD` date.
fn weekday(date: &str) -> Option<usize> {
    let n = |r: std::ops::Range<usize>| date.get(r)?.parse::<u32>().ok();
    let day = days_from_civil(i64::from(n(0..4)?), n(5..7)?, n(8..10)?);
    Some((day + 4).rem_euclid(7) as usize) // 1970-01-01 was a Thursday
}

/// The days to show and how many blank cells precede them, so that every grid column is one
/// Sunday-to-Saturday week: the last column is the current week, and with a short history the
/// first column starts blank until the oldest day's weekday.
fn week_aligned(days: &[DayCount]) -> (&[DayCount], usize) {
    let Some(today) = days.last().and_then(|d| weekday(&d.date)) else {
        return (&days[days.len().saturating_sub(WEEKS * 7)..], 0);
    };
    let want = (WEEKS - 1) * 7 + today + 1;
    if days.len() >= want {
        return (&days[days.len() - want..], 0);
    }
    let pad = days.first().and_then(|d| weekday(&d.date)).unwrap_or(0);
    (days, pad)
}

/// Where each month starts, by week column. A first label that would crowd the second one
/// (fewer than 3 columns apart) is dropped.
fn month_labels(days: &[DayCount], pad: usize) -> Vec<(usize, &'static str)> {
    let mut marks: Vec<(usize, &'static str)> = Vec::new();
    let mut last = None;
    for col in 0..WEEKS {
        let Some(day) = days.get((col * 7).saturating_sub(pad)) else {
            break;
        };
        let Some(month) = day
            .date
            .get(5..7)
            .and_then(|m| m.parse::<usize>().ok())
            .filter(|m| (1..=12).contains(m))
        else {
            continue;
        };
        if last != Some(month) {
            marks.push((col, MONTHS[month - 1]));
            last = Some(month);
        }
    }
    if marks.len() > 1 && marks[1].0 - marks[0].0 < 3 {
        marks.remove(0);
    }
    marks
}

#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct HomeRow(pub PrRef);

#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct SortButton(pub ListId);

#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageButton(pub ListId, pub i8);

#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct ChipButton(pub Option<String>);

/// A list header's **Show all**: clears the repository chip and the filter.
#[derive(Component, Debug, Clone, Copy)]
pub struct ShowAllButton;

#[derive(Component, Debug)]
pub struct SearchField;

#[derive(Component, Default)]
pub(crate) struct HeaderPart(Option<(String, (String, bool))>);

type HeatBuilt = (Vec<HeatCell>, Vec<(usize, &'static str)>, Option<String>);

#[derive(Component, Default)]
pub(crate) struct HeatPart(Option<HeatBuilt>);

/// A heatmap day; hovering it shows its label in place of [`HEAT_CAPTION`].
#[derive(Component, Debug, Clone)]
pub(crate) struct HeatDay(String);

/// The text beside "Review activity": the period, or the hovered day.
#[derive(Component)]
pub(crate) struct HeatCaption;

const HEAT_CAPTION: &str = "Last 6 months";

#[derive(Component, Default)]
pub(crate) struct StatsPart(Option<Vec<Stat>>);

#[derive(Component, Default)]
pub(crate) struct ChipsPart(Option<Vec<RepoChip>>);

#[derive(Component)]
pub(crate) struct ListPart {
    id: ListId,
    built: Option<ListView>,
}

pub struct HomePlugin;

impl Plugin for HomePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<HomeState>().add_systems(
            Update,
            (
                seed_query,
                drop_stale_repo,
                build_home,
                live_query,
                commit_filter,
                rebuild_home.run_if(home_changed),
                heat_hover,
            )
                .chain()
                .after(NavSystems),
        );
    }
}

/// Takes the saved filter from the first snapshot.
fn seed_query(
    model: Res<Model>,
    mut state: ResMut<HomeState>,
    mut fields: Query<(&mut EditableText, &mut Field), With<SearchField>>,
) {
    if state.seeded || model.snapshot.daemon_version.is_empty() {
        return;
    }
    state.seeded = true;
    state.query = model.snapshot.config.lists.filter.clone();
    for (mut editable, mut field) in &mut fields {
        let mut fresh = EditableText::new(&state.query);
        fresh.allow_newlines = false;
        *editable = fresh;
        field.committed = state.query.clone();
    }
}

/// Once the lists first load, clears a saved repository none of them has a pull request in
/// any more, as clicking **All** would (the view already falls back to every repository).
fn drop_stale_repo(mut state: ResMut<HomeState>, mut asks: ResMut<Asks>, mut model: ResMut<Model>) {
    if state.repo_checked || !model.snapshot.lists_loaded {
        return;
    }
    state.repo_checked = true;
    let snap = &model.snapshot;
    let saved = snap.reviews.iter().filter(|r| is_saved(r.state));
    let listed = snap
        .assigned
        .iter()
        .chain(&snap.related)
        .chain(&snap.mine)
        .map(|p| &p.pr)
        .chain(saved.map(|r| &r.pr));
    let repo = &snap.config.lists.repository;
    if !repo.is_empty() && active_repo(listed, repo).is_empty() {
        set_config(&mut asks, &mut model, "lists.repository", "");
    }
}

fn build_home(
    mut commands: Commands,
    mut screens: Query<(Entity, &mut Node), Added<HomeScreen>>,
    fonts: Res<UiFonts>,
    state: Res<HomeState>,
) {
    for (screen, mut node) in &mut screens {
        // A column with a bounded height, so the scroll area inside is bounded too.
        node.flex_direction = FlexDirection::Column;
        commands.entity(screen).with_children(|p| {
            p.spawn((
                Node {
                    width: percent(100),
                    height: percent(100),
                    min_height: px(0),
                    flex_grow: 1.0,
                    flex_direction: FlexDirection::Column,
                    row_gap: px(16),
                    padding: UiRect::axes(px(40), px(20)),
                    overflow: Overflow::scroll_y(),
                    ..default()
                },
                ScrollArea,
            ))
            .with_children(|c| {
                c.spawn((
                    Node {
                        justify_content: JustifyContent::SpaceBetween,
                        align_items: AlignItems::FlexEnd,
                        ..default()
                    },
                    HeaderPart::default(),
                ));
                c.spawn(Node {
                    column_gap: px(16),
                    ..default()
                })
                .with_children(|r| {
                    r.spawn((
                        card(Node {
                            flex_grow: 1.0,
                            flex_direction: FlexDirection::Column,
                            row_gap: px(8),
                            padding: px(16).all(),
                            ..default()
                        }),
                        HeatPart::default(),
                    ));
                    r.spawn((
                        Node {
                            width: px(360),
                            flex_shrink: 0.0,
                            flex_direction: FlexDirection::Column,
                            row_gap: px(10),
                            ..default()
                        },
                        StatsPart::default(),
                    ));
                });
                c.spawn(Node {
                    column_gap: px(12),
                    align_items: AlignItems::Center,
                    ..default()
                })
                .with_children(|r| {
                    r.spawn(text(&fonts, "Filter", Type::MUTED));
                    r.spawn((text_field(&fonts, &state.query, 360.0, false), SearchField));
                    r.spawn((
                        Node {
                            column_gap: px(8),
                            flex_wrap: FlexWrap::Wrap,
                            ..default()
                        },
                        ChipsPart::default(),
                    ));
                });
                c.spawn(Node {
                    column_gap: px(16),
                    align_items: AlignItems::FlexStart,
                    ..default()
                })
                .with_children(|r| {
                    for id in [ListId::Assigned, ListId::Mine, ListId::Saved] {
                        r.spawn((
                            card(Node {
                                flex_grow: 1.0,
                                flex_basis: px(0),
                                flex_direction: FlexDirection::Column,
                                ..default()
                            }),
                            ListPart { id, built: None },
                        ));
                    }
                });
                c.spawn((
                    Node {
                        column_gap: px(6),
                        align_items: AlignItems::Center,
                        ..default()
                    },
                    FooterPart::default(),
                ));
            });
        });
    }
}

fn live_query(
    fields: Query<&EditableText, (With<SearchField>, Changed<EditableText>)>,
    mut state: ResMut<HomeState>,
) {
    for editable in &fields {
        let value = editable.value().to_string();
        if value != state.query {
            state.query = value;
            state.pages.clear();
        }
    }
}

fn commit_filter(
    mut commits: MessageReader<FieldCommitted>,
    fields: Query<(), With<SearchField>>,
    mut asks: ResMut<Asks>,
    mut model: ResMut<Model>,
) {
    for c in commits.read() {
        if fields.get(c.entity).is_ok() {
            set_config(&mut asks, &mut model, "lists.filter", c.value.clone());
        }
    }
}

fn refill(commands: &mut Commands, entity: Entity, build: impl FnOnce(&mut ChildSpawnerCommands)) {
    commands.entity(entity).despawn_related::<Children>();
    commands.entity(entity).with_children(build);
}

/// Whether Home's view could differ from the one it shows: something it reads changed, the
/// minute turned (ages), or a part was just spawned.
pub(crate) fn home_changed(
    model: Res<Model>,
    state: Res<HomeState>,
    fonts: Res<UiFonts>,
    minute: Res<crate::nav::MinuteTick>,
    spawned: Query<
        (),
        Or<(
            Added<HeaderPart>,
            Added<HeatPart>,
            Added<StatsPart>,
            Added<ChipsPart>,
            Added<ListPart>,
            Added<FooterPart>,
        )>,
    >,
) -> bool {
    model.is_changed()
        || state.is_changed()
        || fonts.is_changed()
        || minute.is_changed()
        || !spawned.is_empty()
}

fn rebuild_home(
    mut commands: Commands,
    model: Res<Model>,
    state: Res<HomeState>,
    clock: Res<Clock>,
    fonts: Res<UiFonts>,
    mut headers: Query<(Entity, &mut HeaderPart)>,
    mut heats: Query<(Entity, &mut HeatPart)>,
    mut stats: Query<(Entity, &mut StatsPart)>,
    mut chips: Query<(Entity, &mut ChipsPart)>,
    mut lists: Query<(Entity, &mut ListPart)>,
    mut footers: Query<(Entity, &mut FooterPart)>,
) {
    if headers.is_empty() {
        return; // Home is not showing
    }
    let v = home_view(&model.snapshot, &state, clock.now());
    let fonts = &*fonts;
    for (e, mut part) in &mut headers {
        let built = (v.headline.clone(), v.sync.clone());
        if part.0.as_ref() == Some(&built) {
            continue;
        }
        refill(&mut commands, e, |p| header(p, fonts, &v.headline, &v.sync));
        part.0 = Some(built);
    }
    for (e, mut part) in &mut heats {
        let built = (v.heat.clone(), v.months.clone(), v.share.clone());
        if part.0.as_ref() == Some(&built) {
            continue;
        }
        refill(&mut commands, e, |p| {
            heatmap(p, fonts, &v.heat, &v.months, v.share.as_deref());
        });
        part.0 = Some(built);
    }
    for (e, mut part) in &mut stats {
        if part.0.as_ref() == Some(&v.stats) {
            continue;
        }
        refill(&mut commands, e, |p| {
            for s in &v.stats {
                stat(p, fonts, s);
            }
        });
        part.0 = Some(v.stats.clone());
    }
    for (e, mut part) in &mut chips {
        if part.0.as_ref() == Some(&v.chips) {
            continue;
        }
        refill(&mut commands, e, |p| {
            for c in &v.chips {
                p.spawn((
                    chip(fonts, &c.label, c.selected),
                    ChipButton(c.repo.clone()),
                    observe(on_chip),
                ));
            }
        });
        part.0 = Some(v.chips.clone());
    }
    for (e, mut part) in &mut lists {
        let Some(list) = v.lists.iter().find(|l| l.id == part.id) else {
            continue;
        };
        if part.built.as_ref() == Some(list) {
            continue;
        }
        refill(&mut commands, e, |p| list_card(p, fonts, list));
        part.built = Some(list.clone());
    }
    for (e, mut part) in &mut footers {
        if part.0.as_deref() == Some(v.agent.as_str()) {
            continue;
        }
        refill(&mut commands, e, |p| {
            p.spawn(text(fonts, format!("Agent: {}", v.agent), Type::META));
            p.spawn(text(fonts, "·", Type::META));
            p.spawn((
                button(fonts, "Config", Variant::Ghost),
                AgentConfigButton,
                observe(crate::screens::review::shell::on_harness),
            ))
            .entry::<Node>()
            .and_modify(|mut node| node.padding = UiRect::ZERO);
        });
        part.0 = Some(v.agent.clone());
    }
}

fn header(p: &mut ChildSpawnerCommands, fonts: &UiFonts, headline: &str, sync: &(String, bool)) {
    p.spawn(Node {
        flex_direction: FlexDirection::Column,
        row_gap: px(4),
        ..default()
    })
    .with_children(|c| {
        c.spawn(text(fonts, "Your reviews", Type::TITLE.size(24.0)));
        c.spawn(text(fonts, headline.to_string(), Type::MUTED));
    });
    let (dot, ink) = if sync.1 {
        (Swatch::Orange, Swatch::Orange)
    } else {
        (Swatch::Green, Swatch::Muted)
    };
    p.spawn((
        panel(
            Node {
                padding: UiRect::axes(px(12), px(6)),
                column_gap: px(8),
                align_items: AlignItems::Center,
                border: px(1).all(),
                border_radius: BorderRadius::MAX,
                flex_shrink: 1.0,
                min_width: px(0),
                ..default()
            },
            Swatch::Surface,
        ),
        BorderColor::default(),
        Stroke(Swatch::Line),
    ))
    .with_children(|c| {
        c.spawn(panel(
            Node {
                width: px(8),
                height: px(8),
                border_radius: BorderRadius::MAX,
                ..default()
            },
            dot,
        ));
        c.spawn(wrapped_text(fonts, sync.0.clone(), Type::BODY.ink(ink)));
    });
}

/// Shows the hovered day's label beside the title, and the period when no day is hovered.
fn heat_hover(
    changed: Query<(), (With<HeatDay>, Changed<Hovered>)>,
    days: Query<(&HeatDay, &Hovered)>,
    mut captions: Query<&mut Text, With<HeatCaption>>,
) {
    if changed.is_empty() {
        return;
    }
    let label = days
        .iter()
        .find(|(_, hovered)| hovered.get())
        .map_or(HEAT_CAPTION, |(day, _)| day.0.as_str());
    for mut caption in &mut captions {
        if caption.0 != label {
            caption.0 = label.to_string();
        }
    }
}

fn heatmap(
    p: &mut ChildSpawnerCommands,
    fonts: &UiFonts,
    heat: &[HeatCell],
    months: &[(usize, &'static str)],
    share: Option<&str>,
) {
    p.spawn(Node {
        column_gap: px(10),
        align_items: AlignItems::Baseline,
        ..default()
    })
    .with_children(|c| {
        c.spawn(text(fonts, "Review activity", Type::STRONG));
        c.spawn((text(fonts, HEAT_CAPTION, Type::META), HeatCaption));
    });
    p.spawn(Node {
        display: Display::Grid,
        grid_template_columns: RepeatedGridTrack::flex(WEEKS as u16, 1.0),
        grid_template_rows: RepeatedGridTrack::px(7, 9.0),
        grid_auto_flow: GridAutoFlow::Column,
        column_gap: px(4),
        row_gap: px(3),
        ..default()
    })
    .with_children(|g| {
        for cell in heat {
            let swatch = if cell.via_clusia {
                Swatch::Heat(cell.level)
            } else {
                Swatch::HeatElsewhere(cell.level)
            };
            let mut day = g.spawn(panel(
                Node {
                    border_radius: BorderRadius::all(px(2)),
                    ..default()
                },
                swatch,
            ));
            if !cell.label.is_empty() {
                day.insert((HeatDay(cell.label.clone()), Hovered::default()));
            }
        }
    });
    p.spawn(Node {
        display: Display::Grid,
        grid_template_columns: RepeatedGridTrack::flex(WEEKS as u16, 1.0),
        column_gap: px(4),
        ..default()
    })
    .with_children(|g| {
        for &(col, name) in months {
            g.spawn((
                Node {
                    // A name is wider than a week's column: it spans three, and the last
                    // ones start early enough to stay on the grid.
                    grid_column: GridPlacement::start_span(col.min(WEEKS - 3) as i16 + 1, 3),
                    ..default()
                },
                children![text(fonts, name, Type::META)],
            ));
        }
    });
    let Some(share) = share else {
        return;
    };
    p.spawn(Node {
        column_gap: px(6),
        align_items: AlignItems::Center,
        flex_wrap: FlexWrap::Wrap,
        ..default()
    })
    .with_children(|r| {
        let key = |r: &mut ChildSpawnerCommands, swatch, label: &str| {
            r.spawn(panel(
                Node {
                    width: px(9),
                    height: px(9),
                    border_radius: BorderRadius::all(px(2)),
                    ..default()
                },
                swatch,
            ));
            r.spawn((
                text(fonts, label.to_string(), Type::META),
                Node {
                    margin: UiRect::right(px(8)),
                    ..default()
                },
            ));
        };
        key(r, Swatch::Heat(4), "via Clúsia");
        key(r, Swatch::HeatElsewhere(4), "elsewhere");
        r.spawn(text(fonts, share.to_string(), Type::META));
    });
}

fn stat(p: &mut ChildSpawnerCommands, fonts: &UiFonts, s: &Stat) {
    p.spawn(card(Node {
        padding: UiRect::axes(px(18), px(14)),
        column_gap: px(16),
        align_items: AlignItems::Center,
        flex_grow: 1.0,
        ..default()
    }))
    .with_children(|c| {
        c.spawn(Node {
            width: px(72),
            align_items: AlignItems::Baseline,
            ..default()
        })
        .with_children(|v| {
            let ink = if s.accent { Swatch::Green } else { Swatch::Fg };
            v.spawn(text(fonts, s.value.clone(), Type::NUMBER.ink(ink)));
            if !s.unit.is_empty() {
                v.spawn(text(fonts, s.unit, Type::MUTED));
            }
        });
        c.spawn(Node {
            flex_direction: FlexDirection::Column,
            row_gap: px(2),
            ..default()
        })
        .with_children(|t| {
            t.spawn(text(fonts, s.label, Type::BODY));
            t.spawn(text(fonts, s.detail.clone(), Type::META));
        });
    });
}

fn list_card(p: &mut ChildSpawnerCommands, fonts: &UiFonts, list: &ListView) {
    p.spawn((
        Node {
            padding: UiRect::axes(px(16), px(10)),
            flex_direction: FlexDirection::Column,
            row_gap: px(2),
            border: UiRect::bottom(px(1)),
            ..default()
        },
        BorderColor::default(),
        Stroke(Swatch::Line),
    ))
    .with_children(|header| {
        header
            .spawn(Node {
                column_gap: px(8),
                align_items: AlignItems::Center,
                ..default()
            })
            .with_children(|h| {
                h.spawn(text(fonts, list.title, Type::STRONG));
                h.spawn(text(fonts, list.total.to_string(), Type::META));
                h.spawn(Node {
                    flex_grow: 1.0,
                    ..default()
                });
                h.spawn((
                    button(fonts, list.sort.label(), Variant::Ghost),
                    SortButton(list.id),
                    observe(on_sort),
                ));
            });
        let Some(note) = &list.note else {
            return;
        };
        header
            .spawn(Node {
                column_gap: px(8),
                align_items: AlignItems::Center,
                ..default()
            })
            .with_children(|n| {
                n.spawn((
                    Node {
                        flex_shrink: 1.0,
                        min_width: px(0),
                        ..default()
                    },
                    children![wrapped_text(fonts, note.clone(), Type::META)],
                ));
                if list.narrowed {
                    n.spawn((
                        button(fonts, "Show all", Variant::Ghost),
                        ShowAllButton,
                        observe(on_show_all),
                    ))
                    .entry::<Node>()
                    .and_modify(|mut node| node.padding = UiRect::ZERO);
                }
            });
    });
    if list.rows.is_empty() {
        p.spawn(Node {
            padding: px(16).all(),
            ..default()
        })
        .with_children(|e| {
            e.spawn(text(fonts, list.empty, Type::MUTED));
        });
    }
    for row in &list.rows {
        p.spawn((
            Node {
                padding: UiRect::axes(px(16), px(10)),
                column_gap: px(10),
                align_items: AlignItems::Center,
                border: UiRect::bottom(px(1)),
                ..default()
            },
            WidgetButton,
            Hovered::default(),
            TabIndex(0),
            BackgroundColor::default(),
            Fill(Swatch::Clear),
            HoverFill(Swatch::Hover),
            BorderColor::default(),
            Stroke(Swatch::Line),
            HomeRow(row.pr.clone()),
            observe(on_row),
        ))
        .with_children(|r| {
            r.spawn(panel(
                Node {
                    width: px(7),
                    height: px(7),
                    border_radius: BorderRadius::MAX,
                    flex_shrink: 0.0,
                    ..default()
                },
                if row.dot {
                    Swatch::Green
                } else {
                    Swatch::Clear
                },
            ));
            r.spawn(Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(2),
                flex_grow: 1.0,
                min_width: px(0),
                ..default()
            })
            .with_children(|t| {
                t.spawn(Node {
                    column_gap: px(8),
                    ..default()
                })
                .with_children(|line| {
                    line.spawn((
                        text(fonts, row.number.clone(), Type::MONO),
                        Node {
                            flex_shrink: 0.0,
                            ..default()
                        },
                    ));
                    line.spawn(Node {
                        flex_grow: 1.0,
                        flex_basis: px(0),
                        min_width: px(0),
                        ..default()
                    })
                    .with_children(|title| {
                        title.spawn(wrapped_text(fonts, row.title.clone(), Type::BODY));
                    });
                });
                t.spawn(wrapped_text(fonts, row.meta.clone(), Type::META));
            });
            if let Some((badge, warning)) = row.badge {
                let (fill, ink) = if warning {
                    (Swatch::OrangeSoft, Swatch::Orange)
                } else {
                    (Swatch::GreenSoft, Swatch::Green)
                };
                r.spawn(panel(
                    Node {
                        padding: UiRect::axes(px(8), px(2)),
                        border_radius: BorderRadius::MAX,
                        flex_shrink: 0.0,
                        ..default()
                    },
                    fill,
                ))
                .with_children(|b| {
                    b.spawn(text(fonts, badge, Type::META.ink(ink)));
                });
            }
        });
    }
    p.spawn(Node {
        padding: UiRect::axes(px(16), px(8)),
        column_gap: px(8),
        justify_content: JustifyContent::FlexEnd,
        align_items: AlignItems::Center,
        ..default()
    })
    .with_children(|f| {
        f.spawn((
            button(fonts, "‹", Variant::Ghost),
            PageButton(list.id, -1),
            observe(on_page),
        ));
        f.spawn(text(
            fonts,
            format!("{} / {}", list.page + 1, list.pages),
            Type::META,
        ));
        f.spawn((
            button(fonts, "›", Variant::Ghost),
            PageButton(list.id, 1),
            observe(on_page),
        ));
    });
}

fn on_row(activate: On<Activate>, rows: Query<&HomeRow>, mut nav: ResMut<Nav>) {
    if let Ok(HomeRow(pr)) = rows.get(activate.entity) {
        nav.go(&WindowTarget::Review { pr: pr.clone() });
    }
}

fn on_sort(
    activate: On<Activate>,
    buttons: Query<&SortButton>,
    mut asks: ResMut<Asks>,
    mut model: ResMut<Model>,
    mut state: ResMut<HomeState>,
) {
    let Ok(SortButton(id)) = buttons.get(activate.entity) else {
        return;
    };
    let lists = &model.snapshot.config.lists;
    let (key, current) = match id {
        ListId::Assigned => ("lists.assigned_sort", lists.assigned_sort),
        ListId::Mine => ("lists.mine_sort", lists.mine_sort),
        ListId::Saved => ("lists.saved_sort", lists.saved_sort),
    };
    state.pages.remove(id);
    let next = match id {
        ListId::Assigned => current.next_assigned(),
        ListId::Mine | ListId::Saved => current.next(),
    };
    set_config(&mut asks, &mut model, key, next.as_str());
}

fn on_page(
    activate: On<Activate>,
    buttons: Query<&PageButton>,
    model: Res<Model>,
    clock: Res<Clock>,
    mut state: ResMut<HomeState>,
) {
    let Ok(&PageButton(id, delta)) = buttons.get(activate.entity) else {
        return;
    };
    let total = home_view(&model.snapshot, &state, clock.now())
        .lists
        .iter()
        .find(|l| l.id == id)
        .map_or(0, |l| l.total);
    let current = state.pages.get(&id).copied().unwrap_or(0);
    state
        .pages
        .insert(id, step_page(current, isize::from(delta), total, PAGE_SIZE));
}

fn on_chip(
    activate: On<Activate>,
    chips: Query<&ChipButton>,
    mut asks: ResMut<Asks>,
    mut model: ResMut<Model>,
    mut state: ResMut<HomeState>,
) {
    if let Ok(ChipButton(repo)) = chips.get(activate.entity) {
        state.pages.clear();
        let value = repo.clone().unwrap_or_default();
        set_config(&mut asks, &mut model, "lists.repository", value);
    }
}

/// Clears the repository chip and the filter, as clicking **All** and emptying the field would.
fn on_show_all(
    _: On<Activate>,
    mut asks: ResMut<Asks>,
    mut model: ResMut<Model>,
    mut state: ResMut<HomeState>,
    mut fields: Query<(&mut EditableText, &mut Field), With<SearchField>>,
) {
    state.pages.clear();
    state.query.clear();
    for (mut editable, mut field) in &mut fields {
        let mut fresh = EditableText::new("");
        fresh.allow_newlines = false;
        *editable = fresh;
        field.committed.clear();
    }
    let lists = &model.snapshot.config.lists;
    let (repo, filter) = (!lists.repository.is_empty(), !lists.filter.is_empty());
    if repo {
        set_config(&mut asks, &mut model, "lists.repository", "");
    }
    if filter {
        set_config(&mut asks, &mut model, "lists.filter", "");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::Ask;
    use crate::fixture;
    use crate::nav::Screen;
    use crate::testing::{self, NOW};
    use clusia_protocol::AuthInfo;

    fn view(snap: &Snapshot, state: &HomeState) -> HomeView {
        home_view(snap, state, NOW)
    }

    #[test]
    fn the_view_names_the_agent() {
        let mut snap = fixture::demo(NOW);
        assert_eq!(view(&snap, &HomeState::default()).agent, "Claude Code");
        snap.config.harness.kind = clusia_core::config::HarnessKind::Codex;
        assert_eq!(view(&snap, &HomeState::default()).agent, "Codex");
    }

    #[test]
    fn the_view_names_a_custom_command() {
        let mut snap = Snapshot::default();
        snap.config.harness.kind = clusia_core::config::HarnessKind::Custom;
        assert_eq!(view(&snap, &HomeState::default()).agent, "Custom command");
        snap.config.harness.custom_name = "Echo".into();
        assert_eq!(view(&snap, &HomeState::default()).agent, "Echo");
    }

    #[test]
    fn the_footer_names_the_agent_and_opens_the_harness_page() {
        use crate::nav::{Nav, Screen, Section};
        let mut app = testing::app(fixture::demo(NOW));
        testing::settle(&mut app);
        assert!(testing::shows(&mut app, "Agent: Claude Code"));
        testing::set_config_locally(&mut app, "harness.kind", "codex");
        testing::settle(&mut app);
        assert!(testing::shows(&mut app, "Agent: Codex"));
        assert!(!testing::shows(&mut app, "Agent: Claude Code"));
        let config = testing::find::<AgentConfigButton>(&mut app, |_| true);
        testing::activate(&mut app, config);
        assert_eq!(
            app.world().resource::<Nav>().screen,
            Screen::Config(Section::Harness)
        );
    }

    #[test]
    fn demo_home_view() {
        let v = view(&fixture::demo(NOW), &HomeState::default());
        assert_eq!(
            v.headline,
            "7 pull requests are waiting for you. The oldest has waited 8 days."
        );
        assert_eq!(v.sync, ("Synced 1m ago · github.com".to_string(), false));
        assert_eq!(v.heat.len(), WEEKS * 7);
        assert!(v.heat.iter().any(|c| c.level > 0 && c.via_clusia));
        assert!(
            v.heat.iter().any(|c| c.level > 0 && !c.via_clusia),
            "the demo shows both tones"
        );
        assert_eq!(
            (v.stats[0].value.as_str(), v.stats[0].detail.as_str()),
            ("7", "oldest 8 days")
        );
        assert_eq!(
            (
                v.stats[1].value.as_str(),
                v.stats[1].unit,
                v.stats[1].detail.as_str()
            ),
            ("45", "m", "first open to publish, in Clúsia")
        );
        let h = fixture::demo(NOW).activity.unwrap().history.unwrap();
        assert_eq!(
            (
                v.stats[2].value.clone(),
                v.stats[2].detail.clone(),
                v.stats[2].accent
            ),
            (
                h.this_week.to_string(),
                format!("{} via Clúsia", h.this_week_via_clusia),
                true
            )
        );
        assert!(
            v.share
                .as_deref()
                .is_some_and(|s| s.contains("% via Clúsia · ")),
            "{:?}",
            v.share
        );
        let chips: Vec<&str> = v.chips.iter().map(|c| c.label.as_str()).collect();
        assert_eq!(chips, ["All", "blog", "clusia", "site"]);
        let [assigned, mine, saved] = &v.lists[..] else {
            panic!("three lists")
        };
        assert_eq!(
            (assigned.total, assigned.rows.len(), assigned.pages),
            (9, 4, 3)
        );
        assert_eq!(assigned.rows[0].number, "#123");
        assert_eq!(assigned.rows[0].meta, "clusia · @octo · 5m");
        assert!(assigned.rows[0].dot, "updated within the hour");
        assert!(!assigned.rows[1].dot);
        assert_eq!(mine.total, 3);
        assert_eq!(saved.rows[0].number, "#77");
        assert_eq!(saved.rows[0].badge, Some(("outdated", true)));
        assert_eq!(saved.rows[0].meta, "clusia · 2 comments · 3h");
        assert_eq!(saved.rows[1].meta, "blog · 1 comment · 1d");
    }

    #[test]
    fn filter_and_repository_narrow_every_list() {
        let mut snap = fixture::demo(NOW);
        let state = HomeState {
            query: "auth".into(),
            seeded: true,
            ..HomeState::default()
        };
        let v = view(&snap, &state);
        let totals: Vec<usize> = v.lists.iter().map(|l| l.total).collect();
        assert_eq!(totals, [1, 0, 0]);
        assert_eq!(v.lists[1].empty, "No matches");
        snap.config.lists.repository = "rzorzal/blog".into();
        let v = view(&snap, &HomeState::default());
        let totals: Vec<usize> = v.lists.iter().map(|l| l.total).collect();
        assert_eq!(totals, [1, 1, 1]);
        assert!(v.chips.iter().any(|c| c.selected && c.label == "blog"));
    }

    #[test]
    fn assigned_lists_requests_newest_first_then_drafts_then_reviews_to_follow_up() {
        let snap = fixture::demo(NOW);
        let page = |n: usize| {
            let state = HomeState {
                pages: HashMap::from([(ListId::Assigned, n)]),
                ..HomeState::default()
            };
            view(&snap, &state).lists[0].rows.clone()
        };
        let numbers =
            |rows: &[RowView]| -> Vec<String> { rows.iter().map(|r| r.number.clone()).collect() };
        let first = page(0);
        assert_eq!(numbers(&first), ["#123", "#66", "#98", "#12"]);
        assert_eq!(first[1].meta, "clusia · team · core · @mona · 2h");
        assert_eq!(
            numbers(&page(1)),
            ["#61", "#14", "#57", "#36"],
            "the draft last"
        );
        let last = page(2);
        assert_eq!(numbers(&last), ["#9"]);
        assert_eq!(last[0].meta, "site · you requested changes · @octo · 30m");
        assert_eq!(last[0].badge, Some(("new commits", true)));
        let v = view(&snap, &HomeState::default());
        assert!(
            v.headline
                .starts_with("7 pull requests are waiting for you.")
        );
        assert_eq!(v.stats[0].value, "7", "only the requests are waiting");
    }

    #[test]
    fn list_headers_say_how_much_the_chip_and_filter_leave_out() {
        let mut snap = fixture::demo(NOW);
        let v = view(&snap, &HomeState::default());
        let notes: Vec<(Option<&str>, bool)> = v
            .lists
            .iter()
            .map(|l| (l.note.as_deref(), l.narrowed))
            .collect();
        assert_eq!(
            notes,
            [
                (Some("7 requested · 2 to follow up"), false),
                (None, false),
                (None, false)
            ]
        );

        snap.config.lists.repository = "rzorzal/blog".into();
        let v = view(&snap, &HomeState::default());
        assert_eq!(v.lists[0].note.as_deref(), Some("1 of 9 · blog"));
        assert!(v.lists.iter().all(|l| l.narrowed));
        let chips: Vec<&str> = v.chips.iter().map(|c| c.label.as_str()).collect();
        assert_eq!(
            chips,
            ["All", "blog", "clusia", "site"],
            "the selected chip comes right after All"
        );

        snap.config.lists.repository = "rzorzal/site".into();
        let chips: Vec<String> = view(&snap, &HomeState::default())
            .chips
            .into_iter()
            .map(|c| c.label)
            .collect();
        assert_eq!(chips, ["All", "site", "blog", "clusia"]);

        snap.config.lists.repository = String::new();
        let state = HomeState {
            query: " auth ".into(),
            seeded: true,
            ..HomeState::default()
        };
        assert_eq!(
            view(&snap, &state).lists[0].note.as_deref(),
            Some("1 of 9 · “auth”")
        );
        snap.config.lists.repository = "rzorzal/clusia".into();
        assert_eq!(
            view(&snap, &state).lists[0].note.as_deref(),
            Some("1 of 9 · clusia · “auth”")
        );
    }

    #[test]
    fn a_saved_repository_without_pull_requests_falls_back_to_all() {
        let mut snap = fixture::demo(NOW);
        snap.config.lists.repository = "rzorzal/gone".into();
        let v = view(&snap, &HomeState::default());
        let totals: Vec<usize> = v.lists.iter().map(|l| l.total).collect();
        assert_eq!(totals, [9, 3, 2]);
        assert!(v.lists.iter().all(|l| !l.narrowed));
        assert!(v.chips[0].selected && v.chips.iter().filter(|c| c.selected).count() == 1);

        let mut app = testing::app(snap);
        testing::settle(&mut app);
        assert_eq!(
            testing::recorded(&mut app),
            [Ask::SetConfig {
                key: "lists.repository".into(),
                value: String::new()
            }],
            "cleared as clicking All would"
        );
        assert_eq!(testing::count::<ShowAllButton>(&mut app), 0);
        app.update();
        assert_eq!(testing::recorded(&mut app), [], "only once");
    }

    #[test]
    fn a_listed_saved_repository_is_kept() {
        let mut snap = fixture::demo(NOW);
        snap.config.lists.repository = "rzorzal/blog".into();
        let mut app = testing::app(snap);
        testing::settle(&mut app);
        assert_eq!(testing::recorded(&mut app), []);
    }

    #[test]
    fn show_all_clears_the_chip_and_the_filter() {
        let mut snap = fixture::demo(NOW);
        snap.config.lists.repository = "rzorzal/blog".into();
        snap.config.lists.filter = "fix".into();
        let mut app = testing::app(snap);
        testing::settle(&mut app);
        assert_eq!(testing::count::<ShowAllButton>(&mut app), 3, "one per list");
        let show = testing::find::<ShowAllButton>(&mut app, |_| true);
        testing::activate(&mut app, show);
        assert_eq!(
            testing::recorded(&mut app),
            [
                Ask::SetConfig {
                    key: "lists.repository".into(),
                    value: String::new()
                },
                Ask::SetConfig {
                    key: "lists.filter".into(),
                    value: String::new()
                }
            ]
        );
        assert_eq!(app.world().resource::<HomeState>().query, "");
        let field = testing::find::<SearchField>(&mut app, |_| true);
        assert_eq!(
            app.world()
                .get::<EditableText>(field)
                .unwrap()
                .value()
                .to_string(),
            ""
        );
        testing::set_config_locally(&mut app, "lists.repository", "");
        testing::set_config_locally(&mut app, "lists.filter", "");
        testing::settle(&mut app);
        assert_eq!(testing::count::<ShowAllButton>(&mut app), 0);
        assert_eq!(testing::count::<HomeRow>(&mut app), 4 + 3 + 2);
    }

    #[test]
    fn empty_home_explains_first_run() {
        let snap = Snapshot {
            sync: Some(SyncStatus {
                state: SyncState::Unauthorized,
                ..SyncStatus::default()
            }),
            auth: Some(AuthInfo {
                source: None,
                login: None,
                scopes: vec![],
                error: Some("no GitHub token".into()),
            }),
            lists_loaded: true,
            daemon_version: "0.1.0".into(),
            ..Snapshot::default()
        };
        let v = view(&snap, &HomeState::default());
        assert_eq!(v.headline, "Nothing is waiting for your review.");
        assert!(v.sync.1, "signed out is a warning");
        assert_eq!(v.heat, vec![HeatCell::BLANK; WEEKS * 7]);
        assert_eq!(v.share, None);
        assert!(v.months.is_empty());
        assert_eq!(
            (v.stats[1].value.as_str(), v.stats[1].detail.as_str()),
            ("–", "no reviews published yet")
        );
        let empties: Vec<&str> = v.lists.iter().map(|l| l.empty).collect();
        assert_eq!(
            empties,
            [
                "Nothing waiting for your review",
                "You have no open pull requests",
                "No saved reviews"
            ]
        );
        let loading = view(&Snapshot::default(), &HomeState::default());
        assert_eq!(loading.headline, "Loading your pull requests…");
        assert_eq!(loading.lists[0].empty, "Loading…");
    }

    #[test]
    fn months_are_labeled_once_and_apart() {
        let v = view(&fixture::demo(NOW), &HomeState::default());
        assert!(v.months.len() >= 5);
        for pair in v.months.windows(2) {
            assert!(pair[1].0 >= pair[0].0 + 3, "{:?}", v.months);
            assert_ne!(pair[0].1, pair[1].1);
        }
    }

    fn run(end: &str, len: usize) -> Vec<DayCount> {
        let (y, m, d) = (
            end[0..4].parse().unwrap(),
            end[5..7].parse().unwrap(),
            end[8..10].parse().unwrap(),
        );
        let last = days_from_civil(y, m, d);
        (0..len as i64)
            .map(|i| {
                let (y, m, d) = clusia_core::time::civil_from_days(last - (len as i64 - 1) + i);
                DayCount {
                    date: format!("{y:04}-{m:02}-{d:02}"),
                    count: 1,
                    via_clusia: 1,
                }
            })
            .collect()
    }

    #[test]
    fn days_say_how_many_reviews_and_how_many_via_clusia() {
        let day = |count, via_clusia| DayCount {
            date: "2026-12-12".into(),
            count,
            via_clusia,
        };
        let cell = heat_cell(&day(3, 2), 3, true);
        assert_eq!(cell.label, "Dec 12 · 3 reviews · 2 via Clúsia");
        assert!(cell.via_clusia);
        let elsewhere = heat_cell(&day(1, 0), 1, true);
        assert_eq!(elsewhere.label, "Dec 12 · 1 review");
        assert!(!elsewhere.via_clusia, "a lighter tone");
        assert_eq!(heat_cell(&day(0, 0), 0, true).label, "Dec 12 · no reviews");
        // Clúsia's own log only: every review is Clúsia's, even from a daemon that sends no split.
        let local = heat_cell(&day(2, 0), 2, false);
        assert_eq!(
            (local.label.as_str(), local.via_clusia),
            ("Dec 12 · 2 reviews", true)
        );
    }

    #[test]
    fn without_github_history_home_shows_clusias_own_counts() {
        let mut snap = fixture::demo(NOW);
        snap.activity.as_mut().unwrap().history = None;
        let v = view(&snap, &HomeState::default());
        assert_eq!(v.share, None);
        assert!(
            v.heat.iter().all(|c| c.level == 0 || c.via_clusia),
            "one tone"
        );
        assert_eq!(
            (v.stats[2].value.as_str(), v.stats[2].detail.as_str()),
            ("12", "140 in total")
        );
    }

    #[test]
    fn hovering_a_day_shows_its_label_beside_the_title() {
        let mut app = testing::app(fixture::demo(NOW));
        testing::settle(&mut app);
        assert!(testing::shows(&mut app, HEAT_CAPTION));
        let day = testing::find::<HeatDay>(&mut app, |d| d.0.contains("via Clúsia"));
        let label = app.world().get::<HeatDay>(day).unwrap().0.clone();
        app.world_mut().entity_mut(day).insert(Hovered(true));
        testing::settle(&mut app);
        assert!(testing::shows(&mut app, &label), "{label}");
        app.world_mut().entity_mut(day).insert(Hovered(false));
        testing::settle(&mut app);
        assert!(testing::shows(&mut app, HEAT_CAPTION));
    }

    #[test]
    fn heatmap_columns_are_sunday_to_saturday_weeks() {
        assert_eq!(weekday("1970-01-01"), Some(4));
        assert_eq!(weekday("2026-09-20"), Some(0), "a Sunday");
        // Today is a Wednesday (2026-09-23), with a long history and with a short one.
        for len in [400, 182, 100, 20, 3, 1] {
            let days = run("2026-09-23", len);
            let (shown, pad) = week_aligned(&days);
            assert!(pad + shown.len() <= WEEKS * 7, "len {len}");
            for (i, day) in shown.iter().enumerate() {
                assert_eq!(
                    (pad + i) % 7,
                    weekday(&day.date).unwrap(),
                    "{} in row {} (len {len})",
                    day.date,
                    (pad + i) % 7
                );
            }
        }
        let long = run("2026-09-23", 400);
        let (shown, pad) = week_aligned(&long);
        assert_eq!((shown.len(), pad), ((WEEKS - 1) * 7 + 4, 0));
        assert_eq!(
            shown[0].date, "2026-03-29",
            "the first column starts on a Sunday"
        );
    }

    #[test]
    fn heat_keeps_every_cell_and_month_labels_follow_the_columns() {
        let mut snap = fixture::demo(NOW);
        let a = snap.activity.as_mut().unwrap();
        a.heatmap = run("2026-09-23", 20); // 2026-09-04 (Fri) to 09-23
        let v = view(&snap, &HomeState::default());
        assert_eq!(v.heat.len(), WEEKS * 7);
        assert_eq!(
            &v.heat[..5],
            vec![HeatCell::BLANK; 5],
            "Sunday to Thursday are before the history"
        );
        assert!(
            v.heat[5].level > 0,
            "Friday 09-04 is row 5 of the first column"
        );
        assert_eq!(v.months, [(0, "Sep")]);
    }

    /// The scroll area of Home's lists (the tab bar has one too).
    fn list_scroll(app: &mut App) -> Entity {
        let mut q = app
            .world_mut()
            .query_filtered::<(Entity, &Node), With<ScrollArea>>();
        q.iter(app.world())
            .find(|(_, n)| n.overflow == Overflow::scroll_y())
            .map(|(e, _)| e)
            .expect("the list scrolls")
    }

    #[test]
    fn home_scroll_area_is_bounded_by_the_window() {
        let mut app = testing::app(fixture::demo(NOW));
        testing::settle(&mut app);
        let screen = testing::find::<HomeScreen>(&mut app, |_| true);
        let node = app.world().get::<Node>(screen).unwrap();
        assert_eq!(node.flex_direction, FlexDirection::Column);
        let scroll = list_scroll(&mut app);
        let node = app.world().get::<Node>(scroll).unwrap();
        assert_eq!(node.overflow, Overflow::scroll_y());
        assert_eq!(node.height, percent(100));
        assert_eq!(node.min_height, px(0));
        assert_eq!(node.flex_grow, 1.0);
    }

    #[test]
    fn long_titles_wrap_inside_their_rows_and_the_list_scrolls_in_a_short_window() {
        let token = "refresh_with_retry_and_a_very_long_identifier_that_has_no_space_in_it";
        for (height, large) in [(800, false), (800, true), (420, false), (420, true)] {
            let mut snap = fixture::demo(NOW);
            for p in snap.assigned.iter_mut().chain(snap.mine.iter_mut()) {
                p.title = format!("{token} {token} {token}");
                p.author = token.into();
            }
            let mut app = testing::layout_app(snap, UVec2::new(1280, height));
            if large {
                testing::set_config_locally(&mut app, "appearance.text_size", "large");
            }
            testing::settle(&mut app);
            let rows = testing::entities::<HomeRow>(&mut app);
            assert!(!rows.is_empty());
            for row in rows {
                assert_eq!(
                    testing::texts_past_right(&mut app, row),
                    Vec::<String>::new(),
                    "{height} large={large}"
                );
            }
            let scroll = list_scroll(&mut app);
            let (_, y, _, h) = testing::frame(&app, scroll);
            assert!(
                y + h <= height as f32 + 0.5,
                "{height}: the list ends in the window"
            );
            if height == 420 {
                let node = app.world().get::<bevy::ui::ComputedNode>(scroll).unwrap();
                assert!(
                    node.content_size.y > node.size.y,
                    "{height} large={large}: the list is taller than its box and scrolls"
                );
            }
        }
    }

    #[test]
    fn narrowed_list_headers_fit_their_cards() {
        let mut snap = fixture::demo(NOW);
        snap.config.lists.repository = "rzorzal/clusia".into();
        snap.config.lists.filter = "auth".into();
        let mut app = testing::layout_app(snap, UVec2::new(1280, 800));
        testing::settle(&mut app);
        assert_eq!(testing::count::<ShowAllButton>(&mut app), 3);
        let mut q = app.world_mut().query_filtered::<Entity, With<ListPart>>();
        let cards: Vec<Entity> = q.iter(app.world()).collect();
        for card in cards {
            assert_eq!(
                testing::texts_past_right(&mut app, card),
                Vec::<String>::new()
            );
        }
    }

    #[test]
    fn long_ages() {
        assert_eq!(long_age(30), "1 minute");
        assert_eq!(long_age(120), "2 minutes");
        assert_eq!(long_age(3600), "1 hour");
        assert_eq!(long_age(7300), "2 hours");
        assert_eq!(long_age(8 * 86_400), "8 days");
        assert_eq!(long_age(-5), "1 minute");
    }

    #[test]
    fn home_builds_rows_and_opens_reviews() {
        let mut app = testing::app(fixture::demo(NOW));
        testing::settle(&mut app);
        assert_eq!(testing::count::<HomeRow>(&mut app), 4 + 3 + 2);
        let row = testing::find::<HomeRow>(&mut app, |r| r.0.number == 123);
        testing::activate(&mut app, row);
        assert_eq!(
            app.world().resource::<Nav>().screen,
            Screen::Review("rzorzal/clusia#123".parse().unwrap())
        );
    }

    #[test]
    fn sort_chip_and_pages() {
        let mut app = testing::app(fixture::demo(NOW));
        testing::settle(&mut app);
        let sort = testing::find::<SortButton>(&mut app, |s| s.0 == ListId::Assigned);
        testing::activate(&mut app, sort);
        assert_eq!(
            testing::recorded(&mut app),
            [Ask::SetConfig {
                key: "lists.assigned_sort".into(),
                value: "updated".into()
            }]
        );
        let blog =
            testing::find::<ChipButton>(&mut app, |c| c.0.as_deref() == Some("rzorzal/blog"));
        testing::activate(&mut app, blog);
        assert_eq!(
            testing::recorded(&mut app),
            [Ask::SetConfig {
                key: "lists.repository".into(),
                value: "rzorzal/blog".into()
            }]
        );
        let next = testing::find::<PageButton>(&mut app, |p| *p == PageButton(ListId::Assigned, 1));
        testing::activate(&mut app, next);
        testing::settle(&mut app);
        assert_eq!(
            testing::count::<HomeRow>(&mut app),
            4 + 3 + 2,
            "page 2 of Assigned"
        );
    }

    #[test]
    fn typing_filters_live_and_enter_saves() {
        let mut app = testing::app(fixture::demo(NOW));
        testing::settle(&mut app);
        let field = testing::find::<SearchField>(&mut app, |_| true);
        app.world_mut()
            .entity_mut(field)
            .insert(EditableText::new("auth"));
        testing::settle(&mut app);
        assert_eq!(testing::count::<HomeRow>(&mut app), 1);
        app.world_mut().write_message(FieldCommitted {
            entity: field,
            value: "auth".into(),
        });
        app.update();
        assert_eq!(
            testing::recorded(&mut app),
            [Ask::SetConfig {
                key: "lists.filter".into(),
                value: "auth".into()
            }]
        );
    }
}
