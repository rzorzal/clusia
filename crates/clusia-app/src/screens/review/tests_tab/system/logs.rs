//! The Logs card: one tab per process, **Follow** and **Copy**, and the pane of the shown
//! process. The tabs are rebuilt only when they or Follow change; the pane keeps one text whose
//! content is written in place when the shown process's lines move, so a batch for another
//! process does nothing here. Log lines come from the pull request's running code: they are
//! drawn as plain text, already printable and cut by the view.

use bevy::clipboard::Clipboard;
use bevy::input_focus::tab_navigation::TabIndex;
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::text::TextSpan;
use bevy::ui_widgets::{Activate, Button as WidgetButton, ScrollArea, observe};
use clusia_core::PrRef;
use clusia_core::system::LOGS_EMPTY;

use super::frame::{Spawner, SystemLogsCard};
use super::views::{LogTabView, LogsCardView, logs_view};
use super::{SystemModel, SystemModels};
use crate::bridge::{TOAST_SECS, Toast, Toasts};
use crate::fonts::UiFonts;
use crate::screens::review::tests_tab::detail::LogEnd;
use crate::theme::Swatch;
use crate::ui::kit::{
    Clickable, Fill, HoverFill, Ink, Stroke, Type, Variant, button, font, panel, text, toggle,
};
use crate::ui::markdown::build::{CopiedText, copy_text};

/// A Logs card whose head and pane were spawned.
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct LogsFramed;

/// The card's head: "Logs", the tabs, Follow and Copy.
#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct LogHead(pub PrRef);

/// What the head was drawn from.
#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct LogTabsBuilt {
    pub tabs: Vec<LogTabView>,
    pub follow: bool,
    pub empty: bool,
}

#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct LogTab {
    pub pr: PrRef,
    pub id: String,
}

#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct FollowToggle(pub PrRef);

#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct CopyLogs(pub PrRef);

/// The block that scrolls; it carries `LogEnd` while Follow is on.
#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct LogPane(pub PrRef);

/// The one text of the pane.
#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct LogText(pub PrRef);

/// What the pane was drawn from: the run, the shown process and its log's version.
#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct LogPaneBuilt {
    pub lines_version: u64,
    pub shown: Option<String>,
    pub run: u64,
    pub empty: bool,
}

/// What **Copy** puts on the clipboard: the lines the pane was drawn with.
#[derive(Component, Debug, Clone, PartialEq, Eq, Default)]
pub struct LogCopy {
    pub text: String,
    pub count: usize,
}

const TAB: Type = Type::MUTED.size(12.0);
const PANE: Type = Type::MONO.size(11.5).ink(Swatch::Fg);
const FAINT: Type = Type::MONO.size(11.5).ink(Swatch::Faint);

fn earlier_line(earlier: usize) -> String {
    format!("… {earlier} earlier lines not shown")
}

/// Every line the pane draws, each with whether it is faint: the "earlier" line first, then
/// the log, its markers faint.
fn pane_lines(view: &LogsCardView) -> Vec<(String, bool)> {
    let mut out = Vec::with_capacity(view.lines.len() + 1);
    if view.earlier > 0 {
        out.push((earlier_line(view.earlier), true));
    }
    out.extend(
        view.lines
            .iter()
            .enumerate()
            .map(|(i, l)| (l.clone(), view.markers.contains(&i))),
    );
    out
}

/// The pane's whole text.
pub fn pane_text(view: &LogsCardView) -> String {
    pane_lines(view)
        .into_iter()
        .map(|(l, _)| l)
        .collect::<Vec<_>>()
        .join("\n")
}

/// The pane's text in runs of lines that share an ink; joined they are `pane_text`.
pub fn pane_runs(view: &LogsCardView) -> Vec<(String, bool)> {
    let mut runs: Vec<(String, bool)> = Vec::new();
    for (line, faint) in pane_lines(view) {
        match runs.last_mut() {
            Some((run, f)) if *f == faint => {
                run.push('\n');
                run.push_str(&line);
            }
            Some((run, _)) => {
                run.push('\n');
                runs.push((line, faint));
            }
            None => runs.push((line, faint)),
        }
    }
    if runs.is_empty() {
        runs.push((String::new(), false));
    }
    runs
}

/// What **Copy** copies: the drawn log lines, markers included, without the "earlier" line.
pub fn copy_payload(view: &LogsCardView) -> String {
    view.lines.join("\n")
}

pub fn copy_count(view: &LogsCardView) -> usize {
    view.lines.len()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FollowChange {
    Add,
    Remove,
    Keep,
}

pub fn follow_wanted(follow: bool, has_end: bool) -> FollowChange {
    match (follow, has_end) {
        (true, false) => FollowChange::Add,
        (false, true) => FollowChange::Remove,
        _ => FollowChange::Keep,
    }
}

/// Spawns the head and the pane of each new Logs card; `fill_log_tabs` and `fill_log_pane`
/// draw them.
pub fn frame_logs(
    mut commands: Commands,
    cards: Query<(Entity, &SystemLogsCard), Without<LogsFramed>>,
) {
    for (entity, card) in &cards {
        let pr = card.0.clone();
        commands
            .entity(entity)
            .insert(LogsFramed)
            .with_children(|c| {
                c.spawn((
                    Node {
                        align_items: AlignItems::Center,
                        column_gap: px(10),
                        ..default()
                    },
                    LogHead(pr.clone()),
                ));
                c.spawn((
                    Node {
                        flex_grow: 1.0,
                        min_height: px(0),
                        flex_direction: FlexDirection::Column,
                        padding: UiRect::axes(px(10), px(8)),
                        border: px(1).all(),
                        border_radius: BorderRadius::all(px(6)),
                        overflow: Overflow::scroll_y(),
                        ..default()
                    },
                    BackgroundColor::default(),
                    Fill(Swatch::Chrome),
                    BorderColor::default(),
                    Stroke(Swatch::Line),
                    ScrollArea,
                    ScrollPosition::default(),
                    LogPane(pr),
                    LogCopy::default(),
                ));
            });
    }
}

/// Draws each head from its tabs and Follow, only when they changed.
pub fn fill_log_tabs(
    mut commands: Commands,
    systems: Res<SystemModels>,
    fonts: Res<UiFonts>,
    mut heads: Query<(Entity, &LogHead, Option<&LogTabsBuilt>, &mut Node)>,
) {
    for (entity, head, built, mut node) in &mut heads {
        let Some(model) = systems.0.get(&head.0).filter(|m| m.view.is_some()) else {
            continue;
        };
        let view = logs_view(model);
        let want = LogTabsBuilt {
            tabs: view.tabs,
            follow: view.follow,
            empty: view.empty,
        };
        if built == Some(&want) {
            continue;
        }
        let display = if want.empty {
            Display::None
        } else {
            Display::Flex
        };
        if node.display != display {
            node.display = display;
        }
        let pr = head.0.clone();
        commands.entity(entity).despawn_related::<Children>();
        commands
            .entity(entity)
            .insert(want.clone())
            .with_children(|h| draw_head(h, &fonts, &pr, &want));
    }
}

fn draw_head(h: &mut Spawner, fonts: &UiFonts, pr: &PrRef, built: &LogTabsBuilt) {
    if built.empty {
        return;
    }
    h.spawn(text(fonts, "Logs", Type::STRONG));
    h.spawn(Node {
        column_gap: px(2),
        align_items: AlignItems::Center,
        flex_wrap: FlexWrap::Wrap,
        min_width: px(0),
        ..default()
    })
    .with_children(|tabs| {
        for tab in &built.tabs {
            let (fill, hover, t) = if tab.selected {
                (Swatch::Chrome, Swatch::Chrome, Type::STRONG.size(12.0))
            } else {
                (Swatch::Clear, Swatch::Hover, TAB)
            };
            tabs.spawn((
                Node {
                    padding: UiRect::axes(px(9), px(4)),
                    column_gap: px(5),
                    align_items: AlignItems::Center,
                    border_radius: BorderRadius::all(px(5)),
                    ..default()
                },
                BackgroundColor::default(),
                Fill(fill),
                HoverFill(hover),
                (WidgetButton, Clickable),
                Hovered::default(),
                TabIndex(0),
                LogTab {
                    pr: pr.clone(),
                    id: tab.id.clone(),
                },
                observe(on_log_tab),
            ))
            .with_children(|b| {
                b.spawn(text(fonts, tab.label.clone(), t));
                if tab.bad {
                    b.spawn(panel(
                        Node {
                            width: px(6),
                            height: px(6),
                            border_radius: BorderRadius::MAX,
                            ..default()
                        },
                        Swatch::Orange,
                    ));
                }
            });
        }
    });
    h.spawn(Node {
        flex_grow: 1.0,
        ..default()
    });
    h.spawn(Node {
        column_gap: px(6),
        align_items: AlignItems::Center,
        ..default()
    })
    .with_children(|f| {
        f.spawn((
            toggle(built.follow),
            FollowToggle(pr.clone()),
            observe(on_follow),
        ));
        f.spawn(text(fonts, "Follow", Type::BODY.size(12.0)));
    });
    h.spawn((
        button(fonts, "Copy", Variant::Link),
        CopyLogs(pr.clone()),
        observe(on_copy_logs),
    ));
}

fn pane_key(model: &SystemModel) -> LogPaneBuilt {
    let shown = model.shown_process().map(str::to_string);
    let lines_version = shown
        .as_deref()
        .and_then(|id| model.log_for(id))
        .map_or(0, |l| l.version);
    LogPaneBuilt {
        lines_version,
        shown,
        run: model.run_gen,
        empty: model.view.as_ref().is_none_or(|v| v.processes.is_empty()),
    }
}

fn span(fonts: &UiFonts, line: String, faint: bool) -> impl Bundle {
    let t = if faint { FAINT } else { PANE };
    (
        TextSpan::new(line),
        font(fonts, t),
        TextColor::default(),
        Ink(t.ink),
    )
}

/// Draws each pane when the shown process's lines, the shown process or the run changed: the
/// text is written in place while the same process stays shown; its children are spawned again
/// only when another process is shown or the card turns empty or not.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn fill_log_pane(
    mut commands: Commands,
    systems: Res<SystemModels>,
    fonts: Res<UiFonts>,
    mut panes: Query<(
        Entity,
        &LogPane,
        Option<&LogPaneBuilt>,
        &mut LogCopy,
        &mut Node,
        &mut Fill,
        &mut Stroke,
    )>,
    mut texts: Query<(Entity, &LogText, &mut Text, &mut Ink, Option<&Children>)>,
    mut spans: Query<(&mut TextSpan, &mut Ink), Without<LogText>>,
) {
    for (entity, pane, built, mut copy, mut node, mut fill, mut stroke) in &mut panes {
        let Some(model) = systems.0.get(&pane.0).filter(|m| m.view.is_some()) else {
            continue;
        };
        let key = pane_key(model);
        if built == Some(&key) {
            continue;
        }
        let view = logs_view(model);
        let want = LogCopy {
            text: copy_payload(&view),
            count: copy_count(&view),
        };
        if *copy != want {
            *copy = want;
        }
        let runs = pane_runs(&view);
        let same_shape = built.is_some_and(|b| b.shown == key.shown && b.empty == key.empty);
        commands.entity(entity).insert(key.clone());
        if same_shape
            && let Some((text_entity, _, text, ink, children)) =
                texts.iter_mut().find(|(_, t, ..)| t.0 == pane.0)
        {
            write_runs(
                &mut commands,
                &fonts,
                text_entity,
                &runs,
                (text, ink),
                children,
                &mut spans,
            );
            continue;
        }
        let (want_fill, want_stroke, justify) = if key.empty {
            (Swatch::Clear, Swatch::Clear, JustifyContent::Center)
        } else {
            (Swatch::Chrome, Swatch::Line, JustifyContent::Start)
        };
        if fill.0 != want_fill {
            fill.0 = want_fill;
        }
        if stroke.0 != want_stroke {
            stroke.0 = want_stroke;
        }
        let align = if key.empty {
            AlignItems::Center
        } else {
            AlignItems::Stretch
        };
        if node.justify_content != justify || node.align_items != align {
            node.justify_content = justify;
            node.align_items = align;
        }
        let pr = pane.0.clone();
        commands.entity(entity).despawn_related::<Children>();
        commands.entity(entity).with_children(|p| {
            if key.empty {
                p.spawn(text(&fonts, LOGS_EMPTY, Type::META));
                return;
            }
            let (first, faint) = runs[0].clone();
            let t = if faint { FAINT } else { PANE };
            let mut log = p.spawn((
                text(&fonts, first, t),
                TextLayout::linebreak(bevy::text::LineBreak::WordOrCharacter),
                LogText(pr),
            ));
            log.with_children(|s| {
                for (run, faint) in runs.iter().skip(1) {
                    s.spawn(span(&fonts, run.clone(), *faint));
                }
            });
        });
    }
}

/// Writes the runs into the pane's text and its spans, each only where it differs; spans are
/// spawned again only when the runs' count or inks changed.
fn write_runs(
    commands: &mut Commands,
    fonts: &UiFonts,
    entity: Entity,
    runs: &[(String, bool)],
    (mut text, mut ink): (Mut<Text>, Mut<Ink>),
    children: Option<&Children>,
    spans: &mut Query<(&mut TextSpan, &mut Ink), Without<LogText>>,
) {
    let ink_of = |faint: bool| if faint { FAINT.ink } else { PANE.ink };
    let (first, faint) = &runs[0];
    if text.0 != *first {
        text.0 = first.clone();
    }
    if ink.0 != ink_of(*faint) {
        ink.0 = ink_of(*faint);
    }
    let rest = &runs[1..];
    let held: Vec<Entity> = children.map(|c| c.to_vec()).unwrap_or_default();
    let same = held.len() == rest.len()
        && held
            .iter()
            .zip(rest)
            .all(|(e, (_, faint))| spans.get(*e).is_ok_and(|(_, ink)| ink.0 == ink_of(*faint)));
    if same {
        for (e, (run, _)) in held.iter().zip(rest) {
            if let Ok((mut span, _)) = spans.get_mut(*e)
                && span.0 != *run
            {
                span.0 = run.clone();
            }
        }
        return;
    }
    commands.entity(entity).despawn_related::<Children>();
    commands.entity(entity).with_children(|s| {
        for (run, faint) in rest {
            s.spawn(span(fonts, run.clone(), *faint));
        }
    });
}

/// Puts `LogEnd` on a pane while Follow is on, and takes it off when it is turned off; the
/// Tests tab's `follow_log` keeps a pane that has it at its end.
pub(in crate::screens::review::tests_tab) fn follow_scroll(
    mut commands: Commands,
    systems: Res<SystemModels>,
    panes: Query<(Entity, &LogPane, Has<LogEnd>)>,
) {
    for (entity, pane, has_end) in &panes {
        let follow = systems
            .0
            .get(&pane.0)
            .is_some_and(|m| m.follow && m.view.as_ref().is_some_and(|v| !v.processes.is_empty()));
        match follow_wanted(follow, has_end) {
            FollowChange::Add => {
                commands.entity(entity).insert(LogEnd::default());
            }
            FollowChange::Remove => {
                commands.entity(entity).remove::<LogEnd>();
            }
            FollowChange::Keep => {}
        }
    }
}

fn on_log_tab(activate: On<Activate>, tabs: Query<&LogTab>, mut systems: ResMut<SystemModels>) {
    let Ok(LogTab { pr, id }) = tabs.get(activate.entity) else {
        return;
    };
    let Some(model) = systems.0.get_mut(pr) else {
        return;
    };
    if model.shown_process() != Some(id.as_str()) || model.log_tab.as_deref() != Some(id) {
        model.log_tab = Some(id.clone());
        model.touch();
    }
}

fn on_follow(
    activate: On<Activate>,
    toggles: Query<&FollowToggle>,
    mut systems: ResMut<SystemModels>,
) {
    let Ok(FollowToggle(pr)) = toggles.get(activate.entity) else {
        return;
    };
    if let Some(model) = systems.0.get_mut(pr) {
        model.follow = !model.follow;
        model.touch();
    }
}

fn on_copy_logs(
    activate: On<Activate>,
    buttons: Query<&CopyLogs>,
    panes: Query<(&LogPane, &LogCopy)>,
    recorder: Option<ResMut<CopiedText>>,
    clipboard: Option<ResMut<Clipboard>>,
    mut toasts: ResMut<Toasts>,
    time: Res<Time>,
) {
    let Ok(CopyLogs(pr)) = buttons.get(activate.entity) else {
        return;
    };
    let Some((_, copy)) = panes.iter().find(|(p, _)| &p.0 == pr) else {
        return;
    };
    copy_text(recorder, clipboard, &copy.text);
    toasts.0.push(Toast {
        text: format!("Copied {} lines", copy.count),
        warning: false,
        until: time.elapsed_secs_f64() + TOAST_SECS,
    });
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    fn view(lines: &[&str], markers: &[usize], earlier: usize) -> LogsCardView {
        LogsCardView {
            tabs: Vec::new(),
            follow: true,
            earlier,
            lines: lines.iter().map(|l| l.to_string()).collect(),
            markers: markers.iter().copied().collect::<BTreeSet<_>>(),
            empty: false,
        }
    }

    #[test]
    fn the_pane_text_is_the_drawn_lines() {
        let v = view(&["a", "… 3 lines skipped …", "b"], &[1], 0);
        assert_eq!(pane_text(&v), v.lines.join("\n"));
        let v = view(&["a", "… 3 lines skipped …", "b"], &[1], 7);
        assert_eq!(
            pane_text(&v),
            format!("… 7 earlier lines not shown\n{}", v.lines.join("\n"))
        );
        let runs = pane_runs(&v);
        assert_eq!(
            runs.iter().map(|(r, _)| r.as_str()).collect::<String>(),
            pane_text(&v),
            "the runs join into the text"
        );
        assert_eq!(
            runs.iter().map(|(_, f)| *f).collect::<Vec<_>>(),
            vec![true, false, true, false]
        );
    }

    #[test]
    fn copy_text_excludes_the_earlier_line_and_keeps_markers() {
        let v = view(&["a", "… 3 lines skipped …", "b"], &[1], 7);
        assert_eq!(copy_payload(&v), "a\n… 3 lines skipped …\nb");
        assert_eq!(copy_count(&v), 3);
    }

    #[test]
    fn a_follow_toggle_adds_and_removes_log_end() {
        assert_eq!(follow_wanted(true, false), FollowChange::Add);
        assert_eq!(follow_wanted(false, true), FollowChange::Remove);
        assert_eq!(follow_wanted(true, true), FollowChange::Keep);
        assert_eq!(follow_wanted(false, false), FollowChange::Keep);
    }
}
