//! The left column of the System sub-tab: the status card (state, ports, services, network,
//! Start, Stop, Restart) and the card under it (the start command, or what ran when the start
//! failed). Each card is rebuilt only when its view differs from the one it drew, and every
//! click sends what the drawn view holds.

use bevy::input_focus::tab_navigation::TabIndex;
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::text::Underline;
use bevy::ui_widgets::{Activate, Button as WidgetButton, observe};
use clusia_core::PrRef;
use clusia_core::system::{FAILURE_HEADER, PORTS_HEADER};

use super::frame::{Spawner, SystemDetailCard, SystemStatusCard};
use super::network::{NetworkToggle, on_network_toggle};
use super::views::{DetailView, Dot, NetworkRow, StartGate, StatusView, detail_view, status_view};
use super::{SystemModels, system_shown};
use crate::agent_name;
use crate::bridge::{Ask, Asks, Model, SystemAskKind, Toasts};
use crate::clock::Clock;
use crate::fonts::UiFonts;
use crate::platform_open::{OpenUrls, visit_loopback};
use crate::review_state::{Modal, ReviewTabs};
use crate::screens::review::editor::{not_sent, read_only_reason};
use crate::screens::review::tests_tab::TestsModels;
use crate::screens::review::tests_tab::body::{EditRecipe, on_edit_recipe};
use crate::screens::review::tests_tab::plan::SECTION;
use crate::theme::Swatch;
use crate::ui::kit::{
    Clickable, Tone, Type, Variant, badge, button, disabled_button, panel, text, toggle,
    wrapped_text,
};
use crate::ui::spinner::spinner;

/// The status view a card was drawn from: what its clicks send.
#[derive(Component, Debug, Clone, PartialEq)]
pub struct StatusBuilt(pub StatusView);

/// The detail view a card was drawn from.
#[derive(Component, Debug, Clone, PartialEq)]
pub struct DetailBuilt(pub DetailView);

#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct SystemStart(pub PrRef);

#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct SystemStop(pub PrRef);

#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct SystemRestart(pub PrRef);

/// **Ask <agent> to fix the start** and **Ask <agent> why**.
#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct SystemFix(pub PrRef);

/// A port's URL, drawn as a link.
#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct PortLink {
    pub pr: PrRef,
    pub url: String,
}

const SMALL: Type = Type::META;
const AMBER: Type = Type::META.ink(Swatch::Amber);
const FOOT: Type = Type::META.size(11.5);
const CODE: Type = Type::MONO.size(11.5);

/// Builds each card's view and redraws the card only when it differs from the one it drew.
#[allow(clippy::too_many_arguments)]
pub fn fill_status(
    mut commands: Commands,
    systems: Res<SystemModels>,
    tests: Res<TestsModels>,
    clock: Res<Clock>,
    fonts: Res<UiFonts>,
    cards: Query<(Entity, &SystemStatusCard, Option<&StatusBuilt>)>,
) {
    let now = clock.now();
    for (entity, card, built) in &cards {
        let Some(model) = systems.0.get(&card.0).filter(|m| m.view.is_some()) else {
            continue;
        };
        let tests_view = tests.0.get(&card.0).and_then(|t| t.view.as_ref());
        let view = status_view(model, tests_view, now);
        if built.is_some_and(|b| b.0 == view) {
            continue;
        }
        let pr = card.0.clone();
        commands.entity(entity).despawn_related::<Children>();
        commands
            .entity(entity)
            .insert(StatusBuilt(view.clone()))
            .with_children(|c| draw_status(c, &fonts, &pr, &view));
    }
}

#[allow(clippy::too_many_arguments)]
pub fn fill_detail(
    mut commands: Commands,
    systems: Res<SystemModels>,
    tests: Res<TestsModels>,
    tabs: Res<ReviewTabs>,
    model: Res<Model>,
    fonts: Res<UiFonts>,
    mut cards: Query<(Entity, &SystemDetailCard, Option<&DetailBuilt>, &mut Node)>,
) {
    for (entity, card, built, mut node) in &mut cards {
        let Some(system) = systems.0.get(&card.0).filter(|m| m.view.is_some()) else {
            continue;
        };
        let Some(tab) = tabs.0.get(&card.0) else {
            continue;
        };
        let agent = agent_name::of_tab(&model.snapshot, tab);
        let can_edit = tab.ready().is_some_and(|r| r.view.worktree.is_some());
        let tests_view = tests.0.get(&card.0).and_then(|t| t.view.as_ref());
        let view = detail_view(system, tests_view, &agent, can_edit);
        if built.is_some_and(|b| b.0 == view) {
            continue;
        }
        let display = if view == DetailView::None {
            Display::None
        } else {
            Display::Flex
        };
        if node.display != display {
            node.display = display;
        }
        let pr = card.0.clone();
        commands.entity(entity).despawn_related::<Children>();
        commands
            .entity(entity)
            .insert(DetailBuilt(view.clone()))
            .with_children(|c| draw_detail(c, &fonts, &pr, &view));
    }
}

fn dot(p: &mut Spawner, size: f32, swatch: Swatch) {
    p.spawn(panel(
        Node {
            width: px(size),
            height: px(size),
            flex_shrink: 0.0,
            border_radius: BorderRadius::MAX,
            ..default()
        },
        swatch,
    ));
}

fn dot_swatch(d: Dot) -> Swatch {
    match d {
        Dot::Green => Swatch::Green,
        Dot::Amber => Swatch::Amber,
        Dot::Orange => Swatch::Orange,
        Dot::Faint | Dot::Busy => Swatch::Faint,
    }
}

fn row() -> Node {
    Node {
        align_items: AlignItems::Center,
        column_gap: px(8),
        ..default()
    }
}

fn caption(p: &mut Spawner, fonts: &UiFonts, label: &str) {
    p.spawn((
        Node {
            margin: UiRect::top(px(4)),
            ..default()
        },
        children![text(fonts, label.to_string(), SECTION)],
    ));
}

/// A 70 px label column and its value.
fn grid_row(p: &mut Spawner, fonts: &UiFonts, label: &str, value: impl FnOnce(&mut Spawner)) {
    p.spawn(Node {
        column_gap: px(10),
        align_items: AlignItems::FlexStart,
        ..default()
    })
    .with_children(|r| {
        r.spawn((
            Node {
                width: px(70),
                flex_shrink: 0.0,
                ..default()
            },
            children![text(fonts, label.to_string(), SMALL)],
        ));
        r.spawn(Node {
            flex_grow: 1.0,
            min_width: px(0),
            flex_direction: FlexDirection::Column,
            ..default()
        })
        .with_children(value);
    });
}

/// Underlined blue mono text that opens the port's URL.
fn port_link(fonts: &UiFonts, pr: &PrRef, url: &str) -> impl Bundle {
    (
        Node {
            flex_shrink: 1.0,
            min_width: px(0),
            ..default()
        },
        (WidgetButton, Clickable),
        Hovered::default(),
        TabIndex(0),
        PortLink {
            pr: pr.clone(),
            url: url.to_string(),
        },
        observe(on_port_link),
        children![(
            text(
                fonts,
                url.to_string(),
                Type::MONO.size(12.0).ink(Swatch::NetBlue)
            ),
            Underline,
        )],
    )
}

/// The switch drawn faint, for a network that cannot change now: nothing to click.
fn still_toggle(on: bool) -> impl Bundle {
    (
        panel(
            Node {
                width: px(30),
                height: px(18),
                padding: px(2).all(),
                border_radius: BorderRadius::MAX,
                justify_content: if on {
                    JustifyContent::End
                } else {
                    JustifyContent::Start
                },
                flex_shrink: 0.0,
                ..default()
            },
            Swatch::Line,
        ),
        children![panel(
            Node {
                width: px(14),
                height: px(14),
                border_radius: BorderRadius::MAX,
                ..default()
            },
            Swatch::Knob,
        )],
    )
}

fn network_row(p: &mut Spawner, fonts: &UiFonts, pr: &PrRef, network: &NetworkRow) {
    p.spawn(Node {
        justify_content: JustifyContent::SpaceBetween,
        align_items: AlignItems::Center,
        margin: UiRect::top(px(4)),
        ..default()
    })
    .with_children(|r| {
        r.spawn(row()).with_children(|left| {
            if network.enabled {
                left.spawn((
                    toggle(network.on),
                    NetworkToggle(pr.clone()),
                    observe(on_network_toggle),
                ));
            } else {
                left.spawn(still_toggle(network.on));
            }
            left.spawn(text(fonts, "Outbound network", Type::BODY.size(12.0)));
        });
        r.spawn(text(fonts, network.text.clone(), SMALL));
    });
}

fn draw_status(c: &mut Spawner, fonts: &UiFonts, pr: &PrRef, v: &StatusView) {
    c.spawn(row()).with_children(|head| {
        if v.dot == Dot::Busy {
            head.spawn(spinner());
        } else {
            dot(head, 9.0, dot_swatch(v.dot));
        }
        let ink = if v.dot == Dot::Amber {
            Swatch::Amber
        } else {
            Swatch::Fg
        };
        head.spawn(text(fonts, v.title.clone(), Type::HEADING.ink(ink)));
        if !v.detail.is_empty() {
            head.spawn(text(fonts, v.detail.clone(), SMALL));
        }
    });
    if let Some(line) = &v.line {
        c.spawn(wrapped_text(fonts, line.clone(), Type::MUTED.size(12.0)));
    }
    if let Some(note) = &v.note {
        c.spawn(wrapped_text(fonts, note.clone(), AMBER));
    }
    if let Some(rows) = &v.recipe {
        caption(c, fonts, "FROM THE RECIPE");
        for (label, value) in rows {
            grid_row(c, fonts, label, |cell| {
                cell.spawn(wrapped_text(fonts, value.clone(), Type::MONO));
            });
        }
    }
    if !v.ports.is_empty() {
        caption(c, fonts, PORTS_HEADER);
        for port in &v.ports {
            c.spawn(Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(2),
                ..default()
            })
            .with_children(|col| {
                col.spawn(row()).with_children(|r| {
                    r.spawn(text(fonts, port.name.clone(), Type::STRONG.size(12.0)));
                    match &port.url {
                        Some(url) => {
                            r.spawn(port_link(fonts, pr, url));
                        }
                        None => {
                            r.spawn(text(fonts, "not published yet", SMALL));
                        }
                    }
                });
                col.spawn(text(
                    fonts,
                    port.inside.clone(),
                    Type::MONO.ink(Swatch::Faint),
                ));
            });
        }
    }
    if !v.services.is_empty() {
        caption(c, fonts, "SERVICES");
        for service in &v.services {
            c.spawn(Node {
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
                column_gap: px(8),
                ..default()
            })
            .with_children(|r| {
                r.spawn(row()).with_children(|left| {
                    dot(left, 7.0, dot_swatch(service.dot));
                    left.spawn(text(fonts, service.name.clone(), Type::MONO));
                });
                let ink = if service.dot == Dot::Orange {
                    Swatch::Orange
                } else {
                    Swatch::Faint
                };
                r.spawn(text(fonts, service.text.clone(), SMALL.ink(ink)));
            });
        }
    }
    network_row(c, fonts, pr, &v.network);
    if let Some(reason) = &v.reason {
        c.spawn(wrapped_text(fonts, reason.clone(), AMBER));
    }
    if let Some(hint) = &v.hint {
        c.spawn(wrapped_text(fonts, hint.clone(), AMBER));
    }
    draw_buttons(c, fonts, pr, v);
    if let Some(error) = &v.start_error {
        c.spawn(wrapped_text(fonts, error.clone(), AMBER));
    }
    if let Some(foot) = &v.foot {
        c.spawn(wrapped_text(fonts, foot.clone(), FOOT));
    }
}

fn draw_buttons(c: &mut Spawner, fonts: &UiFonts, pr: &PrRef, v: &StatusView) {
    const START: &str = "▶ Start the system";
    if let Some(gate) = v.start {
        c.spawn(Node {
            flex_direction: FlexDirection::Column,
            margin: UiRect::top(px(4)),
            ..default()
        })
        .with_children(|col| match gate {
            StartGate::Send | StartGate::OpenPlan => {
                col.spawn((
                    button(fonts, START, Variant::Primary),
                    SystemStart(pr.clone()),
                    observe(on_start),
                ))
                .entry::<Node>()
                .and_modify(wide);
            }
            StartGate::Disabled => {
                col.spawn(disabled_button(fonts, START))
                    .entry::<Node>()
                    .and_modify(wide);
            }
        });
    }
    if v.stop.is_none() && v.restart.is_none() {
        return;
    }
    c.spawn(Node {
        column_gap: px(8),
        margin: UiRect::top(px(4)),
        ..default()
    })
    .with_children(|r| {
        match v.stop {
            Some(true) => {
                r.spawn((
                    button(fonts, "■ Stop", Variant::Secondary),
                    SystemStop(pr.clone()),
                    observe(on_stop),
                ));
            }
            Some(false) => {
                r.spawn(disabled_button(fonts, "■ Stop"));
            }
            None => {}
        }
        match v.restart {
            Some(true) => {
                r.spawn((
                    button(fonts, "Restart", Variant::Secondary),
                    SystemRestart(pr.clone()),
                    observe(on_restart),
                ));
            }
            Some(false) => {
                r.spawn(disabled_button(fonts, "Restart"));
            }
            None => {}
        }
    });
}

/// A button keeps its content width on its own; Start takes the card's width.
fn wide(mut node: Mut<Node>) {
    node.align_self = AlignSelf::Stretch;
}

fn code_pane(p: &mut Spawner, fonts: &UiFonts, lines: &str) {
    p.spawn(panel(
        Node {
            padding: px(10).all(),
            flex_direction: FlexDirection::Column,
            border_radius: BorderRadius::all(px(6)),
            ..default()
        },
        Swatch::Chrome,
    ))
    .with_child(wrapped_text(fonts, lines.to_string(), CODE));
}

fn links(p: &mut Spawner, fonts: &UiFonts, pr: &PrRef, can_edit: bool, ask: Option<&str>) {
    if !can_edit && ask.is_none() {
        return;
    }
    p.spawn(Node {
        column_gap: px(12),
        flex_wrap: FlexWrap::Wrap,
        margin: UiRect::top(px(4)),
        ..default()
    })
    .with_children(|r| {
        if can_edit {
            r.spawn((
                button(fonts, "Edit recipe", Variant::Link),
                EditRecipe(pr.clone()),
                observe(on_edit_recipe),
            ));
        }
        if let Some(ask) = ask {
            r.spawn((
                button(fonts, ask, Variant::Link),
                SystemFix(pr.clone()),
                observe(on_fix),
            ));
        }
    });
}

fn draw_detail(c: &mut Spawner, fonts: &UiFonts, pr: &PrRef, v: &DetailView) {
    match v {
        DetailView::None => {}
        DetailView::StartCommand {
            approved,
            start,
            env,
            ask_why,
            can_edit,
        } => {
            let label = if *approved {
                "START COMMAND · APPROVED"
            } else {
                "START COMMAND · NOT APPROVED"
            };
            c.spawn(text(fonts, label, SECTION));
            code_pane(c, fonts, start);
            for pair in env {
                c.spawn(Node {
                    column_gap: px(6),
                    flex_wrap: FlexWrap::Wrap,
                    ..default()
                })
                .with_children(|r| {
                    r.spawn(wrapped_text(fonts, pair.clone(), CODE));
                    r.spawn(text(fonts, "(fake)", FOOT));
                });
            }
            links(c, fonts, pr, *can_edit, ask_why.as_deref());
        }
        DetailView::Failure {
            command,
            host,
            exit,
            tail,
            more,
            ask,
            can_edit,
        } => {
            c.spawn(text(fonts, FAILURE_HEADER, SECTION));
            grid_row(c, fonts, "command", |cell| {
                cell.spawn(wrapped_text(fonts, command.clone(), Type::MONO));
            });
            grid_row(c, fonts, "where", |cell| {
                cell.spawn(Node::default()).with_children(|r| {
                    if *host {
                        r.spawn(badge(fonts, "host", Tone::Amber));
                    } else {
                        r.spawn(badge(fonts, "container", Tone::Neutral));
                    }
                });
            });
            grid_row(c, fonts, "exit", |cell| {
                cell.spawn(text(fonts, exit.clone(), Type::MONO.ink(Swatch::Orange)));
            });
            if let Some(tail) = tail {
                code_pane(c, fonts, &tail.join("\n"));
                if *more > 0 {
                    c.spawn(text(fonts, format!("+ {more} more lines"), FOOT));
                }
            }
            links(c, fonts, pr, *can_edit, Some(ask));
        }
    }
}

fn drawn_status<'a>(
    cards: &'a Query<(&SystemStatusCard, &StatusBuilt)>,
    pr: &PrRef,
) -> Option<&'a StatusView> {
    cards.iter().find(|(c, _)| &c.0 == pr).map(|(_, b)| &b.0)
}

#[allow(clippy::too_many_arguments)]
fn on_start(
    activate: On<Activate>,
    buttons: Query<&SystemStart>,
    cards: Query<(&SystemStatusCard, &StatusBuilt)>,
    mut tabs: ResMut<ReviewTabs>,
    app_model: Res<Model>,
    mut systems: ResMut<SystemModels>,
    mut tests: ResMut<TestsModels>,
    mut toasts: ResMut<Toasts>,
    time: Res<Time>,
    mut asks: ResMut<Asks>,
) {
    let Ok(SystemStart(pr)) = buttons.get(activate.entity) else {
        return;
    };
    let Some(drawn) = drawn_status(&cards, pr) else {
        return;
    };
    let gate = drawn.start;
    let hash = drawn.recipe_hash.clone();
    if !matches!(gate, Some(StartGate::Send | StartGate::OpenPlan)) {
        return;
    }
    let Some(model) = systems.0.get_mut(pr) else {
        return;
    };
    if model.pending.is_some() {
        return;
    }
    if let Some(reason) = read_only_reason(&tabs, &app_model, pr) {
        return not_sent(&mut toasts, &time, reason);
    }
    model.start_error = None;
    model.start_after_setup = None;
    model.touch();
    match gate {
        Some(StartGate::Send) => {
            let Some(recipe_hash) = hash else {
                return;
            };
            asks.send(Ask::StartSystem {
                pr: pr.clone(),
                recipe_hash,
            });
            model.sent_view_ask(SystemAskKind::Start);
        }
        Some(StartGate::OpenPlan) => {
            let Some(tests) = tests.0.get_mut(pr).filter(|t| system_shown(t)) else {
                return;
            };
            tests.open_system_plan();
            if tests.plan.is_some()
                && let Some(tab) = tabs.0.get_mut(pr)
                && tab.ui.modal.is_none()
            {
                tab.ui.modal = Some(Modal::TestSetup);
            }
        }
        _ => {}
    }
}

fn on_stop(
    activate: On<Activate>,
    buttons: Query<&SystemStop>,
    cards: Query<(&SystemStatusCard, &StatusBuilt)>,
    mut systems: ResMut<SystemModels>,
    mut asks: ResMut<Asks>,
) {
    let Ok(SystemStop(pr)) = buttons.get(activate.entity) else {
        return;
    };
    if drawn_status(&cards, pr).and_then(|v| v.stop) != Some(true) {
        return;
    }
    let Some(model) = systems.0.get_mut(pr) else {
        return;
    };
    if model.pending == Some(SystemAskKind::Stop) {
        return;
    }
    asks.send(Ask::StopSystem(pr.clone()));
    model.sent_view_ask(SystemAskKind::Stop);
}

#[allow(clippy::too_many_arguments)]
fn on_restart(
    activate: On<Activate>,
    buttons: Query<&SystemRestart>,
    cards: Query<(&SystemStatusCard, &StatusBuilt)>,
    tabs: Res<ReviewTabs>,
    app_model: Res<Model>,
    mut systems: ResMut<SystemModels>,
    mut toasts: ResMut<Toasts>,
    time: Res<Time>,
    mut asks: ResMut<Asks>,
) {
    let Ok(SystemRestart(pr)) = buttons.get(activate.entity) else {
        return;
    };
    let Some(drawn) = drawn_status(&cards, pr) else {
        return;
    };
    if drawn.restart != Some(true) {
        return;
    }
    let Some(recipe_hash) = drawn.recipe_hash.clone() else {
        return;
    };
    let Some(model) = systems.0.get_mut(pr) else {
        return;
    };
    if model.pending.is_some() {
        return;
    }
    if let Some(reason) = read_only_reason(&tabs, &app_model, pr) {
        return not_sent(&mut toasts, &time, reason);
    }
    asks.send(Ask::RestartSystem {
        pr: pr.clone(),
        recipe_hash,
    });
    model.sent_view_ask(SystemAskKind::Restart);
}

#[allow(clippy::too_many_arguments)]
fn on_fix(
    activate: On<Activate>,
    buttons: Query<&SystemFix>,
    tabs: Res<ReviewTabs>,
    app_model: Res<Model>,
    mut systems: ResMut<SystemModels>,
    mut toasts: ResMut<Toasts>,
    time: Res<Time>,
    mut asks: ResMut<Asks>,
) {
    let Ok(SystemFix(pr)) = buttons.get(activate.entity) else {
        return;
    };
    let Some(model) = systems.0.get_mut(pr) else {
        return;
    };
    if model.fixing {
        return;
    }
    if let Some(reason) = read_only_reason(&tabs, &app_model, pr) {
        return not_sent(&mut toasts, &time, reason);
    }
    asks.send(Ask::FixSystem(pr.clone()));
    model.sent_view_ask(SystemAskKind::Fix);
}

/// Opens a port's URL, only when the drawn status card lists it.
fn on_port_link(
    activate: On<Activate>,
    links: Query<&PortLink>,
    cards: Query<(&SystemStatusCard, &StatusBuilt)>,
    recorder: Option<ResMut<OpenUrls>>,
) {
    let Ok(link) = links.get(activate.entity) else {
        return;
    };
    let allowed: Vec<String> = drawn_status(&cards, &link.pr)
        .map(|v| v.ports.iter().filter_map(|p| p.url.clone()).collect())
        .unwrap_or_default();
    visit_loopback(recorder, &link.url, &allowed);
}

#[cfg(test)]
mod tests;
