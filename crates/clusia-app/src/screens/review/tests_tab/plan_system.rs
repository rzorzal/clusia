//! The SYSTEM section of the setup plan: what the recipe's system would start, how, and what it
//! may reach, drawn in both modes of the plan modal; the approval the System mode sends; and the
//! one deferred start that *Approve and start* leaves behind.
//!
//! Every string of the section comes from the recipe: it is made printable before it is kept and
//! drawn as plain text, never as markdown or a link, and never cut, so the reviewer approves the
//! whole of it.

use bevy::prelude::*;
use bevy::ui_widgets::observe;
use clusia_core::PrRef;
use clusia_core::printable::{printable, printable_lines};
use clusia_core::system::{
    ENDPOINTS_PLAN_NOTE, SYSTEM_PLAN_FOOTER, SYSTEM_PLAN_HEADER, SystemState, SystemSupport,
    VARIABLES_NOTE, endpoints_plan_text, network_plan_text, ports_plan_text,
};
use clusia_core::tests::{Approve, STEP_SYSTEM, STEP_TESTS, SetupPlan, StepState};

use super::plan::{
    PlanView, RowKind, SECTION, Spawner, StepRow, SystemCheckBox, labelled, on_toggle_system,
    step_rows,
};
use super::system::{SystemModel, SystemModels, system_key};
use super::{PlanMode, TabState, TestsModel, TestsModels};
use crate::bridge::{Ask, Asks, Connection, Model, SystemAskKind};
use crate::fonts::UiFonts;
use crate::review_state::ReviewTabs;
use crate::theme::Swatch;
use crate::ui::kit::{
    Clickable, HoverFill, Type, checkbox, disabled_checkbox, text, toggle, wrapped_text,
};

/// The width of the section's label column.
const LABEL_WIDTH: f32 = 110.0;

/// The SYSTEM section as the plan modal draws it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct SystemSection {
    /// `printable_lines`.
    pub start: String,
    /// `printable_lines`.
    pub health: Option<String>,
    /// `api 8080, admin 9090`.
    pub ports: String,
    /// `→ free ports on 127.0.0.1 only`.
    pub ports_note: String,
    /// `NAME=value  NAME=value`, each part `printable`; `None` without variables.
    pub variables: Option<String>,
    pub services: Option<String>,
    pub network: bool,
    /// What the network setting means, without its leading "Outbound network ".
    pub network_text: String,
    /// The caption and the ids joined by " · "; `None` without endpoints.
    pub endpoints: Option<(String, String)>,
    /// The system's own steps, unchecked; the plan view checks them.
    pub steps: Vec<StepRow>,
    pub approved: bool,
    /// `printable_lines`.
    pub blocked: Option<String>,
}

impl SystemSection {
    /// The system steps an approval may name: none while the system is blocked.
    pub(super) fn approvable(&self) -> impl Iterator<Item = &StepRow> {
        self.steps
            .iter()
            .filter(move |s| self.blocked.is_none() && s.kind == RowKind::Approvable)
    }

    /// Whether `STEP_SYSTEM` may be named.
    pub(super) fn open(&self) -> bool {
        self.blocked.is_none()
    }
}

pub(super) fn system_section(plan: &SetupPlan) -> Option<SystemSection> {
    let system = plan.system.as_ref()?;
    let mut ports = system.ports.clone();
    for port in &mut ports {
        port.name = printable(&port.name);
    }
    let ports_text = ports_plan_text(&ports);
    let (ports, ports_note) = match ports_text.find(" →") {
        Some(at) => (
            ports_text[..at].to_string(),
            ports_text[at + 1..].to_string(),
        ),
        None => (ports_text.clone(), String::new()),
    };
    let variables = (!system.env.is_empty()).then(|| {
        system
            .env
            .iter()
            .map(|(k, v)| format!("{}={}", printable(k), printable(v)))
            .collect::<Vec<_>>()
            .join("  ")
    });
    let services = (!system.services.is_empty()).then(|| {
        system
            .services
            .iter()
            .map(|s| printable(s))
            .collect::<Vec<_>>()
            .join(", ")
    });
    let network_text = network_plan_text(system.network);
    let network_text = network_text
        .strip_prefix("Outbound network ")
        .unwrap_or(network_text)
        .to_string();
    let endpoints = (!system.endpoints.is_empty()).then(|| {
        (
            endpoints_plan_text(system.endpoints.len()),
            system
                .endpoints
                .iter()
                .map(|id| printable(id))
                .collect::<Vec<_>>()
                .join(" · "),
        )
    });
    let steps = step_rows(
        &SetupPlan {
            steps: system.steps.clone(),
            commands: Vec::new(),
            system: None,
            ..plan.clone()
        },
        |_| false,
    );
    Some(SystemSection {
        start: printable_lines(&system.start),
        health: system.health.as_deref().map(printable_lines),
        ports,
        ports_note,
        variables,
        services,
        network: system.network,
        network_text,
        endpoints,
        steps,
        approved: system.approved,
        blocked: system.blocked.as_deref().map(printable_lines),
    })
}

/// What the System mode approves: the checked approvable steps it drew, the plan's first, the
/// test commands when their block was drawn, and the system.
pub(super) fn system_approval(view: &PlanView) -> Approve {
    let mut ids: Vec<String> = view
        .approvable()
        .chain(view.system.iter().flat_map(SystemSection::approvable))
        .filter(|s| s.checked)
        .map(|s| s.id.clone())
        .collect();
    if !view.commands_approved {
        ids.push(STEP_TESTS.to_string());
    }
    ids.push(STEP_SYSTEM.to_string());
    Approve::Steps(ids)
}

/// Draws the section. `with_checkbox` leads its caption with the box that names the system with
/// the rest (the Tests mode); `focused` gives that box keyboard focus back after a redraw.
pub(super) fn draw_section(
    body: &mut Spawner,
    fonts: &UiFonts,
    view: &PlanView,
    section: &SystemSection,
    with_checkbox: Option<&PrRef>,
    focused: bool,
) {
    body.spawn(Node {
        column_gap: px(8),
        align_items: AlignItems::Center,
        margin: UiRect::top(px(16)),
        ..default()
    })
    .with_children(|caption| {
        if let Some(pr) = with_checkbox {
            if section.open() {
                let mut b = caption.spawn((
                    checkbox(view.system_checked),
                    SystemCheckBox(pr.clone()),
                    observe(on_toggle_system),
                ));
                if focused {
                    b.insert(super::plan::Refocus);
                }
            } else {
                caption.spawn(disabled_checkbox(false));
            }
        }
        caption.spawn(text(fonts, SYSTEM_PLAN_HEADER, SECTION));
    });
    if let Some(blocked) = &section.blocked {
        body.spawn(wrapped_text(
            fonts,
            blocked.clone(),
            Type::BODY.ink(Swatch::Orange),
        ));
    }
    let mono = Type::MONO.ink(Swatch::Fg);
    // The grid's rows sit closer than the body's.
    body.spawn(Node {
        flex_direction: FlexDirection::Column,
        ..default()
    })
    .with_children(|grid| {
        labelled(grid, fonts, "Start", LABEL_WIDTH, |c| {
            c.spawn(wrapped_text(fonts, section.start.clone(), mono));
        });
        if let Some(health) = &section.health {
            labelled(grid, fonts, "Health", LABEL_WIDTH, |c| {
                c.spawn(wrapped_text(fonts, health.clone(), mono));
            });
        }
        labelled(grid, fonts, "Ports", LABEL_WIDTH, |c| {
            inline(c, |l| {
                l.spawn(wrapped_text(fonts, section.ports.clone(), mono));
                l.spawn(wrapped_text(fonts, section.ports_note.clone(), Type::META));
            });
        });
        if let Some(vars) = &section.variables {
            labelled(grid, fonts, "Variables", LABEL_WIDTH, |c| {
                inline(c, |l| {
                    l.spawn(wrapped_text(fonts, vars.clone(), mono));
                    l.spawn(text(fonts, VARIABLES_NOTE, Type::META));
                });
            });
        }
        if let Some(services) = &section.services {
            labelled(grid, fonts, "Services", LABEL_WIDTH, |c| {
                c.spawn(wrapped_text(fonts, services.clone(), mono));
            });
        }
        labelled(grid, fonts, "Network", LABEL_WIDTH, |c| {
            inline(c, |l| {
                // The setting is changed on the System sub-tab, after the system started.
                l.spawn((toggle(section.network), PlanNetworkToggle))
                    .remove::<(
                        bevy::ui_widgets::Button,
                        Clickable,
                        HoverFill,
                        bevy::picking::hover::Hovered,
                        bevy::input_focus::tab_navigation::TabIndex,
                    )>();
                l.spawn(text(fonts, "Outbound network", Type::BODY));
                l.spawn(wrapped_text(
                    fonts,
                    section.network_text.clone(),
                    Type::META,
                ));
            });
        });
    });
    if let Some((caption, ids)) = &section.endpoints {
        body.spawn(Node {
            margin: UiRect::top(px(10)),
            ..default()
        })
        .with_child(text(fonts, caption.clone(), SECTION));
        inline(body, |l| {
            l.spawn(wrapped_text(fonts, ids.clone(), mono));
            l.spawn(wrapped_text(
                fonts,
                format!("— {ENDPOINTS_PLAN_NOTE}"),
                Type::META,
            ));
        });
    }
    body.spawn(Node {
        margin: UiRect::top(px(8)),
        ..default()
    })
    .with_child(wrapped_text(
        fonts,
        SYSTEM_PLAN_FOOTER,
        Type::MUTED.size(12.0),
    ));
}

/// The section's read-only network switch.
#[derive(Component, Debug, Clone, Copy)]
pub struct PlanNetworkToggle;

/// Parts of one line that wrap as a whole when the line is too narrow.
fn inline(c: &mut Spawner, content: impl FnOnce(&mut Spawner)) {
    c.spawn(Node {
        flex_wrap: FlexWrap::Wrap,
        column_gap: px(8),
        row_gap: px(2),
        align_items: AlignItems::Center,
        min_width: px(0),
        ..default()
    })
    .with_children(content);
}

/// What a start that waits for its setup does now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum StartAfter {
    Wait,
    Send,
    Drop,
}

/// Whether the start that *Approve and start* left behind goes now, waits, or is given up.
/// `tab_ready` is false when the review's tab is gone, not ready, or shows its cached copy.
pub(super) fn start_decision(
    model: &SystemModel,
    tests: Option<&TestsModel>,
    tab_ready: bool,
    connected: bool,
) -> StartAfter {
    let Some(hash) = model.start_after_setup.as_deref() else {
        return StartAfter::Drop;
    };
    if !tab_ready || !connected {
        return StartAfter::Drop;
    }
    let Some(tests) = tests else {
        return StartAfter::Drop;
    };
    let Some(view) = tests.view.as_ref() else {
        return StartAfter::Wait;
    };
    let Some(plan) = view.plan.as_ref() else {
        return StartAfter::Drop;
    };
    if plan.recipe_hash != hash {
        return StartAfter::Drop;
    }
    if tests
        .plan
        .as_ref()
        .is_some_and(|p| p.mode == PlanMode::System && p.changed_note)
    {
        return StartAfter::Drop;
    }
    if matches!(
        tests.state(),
        Some(
            TabState::Empty
                | TabState::Generating { .. }
                | TabState::Failed { .. }
                | TabState::Refused { .. }
        )
    ) {
        return StartAfter::Drop;
    }
    let system_steps = plan.system.iter().flat_map(|s| &s.steps);
    let states: Vec<&StepState> = plan
        .steps
        .iter()
        .chain(system_steps)
        .map(|s| &s.state)
        .collect();
    if states.iter().any(|s| matches!(s, StepState::Failed { .. })) {
        return StartAfter::Drop;
    }
    let blocked =
        plan.blocked.is_some() || plan.system.as_ref().is_some_and(|s| s.blocked.is_some());
    let Some(system) = model.view.as_ref().filter(|_| model.loaded) else {
        return StartAfter::Wait;
    };
    match &system.support {
        SystemSupport::Unavailable { .. }
        | SystemSupport::NoSystem
        | SystemSupport::NeedsContainer => return StartAfter::Drop,
        SystemSupport::NeedsSetup { .. } if blocked => return StartAfter::Drop,
        _ => {}
    }
    let startable = match system.state {
        SystemState::NotStarted | SystemState::Stopped { .. } | SystemState::Failed => true,
        SystemState::Stopping => false,
        SystemState::Starting { .. } | SystemState::Running | SystemState::Unhealthy => {
            return StartAfter::Drop;
        }
    };
    let fresh = model.asked_key.as_ref() == Some(&system_key(view))
        && !model
            .awaiting
            .iter()
            .any(|(kind, _)| *kind == SystemAskKind::Load);
    let running = states.iter().any(|s| matches!(s, StepState::Running));
    if model.pending.is_none()
        && !running
        && fresh
        && startable
        && system.support == SystemSupport::Ready
    {
        StartAfter::Send
    } else {
        StartAfter::Wait
    }
}

/// Sends the start an *Approve and start* left behind once its setup is done, at most once, or
/// gives it up. This is the only place a start goes out without its own click. Written around
/// change detection and announced only when something was written.
pub(super) fn send_started_system(
    mut systems: ResMut<SystemModels>,
    tests: Res<TestsModels>,
    tabs: Res<ReviewTabs>,
    app_model: Res<Model>,
    mut asks: ResMut<Asks>,
) {
    let connected = app_model.connection == Connection::Live;
    let mut wrote = false;
    for (pr, model) in &mut systems.bypass_change_detection().0 {
        let Some(hash) = model.start_after_setup.clone() else {
            continue;
        };
        let tab_ready = tabs
            .0
            .get(pr)
            .and_then(|t| t.ready())
            .is_some_and(|r| r.cached_at.is_none());
        match start_decision(model, tests.0.get(pr), tab_ready, connected) {
            StartAfter::Wait => {}
            StartAfter::Drop => {
                model.start_after_setup = None;
                model.touch();
                wrote = true;
            }
            StartAfter::Send => {
                model.start_after_setup = None;
                asks.send(Ask::StartSystem {
                    pr: pr.clone(),
                    recipe_hash: hash,
                });
                model.sent_view_ask(SystemAskKind::Start);
                wrote = true;
            }
        }
    }
    if wrote {
        systems.set_changed();
    }
}

#[cfg(test)]
mod tests;
