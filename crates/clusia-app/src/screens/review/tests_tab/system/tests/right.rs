//! The right column drawn in the app: Where to test and Logs.

use clusia_core::system::{
    LOGS_EMPTY, NOT_STARTED_SEND, SEND_HEADER_TEXT_MAX, STALE_ENDPOINTS, SystemView, TRUNCATED,
    WAITING_HEALTHY,
};

use super::*;
use crate::bridge::Toasts;
use crate::clock::Clock;
use crate::fixture::demo_send_result;
use crate::screens::review::tests_tab::detail::LogEnd;
use crate::screens::review::tests_tab::system::endpoints::{
    AskAgain, BodyText, CopyCurl, CurlText, EndpointRowBox, EndpointsBuilt, HeadersToggle,
    RefreshEndpoints, SendAnyway, SendButtonFor,
};
use crate::screens::review::tests_tab::system::frame::{SystemEndpointsCard, system_app};
use crate::screens::review::tests_tab::system::logs::{
    CopyLogs, FollowToggle, LogPane, LogPaneBuilt, LogTab, LogTabsBuilt, LogText,
};
use crate::theme::Swatch;
use crate::ui::kit::Ink;
use crate::ui::markdown::build::CopiedText;

const HOSTILE: [&str; 5] = ["[x](http://e.vil)", "**b**", "\u{202E}", "\x1b[31m", "\r"];

fn hostile() -> String {
    format!("{} {}", HOSTILE.join(" "), "w".repeat(10_000))
}

fn clean(s: &str) -> bool {
    !s.chars().any(|c| {
        c.is_control() && c != '\n'
            || matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
    })
}

fn change(app: &mut App, pr: &PrRef, view: SystemView) {
    testing::tell(
        app,
        Tell::System(SystemTell::Changed {
            pr: pr.clone(),
            view: Box::new(view),
        }),
    );
    testing::settle(app);
}

fn running_with(edit: impl FnOnce(&mut SystemView)) -> SystemView {
    let mut v = demo_system(NOW, DemoSystem::Running);
    edit(&mut v);
    v
}

fn built(app: &mut App) -> EndpointsCardView {
    let card = testing::find::<SystemEndpointsCard>(app, |_| true);
    app.world().get::<EndpointsBuilt>(card).unwrap().0.clone()
}

fn texts(app: &mut App) -> Vec<(Entity, String)> {
    let mut q = app.world_mut().query::<(Entity, &Text)>();
    q.iter(app.world()).map(|(e, t)| (e, t.0.clone())).collect()
}

fn ink_of(app: &mut App, needle: &str) -> Swatch {
    let (e, _) = texts(app)
        .into_iter()
        .find(|(_, t)| t == needle)
        .unwrap_or_else(|| panic!("{needle} is drawn"));
    app.world().get::<Ink>(e).unwrap().0
}

fn toast_texts(app: &App) -> Vec<String> {
    app.world()
        .resource::<Toasts>()
        .0
        .iter()
        .map(|t| t.text.clone())
        .collect()
}

fn send_of(app: &mut App, id: &str) -> Option<Entity> {
    let mut q = app.world_mut().query::<(Entity, &SendButtonFor)>();
    q.iter(app.world())
        .find(|(_, s)| s.id == id)
        .map(|(e, _)| e)
}

fn log_text(app: &mut App) -> (Entity, String) {
    let e = testing::find::<LogText>(app, |_| true);
    let mut whole = app.world().get::<Text>(e).unwrap().0.clone();
    for span in app.world().get::<Children>(e).into_iter().flatten() {
        whole.push_str(
            app.world()
                .get::<bevy::text::TextSpan>(*span)
                .map_or("", |s| &s.0),
        );
    }
    (e, whole)
}

/// When the text was last written.
fn text_tick(app: &App, text: Entity) -> bevy::ecs::change_detection::Tick {
    app.world()
        .entity(text)
        .get_ref::<Text>()
        .unwrap()
        .last_changed()
}

fn tail(app: &mut App, pr: &PrRef, process: &str, lines: Vec<String>) {
    testing::tell(
        app,
        Tell::System(SystemTell::Tail {
            pr: pr.clone(),
            tail: Box::new(LogTail {
                process: process.into(),
                first: 1,
                lines,
            }),
        }),
    );
    testing::settle(app);
}

fn batch(app: &mut App, pr: &PrRef, process: &str, first: u64, lines: Vec<String>) {
    testing::tell(
        app,
        Tell::System(SystemTell::Logs {
            pr: pr.clone(),
            process: process.into(),
            first,
            lines,
            skipped: 0,
        }),
    );
}

#[test]
fn send_shows_status_time_headers_and_a_bounded_body() {
    let (mut app, pr) = system_app(DemoSystem::Running);
    let post = demo_system(NOW, DemoSystem::Running).endpoints.list[0]
        .id
        .clone();
    let with_last = |edit: &dyn Fn(&mut clusia_core::system::SendResult)| {
        running_with(|v| {
            let mut last = demo_send_result(&post, NOW - 5);
            last.headers = vec![
                ("content-type".into(), "application/json".into()),
                ("x-long".into(), "v".repeat(1_000)),
            ];
            edit(&mut last);
            v.endpoints.list[0].last = Some(last);
        })
    };
    change(&mut app, &pr, with_last(&|_| {}));
    assert!(testing::shows(&mut app, "200 OK"));
    assert!(testing::shows(&mut app, "38 ms · 214 B · just now"));
    assert!(testing::shows(&mut app, "headers · 2"));
    assert!(!testing::shows(&mut app, "content-type: application/json"));
    assert_eq!(ink_of(&mut app, "200 OK"), Swatch::Green);

    let toggle = testing::find::<HeadersToggle>(&mut app, |h| h.id == post);
    testing::activate(&mut app, toggle);
    testing::settle(&mut app);
    let (_, headers) = texts(&mut app)
        .into_iter()
        .find(|(_, t)| t.starts_with("content-type: application/json"))
        .expect("the headers are drawn");
    let long = headers.lines().nth(1).unwrap();
    assert!(long.starts_with("x-long: "));
    assert!(long.chars().count() <= SEND_HEADER_TEXT_MAX + 1);

    let line = "b".repeat(1_000);
    change(
        &mut app,
        &pr,
        with_last(&|r| r.body = vec![line.as_str(); 60].join("\n")),
    );
    let body = testing::find::<BodyText>(&mut app, |b| b.0 == pr);
    let drawn = app.world().get::<Text>(body).unwrap().0.clone();
    assert_eq!(drawn.lines().count(), BODY_LINES_SHOWN);
    assert!(
        drawn
            .lines()
            .all(|l| l.chars().count() <= LINE_CHARS_SHOWN + 1)
    );
    assert!(testing::shows(&mut app, "+ 20 more lines"));

    change(
        &mut app,
        &pr,
        with_last(&|r| {
            r.body = String::new();
            r.truncated = true;
        }),
    );
    assert!(testing::shows(&mut app, "No body"));
    assert!(testing::shows(&mut app, TRUNCATED));

    change(
        &mut app,
        &pr,
        with_last(&|r| {
            r.status = Some(503);
            r.reason = Some("Service Unavailable".into());
        }),
    );
    assert_eq!(ink_of(&mut app, "503 Service Unavailable"), Swatch::Orange);
    change(
        &mut app,
        &pr,
        with_last(&|r| {
            r.status = None;
            r.error = Some("Could not connect".into());
        }),
    );
    assert_eq!(ink_of(&mut app, "Could not connect"), Swatch::Orange);

    change(&mut app, &pr, with_last(&|_| {}));
    app.world_mut().resource_mut::<Clock>().0 = Some(NOW + 120);
    testing::settle(&mut app);
    assert!(testing::shows(&mut app, "38 ms · 214 B · 2 min ago"));
}

#[test]
fn send_anyway_appears_only_when_unhealthy() {
    let (mut app, pr) = system_app(DemoSystem::Running);
    assert_eq!(testing::count::<SendAnyway>(&mut app), 0);
    assert!(
        built(&mut app)
            .rows
            .iter()
            .all(|r| matches!(r.send, SendButton::Enabled { label: "Send", .. }))
    );
    assert_eq!(testing::count::<SendButtonFor>(&mut app), 3);

    change(&mut app, &pr, demo_system(NOW, DemoSystem::Unhealthy));
    assert!(testing::shows(&mut app, WAITING_HEALTHY));
    assert_eq!(testing::count::<SendButtonFor>(&mut app), 0);
    let anyway = testing::find::<SendAnyway>(&mut app, |s| s.0 == pr);
    testing::activate(&mut app, anyway);
    testing::settle(&mut app);
    assert!(
        !testing::recorded(&mut app)
            .iter()
            .any(|a| matches!(a, Ask::SendEndpoint { .. })),
        "no Send"
    );
    assert_eq!(testing::count::<SendButtonFor>(&mut app), 3);
    assert!(built(&mut app).rows.iter().all(|r| matches!(
        r.send,
        SendButton::Enabled {
            label: "Send anyway",
            ..
        }
    )));

    change(&mut app, &pr, demo_system(NOW, DemoSystem::Running));
    change(&mut app, &pr, demo_system(NOW, DemoSystem::Unhealthy));
    assert_eq!(testing::count::<SendButtonFor>(&mut app), 0, "it was reset");
    assert_eq!(testing::count::<SendAnyway>(&mut app), 1);

    change(&mut app, &pr, demo_system(NOW, DemoSystem::Idle));
    assert_eq!(testing::count::<SendAnyway>(&mut app), 0);
    assert_eq!(testing::count::<SendButtonFor>(&mut app), 0);
}

#[test]
fn send_goes_on_the_drawn_row_and_marks_it_sending() {
    let (mut app, pr) = system_app(DemoSystem::Running);
    let rows = built(&mut app).rows;
    let a = rows.iter().find(|r| r.selected).unwrap().id.clone();
    let b = rows.iter().find(|r| !r.selected).unwrap().id.clone();
    let send_b = send_of(&mut app, &b).unwrap();
    testing::activate(&mut app, send_b);
    testing::activate(&mut app, send_b);
    assert_eq!(
        testing::recorded(&mut app),
        vec![Ask::SendEndpoint {
            pr: pr.clone(),
            endpoint: b.clone(),
        }],
        "one Send per click of an enabled button"
    );
    testing::settle(&mut app);
    assert!(send_of(&mut app, &b).is_none());
    let row = built(&mut app)
        .rows
        .into_iter()
        .find(|r| r.id == b)
        .unwrap();
    assert_eq!(row.send, SendButton::Sending);
    assert!(testing::shows(&mut app, "Sending…"));

    let send_a = send_of(&mut app, &a).expect("the other rows still send");
    testing::activate(&mut app, send_a);
    assert_eq!(
        testing::recorded(&mut app),
        vec![Ask::SendEndpoint {
            pr: pr.clone(),
            endpoint: a.clone(),
        }]
    );

    let mut answer = demo_send_result(&b, NOW);
    answer.status = Some(201);
    answer.reason = Some("Created".into());
    testing::tell(
        &mut app,
        Tell::System(SystemTell::Sent {
            pr: pr.clone(),
            result: Box::new(answer),
        }),
    );
    testing::settle(&mut app);
    assert!(send_of(&mut app, &b).is_some());
    assert!(testing::shows(&mut app, "201 Created"));
}

#[test]
fn a_refused_send_frees_its_button() {
    let (mut app, pr) = system_app(DemoSystem::Running);
    let id = built(&mut app).rows[1].id.clone();
    let send = send_of(&mut app, &id).unwrap();
    testing::activate(&mut app, send);
    testing::settle(&mut app);
    assert!(send_of(&mut app, &id).is_none());
    testing::tell(
        &mut app,
        Tell::Notice {
            text: NOT_SENT.into(),
            warning: true,
        },
    );
    testing::tell(
        &mut app,
        Tell::System(SystemTell::Refused {
            pr: pr.clone(),
            kind: SystemAskKind::Send,
            target: Some(id.clone()),
            message: NOT_SENT.into(),
        }),
    );
    testing::settle(&mut app);
    assert!(send_of(&mut app, &id).is_some());
    let row = built(&mut app)
        .rows
        .into_iter()
        .find(|r| r.id == id)
        .unwrap();
    assert!(matches!(
        row.send,
        SendButton::Enabled { label: "Send", .. }
    ));
    assert!(app.world().resource::<Toasts>().0.iter().any(|t| t.warning));
}

#[test]
fn copy_puts_on_the_clipboard_exactly_what_is_drawn() {
    let (mut app, pr) = system_app(DemoSystem::Running);
    app.init_resource::<CopiedText>();
    let raw = format!("curl {} -X POST", hostile());
    change(
        &mut app,
        &pr,
        running_with(|v| v.endpoints.list[0].curl = Some(raw.clone())),
    );
    let id = built(&mut app).rows[0].id.clone();
    let pane = testing::find::<CurlText>(&mut app, |c| c.id == id);
    let drawn = app.world().get::<Text>(pane).unwrap().0.clone();
    let copy = testing::find::<CopyCurl>(&mut app, |c| c.id == id);
    testing::activate(&mut app, copy);
    let copied = app.world().resource::<CopiedText>().0.clone();
    assert_eq!(copied, vec![drawn.clone()]);
    assert_ne!(copied[0], raw, "not the raw curl");
    assert!(clean(&copied[0]));
    assert!(toast_texts(&app).contains(&"Copied the curl".to_string()));

    let mut lines: Vec<String> = HOSTILE.iter().map(|s| format!("a {s} b")).collect();
    lines.push("z".repeat(10_000));
    tail(&mut app, &pr, "start", lines.clone());
    let (_, pane_text) = log_text(&mut app);
    let copy = testing::find::<CopyLogs>(&mut app, |c| c.0 == pr);
    testing::activate(&mut app, copy);
    let copied = app.world().resource::<CopiedText>().0[1].clone();
    assert_eq!(copied, pane_text, "no earlier line here: the whole pane");
    assert_eq!(copied.lines().count(), lines.len());
    assert!(clean(&copied));
    assert!(
        copied
            .lines()
            .all(|l| l.chars().count() <= LOG_LINE_SHOWN + 1)
    );
    assert!(toast_texts(&app).contains(&format!("Copied {} lines", lines.len())));
}

#[test]
fn copy_leaves_the_earlier_line_out() {
    let (mut app, pr) = system_app(DemoSystem::Running);
    app.init_resource::<CopiedText>();
    let lines: Vec<String> = (1..=LOG_SHOWN as u64 + 5)
        .map(|i| format!("line {i}"))
        .collect();
    tail(&mut app, &pr, "start", lines);
    let (_, pane_text) = log_text(&mut app);
    assert!(pane_text.starts_with("… 5 earlier lines not shown\nline 6"));
    let copy = testing::find::<CopyLogs>(&mut app, |c| c.0 == pr);
    testing::activate(&mut app, copy);
    let copied = app.world().resource::<CopiedText>().0[0].clone();
    assert!(copied.starts_with("line 6\n"));
    assert_eq!(copied.lines().count(), LOG_SHOWN);
}

#[test]
fn hostile_endpoint_text_is_drawn_as_plain_text() {
    let (mut app, pr) = system_app(DemoSystem::Running);
    let bad = hostile();
    change(
        &mut app,
        &pr,
        running_with(|v| {
            let e = &mut v.endpoints.list[0];
            e.endpoint.path = format!("/x{bad}");
            e.endpoint.why = bad.clone();
            let mut last = demo_send_result(&e.id, NOW - 5);
            last.headers = vec![("x-bad".into(), bad.clone())];
            last.body = bad.clone();
            e.last = Some(last);
            v.endpoints.failed = Some(bad.clone());
            v.endpoints.note = Some(bad.clone());
        }),
    );
    let toggle = testing::find::<HeadersToggle>(&mut app, |_| true);
    testing::activate(&mut app, toggle);
    testing::settle(&mut app);
    let card = testing::find::<SystemEndpointsCard>(&mut app, |_| true);
    let mut under = vec![card];
    let mut i = 0;
    while i < under.len() {
        if let Some(children) = app.world().get::<Children>(under[i]) {
            under.extend(children.iter());
        }
        i += 1;
    }
    let mut drawn = 0;
    for e in &under {
        if let Some(t) = app.world().get::<Text>(*e) {
            assert!(clean(&t.0), "{:?} is plain", t.0);
            if t.0.contains("[x](http://e.vil)") {
                drawn += 1;
            }
        }
        assert!(
            app.world()
                .get::<crate::ui::markdown::build::MdLink>(*e)
                .is_none()
        );
        assert!(
            app.world()
                .get::<crate::ui::markdown::build::MdBody>(*e)
                .is_none()
        );
    }
    assert!(
        drawn >= 5,
        "path, why, header, body, failed and note are drawn as text"
    );
}

#[test]
fn idle_mode_draws_rows_without_buttons_and_the_hint() {
    let (mut app, pr) = system_app(DemoSystem::Idle);
    assert_eq!(testing::count::<EndpointRowBox>(&mut app), 3);
    assert_eq!(testing::count::<CopyCurl>(&mut app), 0);
    assert_eq!(testing::count::<SendButtonFor>(&mut app), 0);
    assert!(testing::shows(&mut app, NOT_STARTED_SEND));
    assert_eq!(built(&mut app).rows[0].hint, Some(NOT_STARTED_SEND));

    testing::recorded(&mut app);
    change(
        &mut app,
        &pr,
        running_with(|v| {
            v.state = SystemState::Starting {
                stage: StartStage::Health,
            }
        }),
    );
    assert!(testing::shows(&mut app, WAITING_HEALTHY));
    assert_eq!(testing::count::<EndpointRowBox>(&mut app), 0);
    assert_eq!(testing::count::<SendAnyway>(&mut app), 0);
    assert!(
        !testing::recorded(&mut app)
            .iter()
            .any(|a| matches!(a, Ask::SendEndpoint { .. } | Ask::WriteEndpoints(_)))
    );
}

#[test]
fn ask_again_and_refresh_send_write_endpoints_once() {
    let (mut app, pr) = system_app(DemoSystem::Running);
    assert_eq!(testing::count::<RefreshEndpoints>(&mut app), 0);
    assert!(!testing::shows(&mut app, STALE_ENDPOINTS));
    let ask = testing::find::<AskAgain>(&mut app, |a| a.0 == pr);
    testing::activate(&mut app, ask);
    testing::activate(&mut app, ask);
    assert_eq!(
        testing::recorded(&mut app),
        vec![Ask::WriteEndpoints(pr.clone())]
    );
    testing::settle(&mut app);
    assert_eq!(testing::count::<AskAgain>(&mut app), 0, "off while asked");
    assert!(testing::shows(&mut app, "Ask again"));

    change(&mut app, &pr, running_with(|v| v.endpoints.writing = true));
    assert!(
        !testing::shows(&mut app, "Ask again"),
        "hidden while writing"
    );
    assert!(testing::shows(&mut app, "is reading the endpoints…"));
    assert_eq!(testing::count::<crate::ui::spinner::Spinner>(&mut app), 1);

    testing::tell(
        &mut app,
        Tell::System(SystemTell::Acked {
            pr: pr.clone(),
            kind: SystemAskKind::Write,
        }),
    );
    change(&mut app, &pr, running_with(|v| v.endpoints.stale = true));
    assert!(testing::shows(&mut app, STALE_ENDPOINTS));
    assert_eq!(testing::count::<crate::ui::spinner::Spinner>(&mut app), 0);
    let refresh = testing::find::<RefreshEndpoints>(&mut app, |r| r.0 == pr);
    testing::activate(&mut app, refresh);
    assert_eq!(
        testing::recorded(&mut app),
        vec![Ask::WriteEndpoints(pr.clone())]
    );

    change(&mut app, &pr, running_with(|v| v.endpoints.list.clear()));
    assert!(testing::shows(&mut app, "No changed endpoints yet."));
    assert!(testing::shows(&mut app, "Ask again"));
}

#[test]
fn the_pane_redraws_only_for_the_shown_process() {
    let (mut app, pr) = system_app(DemoSystem::Running);
    tail(
        &mut app,
        &pr,
        "start",
        vec!["line 1".into(), "line 2".into()],
    );
    let pane = testing::find::<LogPane>(&mut app, |_| true);
    let (text, before) = log_text(&mut app);
    assert_eq!(before, "line 1\nline 2");
    let tabs = testing::find::<LogTabsBuilt>(&mut app, |_| true);
    let tab_children = app.world().get::<Children>(tabs).unwrap().to_vec();

    batch(&mut app, &pr, "start", 3, vec!["line 3".into()]);
    testing::settle(&mut app);
    assert_eq!(testing::find::<LogPane>(&mut app, |_| true), pane);
    assert_eq!(log_text(&mut app), (text, "line 1\nline 2\nline 3".into()));

    let built_before = app.world().get::<LogPaneBuilt>(pane).cloned();
    let written = text_tick(&app, text);
    batch(&mut app, &pr, "service:postgres", 1, vec!["pg 1".into()]);
    testing::settle(&mut app);
    assert_eq!(
        text_tick(&app, text),
        written,
        "another process's batch leaves the text alone"
    );
    assert_eq!(app.world().get::<LogPaneBuilt>(pane).cloned(), built_before);
    assert_eq!(
        app.world().get::<Children>(tabs).unwrap().to_vec(),
        tab_children,
        "the tabs are not rebuilt"
    );

    change(
        &mut app,
        &pr,
        running_with(|v| {
            v.services[0].state = clusia_core::system::ServiceState::Exited { code: Some(1) }
        }),
    );
    assert_ne!(
        app.world().get::<Children>(tabs).unwrap().to_vec(),
        tab_children,
        "a dot rebuilds the tabs"
    );
    assert_eq!(log_text(&mut app).0, text, "and not the pane");
}

#[test]
fn a_restart_draws_the_new_runs_first_lines() {
    let (mut app, pr) = system_app(DemoSystem::Running);
    tail(
        &mut app,
        &pr,
        "start",
        (1..=1_500).map(|i| format!("old {i}")).collect(),
    );
    assert!(log_text(&mut app).1.ends_with("old 1500"));
    testing::tell(
        &mut app,
        Tell::System(SystemTell::Changed {
            pr: pr.clone(),
            view: Box::new(running_with(|v| {
                v.state = SystemState::Starting {
                    stage: StartStage::Start,
                }
            })),
        }),
    );
    batch(&mut app, &pr, "start", 1, vec!["line 1".into()]);
    testing::settle(&mut app);
    let (_, shown) = log_text(&mut app);
    assert_eq!(shown, "line 1");
}

#[test]
fn follow_keeps_the_end_and_off_leaves_the_scroll() {
    let (mut app, pr) = system_app(DemoSystem::Running);
    let pane = testing::find::<LogPane>(&mut app, |_| true);
    assert!(app.world().get::<LogEnd>(pane).is_some(), "on by default");
    let follow = testing::find::<FollowToggle>(&mut app, |f| f.0 == pr);
    testing::activate(&mut app, follow);
    testing::settle(&mut app);
    assert!(app.world().get::<LogEnd>(pane).is_none());
    assert!(!app.world().resource::<SystemModels>().0[&pr].follow);
    app.world_mut().get_mut::<ScrollPosition>(pane).unwrap().0.y = 7.0;
    batch(&mut app, &pr, "start", 7, vec!["more".into()]);
    testing::settle(&mut app);
    assert_eq!(
        app.world().get::<ScrollPosition>(pane).unwrap().0.y,
        7.0,
        "off leaves the scroll"
    );
    let follow = testing::find::<FollowToggle>(&mut app, |f| f.0 == pr);
    testing::activate(&mut app, follow);
    testing::settle(&mut app);
    assert!(app.world().get::<LogEnd>(pane).is_some(), "follows again");
    assert!(testing::recorded(&mut app).is_empty(), "no ask");
}

#[test]
fn a_failure_selects_its_tab_once() {
    let (mut app, pr) = system_app(DemoSystem::Unhealthy);
    let selected = |app: &mut App| {
        let tabs = testing::find::<LogTabsBuilt>(app, |_| true);
        app.world()
            .get::<LogTabsBuilt>(tabs)
            .unwrap()
            .tabs
            .iter()
            .find(|t| t.selected)
            .map(|t| (t.id.clone(), t.bad))
    };
    assert_eq!(selected(&mut app), Some(("service:postgres".into(), true)));
    assert!(
        app.world().resource::<SystemModels>().0[&pr].logs["service:postgres"]
            .asked
            .is_some(),
        "its tail is read"
    );
    tail(
        &mut app,
        &pr,
        "service:postgres",
        crate::fixture::demo_system_logs("service:postgres").lines,
    );
    assert!(
        log_text(&mut app)
            .1
            .ends_with("postgres exited with code 1")
    );

    let api = testing::find::<LogTab>(&mut app, |t| t.id == "start");
    testing::activate(&mut app, api);
    testing::settle(&mut app);
    change(&mut app, &pr, demo_system(NOW, DemoSystem::Unhealthy));
    assert_eq!(selected(&mut app), Some(("start".into(), false)));
}

#[test]
fn logs_empty_draws_the_empty_text() {
    let (mut app, _pr) = system_app(DemoSystem::Idle);
    assert!(testing::shows(&mut app, LOGS_EMPTY));
    assert_eq!(testing::count::<FollowToggle>(&mut app), 0);
    assert_eq!(testing::count::<CopyLogs>(&mut app), 0);
    assert_eq!(testing::count::<LogTab>(&mut app), 0);
    assert_eq!(testing::count::<LogText>(&mut app), 0);
    assert_eq!(testing::count::<LogEnd>(&mut app), 0);
}

#[test]
fn the_right_column_wakes_nothing_while_idle() {
    let (mut app, pr) = system_app(DemoSystem::Running);
    tail(&mut app, &pr, "start", vec!["line 1".into()]);
    let card = testing::find::<SystemEndpointsCard>(&mut app, |_| true);
    let pane = testing::find::<LogPane>(&mut app, |_| true);
    let (text, _) = log_text(&mut app);
    let rows = app.world().get::<Children>(card).unwrap().to_vec();
    let written = text_tick(&app, text);
    for _ in 0..5 {
        app.update();
    }
    assert_eq!(app.world().get::<Children>(card).unwrap().to_vec(), rows);
    assert_eq!(text_tick(&app, text), written);
    assert_eq!(testing::count::<crate::ui::spinner::Spinner>(&mut app), 0);

    let pane_built = app.world().get::<LogPaneBuilt>(pane).cloned();
    app.world_mut().resource_mut::<Clock>().0 = Some(NOW + 120);
    testing::settle(&mut app);
    assert_ne!(
        app.world().get::<Children>(card).unwrap().to_vec(),
        rows,
        "the minute redraws the ages"
    );
    assert_eq!(app.world().get::<LogPaneBuilt>(pane).cloned(), pane_built);
    assert_eq!(log_text(&mut app).0, text);
    assert_eq!(
        text_tick(&app, text),
        written,
        "the minute leaves the logs alone"
    );
}
