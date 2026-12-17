//! The System sub-tab's body: two columns of cards, or one message card when there is no
//! system to show. The body is rebuilt only when its shape changes; each card draws its own
//! view.

use bevy::ecs::hierarchy::ChildSpawnerCommands;
use bevy::prelude::*;
use bevy::ui_widgets::observe;
use clusia_core::PrRef;
use clusia_core::system::NO_SYSTEM;

use super::SystemModels;
use super::views::{SystemShape, system_shape};
use crate::agent_name;
use crate::bridge::{Connection, Model};
use crate::fonts::UiFonts;
use crate::review_state::ReviewTabs;
use crate::screens::review::tests_tab::body::{EditRecipe, on_edit_recipe};
use crate::ui::kit::{Type, Variant, button, card, text, wrapped_text};

pub(super) type Spawner<'a> = ChildSpawnerCommands<'a>;

/// What the body says while the daemon cannot be reached and no system is held.
pub const OFFLINE: &str = "Clúsia's daemon isn't running";
pub const LOADING: &str = "Loading the system…";
/// The logs card never shrinks below a few lines: when the endpoints take the column, the
/// column scrolls instead.
pub const LOGS_MIN_HEIGHT: f32 = 200.0;

/// The root of the System sub-tab under the Tests body.
#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct SystemBody(pub PrRef);

#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct SystemStatusCard(pub PrRef);

#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct SystemDetailCard(pub PrRef);

#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct SystemEndpointsCard(pub PrRef);

#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct SystemLogsCard(pub PrRef);

/// The shape the body was drawn from; `None` until the first fill.
#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct SystemFrameBuilt(pub Option<SystemShape>);

/// The surface every card of the two columns shares.
pub fn card_node() -> Node {
    Node {
        width: percent(100),
        padding: px(16).all(),
        flex_direction: FlexDirection::Column,
        row_gap: px(10),
        ..default()
    }
}

/// Spawns the empty body; `fill_frame` draws it.
pub fn draw_body(p: &mut Spawner, _fonts: &UiFonts, pr: &PrRef) {
    p.spawn((
        Node {
            flex_grow: 1.0,
            min_height: px(0),
            flex_direction: FlexDirection::Column,
            ..default()
        },
        SystemBody(pr.clone()),
        SystemFrameBuilt(None),
    ));
}

fn column(width: Option<f32>, grow: bool) -> Node {
    Node {
        width: width.map_or(Val::Auto, px),
        flex_shrink: if width.is_some() { 0.0 } else { 1.0 },
        flex_grow: if grow { 1.0 } else { 0.0 },
        flex_basis: if grow { px(0) } else { Val::Auto },
        min_width: px(0),
        min_height: px(0),
        flex_direction: FlexDirection::Column,
        row_gap: px(12),
        overflow: Overflow::scroll_y(),
        ..default()
    }
}

fn draw_columns(p: &mut Spawner, pr: &PrRef) {
    p.spawn(Node {
        flex_grow: 1.0,
        min_height: px(0),
        padding: UiRect::new(px(24), px(24), px(12), px(16)),
        column_gap: px(14),
        ..default()
    })
    .with_children(|row| {
        row.spawn(column(Some(330.0), false)).with_children(|left| {
            left.spawn((card(card_node()), SystemStatusCard(pr.clone())));
            left.spawn((
                card(Node {
                    flex_grow: 1.0,
                    ..card_node()
                }),
                SystemDetailCard(pr.clone()),
            ));
        });
        row.spawn(column(None, true)).with_children(|right| {
            right.spawn((card(card_node()), SystemEndpointsCard(pr.clone())));
            right.spawn((
                card(Node {
                    flex_grow: 1.0,
                    flex_shrink: 0.0,
                    min_height: px(LOGS_MIN_HEIGHT),
                    ..card_node()
                }),
                SystemLogsCard(pr.clone()),
            ));
        });
    });
}

fn draw_message(p: &mut Spawner, fonts: &UiFonts, pr: &PrRef, shape: &SystemShape) {
    p.spawn(Node {
        flex_grow: 1.0,
        min_height: px(0),
        padding: px(25).all(),
        justify_content: JustifyContent::Center,
        align_items: AlignItems::Center,
        ..default()
    })
    .with_children(|c| {
        c.spawn(card(Node {
            width: px(600),
            max_width: percent(100),
            ..card_node()
        }))
        .with_children(|card| match shape {
            SystemShape::Loading => {
                card.spawn(text(fonts, LOADING, Type::MUTED));
            }
            SystemShape::Offline => {
                card.spawn(text(fonts, OFFLINE, Type::MUTED));
            }
            SystemShape::NoSystem { agent, can_edit } => {
                card.spawn(text(fonts, NO_SYSTEM, Type::STRONG));
                card.spawn(wrapped_text(
                    fonts,
                    format!(
                        "Generate the tests again to let {agent} add one, or add [system] to .clusia/recipe.toml."
                    ),
                    Type::MUTED,
                ));
                if *can_edit {
                    card.spawn(Node::default()).with_children(|row| {
                        row.spawn((
                            button(fonts, "Edit recipe", Variant::Link),
                            EditRecipe(pr.clone()),
                            observe(on_edit_recipe),
                        ));
                    });
                }
            }
            SystemShape::Unavailable { reason } => {
                card.spawn(wrapped_text(fonts, reason.clone(), Type::MUTED));
            }
            SystemShape::Columns => {}
        });
    });
}

/// Draws each System body from its shape, and only when the shape changed.
pub fn fill_frame(
    mut commands: Commands,
    tabs: Res<ReviewTabs>,
    systems: Res<SystemModels>,
    model: Res<Model>,
    fonts: Res<UiFonts>,
    bodies: Query<(Entity, &SystemBody, &SystemFrameBuilt)>,
) {
    let connected = model.connection == Connection::Live;
    for (entity, body, built) in &bodies {
        let Some(tab) = tabs.0.get(&body.0) else {
            continue;
        };
        let agent = agent_name::of_tab(&model.snapshot, tab);
        let can_edit = tab.ready().is_some_and(|r| r.view.worktree.is_some());
        let shape = system_shape(systems.0.get(&body.0), connected, &agent, can_edit);
        if built.0.as_ref() == Some(&shape) {
            continue;
        }
        let pr = body.0.clone();
        commands.entity(entity).despawn_related::<Children>();
        commands
            .entity(entity)
            .insert(SystemFrameBuilt(Some(shape.clone())))
            .with_children(|p| match &shape {
                SystemShape::Columns => draw_columns(p, &pr),
                other => draw_message(p, &fonts, &pr, other),
            });
    }
}

#[cfg(test)]
pub(in crate::screens::review::tests_tab) fn system_app(
    state: crate::fixture::DemoSystem,
) -> (App, PrRef) {
    use crate::fixture::{DemoTests, demo_pr, demo_system, demo_tests};
    use crate::testing::{self, NOW};
    let mut app = testing::demo_review_app();
    let pr = demo_pr();
    testing::open_system(
        &mut app,
        &pr,
        demo_tests(NOW, DemoTests::System),
        demo_system(NOW, state),
    );
    testing::recorded(&mut app);
    (app, pr)
}

#[cfg(test)]
mod tests;
