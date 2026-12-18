use std::collections::VecDeque;

use clusia_core::system::{SystemPlan, SystemPort, SystemView};
use clusia_core::tests::{PlanStep, STEP_FORWARDER, StepPlace, TestsPhase, TestsView};

use super::*;
use crate::screens::review::tests_tab::plan::plan_view;
use crate::screens::review::tests_tab::{PlanModal, TestsModel};
use crate::testing;

mod modal;
mod start;

fn step(id: &str, place: StepPlace, state: StepState) -> PlanStep {
    PlanStep {
        id: id.into(),
        title: format!("Step {id}"),
        command: format!("run {id}"),
        place,
        network: false,
        hint: None,
        state,
        approved: false,
        tail: None,
    }
}

/// The SYSTEM section of the setup mockup: not approved, its forwarder still to build.
fn system_plan() -> SystemPlan {
    SystemPlan {
        steps: vec![step(STEP_FORWARDER, StepPlace::Host, StepState::Missing)],
        start: "cargo run -q --bin auth-api -- --port 8080".into(),
        health: Some("GET /health on api · up to 60 s".into()),
        ports: vec![
            SystemPort {
                name: "api".into(),
                port: 8080,
                path: "/".into(),
            },
            SystemPort {
                name: "admin".into(),
                port: 9090,
                path: "/admin".into(),
            },
        ],
        env: [
            (
                "DATABASE_URL".to_string(),
                "postgres://test:test@postgres/auth".to_string(),
            ),
            ("RUST_LOG".to_string(), "info".to_string()),
        ]
        .into(),
        services: vec!["postgres".into()],
        network: false,
        endpoints: vec![
            "POST /oauth/token".into(),
            "GET /oauth/status".into(),
            "DELETE /oauth/token/{id}".into(),
        ],
        approved: false,
        blocked: None,
    }
}

/// A plan with the stack to start, a done image, the commands to approve and the system.
fn setup_plan() -> SetupPlan {
    let mut plan = testing::tests_plan(
        vec![
            step("image", StepPlace::Container, StepState::Done),
            step("stack", StepPlace::Host, StepState::Missing),
        ],
        false,
    );
    plan.system = Some(system_plan());
    plan
}

fn model_of(plan: &SetupPlan, mode: PlanMode) -> TestsModel {
    let mut view = TestsView::new("abc");
    view.phase = TestsPhase::NeedsSetup;
    view.plan = Some(plan.clone());
    let mut model = TestsModel {
        view: Some(view),
        ..TestsModel::default()
    };
    model.open_plan();
    model.plan.as_mut().expect("a plan").mode = mode;
    model
}

/// The view the modal would draw for `plan` in `mode`, after `edit` of what is checked.
fn view_of(plan: &SetupPlan, mode: PlanMode, edit: impl FnOnce(&mut PlanModal)) -> PlanView {
    let pr = "rzorzal/clusia#123".parse().expect("a ref");
    let mut model = model_of(plan, mode);
    edit(model.plan.as_mut().expect("a plan"));
    plan_view(&pr, &model, "Claude Code", true).expect("a view")
}

fn ids(approve: Approve) -> Vec<String> {
    match approve {
        Approve::Steps(ids) => ids,
        Approve::All => panic!("never Approve::All"),
    }
}

#[test]
fn the_section_is_built_from_the_plan() {
    let section = system_section(&setup_plan()).expect("a section");
    assert_eq!(section.start, "cargo run -q --bin auth-api -- --port 8080");
    assert_eq!(
        section.health.as_deref(),
        Some("GET /health on api · up to 60 s")
    );
    assert_eq!(section.ports, "api 8080, admin 9090");
    assert_eq!(section.ports_note, "→ free ports on 127.0.0.1 only");
    assert_eq!(
        section.variables.as_deref(),
        Some("DATABASE_URL=postgres://test:test@postgres/auth  RUST_LOG=info")
    );
    assert_eq!(section.services.as_deref(), Some("postgres"));
    assert!(!section.network);
    assert_eq!(
        section.network_text,
        "— off: the system can reach its services and nothing else"
    );
    assert_eq!(
        section.endpoints,
        Some((
            "WHERE TO TEST · 3 ENDPOINTS".to_string(),
            "POST /oauth/token · GET /oauth/status · DELETE /oauth/token/{id}".to_string()
        ))
    );
    assert_eq!(section.steps.len(), 1);
    assert_eq!(section.steps[0].kind, RowKind::Approvable);
    assert!(!section.approved && section.blocked.is_none());

    let mut plan = setup_plan();
    plan.system = None;
    assert_eq!(system_section(&plan), None);

    let mut plan = setup_plan();
    let system = plan.system.as_mut().unwrap();
    system.env.clear();
    system.services.clear();
    system.endpoints.clear();
    let section = system_section(&plan).unwrap();
    assert_eq!(
        (section.variables, section.services, section.endpoints),
        (None, None, None)
    );

    let mut plan = setup_plan();
    plan.system.as_mut().unwrap().endpoints = vec!["GET /oauth/status".into()];
    assert_eq!(
        system_section(&plan).unwrap().endpoints.unwrap().0,
        "WHERE TO TEST · 1 ENDPOINT"
    );
}

#[test]
fn hostile_system_text_draws_as_plain_text() {
    let hostile = "[x](http://e.vil) **b** \u{202E}evil \x1b[31mred\rback";
    let long = "y".repeat(10_000);
    let block = format!("{hostile}\nsecond line {long}");
    let mut plan = setup_plan();
    let system = plan.system.as_mut().unwrap();
    system.start = block.clone();
    system.health = Some(block.clone());
    system.ports[0].name = hostile.into();
    system.env = [(hostile.to_string(), hostile.to_string())].into();
    system.services = vec![hostile.into()];
    system.endpoints = vec![hostile.into()];
    system.steps[0].title = hostile.into();
    system.steps[0].command = block.clone();
    system.steps[0].hint = Some(hostile.into());
    system.blocked = Some(block.clone());
    let section = system_section(&plan).unwrap();
    let plain = |s: &str| !s.contains('\u{202E}') && !s.chars().any(|c| c.is_control());
    let plain_lines = |s: &str| s.lines().count() == 2 && s.lines().all(plain);
    let (endpoints_caption, endpoint_ids) = section.endpoints.clone().unwrap();
    let row = &section.steps[0];
    for (name, field) in [
        ("ports", section.ports.as_str()),
        ("variables", section.variables.as_deref().unwrap()),
        ("services", section.services.as_deref().unwrap()),
        ("endpoints", endpoint_ids.as_str()),
        ("title", row.title.as_str()),
        ("hint", row.hint.as_deref().unwrap()),
    ] {
        assert!(plain(field), "{name}: {field:?}");
        assert!(
            field.contains("[x](http://e.vil) **b**"),
            "{name} keeps its markdown literal"
        );
    }
    assert_eq!(endpoints_caption, "WHERE TO TEST · 1 ENDPOINT");
    for (name, field) in [
        ("start", section.start.as_str()),
        ("health", section.health.as_deref().unwrap()),
        ("command", row.command.as_str()),
        ("blocked", section.blocked.as_deref().unwrap()),
    ] {
        assert!(plain_lines(field), "{name} keeps its two lines: {field:?}");
        assert!(field.contains("[x](http://e.vil) **b**"), "{name}");
    }
}

#[test]
fn system_approval_names_only_what_was_drawn() {
    let mut plan = setup_plan();
    plan.steps
        .push(step("work:0", StepPlace::Container, StepState::Missing));
    plan.steps.push(step(
        "services",
        StepPlace::Container,
        StepState::Skipped { why: "none".into() },
    ));
    let view = view_of(&plan, PlanMode::System, |m| {
        m.checked.remove("work:0");
    });
    assert_eq!(
        ids(system_approval(&view)),
        ["stack", STEP_FORWARDER, STEP_TESTS, STEP_SYSTEM]
    );
    plan.commands_approved = true;
    let view = view_of(&plan, PlanMode::System, |_| {});
    assert_eq!(
        ids(system_approval(&view)),
        ["stack", "work:0", STEP_FORWARDER, STEP_SYSTEM],
        "the test commands were not drawn"
    );
}

#[test]
fn tests_mode_approves_the_system_with_the_rest() {
    use crate::screens::review::tests_tab::plan::approval;
    let plan = setup_plan();
    let view = view_of(&plan, PlanMode::Tests, |_| {});
    assert_eq!(
        ids(approval(&view, false)),
        ["stack", STEP_FORWARDER, STEP_TESTS, STEP_SYSTEM]
    );
    let view = view_of(&plan, PlanMode::Tests, |m| m.system_checked = false);
    assert_eq!(
        ids(approval(&view, false)),
        ["stack", STEP_FORWARDER, STEP_TESTS],
        "the forwarder's own box stays checked"
    );
    let view = view_of(&plan, PlanMode::Tests, |m| {
        m.system_checked = false;
        m.checked.clear();
    });
    assert_eq!(ids(approval(&view, false)), [STEP_TESTS]);
    assert_eq!(
        ids(approval(&view, true)),
        ["stack", STEP_FORWARDER, STEP_TESTS, STEP_SYSTEM]
    );

    let mut plain = setup_plan();
    plain.system = None;
    let view = view_of(&plain, PlanMode::Tests, |_| {});
    assert_eq!(ids(approval(&view, true)), ["stack", STEP_TESTS]);

    let mut blocked = setup_plan();
    blocked.system.as_mut().unwrap().blocked = Some("ports clash".into());
    let view = view_of(&blocked, PlanMode::Tests, |_| {});
    assert_eq!(ids(approval(&view, true)), ["stack", STEP_TESTS]);
    assert_eq!(ids(approval(&view, false)), ["stack", STEP_TESTS]);
}

/// A setup that is done for `h1`, with a fresh Ready view of a system that never ran.
fn ready_pair() -> (SystemModel, TestsModel) {
    let mut plan = setup_plan();
    plan.recipe_hash = "h1".into();
    plan.commands_approved = true;
    plan.ready = true;
    plan.steps[1].state = StepState::Done;
    let system = plan.system.as_mut().unwrap();
    system.approved = true;
    system.steps[0].state = StepState::Done;
    let mut view = TestsView::new("abc");
    view.phase = TestsPhase::Ready;
    view.plan = Some(plan);
    let tests = TestsModel {
        view: Some(view.clone()),
        ..TestsModel::default()
    };
    let mut system_view = SystemView::new("abc");
    system_view.support = SystemSupport::Ready;
    let model = SystemModel {
        view: Some(system_view),
        loaded: true,
        asked: true,
        asked_key: Some(system_key(&view)),
        start_after_setup: Some("h1".into()),
        ..SystemModel::new()
    };
    (model, tests)
}

#[test]
fn start_decision_waits_sends_or_drops() {
    type Edit = Box<dyn Fn(&mut SystemModel, &mut TestsModel, &mut bool, &mut bool)>;
    fn plan(t: &mut TestsModel) -> &mut SetupPlan {
        t.view.as_mut().unwrap().plan.as_mut().unwrap()
    }
    let support = |s: SystemSupport| -> Edit {
        Box::new(move |m, _, _, _| m.view.as_mut().unwrap().support = s.clone())
    };
    let state =
        |s: SystemState| -> Edit { Box::new(move |m, _, _, _| m.view.as_mut().unwrap().state = s) };
    let phase = |p: TestsPhase| -> Edit {
        Box::new(move |_, t, _, _| t.view.as_mut().unwrap().phase = p.clone())
    };
    let cases: Vec<(&str, Edit, StartAfter)> = vec![
        (
            "done and fresh",
            Box::new(|_, _, _, _| {}),
            StartAfter::Send,
        ),
        (
            "a step still running",
            Box::new(move |_, t, _, _| plan(t).steps[1].state = StepState::Running),
            StartAfter::Wait,
        ),
        (
            "the forwarder still running",
            Box::new(move |_, t, _, _| {
                plan(t).system.as_mut().unwrap().steps[0].state = StepState::Running
            }),
            StartAfter::Wait,
        ),
        (
            "the plan moved",
            Box::new(move |_, t, _, _| plan(t).recipe_hash = "h2".into()),
            StartAfter::Drop,
        ),
        (
            "a step failed",
            Box::new(move |_, t, _, _| {
                plan(t).steps[1].state = StepState::Failed {
                    message: "no".into(),
                }
            }),
            StartAfter::Drop,
        ),
        (
            "the forwarder failed",
            Box::new(move |_, t, _, _| {
                plan(t).system.as_mut().unwrap().steps[0].state = StepState::Failed {
                    message: "no".into(),
                }
            }),
            StartAfter::Drop,
        ),
        (
            "the tests failed",
            phase(TestsPhase::Failed {
                message: "no".into(),
            }),
            StartAfter::Drop,
        ),
        (
            "a recipe is written",
            phase(TestsPhase::Generating { activity: None }),
            StartAfter::Drop,
        ),
        (
            "unavailable",
            support(SystemSupport::Unavailable {
                reason: "no".into(),
            }),
            StartAfter::Drop,
        ),
        (
            "no system",
            support(SystemSupport::NoSystem),
            StartAfter::Drop,
        ),
        (
            "needs a container",
            support(SystemSupport::NeedsContainer),
            StartAfter::Drop,
        ),
        (
            "needs its setup",
            support(SystemSupport::NeedsSetup {
                reason: "stack".into(),
            }),
            StartAfter::Wait,
        ),
        (
            "needs a blocked setup",
            Box::new(move |m, t, _, _| {
                m.view.as_mut().unwrap().support = SystemSupport::NeedsSetup {
                    reason: "stack".into(),
                };
                plan(t).system.as_mut().unwrap().blocked = Some("ports clash".into());
            }),
            StartAfter::Drop,
        ),
        (
            "needs approval",
            support(SystemSupport::NeedsApproval),
            StartAfter::Wait,
        ),
        (
            "a refused hash left the plan open",
            Box::new(|_, t, _, _| {
                t.plan = Some(PlanModal {
                    mode: PlanMode::System,
                    changed_note: true,
                    ..PlanModal::default()
                })
            }),
            StartAfter::Drop,
        ),
        (
            "asked under the old key",
            Box::new(|m, _, _, _| m.asked_key.as_mut().unwrap().recipe_hash = Some("h0".into())),
            StartAfter::Wait,
        ),
        (
            "a read in flight",
            Box::new(|m, _, _, _| m.awaiting = VecDeque::from([(SystemAskKind::Load, 0)])),
            StartAfter::Wait,
        ),
        (
            "not loaded",
            Box::new(|m, _, _, _| m.loaded = false),
            StartAfter::Wait,
        ),
        (
            "the tab is gone",
            Box::new(|_, _, ready, _| *ready = false),
            StartAfter::Drop,
        ),
        (
            "the connection is lost",
            Box::new(|_, _, _, live| *live = false),
            StartAfter::Drop,
        ),
        ("running", state(SystemState::Running), StartAfter::Drop),
        (
            "starting",
            state(SystemState::Starting {
                stage: clusia_core::system::StartStage::Services,
            }),
            StartAfter::Drop,
        ),
        ("stopping", state(SystemState::Stopping), StartAfter::Wait),
        (
            "failed before",
            state(SystemState::Failed),
            StartAfter::Send,
        ),
        (
            "an ask of the card in flight",
            Box::new(|m, _, _, _| m.pending = Some(SystemAskKind::Stop)),
            StartAfter::Wait,
        ),
    ];
    for (name, edit, want) in cases {
        let (mut model, mut tests) = ready_pair();
        let (mut ready, mut live) = (true, true);
        edit(&mut model, &mut tests, &mut ready, &mut live);
        assert_eq!(
            start_decision(&model, Some(&tests), ready, live),
            want,
            "{name}"
        );
    }
    let (model, _) = ready_pair();
    assert_eq!(
        start_decision(&model, None, true, true),
        StartAfter::Drop,
        "no tests for the review"
    );
}
