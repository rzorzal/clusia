//! The plan modal with a SYSTEM section, in both modes, in a running app.

use bevy::input_focus::{FocusCause, InputFocus};
use bevy::ui_widgets::Activate;
use clusia_core::system::{
    ENDPOINTS_PLAN_NOTE, SYSTEM_PLAN_FOOTER, VARIABLES_NOTE, endpoints_plan_text,
};
use clusia_core::tests::{RECIPE_CHANGED, TestsPhase};

use super::*;
use crate::bridge::{Connection, Tell, TestsTell, Toasts};
use crate::fixture::{self, DemoSystem, DemoTests};
use crate::review_state::{Modal, ReviewSection};
use crate::screens::review::shell::ModalFor;
use crate::screens::review::tests_tab::plan::{
    ApproveAll, ApproveAndStart, ApproveSelected, ApproveSystem, CancelPlan, PlanBody,
    PlanEditRecipe, PlanStepBox, Work, plan_action,
};
use crate::screens::review::tests_tab::{TestsAskKind, TestsModels};
use crate::testing::NOW;
use crate::ui::kit::Clickable;

pub(super) fn tests_model<'a>(app: &'a App, pr: &PrRef) -> &'a TestsModel {
    &app.world().resource::<TestsModels>().0[pr]
}

pub(super) fn system_model<'a>(app: &'a App, pr: &PrRef) -> Option<&'a SystemModel> {
    app.world().resource::<SystemModels>().0.get(pr)
}

pub(super) fn ui_modal(app: &App, pr: &PrRef) -> Option<Modal> {
    testing::tab(app, pr).ui.modal
}

/// Opens the plan to start the system, as the System sub-tab's Start does.
pub(super) fn open_system_mode(app: &mut App, pr: &PrRef) {
    app.world_mut()
        .resource_mut::<TestsModels>()
        .0
        .get_mut(pr)
        .expect("a tests model")
        .open_system_plan();
    app.world_mut()
        .resource_mut::<ReviewTabs>()
        .0
        .get_mut(pr)
        .expect("a tab")
        .ui
        .modal = Some(Modal::TestSetup);
    testing::settle(app);
}

/// The demo review on its System sub-tab, its system waiting for approval and its stack to
/// start, with `edit` applied to the tests; the plan is open in System mode.
pub(super) fn system_mode_app(edit: impl FnOnce(&mut TestsView)) -> (App, PrRef) {
    let mut app = testing::demo_review_app();
    let pr = fixture::demo_pr();
    let mut tests = fixture::demo_tests(NOW, DemoTests::SystemSetup);
    edit(&mut tests);
    testing::open_system(
        &mut app,
        &pr,
        tests,
        fixture::demo_system(NOW, DemoSystem::Setup),
    );
    open_system_mode(&mut app, &pr);
    testing::recorded(&mut app);
    (app, pr)
}

/// The review on Tests, its recipe just written with `plan`: the plan opens by itself.
fn tests_mode_app(plan: SetupPlan) -> (App, PrRef) {
    let mut app = testing::app(fixture::demo(NOW));
    let pr = testing::open_ready(&mut app, false);
    testing::set_section(&mut app, &pr, ReviewSection::Tests);
    let generating = testing::tests_view(&app, &pr, TestsPhase::Generating { activity: None });
    testing::open_tests(&mut app, &pr, generating);
    let mut view = testing::tests_view(&app, &pr, TestsPhase::NeedsSetup);
    view.env = Some(testing::tests_env(true));
    view.recipe = Some(testing::tests_recipe());
    view.plan = Some(plan);
    testing::open_tests(&mut app, &pr, view);
    testing::recorded(&mut app);
    (app, pr)
}

/// The ids of the step boxes in the order the body draws them.
fn drawn_steps(app: &mut App) -> Vec<String> {
    let body = testing::entities::<PlanBody>(app)[0];
    let world = app.world();
    let mut out = Vec::new();
    for row in world.get::<Children>(body).into_iter().flatten() {
        for cell in world.get::<Children>(*row).into_iter().flatten() {
            if let Some(b) = world.get::<PlanStepBox>(*cell) {
                out.push(b.id.clone());
            }
        }
    }
    out
}

fn prepare(pr: &PrRef, hash: &str, ids: &[&str]) -> Ask {
    Ask::PrepareTests {
        pr: pr.clone(),
        recipe_hash: hash.into(),
        approve: Approve::Steps(ids.iter().map(|s| s.to_string()).collect()),
    }
}

fn plan_hash(app: &App, pr: &PrRef) -> String {
    tests_model(app, pr)
        .view
        .as_ref()
        .and_then(|v| v.plan.as_ref())
        .map(|p| p.recipe_hash.clone())
        .expect("a plan")
}

#[test]
fn the_system_section_draws_in_tests_mode() {
    let (mut app, pr) = tests_mode_app(setup_plan());
    assert_eq!(
        ui_modal(&app, &pr),
        Some(Modal::TestSetup),
        "it opened by itself"
    );
    assert!(testing::shows(&mut app, "Set up tests for #123"));
    for text in [
        "SYSTEM · IN THE CONTAINER",
        "Start",
        "cargo run -q --bin auth-api -- --port 8080",
        "Health",
        "GET /health on api · up to 60 s",
        "Ports",
        "api 8080, admin 9090",
        "→ free ports on 127.0.0.1 only",
        "Variables",
        "DATABASE_URL=postgres://test:test@postgres/auth  RUST_LOG=info",
        VARIABLES_NOTE,
        "Services",
        "postgres",
        "Network",
        "Outbound network",
        "— off: the system can reach its services and nothing else",
        &endpoints_plan_text(3),
        "POST /oauth/token · GET /oauth/status · DELETE /oauth/token/{id}",
        ENDPOINTS_PLAN_NOTE,
        SYSTEM_PLAN_FOOTER,
        "SETUP · 2 STEPS",
    ] {
        assert!(testing::shows(&mut app, text), "{text}");
    }
    let system_box = testing::find::<SystemCheckBox>(&mut app, |b| b.0 == pr);
    assert!(
        app.world().get::<Children>(system_box).is_some(),
        "the box is drawn checked"
    );
    let toggle = testing::find::<PlanNetworkToggle>(&mut app, |_| true);
    assert!(app.world().get::<Clickable>(toggle).is_none());
    assert_eq!(
        drawn_steps(&mut app),
        ["stack", STEP_FORWARDER],
        "the system's step follows the plan's own"
    );
}

#[test]
fn the_checkbox_binds_system_checked_and_keeps_focus() {
    let (mut app, pr) = tests_mode_app(setup_plan());
    let body = testing::entities::<PlanBody>(&mut app)[0];
    app.world_mut().get_mut::<ScrollPosition>(body).unwrap().0.y = 40.0;
    let system_box = testing::find::<SystemCheckBox>(&mut app, |b| b.0 == pr);
    app.world_mut()
        .resource_mut::<InputFocus>()
        .set(system_box, FocusCause::Navigated);
    testing::activate(&mut app, system_box);
    testing::settle(&mut app);
    let modal = tests_model(&app, &pr).plan.clone().unwrap();
    assert!(!modal.system_checked);
    assert!(
        modal.checked.contains("stack") && modal.checked.contains(STEP_FORWARDER),
        "the other boxes are untouched"
    );
    let now = app
        .world()
        .resource::<InputFocus>()
        .get()
        .expect("focus kept");
    assert!(app.world().get::<SystemCheckBox>(now).is_some());
    assert_ne!(now, system_box, "drawn again");
    assert_eq!(
        app.world().get::<ScrollPosition>(body).unwrap().0.y,
        40.0,
        "the scroll stays"
    );
    assert!(testing::recorded(&mut app).is_empty());
}

#[test]
fn the_network_row_is_read_only() {
    let (mut app, pr) = tests_mode_app(setup_plan());
    let before = tests_model(&app, &pr).plan.clone();
    let toggle = testing::find::<PlanNetworkToggle>(&mut app, |_| true);
    testing::click_button(&mut app, toggle);
    app.world_mut().trigger(Activate { entity: toggle });
    testing::settle(&mut app);
    assert!(testing::recorded(&mut app).is_empty());
    assert_eq!(tests_model(&app, &pr).plan, before);
}

#[test]
fn a_system_mode_plan_opens_from_the_model() {
    let (mut app, pr) = system_mode_app(|_| {});
    assert_eq!(ui_modal(&app, &pr), Some(Modal::TestSetup));
    assert!(testing::shows(&mut app, "Start the system for #123"));
    assert!(testing::shows(
        &mut app,
        "Claude Code added a system to the recipe. Nothing starts until you approve it; a change to any line asks again."
    ));
    assert!(!testing::shows(&mut app, "Set up tests for #123"));
    assert!(testing::shows(&mut app, "SETUP · 1 STEP"));
    assert_eq!(
        drawn_steps(&mut app),
        ["stack"],
        "the done steps are not drawn"
    );
    assert!(!testing::shows(&mut app, "TEST COMMANDS"));
    assert!(testing::shows(&mut app, "SYSTEM · IN THE CONTAINER"));
    assert_eq!(testing::count::<SystemCheckBox>(&mut app), 0);
    for (name, n) in [
        ("edit", testing::count::<PlanEditRecipe>(&mut app)),
        ("cancel", testing::count::<CancelPlan>(&mut app)),
        ("approve", testing::count::<ApproveSystem>(&mut app)),
        (
            "approve and start",
            testing::count::<ApproveAndStart>(&mut app),
        ),
        ("selected", testing::count::<ApproveSelected>(&mut app)),
        ("all", testing::count::<ApproveAll>(&mut app)),
    ] {
        let want = usize::from(!matches!(name, "selected" | "all"));
        assert_eq!(n, want, "{name}");
    }
    for label in ["Edit recipe", "Cancel", "Approve", "Approve and start"] {
        assert!(testing::shows(&mut app, label), "{label}");
    }
    let (mut app, _) = system_mode_app(|t| {
        t.plan.as_mut().unwrap().commands_approved = false;
    });
    assert!(testing::shows(&mut app, "TEST COMMANDS · NO NETWORK"));
    assert!(testing::shows(&mut app, "cargo test --workspace"));
}

#[test]
fn system_mode_stays_while_the_tab_has_sub_tabs() {
    let model = |phase: TestsPhase, runs: bool| {
        let mut plan = setup_plan();
        plan.commands_approved = true;
        let mut view = TestsView::new("abc");
        view.phase = phase;
        view.plan = Some(plan);
        if runs {
            view.runs = vec![testing::tests_run(
                "abc",
                NOW,
                clusia_core::tests::RunOutcome::Passed,
                Default::default(),
            )];
        }
        let mut m = TestsModel {
            view: Some(view),
            ..TestsModel::default()
        };
        m.open_system_plan();
        m
    };
    let open = Some(Modal::TestSetup);
    for (name, phase, runs, want) in [
        ("ready", TestsPhase::Ready, false, Work::Nothing),
        ("done", TestsPhase::Ready, true, Work::Nothing),
        (
            "preparing",
            TestsPhase::Preparing {
                step: "stack".into(),
            },
            false,
            Work::Nothing,
        ),
        (
            "generating",
            TestsPhase::Generating { activity: None },
            false,
            Work::Close,
        ),
        ("empty", TestsPhase::NotGenerated, false, Work::Close),
        (
            "failed",
            TestsPhase::Failed {
                message: "no".into(),
            },
            false,
            Work::Close,
        ),
    ] {
        let m = model(phase, runs);
        assert_eq!(plan_action(true, open, Some(&m)), want, "{name}");
    }
    let mut refused = model(TestsPhase::Ready, false);
    refused
        .view
        .as_mut()
        .unwrap()
        .plan
        .as_mut()
        .unwrap()
        .blocked = Some("no engine".into());
    assert_eq!(
        plan_action(true, open, Some(&refused)),
        Work::Close,
        "refused"
    );
    let waiting = model(TestsPhase::Ready, false);
    assert_eq!(plan_action(true, None, Some(&waiting)), Work::Open);
    assert_eq!(plan_action(false, None, Some(&waiting)), Work::Nothing);
    let mut tests_mode = model(TestsPhase::Ready, false);
    tests_mode.plan.as_mut().unwrap().mode = PlanMode::Tests;
    assert_eq!(
        plan_action(true, open, Some(&tests_mode)),
        Work::Close,
        "the tests' plan closes once the setup moved on"
    );

    for how in ["cancel", "escape", "backdrop"] {
        let (mut app, pr) = system_mode_app(|_| {});
        let hash = plan_hash(&app, &pr);
        app.world_mut()
            .resource_mut::<SystemModels>()
            .0
            .get_mut(&pr)
            .unwrap()
            .start_after_setup = Some(hash.clone());
        match how {
            "cancel" => {
                let cancel = testing::find::<CancelPlan>(&mut app, |b| b.0 == pr);
                testing::activate(&mut app, cancel);
            }
            "escape" => {
                app.world_mut()
                    .resource_mut::<bevy::input::ButtonInput<KeyCode>>()
                    .press(KeyCode::Escape);
                app.update();
                app.world_mut()
                    .resource_mut::<bevy::input::ButtonInput<KeyCode>>()
                    .reset_all();
            }
            _ => {
                let root = testing::find::<ModalFor>(&mut app, |m| m.modal == Modal::TestSetup);
                testing::click(&mut app, root);
            }
        }
        testing::settle(&mut app);
        assert_eq!(ui_modal(&app, &pr), None, "{how}");
        assert!(tests_model(&app, &pr).plan.is_none(), "{how}");
        assert!(testing::recorded(&mut app).is_empty(), "{how}");
        assert_eq!(
            system_model(&app, &pr).unwrap().start_after_setup,
            Some(hash),
            "{how}"
        );
    }
}

#[test]
fn the_plan_approves_the_system_section_it_drew() {
    let (mut app, pr) = system_mode_app(|_| {});
    let drawn = plan_hash(&app, &pr);
    {
        let mut models = app.world_mut().resource_mut::<TestsModels>();
        let plan = models
            .bypass_change_detection()
            .0
            .get_mut(&pr)
            .unwrap()
            .view
            .as_mut()
            .unwrap()
            .plan
            .as_mut()
            .unwrap();
        plan.recipe_hash = "newer".into();
        let system = plan.system.as_mut().unwrap();
        let mut extra = system.steps[0].clone();
        extra.id = "system:extra".into();
        extra.state = StepState::Missing;
        system.steps.push(extra);
    }
    let approve = testing::find::<ApproveSystem>(&mut app, |b| b.0 == pr);
    app.world_mut().trigger(Activate { entity: approve });
    app.world_mut().trigger(Activate { entity: approve });
    assert_eq!(
        testing::recorded(&mut app),
        [prepare(&pr, &drawn, &["stack", STEP_SYSTEM])],
        "once, with the drawn hash and the drawn ids"
    );
    assert!(
        system_model(&app, &pr).is_none_or(|m| m.start_after_setup.is_none()),
        "Approve leaves no start behind"
    );
}

#[test]
fn approve_and_start_sets_the_one_shot_with_the_drawn_hash() {
    let (mut app, pr) = system_mode_app(|_| {});
    let drawn = plan_hash(&app, &pr);
    let button = testing::find::<ApproveAndStart>(&mut app, |b| b.0 == pr);
    testing::activate(&mut app, button);
    assert_eq!(
        testing::recorded(&mut app),
        [prepare(&pr, &drawn, &["stack", STEP_SYSTEM])]
    );
    assert_eq!(
        system_model(&app, &pr).unwrap().start_after_setup,
        Some(drawn)
    );

    let (mut app, pr) = system_mode_app(|_| {});
    app.world_mut().resource_mut::<Model>().connection = Connection::Lost("gone".into());
    let button = testing::find::<ApproveAndStart>(&mut app, |b| b.0 == pr);
    testing::activate(&mut app, button);
    assert!(testing::recorded(&mut app).is_empty(), "nothing is sent");
    assert!(
        !app.world().resource::<Toasts>().0.is_empty(),
        "it says why"
    );
    assert_eq!(system_model(&app, &pr).unwrap().start_after_setup, None);
}

#[test]
fn a_plan_that_changes_under_the_modal_says_so() {
    let (mut app, pr) = system_mode_app(|_| {});
    let mut view = tests_model(&app, &pr).view.clone().unwrap();
    view.plan.as_mut().unwrap().recipe_hash = "h2".into();
    testing::open_tests(&mut app, &pr, view);
    testing::recorded(&mut app);
    assert_eq!(ui_modal(&app, &pr), Some(Modal::TestSetup));
    assert!(testing::shows(
        &mut app,
        "The recipe changed. Look at the plan again before you approve."
    ));

    let (mut app, pr) = system_mode_app(|_| {});
    let button = testing::find::<ApproveAndStart>(&mut app, |b| b.0 == pr);
    testing::activate(&mut app, button);
    testing::recorded(&mut app);
    testing::tell(
        &mut app,
        Tell::Tests(TestsTell::Refused {
            pr: pr.clone(),
            ask: TestsAskKind::Prepare,
            message: RECIPE_CHANGED.into(),
        }),
    );
    testing::settle(&mut app);
    assert_eq!(ui_modal(&app, &pr), Some(Modal::TestSetup), "it stays");
    assert!(testing::shows(
        &mut app,
        "The recipe changed. Look at the plan again before you approve."
    ));
    assert!(testing::recorded(&mut app).contains(&Ask::GetTests(pr.clone())));
    assert_eq!(
        system_model(&app, &pr).unwrap().start_after_setup,
        None,
        "the waiting start is given up"
    );
}

#[test]
fn the_modal_closes_when_the_prepare_is_answered() {
    let (mut app, pr) = system_mode_app(|_| {});
    let button = testing::find::<ApproveSystem>(&mut app, |b| b.0 == pr);
    testing::activate(&mut app, button);
    testing::recorded(&mut app);
    assert!(tests_model(&app, &pr).plan.as_ref().unwrap().sending);
    let view = tests_model(&app, &pr).view.clone().unwrap();
    testing::open_tests(&mut app, &pr, view);
    assert!(tests_model(&app, &pr).plan.is_none());
    assert_eq!(ui_modal(&app, &pr), None);
    assert_eq!(testing::count::<ModalFor>(&mut app), 0);
    assert!(
        testing::recorded(&mut app)
            .iter()
            .all(|a| !matches!(a, Ask::PrepareTests { .. } | Ask::StartSystem { .. }))
    );

    let (mut app, pr) = system_mode_app(|_| {});
    let button = testing::find::<ApproveSystem>(&mut app, |b| b.0 == pr);
    testing::activate(&mut app, button);
    testing::tell(
        &mut app,
        Tell::Tests(TestsTell::Refused {
            pr: pr.clone(),
            ask: TestsAskKind::Prepare,
            message: "the engine is not running".into(),
        }),
    );
    testing::settle(&mut app);
    assert!(tests_model(&app, &pr).plan.is_none());
    assert_eq!(ui_modal(&app, &pr), None);
}

#[test]
fn a_blocked_system_cannot_be_approved() {
    let (mut app, pr) = system_mode_app(|t| {
        t.plan.as_mut().unwrap().system.as_mut().unwrap().blocked =
            Some("Port 8080 is named twice".into());
    });
    assert!(testing::shows(&mut app, "Port 8080 is named twice"));
    assert_eq!(testing::count::<ApproveSystem>(&mut app), 0);
    assert_eq!(testing::count::<ApproveAndStart>(&mut app), 0);
    assert!(
        testing::shows(&mut app, "Approve and start"),
        "drawn disabled"
    );
    assert_eq!(ui_modal(&app, &pr), Some(Modal::TestSetup));

    let mut plan = setup_plan();
    plan.system.as_mut().unwrap().blocked = Some("Port 8080 is named twice".into());
    let (mut app, pr) = tests_mode_app(plan);
    assert!(testing::shows(&mut app, "Port 8080 is named twice"));
    assert_eq!(
        testing::count::<SystemCheckBox>(&mut app),
        0,
        "drawn disabled"
    );
    assert_eq!(drawn_steps(&mut app), ["stack"]);
    let all = testing::find::<ApproveAll>(&mut app, |b| b.0 == pr);
    testing::activate(&mut app, all);
    assert_eq!(
        testing::recorded(&mut app),
        [prepare(&pr, "h1", &["stack", STEP_TESTS])]
    );
}

#[test]
fn approve_is_off_when_there_is_nothing_to_approve() {
    let (mut app, _) = system_mode_app(|t| {
        let plan = t.plan.as_mut().unwrap();
        plan.steps.retain(|s| s.state != StepState::Missing);
        plan.system.as_mut().unwrap().approved = true;
    });
    assert_eq!(testing::count::<ApproveSystem>(&mut app), 0);
    assert_eq!(testing::count::<ApproveAndStart>(&mut app), 0);
    assert!(testing::shows(&mut app, "Approve"));
}
