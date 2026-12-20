//! Main's system: started in main's worktree from the pull request's recipe and image, with its
//! own approval, names, ports, logs and compose project, against a real tiny git repository.

use std::time::Duration;

use clusia_core::Paths;
use clusia_core::cockpit::{MAIN_FIRST, MainPhase, RunSide};
use clusia_core::system::{
    HttpMethod, NOT_UP, SEND_GUARD, StopWhy, SystemState, SystemSupport, SystemView,
};
use clusia_core::tests::{Approve, RECIPE_CHANGED, STEP_SYSTEM, STEP_TESTS, SetupPlan};
use clusia_protocol::{Event, Outcome, Reply};
use clusia_testrun::names::{compose_project, main_compose_project, repo_slug};
use clusia_testrun::system::{SystemNames, system_names};
use clusia_testrun::testkit::{FakeExec, FakeReply};
use serde_json::json;
use wiremock::MockServer;

use super::cockpit_lab::cockpit_of;
use super::functions_lab::functions_recipe;
use super::lab::{Lab, Machine, generated, pr, refused, settled};
use super::main_lab::{Shas, git_lab, main_wt};
use super::send_lab::{endpoint, stored_endpoints};
use super::system::{SystemRun, mapped_host_ports, system_view};
use super::system_http::guard;
use super::system_lab::{
    PS_RUNNING, approve_system, docker_calls, fake_system, free_ports, generate_answer_with,
    mock_api, published, system_section, with_services,
};
use super::*;

const MERGED: &str = r#"{"name":"x","services":{"postgres":{"image":"postgres:16"}}}"#;
const COMPOSE: &str = "services:\n  postgres:\n    image: postgres:16\n";

/// A recipe with one `work` step (so main has a step to approve), function commands and
/// `[system]`.
fn main_system_recipe() -> serde_json::Value {
    let mut recipe = functions_recipe();
    recipe["setup"] =
        json!([{ "name": "Fetch dependencies", "run": "cargo fetch", "network": true }]);
    recipe["system"] = system_section();
    recipe
}

fn slug() -> String {
    repo_slug("acme", "widgets")
}

fn names_of(side: RunSide, services: bool) -> SystemNames {
    let project = services.then(|| match side {
        RunSide::Pr => compose_project(&slug(), 7),
        RunSide::Main => main_compose_project(&slug(), 7),
    });
    system_names(&slug(), 7, side, project)
}

struct MainLab {
    lab: Lab,
    shas: Shas,
    /// The pull request's system answers here, main's at `main_api`.
    api: MockServer,
    main_api: MockServer,
}

impl MainLab {
    fn main_port(&self) -> u16 {
        self.main_api.address().port()
    }

    fn pr_port(&self) -> u16 {
        self.api.address().port()
    }
}

/// `docker port` of main's forwarder maps 8080 and 9090 to `port` and `port + 1`.
fn main_ports(x: &FakeExec, port: u16, services: bool) {
    x.on(
        "docker",
        &["port", &names_of(RunSide::Main, services).forwarder],
        FakeReply::ok(format!(
            "8080/tcp -> 127.0.0.1:{port}\n9090/tcp -> 127.0.0.1:{}\n",
            port + 1
        )),
    );
}

/// Review 7 with `recipe`: generated, set up and its system approved; main's worktree is not
/// opened yet.
async fn pr_side(
    recipe: serde_json::Value,
    services: bool,
    script: impl FnOnce(&FakeExec, &Paths),
) -> MainLab {
    let api = mock_api().await;
    let main_api = mock_api().await;
    let (pr_port, main_port) = (api.address().port(), main_api.address().port());
    let (lab, shas) = git_lab(
        Machine::Colima { running: true },
        vec![generate_answer_with(recipe, None)],
        |x, paths| {
            script(x, paths);
            main_ports(x, main_port, services);
            fake_system(x, pr_port);
        },
    );
    if services {
        std::fs::write(lab.worktree(7).join("docker-compose.yml"), COMPOSE).unwrap();
    }
    generated(&lab, 7).await;
    approve_system(&lab, 7).await;
    MainLab {
        lab,
        shas,
        api,
        main_api,
    }
}

/// Main's plan as the cockpit shows it.
async fn main_plan(lab: &Lab) -> SetupPlan {
    cockpit_of(cockpit(&lab.shared, &pr(7)).await)
        .main
        .plan
        .expect("main's plan")
}

/// Opens main and approves what `ids` picks of its plan, then waits for the walk to end.
async fn prepare(lab: &Lab, ids: impl Fn(&SetupPlan) -> Vec<String>) {
    if !lab.shared.paths.main_worktree_for(&pr(7)).is_dir() {
        assert!(matches!(
            open_main(&lab.shared, &pr(7)).await,
            Outcome::Ok(Reply::Ack)
        ));
        settled(lab, 7).await;
    }
    let plan = main_plan(lab).await;
    assert!(matches!(
        prepare_main(
            &lab.shared,
            &pr(7),
            &plan.recipe_hash,
            Approve::Steps(ids(&plan))
        )
        .await,
        Outcome::Ok(Reply::Ack)
    ));
    settled(lab, 7).await;
}

/// Every step of main's plan and its commands, without its system.
fn all_but_system(plan: &SetupPlan) -> Vec<String> {
    plan.steps
        .iter()
        .map(|s| s.id.clone())
        .chain([STEP_TESTS.to_string()])
        .collect()
}

/// `pr_side` with main ready and its system approved.
async fn main_lab_with(
    recipe: serde_json::Value,
    services: bool,
    script: impl FnOnce(&FakeExec, &Paths),
) -> MainLab {
    let main = pr_side(recipe, services, script).await;
    prepare(&main.lab, |plan| {
        let mut ids = all_but_system(plan);
        ids.push(STEP_SYSTEM.to_string());
        ids
    })
    .await;
    if services {
        let file = main.lab.shared.paths.main_worktree_for(&pr(7));
        std::fs::write(file.join("docker-compose.yml"), COMPOSE).unwrap();
    }
    let view = cockpit_of(cockpit(&main.lab.shared, &pr(7)).await);
    assert_eq!(view.main.phase, MainPhase::Ready, "{:#?}", view.main);
    main
}

async fn main_lab() -> MainLab {
    main_lab_with(main_system_recipe(), false, |_, _| {}).await
}

async fn view(lab: &Lab, side: RunSide) -> SystemView {
    system_view(&lab.shared, &pr(7), side).await
}

async fn until_side(lab: &Lab, side: RunSide, pred: impl Fn(&SystemView) -> bool) -> SystemView {
    for _ in 0..400 {
        let view = view(lab, side).await;
        if pred(&view) {
            return view;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!(
        "{side:?}'s system never got there: {:#?}",
        view(lab, side).await
    );
}

async fn start(lab: &Lab, side: RunSide) -> Outcome {
    let hash = match side {
        RunSide::Pr => {
            env::view(&lab.shared, &pr(7))
                .await
                .plan
                .expect("a plan")
                .recipe_hash
        }
        RunSide::Main => main_plan(lab).await.recipe_hash,
    };
    start_system(&lab.shared, &pr(7), side, &hash, false).await
}

async fn running(lab: &Lab, side: RunSide) -> SystemView {
    let out = start(lab, side).await;
    assert!(matches!(out, Outcome::Ok(Reply::System(_))), "{out:?}");
    until_side(lab, side, |v| v.state == SystemState::Running).await
}

/// Waits until no background work of the daemon is left.
async fn quiet(lab: &Lab) {
    let mut live = lab.shared.tests.live.subscribe();
    tokio::time::timeout(Duration::from_secs(10), live.wait_for(|n| *n == 0))
        .await
        .expect("the daemon's background work ended")
        .unwrap();
}

#[tokio::test]
async fn main_system_needs_main_ready_and_its_approval() {
    let main = pr_side(main_system_recipe(), false, |_, _| {}).await;
    let lab = &main.lab;
    assert_eq!(
        refused(start_system(&lab.shared, &pr(7), RunSide::Main, "x", false).await),
        MAIN_FIRST
    );
    assert_eq!(
        view(lab, RunSide::Main).await.support,
        SystemSupport::NeedsSetup {
            reason: MAIN_FIRST.into()
        }
    );
    prepare(lab, all_but_system).await;
    let plan = main_plan(lab).await;
    let section = plan.system.as_ref().expect("main's SYSTEM section");
    assert!(
        !section.approved && section.steps.is_empty(),
        "{section:#?}"
    );
    assert_eq!(
        view(lab, RunSide::Main).await.support,
        SystemSupport::NeedsApproval
    );
    assert_eq!(
        refused(start_system(&lab.shared, &pr(7), RunSide::Main, "stale", false).await),
        RECIPE_CHANGED
    );
    assert_eq!(
        refused(start(lab, RunSide::Main).await),
        clusia_core::system::SYSTEM_NOT_APPROVED
    );
    assert!(
        docker_calls(lab, "create").is_empty(),
        "nothing was created"
    );
    // The pull request's own approval is not main's.
    assert!(
        env::view(&lab.shared, &pr(7))
            .await
            .plan
            .and_then(|p| p.system)
            .is_some_and(|s| s.approved)
    );

    prepare(lab, |_| vec![STEP_SYSTEM.to_string()]).await;
    assert_eq!(view(lab, RunSide::Main).await.support, SystemSupport::Ready);
    running(lab, RunSide::Main).await;
}

#[tokio::test]
async fn main_system_runs_from_mains_worktree_with_main_names() {
    let mut main = main_lab().await;
    main.lab.drain();
    let shown = running(&main.lab, RunSide::Main).await;
    let told: Vec<SystemView> = main
        .lab
        .drain()
        .into_iter()
        .filter_map(|e| match e {
            Event::SystemChanged { view, .. } => Some(*view),
            _ => None,
        })
        .collect();
    assert!(!told.is_empty());
    assert!(told.iter().all(|v| v.side == RunSide::Main), "{told:#?}");
    let lab = &main.lab;
    assert_eq!(shown.side, RunSide::Main);
    assert_eq!(
        shown.started_head.as_deref(),
        Some(main.shas.merge_base.as_str())
    );
    assert_eq!(shown.head, main.shas.merge_base);
    assert_eq!(
        shown.ports.iter().map(|p| p.host_port).collect::<Vec<_>>(),
        [Some(main.main_port()), Some(main.main_port() + 1)]
    );
    let names = names_of(RunSide::Main, false);
    assert!(names.container.ends_with("-7-main"), "{}", names.container);
    let creates = docker_calls(lab, "create");
    let created = creates
        .iter()
        .find(|a| a.contains(&names.container))
        .expect("main's container");
    let main_tree = main_wt(&lab.shared.paths);
    let pr_tree = lab.worktree(7).display().to_string();
    assert!(
        created.iter().any(|w| w.contains(&main_tree)),
        "{created:?}"
    );
    assert!(!created.iter().any(|w| w.contains(&pr_tree)), "{created:?}");
    let image = cockpit_of(cockpit(&lab.shared, &pr(7)).await)
        .main
        .image
        .expect("the pull request's image");
    assert!(
        created.contains(&image),
        "main runs the PR's image: {created:?}"
    );
    assert!(
        !creates
            .iter()
            .any(|a| a.contains(&names_of(RunSide::Pr, false).container)),
        "the pull request's system never started"
    );
    assert_eq!(view(lab, RunSide::Pr).await.state, SystemState::NotStarted);
    assert_eq!(
        mapped_host_ports(&lab.shared, &pr(7), RunSide::Main),
        [main.main_port(), main.main_port() + 1]
    );
    assert!(mapped_host_ports(&lab.shared, &pr(7), RunSide::Pr).is_empty());
    let record = env::load(&lab.shared, &pr(7));
    assert!(record.main_system.live.is_some() && record.system.live.is_none());
    let logs = lab.shared.paths.system_logs_for(&pr(7)).join("main");
    assert!(logs.join("start.log").is_file(), "main's logs are its own");

    let out = stop_system(&lab.shared, &pr(7), RunSide::Main).await;
    assert!(matches!(out, Outcome::Ok(Reply::System(_))));
    let stopped = until_side(lab, RunSide::Main, |v| {
        v.state
            == SystemState::Stopped {
                why: StopWhy::Reviewer,
            }
    })
    .await;
    assert!(stopped.ports.iter().all(|p| p.host_port.is_none()));
    assert!(env::load(&lab.shared, &pr(7)).main_system.live.is_none());
    quiet(lab).await;
}

#[tokio::test]
async fn main_system_has_its_own_compose_project() {
    let pr_project = compose_project(&slug(), 7);
    let main_project = main_compose_project(&slug(), 7);
    let main = main_lab_with(with_services(main_system_recipe()), true, |x, _| {
        let (pr_project, main_project) = (pr_project.clone(), main_project.clone());
        x.on(
            "docker",
            &["compose", "-p", &pr_project, "ps"],
            FakeReply::ok(PS_RUNNING),
        );
        x.on(
            "docker",
            &["compose", "-p", &pr_project, "logs"],
            FakeReply::hang(),
        );
        x.on(
            "docker",
            &["compose", "-p", &pr_project, "--project-directory"],
            FakeReply::ok(MERGED),
        );
        // Main's stack is down until main's system brings it up.
        x.on_sequence(
            "docker",
            &["compose", "-p", &main_project, "ps"],
            vec![FakeReply::ok(""), FakeReply::ok(PS_RUNNING)],
        );
        x.on(
            "docker",
            &["compose", "-p", &main_project, "logs"],
            FakeReply::hang(),
        );
        x.on(
            "docker",
            &["compose", "-p", &main_project, "down"],
            FakeReply::ok(""),
        );
        x.on(
            "docker",
            &["compose", "-p", &main_project, "--project-directory"],
            FakeReply::ok(MERGED),
        );
    })
    .await;
    let lab = &main.lab;
    let before = docker_calls(lab, "compose").len();
    running(lab, RunSide::Main).await;
    let compose: Vec<Vec<String>> = docker_calls(lab, "compose").split_off(before);
    let up = compose
        .iter()
        .find(|a| a.contains(&main_project) && a.iter().any(|w| w == "up"))
        .expect("main's stack came up");
    let main_tree = main_wt(&lab.shared.paths);
    assert!(up.iter().any(|w| w.contains(&main_tree)), "{up:?}");
    assert!(
        !compose
            .iter()
            .any(|a| a.contains(&pr_project) && a.iter().any(|w| w == "up")),
        "the pull request's stack is not main's"
    );
    let record = env::load(&lab.shared, &pr(7));
    assert_eq!(record.main_stack.as_deref(), Some(main_project.as_str()));
    assert!(env::live_names(&lab.shared).contains(&main_project));

    stop_system(&lab.shared, &pr(7), RunSide::Main).await;
    until_side(lab, RunSide::Main, |v| {
        matches!(v.state, SystemState::Stopped { .. })
    })
    .await;
    let downs: Vec<Vec<String>> = docker_calls(lab, "compose")
        .into_iter()
        .filter(|a| a.iter().any(|w| w == "down"))
        .collect();
    assert!(downs.iter().any(|a| a.contains(&main_project)), "{downs:?}");
    assert!(!downs.iter().any(|a| a.contains(&pr_project)), "{downs:?}");
    assert_eq!(env::load(&lab.shared, &pr(7)).main_stack, None);
    quiet(lab).await;
}

#[tokio::test]
async fn both_systems_stop_when_the_review_closes() {
    let main = main_lab().await;
    let lab = &main.lab;
    running(lab, RunSide::Pr).await;
    running(lab, RunSide::Main).await;
    assert_eq!(system::live_systems(&lab.shared).len(), 2);

    stop_all(&lab.shared, &pr(7), crate::turns::Why::Ended).await;

    for side in [RunSide::Pr, RunSide::Main] {
        assert_eq!(
            view(lab, side).await.state,
            SystemState::Stopped {
                why: StopWhy::ReviewClosed
            },
            "{side:?}"
        );
    }
    let removed: Vec<Vec<String>> = docker_calls(lab, "rm");
    for side in [RunSide::Pr, RunSide::Main] {
        let names = names_of(side, false);
        assert!(
            removed.iter().any(|a| a.contains(&names.container)),
            "{side:?}: {removed:?}"
        );
    }
    let record = env::load(&lab.shared, &pr(7));
    assert!(record.system.live.is_none() && record.main_system.live.is_none());
    assert!(system::live_systems(&lab.shared).is_empty());
    quiet(lab).await;
}

#[tokio::test]
async fn the_limit_counts_main_as_a_system() {
    let main = main_lab().await;
    let lab = &main.lab;
    lab.shared.config.write().await.tests.systems_max = 1;
    running(lab, RunSide::Main).await;
    assert_eq!(
        refused(start(lab, RunSide::Pr).await),
        "At most 1 system runs at once. Stop the system of acme/widgets#7 (main) first."
    );
    lab.shared.config.write().await.tests.systems_max = 2;
    running(lab, RunSide::Pr).await;
    // Asked again, a live system is its view, never a second one.
    assert!(matches!(
        start(lab, RunSide::Main).await,
        Outcome::Ok(Reply::System(_))
    ));
    assert_eq!(system::live_systems(&lab.shared).len(), 2);
    stop_all(&lab.shared, &pr(7), crate::turns::Why::Ended).await;
    quiet(lab).await;
}

#[tokio::test]
async fn send_reaches_mains_port_only_with_side_main() {
    let main = main_lab().await;
    let lab = &main.lab;
    stored_endpoints(lab, 7, &[endpoint(HttpMethod::Get, "/health")]);
    running(lab, RunSide::Main).await;
    let (main_port, pr_port) = (main.main_port(), main.pr_port());
    assert!(guard(&lab.shared, &pr(7), RunSide::Main, main_port, "/x").is_ok());
    assert_eq!(
        guard(&lab.shared, &pr(7), RunSide::Pr, main_port, "/x").unwrap_err(),
        SEND_GUARD
    );
    assert_eq!(
        guard(&lab.shared, &pr(7), RunSide::Main, pr_port, "/x").unwrap_err(),
        SEND_GUARD
    );
    assert_eq!(
        refused(send_endpoint(&lab.shared, &pr(7), RunSide::Pr, "GET /health".into()).await),
        NOT_UP
    );
    let pr_before = main.api.received_requests().await.unwrap().len();
    let Outcome::Ok(Reply::Sent(sent)) =
        send_endpoint(&lab.shared, &pr(7), RunSide::Main, "GET /health".into()).await
    else {
        panic!("main's send was refused")
    };
    assert_eq!(sent.status, Some(200), "{sent:?}");
    assert_eq!(sent.url, format!("http://127.0.0.1:{main_port}/health"));
    assert_eq!(
        main.api.received_requests().await.unwrap().len(),
        pr_before,
        "the pull request's system got nothing"
    );
    let shown = view(lab, RunSide::Main).await;
    assert!(
        shown.endpoints.list[0].last.is_some(),
        "{:#?}",
        shown.endpoints
    );
    assert!(
        view(lab, RunSide::Pr).await.endpoints.list[0]
            .last
            .is_none(),
        "main's send is main's"
    );
    stop_all(&lab.shared, &pr(7), crate::turns::Why::Ended).await;
    quiet(lab).await;
}

#[tokio::test]
async fn the_sweep_keeps_a_live_main_system() {
    let live = names_of(RunSide::Main, false);
    let orphan = system_names(&slug(), 9, RunSide::Main, None);
    let listing = format!(
        "{} \n{} \n{} \n{} \n",
        live.container, live.forwarder, orphan.container, orphan.forwarder
    );
    let lab = super::lab::lab(
        Machine::Colima { running: true },
        Vec::new(),
        &[7],
        |x, _| {
            x.on("docker", &["ps", "-a", "--filter"], FakeReply::ok(listing));
            x.on("docker", &["network", "ls"], FakeReply::ok(""));
            x.on("docker", &["rm"], FakeReply::ok(""));
        },
    );
    let mut run = SystemRun::new(
        u64::from(lab.shared.tests.seq()),
        RunSide::Main,
        live.clone(),
        "h0".into(),
        "x".into(),
        false,
    );
    run.state = SystemState::Running;
    lab.shared
        .tests
        .with(&pr(7), |entry| entry.main_system = Some(run));
    clusia_store::save_tests(&lab.shared.paths, &pr(7), &Default::default()).unwrap();
    assert!(env::live_names(&lab.shared).contains(&live.container));

    sweep(&lab.shared, crate::sync::now_unix() + 1_000).await;

    let rm = docker_calls(&lab, "rm");
    assert_eq!(
        rm,
        vec![vec![
            "rm".to_string(),
            "-f".into(),
            orphan.container.clone(),
            orphan.forwarder.clone()
        ]],
        "only the orphan goes"
    );
}

#[tokio::test]
async fn main_and_the_pull_request_keep_their_own_host_ports() {
    let main = main_lab().await;
    let lab = &main.lab;
    let free = free_ports(4);
    let asked = |side: RunSide| match side {
        RunSide::Pr => std::collections::BTreeMap::from([(8080, free[0]), (9090, free[1])]),
        RunSide::Main => std::collections::BTreeMap::from([(8080, free[2]), (9090, free[3])]),
    };
    assert!(
        env::update_record(&lab.shared, &pr(7), |record| {
            record.system.ports = asked(RunSide::Pr);
            record.main_system.ports = asked(RunSide::Main);
        })
        .await
    );
    running(lab, RunSide::Pr).await;
    running(lab, RunSide::Main).await;
    for side in [RunSide::Pr, RunSide::Main] {
        let wanted: Vec<String> = asked(side)
            .iter()
            .map(|(port, host)| format!("127.0.0.1:{host}:{port}"))
            .collect();
        assert_eq!(
            published(lab, &names_of(side, false).forwarder),
            [wanted],
            "{side:?}"
        );
    }
    let record = env::load(&lab.shared, &pr(7));
    let pair = |port: u16| std::collections::BTreeMap::from([(8080, port), (9090, port + 1)]);
    assert_eq!(record.system.ports, pair(main.pr_port()));
    assert_eq!(record.main_system.ports, pair(main.main_port()));
    for side in [RunSide::Pr, RunSide::Main] {
        stop_system(&lab.shared, &pr(7), side).await;
        until_side(lab, side, |v| {
            matches!(v.state, SystemState::Stopped { .. })
        })
        .await;
    }
    let record = env::load(&lab.shared, &pr(7));
    assert_eq!(
        record.system.ports,
        pair(main.pr_port()),
        "a stop keeps them"
    );
    assert_eq!(record.main_system.ports, pair(main.main_port()));
    quiet(lab).await;
}
