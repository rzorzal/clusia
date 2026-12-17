//! The outbound network switch of the status card. Turning it off is sent at once; turning it
//! on asks first, in a modal that says the system can reach the internet (and restarts when it
//! is up).

use bevy::input::ButtonInput;
use bevy::prelude::*;
use bevy::ui_widgets::{Activate, observe};
use clusia_core::PrRef;
use clusia_core::system::SystemState;

use super::frame::{Spawner, SystemStatusCard};
use super::status::StatusBuilt;
use super::{SystemModels, system_shown};
use crate::bridge::{Ask, Asks, Model, SystemAskKind, Toasts};
use crate::fonts::UiFonts;
use crate::nav::{Nav, Screen};
use crate::review_state::{Modal, ReviewSection, ReviewTabs};
use crate::screens::review::editor::{not_sent, read_only_reason};
use crate::screens::review::shell::ModalFor;
use crate::screens::review::tests_tab::TestsModels;
use crate::ui::kit::{Type, Variant, button, text, wrapped_text};
use crate::ui::modal::{BackdropClicked, escape_pressed, modal_card, modal_root};

/// The switch on the status card.
#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct NetworkToggle(pub PrRef);

#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct NetworkAllow(pub PrRef);

#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct NetworkCancel(pub PrRef);

/// What the confirmation says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetworkModalView {
    pub number: u64,
    pub restarts: bool,
}

impl NetworkModalView {
    pub fn body(&self) -> String {
        let mut s = format!(
            "The system of #{} can reach the internet until you turn this off.",
            self.number
        );
        if self.restarts {
            s.push_str(" It restarts now.");
        }
        s
    }

    pub fn allow_label(&self) -> &'static str {
        if self.restarts {
            "Allow and restart"
        } else {
            "Allow"
        }
    }
}

#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct NetworkBuilt {
    pub view: NetworkModalView,
    pub card: Entity,
}

fn drawn<'a>(
    cards: &'a Query<(&SystemStatusCard, &StatusBuilt)>,
    pr: &PrRef,
) -> Option<&'a StatusBuilt> {
    cards.iter().find(|(c, _)| &c.0 == pr).map(|(_, b)| b)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn on_network_toggle(
    activate: On<Activate>,
    toggles: Query<&NetworkToggle>,
    cards: Query<(&SystemStatusCard, &StatusBuilt)>,
    mut tabs: ResMut<ReviewTabs>,
    app_model: Res<Model>,
    mut systems: ResMut<SystemModels>,
    mut toasts: ResMut<Toasts>,
    time: Res<Time>,
    mut asks: ResMut<Asks>,
) {
    let Ok(NetworkToggle(pr)) = toggles.get(activate.entity) else {
        return;
    };
    let Some(status) = drawn(&cards, pr) else {
        return;
    };
    if !status.0.network.enabled {
        return;
    }
    let on = status.0.network.on;
    let hash = status.0.recipe_hash.clone();
    let Some(model) = systems.0.get_mut(pr) else {
        return;
    };
    if model.pending.is_some() {
        return;
    }
    if let Some(reason) = read_only_reason(&tabs, &app_model, pr) {
        return not_sent(&mut toasts, &time, reason);
    }
    if on {
        let Some(recipe_hash) = hash else {
            return;
        };
        asks.send(Ask::SetSystemNetwork {
            pr: pr.clone(),
            allowed: false,
            recipe_hash,
        });
        model.sent_view_ask(SystemAskKind::Network);
    } else {
        model.network_confirm = true;
        model.touch();
        if let Some(tab) = tabs.0.get_mut(pr)
            && tab.ui.modal.is_none()
        {
            tab.ui.modal = Some(Modal::SystemNetwork);
        }
    }
}

/// Keeps the tab's modal in step with the wish to confirm: up while the System sub-tab of the
/// review is on screen, gone (and the wish forgotten) otherwise.
pub fn open_network_modal(
    nav: Res<Nav>,
    mut tabs: ResMut<ReviewTabs>,
    mut systems: ResMut<SystemModels>,
    tests: Res<TestsModels>,
) {
    let mut set: Vec<(PrRef, Option<Modal>)> = Vec::new();
    let mut forget: Vec<PrRef> = Vec::new();
    for (pr, tab) in &tabs.0 {
        let want = systems.0.get(pr).is_some_and(|m| m.network_confirm);
        let up = tab.ui.modal;
        let on_screen = tab.ready().is_some()
            && tab.ui.section == ReviewSection::Tests
            && tests.0.get(pr).is_some_and(system_shown);
        match (want, up) {
            (true, _) if !on_screen => {
                forget.push(pr.clone());
                if up == Some(Modal::SystemNetwork) {
                    set.push((pr.clone(), None));
                }
            }
            (true, None) if nav.screen == Screen::Review(pr.clone()) => {
                set.push((pr.clone(), Some(Modal::SystemNetwork)));
            }
            (false, Some(Modal::SystemNetwork)) => set.push((pr.clone(), None)),
            _ => {}
        }
    }
    if !forget.is_empty() {
        for pr in forget {
            if let Some(model) = systems.0.get_mut(&pr) {
                model.network_confirm = false;
                model.touch();
            }
        }
    }
    for (pr, modal) in set {
        if let Some(tab) = tabs.0.get_mut(&pr)
            && tab.ui.modal != modal
        {
            tab.ui.modal = modal;
        }
    }
}

pub fn fill_network_modal(
    mut commands: Commands,
    nav: Res<Nav>,
    tabs: Res<ReviewTabs>,
    systems: Res<SystemModels>,
    fonts: Res<UiFonts>,
    roots: Query<(Entity, &ModalFor, Option<&NetworkBuilt>)>,
) {
    let Screen::Review(pr) = &nav.screen else {
        return;
    };
    let Some(tab) = tabs.0.get(pr) else { return };
    if tab.ui.modal != Some(Modal::SystemNetwork) {
        return;
    }
    let Some(model) = systems.0.get(pr).filter(|m| m.network_confirm) else {
        return;
    };
    let view = NetworkModalView {
        number: pr.number,
        restarts: model
            .view
            .as_ref()
            .is_some_and(|v| matches!(v.state, SystemState::Running | SystemState::Unhealthy)),
    };
    let root = roots
        .iter()
        .find(|(_, m, _)| &m.pr == pr && m.modal == Modal::SystemNetwork);
    match root {
        None => {
            let mut card = Entity::PLACEHOLDER;
            let root = commands
                .spawn((
                    modal_root(),
                    ModalFor {
                        pr: pr.clone(),
                        modal: Modal::SystemNetwork,
                    },
                ))
                .with_children(|r| {
                    let mut c = r.spawn(modal_card(440.0));
                    card = c.id();
                    c.with_children(|c| draw_modal(c, &fonts, pr, &view));
                })
                .id();
            commands.entity(root).insert(NetworkBuilt { view, card });
        }
        Some((_, _, Some(built))) if built.view == view => {}
        Some((root, _, Some(built))) => {
            let card = built.card;
            commands.entity(card).despawn_related::<Children>();
            commands
                .entity(card)
                .with_children(|c| draw_modal(c, &fonts, pr, &view));
            commands.entity(root).insert(NetworkBuilt { view, card });
        }
        Some((_, _, None)) => {}
    }
}

fn draw_modal(card: &mut Spawner, fonts: &UiFonts, pr: &PrRef, view: &NetworkModalView) {
    card.spawn(Node {
        flex_direction: FlexDirection::Column,
        row_gap: px(6),
        padding: UiRect::new(px(24), px(24), px(22), px(10)),
        ..default()
    })
    .with_children(|h| {
        h.spawn(text(
            fonts,
            "Allow outbound network?",
            Type::HEADING.size(17.0),
        ));
        h.spawn(wrapped_text(fonts, view.body(), Type::MUTED));
    });
    card.spawn(Node {
        column_gap: px(8),
        justify_content: JustifyContent::End,
        padding: UiRect::new(px(24), px(24), px(12), px(20)),
        ..default()
    })
    .with_children(|f| {
        f.spawn((
            button(fonts, "Cancel", Variant::Secondary),
            NetworkCancel(pr.clone()),
            observe(on_cancel),
        ));
        f.spawn((
            button(fonts, view.allow_label(), Variant::Primary),
            NetworkAllow(pr.clone()),
            observe(on_allow),
        ));
    });
}

fn close(pr: &PrRef, tabs: &mut ReviewTabs, systems: &mut SystemModels) {
    if let Some(model) = systems.0.get_mut(pr)
        && model.network_confirm
    {
        model.network_confirm = false;
        model.touch();
    }
    if let Some(tab) = tabs.0.get_mut(pr)
        && tab.ui.modal == Some(Modal::SystemNetwork)
    {
        tab.ui.modal = None;
    }
}

fn on_cancel(
    activate: On<Activate>,
    buttons: Query<&NetworkCancel>,
    mut tabs: ResMut<ReviewTabs>,
    mut systems: ResMut<SystemModels>,
) {
    if let Ok(NetworkCancel(pr)) = buttons.get(activate.entity) {
        close(pr, &mut tabs, &mut systems);
    }
}

#[allow(clippy::too_many_arguments)]
fn on_allow(
    activate: On<Activate>,
    buttons: Query<&NetworkAllow>,
    cards: Query<(&SystemStatusCard, &StatusBuilt)>,
    mut tabs: ResMut<ReviewTabs>,
    app_model: Res<Model>,
    mut systems: ResMut<SystemModels>,
    mut toasts: ResMut<Toasts>,
    time: Res<Time>,
    mut asks: ResMut<Asks>,
) {
    let Ok(NetworkAllow(pr)) = buttons.get(activate.entity) else {
        return;
    };
    let status = drawn(&cards, pr).map(|s| s.0.clone());
    if let Some(reason) = read_only_reason(&tabs, &app_model, pr) {
        close(pr, &mut tabs, &mut systems);
        return not_sent(&mut toasts, &time, reason);
    }
    let send = status.as_ref().and_then(|s| {
        (s.network.enabled && !s.network.on)
            .then(|| s.recipe_hash.clone())
            .flatten()
    });
    if let Some(recipe_hash) = send
        && let Some(model) = systems.0.get_mut(pr)
        && model.pending.is_none()
    {
        asks.send(Ask::SetSystemNetwork {
            pr: pr.clone(),
            allowed: true,
            recipe_hash,
        });
        model.sent_view_ask(SystemAskKind::Network);
    }
    close(pr, &mut tabs, &mut systems);
}

/// Whether the confirmation is up: Escape then closes it and nothing else.
pub fn network_modal_up(roots: Query<&ModalFor>) -> bool {
    roots.iter().any(|m| m.modal == Modal::SystemNetwork)
}

/// Esc and a click outside the card close the confirmation.
pub fn cancel_network(
    keys: Res<ButtonInput<KeyCode>>,
    mut clicks: MessageReader<BackdropClicked>,
    roots: Query<&ModalFor>,
    nav: Res<Nav>,
    mut tabs: ResMut<ReviewTabs>,
    mut systems: ResMut<SystemModels>,
) {
    let outside = clicks.read().any(|c| {
        roots
            .get(c.0)
            .is_ok_and(|m| m.modal == Modal::SystemNetwork)
    });
    if !(escape_pressed(&keys) || outside) {
        return;
    }
    if let Screen::Review(pr) = &nav.screen {
        close(pr, &mut tabs, &mut systems);
    }
}
