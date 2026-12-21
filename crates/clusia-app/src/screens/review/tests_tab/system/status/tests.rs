use super::*;
use crate::bridge::SystemAskKind;
use crate::bridge::{SystemTell, Tell};
use crate::fixture::{DemoSystem, demo_system};
use crate::screens::review::shell::ModalFor;
use crate::screens::review::tests_tab::PlanMode;
use crate::screens::review::tests_tab::system::frame::system_app;
use crate::screens::review::tests_tab::system::network::{NetworkAllow, NetworkCancel};
use crate::testing::{self, NOW};

fn hash(app: &mut App, pr: &PrRef) -> String {
    let built = testing::find::<SystemStatusCard>(app, |c| &c.0 == pr);
    app.world()
        .get::<StatusBuilt>(built)
        .and_then(|b| b.0.recipe_hash.clone())
        .expect("a recipe hash")
}

fn modal(app: &App, pr: &PrRef) -> Option<Modal> {
    testing::tab(app, pr).ui.modal
}

#[test]
fn start_takes_the_cards_width() {
    let (mut app, pr) = system_app(DemoSystem::Idle);
    let start = testing::find::<SystemStart>(&mut app, |s| s.0 == pr);
    let node = app.world().get::<Node>(start).unwrap();
    assert_eq!(node.align_self, AlignSelf::Stretch);
}

#[test]
fn an_idle_system_starts_with_the_recipe_it_drew() {
    let (mut app, pr) = system_app(DemoSystem::Idle);
    assert!(testing::shows(&mut app, "▶ Start the system"));
    assert_eq!(testing::count::<SystemStop>(&mut app), 0);
    let recipe_hash = hash(&mut app, &pr);
    let start = testing::find::<SystemStart>(&mut app, |s| s.0 == pr);
    testing::activate(&mut app, start);
    assert_eq!(
        testing::recorded(&mut app),
        vec![Ask::StartSystem {
            pr: pr.clone(),
            recipe_hash,
        }]
    );
    testing::settle(&mut app);
    assert_eq!(
        testing::count::<SystemStart>(&mut app),
        0,
        "the button is off until the answer comes"
    );
    assert!(testing::shows(&mut app, "▶ Start the system"));
}

#[test]
fn a_system_that_needs_approval_opens_the_setup_plan() {
    let (mut app, pr) = system_app(DemoSystem::Setup);
    let start = testing::find::<SystemStart>(&mut app, |s| s.0 == pr);
    testing::activate(&mut app, start);
    testing::settle(&mut app);
    assert!(testing::recorded(&mut app).is_empty(), "nothing is sent");
    assert_eq!(modal(&app, &pr), Some(Modal::TestSetup));
    let tests = &app
        .world()
        .resource::<crate::screens::review::tests_tab::TestsModels>()
        .0[&pr];
    assert_eq!(tests.plan.as_ref().map(|p| p.mode), Some(PlanMode::System));
}

#[test]
fn a_running_system_shows_its_ports_and_stops_or_restarts() {
    let (mut app, pr) = system_app(DemoSystem::Running);
    assert!(testing::shows(&mut app, "Running"));
    assert!(testing::shows(&mut app, "http://127.0.0.1:49152"));
    assert!(testing::shows(&mut app, "START COMMAND"));
    assert!(testing::shows(
        &mut app,
        clusia_core::system::VARIABLES_NOTE
    ));
    let recipe_hash = hash(&mut app, &pr);
    let restart = testing::find::<SystemRestart>(&mut app, |s| s.0 == pr);
    testing::activate(&mut app, restart);
    assert_eq!(
        testing::recorded(&mut app),
        vec![Ask::RestartSystem {
            pr: pr.clone(),
            recipe_hash,
        }]
    );
    testing::settle(&mut app);
    let stop = testing::find::<SystemStop>(&mut app, |s| s.0 == pr);
    testing::activate(&mut app, stop);
    assert_eq!(
        testing::recorded(&mut app),
        vec![Ask::StopSystem(pr.clone())],
        "Stop is never blocked by another ask"
    );
}

#[test]
fn a_port_link_opens_only_its_loopback_url() {
    let (mut app, pr) = system_app(DemoSystem::Running);
    app.init_resource::<OpenUrls>();
    let link = testing::find::<PortLink>(&mut app, |l| l.pr == pr);
    let url = app.world().get::<PortLink>(link).unwrap().url.clone();
    assert!(url.starts_with("http://127.0.0.1:"));
    testing::activate(&mut app, link);
    assert_eq!(app.world().resource::<OpenUrls>().0, vec![url]);
    app.world_mut().entity_mut(link).insert(PortLink {
        pr: pr.clone(),
        url: "http://127.0.0.1:1/elsewhere".into(),
    });
    testing::activate(&mut app, link);
    assert_eq!(app.world().resource::<OpenUrls>().0.len(), 1, "not listed");
}

#[test]
fn an_unhealthy_system_says_what_ran_and_asks_why() {
    let (mut app, pr) = system_app(DemoSystem::Unhealthy);
    assert!(testing::shows(&mut app, FAILURE_HEADER));
    assert!(testing::shows(&mut app, "docker compose"));
    let fix = testing::find::<SystemFix>(&mut app, |s| s.0 == pr);
    testing::activate(&mut app, fix);
    assert_eq!(
        testing::recorded(&mut app),
        vec![Ask::FixSystem(pr.clone())]
    );
    testing::settle(&mut app);
    let fix = testing::find::<SystemFix>(&mut app, |s| s.0 == pr);
    testing::activate(&mut app, fix);
    assert!(testing::recorded(&mut app).is_empty(), "one fix at a time");
}

#[test]
fn a_cached_review_sends_no_restart_but_still_stops() {
    let (mut app, pr) = system_app(DemoSystem::Running);
    {
        let mut tabs = app.world_mut().resource_mut::<ReviewTabs>();
        if let Some(crate::review_state::Phase::Ready(ready)) =
            tabs.0.get_mut(&pr).map(|t| &mut t.phase)
        {
            ready.cached_at = Some(NOW);
        }
    }
    testing::settle(&mut app);
    testing::recorded(&mut app);
    let restart = testing::find::<SystemRestart>(&mut app, |s| s.0 == pr);
    testing::activate(&mut app, restart);
    assert!(testing::recorded(&mut app).is_empty(), "nothing is sent");
    let stop = testing::find::<SystemStop>(&mut app, |s| s.0 == pr);
    testing::activate(&mut app, stop);
    assert_eq!(
        testing::recorded(&mut app),
        vec![Ask::StopSystem(pr.clone())]
    );
}

#[test]
fn turning_the_network_on_asks_first_and_off_does_not() {
    let (mut app, pr) = system_app(DemoSystem::Running);
    let recipe_hash = hash(&mut app, &pr);
    let toggle = testing::find::<NetworkToggle>(&mut app, |t| t.0 == pr);
    testing::activate(&mut app, toggle);
    testing::settle(&mut app);
    assert!(testing::recorded(&mut app).is_empty(), "nothing yet");
    assert_eq!(modal(&app, &pr), Some(Modal::SystemNetwork));
    assert!(testing::shows(&mut app, "Allow outbound network?"));
    assert!(testing::shows(
        &mut app,
        "The system of #123 can reach the internet until you turn this off. It restarts now."
    ));
    let cancel = testing::find::<NetworkCancel>(&mut app, |c| c.0 == pr);
    testing::activate(&mut app, cancel);
    testing::settle(&mut app);
    assert_eq!(modal(&app, &pr), None);
    assert_eq!(testing::count::<ModalFor>(&mut app), 0);
    assert!(testing::recorded(&mut app).is_empty());

    let toggle = testing::find::<NetworkToggle>(&mut app, |t| t.0 == pr);
    testing::activate(&mut app, toggle);
    testing::settle(&mut app);
    let allow = testing::find::<NetworkAllow>(&mut app, |c| c.0 == pr);
    testing::activate(&mut app, allow);
    assert_eq!(
        testing::recorded(&mut app),
        vec![Ask::SetSystemNetwork {
            pr: pr.clone(),
            allowed: true,
            recipe_hash: recipe_hash.clone(),
        }]
    );
    testing::settle(&mut app);
    assert_eq!(modal(&app, &pr), None);

    let mut view = demo_system(NOW, DemoSystem::Running);
    view.network = true;
    testing::tell(
        &mut app,
        Tell::System(SystemTell::Loaded {
            pr: pr.clone(),
            kind: SystemAskKind::Network,
            view: Box::new(view),
        }),
    );
    testing::settle(&mut app);
    testing::recorded(&mut app);
    let toggle = testing::find::<NetworkToggle>(&mut app, |t| t.0 == pr);
    testing::activate(&mut app, toggle);
    assert_eq!(
        testing::recorded(&mut app),
        vec![Ask::SetSystemNetwork {
            pr: pr.clone(),
            allowed: false,
            recipe_hash,
        }]
    );
    assert_eq!(modal(&app, &pr), None, "off needs no confirmation");
}

#[test]
fn escape_closes_the_network_confirmation() {
    let (mut app, pr) = system_app(DemoSystem::Idle);
    let toggle = testing::find::<NetworkToggle>(&mut app, |t| t.0 == pr);
    testing::activate(&mut app, toggle);
    testing::settle(&mut app);
    assert!(testing::shows(
        &mut app,
        "The system of #123 can reach the internet until you turn this off."
    ));
    assert!(!testing::shows(&mut app, "It restarts now."));
    testing::press_escape(&mut app);
    assert_eq!(modal(&app, &pr), None);
    assert!(testing::recorded(&mut app).is_empty());
}
