use super::*;
use crate::fixture::{self, DemoSystem, DemoTests, demo_system, demo_tests};
use crate::screens::review::tests_tab::system::{LogEntry, ProcessLog, SystemModel};
use crate::testing::NOW;
use clusia_core::system::{
    HealthCheck, StartStage, StopWhy, SystemFailure, SystemPort, curl_command, endpoints_from_text,
};
use clusia_core::tests::StepPlace;

fn model(view: SystemView) -> SystemModel {
    let mut m = SystemModel::new();
    m.view = Some(view);
    m.loaded = true;
    m
}

fn demo(state: DemoSystem) -> SystemView {
    demo_system(NOW, state)
}

fn with_state(state: SystemState) -> SystemView {
    let mut v = demo(DemoSystem::Running);
    v.state = state;
    v
}

fn tests() -> TestsView {
    demo_tests(NOW, DemoTests::System)
}

fn status(view: SystemView) -> StatusView {
    status_view(&model(view), Some(&tests()), NOW)
}

#[test]
fn the_shape_is_a_message_or_the_columns() {
    assert_eq!(
        system_shape(None, true, "Claude Code", true),
        SystemShape::Loading
    );
    assert_eq!(
        system_shape(None, false, "Claude Code", true),
        SystemShape::Offline
    );
    let mut no = demo(DemoSystem::Idle);
    no.support = SystemSupport::NoSystem;
    assert_eq!(
        system_shape(Some(&model(no)), true, "Claude Code", false),
        SystemShape::NoSystem {
            agent: "Claude Code".into(),
            can_edit: false
        }
    );
    let mut off = demo(DemoSystem::Idle);
    off.support = SystemSupport::Unavailable {
        reason: "a\u{202E}b".into(),
    };
    assert_eq!(
        system_shape(Some(&model(off)), true, "Claude Code", true),
        SystemShape::Unavailable {
            reason: "a\\u{202e}b".into()
        }
    );
    for support in [
        SystemSupport::Ready,
        SystemSupport::NeedsApproval,
        SystemSupport::NeedsSetup { reason: "r".into() },
    ] {
        let mut v = demo(DemoSystem::Idle);
        v.support = support;
        assert_eq!(
            system_shape(Some(&model(v)), true, "Claude Code", true),
            SystemShape::Columns
        );
    }
    assert_eq!(
        system_shape(
            Some(&model(demo(DemoSystem::Idle))),
            false,
            "Claude Code",
            true
        ),
        SystemShape::Columns
    );
}

#[test]
fn every_state_has_its_status_parts() {
    let idle = status(demo(DemoSystem::Idle));
    assert_eq!(idle.dot, Dot::Faint);
    assert_eq!(idle.title, "Not started");
    assert_eq!(idle.line.as_deref(), Some(IDLE_TEXT));
    assert_eq!(
        idle.recipe,
        Some(vec![
            (
                "start",
                "cargo run -q --bin auth-api -- --port 8080".to_string()
            ),
            ("ports", "api 8080 · admin 9090".to_string()),
            ("health", "GET /health on api".to_string()),
            ("services", "postgres".to_string()),
        ])
    );
    assert!(idle.ports.is_empty() && idle.services.is_empty());
    assert_eq!(idle.start, Some(StartGate::Send));
    assert_eq!((idle.stop, idle.restart), (None, None));
    assert_eq!(
        idle.foot.as_deref(),
        Some("First start builds the app in the container: about 2 min.")
    );

    let running = status(demo(DemoSystem::Running));
    assert_eq!(running.dot, Dot::Green);
    assert_eq!(running.title, "Running");
    assert_eq!(running.detail, "healthy · up 2 min");
    assert_eq!(
        running.line.as_deref(),
        Some("At 9be1d07 · container · GET /health → 200")
    );
    assert_eq!(
        running.ports[0].url.as_deref(),
        Some("http://127.0.0.1:49152/")
    );
    assert_eq!(running.ports[0].inside, ":8080 in the container");
    assert_eq!(
        running.ports[1].url.as_deref(),
        Some("http://127.0.0.1:49153/admin")
    );
    assert_eq!(running.services[0].name, "postgres");
    assert_eq!(running.services[0].dot, Dot::Green);
    assert_eq!(running.recipe, None);
    assert_eq!(running.start, None);
    assert_eq!((running.stop, running.restart), (Some(true), Some(true)));
    assert_eq!(running.foot.as_deref(), Some(STOPS_WHEN));

    let unhealthy = status(demo(DemoSystem::Unhealthy));
    assert_eq!(unhealthy.dot, Dot::Amber);
    assert_eq!(
        unhealthy.line.as_deref(),
        Some(format!("postgres exited · code 1. {STILL_RUNNING}").as_str())
    );
    assert_eq!(unhealthy.services[0].dot, Dot::Orange);
    assert_eq!(unhealthy.services[0].text, "exited · code 1");
    let mut no_failure = demo(DemoSystem::Unhealthy);
    no_failure.failure = None;
    assert_eq!(
        status(no_failure).line.as_deref(),
        Some(format!("GET /health on api answered 503 for 60 s. {STILL_RUNNING}").as_str())
    );

    let mut starting = with_state(SystemState::Starting {
        stage: StartStage::Health,
    });
    for p in &mut starting.ports {
        p.host_port = None;
    }
    let starting = status(starting);
    assert_eq!(starting.dot, Dot::Busy);
    assert_eq!(starting.ports[0].url, None);
    assert_eq!((starting.stop, starting.restart), (Some(true), None));
    let stopping = status(with_state(SystemState::Stopping));
    assert_eq!(stopping.dot, Dot::Busy);
    assert_eq!(
        (stopping.stop, stopping.restart),
        (Some(false), Some(false))
    );

    let failed = status(with_state(SystemState::Failed));
    assert_eq!(failed.dot, Dot::Orange);
    assert_eq!(failed.line, None);
    assert_eq!(failed.start, Some(StartGate::Send));

    let mut kept = demo(DemoSystem::Running);
    kept.keep = true;
    kept.note = Some("older\u{202E}".into());
    let kept = status(kept);
    assert_eq!(kept.foot.as_deref(), Some(STOPS_WHEN_KEPT));
    assert_eq!(kept.note.as_deref(), Some("older\\u{202e}"));
}

#[test]
fn support_gates_the_start_button() {
    let gate = |support: SystemSupport, tests: TestsView| {
        let mut v = demo(DemoSystem::Idle);
        v.support = support;
        status_view(&model(v), Some(&tests), NOW)
    };
    assert_eq!(
        gate(SystemSupport::Ready, tests()).start,
        Some(StartGate::Send)
    );
    assert_eq!(
        gate(SystemSupport::NeedsApproval, tests()).start,
        Some(StartGate::OpenPlan)
    );
    let setup = gate(
        SystemSupport::NeedsSetup {
            reason: "Build the forwarder first".into(),
        },
        tests(),
    );
    assert_eq!(setup.start, Some(StartGate::OpenPlan));
    assert_eq!(setup.reason.as_deref(), Some("Build the forwarder first"));
    let mut blocked = tests();
    blocked
        .plan
        .as_mut()
        .unwrap()
        .system
        .as_mut()
        .unwrap()
        .blocked = Some("blocked".into());
    let setup = gate(SystemSupport::NeedsSetup { reason: "r".into() }, blocked);
    assert_eq!(setup.start, Some(StartGate::Disabled));
    assert_eq!(setup.hint.as_deref(), Some("blocked"));
    let container = gate(SystemSupport::NeedsContainer, tests());
    assert_eq!(container.start, Some(StartGate::Disabled));
    assert_eq!(container.reason.as_deref(), Some(NEEDS_CONTAINER));
    assert_eq!(container.hint, None);

    let mut m = model(demo(DemoSystem::Idle));
    m.pending = Some(SystemAskKind::Start);
    assert_eq!(
        status_view(&m, Some(&tests()), NOW).start,
        Some(StartGate::Disabled)
    );
    for pending in [SystemAskKind::Start, SystemAskKind::Restart] {
        let mut m = model(demo(DemoSystem::Running));
        m.pending = Some(pending);
        let v = status_view(&m, Some(&tests()), NOW);
        assert_eq!(v.stop, Some(true), "{pending:?}");
        assert_eq!(v.restart, Some(false));
    }
    let mut m = model(demo(DemoSystem::Running));
    m.pending = Some(SystemAskKind::Stop);
    assert_eq!(status_view(&m, Some(&tests()), NOW).stop, Some(false));
}

#[test]
fn the_network_row_says_when_it_can_change() {
    let idle = status(demo(DemoSystem::Idle));
    assert!(idle.network.enabled);
    assert_eq!(idle.network.text, "off for this review");
    let mut on = demo(DemoSystem::Idle);
    on.network = true;
    assert_eq!(status(on).network.text, "on for this review");
    assert!(
        !status_view(&model(demo(DemoSystem::Idle)), None, NOW)
            .network
            .enabled
    );
    for state in [
        SystemState::Starting {
            stage: StartStage::Services,
        },
        SystemState::Stopping,
    ] {
        assert!(!status(with_state(state)).network.enabled);
    }
    let mut m = model(demo(DemoSystem::Idle));
    m.pending = Some(SystemAskKind::Network);
    assert!(!status_view(&m, Some(&tests()), NOW).network.enabled);
    let mut container = demo(DemoSystem::Idle);
    container.support = SystemSupport::NeedsContainer;
    assert!(!status(container).network.enabled);
}

#[test]
fn the_detail_is_the_command_or_what_ran() {
    let detail = |view: SystemView, tests: &TestsView| {
        detail_view(&model(view), Some(tests), "Claude Code", true)
    };
    let t = tests();
    assert_eq!(detail(demo(DemoSystem::Idle), &t), DetailView::None);
    assert_eq!(
        detail(
            with_state(SystemState::Stopped {
                why: StopWhy::Reviewer
            }),
            &t
        ),
        DetailView::None
    );
    assert_eq!(
        detail(demo(DemoSystem::Running), &t),
        DetailView::StartCommand {
            approved: true,
            start: "cargo run -q --bin auth-api -- --port 8080".into(),
            env: vec![
                "DATABASE_URL=postgres://test:test@postgres/auth".into(),
                "RUST_LOG=info".into()
            ],
            ask_why: None,
            can_edit: true,
        }
    );
    let mut unapproved = tests();
    unapproved
        .plan
        .as_mut()
        .unwrap()
        .system
        .as_mut()
        .unwrap()
        .approved = false;
    assert!(matches!(
        detail(demo(DemoSystem::Running), &unapproved),
        DetailView::StartCommand {
            approved: false,
            ..
        }
    ));
    let mut no_failure = demo(DemoSystem::Unhealthy);
    no_failure.failure = None;
    assert!(matches!(
        detail(no_failure, &t),
        DetailView::StartCommand { ask_why: Some(ask), .. } if ask == "Ask Claude Code why"
    ));
    assert_eq!(
        detail(demo(DemoSystem::Unhealthy), &t),
        DetailView::Failure {
            command: "docker compose -p clusia-clusia-123 up -d postgres".into(),
            host: true,
            exit: "1".into(),
            tail: None,
            more: 0,
            ask: "Ask Claude Code why".into(),
            can_edit: true,
        }
    );
    let mut failed = demo(DemoSystem::Unhealthy);
    failed.state = SystemState::Failed;
    if let Some(f) = failed.failure.as_mut() {
        f.process = None;
        f.exit_code = None;
        f.place = StepPlace::Container;
        f.tail = (1..=30)
            .map(|i| format!("t{i}"))
            .collect::<Vec<_>>()
            .join("\n");
    }
    let DetailView::Failure {
        tail,
        more,
        ask,
        host,
        exit,
        ..
    } = detail(failed.clone(), &t)
    else {
        panic!("a failure")
    };
    assert_eq!(tail.as_ref().map(Vec::len), Some(12));
    assert_eq!(tail.unwrap()[0], "t19");
    assert_eq!(more, 18);
    assert_eq!(ask, "Ask Claude Code to fix the start");
    assert!(!host);
    assert_eq!(exit, "—");
    failed.failure = None;
    assert_eq!(detail(failed, &t), DetailView::None);
}

#[test]
fn endpoints_have_their_mode_rows_and_result() {
    let card = |m: &SystemModel| endpoints_view(m, "Claude Code", NOW);
    let idle = card(&model(demo(DemoSystem::Idle)));
    assert_eq!(idle.mode, EndpointsMode::Idle);
    assert!(idle.rows.iter().all(|r| r.send == SendButton::Hidden));
    assert_eq!(idle.rows[0].hint, Some(NOT_STARTED_SEND));
    assert_eq!(idle.rows[1].hint, None);
    assert_eq!(idle.from, endpoints_from_text("Claude Code"));
    assert_eq!(idle.rows[1].sub, " · api · new");
    assert_eq!(idle.rows[0].path, "/oauth/token");

    let running = card(&model(demo(DemoSystem::Running)));
    assert_eq!(running.mode, EndpointsMode::Live { anyway: false });
    let post = &running.rows[0];
    assert!(post.selected);
    assert_eq!(
        post.send,
        SendButton::Enabled {
            primary: true,
            label: "Send"
        }
    );
    assert_eq!(
        running.rows[1].send,
        SendButton::Enabled {
            primary: false,
            label: "Send"
        }
    );
    let result = post.result.as_ref().expect("the selected row's result");
    assert_eq!(result.status, "200 OK");
    assert!(result.ok);
    assert_eq!(result.meta, "38 ms · 214 B · just now");
    assert_eq!(
        result.body,
        [r#"{"access_token":"fake_at_91d0","expires_in":3600}"#]
    );
    assert_eq!((result.headers.as_ref(), result.header_count), (None, 1));
    assert!(running.rows[1].result.is_none());

    let starting = card(&model(with_state(SystemState::Starting {
        stage: StartStage::Health,
    })));
    assert_eq!(
        starting.mode,
        EndpointsMode::Waiting {
            offer_anyway: false
        }
    );
    let mut m = model(demo(DemoSystem::Unhealthy));
    assert_eq!(card(&m).mode, EndpointsMode::Waiting { offer_anyway: true });
    m.send_anyway = true;
    let anyway = card(&m);
    assert_eq!(anyway.mode, EndpointsMode::Live { anyway: true });
    assert!(matches!(
        anyway.rows[0].send,
        SendButton::Enabled {
            label: "Send anyway",
            ..
        }
    ));

    let mut m = model(demo(DemoSystem::Running));
    m.sending.insert("GET /oauth/status".into());
    m.headers_open.insert("POST /oauth/token".into());
    let mut v = demo(DemoSystem::Running);
    v.endpoints.list[2].curl = None;
    m.view = Some(v);
    let c = card(&m);
    assert_eq!(c.rows[1].send, SendButton::Sending);
    assert_eq!(c.rows[2].send, SendButton::Hidden);
    assert_eq!(c.rows[2].hint, Some(NOT_STARTED_SEND));
    assert_eq!(
        c.rows[0].result.as_ref().unwrap().headers,
        Some(vec!["content-type: application/json".to_string()])
    );

    let mut m = model(demo(DemoSystem::Running));
    let mut v = demo(DemoSystem::Running);
    let last = v.endpoints.list[0].last.as_mut().unwrap();
    last.status = None;
    last.error = Some("Could not connect".into());
    last.body = (1..=100).map(|i| format!("b{i}\n")).collect();
    last.truncated = true;
    last.at = NOW - 180;
    m.view = Some(v);
    let r = card(&m).rows[0].result.clone().unwrap();
    assert!(!r.ok);
    assert_eq!(r.status, "Could not connect");
    assert_eq!(r.meta, "3 min ago");
    assert_eq!((r.body.len(), r.more), (40, 60));
    assert!(r.truncated);

    let mut m = model(demo(DemoSystem::Running));
    let mut v = demo(DemoSystem::Running);
    v.endpoints.list[0].last.as_mut().unwrap().body.clear();
    v.endpoints.stale = true;
    m.view = Some(v);
    m.writing_asked = true;
    let c = card(&m);
    let r = c.rows[0].result.clone().unwrap();
    assert!(r.body.is_empty() && r.more == 0);
    assert!(c.stale && !c.can_ask);

    let mut v = demo(DemoSystem::Idle);
    v.endpoints.list.clear();
    let c = card(&model(v));
    assert_eq!(
        c.empty,
        Some(clusia_core::system::no_endpoints_text("Claude Code"))
    );
}

#[test]
fn the_logs_card_shows_the_shown_process() {
    let mut m = model(demo(DemoSystem::Running));
    let card = logs_view(&m);
    assert_eq!(
        card.tabs,
        [
            LogTabView {
                id: "start".into(),
                label: "api".into(),
                selected: true,
                bad: false
            },
            LogTabView {
                id: "service:postgres".into(),
                label: "postgres".into(),
                selected: false,
                bad: false
            }
        ]
    );
    assert!(card.follow && !card.empty);
    assert!(logs_view(&model(demo(DemoSystem::Unhealthy))).tabs[1].bad);
    let mut log = ProcessLog::default();
    for n in 1..=600 {
        log.entries.push_back(LogEntry {
            n,
            text: format!("l{n}"),
        });
    }
    log.entries.push_back(LogEntry {
        n: 0,
        text: "… 2 lines skipped …".into(),
    });
    m.logs.insert("start".into(), log);
    m.follow = false;
    let card = logs_view(&m);
    assert_eq!(card.lines.len(), LOG_SHOWN);
    assert_eq!(card.earlier, 201);
    assert_eq!(card.markers, BTreeSet::from([LOG_SHOWN - 1]));
    assert!(!card.follow);
    assert!(logs_view(&model(demo(DemoSystem::Idle))).empty);
}

const HOSTILE: [&str; 5] = ["[x](http://e.vil)", "**b**", "\u{202E}", "\x1b[31m", "\r"];

/// Checks one drawn string: no bidi, escape or carriage-return character, within `max`
/// characters plus the "…" of a cut.
fn plain(text: &str, max: usize) {
    assert!(
        !text.contains(['\u{202E}', '\x1b', '\r']),
        "control left in {text:?}"
    );
    assert!(
        text.chars().count() <= max + 1,
        "{} > {max}",
        text.chars().count()
    );
}

fn plain_lines(text: &str, lines: usize, max: usize) {
    assert!(text.lines().count() <= lines + 1, "{text:?}");
    for line in text.lines() {
        plain(line, max);
    }
}

#[test]
fn hostile_system_text_draws_as_bounded_plain_text() {
    let long = "y".repeat(10_000);
    let bad = format!("{}\n{}", HOSTILE.join(" "), long);
    let one = format!("{} {long}", HOSTILE.join(" "));
    let mut v = demo(DemoSystem::Running);
    let spec = v.spec.as_mut().unwrap();
    spec.start = bad.clone();
    spec.note = Some(one.clone());
    spec.env.insert(one.clone(), bad.clone());
    spec.health = Some(one.clone());
    spec.services = vec![one.clone()];
    spec.ports.push(SystemPort {
        name: one.clone(),
        port: 1,
        path: one.clone(),
    });
    v.ports[0].name = one.clone();
    v.ports[0].path = one.clone();
    v.services[0].name = one.clone();
    v.health = Some(HealthCheck {
        ok: true,
        result: one.clone(),
        at: NOW,
        failing_since: None,
    });
    v.note = Some(one.clone());
    v.processes[0].label = one.clone();
    v.endpoints.failed = Some(one.clone());
    v.endpoints.note = Some(one.clone());
    let e = &mut v.endpoints.list[0];
    e.endpoint.path = one.clone();
    e.endpoint.why = bad.clone();
    e.endpoint.port = one.clone();
    e.curl = Some(format!("{bad}\n{}", curl_command(&e.endpoint, 49152)));
    let last = e.last.as_mut().unwrap();
    last.reason = Some(one.clone());
    last.headers = vec![(one.clone(), one.clone())];
    last.body = bad.clone();
    let mut m = model(v.clone());
    m.start_error = Some(bad.clone());
    m.headers_open.insert(v.endpoints.list[0].id.clone());
    let mut log = ProcessLog::default();
    log.entries.push_back(LogEntry {
        n: 1,
        text: one.clone(),
    });
    m.logs.insert("start".into(), log);

    let s = status_view(&m, Some(&tests()), NOW);
    for text in [
        &s.detail,
        &s.line.clone().unwrap(),
        &s.note.clone().unwrap(),
    ] {
        plain(text, LINE_CHARS_SHOWN);
    }
    plain_lines(
        s.start_error.as_ref().unwrap(),
        COMMAND_LINES,
        LINE_CHARS_SHOWN,
    );
    for p in &s.ports {
        plain(&p.name, PATH_SHOWN);
        plain(p.url.as_deref().unwrap_or(""), PATH_SHOWN + 30);
    }
    plain(&s.services[0].name, PATH_SHOWN);
    let DetailView::StartCommand { start, env, .. } =
        detail_view(&m, Some(&tests()), "Claude\u{202E}", true)
    else {
        panic!("the start command")
    };
    plain_lines(&start, COMMAND_LINES, LINE_CHARS_SHOWN);
    for line in env {
        plain(&line, LINE_CHARS_SHOWN);
    }

    let mut idle = m.view.clone().unwrap();
    idle.state = SystemState::NotStarted;
    let mut idle_model = model(idle);
    idle_model.start_error = None;
    let s = status_view(&idle_model, Some(&tests()), NOW);
    plain(s.foot.as_ref().unwrap(), LINE_CHARS_SHOWN);
    for (name, value) in s.recipe.unwrap() {
        match name {
            "start" => plain_lines(&value, START_LINES_SHOWN, LINE_CHARS_SHOWN),
            "services" => plain(&value, PATH_SHOWN),
            "ports" => value.split(" · ").for_each(|p| plain(p, PATH_SHOWN + 6)),
            _ => plain(&value, LINE_CHARS_SHOWN),
        }
    }

    let mut failed = m.view.clone().unwrap();
    failed.state = SystemState::Failed;
    failed.failure = Some(SystemFailure {
        command: bad.clone(),
        place: StepPlace::Host,
        exit_code: Some(1),
        message: one.clone(),
        process: None,
        tail: bad.repeat(20),
    });
    let failed_model = model(failed);
    let DetailView::Failure { command, tail, .. } =
        detail_view(&failed_model, Some(&tests()), "Claude Code", true)
    else {
        panic!("a failure")
    };
    plain_lines(&command, COMMAND_LINES, LINE_CHARS_SHOWN);
    let tail = tail.unwrap();
    assert!(tail.len() <= TAIL_LINES_SHOWN);
    tail.iter().for_each(|l| plain(l, LINE_CHARS_SHOWN));
    plain(
        &status_view(&failed_model, Some(&tests()), NOW).detail,
        LINE_CHARS_SHOWN,
    );

    let c = endpoints_view(&m, "Claude Code", NOW);
    plain(c.failed.as_ref().unwrap(), LINE_CHARS_SHOWN);
    plain(c.note.as_ref().unwrap(), LINE_CHARS_SHOWN);
    let row = &c.rows[0];
    plain(&row.path, PATH_SHOWN);
    plain(&row.sub, PATH_SHOWN + 10);
    plain_lines(&row.why, WHY_LINES, LINE_CHARS_SHOWN);
    let curl = row.curl.as_ref().unwrap();
    assert!(!curl.contains(['\u{202E}', '\x1b', '\r']));
    assert!(curl.chars().count() <= CURL_SHOWN + 1);
    let r = row.result.as_ref().unwrap();
    plain(&r.status, LINE_CHARS_SHOWN);
    plain(&r.meta, LINE_CHARS_SHOWN);
    r.headers
        .as_ref()
        .unwrap()
        .iter()
        .for_each(|h| plain(h, SEND_HEADER_TEXT_MAX));
    assert!(r.body.len() <= BODY_LINES_SHOWN);
    r.body.iter().for_each(|l| plain(l, LINE_CHARS_SHOWN));

    let logs = logs_view(&m);
    plain(&logs.tabs[0].label, PATH_SHOWN);
    logs.lines.iter().for_each(|l| plain(l, LOG_LINE_SHOWN));

    // Markdown and links stay literal text.
    assert!(s_contains(&c.rows[0].why, "[x](http://e.vil)"));
    assert!(s_contains(&c.rows[0].why, "**b**"));
}

fn s_contains(text: &str, needle: &str) -> bool {
    text.contains(needle)
}

#[test]
fn the_longest_curl_the_daemon_accepts_stays_bounded() {
    let mut v = demo(DemoSystem::Running);
    v.endpoints.list[0].curl = Some("c".repeat(200_000));
    let c = endpoints_view(&model(v), "Claude Code", NOW);
    assert_eq!(
        c.rows[0].curl.as_ref().unwrap().chars().count(),
        CURL_SHOWN + 1
    );
}

#[test]
fn the_endpoint_selection_falls_back_to_the_last_sent() {
    let mut v = demo(DemoSystem::Running);
    v.endpoints.list[2].last = Some(fixture::demo_send_result("DELETE /oauth/token/{id}", NOW));
    let c = endpoints_view(&model(v), "Claude Code", NOW);
    assert!(c.rows[2].selected && !c.rows[0].selected);
}
