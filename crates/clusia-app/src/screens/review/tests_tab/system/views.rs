//! The small views the System sub-tab's regions are drawn from, and their pure builders. Each
//! region rebuilds only when its view differs from the one it drew. Every string here that came
//! from the pull request, its agent or its running code is made printable first and then cut to
//! its bound, so what is drawn (and copied) is plain, bounded text.

use std::collections::BTreeSet;

use clusia_core::printable::{printable, printable_lines};
use clusia_core::system::{
    HEALTH_TIMEOUT_DEFAULT, HttpMethod, IDLE_TEXT, NEEDS_CONTAINER, NOT_STARTED_SEND,
    SEND_HEADER_TEXT_MAX, STILL_RUNNING, STOPS_WHEN, STOPS_WHEN_KEPT, SendResult, ServiceState,
    SystemState, SystemSupport, SystemView, endpoints_from_text, health_text, network_text,
    no_endpoints_text, port_url, running_detail, send_status_text, service_text, state_detail,
    state_title, unhealthy_text, writing_endpoints_text,
};
use clusia_core::tests::{StepPlace, TestsView};

use super::{SystemModel, default_endpoint};
use crate::bridge::SystemAskKind;

/// The most characters of an endpoint's path, a port's or a process's name.
pub const PATH_SHOWN: usize = 120;
/// The most lines of an endpoint's why.
pub const WHY_LINES: usize = 3;
/// The most lines of a command.
pub const COMMAND_LINES: usize = 4;
/// The most lines of a failure's tail.
pub const TAIL_LINES_SHOWN: usize = 12;
/// The most lines of a Send's body.
pub const BODY_LINES_SHOWN: usize = 40;
/// The most characters of one line of a block, and of a one-line text.
pub const LINE_CHARS_SHOWN: usize = 400;
/// The most log lines the pane shows.
pub const LOG_SHOWN: usize = 400;
/// The most characters of one log line.
pub const LOG_LINE_SHOWN: usize = 500;
/// The most lines of the start command in the idle card.
pub const START_LINES_SHOWN: usize = 3;
/// The most characters of a curl: more than the longest one the daemon writes.
pub const CURL_SHOWN: usize = 110_000;

fn cut(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max).collect();
    out.push('…');
    out
}

/// `text` on one printable line, cut at `max` characters.
pub fn shown(text: &str, max: usize) -> String {
    cut(&printable(text), max)
}

/// The first `lines` printable lines of `text`, each cut at `max_chars`, then a last "…" line
/// when more exist.
pub fn shown_lines(text: &str, lines: usize, max_chars: usize) -> Vec<String> {
    let all = printable_lines(text);
    let mut out: Vec<String> = all.lines().take(lines).map(|l| cut(l, max_chars)).collect();
    if all.lines().count() > lines {
        out.push("…".into());
    }
    out
}

/// The first `lines` printable lines of `text`, each cut at `max_chars`, and how many more
/// there are.
fn lines_and_more(text: &str, lines: usize, max_chars: usize) -> (Vec<String>, usize) {
    let all = printable_lines(text);
    let total = all.lines().count();
    let out = all.lines().take(lines).map(|l| cut(l, max_chars)).collect();
    (out, total.saturating_sub(lines))
}

/// What the System sub-tab's body is: a message card, or the two columns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SystemShape {
    Loading,
    Offline,
    NoSystem { agent: String, can_edit: bool },
    Unavailable { reason: String },
    Columns,
}

pub fn system_shape(
    model: Option<&SystemModel>,
    connected: bool,
    agent: &str,
    can_edit: bool,
) -> SystemShape {
    let Some(view) = model.and_then(|m| m.view.as_ref()) else {
        return if connected {
            SystemShape::Loading
        } else {
            SystemShape::Offline
        };
    };
    match &view.support {
        SystemSupport::NoSystem => SystemShape::NoSystem {
            agent: printable(agent),
            can_edit,
        },
        SystemSupport::Unavailable { reason } => SystemShape::Unavailable {
            reason: printable_lines(reason),
        },
        _ => SystemShape::Columns,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dot {
    Faint,
    Green,
    Amber,
    Orange,
    /// The spinner, while the system starts or stops.
    Busy,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortRow {
    pub name: String,
    /// `http://127.0.0.1:<host port><path>`, while the system is live and the port published.
    pub url: Option<String>,
    pub inside: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceRow {
    pub name: String,
    pub text: String,
    pub dot: Dot,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetworkRow {
    pub on: bool,
    pub text: String,
    pub enabled: bool,
}

/// What **▶ Start the system** does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartGate {
    Send,
    OpenPlan,
    Disabled,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusView {
    pub dot: Dot,
    pub title: String,
    pub detail: String,
    pub line: Option<String>,
    pub note: Option<String>,
    /// Why Start cannot go now, above it.
    pub reason: Option<String>,
    /// The idle card's FROM THE RECIPE rows.
    pub recipe: Option<Vec<(&'static str, String)>>,
    pub ports: Vec<PortRow>,
    pub services: Vec<ServiceRow>,
    pub network: NetworkRow,
    pub start: Option<StartGate>,
    /// **■ Stop**, enabled or not.
    pub stop: Option<bool>,
    pub restart: Option<bool>,
    pub start_error: Option<String>,
    pub foot: Option<String>,
    /// The blocked plan's text, under `reason`.
    pub hint: Option<String>,
    /// The recipe hash the window holds, which Start, Restart and the network send.
    pub recipe_hash: Option<String>,
}

fn head7(head: &str) -> String {
    head.chars().take(7).collect()
}

fn dot_of(state: &SystemState) -> Dot {
    match state {
        SystemState::NotStarted | SystemState::Stopped { .. } => Dot::Faint,
        SystemState::Starting { .. } | SystemState::Stopping => Dot::Busy,
        SystemState::Running => Dot::Green,
        SystemState::Unhealthy => Dot::Amber,
        SystemState::Failed => Dot::Orange,
    }
}

fn service_dot(state: &ServiceState) -> Dot {
    match state {
        ServiceState::Up => Dot::Green,
        ServiceState::Starting | ServiceState::NotStarted => Dot::Faint,
        ServiceState::Exited { .. } => Dot::Orange,
    }
}

fn idle(state: &SystemState) -> bool {
    matches!(
        state,
        SystemState::NotStarted | SystemState::Stopped { .. } | SystemState::Failed
    )
}

/// The line under the head of the status card.
fn state_line(view: &SystemView) -> Option<String> {
    let check = view.spec.as_ref().and_then(health_text);
    let line = match &view.state {
        SystemState::Running => {
            let head = view.started_head.as_deref().unwrap_or(&view.head);
            running_detail(&head7(head), check.as_deref(), view.health.as_ref())
        }
        SystemState::Unhealthy => {
            let first = match (&view.failure, &check) {
                (Some(failure), _) => failure.message.clone(),
                (None, Some(check)) => {
                    let secs = view
                        .spec
                        .as_ref()
                        .and_then(|s| s.health_timeout_secs)
                        .unwrap_or(HEALTH_TIMEOUT_DEFAULT);
                    unhealthy_text(check, view.health.as_ref(), secs)
                }
                (None, None) => String::new(),
            };
            let first = first.trim_end();
            if first.is_empty() {
                STILL_RUNNING.to_string()
            } else if first.ends_with(['.', '!', '?']) {
                format!("{first} {STILL_RUNNING}")
            } else {
                // A failure message from the daemon is a phrase, not a sentence.
                format!("{first}. {STILL_RUNNING}")
            }
        }
        SystemState::NotStarted | SystemState::Stopped { .. } => IDLE_TEXT.to_string(),
        _ => return None,
    };
    Some(shown(&line, LINE_CHARS_SHOWN))
}

pub fn status_view(model: &SystemModel, tests: Option<&TestsView>, now: i64) -> StatusView {
    let plan = tests.and_then(|t| t.plan.as_ref());
    let blocked = plan.and_then(|p| {
        p.system
            .as_ref()
            .and_then(|s| s.blocked.clone())
            .or_else(|| p.blocked.clone())
    });
    let Some(view) = model.view.as_ref() else {
        return StatusView {
            dot: Dot::Faint,
            title: String::new(),
            detail: String::new(),
            line: None,
            note: None,
            reason: None,
            recipe: None,
            ports: Vec::new(),
            services: Vec::new(),
            network: NetworkRow {
                on: false,
                text: String::new(),
                enabled: false,
            },
            start: None,
            stop: None,
            restart: None,
            start_error: None,
            foot: None,
            hint: None,
            recipe_hash: None,
        };
    };
    let state = &view.state;
    let at_rest = idle(state);
    let spec = view.spec.as_ref();
    let pending = model.pending;
    let support_off = matches!(
        view.support,
        SystemSupport::NoSystem | SystemSupport::Unavailable { .. } | SystemSupport::NeedsContainer
    );
    let network_on = view.network;
    let network = NetworkRow {
        on: network_on,
        text: network_text(network_on)
            .trim_start_matches("Outbound network ")
            .to_string(),
        enabled: plan.is_some()
            && !support_off
            && !matches!(state, SystemState::Starting { .. } | SystemState::Stopping)
            && pending.is_none(),
    };
    let recipe = (at_rest).then_some(spec).flatten().map(|spec| {
        let mut rows = vec![
            (
                "start",
                shown_lines(&spec.start, START_LINES_SHOWN, LINE_CHARS_SHOWN).join("\n"),
            ),
            (
                "ports",
                spec.ports
                    .iter()
                    .map(|p| format!("{} {}", shown(&p.name, PATH_SHOWN), p.port))
                    .collect::<Vec<_>>()
                    .join(" · "),
            ),
        ];
        if let Some(health) = health_text(spec) {
            rows.push(("health", shown(&health, LINE_CHARS_SHOWN)));
        }
        if !spec.services.is_empty() {
            rows.push((
                "services",
                spec.services
                    .iter()
                    .map(|s| shown(s, PATH_SHOWN))
                    .collect::<Vec<_>>()
                    .join(", "),
            ));
        }
        rows
    });
    let live = !at_rest;
    let ports = if live {
        view.ports
            .iter()
            .map(|p| PortRow {
                name: shown(&p.name, PATH_SHOWN),
                url: port_url(p).map(|u| shown(&u, PATH_SHOWN + 30)),
                inside: format!(":{} in the container", p.port),
            })
            .collect()
    } else {
        Vec::new()
    };
    let services = if live {
        view.services
            .iter()
            .map(|s| ServiceRow {
                name: shown(&s.name, PATH_SHOWN),
                text: service_text(&s.state),
                dot: service_dot(&s.state),
            })
            .collect()
    } else {
        Vec::new()
    };
    let start = at_rest.then(|| {
        if pending.is_some() {
            return StartGate::Disabled;
        }
        match &view.support {
            SystemSupport::Ready => StartGate::Send,
            SystemSupport::NeedsApproval => StartGate::OpenPlan,
            SystemSupport::NeedsSetup { .. } if blocked.is_none() => StartGate::OpenPlan,
            _ => StartGate::Disabled,
        }
    });
    let reason = match &view.support {
        _ if !at_rest => None,
        SystemSupport::NeedsSetup { reason } => Some(shown(reason, LINE_CHARS_SHOWN)),
        SystemSupport::NeedsContainer => Some(NEEDS_CONTAINER.to_string()),
        _ => None,
    };
    let stop = match state {
        SystemState::Starting { .. } | SystemState::Running | SystemState::Unhealthy => {
            Some(pending != Some(SystemAskKind::Stop))
        }
        SystemState::Stopping => Some(false),
        _ => None,
    };
    let restart = match state {
        SystemState::Running | SystemState::Unhealthy => Some(pending.is_none()),
        SystemState::Stopping => Some(false),
        _ => None,
    };
    let foot = if live {
        Some(
            if view.keep {
                STOPS_WHEN_KEPT
            } else {
                STOPS_WHEN
            }
            .to_string(),
        )
    } else {
        spec.and_then(|s| s.note.as_deref())
            .map(|n| shown(n, LINE_CHARS_SHOWN))
    };
    StatusView {
        dot: dot_of(state),
        title: state_title(state).to_string(),
        detail: shown(&state_detail(view, now), LINE_CHARS_SHOWN),
        line: state_line(view),
        note: view.note.as_deref().map(|n| shown(n, LINE_CHARS_SHOWN)),
        reason,
        recipe,
        ports,
        services,
        network,
        start,
        stop,
        restart,
        start_error: model
            .start_error
            .as_deref()
            .map(|e| shown_lines(e, COMMAND_LINES, LINE_CHARS_SHOWN).join("\n")),
        foot,
        hint: start
            .is_some()
            .then_some(blocked)
            .flatten()
            .map(|b| shown(&b, LINE_CHARS_SHOWN)),
        recipe_hash: plan.map(|p| p.recipe_hash.clone()),
    }
}

/// The card under the status card: the start command while the system is live, or what ran
/// when it failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DetailView {
    None,
    StartCommand {
        approved: bool,
        start: String,
        /// `NAME=value` pairs; the drawer marks each as fake.
        env: Vec<String>,
        ask_why: Option<String>,
        can_edit: bool,
    },
    Failure {
        command: String,
        host: bool,
        exit: String,
        tail: Option<Vec<String>>,
        more: usize,
        ask: String,
        can_edit: bool,
    },
}

pub fn detail_view(
    model: &SystemModel,
    tests: Option<&TestsView>,
    agent: &str,
    can_edit: bool,
) -> DetailView {
    let Some(view) = model.view.as_ref() else {
        return DetailView::None;
    };
    let agent = printable(agent);
    let failed = matches!(view.state, SystemState::Failed | SystemState::Unhealthy);
    if let (Some(failure), true) = (&view.failure, failed) {
        let (tail, more) = match failure.process {
            Some(_) => (None, 0),
            None => {
                let all = printable_lines(&failure.tail);
                let lines: Vec<&str> = all.lines().collect();
                let more = lines.len().saturating_sub(TAIL_LINES_SHOWN);
                (
                    Some(
                        lines[more..]
                            .iter()
                            .map(|l| cut(l, LINE_CHARS_SHOWN))
                            .collect(),
                    ),
                    more,
                )
            }
        };
        return DetailView::Failure {
            command: shown_lines(&failure.command, COMMAND_LINES, LINE_CHARS_SHOWN).join("\n"),
            host: failure.place == StepPlace::Host,
            exit: failure
                .exit_code
                .map_or_else(|| "—".to_string(), |c| c.to_string()),
            tail,
            more,
            ask: if view.state == SystemState::Failed {
                format!("Ask {agent} to fix the start")
            } else {
                format!("Ask {agent} why")
            },
            can_edit,
        };
    }
    let live = matches!(
        view.state,
        SystemState::Starting { .. }
            | SystemState::Running
            | SystemState::Stopping
            | SystemState::Unhealthy
    );
    match (&view.spec, live) {
        (Some(spec), true) => DetailView::StartCommand {
            approved: tests
                .and_then(|t| t.plan.as_ref())
                .and_then(|p| p.system.as_ref())
                .is_some_and(|s| s.approved),
            start: shown_lines(&spec.start, COMMAND_LINES, LINE_CHARS_SHOWN).join("\n"),
            env: spec
                .env
                .iter()
                .map(|(k, v)| shown(&format!("{k}={v}"), LINE_CHARS_SHOWN))
                .collect(),
            ask_why: (view.state == SystemState::Unhealthy).then(|| format!("Ask {agent} why")),
            can_edit,
        },
        _ => DetailView::None,
    }
}

/// How Where to test lets the reviewer send.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndpointsMode {
    Idle,
    Live { anyway: bool },
    Waiting { offer_anyway: bool },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SendButton {
    Hidden,
    Enabled { primary: bool, label: &'static str },
    Sending,
}

/// A Send's answer as drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResultView {
    /// `200 OK`, or what failed.
    pub status: String,
    pub ok: bool,
    /// The time, the size and the age.
    pub meta: String,
    pub header_count: usize,
    /// `name: value` lines, while they are open.
    pub headers: Option<Vec<String>>,
    pub body: Vec<String>,
    pub more: usize,
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EndpointRow {
    pub id: String,
    pub method: HttpMethod,
    pub path: String,
    pub sub: String,
    pub why: String,
    pub selected: bool,
    /// The curl as drawn, which Copy curl copies.
    pub curl: Option<String>,
    pub send: SendButton,
    pub hint: Option<&'static str>,
    pub result: Option<ResultView>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EndpointsCardView {
    pub mode: EndpointsMode,
    pub from: String,
    pub stale: bool,
    pub can_ask: bool,
    pub writing: Option<String>,
    pub failed: Option<String>,
    pub note: Option<String>,
    pub empty: Option<String>,
    pub rows: Vec<EndpointRow>,
}

fn age_text(now: i64, at: i64) -> String {
    let secs = (now - at).max(0);
    if secs < 60 {
        "just now".to_string()
    } else {
        format!("{} min ago", secs / 60)
    }
}

fn result_view(r: &SendResult, headers_open: bool, now: i64) -> ResultView {
    let full = printable(&send_status_text(r));
    let (status, rest) = match (r.status, full.split_once(" · ")) {
        (Some(_), Some((status, rest))) => (status.to_string(), Some(rest.to_string())),
        _ => (full.clone(), None),
    };
    let age = age_text(now, r.at);
    let meta = match rest {
        Some(rest) => format!("{rest} · {age}"),
        None => age,
    };
    let (body, more) = lines_and_more(&r.body, BODY_LINES_SHOWN, LINE_CHARS_SHOWN);
    ResultView {
        status: cut(&status, LINE_CHARS_SHOWN),
        ok: r.error.is_none() && r.status.is_some_and(|s| (200..=399).contains(&s)),
        meta: cut(&meta, LINE_CHARS_SHOWN),
        header_count: r.headers.len(),
        headers: headers_open.then(|| {
            r.headers
                .iter()
                .map(|(name, value)| shown(&format!("{name}: {value}"), SEND_HEADER_TEXT_MAX))
                .collect()
        }),
        body,
        more,
        truncated: r.truncated,
    }
}

pub fn endpoints_view(model: &SystemModel, agent: &str, now: i64) -> EndpointsCardView {
    let agent = printable(agent);
    let mut card = EndpointsCardView {
        mode: EndpointsMode::Idle,
        from: endpoints_from_text(&agent),
        stale: false,
        can_ask: !model.writing_asked,
        writing: None,
        failed: None,
        note: None,
        empty: None,
        rows: Vec::new(),
    };
    let Some(view) = model.view.as_ref() else {
        return card;
    };
    let endpoints = &view.endpoints;
    card.mode = match view.state {
        SystemState::Running => EndpointsMode::Live { anyway: false },
        SystemState::Unhealthy if model.send_anyway => EndpointsMode::Live { anyway: true },
        SystemState::Unhealthy => EndpointsMode::Waiting { offer_anyway: true },
        SystemState::Starting { .. } | SystemState::Stopping => EndpointsMode::Waiting {
            offer_anyway: false,
        },
        _ => EndpointsMode::Idle,
    };
    card.stale = endpoints.stale;
    card.can_ask = !(endpoints.writing || model.writing_asked);
    card.writing = endpoints.writing.then(|| writing_endpoints_text(&agent));
    card.failed = endpoints
        .failed
        .as_deref()
        .map(|f| shown(f, LINE_CHARS_SHOWN));
    card.note = endpoints
        .note
        .as_deref()
        .map(|n| shown(n, LINE_CHARS_SHOWN));
    card.empty = endpoints.list.is_empty().then(|| no_endpoints_text(&agent));
    let selected = model
        .selected_endpoint
        .clone()
        .filter(|id| endpoints.list.iter().any(|e| e.id == *id))
        .or_else(|| default_endpoint(view));
    card.rows = endpoints
        .list
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let is_selected = selected.as_deref() == Some(e.id.as_str());
            let curl = e
                .curl
                .as_deref()
                .map(|c| cut(&printable_lines(c), CURL_SHOWN));
            let (send, hint) = match card.mode {
                EndpointsMode::Live { anyway } => match curl {
                    None => (SendButton::Hidden, Some(NOT_STARTED_SEND)),
                    Some(_) if model.sending.contains(&e.id) => (SendButton::Sending, None),
                    Some(_) => (
                        SendButton::Enabled {
                            primary: is_selected,
                            label: if anyway { "Send anyway" } else { "Send" },
                        },
                        None,
                    ),
                },
                EndpointsMode::Idle if i == 0 => (SendButton::Hidden, Some(NOT_STARTED_SEND)),
                _ => (SendButton::Hidden, None),
            };
            let live = matches!(card.mode, EndpointsMode::Live { .. });
            let newest = match (&e.last, model.sent.get(&e.id)) {
                (Some(last), Some(sent)) if sent.at > last.at => Some(sent),
                (Some(last), _) => Some(last),
                (None, sent) => sent,
            };
            let mut sub = format!(" · {}", shown(&e.endpoint.port, PATH_SHOWN));
            if e.endpoint.new {
                sub.push_str(" · new");
            }
            EndpointRow {
                id: e.id.clone(),
                method: e.endpoint.method,
                path: shown(&e.endpoint.path, PATH_SHOWN),
                sub,
                why: shown_lines(&e.endpoint.why, WHY_LINES, LINE_CHARS_SHOWN).join("\n"),
                selected: is_selected,
                result: (live && is_selected)
                    .then_some(newest)
                    .flatten()
                    .map(|r| result_view(r, model.headers_open.contains(&e.id), now)),
                curl,
                send,
                hint,
            }
        })
        .collect();
    card
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogTabView {
    pub id: String,
    pub label: String,
    pub selected: bool,
    /// The process is a service that exited.
    pub bad: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogsCardView {
    pub tabs: Vec<LogTabView>,
    pub follow: bool,
    /// The lines held but not shown, before the first shown one.
    pub earlier: usize,
    pub lines: Vec<String>,
    /// The indexes in `lines` of the window's own markers.
    pub markers: BTreeSet<usize>,
    pub empty: bool,
}

pub fn logs_view(model: &SystemModel) -> LogsCardView {
    let processes = model
        .view
        .as_ref()
        .map(|v| v.processes.as_slice())
        .unwrap_or_default();
    let shown_id = model.shown_process();
    let exited = |id: &str| {
        let Some(name) = id.strip_prefix("service:") else {
            return false;
        };
        model.view.as_ref().is_some_and(|v| {
            v.services
                .iter()
                .any(|s| s.name == name && matches!(s.state, ServiceState::Exited { .. }))
        })
    };
    let tabs = processes
        .iter()
        .map(|p| LogTabView {
            id: p.id.clone(),
            label: shown(&p.label, PATH_SHOWN),
            selected: shown_id == Some(p.id.as_str()),
            bad: exited(&p.id),
        })
        .collect();
    let mut lines = Vec::new();
    let mut markers = BTreeSet::new();
    let mut earlier = 0;
    if let Some(log) = shown_id.and_then(|id| model.log_for(id)) {
        earlier = log.entries.len().saturating_sub(LOG_SHOWN);
        for (i, entry) in log.entries.iter().skip(earlier).enumerate() {
            if entry.n == 0 {
                markers.insert(i);
            }
            lines.push(shown(&entry.text, LOG_LINE_SHOWN));
        }
    }
    LogsCardView {
        tabs,
        follow: model.follow,
        earlier,
        lines,
        markers,
        empty: processes.is_empty(),
    }
}

#[cfg(test)]
mod tests;
