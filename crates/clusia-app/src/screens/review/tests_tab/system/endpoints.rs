//! Where to test: the endpoints the pull request changed, Clúsia's curl for each with **Copy
//! curl** and **Send**, and the answer of the last Send. The card is rebuilt only when its view
//! differs from the one it drew; every click acts on the row it was drawn for. Paths, whys,
//! curls, headers and bodies come from the pull request or its running code: they are drawn as
//! plain text, already printable and cut by the view.

use bevy::clipboard::Clipboard;
use bevy::input_focus::tab_navigation::TabIndex;
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::ui_widgets::{Activate, Button as WidgetButton, ScrollArea, observe};
use clusia_core::PrRef;
use clusia_core::system::{HttpMethod, STALE_ENDPOINTS, TRUNCATED, WAITING_HEALTHY, WHERE_TO_TEST};

use super::SystemModels;
use super::frame::{Spawner, SystemEndpointsCard};
use super::views::{
    EndpointRow, EndpointsCardView, EndpointsMode, ResultView, SendButton, endpoints_view,
};
use crate::agent_name;
use crate::bridge::{Ask, Asks, Model, SystemAskKind, TOAST_SECS, Toast, Toasts};
use crate::clock::Clock;
use crate::fonts::UiFonts;
use crate::review_state::ReviewTabs;
use crate::screens::review::editor::{not_sent, read_only_reason};
use crate::theme::Swatch;
use crate::ui::kit::{
    Clickable, Fill, HoverFill, Stroke, Type, Variant, button, disabled_button, panel, text,
    wrapped_text,
};
use crate::ui::markdown::build::{CopiedText, copy_text};
use crate::ui::spinner::spinner;

/// The endpoints view a card was drawn from.
#[derive(Component, Debug, Clone, PartialEq)]
pub struct EndpointsBuilt(pub EndpointsCardView);

/// One endpoint's row: a click selects it.
#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct EndpointRowBox {
    pub pr: PrRef,
    pub id: String,
}

/// **Copy curl**, with the curl as the row drew it.
#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct CopyCurl {
    pub pr: PrRef,
    pub id: String,
    pub curl: String,
}

/// The text of the selected row's curl pane.
#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct CurlText {
    pub pr: PrRef,
    pub id: String,
}

/// **Send** (or **Send anyway**) of one endpoint, while it can send.
#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct SendButtonFor {
    pub pr: PrRef,
    pub id: String,
}

/// The **Send anyway** link of a system that is not healthy.
#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct SendAnyway(pub PrRef);

/// **headers · n** under a Send's answer.
#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct HeadersToggle {
    pub pr: PrRef,
    pub id: String,
}

#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct AskAgain(pub PrRef);

#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct RefreshEndpoints(pub PrRef);

/// The text of a Send's body.
#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct BodyText(pub PrRef);

const SMALL: Type = Type::META;
const CODE: Type = Type::MONO.size(11.5).ink(Swatch::Fg);
/// The width of the method column, and the gap after it.
const METHOD_WIDTH: f32 = 58.0;
const METHOD_GAP: f32 = 10.0;

/// The ink and the fill of a method's pill.
pub fn method_swatches(m: HttpMethod) -> (Swatch, Swatch) {
    match m {
        HttpMethod::Get => (Swatch::Green, Swatch::GreenSoft),
        HttpMethod::Post => (Swatch::NetBlue, Swatch::NetBlueSoft),
        HttpMethod::Delete => (Swatch::Orange, Swatch::OrangeSoft),
        HttpMethod::Put | HttpMethod::Patch => (Swatch::Amber, Swatch::AmberSoft),
        HttpMethod::Head | HttpMethod::Options => (Swatch::Muted, Swatch::Chrome),
    }
}

/// The row drawn as selected.
pub fn selected_row(rows: &[EndpointRow]) -> Option<&EndpointRow> {
    rows.iter().find(|r| r.selected)
}

/// Builds each card's view and redraws the card only when it differs from the one it drew.
#[allow(clippy::too_many_arguments)]
pub fn fill_endpoints(
    mut commands: Commands,
    systems: Res<SystemModels>,
    tabs: Res<ReviewTabs>,
    model: Res<Model>,
    clock: Res<Clock>,
    fonts: Res<UiFonts>,
    mut cards: Query<(
        Entity,
        &SystemEndpointsCard,
        Option<&EndpointsBuilt>,
        &mut Node,
    )>,
) {
    let now = clock.now();
    for (entity, card, built, mut node) in &mut cards {
        let Some(system) = systems.0.get(&card.0).filter(|m| m.view.is_some()) else {
            continue;
        };
        let Some(tab) = tabs.0.get(&card.0) else {
            continue;
        };
        let agent = agent_name::of_tab(&model.snapshot, tab);
        let view = endpoints_view(system, &agent, now);
        if built.is_some_and(|b| b.0 == view) {
            continue;
        }
        // The rows run to the card's edges; each part pads itself.
        if node.padding != UiRect::ZERO || node.row_gap != px(0) {
            node.padding = UiRect::ZERO;
            node.row_gap = px(0);
        }
        let pr = card.0.clone();
        commands.entity(entity).despawn_related::<Children>();
        commands
            .entity(entity)
            .insert(EndpointsBuilt(view.clone()))
            .with_children(|c| draw_endpoints(c, &fonts, &pr, &view));
    }
}

fn row_node() -> Node {
    Node {
        align_items: AlignItems::Center,
        column_gap: px(8),
        ..default()
    }
}

fn spacer() -> Node {
    Node {
        flex_grow: 1.0,
        ..default()
    }
}

fn link(p: &mut Spawner, fonts: &UiFonts, label: &str, enabled: bool, on: impl Bundle) {
    if enabled {
        p.spawn((button(fonts, label, Variant::Link), on));
    } else {
        p.spawn(disabled_button(fonts, label));
    }
}

fn draw_endpoints(c: &mut Spawner, fonts: &UiFonts, pr: &PrRef, v: &EndpointsCardView) {
    if let EndpointsMode::Waiting { offer_anyway } = v.mode {
        c.spawn(Node {
            padding: UiRect::axes(px(14), px(12)),
            ..row_node()
        })
        .with_children(|r| {
            r.spawn(wrapped_text(fonts, WAITING_HEALTHY, Type::MUTED));
            r.spawn(spacer());
            if offer_anyway {
                r.spawn((
                    button(fonts, "Send anyway", Variant::Link),
                    SendAnyway(pr.clone()),
                    observe(on_send_anyway),
                ));
            }
        });
        return;
    }
    c.spawn(Node {
        padding: UiRect::new(px(14), px(14), px(8), px(4)),
        flex_wrap: FlexWrap::Wrap,
        ..row_node()
    })
    .with_children(|r| {
        r.spawn(text(fonts, WHERE_TO_TEST, Type::STRONG));
        r.spawn(wrapped_text(fonts, v.from.clone(), SMALL));
        r.spawn(spacer());
        if v.stale {
            r.spawn(text(fonts, STALE_ENDPOINTS, SMALL));
            link(
                r,
                fonts,
                "Refresh",
                v.can_ask,
                (RefreshEndpoints(pr.clone()), observe(on_refresh)),
            );
        }
        if v.writing.is_none() {
            link(
                r,
                fonts,
                "Ask again",
                v.can_ask,
                (AskAgain(pr.clone()), observe(on_ask_again)),
            );
        }
    });
    let lines = v.writing.is_some() || v.failed.is_some() || v.note.is_some() || v.empty.is_some();
    if lines {
        c.spawn(Node {
            padding: UiRect::new(px(14), px(14), px(0), px(10)),
            flex_direction: FlexDirection::Column,
            row_gap: px(4),
            ..default()
        })
        .with_children(|col| {
            if let Some(writing) = &v.writing {
                col.spawn(row_node()).with_children(|r| {
                    r.spawn(spinner());
                    r.spawn(wrapped_text(fonts, writing.clone(), Type::MUTED.size(12.0)));
                });
            }
            if let Some(failed) = &v.failed {
                col.spawn(wrapped_text(
                    fonts,
                    failed.clone(),
                    SMALL.ink(Swatch::Orange),
                ));
            }
            if let Some(note) = &v.note {
                col.spawn(wrapped_text(fonts, note.clone(), SMALL));
            }
            if let Some(empty) = &v.empty {
                col.spawn(wrapped_text(fonts, empty.clone(), SMALL));
            }
        });
    }
    let live = matches!(v.mode, EndpointsMode::Live { .. });
    for row in &v.rows {
        draw_row(c, fonts, pr, row, live);
    }
}

fn method_pill(p: &mut Spawner, fonts: &UiFonts, method: HttpMethod) {
    let (ink, fill) = method_swatches(method);
    let t = Type {
        weight: 700,
        ..Type::MONO.size(11.0).ink(ink)
    };
    p.spawn(Node {
        width: px(METHOD_WIDTH),
        flex_shrink: 0.0,
        ..default()
    })
    .with_children(|cell| {
        cell.spawn(panel(
            Node {
                width: percent(100),
                padding: UiRect::axes(px(6), px(1)),
                justify_content: JustifyContent::Center,
                border_radius: BorderRadius::all(px(4)),
                ..default()
            },
            fill,
        ))
        .with_child(text(fonts, method.as_str(), t));
    });
}

/// A mono block that keeps its lines whole and scrolls sideways when one is wider than it.
fn code_pane(p: &mut Spawner, fonts: &UiFonts, content: &str, mark: impl Bundle) {
    p.spawn((
        panel(
            Node {
                width: percent(100),
                padding: UiRect::axes(px(10), px(8)),
                border_radius: BorderRadius::all(px(6)),
                overflow: Overflow::scroll_x(),
                ..default()
            },
            Swatch::Chrome,
        ),
        ScrollArea,
        ScrollPosition::default(),
    ))
    .with_children(|pane| {
        pane.spawn((
            text(fonts, content.to_string(), CODE),
            TextLayout::no_wrap(),
            Node {
                flex_shrink: 0.0,
                ..default()
            },
            mark,
        ));
    });
}

fn draw_row(c: &mut Spawner, fonts: &UiFonts, pr: &PrRef, row: &EndpointRow, live: bool) {
    let (fill, hover) = if row.selected {
        (Swatch::GreenTint, Swatch::GreenTint)
    } else {
        (Swatch::Clear, Swatch::Hover)
    };
    c.spawn((
        Node {
            padding: UiRect::axes(px(12), px(9)),
            flex_direction: FlexDirection::Column,
            row_gap: px(3),
            border: UiRect::top(px(1)),
            ..default()
        },
        BackgroundColor::default(),
        Fill(fill),
        HoverFill(hover),
        BorderColor::default(),
        Stroke(Swatch::Line),
        (WidgetButton, Clickable),
        Hovered::default(),
        TabIndex(0),
        EndpointRowBox {
            pr: pr.clone(),
            id: row.id.clone(),
        },
        observe(on_select_row),
    ))
    .with_children(|r| {
        r.spawn(Node {
            column_gap: px(METHOD_GAP),
            ..row_node()
        })
        .with_children(|top| {
            method_pill(top, fonts, row.method);
            top.spawn(Node {
                flex_grow: 1.0,
                min_width: px(0),
                align_items: AlignItems::Baseline,
                flex_wrap: FlexWrap::Wrap,
                ..default()
            })
            .with_children(|title| {
                title.spawn(wrapped_text(
                    fonts,
                    row.path.clone(),
                    Type::MONO.ink(Swatch::Fg),
                ));
                title.spawn(text(fonts, row.sub.clone(), SMALL));
            });
            top.spawn(row_node()).with_children(|right| {
                if let Some(hint) = row.hint {
                    right.spawn(text(fonts, hint, SMALL));
                }
                if live && let Some(curl) = &row.curl {
                    right.spawn((
                        button(fonts, "Copy curl", Variant::Secondary),
                        CopyCurl {
                            pr: pr.clone(),
                            id: row.id.clone(),
                            curl: curl.clone(),
                        },
                        observe(on_copy_curl),
                    ));
                }
                match row.send {
                    SendButton::Enabled { primary, label } => {
                        let variant = if primary {
                            Variant::Primary
                        } else {
                            Variant::Secondary
                        };
                        right.spawn((
                            button(fonts, label, variant),
                            SendButtonFor {
                                pr: pr.clone(),
                                id: row.id.clone(),
                            },
                            observe(on_send),
                        ));
                    }
                    SendButton::Sending => {
                        right.spawn(disabled_button(fonts, "Sending…"));
                    }
                    SendButton::Hidden => {}
                }
            });
        });
        r.spawn(Node {
            margin: UiRect::left(px(METHOD_WIDTH + METHOD_GAP)),
            flex_direction: FlexDirection::Column,
            row_gap: px(6),
            min_width: px(0),
            ..default()
        })
        .with_children(|under| {
            if !row.why.is_empty() {
                under.spawn(wrapped_text(fonts, row.why.clone(), Type::MUTED.size(12.0)));
            }
            if live
                && row.selected
                && let Some(curl) = &row.curl
            {
                code_pane(
                    under,
                    fonts,
                    curl,
                    CurlText {
                        pr: pr.clone(),
                        id: row.id.clone(),
                    },
                );
            }
            if let Some(result) = &row.result {
                draw_result(under, fonts, pr, &row.id, result);
            }
        });
    });
}

/// A 40 px label column and its value, as the answer's grid.
fn result_row(p: &mut Spawner, fonts: &UiFonts, label: &str, value: impl FnOnce(&mut Spawner)) {
    p.spawn(Node {
        column_gap: px(12),
        align_items: AlignItems::FlexStart,
        ..default()
    })
    .with_children(|r| {
        r.spawn((
            Node {
                width: px(40),
                flex_shrink: 0.0,
                ..default()
            },
            children![text(fonts, label.to_string(), SMALL)],
        ));
        r.spawn(Node {
            flex_grow: 1.0,
            min_width: px(0),
            flex_direction: FlexDirection::Column,
            row_gap: px(4),
            ..default()
        })
        .with_children(value);
    });
}

fn draw_result(p: &mut Spawner, fonts: &UiFonts, pr: &PrRef, id: &str, v: &ResultView) {
    p.spawn(Node {
        flex_direction: FlexDirection::Column,
        row_gap: px(4),
        margin: UiRect::top(px(4)),
        ..default()
    })
    .with_children(|col| {
        col.spawn(Node {
            column_gap: px(12),
            align_items: AlignItems::Center,
            flex_wrap: FlexWrap::Wrap,
            ..default()
        })
        .with_children(|r| {
            let ink = if v.ok { Swatch::Green } else { Swatch::Orange };
            r.spawn(wrapped_text(
                fonts,
                v.status.clone(),
                Type::STRONG.size(12.0).ink(ink),
            ));
            r.spawn(wrapped_text(fonts, v.meta.clone(), SMALL));
        });
        if v.header_count > 0 {
            col.spawn(Node::default()).with_children(|r| {
                r.spawn((
                    button(
                        fonts,
                        &format!("headers · {}", v.header_count),
                        Variant::Ghost,
                    ),
                    HeadersToggle {
                        pr: pr.clone(),
                        id: id.to_string(),
                    },
                    observe(on_toggle_headers),
                ));
            });
        }
        if let Some(headers) = &v.headers {
            code_pane(col, fonts, &headers.join("\n"), ());
        }
        result_row(col, fonts, "body", |cell| {
            if v.body.is_empty() {
                cell.spawn(text(fonts, "No body", SMALL));
            } else {
                code_pane(cell, fonts, &v.body.join("\n"), BodyText(pr.clone()));
            }
            if v.more > 0 {
                cell.spawn(text(fonts, format!("+ {} more lines", v.more), SMALL));
            }
            if v.truncated {
                cell.spawn(wrapped_text(fonts, TRUNCATED, SMALL));
            }
        });
    });
}

fn info(toasts: &mut Toasts, time: &Time, text: String) {
    toasts.0.push(Toast {
        text,
        warning: false,
        until: time.elapsed_secs_f64() + TOAST_SECS,
    });
}

fn on_select_row(
    activate: On<Activate>,
    rows: Query<&EndpointRowBox>,
    mut systems: ResMut<SystemModels>,
) {
    let Ok(row) = rows.get(activate.entity) else {
        return;
    };
    let Some(model) = systems.0.get_mut(&row.pr) else {
        return;
    };
    if model.selected_endpoint.as_deref() != Some(row.id.as_str()) {
        model.selected_endpoint = Some(row.id.clone());
        model.touch();
    }
}

fn on_copy_curl(
    activate: On<Activate>,
    buttons: Query<&CopyCurl>,
    recorder: Option<ResMut<CopiedText>>,
    clipboard: Option<ResMut<Clipboard>>,
    mut toasts: ResMut<Toasts>,
    time: Res<Time>,
) {
    let Ok(copy) = buttons.get(activate.entity) else {
        return;
    };
    copy_text(recorder, clipboard, &copy.curl);
    info(&mut toasts, &time, "Copied the curl".into());
}

#[allow(clippy::too_many_arguments)]
fn on_send(
    activate: On<Activate>,
    buttons: Query<&SendButtonFor>,
    tabs: Res<ReviewTabs>,
    app_model: Res<Model>,
    mut systems: ResMut<SystemModels>,
    mut toasts: ResMut<Toasts>,
    time: Res<Time>,
    mut asks: ResMut<Asks>,
) {
    let Ok(SendButtonFor { pr, id }) = buttons.get(activate.entity) else {
        return;
    };
    let Some(model) = systems.0.get_mut(pr) else {
        return;
    };
    if model.sending.contains(id) {
        return;
    }
    if let Some(reason) = read_only_reason(&tabs, &app_model, pr) {
        return not_sent(&mut toasts, &time, reason);
    }
    asks.send(Ask::SendEndpoint {
        pr: pr.clone(),
        endpoint: id.clone(),
    });
    model.sent_send(id);
}

fn on_send_anyway(
    activate: On<Activate>,
    links: Query<&SendAnyway>,
    mut systems: ResMut<SystemModels>,
) {
    let Ok(SendAnyway(pr)) = links.get(activate.entity) else {
        return;
    };
    if let Some(model) = systems.0.get_mut(pr)
        && !model.send_anyway
    {
        model.send_anyway = true;
        model.touch();
    }
}

fn on_toggle_headers(
    activate: On<Activate>,
    toggles: Query<&HeadersToggle>,
    mut systems: ResMut<SystemModels>,
) {
    let Ok(HeadersToggle { pr, id }) = toggles.get(activate.entity) else {
        return;
    };
    let Some(model) = systems.0.get_mut(pr) else {
        return;
    };
    if !model.headers_open.remove(id) {
        model.headers_open.insert(id.clone());
    }
    model.touch();
}

fn write_endpoints(
    pr: &PrRef,
    tabs: &ReviewTabs,
    app_model: &Model,
    systems: &mut SystemModels,
    toasts: &mut Toasts,
    time: &Time,
    asks: &mut Asks,
) {
    let Some(model) = systems.0.get_mut(pr) else {
        return;
    };
    let writing = model.view.as_ref().is_some_and(|v| v.endpoints.writing);
    if model.writing_asked || writing {
        return;
    }
    if let Some(reason) = read_only_reason(tabs, app_model, pr) {
        return not_sent(toasts, time, reason);
    }
    asks.send(Ask::WriteEndpoints(pr.clone()));
    model.sent_view_ask(SystemAskKind::Write);
}

#[allow(clippy::too_many_arguments)]
fn on_ask_again(
    activate: On<Activate>,
    links: Query<&AskAgain>,
    tabs: Res<ReviewTabs>,
    app_model: Res<Model>,
    mut systems: ResMut<SystemModels>,
    mut toasts: ResMut<Toasts>,
    time: Res<Time>,
    mut asks: ResMut<Asks>,
) {
    if let Ok(AskAgain(pr)) = links.get(activate.entity) {
        write_endpoints(
            pr,
            &tabs,
            &app_model,
            &mut systems,
            &mut toasts,
            &time,
            &mut asks,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn on_refresh(
    activate: On<Activate>,
    links: Query<&RefreshEndpoints>,
    tabs: Res<ReviewTabs>,
    app_model: Res<Model>,
    mut systems: ResMut<SystemModels>,
    mut toasts: ResMut<Toasts>,
    time: Res<Time>,
    mut asks: ResMut<Asks>,
) {
    if let Ok(RefreshEndpoints(pr)) = links.get(activate.entity) {
        write_endpoints(
            pr,
            &tabs,
            &app_model,
            &mut systems,
            &mut toasts,
            &time,
            &mut asks,
        );
    }
}

#[cfg(test)]
mod tests {
    use clusia_core::printable::printable_lines;
    use clusia_core::system::NOT_STARTED_SEND;

    use super::*;
    use crate::bridge::SystemTell;
    use crate::fixture::{DemoSystem, demo_pr, demo_system};
    use crate::screens::review::tests_tab::system::SystemModel;
    use crate::testing::NOW;

    fn model(
        state: DemoSystem,
        edit: impl FnOnce(&mut clusia_core::system::SystemView),
    ) -> SystemModel {
        let mut view = demo_system(NOW, state);
        edit(&mut view);
        let mut m = SystemModel::new();
        m.apply(&SystemTell::Loaded {
            pr: demo_pr(),
            kind: SystemAskKind::Load,
            view: Box::new(view),
        });
        m
    }

    #[test]
    fn the_method_pill_has_the_mockup_colors() {
        assert_eq!(
            method_swatches(HttpMethod::Get),
            (Swatch::Green, Swatch::GreenSoft)
        );
        assert_eq!(
            method_swatches(HttpMethod::Post),
            (Swatch::NetBlue, Swatch::NetBlueSoft)
        );
        assert_eq!(
            method_swatches(HttpMethod::Delete),
            (Swatch::Orange, Swatch::OrangeSoft)
        );
        for m in [HttpMethod::Put, HttpMethod::Patch] {
            assert_eq!(method_swatches(m), (Swatch::Amber, Swatch::AmberSoft));
        }
        for m in [HttpMethod::Head, HttpMethod::Options] {
            assert_eq!(method_swatches(m), (Swatch::Muted, Swatch::Chrome));
        }
    }

    #[test]
    fn copy_curl_copies_the_drawn_string() {
        let m = model(DemoSystem::Running, |_| {});
        let raw = m.view.as_ref().unwrap().endpoints.list[0]
            .curl
            .clone()
            .unwrap();
        let view = endpoints_view(&m, "Claude Code", NOW);
        let post = view
            .rows
            .iter()
            .find(|r| r.method == HttpMethod::Post)
            .unwrap();
        assert_eq!(post.curl.as_deref(), Some(printable_lines(&raw).as_str()));

        let m = model(DemoSystem::Running, |v| {
            v.endpoints.list[0].curl =
                Some("curl \x1b[31mred\x1b[0m \u{202E}evil\r\n  -X POST".into());
        });
        let view = endpoints_view(&m, "Claude Code", NOW);
        let drawn = view.rows[0].curl.clone().unwrap();
        for bad in ['\x1b', '\u{202E}', '\r'] {
            assert!(!drawn.contains(bad), "{bad:?} is not copied");
        }
    }

    #[test]
    fn a_row_without_a_curl_shows_the_hint_instead_of_buttons() {
        let m = model(DemoSystem::Running, |v| v.endpoints.list[1].curl = None);
        let view = endpoints_view(&m, "Claude Code", NOW);
        let row = &view.rows[1];
        assert!(row.curl.is_none());
        assert_eq!(row.send, SendButton::Hidden);
        assert_eq!(row.hint, Some(NOT_STARTED_SEND));
    }

    #[test]
    fn selection_defaults_to_the_newest_last_then_the_first() {
        let m = model(DemoSystem::Running, |v| {
            v.endpoints.list[0].last = None;
            let mut last = crate::fixture::demo_send_result("x", NOW - 3);
            last.endpoint = v.endpoints.list[2].id.clone();
            v.endpoints.list[2].last = Some(last);
        });
        let view = endpoints_view(&m, "Claude Code", NOW);
        let picked = selected_row(&view.rows).unwrap();
        assert_eq!(picked.id, view.rows[2].id, "the newest Send");
        assert_eq!(view.rows.iter().filter(|r| r.selected).count(), 1);

        let m = model(DemoSystem::Idle, |_| {});
        let view = endpoints_view(&m, "Claude Code", NOW);
        assert_eq!(selected_row(&view.rows).unwrap().id, view.rows[0].id);

        let mut m = model(DemoSystem::Idle, |_| {});
        m.selected_endpoint = Some("GET /gone".into());
        let view = endpoints_view(&m, "Claude Code", NOW);
        assert_eq!(
            selected_row(&view.rows).unwrap().id,
            view.rows[0].id,
            "a vanished selection falls back"
        );
    }
}
