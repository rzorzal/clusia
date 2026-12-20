//! The cockpit's load tests: the form of the selected one (its request and its load), the checks
//! a field passes before its save goes, the links that reset, remove or rewrite it, the line of
//! main's system under the run button, and the read of main's system. Every text a load test
//! holds came from the agent or the pull request: it is made printable and cut before it is kept
//! in a view, and drawn as plain text.

use bevy::prelude::*;
use bevy::ui_widgets::{Activate, observe};
use clusia_core::PrRef;
use clusia_core::cockpit::{ItemKind, ItemRef, MainPhase, ROUNDS_MAX, check_input};
use clusia_core::load::{
    LOAD_CONNECTIONS_MAX, LOAD_DIR, LOAD_NEEDS_SYSTEM, LOAD_RATE_MAX, LOAD_SECS_MAX, LoadAsk,
    LoadMode, LoadView, method_text,
};
use clusia_core::system::{
    ENDPOINT_BODY_MAX, HEADER_VALUE_MAX, SystemState, SystemSupport, state_title,
};

use super::center::{
    FIELD_WIDTH, InputRow, NUMBER_WIDTH, NumberRow, ValueRow, WHOLE_WIDTH, cell, editable, grid,
    in_range, may_send, raw_or, section_head, segment_choices, send, text_link,
};
use super::list::open_prepare_main;
use super::views::{PURPOSE_SHOWN, TITLE_SHOWN, VALUE_SHOWN, shown};
use super::{CockpitModel, CockpitModels, Field, FieldKey};
use crate::bridge::{Ask, Asks, CockpitAskKind, Connection, Model, Toasts};
use crate::fonts::UiFonts;
use crate::review_state::ReviewTabs;
use crate::screens::review::tests_tab::body::cockpit_open;
use crate::screens::review::tests_tab::plan::Spawner;
use crate::screens::review::tests_tab::{SubTab, TestsModels};
use crate::theme::Swatch;
use crate::ui::kit::{
    FieldCommitted, Type, Variant, button, disabled_button, segment, segments, text, wrapped_text,
};
use crate::ui::spinner::spinner;

/// What a rate field holds for a closed loop.
pub const AS_FAST: &str = "as fast as it goes";
/// Where the request goes, above the request's fields.
pub const LOOPBACK_NOTE: &str = "sent only to the systems on 127.0.0.1";

/// A rate field's text as a mode: empty or "as fast as it goes" is a closed loop, a whole number
/// is that many requests a second.
pub fn rate_mode(text: &str) -> Result<LoadMode, String> {
    let t = text.trim();
    if t.is_empty() || t.eq_ignore_ascii_case(AS_FAST) {
        return Ok(LoadMode::Closed);
    }
    in_range(t, 1, LOAD_RATE_MAX)
        .map(|rate| LoadMode::Open { rate })
        .map_err(|_| format!("A whole number between 1 and {LOAD_RATE_MAX}, or \"{AS_FAST}\""))
}

/// A mode as its rate field shows it.
pub fn rate_text(mode: LoadMode) -> String {
    match mode {
        LoadMode::Closed => AS_FAST.to_string(),
        LoadMode::Open { rate } => rate.to_string(),
    }
}

/// `5000` as "5 000": the limits line groups thousands.
fn grouped(n: u32) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

/// `3 s warm-up a round, not counted · at most 256 connections, 5 000 req/s, 10 rounds × 60 s a
/// side`.
pub fn limits_text(warmup_secs: u32) -> String {
    let warmup = if warmup_secs == 0 {
        "No warm-up".to_string()
    } else {
        format!("{warmup_secs} s warm-up a round, not counted")
    };
    format!(
        "{warmup} · at most {LOAD_CONNECTIONS_MAX} connections, {} req/s, {ROUNDS_MAX} rounds × \
         {LOAD_SECS_MAX} s a side",
        grouped(LOAD_RATE_MAX)
    )
}

/// The field a load test's field name stands for: `input:<name>`, `header:<name>`, or one of
/// the load's settings.
pub fn field_of(name: &str) -> Field {
    if let Some(input) = name.strip_prefix("input:") {
        return Field::Value(input.to_string());
    }
    if let Some(header) = name.strip_prefix("header:") {
        return Field::Header(header.to_string());
    }
    match name {
        "connections" => Field::Connections,
        "rate" => Field::Rate,
        "secs" => Field::Secs,
        "rounds" => Field::Rounds,
        "warmup" => Field::Warmup,
        _ => Field::Body,
    }
}

/// The load test's form, as the center draws it.
#[derive(Debug, Clone, PartialEq)]
pub struct LoadForm {
    pub slug: String,
    /// The endpoint it was written for, which a rewrite names.
    pub endpoint: String,
    /// Typed inputs; each row's `name` is `input:<name>`.
    pub inputs: Vec<InputRow>,
    /// Header values by name; each row's `name` is `header:<name>`.
    pub headers: Vec<ValueRow>,
    /// The body; `None` without one.
    pub body: Option<ValueRow>,
    /// A body with line breaks, or too long for one field, is shown and not edited here.
    pub body_locked: bool,
    pub connections: NumberRow,
    pub rate: NumberRow,
    pub secs: NumberRow,
    pub rounds: NumberRow,
    pub limits: String,
    pub write_label: String,
    /// Why the rewrite link is off.
    pub write_off: bool,
}

fn key(slug: &str, field: Field) -> FieldKey {
    FieldKey {
        item: ItemRef {
            kind: ItemKind::Load,
            id: slug.to_string(),
        },
        field,
    }
}

pub fn load_form(model: &CockpitModel, l: &LoadView, agent: &str) -> LoadForm {
    let error_of = |field: Field| {
        model
            .field_errors
            .get(&key(&l.slug, field))
            .map(|e| shown(e, PURPOSE_SHOWN))
    };
    let number = |value: String, field: Field| NumberRow {
        value,
        error: error_of(field),
    };
    let body = l.body.as_deref().map(|b| ValueRow {
        name: "body".into(),
        label: "body".into(),
        value: shown(b, VALUE_SHOWN),
        error: error_of(Field::Body),
    });
    let body_locked = l
        .body
        .as_deref()
        .is_some_and(|b| b.contains(['\n', '\r']) || b.chars().count() > VALUE_SHOWN);
    LoadForm {
        slug: l.slug.clone(),
        endpoint: l.endpoint.clone(),
        inputs: l
            .inputs
            .iter()
            .map(|i| InputRow {
                name: format!("input:{}", i.input.name),
                label: shown(&i.input.label, TITLE_SHOWN),
                value: shown(&i.value, VALUE_SHOWN),
                edited: i.edited,
                choices: segment_choices(&i.input),
                error: error_of(Field::Value(i.input.name.clone())),
            })
            .collect(),
        headers: l
            .headers
            .iter()
            .map(|(name, value)| ValueRow {
                name: format!("header:{name}"),
                label: shown(name, TITLE_SHOWN),
                value: shown(value, VALUE_SHOWN),
                error: error_of(Field::Header(name.clone())),
            })
            .collect(),
        body,
        body_locked,
        connections: number(l.connections.to_string(), Field::Connections),
        rate: number(rate_text(l.mode), Field::Rate),
        secs: number(l.secs.to_string(), Field::Secs),
        rounds: number(l.rounds.to_string(), Field::Rounds),
        limits: limits_text(l.warmup_secs),
        write_label: format!("Ask {agent} to write it again"),
        write_off: model.busy() || model.tests_busy,
    }
}

/// The title a load test is listed and headed with: `POST /oauth/token`.
pub fn load_title(l: &LoadView) -> String {
    shown(
        &format!("{} {}", method_text(l.method), l.path),
        TITLE_SHOWN,
    )
}

/// The path of the load test's folder.
pub fn load_path(l: &LoadView) -> String {
    shown(&format!("{LOAD_DIR}/{}", l.slug), TITLE_SHOWN)
}

/// A field of the load test `slug` committed with `text`: checked, then saved with every other
/// value as it is. A value that fails stays where it was typed, with its message under it.
pub fn load_commit(
    model: &mut CockpitModel,
    pr: &PrRef,
    slug: &str,
    name: &str,
    text: &str,
) -> Result<Option<Ask>, String> {
    let Some(l) = model
        .view
        .as_ref()
        .and_then(|v| v.loads.iter().find(|l| l.slug == slug))
    else {
        return Ok(None);
    };
    let field = field_of(name);
    let checked: Result<String, String> = match &field {
        Field::Value(input) => match l.inputs.iter().find(|i| &i.input.name == input) {
            Some(i) => check_input(i.input.kind, &i.input.choices, text).map(|()| text.to_string()),
            None => return Ok(None),
        },
        Field::Header(header) => {
            if !l.headers.contains_key(header) {
                return Ok(None);
            }
            if text.contains(['\n', '\r']) {
                Err("One line only".into())
            } else if text.chars().count() > HEADER_VALUE_MAX {
                Err(format!("At most {HEADER_VALUE_MAX} characters"))
            } else {
                Ok(text.to_string())
            }
        }
        Field::Body => {
            if text.len() > ENDPOINT_BODY_MAX {
                Err(format!("At most {ENDPOINT_BODY_MAX} bytes"))
            } else {
                Ok(text.to_string())
            }
        }
        Field::Connections => in_range(text, 1, LOAD_CONNECTIONS_MAX).map(|n| n.to_string()),
        Field::Rate => rate_mode(text).map(rate_text),
        Field::Secs => in_range(text, 1, LOAD_SECS_MAX).map(|n| n.to_string()),
        Field::Rounds => in_range(text, 1, ROUNDS_MAX).map(|n| n.to_string()),
        Field::Warmup => return Ok(None),
    };
    let key = key(slug, field);
    match checked {
        Ok(text) => match model.commit(pr, key.clone(), text) {
            Err(message) => {
                model.field_errors.insert(key, message.clone());
                Err(message)
            }
            ok => ok,
        },
        Err(message) => {
            model.field_errors.insert(key, message.clone());
            Err(message)
        }
    }
}

/// The line of main's system under a load test's run button, when the run is on main.
#[derive(Debug, Clone, PartialEq)]
pub struct MainLine {
    /// "Main's system · Running".
    pub text: String,
    pub busy: bool,
    pub start: Option<MainStart>,
    pub stop: bool,
    /// Why it cannot start, printable.
    pub note: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MainStart {
    /// The start goes.
    Start,
    /// Main's plan, with its SYSTEM section, opens first.
    Prepare,
}

/// What the foot draws around a load test's run button.
#[derive(Debug, Clone, PartialEq)]
pub struct LoadFoot {
    /// "both systems up · about 2 min", while the run may go.
    pub note: Option<String>,
    /// The PR's system is not running: **Open System** goes to it.
    pub open_system: bool,
    pub main: Option<MainLine>,
}

/// About how long a run takes: the warm-ups and the rounds of each side, in whole minutes.
pub fn run_minutes(l: &LoadView, on_main: bool) -> u32 {
    let (sides, rounds) = if on_main { (2, l.rounds) } else { (1, 1) };
    let secs = l.warmup_secs * sides + l.secs * rounds * sides;
    secs.div_ceil(60).max(1)
}

fn main_line(model: &CockpitModel) -> Option<MainLine> {
    let view = model.view.as_ref()?;
    if view.main.phase != MainPhase::Ready {
        return None;
    }
    let system = model.main_system.as_ref()?;
    let busy = matches!(
        system.state,
        SystemState::Starting { .. } | SystemState::Stopping
    );
    let live = system.state.is_live();
    let (start, note) = if live {
        (None, None)
    } else {
        match &system.support {
            SystemSupport::Ready => (Some(MainStart::Start), None),
            SystemSupport::NeedsApproval => (Some(MainStart::Prepare), None),
            SystemSupport::NeedsSetup { reason } => {
                (Some(MainStart::Prepare), Some(shown(reason, PURPOSE_SHOWN)))
            }
            SystemSupport::NeedsContainer => {
                (None, Some(clusia_core::system::NEEDS_CONTAINER.to_string()))
            }
            SystemSupport::NoSystem => (None, Some(clusia_core::system::NO_SYSTEM.to_string())),
            SystemSupport::Unavailable { reason } => (None, Some(shown(reason, PURPOSE_SHOWN))),
        }
    };
    Some(MainLine {
        text: format!("Main's system · {}", state_title(&system.state)),
        busy: busy || model.main_pending.is_some(),
        start,
        stop: matches!(
            system.state,
            SystemState::Starting { .. } | SystemState::Running | SystemState::Unhealthy
        ),
        note,
        error: model.main_error.as_deref().map(|e| shown(e, PURPOSE_SHOWN)),
    })
}

pub fn load_foot(model: &CockpitModel, l: &LoadView, reason: Option<&str>) -> LoadFoot {
    let on_main = model.on_main;
    let note = reason.is_none().then(|| {
        let up = if on_main {
            "both systems up"
        } else {
            "this PR's system up"
        };
        format!("{up} · about {} min", run_minutes(l, on_main))
    });
    LoadFoot {
        note,
        open_system: reason == Some(LOAD_NEEDS_SYSTEM),
        main: on_main.then(|| main_line(model)).flatten(),
    }
}

#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct LoadField {
    pub pr: PrRef,
    pub load: String,
    pub name: String,
}

/// One choice of a segmented input: a click commits it as the input's value.
#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct LoadChoice {
    pub pr: PrRef,
    pub load: String,
    pub name: String,
    pub value: String,
}

#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct ResetLoadButton {
    pub pr: PrRef,
    pub load: String,
}

#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct RemoveLoadButton {
    pub pr: PrRef,
    pub load: String,
}

/// **Write**, **+ Write load tests with …** and **Ask … to write it again**: `endpoint` is the
/// one endpoint, or `None` for every changed endpoint without one.
#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct WriteLoads {
    pub pr: PrRef,
    pub endpoint: Option<String>,
}

#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct OpenSystem(pub PrRef);

#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct StartMainSystem {
    pub pr: PrRef,
    pub start: MainStart,
}

#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct StopMainSystem(pub PrRef);

/// The header's links of a load test: Reset when edited, Remove.
pub fn draw_links(p: &mut Spawner, fonts: &UiFonts, pr: &PrRef, slug: &str, edited: bool) {
    if edited {
        p.spawn((
            button(fonts, "Reset", Variant::Ghost),
            ResetLoadButton {
                pr: pr.clone(),
                load: slug.to_string(),
            },
            observe(on_reset),
        ));
    }
    p.spawn((
        button(fonts, "Remove", Variant::Ghost),
        RemoveLoadButton {
            pr: pr.clone(),
            load: slug.to_string(),
        },
        observe(on_remove),
    ));
}

/// The request and the load of a load test.
pub fn draw_form(
    body: &mut Spawner,
    fonts: &UiFonts,
    pr: &PrRef,
    form: &LoadForm,
    focused: Option<&str>,
    typed: &std::collections::HashMap<String, String>,
) {
    let field = |pair: &mut Spawner, name: &str, value: &str, width: f32, edited: bool| {
        editable(
            pair,
            fonts,
            value,
            typed.get(name),
            width,
            edited,
            focused == Some(name),
            LoadField {
                pr: pr.clone(),
                load: form.slug.clone(),
                name: name.to_string(),
            },
        );
    };
    section_head(body, fonts, "Request", Some(LOOPBACK_NOTE));
    grid(body).with_children(|g| {
        for row in &form.inputs {
            cell(g, fonts, &row.label, &row.error, false, |pair| {
                match &row.choices {
                    Some(choices) => {
                        pair.spawn(segments()).with_children(|seg| {
                            for choice in choices {
                                seg.spawn((
                                    segment(fonts, choice, *choice == row.value),
                                    LoadChoice {
                                        pr: pr.clone(),
                                        load: form.slug.clone(),
                                        name: row.name.clone(),
                                        value: choice.clone(),
                                    },
                                    observe(on_choice),
                                ));
                            }
                        });
                    }
                    None => field(pair, &row.name, &row.value, FIELD_WIDTH, row.edited),
                }
            });
        }
        for row in &form.headers {
            cell(g, fonts, &row.label, &row.error, true, |pair| {
                field(pair, &row.name, &row.value, WHOLE_WIDTH, false);
            });
        }
        if let Some(row) = &form.body {
            cell(g, fonts, &row.label, &row.error, true, |pair| {
                if form.body_locked {
                    pair.spawn(wrapped_text(
                        fonts,
                        row.value.clone(),
                        Type::MONO.ink(Swatch::Fg),
                    ));
                } else {
                    field(pair, &row.name, &row.value, WHOLE_WIDTH, false);
                }
            });
        }
    });
    section_head(body, fonts, "Load", None);
    grid(body).with_children(|g| {
        cell(
            g,
            fonts,
            "connections",
            &form.connections.error,
            false,
            |pair| {
                field(
                    pair,
                    "connections",
                    &form.connections.value,
                    FIELD_WIDTH,
                    false,
                )
            },
        );
        cell(g, fonts, "rate", &form.rate.error, false, |pair| {
            field(pair, "rate", &form.rate.value, FIELD_WIDTH, false);
        });
        cell(
            g,
            fonts,
            "seconds a round",
            &form.secs.error,
            false,
            |pair| field(pair, "secs", &form.secs.value, NUMBER_WIDTH, false),
        );
        cell(
            g,
            fonts,
            "rounds a side",
            &form.rounds.error,
            false,
            |pair| field(pair, "rounds", &form.rounds.value, NUMBER_WIDTH, false),
        );
    });
    body.spawn(wrapped_text(
        fonts,
        form.limits.clone(),
        Type::META.ink(Swatch::Faint),
    ));
    body.spawn(Node {
        width: percent(100),
        margin: UiRect::top(px(8)),
        ..default()
    })
    .with_children(|row| {
        if form.write_off {
            row.spawn(text(
                fonts,
                form.write_label.clone(),
                Type::META.ink(Swatch::Faint),
            ));
        } else {
            row.spawn((
                wrapping_link(fonts, &form.write_label),
                WriteLoads {
                    pr: pr.clone(),
                    endpoint: Some(form.endpoint.clone()),
                },
                observe(on_write),
            ));
        }
    });
}

/// A link whose label wraps: an agent's name can make it longer than a narrow column.
fn wrapping_link(fonts: &UiFonts, label: &str) -> impl Bundle {
    (
        Node {
            flex_shrink: 1.0,
            min_width: px(0),
            ..default()
        },
        (bevy::ui_widgets::Button, crate::ui::kit::Clickable),
        bevy::picking::hover::Hovered::default(),
        bevy::input_focus::tab_navigation::TabIndex(0),
        children![(
            wrapped_text(fonts, label.to_string(), Type::META.ink(Swatch::Fg)),
            bevy::text::Underline,
        )],
    )
}

/// The run's note, **Open System**, and main's system, under a load test's run button.
pub fn draw_foot(p: &mut Spawner, fonts: &UiFonts, pr: &PrRef, foot: &LoadFoot) {
    if foot.open_system {
        p.spawn((
            text_link(fonts, "Open System"),
            OpenSystem(pr.clone()),
            observe(on_open_system),
        ));
    }
    let Some(main) = &foot.main else { return };
    p.spawn(Node {
        width: percent(100),
        align_items: AlignItems::Center,
        column_gap: px(8),
        flex_wrap: FlexWrap::Wrap,
        margin: UiRect::top(px(4)),
        ..default()
    })
    .with_children(|row| {
        row.spawn(text(fonts, main.text.clone(), Type::MUTED));
        if main.busy {
            row.spawn(spinner());
        }
        if let Some(start) = main.start {
            if main.busy {
                row.spawn(disabled_button(fonts, "Start main's system"));
            } else {
                row.spawn((
                    button(fonts, "Start main's system", Variant::Secondary),
                    StartMainSystem {
                        pr: pr.clone(),
                        start,
                    },
                    observe(on_start_main),
                ));
            }
        }
        if main.stop {
            row.spawn((
                button(fonts, "■ Stop", Variant::Secondary),
                StopMainSystem(pr.clone()),
                observe(on_stop_main),
            ));
        }
    });
    for line in main.note.iter().chain(&main.error) {
        p.spawn(wrapped_text(
            fonts,
            line.clone(),
            Type::META.ink(Swatch::Amber),
        ));
    }
}

#[allow(clippy::too_many_arguments)]
fn on_choice(
    activate: On<Activate>,
    choices: Query<&LoadChoice>,
    tabs: Res<ReviewTabs>,
    app_model: Res<Model>,
    mut models: ResMut<CockpitModels>,
    mut toasts: ResMut<Toasts>,
    time: Res<Time>,
    mut asks: ResMut<Asks>,
) {
    let Ok(c) = choices.get(activate.entity) else {
        return;
    };
    let Some(model) = models.0.get_mut(&c.pr) else {
        return;
    };
    if !may_send(&tabs, &app_model, &c.pr, &mut toasts, &time) {
        return;
    }
    send(
        &mut asks,
        load_commit(model, &c.pr, &c.load, &c.name, &c.value),
    );
}

/// The raw value a load test's field stands for, so an unchanged cut value is not saved cut.
fn saved_of(model: &CockpitModel, slug: &str, name: &str) -> Option<String> {
    let l = model.view.as_ref()?.loads.iter().find(|l| l.slug == slug)?;
    match field_of(name) {
        Field::Value(input) => l
            .inputs
            .iter()
            .find(|i| i.input.name == input)
            .map(|i| i.value.clone()),
        Field::Header(header) => l.headers.get(&header).cloned(),
        Field::Body => l.body.clone(),
        _ => None,
    }
}

#[allow(clippy::too_many_arguments)]
pub fn commit_load_fields(
    mut committed: MessageReader<FieldCommitted>,
    fields: Query<&LoadField>,
    tabs: Res<ReviewTabs>,
    app_model: Res<Model>,
    mut models: ResMut<CockpitModels>,
    mut asks: ResMut<Asks>,
    mut toasts: ResMut<Toasts>,
    time: Res<Time>,
) {
    for message in committed.read() {
        let Ok(f) = fields.get(message.entity) else {
            continue;
        };
        if !may_send(&tabs, &app_model, &f.pr, &mut toasts, &time) {
            continue;
        }
        let Some(model) = models.0.get_mut(&f.pr) else {
            continue;
        };
        let saved = saved_of(model, &f.load, &f.name);
        let value = raw_or(saved.as_deref(), &message.value);
        send(
            &mut asks,
            load_commit(model, &f.pr, &f.load, &f.name, &value),
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn on_reset(
    activate: On<Activate>,
    buttons: Query<&ResetLoadButton>,
    tabs: Res<ReviewTabs>,
    app_model: Res<Model>,
    mut models: ResMut<CockpitModels>,
    mut toasts: ResMut<Toasts>,
    time: Res<Time>,
    mut asks: ResMut<Asks>,
) {
    let Ok(ResetLoadButton { pr, load }) = buttons.get(activate.entity) else {
        return;
    };
    let Some(model) = models.0.get_mut(pr) else {
        return;
    };
    if model.pending == Some(CockpitAskKind::Reset)
        || !may_send(&tabs, &app_model, pr, &mut toasts, &time)
    {
        return;
    }
    asks.send(Ask::ResetLoad {
        pr: pr.clone(),
        load: load.clone(),
    });
    model.sent(CockpitAskKind::Reset);
}

#[allow(clippy::too_many_arguments)]
fn on_remove(
    activate: On<Activate>,
    buttons: Query<&RemoveLoadButton>,
    tabs: Res<ReviewTabs>,
    app_model: Res<Model>,
    mut models: ResMut<CockpitModels>,
    mut toasts: ResMut<Toasts>,
    time: Res<Time>,
    mut asks: ResMut<Asks>,
) {
    let Ok(RemoveLoadButton { pr, load }) = buttons.get(activate.entity) else {
        return;
    };
    let Some(model) = models.0.get_mut(pr) else {
        return;
    };
    if model.pending == Some(CockpitAskKind::Remove)
        || model.busy()
        || !may_send(&tabs, &app_model, pr, &mut toasts, &time)
    {
        return;
    }
    asks.send(Ask::RemoveLoad {
        pr: pr.clone(),
        load: load.clone(),
    });
    model.sent(CockpitAskKind::Remove);
}

#[allow(clippy::too_many_arguments)]
pub fn on_write(
    activate: On<Activate>,
    buttons: Query<&WriteLoads>,
    tabs: Res<ReviewTabs>,
    app_model: Res<Model>,
    mut models: ResMut<CockpitModels>,
    mut toasts: ResMut<Toasts>,
    time: Res<Time>,
    mut asks: ResMut<Asks>,
) {
    let Ok(WriteLoads { pr, endpoint }) = buttons.get(activate.entity) else {
        return;
    };
    let Some(model) = models.0.get_mut(pr) else {
        return;
    };
    if model.pending == Some(CockpitAskKind::Write) || model.busy() || model.tests_busy {
        return;
    }
    if !may_send(&tabs, &app_model, pr, &mut toasts, &time) {
        return;
    }
    asks.send(Ask::WriteLoads {
        pr: pr.clone(),
        ask: match endpoint {
            Some(endpoint) => LoadAsk::Endpoint {
                endpoint: endpoint.clone(),
            },
            None => LoadAsk::Fresh,
        },
    });
    model.sent(CockpitAskKind::Write);
}

fn on_open_system(
    activate: On<Activate>,
    links: Query<&OpenSystem>,
    mut tests: ResMut<TestsModels>,
) {
    let Ok(OpenSystem(pr)) = links.get(activate.entity) else {
        return;
    };
    let model = tests.0.entry(pr.clone()).or_default();
    if model.sub != SubTab::System {
        model.last_sub = SubTab::System;
        model.sub = SubTab::System;
        model.touch();
    }
}

#[allow(clippy::too_many_arguments)]
fn on_start_main(
    activate: On<Activate>,
    buttons: Query<&StartMainSystem>,
    tabs: Res<ReviewTabs>,
    app_model: Res<Model>,
    mut models: ResMut<CockpitModels>,
    mut toasts: ResMut<Toasts>,
    time: Res<Time>,
    mut asks: ResMut<Asks>,
) {
    let Ok(StartMainSystem { pr, start }) = buttons.get(activate.entity) else {
        return;
    };
    let Some(model) = models.0.get_mut(pr) else {
        return;
    };
    if *start == MainStart::Prepare {
        open_prepare_main(model);
        return;
    }
    if !may_send(&tabs, &app_model, pr, &mut toasts, &time) {
        return;
    }
    if let Some(ask) = model.click_start_main(pr) {
        asks.send(ask);
    }
}

#[allow(clippy::too_many_arguments)]
fn on_stop_main(
    activate: On<Activate>,
    buttons: Query<&StopMainSystem>,
    tabs: Res<ReviewTabs>,
    app_model: Res<Model>,
    mut models: ResMut<CockpitModels>,
    mut toasts: ResMut<Toasts>,
    time: Res<Time>,
    mut asks: ResMut<Asks>,
) {
    let Ok(StopMainSystem(pr)) = buttons.get(activate.entity) else {
        return;
    };
    let Some(model) = models.0.get_mut(pr) else {
        return;
    };
    if !may_send(&tabs, &app_model, pr, &mut toasts, &time) {
        return;
    }
    if let Some(ask) = model.click_stop_main(pr) {
        asks.send(ask);
    }
}

/// Reads main's system once per head while the cockpit shows a load test and main is ready: a
/// read needs no click. Written around change detection and announced only when something was
/// sent.
pub fn load_main_system(
    app_model: Res<Model>,
    tests: Res<TestsModels>,
    mut models: ResMut<CockpitModels>,
    mut asks: ResMut<Asks>,
) {
    if app_model.connection != Connection::Live {
        return;
    }
    let mut sent = false;
    for (pr, model) in &mut models.bypass_change_detection().0 {
        if !model.loaded || !cockpit_open(tests.0.get(pr)) || model.selected_load().is_none() {
            continue;
        }
        let Some(view) = model.view.as_ref() else {
            continue;
        };
        if view.main.phase != MainPhase::Ready {
            continue;
        }
        let head = view.head.clone();
        if !model.main_asked || model.main_asked_head.as_deref() != Some(head.as_str()) {
            asks.send(model.ask_main_system(pr, &head));
            sent = true;
        }
    }
    if sent {
        models.set_changed();
    }
}

#[cfg(test)]
mod tests {
    use clusia_core::cockpit::{
        CockpitScope, CockpitView, ItemKind, MAIN_FIRST, RunSide, SERVICES_ON_MAIN,
    };
    use clusia_core::load::{LOAD_NEEDS_MAIN, LoadInput};
    use clusia_core::system::{SystemState, SystemView};

    use super::super::center::support::{self, app_with, click, edit_model, model, pr, tell};
    use super::super::{CockpitModel, CockpitModels};
    use super::*;
    use crate::bridge::CockpitTell;
    use crate::fixture::{self, DemoCockpit, DemoSystem, demo_cockpit};
    use crate::screens::review::tests_tab::system::SystemModels;
    use crate::testing::{self, NOW};

    const TOKEN: &str = "oauth-token";

    fn load_view() -> CockpitView {
        demo_cockpit(NOW, DemoCockpit::Load)
    }

    fn token() -> ItemRef {
        ItemRef {
            kind: ItemKind::Load,
            id: TOKEN.into(),
        }
    }

    fn model_of(view: CockpitView) -> CockpitModel {
        let mut m = CockpitModel::default();
        m.apply(&CockpitTell::Loaded {
            pr: pr(),
            view: Box::new(view),
        });
        m.select(token());
        m
    }

    fn main_system(state: DemoSystem) -> SystemView {
        let mut view = fixture::demo_system(NOW, state);
        view.side = RunSide::Main;
        view
    }

    #[test]
    fn the_rate_field_reads_both_loops() {
        assert_eq!(rate_mode(""), Ok(LoadMode::Closed));
        assert_eq!(rate_mode("As fast as it goes"), Ok(LoadMode::Closed));
        assert_eq!(rate_mode(" 200 "), Ok(LoadMode::Open { rate: 200 }));
        assert!(rate_mode("0").is_err());
        assert!(rate_mode("5001").is_err());
        assert!(rate_mode("fast").is_err());
        assert_eq!(rate_text(LoadMode::Closed), AS_FAST);
        assert_eq!(rate_text(LoadMode::Open { rate: 7 }), "7");
    }

    #[test]
    fn the_limits_line_is_the_mockups() {
        assert_eq!(
            limits_text(3),
            "3 s warm-up a round, not counted · at most 256 connections, 5 000 req/s, 10 rounds × 60 s a side"
        );
        assert!(limits_text(0).starts_with("No warm-up ·"));
    }

    #[test]
    fn a_run_takes_its_warm_ups_and_rounds() {
        let view = load_view();
        let l = &view.loads[0];
        assert_eq!(run_minutes(l, true), 2, "2 × 3 s + 2 × 3 × 15 s");
        assert_eq!(run_minutes(l, false), 1, "3 s + one 15 s round");
    }

    #[test]
    fn the_first_load_test_is_selected_when_nothing_else_is() {
        let mut view = load_view();
        view.scenarios.clear();
        view.benches.clear();
        let mut m = CockpitModel::default();
        m.apply(&CockpitTell::Loaded {
            pr: pr(),
            view: Box::new(view.clone()),
        });
        assert_eq!(m.selected, Some(token()));
        view.loads.remove(0);
        m.apply(&CockpitTell::Changed {
            pr: pr(),
            view: Box::new(view),
        });
        assert_eq!(m.selected.map(|i| i.id).as_deref(), Some("oauth-status"));
    }

    #[test]
    fn a_save_sends_the_whole_overlay_with_every_pending_edit() {
        let mut m = model_of(load_view());
        let first = load_commit(&mut m, &pr(), TOKEN, "connections", "20")
            .expect("valid")
            .expect("a save");
        let Ask::SaveLoad { load, input, .. } = first else {
            panic!("{first:?}");
        };
        assert_eq!(load, TOKEN);
        assert_eq!(input.connections, Some(20));
        assert_eq!(input.mode, Some(LoadMode::Closed));
        assert_eq!(input.rounds, Some(3));
        assert_eq!(input.values["refresh_token"], "fake_rt_7c2e");
        assert_eq!(
            input.body.as_deref(),
            Some("grant_type={{grant_type}}&refresh_token={{refresh_token}}")
        );
        // A second edit while the first is in flight waits, and carries both.
        assert_eq!(load_commit(&mut m, &pr(), TOKEN, "rate", "200"), Ok(None));
        m.apply(&CockpitTell::Loaded {
            pr: pr(),
            view: Box::new(load_view()),
        });
        let super::super::Released::Send(Ask::SaveLoad { input, .. }) = m.release_queued(&pr())
        else {
            panic!("the queued save goes");
        };
        assert_eq!(
            input,
            LoadInput {
                mode: Some(LoadMode::Open { rate: 200 }),
                ..input.clone()
            }
        );
        assert_eq!(input.mode, Some(LoadMode::Open { rate: 200 }));
    }

    #[test]
    fn a_bad_value_stays_under_its_field_and_sends_nothing() {
        let mut m = model_of(load_view());
        for (name, text) in [
            ("connections", "0"),
            ("connections", "257"),
            ("secs", "61"),
            ("rounds", "11"),
            ("rate", "fast"),
            ("header:content-type", "a\nb"),
        ] {
            assert!(
                load_commit(&mut m, &pr(), TOKEN, name, text).is_err(),
                "{name}"
            );
            assert!(m.saving.is_none(), "{name}");
            assert!(m.field_errors.contains_key(&key(TOKEN, field_of(name))));
        }
        assert_eq!(
            load_commit(&mut m, &pr(), TOKEN, "header:x-not-there", "v"),
            Ok(None)
        );
    }

    #[test]
    fn the_form_is_plain_and_bounded() {
        let mut view = load_view();
        view.loads[0].path = format!("/\u{202E}{}", "p".repeat(10_000));
        view.loads[0].body = Some("line\nnext".into());
        view.loads[0]
            .headers
            .insert("x\u{202E}".into(), "v".repeat(10_000));
        let m = model_of(view);
        let l = m.selected_load().expect("selected");
        let form = load_form(&m, l, "Claude Code");
        assert!(form.body_locked, "a body with line breaks is not edited");
        assert!(
            form.headers.iter().all(
                |h| !h.label.contains('\u{202E}') && h.value.chars().count() <= VALUE_SHOWN + 1
            )
        );
        let title = load_title(l);
        assert!(!title.contains('\u{202E}') && title.chars().count() <= TITLE_SHOWN + 1);
        assert_eq!(form.write_label, "Ask Claude Code to write it again");
    }

    #[test]
    fn a_load_run_needs_both_systems_and_lifts_services_on_main() {
        let mut m = model_of(load_view());
        let item = token();
        assert_eq!(
            m.run_disabled_reason(Some(&item), false, false).as_deref(),
            Some(LOAD_NEEDS_SYSTEM)
        );
        m.pr_system = Some(SystemState::Running);
        assert_eq!(m.run_disabled_reason(Some(&item), false, false), None);
        assert_eq!(
            m.run_disabled_reason(Some(&item), true, false).as_deref(),
            Some(LOAD_NEEDS_MAIN)
        );
        m.main_system = Some(main_system(DemoSystem::Running));
        m.services = true;
        assert_eq!(m.run_disabled_reason(Some(&item), true, false), None);
        let scenario = ItemRef {
            kind: ItemKind::Scenario,
            id: support::REFRESH.into(),
        };
        assert_eq!(
            m.run_disabled_reason(Some(&scenario), true, false)
                .as_deref(),
            Some(SERVICES_ON_MAIN)
        );
        assert_eq!(
            m.run_disabled_reason(None, true, false).as_deref(),
            Some(SERVICES_ON_MAIN)
        );
        assert_eq!(m.run_disabled_reason(Some(&scenario), false, false), None);
        let mut v = load_view();
        v.main.phase = MainPhase::NeedsSetup;
        let mut setup = model_of(v);
        setup.pr_system = Some(SystemState::Running);
        assert_eq!(
            setup
                .run_disabled_reason(Some(&item), true, false)
                .as_deref(),
            Some(MAIN_FIRST)
        );
    }

    #[test]
    fn a_late_reply_never_undoes_a_newer_event_of_mains_system() {
        let mut m = model_of(load_view());
        let ask = m.click_start_main(&pr()).expect("a start");
        assert!(matches!(
            ask,
            Ask::StartMainSystem { ref recipe_hash, .. }
                if *recipe_hash == fixture::demo_main_plan(true).recipe_hash
        ));
        assert_eq!(m.click_start_main(&pr()), None, "one start at a time");
        m.apply(&CockpitTell::MainChanged {
            pr: pr(),
            view: Box::new(main_system(DemoSystem::Running)),
        });
        let mut starting = main_system(DemoSystem::Idle);
        starting.state = SystemState::Starting {
            stage: clusia_core::system::StartStage::Start,
        };
        m.apply(&CockpitTell::MainLoaded {
            pr: pr(),
            kind: CockpitAskKind::StartMain,
            view: Box::new(starting),
        });
        assert_eq!(
            m.main_system.as_ref().map(|s| &s.state),
            Some(&SystemState::Running)
        );
        assert_eq!(m.main_pending, None);
        let _ = m.click_stop_main(&pr()).expect("a stop");
        m.apply(&CockpitTell::Refused {
            pr: pr(),
            kind: CockpitAskKind::StopMain,
            message: "no\u{202E}".into(),
        });
        assert_eq!(m.main_pending, None);
        assert!(m.main_awaiting.is_empty());
        assert!(!m.main_error.as_deref().unwrap_or("").contains('\u{202E}'));
    }

    #[test]
    fn the_foot_says_what_runs_and_what_main_needs() {
        let mut m = model_of(load_view());
        m.on_main = true;
        let view = m.view.clone().expect("view");
        let l = &view.loads[0];
        assert_eq!(
            load_foot(&m, l, None).note.as_deref(),
            Some("both systems up · about 2 min")
        );
        assert!(load_foot(&m, l, Some(LOAD_NEEDS_SYSTEM)).open_system);
        assert_eq!(load_foot(&m, l, None).main, None, "not read yet");
        m.main_system = Some(main_system(DemoSystem::Idle));
        let line = load_foot(&m, l, Some(LOAD_NEEDS_MAIN))
            .main
            .expect("a line");
        assert_eq!(line.start, Some(MainStart::Start));
        assert!(!line.stop);
        m.main_system = Some(main_system(DemoSystem::Setup));
        let line = load_foot(&m, l, Some(LOAD_NEEDS_MAIN))
            .main
            .expect("a line");
        assert_eq!(line.start, Some(MainStart::Prepare));
        m.main_system = Some(main_system(DemoSystem::Running));
        let line = load_foot(&m, l, None).main.expect("a line");
        assert_eq!((line.start, line.stop), (None, true));
        m.on_main = false;
        assert_eq!(load_foot(&m, l, None).main, None);
    }

    fn load_app() -> (App, PrRef) {
        let (mut app, pr) = app_with(load_view());
        {
            let mut systems = app.world_mut().resource_mut::<SystemModels>();
            let s = systems.0.entry(pr.clone()).or_default();
            s.view = Some(fixture::demo_system(NOW, DemoSystem::Running));
            s.loaded = true;
        }
        testing::settle(&mut app);
        edit_model(&mut app, &pr, |m| m.select(token()));
        testing::recorded(&mut app);
        (app, pr)
    }

    #[test]
    fn the_load_group_lists_its_tests_and_the_endpoints_without_one() {
        let (mut app, pr) = load_app();
        for line in [
            "LOAD · ON DEMAND · 2",
            "POST /oauth/token",
            "p95 +62% · worse than main",
            "DELETE /oauth/token/{id}",
            "+ Write load tests with Claude Code",
            "Request",
            "sent only to the systems on 127.0.0.1",
            "Ask Claude Code to write it again",
        ] {
            assert!(testing::shows(&mut app, line), "{line}");
        }
        assert_eq!(
            model(&app, &pr).endpoints.len(),
            3,
            "the PR's system's endpoints are mirrored"
        );
        click::<WriteLoads>(&mut app, |w| {
            w.endpoint.as_deref() == Some("DELETE /oauth/token/{id}")
        });
        assert_eq!(
            testing::recorded(&mut app),
            [Ask::WriteLoads {
                pr: pr.clone(),
                ask: LoadAsk::Endpoint {
                    endpoint: "DELETE /oauth/token/{id}".into()
                }
            }]
        );
        assert_eq!(
            testing::count::<WriteLoads>(&mut app),
            0,
            "the write links are off while the turn is asked"
        );
    }

    #[test]
    fn the_run_carries_the_drawn_hash_and_main_starts_only_on_a_click() {
        let (mut app, pr) = load_app();
        let hash = model(&app, &pr).selected_load().expect("load").hash.clone();
        click::<super::super::center::RunThisItem>(&mut app, |b| b.item == token());
        assert_eq!(
            testing::recorded(&mut app),
            [Ask::RunCockpit {
                pr: pr.clone(),
                scope: CockpitScope::Item { item: token() },
                on_main: false,
                seen: hash,
            }]
        );
        let (mut app, pr) = load_app();
        assert!(model(&app, &pr).main_asked, "main's system was read");
        edit_model(&mut app, &pr, |m| m.on_main = true);
        assert_eq!(testing::recorded(&mut app), [], "nothing more");
        tell(
            &mut app,
            CockpitTell::MainLoaded {
                pr: pr.clone(),
                kind: CockpitAskKind::MainSystem,
                view: Box::new(main_system(DemoSystem::Idle)),
            },
        );
        assert_eq!(testing::recorded(&mut app), []);
        assert!(testing::shows(&mut app, LOAD_NEEDS_MAIN));
        assert_eq!(
            testing::count::<super::super::center::RunThisItem>(&mut app),
            0
        );
        click::<StartMainSystem>(&mut app, |b| b.pr == pr);
        assert!(matches!(
            testing::recorded(&mut app).as_slice(),
            [Ask::StartMainSystem { .. }]
        ));
    }

    #[test]
    fn open_system_goes_to_the_system_sub_tab() {
        let (mut app, pr) = app_with(load_view());
        edit_model(&mut app, &pr, |m| m.select(token()));
        assert!(testing::shows(&mut app, LOAD_NEEDS_SYSTEM));
        click::<OpenSystem>(&mut app, |o| o.0 == pr);
        let tests = &app.world().resource::<TestsModels>().0[&pr];
        assert_eq!(tests.sub, SubTab::System);
    }

    #[test]
    fn reset_and_remove_send_once() {
        let (mut app, pr) = load_app();
        let mut edited = load_view();
        edited.loads[0].edited = true;
        support::changed(&mut app, edited);
        click::<ResetLoadButton>(&mut app, |b| b.load == TOKEN);
        click::<ResetLoadButton>(&mut app, |b| b.load == TOKEN);
        assert_eq!(
            testing::recorded(&mut app),
            [Ask::ResetLoad {
                pr: pr.clone(),
                load: TOKEN.into()
            }]
        );
        let _ = app.world().resource::<CockpitModels>();
        click::<RemoveLoadButton>(&mut app, |b| b.load == TOKEN);
        assert_eq!(
            testing::recorded(&mut app),
            [Ask::RemoveLoad {
                pr,
                load: TOKEN.into()
            }]
        );
    }
}
