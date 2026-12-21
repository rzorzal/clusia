//! *Look here first*: the review's opening section. The changes ranked by risk, each with the
//! reasons it ranks there, a reading time, and what is safe to skim. A row opens Diff at its
//! lines. The daemon ranks from what it already has; no agent turn is spent here.

use bevy::ecs::hierarchy::ChildSpawnerCommands;
use bevy::input_focus::tab_navigation::TabIndex;
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::ui_widgets::{Activate, Button as WidgetButton, ScrollArea, observe};
use clusia_core::PrRef;
use clusia_core::look::LineSpan;
use clusia_view::look::{LOOK_TOP, LookRow, LookView, SKIM_TOP, SkimRow, look_view};

use crate::bridge::{Ask, Asks, Connection, Model};
use crate::fonts::UiFonts;
use crate::review_state::{DiffMode, Phase, ReviewSection, ReviewTabs, Tab};
use crate::screens::review::ReviewSystems;
use crate::screens::review::agent::suggestion::show_file;
use crate::screens::review::diff::show_line;
use crate::screens::review::shell::SectionBody;
use crate::theme::Swatch;
use crate::ui::kit::{
    Clickable, Fill, HoverFill, Stroke, Tone, Type, badge, card, text, wrapped_text,
};
use crate::ui::spinner::spinner;

/// What the section shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LookState {
    /// The daemon has not answered yet.
    Ranking,
    Failed,
    Ready(LookView),
}

pub fn look_state(tab: &Tab) -> LookState {
    match (&tab.ui.look, tab.ui.look_failed) {
        (Some(page), _) => LookState::Ready(look_view(page, LOOK_TOP, SKIM_TOP)),
        (None, true) => LookState::Failed,
        (None, false) => LookState::Ranking,
    }
}

/// The section's content inside `SectionBody`, rebuilt when what it shows changes.
#[derive(Component, Debug)]
pub struct LookRoot {
    pub pr: PrRef,
    built: Option<LookState>,
}

/// A row that opens Diff at its change.
#[derive(Component, Debug, Clone)]
pub struct LookJump {
    pub pr: PrRef,
    pub path: String,
    pub lines: Option<LineSpan>,
}

pub struct LookPlugin;

impl Plugin for LookPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (load_look, fill_look).chain().after(ReviewSystems));
    }
}

/// Asks for the page of each tab that shows it, once per answer that could have changed.
fn load_look(mut tabs: ResMut<ReviewTabs>, model: Res<Model>, mut asks: ResMut<Asks>) {
    if model.connection != Connection::Live {
        return;
    }
    let due: Vec<PrRef> = tabs
        .0
        .iter()
        .filter(|(_, tab)| {
            tab.ui.section == ReviewSection::Look && !tab.ui.look_asked && tab.ready().is_some()
        })
        .map(|(pr, _)| pr.clone())
        .collect();
    for pr in due {
        if let Some(tab) = tabs.0.get_mut(&pr) {
            tab.ui.look_asked = true;
        }
        asks.send(Ask::GetLookFirst(pr));
    }
}

fn fill_look(
    mut commands: Commands,
    tabs: Res<ReviewTabs>,
    fonts: Res<UiFonts>,
    bodies: Query<(Entity, &SectionBody, Option<&Children>)>,
    mut roots: Query<(Entity, &mut LookRoot)>,
) {
    for (entity, body, children) in &bodies {
        let Some(tab) = tabs.0.get(&body.pr) else {
            continue;
        };
        if tab.ui.section != ReviewSection::Look || !matches!(tab.phase, Phase::Ready(_)) {
            continue;
        }
        let want = look_state(tab);
        let existing = children
            .into_iter()
            .flatten()
            .copied()
            .find(|c| roots.contains(*c))
            .and_then(|c| roots.get_mut(c).ok());
        let pr = body.pr.clone();
        match existing {
            Some((_, root)) if root.built.as_ref() == Some(&want) && !fonts.is_changed() => {}
            Some((root_entity, mut root)) => {
                commands.entity(root_entity).despawn_related::<Children>();
                commands
                    .entity(root_entity)
                    .with_children(|p| draw(p, &fonts, &pr, &want));
                root.built = Some(want);
            }
            None => {
                commands.entity(entity).despawn_related::<Children>();
                commands.entity(entity).with_children(|p| {
                    p.spawn((
                        Node {
                            flex_grow: 1.0,
                            width: percent(100),
                            min_height: px(0),
                            flex_direction: FlexDirection::Column,
                            row_gap: px(10),
                            padding: UiRect::axes(px(28), px(20)),
                            overflow: Overflow::scroll_y(),
                            ..default()
                        },
                        ScrollArea,
                        ScrollPosition::default(),
                        LookRoot {
                            pr: pr.clone(),
                            built: Some(want.clone()),
                        },
                    ))
                    .with_children(|c| draw(c, &fonts, &pr, &want));
                });
            }
        }
    }
}

fn draw(p: &mut ChildSpawnerCommands, fonts: &UiFonts, pr: &PrRef, state: &LookState) {
    p.spawn(Node {
        flex_direction: FlexDirection::Column,
        row_gap: px(4),
        flex_shrink: 0.0,
        margin: UiRect::bottom(px(6)),
        ..default()
    })
    .with_children(|h| {
        h.spawn(text(fonts, "Look here first", Type::HEADING));
        match state {
            LookState::Ranking => {
                h.spawn(Node {
                    column_gap: px(8),
                    align_items: AlignItems::Center,
                    ..default()
                })
                .with_children(|r| {
                    r.spawn(spinner());
                    r.spawn(text(fonts, "Ranking the changes…", Type::MUTED));
                });
            }
            LookState::Failed => {
                h.spawn(text(
                    fonts,
                    "The changes could not be ranked. Open the review again to retry.",
                    Type::MUTED,
                ));
            }
            LookState::Ready(v) => {
                h.spawn(text(fonts, v.reading.clone(), Type::MUTED));
                if !v.counts.is_empty() {
                    h.spawn(text(fonts, v.counts.clone(), Type::META));
                }
                if let Some(note) = v.callers_note {
                    h.spawn(text(fonts, note, Type::META));
                }
            }
        }
    });
    let LookState::Ready(v) = state else {
        return;
    };
    for row in &v.ranked {
        ranked_row(p, fonts, pr, row);
    }
    if v.more > 0 {
        p.spawn(text(fonts, format!("{} more in Diff", v.more), Type::META));
    }
    if v.skim.is_empty() {
        return;
    }
    p.spawn(Node {
        flex_direction: FlexDirection::Column,
        row_gap: px(2),
        flex_shrink: 0.0,
        margin: UiRect::top(px(14)),
        ..default()
    })
    .with_children(|h| {
        h.spawn(text(fonts, "Safe to skim", Type::STRONG));
        h.spawn(text(
            fonts,
            "Lockfiles, generated files, renames, docs, tests and formatting.",
            Type::META,
        ));
    });
    p.spawn(card(Node {
        flex_direction: FlexDirection::Column,
        flex_shrink: 0.0,
        padding: px(4).all(),
        ..default()
    }))
    .with_children(|k| {
        for row in &v.skim {
            skim_row(k, fonts, pr, row);
        }
    });
    if v.skim_more > 0 {
        p.spawn(text(
            fonts,
            format!("{} more in Diff", v.skim_more),
            Type::META,
        ));
    }
}

fn jump(pr: &PrRef, path: &str, lines: Option<LineSpan>) -> impl Bundle {
    (
        WidgetButton,
        Hovered::default(),
        TabIndex(0),
        Clickable,
        LookJump {
            pr: pr.clone(),
            path: path.to_string(),
            lines,
        },
        observe(on_jump),
    )
}

fn ranked_row(p: &mut ChildSpawnerCommands, fonts: &UiFonts, pr: &PrRef, row: &LookRow) {
    p.spawn((
        Node {
            flex_shrink: 0.0,
            padding: UiRect::axes(px(14), px(9)),
            column_gap: px(12),
            align_items: AlignItems::Center,
            border: px(1).all(),
            border_radius: BorderRadius::all(px(8)),
            ..default()
        },
        BackgroundColor::default(),
        Fill(Swatch::Surface),
        HoverFill(Swatch::Hover),
        BorderColor::default(),
        Stroke(Swatch::Line),
        jump(pr, &row.path, row.lines),
    ))
    .with_children(|r| {
        r.spawn((
            Node {
                width: px(22),
                flex_shrink: 0.0,
                ..default()
            },
            children![text(
                fonts,
                row.rank.to_string(),
                Type::STRONG.ink(Swatch::Muted)
            )],
        ));
        // The place, its size and its reasons share one line while they fit, and wrap under
        // each other when the window is narrow.
        r.spawn(Node {
            flex_grow: 1.0,
            flex_basis: px(0),
            min_width: px(0),
            column_gap: px(10),
            row_gap: px(6),
            flex_wrap: FlexWrap::Wrap,
            align_items: AlignItems::Center,
            ..default()
        })
        .with_children(|t| {
            t.spawn((
                wrapped_text(fonts, row.place.clone(), Type::MONO.ink(Swatch::Fg)),
                Node {
                    max_width: percent(100),
                    ..default()
                },
            ));
            t.spawn(text(fonts, row.size.clone(), Type::MONO.ink(Swatch::Muted)));
            if let Some(note) = &row.note {
                t.spawn(text(fonts, note.clone(), Type::META));
            }
            for reason in &row.reasons {
                t.spawn(badge(fonts, reason, Tone::Neutral));
            }
        });
    });
}

fn skim_row(p: &mut ChildSpawnerCommands, fonts: &UiFonts, pr: &PrRef, row: &SkimRow) {
    p.spawn((
        Node {
            padding: UiRect::axes(px(10), px(6)),
            column_gap: px(10),
            align_items: AlignItems::Center,
            border_radius: BorderRadius::all(px(6)),
            ..default()
        },
        BackgroundColor::default(),
        Fill(Swatch::Clear),
        HoverFill(Swatch::Hover),
        jump(pr, &row.path, row.lines),
    ))
    .with_children(|r| {
        r.spawn((
            Node {
                flex_grow: 1.0,
                flex_basis: px(0),
                min_width: px(0),
                ..default()
            },
            children![wrapped_text(
                fonts,
                row.place.clone(),
                Type::MONO.ink(Swatch::Fg)
            )],
        ));
        r.spawn(badge(fonts, row.why, Tone::Neutral));
        r.spawn(text(fonts, row.size.clone(), Type::MONO.ink(Swatch::Muted)));
    });
}

/// Opens Diff at the change: the lines of a hunk, or the file. Story and Calls have no lines
/// to show, so the diff opens in Unified.
fn on_jump(activate: On<Activate>, buttons: Query<&LookJump>, mut tabs: ResMut<ReviewTabs>) {
    let Ok(j) = buttons.get(activate.entity) else {
        return;
    };
    let Some(tab) = tabs.0.get_mut(&j.pr) else {
        return;
    };
    jump_to(tab, &j.path, j.lines);
}

pub(crate) fn jump_to(tab: &mut Tab, path: &str, lines: Option<LineSpan>) {
    match tab.ui.mode {
        DiffMode::Story | DiffMode::Calls => tab.ui.mode = DiffMode::Unified,
        DiffMode::Unified | DiffMode::Split => {}
    }
    if !show_line(tab, path, lines.map(|s| (s.start, s.end))) {
        show_file(&mut tab.ui, path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;

    #[test]
    fn the_section_asks_once_draws_a_row_per_change_and_a_row_opens_its_lines() {
        let mut app = testing::demo_review_app();
        let pr = crate::fixture::demo_pr();
        testing::set_section(&mut app, &pr, ReviewSection::Look);
        let asked = |app: &mut App| {
            testing::recorded(app)
                .into_iter()
                .filter(|a| matches!(a, Ask::GetLookFirst(_)))
                .count()
        };
        assert_eq!(asked(&mut app), 1);
        app.update();
        assert_eq!(asked(&mut app), 0, "asked once");
        assert!(testing::shows(&mut app, "Ranking the changes…"));
        let page = crate::fixture::demo_look(&testing::ready(&app, &pr).view, testing::NOW);
        testing::tell(
            &mut app,
            crate::bridge::Tell::Look {
                pr: pr.clone(),
                page: Some(page.clone()),
            },
        );
        testing::settle(&mut app);
        assert_eq!(
            testing::count::<LookJump>(&mut app),
            page.ranked.len().min(LOOK_TOP) + page.skim.len().min(SKIM_TOP)
        );
        assert!(testing::shows(&mut app, "Safe to skim"));
        let top = &page.ranked[0];
        let first =
            testing::find::<LookJump>(&mut app, |j| j.path == top.path && j.lines == top.lines);
        testing::activate(&mut app, first);
        let tab = testing::tab(&app, &pr);
        assert_eq!(tab.ui.section, ReviewSection::Diff);
        assert_eq!(tab.ui.file.as_deref(), Some(top.path.as_str()));
    }

    #[test]
    fn a_tab_with_no_answer_yet_is_ranking_and_a_refusal_says_so() {
        let mut tab = Tab::loading(DiffMode::Unified);
        assert_eq!(look_state(&tab), LookState::Ranking);
        tab.ui.look_failed = true;
        assert_eq!(look_state(&tab), LookState::Failed);
    }

    #[test]
    fn a_row_opens_diff_at_its_lines_and_leaves_story_for_unified() {
        let mut app = testing::demo_review_app();
        let pr = crate::fixture::demo_pr();
        let tab = app
            .world_mut()
            .resource_mut::<ReviewTabs>()
            .0
            .get_mut(&pr)
            .map(|t| {
                t.ui.mode = DiffMode::Story;
                t.ui.section = ReviewSection::Look;
                jump_to(
                    t,
                    "src/auth/refresh.rs",
                    Some(LineSpan { start: 40, end: 44 }),
                );
                t.clone()
            })
            .expect("the demo tab");
        assert_eq!(tab.ui.section, ReviewSection::Diff);
        assert_eq!(tab.ui.mode, DiffMode::Unified);
        assert_eq!(tab.ui.file.as_deref(), Some("src/auth/refresh.rs"));
        assert!(tab.ui.focus_line.is_some());
    }
}
