use super::*;
use crate::bridge::{NOT_SENT, Tell, TestsTell};
use crate::fixture::{self, DemoSystem, DemoTests, demo_system, demo_tests};
use crate::testing::{self, NOW};
use clusia_core::system::{LogTail, StartStage, StopWhy};

fn pr() -> PrRef {
    fixture::demo_pr()
}

fn view(state: DemoSystem) -> SystemView {
    demo_system(NOW, state)
}

fn with_state(state: SystemState) -> SystemView {
    let mut v = view(DemoSystem::Running);
    v.state = state;
    v
}

fn key() -> SystemKey {
    system_key(&demo_tests(NOW, DemoTests::System))
}

fn head() -> String {
    view(DemoSystem::Idle).head
}

fn loaded(kind: SystemAskKind, view: SystemView) -> SystemTell {
    SystemTell::Loaded {
        pr: pr(),
        kind,
        view: Box::new(view),
    }
}

fn changed(view: SystemView) -> SystemTell {
    SystemTell::Changed {
        pr: pr(),
        view: Box::new(view),
    }
}

fn logs(process: &str, first: u64, n: u64, skipped: u32) -> SystemTell {
    SystemTell::Logs {
        pr: pr(),
        process: process.into(),
        first,
        lines: (first..first + n).map(|i| format!("line {i}")).collect(),
        skipped,
    }
}

fn refused(kind: SystemAskKind, target: Option<&str>, message: &str) -> SystemTell {
    SystemTell::Refused {
        pr: pr(),
        kind,
        target: target.map(String::from),
        message: message.into(),
    }
}

fn model_of(view: SystemView) -> SystemModel {
    let mut m = SystemModel::new();
    let _ = m.ask_load(&pr(), &head(), key());
    m.apply(&loaded(SystemAskKind::Load, view));
    m
}

fn numbers(m: &SystemModel, process: &str) -> Vec<u64> {
    m.logs[process].entries.iter().map(|e| e.n).collect()
}

#[test]
fn a_view_of_an_older_head_is_dropped() {
    let mut m = SystemModel::new();
    let _ = m.ask_load(&pr(), &head(), key());
    assert_eq!(m.pending, None);
    let mut other = view(DemoSystem::Running);
    other.head = "other".into();
    m.apply(&loaded(SystemAskKind::Load, other.clone()));
    m.apply(&changed(other));
    assert_eq!(m.view, None);
    assert!(m.awaiting.is_empty());
    m.apply(&changed(view(DemoSystem::Running)));
    assert_eq!(m.view.as_ref().map(|v| v.state), Some(SystemState::Running));
}

#[test]
fn a_late_reply_never_undoes_a_newer_event() {
    let mut m = SystemModel::new();
    m.apply(&changed(view(DemoSystem::Running)));
    m.sent_view_ask(SystemAskKind::Stop);
    m.apply(&changed(with_state(SystemState::Stopped {
        why: StopWhy::Reviewer,
    })));
    m.apply(&loaded(
        SystemAskKind::Stop,
        with_state(SystemState::Stopping),
    ));
    assert_eq!(
        m.view.as_ref().map(|v| v.state),
        Some(SystemState::Stopped {
            why: StopWhy::Reviewer
        })
    );
    assert_eq!(m.pending, None);
    m.sent_view_ask(SystemAskKind::Load);
    m.apply(&loaded(SystemAskKind::Load, view(DemoSystem::Running)));
    assert_eq!(m.view.as_ref().map(|v| v.state), Some(SystemState::Running));
}

#[test]
fn an_approval_asks_the_system_again() {
    let base = demo_tests(NOW, DemoTests::System);
    let edits: Vec<Box<dyn Fn(&mut TestsView)>> = vec![
        Box::new(|v| {
            v.plan.as_mut().unwrap().system.as_mut().unwrap().approved = false;
        }),
        Box::new(|v| {
            v.plan.as_mut().unwrap().system.as_mut().unwrap().steps[0].state = StepState::Missing;
        }),
        Box::new(|v| v.plan.as_mut().unwrap().recipe_hash = "other".into()),
        Box::new(|v| v.env.as_mut().unwrap().runner = RunnerKind::Local),
        Box::new(|v| v.phase = TestsPhase::Generating { activity: None }),
    ];
    for edit in edits {
        let mut changed = base.clone();
        edit(&mut changed);
        assert_ne!(system_key(&base), system_key(&changed));
    }
    let mut unrelated = base.clone();
    unrelated.listed = Some(1);
    assert_eq!(system_key(&base), system_key(&unrelated));

    let mut app = testing::demo_review_app();
    let pr = pr();
    testing::open_system(&mut app, &pr, base.clone(), view(DemoSystem::Idle));
    testing::recorded(&mut app);
    let mut approved = base.clone();
    approved
        .plan
        .as_mut()
        .unwrap()
        .system
        .as_mut()
        .unwrap()
        .steps[0]
        .state = StepState::Running;
    for _ in 0..2 {
        testing::tell(
            &mut app,
            Tell::Tests(TestsTell::Loaded {
                pr: pr.clone(),
                view: Box::new(approved.clone()),
            }),
        );
        testing::settle(&mut app);
    }
    let asks: Vec<Ask> = testing::recorded(&mut app)
        .into_iter()
        .filter(|a| matches!(a, Ask::GetSystem(_)))
        .collect();
    assert_eq!(asks, [Ask::GetSystem(pr.clone())]);
}

#[test]
fn a_model_never_shown_is_never_asked() {
    let mut app = testing::demo_review_app();
    let pr = pr();
    testing::open_tests_with_recipe(&mut app, &pr);
    testing::settle(&mut app);
    assert!(
        !testing::recorded(&mut app)
            .iter()
            .any(|a| matches!(a, Ask::GetSystem(_)))
    );
    assert!(app.world().resource::<SystemModels>().0.is_empty());
}

#[test]
fn a_follow_starts_over_when_the_system_starts_again() {
    let mut m = model_of(view(DemoSystem::Running));
    for i in 0..1500 {
        m.apply(&logs("start", i + 1, 1, 0));
    }
    assert_eq!(m.logs["start"].next, 1501);
    m.apply(&changed(with_state(SystemState::Stopped {
        why: StopWhy::Reviewer,
    })));
    m.apply(&changed(with_state(SystemState::Starting {
        stage: StartStage::Services,
    })));
    assert!(m.logs.is_empty());
    assert_eq!(m.run_gen, 1);
    m.apply(&logs("start", 1, 2, 0));
    assert_eq!(numbers(&m, "start"), [1, 2]);
    assert_eq!(m.logs["start"].next, 3);
    assert!(!m.logs["start"].read);
    assert_eq!(logs_view(&m).lines, ["line 1", "line 2"]);

    let mut m = model_of(view(DemoSystem::Running));
    for i in 0..1500 {
        m.apply(&logs("start", i + 1, 1, 0));
    }
    m.apply(&logs("start", 1, 2, 0));
    assert_eq!(numbers(&m, "start"), [1, 2]);
    assert_eq!(m.logs["start"].next, 3);
}

#[test]
fn a_gap_reads_the_tail_again_once() {
    let mut m = model_of(view(DemoSystem::Running));
    m.apply(&logs("start", 1, 4, 0));
    assert_eq!(m.logs["start"].next, 5);
    m.apply(&logs("start", 20, 3, 0));
    assert!(m.logs["start"].rereading);
    assert_eq!(m.logs["start"].next, 23);
    let mut asks = Asks::default();
    assert!(ask_logs(&pr(), &mut m, &mut asks));
    let want = Ask::GetSystemLogs {
        pr: pr(),
        process: "start".into(),
        lines: LOG_LINES_MAX as u32,
    };
    assert_eq!(asks.recorded, [want]);
    assert!(!ask_logs(&pr(), &mut m, &mut asks), "one in flight");
    m.apply(&logs("start", 23, 2, 0));
    m.apply(&SystemTell::Tail {
        pr: pr(),
        tail: Box::new(LogTail {
            process: "start".into(),
            first: 1,
            lines: (1..=22).map(|i| format!("t{i}")).collect(),
        }),
    });
    let log = &m.logs["start"];
    assert_eq!(log.entries.len(), 24);
    assert_eq!(log.entries[0].text, "t1");
    assert_eq!(
        log.entries[22].text, "line 23",
        "the later batch stays after the tail"
    );
    assert_eq!(log.next, 25);
    assert!(log.read && !log.rereading && log.asked.is_none());

    // A tail asked before a restart is dropped.
    let mut m = model_of(view(DemoSystem::Running));
    m.apply(&logs("start", 1, 1, 0));
    let mut asks = Asks::default();
    ask_logs(&pr(), &mut m, &mut asks);
    m.apply(&changed(with_state(SystemState::Starting {
        stage: StartStage::Start,
    })));
    m.apply(&logs("start", 1, 1, 0));
    m.apply(&SystemTell::Tail {
        pr: pr(),
        tail: Box::new(fixture::demo_system_logs("start")),
    });
    assert_eq!(numbers(&m, "start"), [1]);

    // An overlap is dropped; skipped lines leave a marker.
    let mut m = model_of(view(DemoSystem::Running));
    m.apply(&logs("start", 1, 9, 0));
    m.apply(&logs("start", 8, 4, 0));
    assert_eq!(&numbers(&m, "start")[7..], [8, 9, 10, 11]);
    m.apply(&logs("start", 15, 1, 3));
    let log = &m.logs["start"];
    assert_eq!(log.entries[11].text, "… 3 lines skipped …");
    assert_eq!(log.entries[11].n, 0);
    assert!(!log.rereading);

    // The oldest lines go past the cap.
    let mut m = model_of(view(DemoSystem::Running));
    m.apply(&logs("start", 1, LOG_LINES_MAX as u64 + 5, 0));
    assert_eq!(m.logs["start"].entries.len(), LOG_LINES_MAX);
    assert_eq!(m.logs["start"].entries[0].n, 6);
}

#[test]
fn the_shown_process_is_read_once_and_others_collect_batches() {
    let mut m = model_of(view(DemoSystem::Running));
    assert_eq!(m.shown_process(), Some("start"));
    assert_eq!(m.logs_to_read().as_deref(), Some("start"));
    let mut asks = Asks::default();
    ask_logs(&pr(), &mut m, &mut asks);
    assert_eq!(asks.recorded.len(), 1);
    m.apply(&SystemTell::Tail {
        pr: pr(),
        tail: Box::new(fixture::demo_system_logs("start")),
    });
    assert_eq!(m.logs_to_read(), None);
    let before = m.logs["start"].version;
    m.apply(&logs("service:postgres", 1, 2, 0));
    assert_eq!(m.logs["start"].version, before);
    assert_eq!(m.logs["service:postgres"].version, 1);
    assert_eq!(model_of(view(DemoSystem::Idle)).logs_to_read(), None);
}

#[test]
fn a_failure_selects_its_process_once() {
    let mut m = model_of(view(DemoSystem::Running));
    m.apply(&changed(view(DemoSystem::Unhealthy)));
    assert_eq!(m.log_tab.as_deref(), Some("service:postgres"));
    m.log_tab = Some("start".into());
    m.apply(&changed(view(DemoSystem::Unhealthy)));
    assert_eq!(m.log_tab.as_deref(), Some("start"));
    m.apply(&changed(with_state(SystemState::Starting {
        stage: StartStage::Services,
    })));
    m.apply(&changed(view(DemoSystem::Unhealthy)));
    assert_eq!(m.log_tab.as_deref(), Some("service:postgres"));
}

#[test]
fn send_results_and_selection_follow_the_view() {
    let mut running = view(DemoSystem::Running);
    running.endpoints.list[0].last = None;
    let mut m = model_of(running.clone());
    let id = "GET /oauth/status";
    m.sent_send(id);
    assert!(m.sending.contains(id));
    let result = fixture::demo_send_result(id, NOW);
    m.apply(&SystemTell::Sent {
        pr: pr(),
        result: Box::new(result.clone()),
    });
    assert!(m.sending.is_empty());
    assert_eq!(m.sent[id], result);
    assert_eq!(m.selected_endpoint.as_deref(), Some(id));
    let mut with_last = running.clone();
    with_last.endpoints.list[1].last = Some(result);
    m.apply(&changed(with_last.clone()));
    assert!(m.sent.is_empty());
    with_last.endpoints.list.remove(1);
    m.apply(&changed(with_last.clone()));
    assert_eq!(m.selected_endpoint.as_deref(), Some("POST /oauth/token"));
    m.sent_send("POST /oauth/token");
    m.apply(&refused(
        SystemAskKind::Send,
        Some("POST /oauth/token"),
        NOT_SENT,
    ));
    assert!(m.sending.is_empty());
}

#[test]
fn refusals_free_their_asks_and_start_after_setup_is_dropped() {
    let mut m = model_of(view(DemoSystem::Idle));
    m.start_after_setup = Some("h".into());
    m.sent_view_ask(SystemAskKind::Start);
    assert_eq!(
        m.start_after_setup, None,
        "a reviewer's Start takes it back"
    );
    m.start_after_setup = Some("h".into());
    m.apply(&refused(SystemAskKind::Start, None, "limit text"));
    assert_eq!(m.pending, None);
    assert_eq!(m.start_error.as_deref(), Some("limit text"));
    assert_eq!(m.start_after_setup, None);
    assert!(m.awaiting.is_empty());
    assert!(
        m.asked && !m.reask_tests,
        "an unrelated refusal reasks nothing"
    );

    for message in [NOT_SENT, "x"] {
        let mut m = model_of(view(DemoSystem::Idle));
        m.sent_view_ask(SystemAskKind::Load);
        m.apply(&refused(SystemAskKind::Load, None, message));
        assert!(m.asked, "{message}");
    }

    for (kind, message) in [
        (SystemAskKind::Restart, RECIPE_CHANGED),
        (SystemAskKind::Start, SYSTEM_NOT_APPROVED),
    ] {
        let mut m = model_of(view(DemoSystem::Idle));
        m.sent_view_ask(kind);
        m.apply(&refused(kind, None, message));
        assert!(!m.asked && m.reask_tests);
    }

    let mut m = model_of(view(DemoSystem::Idle));
    m.sent_view_ask(SystemAskKind::Write);
    m.apply(&refused(SystemAskKind::Write, None, "x"));
    assert!(!m.writing_asked);
    m.sent_view_ask(SystemAskKind::Fix);
    assert!(m.fixing);
    m.apply(&SystemTell::Acked {
        pr: pr(),
        kind: SystemAskKind::Fix,
    });
    assert!(!m.fixing);
}

#[test]
fn a_refusal_that_says_the_recipe_moved_reads_the_tests_again() {
    let mut app = testing::demo_review_app();
    let pr = pr();
    testing::open_system(
        &mut app,
        &pr,
        demo_tests(NOW, DemoTests::System),
        view(DemoSystem::Idle),
    );
    testing::recorded(&mut app);
    testing::tell(
        &mut app,
        Tell::System(refused(SystemAskKind::Restart, None, RECIPE_CHANGED)),
    );
    testing::settle(&mut app);
    let asks = testing::recorded(&mut app);
    assert_eq!(
        asks.iter()
            .filter(|a| matches!(a, Ask::GetTests(_)))
            .count(),
        1,
        "{asks:?}"
    );
    assert!(!app.world().resource::<SystemModels>().0[&pr].reask_tests);
}

#[test]
fn a_refused_tail_is_asked_again_only_after_another_process_was_shown() {
    let mut m = model_of(view(DemoSystem::Running));
    let mut asks = Asks::default();
    assert!(ask_logs(&pr(), &mut m, &mut asks));
    m.apply(&refused(SystemAskKind::Logs, Some("start"), "no"));
    assert!(!ask_logs(&pr(), &mut m, &mut asks));
    m.log_tab = Some("service:postgres".into());
    assert!(ask_logs(&pr(), &mut m, &mut asks));
    m.log_tab = Some("start".into());
    assert!(ask_logs(&pr(), &mut m, &mut asks));
}

#[test]
fn a_lost_connection_frees_everything_owed() {
    let mut models = SystemModels::default();
    let mut m = model_of(view(DemoSystem::Running));
    m.sent_view_ask(SystemAskKind::Stop);
    m.sent_send("POST /oauth/token");
    m.sent_view_ask(SystemAskKind::Fix);
    m.sent_view_ask(SystemAskKind::Write);
    m.network_confirm = true;
    m.start_after_setup = Some("h".into());
    m.apply(&logs("start", 5, 1, 0));
    models.0.insert(pr(), m);
    models.lost();
    let m = &models.0[&pr()];
    assert!(!m.asked && m.pending.is_none() && m.awaiting.is_empty());
    assert!(m.sending.is_empty() && !m.fixing && !m.writing_asked);
    assert!(!m.network_confirm && m.start_after_setup.is_none());
    let log = &m.logs["start"];
    assert!(!log.read && !log.rereading && log.asked.is_none());
    assert!(m.view.is_some(), "the view stays readable");
}

#[test]
fn the_system_model_wakes_nothing_on_idle_frames() {
    let mut app = testing::demo_review_app();
    let pr = pr();
    testing::open_system(
        &mut app,
        &pr,
        demo_tests(NOW, DemoTests::System),
        view(DemoSystem::Idle),
    );
    testing::recorded(&mut app);
    let version = app.world().resource::<SystemModels>().0[&pr].version;
    for _ in 0..3 {
        app.update();
    }
    assert_eq!(
        app.world().resource::<SystemModels>().0[&pr].version,
        version
    );
    assert!(
        !testing::recorded(&mut app)
            .iter()
            .any(|a| matches!(a, Ask::GetSystem(_)))
    );
}

#[test]
fn a_closed_review_forgets_its_system() {
    let mut app = testing::demo_review_app();
    let pr = pr();
    testing::open_system(
        &mut app,
        &pr,
        demo_tests(NOW, DemoTests::System),
        view(DemoSystem::Idle),
    );
    app.world_mut()
        .resource_mut::<SystemModels>()
        .0
        .get_mut(&pr)
        .unwrap()
        .start_after_setup = Some("h".into());
    testing::tell(&mut app, Tell::Left(pr.clone()));
    testing::settle(&mut app);
    assert!(!app.world().resource::<SystemModels>().0.contains_key(&pr));
}

mod right;
