//! Load runs and alternated comparisons against fake systems: an HTTP server on 127.0.0.1 for
//! each side, installed as that side's running system, and the fake engine for compose and the
//! sampler.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use clusia_core::cockpit::{
    CompareOutcome, ComparisonView, DeltaLabel, ItemKind, ItemRef, MainRecord, Metric, RoundEnd,
    RunSide, Verdict,
};
use clusia_core::load::{LOAD_NEEDS_MAIN, LOAD_NEEDS_SYSTEM, LoadMode, LoadView, StoredLoad};
use clusia_core::system::{HttpMethod, PortView, StopWhy, SystemState};
use clusia_core::tests::RunnerKind;
use clusia_protocol::{ErrorCode, Event, Outcome, Reply};
use clusia_testrun::names::{compose_project, main_compose_project, repo_slug};
use clusia_testrun::system::system_names;
use clusia_testrun::testkit::FakeReply;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::cockpit_lab::cockpit_of;
use super::lab::{Lab, idle, pr, refused, settled};
use super::load_run::stopped_text;
use super::scenarios::read;
use super::system::SystemRun;
use super::system_lab::{Spec, build, system_recipe};
use super::*;

const SLUG: &str = "load-widgets";

/// Every request either fake system answered, in arrival order: its side and path.
type Log = Arc<Mutex<Vec<(RunSide, String)>>>;

/// An HTTP/1.1 server on `127.0.0.1:0` for `side`: the `n`th `/load` request (from 0) is
/// answered with `answer(n)`, a status and a delay; anything else with 200 at once.
/// Connections are kept alive.
async fn serve(
    side: RunSide,
    log: Log,
    answer: impl Fn(u64) -> (u16, u64) + Send + Sync + 'static,
) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let answer = Arc::new(answer);
    let count = Arc::new(std::sync::atomic::AtomicU64::new(0));
    tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                return;
            };
            let (log, answer, count) = (log.clone(), answer.clone(), count.clone());
            tokio::spawn(async move {
                let mut buf = Vec::new();
                let mut chunk = [0u8; 4096];
                loop {
                    let head_end = loop {
                        if let Some(at) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                            break at + 4;
                        }
                        match socket.read(&mut chunk).await {
                            Ok(0) | Err(_) => return,
                            Ok(n) => buf.extend_from_slice(&chunk[..n]),
                        }
                    };
                    let head = String::from_utf8_lossy(&buf[..head_end]).to_lowercase();
                    let path = head
                        .lines()
                        .next()
                        .and_then(|l| l.split(' ').nth(1))
                        .unwrap_or("/")
                        .to_string();
                    let length: usize = head
                        .lines()
                        .find_map(|l| l.strip_prefix("content-length:"))
                        .and_then(|v| v.trim().parse().ok())
                        .unwrap_or(0);
                    while buf.len() < head_end + length {
                        match socket.read(&mut chunk).await {
                            Ok(0) | Err(_) => return,
                            Ok(n) => buf.extend_from_slice(&chunk[..n]),
                        }
                    }
                    buf.drain(..head_end + length);
                    log.lock().unwrap().push((side, path.clone()));
                    let (status, delay) = if path == "/load" {
                        answer(count.fetch_add(1, std::sync::atomic::Ordering::SeqCst))
                    } else {
                        (200, 0)
                    };
                    tokio::time::sleep(Duration::from_millis(delay)).await;
                    let reply = format!("HTTP/1.1 {status} X\r\ncontent-length: 2\r\n\r\nok");
                    if socket.write_all(reply.as_bytes()).await.is_err() {
                        return;
                    }
                }
            });
        }
    });
    port
}

fn loads_of(log: &Log, side: RunSide) -> usize {
    log.lock()
        .unwrap()
        .iter()
        .filter(|(s, p)| *s == side && p == "/load")
        .count()
}

/// The sides of the `/load` requests, one per run of requests from the same side.
fn blocks(log: &Log) -> Vec<RunSide> {
    let mut out: Vec<RunSide> = Vec::new();
    for (side, path) in log.lock().unwrap().iter() {
        if path == "/load" && out.last() != Some(side) {
            out.push(*side);
        }
    }
    out
}

/// The load test the labs run: `GET /load` on `api`, closed loop.
fn stored(connections: u32, secs: u32, warmup_secs: u32, rounds: u32) -> StoredLoad {
    StoredLoad {
        title: "Load widgets".into(),
        endpoint: "GET /load".into(),
        method: HttpMethod::Get,
        path: "/load".into(),
        port: "api".into(),
        headers: BTreeMap::new(),
        body: None,
        params: BTreeMap::new(),
        inputs: Vec::new(),
        mode: LoadMode::Closed,
        connections,
        secs,
        warmup_secs,
        rounds,
        written_head: "h1".into(),
        written_at: 1_762_300_000,
    }
}

fn write_load(lab: &Lab, load: &StoredLoad) {
    let dir = lab.worktree(7).join(".clusia/load").join(SLUG);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("load.toml"), toml::to_string(load).unwrap()).unwrap();
}

/// Installs a running system of review 7 on `side` whose `api` port maps to `port`; `services`
/// gives it its compose project.
fn install(lab: &Lab, side: RunSide, head: &str, port: u16, services: bool) {
    let slug = repo_slug("acme", "widgets");
    let project = services.then(|| match side {
        RunSide::Pr => compose_project(&slug, 7),
        RunSide::Main => main_compose_project(&slug, 7),
    });
    let names = system_names(&slug, 7, side, project.clone());
    let mut run = SystemRun::new(
        u64::from(lab.shared.tests.seq()),
        side,
        names,
        head.into(),
        "x".into(),
        false,
    );
    run.state = SystemState::Running;
    run.project = project;
    run.ports = vec![PortView {
        name: "api".into(),
        port: 8080,
        path: "/".into(),
        host_port: Some(port),
        url: Some(format!("http://127.0.0.1:{port}/")),
    }];
    lab.shared
        .tests
        .with(&pr(7), |entry| *system::slot_mut(entry, side) = Some(run));
}

/// Main's record at `base`, with its worktree folder, so the cockpit knows main's base.
fn main_at(lab: &Lab, base: &str) {
    std::fs::create_dir_all(lab.shared.paths.main_worktree_for(&pr(7))).unwrap();
    let mut record = env::load(&lab.shared, &pr(7));
    record.main = Some(MainRecord {
        base: base.into(),
        created_at: 1_762_300_000,
        runner: RunnerKind::Container,
        inputs_hash: String::new(),
        approval: None,
        built: true,
    });
    env::save(&lab.shared, &pr(7), &record);
}

struct LoadLab {
    lab: Lab,
    log: Log,
}

/// Review 7 with `system_recipe()`, set up, its load test `load`, and the pull request's
/// system answering `pr_answer` (none when `None`), main's `main_answer`.
async fn load_lab(
    load: StoredLoad,
    services: bool,
    pr_answer: Option<fn(u64) -> (u16, u64)>,
    main_answer: Option<fn(u64) -> (u16, u64)>,
) -> LoadLab {
    let (lab, _api) = build(Spec::new(system_recipe()), |x, _| {
        x.on("docker", &["compose"], FakeReply::ok(""));
    })
    .await;
    write_load(&lab, &load);
    let log: Log = Arc::default();
    let head = read(&lab.shared, &pr(7)).await.view.head;
    if let Some(answer) = pr_answer {
        let port = serve(RunSide::Pr, log.clone(), answer).await;
        install(&lab, RunSide::Pr, &head, port, services);
    }
    if let Some(answer) = main_answer {
        let port = serve(RunSide::Main, log.clone(), answer).await;
        install(&lab, RunSide::Main, "b1", port, services);
        main_at(&lab, "b1");
    }
    LoadLab { lab, log }
}

fn fast(_: u64) -> (u16, u64) {
    (200, 1)
}

async fn view_of(lab: &Lab) -> LoadView {
    read(&lab.shared, &pr(7))
        .await
        .view
        .loads
        .into_iter()
        .find(|l| l.slug == SLUG)
        .expect("the load test")
}

fn item() -> ItemRef {
    ItemRef {
        kind: ItemKind::Load,
        id: SLUG.into(),
    }
}

async fn run(lab: &Lab, on_main: bool) -> Outcome {
    let seen = view_of(lab).await.hash;
    run_cockpit(
        &lab.shared,
        &pr(7),
        clusia_core::cockpit::CockpitScope::Item { item: item() },
        on_main,
        seen,
    )
    .await
}

async fn ran(lab: &Lab, on_main: bool) {
    let out = run(lab, on_main).await;
    assert!(
        matches!(out, Outcome::Ok(Reply::CockpitStarted { .. })),
        "{out:?}"
    );
    settled(lab, 7).await;
}

async fn comparison(lab: &Lab) -> ComparisonView {
    view_of(lab).await.comparison.expect("a comparison")
}

fn row(view: &ComparisonView, metric: Metric) -> DeltaLabel {
    view.rows
        .iter()
        .find(|r| r.metric == metric)
        .map(|r| r.delta.label)
        .expect("the row")
}

#[tokio::test]
async fn a_load_run_needs_a_running_system() {
    let l = load_lab(stored(2, 1, 0, 1), false, None, None).await;
    let lab = &l.lab;
    let bad = |out: Outcome| match out {
        Outcome::Err(e) => {
            assert_eq!(e.code, ErrorCode::BadRequest, "{}", e.message);
            e.message
        }
        other => panic!("not refused: {other:?}"),
    };
    let scope = |id: &str| clusia_core::cockpit::CockpitScope::Item {
        item: ItemRef {
            kind: ItemKind::Load,
            id: id.into(),
        },
    };
    assert_eq!(
        bad(run_cockpit(&lab.shared, &pr(7), scope("../x"), false, String::new()).await),
        "invalid load test id"
    );
    assert!(
        refused(run_cockpit(&lab.shared, &pr(7), scope(SLUG), false, "stale".into()).await)
            .contains("changed"),
    );
    assert_eq!(refused(run(lab, false).await), LOAD_NEEDS_SYSTEM);
    // A system that is starting is not running either.
    let port = serve(RunSide::Pr, l.log.clone(), fast).await;
    install(lab, RunSide::Pr, "h1", port, false);
    lab.shared.tests.with(&pr(7), |entry| {
        entry.system.as_mut().unwrap().state = SystemState::Starting {
            stage: clusia_core::system::StartStage::Health,
        }
    });
    assert_eq!(refused(run(lab, false).await), LOAD_NEEDS_SYSTEM);
    assert!(l.log.lock().unwrap().is_empty(), "nothing was sent");
    assert!(idle(&lab.shared, 7));
}

#[tokio::test]
async fn a_comparison_needs_mains_system() {
    let l = load_lab(stored(2, 1, 0, 1), false, Some(fast), None).await;
    assert_eq!(refused(run(&l.lab, true).await), LOAD_NEEDS_MAIN);
    assert!(l.log.lock().unwrap().is_empty(), "nothing was sent");
}

#[tokio::test]
async fn rounds_alternate_and_the_idle_side_gets_no_traffic() {
    let mut l = load_lab(stored(2, 1, 1, 2), false, Some(fast), Some(fast)).await;
    l.lab.drain();
    ran(&l.lab, true).await;
    // Warm-ups PR then main, then the rounds PR, main, PR, main: each side alone at a time.
    assert_eq!(
        blocks(&l.log),
        [
            RunSide::Pr,
            RunSide::Main,
            RunSide::Pr,
            RunSide::Main,
            RunSide::Pr,
            RunSide::Main
        ]
    );
    let rounds: Vec<(RunSide, u32)> = l
        .lab
        .drain()
        .into_iter()
        .filter_map(|e| match e {
            Event::CockpitRound { result, .. } => Some((result.side, result.round)),
            _ => None,
        })
        .collect();
    assert_eq!(
        rounds,
        [
            (RunSide::Pr, 1),
            (RunSide::Main, 1),
            (RunSide::Pr, 2),
            (RunSide::Main, 2)
        ]
    );
    let record = env::load(&l.lab.shared, &pr(7));
    let compare = record.cockpit_results[&item().key()]
        .compare
        .clone()
        .expect("a comparison");
    assert_eq!(compare.outcome, CompareOutcome::Done);
    assert_eq!((compare.pr.rounds.len(), compare.main.rounds.len()), (2, 2));
    assert_eq!(compare.main.sha, "b1");
    for round in compare.pr.rounds.iter().chain(&compare.main.rounds) {
        assert_eq!(round.end, RoundEnd::Finished);
        assert!(round.metrics.contains_key(&Metric::P95), "{round:?}");
        assert!(round.metrics[&Metric::RequestsPerSec] > 0);
    }
}

#[tokio::test]
async fn services_restart_before_a_comparison() {
    let l = load_lab(stored(1, 1, 0, 1), true, Some(fast), Some(fast)).await;
    let lab = &l.lab;
    let restarts = || {
        lab.calls_with(&["compose", "-p"])
            .iter()
            .map(super::lab::args_of)
            .filter(|a| a.last().is_some_and(|v| v == "restart"))
            .map(|a| a[2].clone())
            .collect::<Vec<_>>()
    };
    assert!(restarts().is_empty());
    ran(lab, true).await;
    let slug = repo_slug("acme", "widgets");
    assert_eq!(
        restarts(),
        [compose_project(&slug, 7), main_compose_project(&slug, 7)],
        "the pull request's project first, then main's"
    );
    // Each side answered its health check after its restart and before any load.
    let log = l.log.lock().unwrap().clone();
    let first_load = log.iter().position(|(_, p)| p == "/load").unwrap();
    let healths: Vec<RunSide> = log[..first_load]
        .iter()
        .filter(|(_, p)| p == "/health")
        .map(|(s, _)| *s)
        .collect();
    assert_eq!(healths, [RunSide::Pr, RunSide::Main]);
}

#[tokio::test]
async fn warm_up_is_not_counted() {
    // Every answer in the first 700 ms is a 503: only the warm-up sees them.
    fn warming(n: u64) -> (u16, u64) {
        let _ = n;
        static BEGAN: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
        let began = *BEGAN.get_or_init(std::time::Instant::now);
        if began.elapsed() < Duration::from_millis(700) {
            (503, 5)
        } else {
            (200, 5)
        }
    }
    let l = load_lab(stored(2, 1, 2, 1), false, Some(warming), None).await;
    ran(&l.lab, false).await;
    let single = env::load(&l.lab.shared, &pr(7)).cockpit_results[&item().key()]
        .single
        .clone()
        .expect("a single run");
    assert_eq!(single.rounds.len(), 1, "the warm-up is no round");
    let round = &single.rounds[0];
    assert_eq!((round.side, round.round), (RunSide::Pr, 1));
    assert_eq!(round.metrics[&Metric::ErrorRate], 0, "{round:?}");
    assert!(round.errors.is_empty(), "{:?}", round.errors);
    let counted = round.metrics[&Metric::RequestsPerSec] * round.took_ms / 1_000_000;
    assert!(
        (loads_of(&l.log, RunSide::Pr) as u64) > counted,
        "the warm-up's requests went out but were not counted"
    );
}

#[tokio::test]
async fn a_slower_pr_is_worse_on_p95() {
    fn slow(_: u64) -> (u16, u64) {
        (200, 40)
    }
    let l = load_lab(stored(2, 1, 0, 3), false, Some(slow), Some(fast)).await;
    ran(&l.lab, true).await;
    let view = comparison(&l.lab).await;
    assert_eq!(view.outcome, CompareOutcome::Done);
    assert_eq!(
        row(&view, Metric::P95),
        DeltaLabel::Worse,
        "{:#?}",
        view.rows
    );
    assert!(
        matches!(
            row(&view, Metric::P99),
            DeltaLabel::Same | DeltaLabel::NotJudged
        ),
        "p99 is shown, never decides"
    );
    let Verdict::Worse { metrics } = &view.verdict else {
        panic!("{:?}", view.verdict)
    };
    assert!(metrics.contains(&Metric::P95), "{metrics:?}");
    assert!(!metrics.contains(&Metric::P99), "{metrics:?}");
    let cockpit = cockpit_of(cockpit(&l.lab.shared, &pr(7)).await);
    assert!(
        cockpit.loads[0].status.contains("worse than main"),
        "{}",
        cockpit.loads[0].status
    );
}

#[tokio::test]
async fn pr_errors_over_a_clean_main_are_called_out() {
    fn flaky(n: u64) -> (u16, u64) {
        if n.is_multiple_of(50) {
            (500, 2)
        } else {
            (200, 2)
        }
    }
    fn clean(_: u64) -> (u16, u64) {
        (200, 2)
    }
    let l = load_lab(stored(1, 1, 0, 3), false, Some(flaky), Some(clean)).await;
    ran(&l.lab, true).await;
    let view = comparison(&l.lab).await;
    assert_eq!(
        row(&view, Metric::ErrorRate),
        DeltaLabel::Worse,
        "{:#?}",
        view.rows
    );
    let worse = match &view.verdict {
        Verdict::Worse { metrics } => metrics.clone(),
        Verdict::Mixed { worse, .. } => worse.clone(),
        other => panic!("{other:?}"),
    };
    assert!(worse.contains(&Metric::ErrorRate), "{worse:?}");
    let record = env::load(&l.lab.shared, &pr(7)).cockpit_results[&item().key()]
        .compare
        .clone()
        .unwrap();
    assert!(
        record.pr.rounds[0]
            .errors
            .iter()
            .any(|e| e.text == "500 Internal Server Error"),
        "{:?}",
        record.pr.rounds[0].errors
    );
}

#[tokio::test]
async fn a_stop_ends_the_run_and_nothing_is_sent_after() {
    let l = load_lab(stored(4, 30, 0, 1), false, Some(fast), None).await;
    let lab = &l.lab;
    let out = run(lab, false).await;
    assert!(matches!(out, Outcome::Ok(Reply::CockpitStarted { .. })));
    for _ in 0..200 {
        if loads_of(&l.log, RunSide::Pr) > 10 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(matches!(stop(&lab.shared, &pr(7)), Outcome::Ok(Reply::Ack)));
    settled(lab, 7).await;
    let sent = loads_of(&l.log, RunSide::Pr);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(
        loads_of(&l.log, RunSide::Pr),
        sent,
        "nothing after the stop"
    );
    let single = env::load(&lab.shared, &pr(7)).cockpit_results[&item().key()]
        .single
        .clone()
        .expect("the stopped round is kept");
    assert_eq!(single.rounds[0].end, RoundEnd::Stopped);
    assert!(single.stopped);
}

#[tokio::test]
async fn a_system_that_stops_mid_run_fails_the_comparison() {
    let l = load_lab(stored(2, 1, 0, 2), false, Some(fast), Some(fast)).await;
    let lab = &l.lab;
    let out = run(lab, true).await;
    assert!(matches!(out, Outcome::Ok(Reply::CockpitStarted { .. })));
    // Main's system goes down while the pull request's first round runs.
    for _ in 0..200 {
        if loads_of(&l.log, RunSide::Pr) > 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    lab.shared.tests.with(&pr(7), |entry| {
        entry.main_system.as_mut().unwrap().state = SystemState::Stopped {
            why: StopWhy::Reviewer,
        }
    });
    settled(lab, 7).await;
    assert_eq!(
        loads_of(&l.log, RunSide::Main),
        0,
        "a stopped system is never loaded"
    );
    let record = env::load(&lab.shared, &pr(7)).cockpit_results[&item().key()]
        .compare
        .clone()
        .expect("a comparison");
    assert_eq!(
        record.outcome,
        CompareOutcome::Failed {
            message: stopped_text(RunSide::Main).into(),
            side: Some(RunSide::Main),
        }
    );
    assert_eq!(stopped_text(RunSide::Main), "The system of main stopped");
    let view = comparison(lab).await;
    assert_eq!(view.line, "No verdict: the system of main stopped");
    let cockpit = cockpit_of(cockpit(&lab.shared, &pr(7)).await);
    assert_eq!(
        cockpit.loads[0].status,
        "no verdict · the system of main stopped"
    );
}

#[tokio::test]
async fn a_pr_system_that_stops_mid_run_is_a_failure_of_this_pr() {
    let l = load_lab(stored(2, 1, 0, 2), false, Some(fast), Some(fast)).await;
    let lab = &l.lab;
    let out = run(lab, true).await;
    assert!(matches!(out, Outcome::Ok(Reply::CockpitStarted { .. })));
    // The pull request's system goes down while its first round runs.
    for _ in 0..200 {
        if loads_of(&l.log, RunSide::Pr) > 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    lab.shared.tests.with(&pr(7), |entry| {
        entry.system.as_mut().unwrap().state = SystemState::Stopped {
            why: StopWhy::Reviewer,
        }
    });
    settled(lab, 7).await;
    let view = comparison(lab).await;
    assert_eq!(
        view.outcome,
        CompareOutcome::Failed {
            message: stopped_text(RunSide::Pr).into(),
            side: Some(RunSide::Pr),
        }
    );
    assert_eq!(
        view.verdict,
        Verdict::Failed {
            side: Some(RunSide::Pr),
            message: stopped_text(RunSide::Pr).into(),
        },
        "never a verdict from rows that were not measured"
    );
    assert_eq!(view.line, "Failed: the system of this pull request stopped");
    let cockpit = cockpit_of(cockpit(&lab.shared, &pr(7)).await);
    assert_eq!(
        cockpit.loads[0].status,
        "failed · the system of this pull request stopped"
    );
}
