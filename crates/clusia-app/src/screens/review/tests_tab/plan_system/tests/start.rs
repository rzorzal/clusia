//! *Approve and start*'s one deferred start, in a running app.

use clusia_core::system::{StartStage, SystemView};
use clusia_core::tests::{STEP_STACK, TestsPhase};

use super::modal::{system_mode_app, system_model, tests_model};
use super::*;
use crate::bridge::{SystemTell, Tell, TestsTell};
use crate::fixture::{self, DemoSystem};
use crate::review_state::ReviewTabs;
use crate::screens::review::tests_tab::TestsModels;
use crate::screens::review::tests_tab::plan::ApproveAndStart;
use crate::testing::NOW;

fn starts(asks: &[Ask]) -> usize {
    asks.iter()
        .filter(|a| matches!(a, Ask::StartSystem { .. }))
        .count()
}

/// Tells `edit` of the tests the model holds, as the daemon would after a change.
fn tell_tests(app: &mut App, pr: &PrRef, edit: impl FnOnce(&mut TestsView)) {
    let mut view = tests_model(app, pr).view.clone().expect("a tests view");
    edit(&mut view);
    testing::tell(
        app,
        Tell::Tests(TestsTell::Loaded {
            pr: pr.clone(),
            view: Box::new(view),
        }),
    );
    testing::settle(app);
}

fn system_view(support: SystemSupport, state: SystemState) -> SystemView {
    let mut view = fixture::demo_system(NOW, DemoSystem::Idle);
    view.support = support;
    view.state = state;
    view
}

/// Answers every system read in `asks` with `view`; returns the asks that came after.
fn answer_reads(app: &mut App, pr: &PrRef, asks: &[Ask], view: &SystemView) -> Vec<Ask> {
    let mut after = Vec::new();
    for _ in asks.iter().filter(|a| matches!(a, Ask::GetSystem(_))) {
        testing::tell(
            app,
            Tell::System(SystemTell::Loaded {
                pr: pr.clone(),
                kind: SystemAskKind::Load,
                view: Box::new(view.clone()),
            }),
        );
        testing::settle(app);
        after.extend(testing::recorded(app));
    }
    after
}

fn stack(view: &mut TestsView, state: StepState) {
    let plan = view.plan.as_mut().unwrap();
    for step in plan.steps.iter_mut().filter(|s| s.id == STEP_STACK) {
        step.state = state.clone();
    }
}

/// The setup is running: the stack starts, the plan is approved.
fn preparing(view: &mut TestsView) {
    view.phase = TestsPhase::Preparing {
        step: STEP_STACK.into(),
    };
    stack(view, StepState::Running);
    view.plan
        .as_mut()
        .unwrap()
        .system
        .as_mut()
        .unwrap()
        .approved = true;
}

/// The setup is done.
fn done(view: &mut TestsView) {
    view.phase = TestsPhase::Ready;
    stack(view, StepState::Done);
    let plan = view.plan.as_mut().unwrap();
    plan.ready = true;
    plan.system.as_mut().unwrap().approved = true;
}

/// *Approve and start* clicked, its approval answered and the setup running, every read of the
/// system answered with "needs its setup". Returns the drawn hash.
fn approved_and_running(app: &mut App, pr: &PrRef) -> String {
    let hash = tests_model(app, pr)
        .plan
        .as_ref()
        .unwrap()
        .recipe_hash
        .clone();
    let button = testing::find::<ApproveAndStart>(app, |b| &b.0 == pr);
    testing::activate(app, button);
    testing::recorded(app);
    tell_tests(app, pr, preparing);
    let asks = testing::recorded(app);
    assert_eq!(starts(&asks), 0);
    let needs = system_view(
        SystemSupport::NeedsSetup {
            reason: "the stack is starting".into(),
        },
        SystemState::NotStarted,
    );
    let after = answer_reads(app, pr, &asks, &needs);
    assert_eq!(starts(&after), 0, "the setup still runs");
    assert_eq!(
        system_model(app, pr).unwrap().start_after_setup,
        Some(hash.clone())
    );
    hash
}

#[test]
fn approve_and_start_starts_once_after_the_setup_with_the_drawn_hash() {
    let (mut app, pr) = system_mode_app(|_| {});
    let hash = approved_and_running(&mut app, &pr);
    tell_tests(&mut app, &pr, done);
    let asks = testing::recorded(&mut app);
    assert_eq!(starts(&asks), 0, "an older view never starts it");
    assert!(asks.iter().any(|a| matches!(a, Ask::GetSystem(_))));
    let ready = system_view(SystemSupport::Ready, SystemState::NotStarted);
    let after = answer_reads(&mut app, &pr, &asks, &ready);
    assert_eq!(
        after
            .iter()
            .filter(|a| matches!(a, Ask::StartSystem { .. }))
            .collect::<Vec<_>>(),
        [&Ask::StartSystem {
            pr: pr.clone(),
            recipe_hash: hash,
        }]
    );
    let model = system_model(&app, &pr).unwrap();
    assert_eq!(model.pending, Some(SystemAskKind::Start));
    assert_eq!(model.start_after_setup, None);

    let mut later = Vec::new();
    for view in [
        system_view(
            SystemSupport::Ready,
            SystemState::Starting {
                stage: StartStage::Services,
            },
        ),
        ready.clone(),
    ] {
        testing::tell(
            &mut app,
            Tell::System(SystemTell::Changed {
                pr: pr.clone(),
                view: Box::new(view),
            }),
        );
        later.extend(testing::recorded(&mut app));
    }
    testing::tell(&mut app, Tell::Lost("gone".into()));
    let snapshot = app.world().resource::<Model>().snapshot.clone();
    testing::tell(&mut app, Tell::Snapshot(Box::new(snapshot)));
    for _ in 0..30 {
        app.update();
    }
    later.extend(testing::recorded(&mut app));
    assert_eq!(starts(&later), 0, "never a second one");
}

#[test]
fn approve_and_start_gives_up_when_the_recipe_changes_or_the_setup_fails() {
    let ready = system_view(SystemSupport::Ready, SystemState::NotStarted);
    type Case = Box<dyn Fn(&mut App, &PrRef) -> Vec<Ask>>;
    let after_tests = |edit: fn(&mut TestsView)| -> Case {
        Box::new(move |app: &mut App, pr: &PrRef| {
            tell_tests(app, pr, edit);
            let asks = testing::recorded(app);
            let ready = system_view(SystemSupport::Ready, SystemState::NotStarted);
            let mut all = answer_reads(app, pr, &asks, &ready);
            all.extend(asks);
            all
        })
    };
    let after_support = |support: SystemSupport, edit: fn(&mut TestsView)| -> Case {
        Box::new(move |app: &mut App, pr: &PrRef| {
            tell_tests(app, pr, edit);
            let asks = testing::recorded(app);
            let view = system_view(support.clone(), SystemState::NotStarted);
            let mut all = answer_reads(app, pr, &asks, &view);
            all.extend(asks);
            all
        })
    };
    let cases: Vec<(&str, Case)> = vec![
        (
            "the recipe moved",
            after_tests(|v| {
                done(v);
                v.plan.as_mut().unwrap().recipe_hash = "h2".into();
            }),
        ),
        (
            "a step failed",
            after_tests(|v| {
                done(v);
                stack(
                    v,
                    StepState::Failed {
                        message: "port in use".into(),
                    },
                );
            }),
        ),
        (
            "the tests failed",
            after_tests(|v| {
                v.phase = TestsPhase::Failed {
                    message: "no".into(),
                };
            }),
        ),
        (
            "no container",
            after_support(SystemSupport::NeedsContainer, done),
        ),
        (
            "unavailable",
            after_support(
                SystemSupport::Unavailable {
                    reason: "no engine".into(),
                },
                done,
            ),
        ),
        (
            "a blocked setup",
            after_support(
                SystemSupport::NeedsSetup {
                    reason: "blocked".into(),
                },
                |v| {
                    preparing(v);
                    v.phase = TestsPhase::Ready;
                    v.plan.as_mut().unwrap().system.as_mut().unwrap().blocked =
                        Some("Port 8080 is named twice".into());
                },
            ),
        ),
        (
            "the connection is lost",
            Box::new(|app: &mut App, _: &PrRef| {
                testing::tell(app, Tell::Lost("gone".into()));
                testing::settle(app);
                testing::recorded(app)
            }),
        ),
        (
            "the tab closed",
            Box::new(|app: &mut App, pr: &PrRef| {
                app.world_mut().resource_mut::<ReviewTabs>().0.remove(pr);
                testing::settle(app);
                testing::recorded(app)
            }),
        ),
    ];
    for (name, case) in cases {
        let (mut app, pr) = system_mode_app(|_| {});
        approved_and_running(&mut app, &pr);
        let mut asks = case(&mut app, &pr);
        // Whatever follows, nothing starts it any more.
        if app.world().resource::<TestsModels>().0.contains_key(&pr) {
            tell_tests(&mut app, &pr, done);
            let more = testing::recorded(&mut app);
            asks.extend(answer_reads(&mut app, &pr, &more, &ready));
            asks.extend(more);
        }
        assert_eq!(starts(&asks), 0, "{name}");
        assert!(
            system_model(&app, &pr).is_none_or(|m| m.start_after_setup.is_none()),
            "{name}"
        );
    }
}

#[test]
fn approve_and_start_never_sends_without_its_click() {
    use crate::screens::review::tests_tab::system::frame::system_app;
    let (mut app, pr) = system_app(DemoSystem::Idle);
    assert_eq!(system_model(&app, &pr).unwrap().start_after_setup, None);
    let ready = system_view(SystemSupport::Ready, SystemState::NotStarted);
    testing::tell(
        &mut app,
        Tell::System(SystemTell::Changed {
            pr: pr.clone(),
            view: Box::new(ready.clone()),
        }),
    );
    testing::tell(
        &mut app,
        Tell::System(SystemTell::Loaded {
            pr: pr.clone(),
            kind: SystemAskKind::Load,
            view: Box::new(ready),
        }),
    );
    testing::tell(&mut app, Tell::Lost("gone".into()));
    let snapshot = app.world().resource::<Model>().snapshot.clone();
    testing::tell(&mut app, Tell::Snapshot(Box::new(snapshot)));
    for _ in 0..30 {
        app.update();
    }
    assert_eq!(starts(&testing::recorded(&mut app)), 0);
}

#[test]
fn a_start_that_is_already_running_is_not_started_again() {
    let (mut app, pr) = system_mode_app(|_| {});
    approved_and_running(&mut app, &pr);
    tell_tests(&mut app, &pr, done);
    let asks = testing::recorded(&mut app);
    let running = system_view(SystemSupport::Ready, SystemState::Running);
    let after = answer_reads(&mut app, &pr, &asks, &running);
    assert_eq!(starts(&after), 0);
    assert_eq!(system_model(&app, &pr).unwrap().start_after_setup, None);
}
