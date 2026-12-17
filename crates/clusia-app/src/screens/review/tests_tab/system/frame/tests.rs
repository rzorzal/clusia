use clusia_core::system::{NO_SYSTEM, SystemSupport};

use super::*;
use crate::bridge::{SystemTell, Tell};
use crate::fixture::{DemoSystem, demo_system};
use crate::screens::review::tests_tab::body::SubTabButton;
use crate::screens::review::tests_tab::cockpit::frame::CockpitBack;
use crate::screens::review::tests_tab::{SubTab, TestsModels};
use crate::testing::{self, NOW};

fn change(app: &mut App, pr: &PrRef, view: clusia_core::system::SystemView) {
    testing::tell(
        app,
        Tell::System(SystemTell::Changed {
            pr: pr.clone(),
            view: Box::new(view),
        }),
    );
    testing::settle(app);
}

#[test]
fn the_system_sub_tab_is_third_and_draws_two_columns() {
    let (mut app, _pr) = system_app(DemoSystem::Running);
    assert_eq!(testing::count::<SubTabButton>(&mut app), 3);
    assert!(testing::shows(&mut app, "System"));
    assert_eq!(testing::count::<SystemBody>(&mut app), 1);
    assert_eq!(testing::count::<SystemStatusCard>(&mut app), 1);
    assert_eq!(testing::count::<SystemDetailCard>(&mut app), 1);
    assert_eq!(testing::count::<SystemEndpointsCard>(&mut app), 1);
    assert_eq!(testing::count::<SystemLogsCard>(&mut app), 1);
}

#[test]
fn the_logs_card_keeps_a_few_lines_when_the_endpoints_take_the_column() {
    let (mut app, pr) = system_app(DemoSystem::Running);
    let card = testing::find::<SystemLogsCard>(&mut app, |c| c.0 == pr);
    let node = app.world().get::<Node>(card).unwrap();
    assert_eq!(node.min_height, px(LOGS_MIN_HEIGHT));
    assert_eq!(node.flex_shrink, 0.0);
}

#[test]
fn a_recipe_without_a_system_says_so_in_one_card() {
    let mut view = demo_system(NOW, DemoSystem::Idle);
    view.support = SystemSupport::NoSystem;
    let (mut app, pr) = system_app(DemoSystem::Idle);
    change(&mut app, &pr, view);
    assert!(testing::shows(&mut app, NO_SYSTEM));
    assert!(testing::shows(
        &mut app,
        "add [system] to .clusia/recipe.toml"
    ));
    assert_eq!(testing::count::<SystemStatusCard>(&mut app), 0);
    let mut view = demo_system(NOW, DemoSystem::Idle);
    view.support = SystemSupport::Unavailable {
        reason: "Main's system comes later".into(),
    };
    change(&mut app, &pr, view);
    assert!(testing::shows(&mut app, "Main's system comes later"));
    assert!(!testing::shows(&mut app, NO_SYSTEM));
}

#[test]
fn the_body_says_loading_until_the_view_comes_and_offline_without_a_daemon() {
    let (mut app, pr) = system_app(DemoSystem::Idle);
    app.world_mut()
        .resource_mut::<SystemModels>()
        .0
        .get_mut(&pr)
        .unwrap()
        .view = None;
    testing::settle(&mut app);
    assert!(testing::shows(&mut app, LOADING));
    testing::go_offline(&mut app);
    testing::settle(&mut app);
    assert!(testing::shows(&mut app, OFFLINE));
}

#[test]
fn the_frame_is_drawn_once_and_kept_while_its_shape_holds() {
    let (mut app, pr) = system_app(DemoSystem::Idle);
    let status = testing::find::<SystemStatusCard>(&mut app, |_| true);
    change(&mut app, &pr, demo_system(NOW, DemoSystem::Running));
    assert_eq!(
        testing::find::<SystemStatusCard>(&mut app, |_| true),
        status,
        "the columns stay; only the cards redraw"
    );
    let before = testing::find::<SystemStatusCard>(&mut app, |_| true);
    testing::recorded(&mut app);
    for _ in 0..3 {
        app.update();
    }
    assert_eq!(
        testing::find::<SystemStatusCard>(&mut app, |_| true),
        before
    );
    assert!(
        testing::recorded(&mut app).is_empty(),
        "idle frames ask nothing"
    );
}

#[test]
fn back_from_the_cockpit_comes_back_to_the_system() {
    let (mut app, pr) = system_app(DemoSystem::Idle);
    let open =
        testing::find::<crate::screens::review::tests_tab::body::OpenCockpit>(&mut app, |_| true);
    testing::activate(&mut app, open);
    testing::settle(&mut app);
    assert_eq!(
        app.world().resource::<TestsModels>().0[&pr].sub,
        SubTab::Cockpit
    );
    let back = testing::find::<CockpitBack>(&mut app, |_| true);
    testing::activate(&mut app, back);
    testing::settle(&mut app);
    assert_eq!(
        app.world().resource::<TestsModels>().0[&pr].sub,
        SubTab::System
    );
    assert_eq!(testing::count::<SystemBody>(&mut app), 1);
}
