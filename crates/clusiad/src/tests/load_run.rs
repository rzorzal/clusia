//! Load runs: one load test sent by the built-in generator to this review's running system, the
//! pull request's alone or, for a comparison, the pull request's and main's in turn. Each side's
//! services are restarted first, each side is warmed up without counting, and the rounds
//! alternate so the idle side gets no traffic; each round's URL is guarded again right before
//! it starts, and the system container's memory and CPU are sampled while it runs.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use clusia_core::PrRef;
use clusia_core::cockpit::{
    CockpitActivity, CompareOutcome, CompareRecord, ItemKind, ItemRef, ItemSupport, RoundEnd,
    RoundResult, RunSide, Sample, SideRecord, valid_scenario_slug,
};
use clusia_core::cockpit::{CockpitScope, Series};
use clusia_core::load::{
    LOAD_NEEDS_MAIN, LOAD_NEEDS_SYSTEM, LOAD_REQUEST_SECS, LoadMode, StoredLoad, fill,
};
use clusia_core::system::{HEALTH_COMMAND_SECS, SendRequest, SystemState, send_request};
use clusia_core::tests::{RunnerKind, TestsPhase};
use clusia_protocol::{Event, Outcome, Reply, topics};
use clusia_testrun::container::COMPOSE_TIMEOUT;
use clusia_testrun::docker::Docker;
use clusia_testrun::exec::StopFlag;
use clusia_testrun::recipe::HealthSpec;
use clusia_testrun::sample::{Probe, sample};
use clusia_testrun::system::health_exec_args;

use super::compare::{SampleBatch, add_usage};
use super::env::{self, RecipeState};
use super::load_gen::{self, LoadPlan};
use super::system::slot;
use super::{Doing, scenarios, system_http};
use crate::reviews;
use crate::state::Shared;
use crate::sync::now_unix;

/// Time a run may spend past its rounds: the restarts, the health waits and slack.
const LOAD_SLACK: Duration = Duration::from_secs(60);

/// Why a comparison ended when a side's system left `Running`.
pub(super) fn stopped_text(side: RunSide) -> &'static str {
    match side {
        RunSide::Pr => "The system of this pull request stopped",
        RunSide::Main => "The system of main stopped",
    }
}

/// What one side's run needs of its system, read when the run is accepted.
struct SideSystem {
    side: RunSide,
    /// The commit the system runs: the pull request's head, or main's base.
    sha: String,
    host_port: u16,
    container: String,
    project: Option<String>,
    docker: Option<Docker>,
}

/// The side's system when it runs, with the host port `port` maps to.
fn running_side(shared: &Shared, pr: &PrRef, side: RunSide, port: &str) -> Option<SideSystem> {
    shared.tests.with(pr, |entry| {
        let run = slot(entry, side).filter(|run| run.state == SystemState::Running)?;
        let host_port = run.ports.iter().find(|p| p.name == port)?.host_port?;
        Some(SideSystem {
            side,
            sha: run.head.clone(),
            host_port,
            container: run.names.container.clone(),
            project: run.project.clone(),
            docker: run.docker.clone(),
        })
    })
}

fn still_running(shared: &Shared, pr: &PrRef, side: RunSide) -> bool {
    shared.tests.with(pr, |entry| {
        slot(entry, side).is_some_and(|run| run.state == SystemState::Running)
    })
}

/// A load run the request accepted.
struct LoadJob {
    item: ItemRef,
    load: StoredLoad,
    request: SendRequest,
    input_hash: String,
    health: Option<HealthSpec>,
    /// The pull request's side, then main's for a comparison.
    sides: Vec<SideSystem>,
}

/// `RunCockpit` for a load test: refused, in order, for an invalid id, no open review, an item
/// that changed since the reviewer saw it, the pull request's system not running, main's not
/// running for a comparison, and a busy review. Then the run goes on in the background.
pub(crate) async fn run_load(
    shared: &Arc<Shared>,
    pr: &PrRef,
    slug: &str,
    on_main: bool,
    seen: &str,
) -> Outcome {
    if !valid_scenario_slug(slug) {
        return reviews::bad_request("invalid load test id");
    }
    if let Err(out) = super::active(shared, pr) {
        return out;
    }
    let item = ItemRef {
        kind: ItemKind::Load,
        id: slug.to_string(),
    };
    let read = scenarios::read(shared, pr).await;
    if let Some(problem) = &read.shipped {
        return reviews::invalid_state(problem.clone());
    }
    let scope = CockpitScope::Item { item: item.clone() };
    if let Err(out) = scenarios::check_seen(&read.view, pr, &scope, seen) {
        return out;
    }
    let (Some(view), Some(found)) = (
        read.view.loads.iter().find(|l| l.slug == slug),
        read.loads.iter().find(|l| l.slug == slug),
    ) else {
        return reviews::invalid_state(format!("No load test {slug} in {pr}"));
    };
    match &view.support {
        ItemSupport::Ready => {}
        ItemSupport::NeedsApproval => {
            return reviews::invalid_state(clusia_core::cockpit::NOT_APPROVED);
        }
        ItemSupport::NoCommand { reason }
        | ItemSupport::Stale { reason }
        | ItemSupport::Unsupported { reason } => return reviews::invalid_state(reason.clone()),
    }
    let Some(load) = found.merged.clone() else {
        return reviews::invalid_state(format!("The load test {slug} cannot be read"));
    };
    let snap = env::snapshot(shared, pr).await;
    let (ports, health) = match &snap.recipe {
        RecipeState::Valid { recipe, .. } => match &recipe.system {
            Some(spec) => (spec.port_names(), spec.health.clone()),
            None => return reviews::invalid_state(LOAD_NEEDS_SYSTEM),
        },
        _ => return reviews::invalid_state(LOAD_NEEDS_SYSTEM),
    };
    let endpoint = match fill(&load, &found.values, &ports) {
        Ok(endpoint) => endpoint,
        Err(reason) => return reviews::invalid_state(reason),
    };
    let Some(pr_side) = running_side(shared, pr, RunSide::Pr, &endpoint.port) else {
        return reviews::invalid_state(LOAD_NEEDS_SYSTEM);
    };
    let mut sides = vec![pr_side];
    if on_main {
        let Some(main_side) = running_side(shared, pr, RunSide::Main, &endpoint.port) else {
            return reviews::invalid_state(LOAD_NEEDS_MAIN);
        };
        sides.push(main_side);
    }
    // The request is built once; each side's port goes in right before its round.
    let request = send_request(&endpoint, sides[0].host_port);
    let started = match super::begin(shared, pr, Doing::Load, TestsPhase::Waiting) {
        Ok(started) => started,
        Err(refused) => return refused.outcome(pr),
    };
    let (id, live, stop) = (started.id, started.live, started.stop);
    let run_id = format!("{}-{}", now_unix(), shared.tests.seq());
    let job = LoadJob {
        item: item.clone(),
        load,
        request,
        input_hash: found.input_hash.clone(),
        health,
        sides,
    };
    set_activity(
        shared,
        pr,
        id,
        CockpitActivity::Running {
            run: run_id.clone(),
            item,
            side: RunSide::Pr,
            round: 0,
            rounds: rounds_of(&job),
            done_items: 0,
            total_items: 1,
        },
    );
    scenarios::tell_cockpit(shared, pr).await;
    let task = run(shared.clone(), pr.clone(), id, stop, run_id.clone(), job);
    let (shared, pr) = (shared.clone(), pr.clone());
    tokio::spawn(async move {
        if tokio::spawn(task).await.is_err() {
            tracing::error!(pr = %pr, "a load run failed inside the daemon");
        }
        scenarios::end(&shared, &pr, id, None);
        drop(live);
        scenarios::tell_cockpit(&shared, &pr).await;
    });
    Outcome::Ok(Reply::CockpitStarted {
        run: run_id,
        skipped: Vec::new(),
    })
}

/// Measured rounds a side: one for a single run.
fn rounds_of(job: &LoadJob) -> u32 {
    if job.sides.len() > 1 {
        job.load.rounds.max(1)
    } else {
        1
    }
}

fn set_activity(shared: &Shared, pr: &PrRef, act: u64, activity: CockpitActivity) {
    shared.tests.with(pr, |entry| {
        if let Some(running) = entry.activity.as_mut().filter(|a| a.id == act) {
            running.cockpit = Some(activity);
        }
    });
}

/// The whole run's budget: every warm-up and round, and `LOAD_SLACK` with the health waits.
fn budget(job: &LoadJob) -> Duration {
    let sides = job.sides.len() as u64;
    let rounds = u64::from(rounds_of(job));
    let secs = sides * (u64::from(job.load.warmup_secs) + rounds * u64::from(job.load.secs));
    let health = job
        .health
        .as_ref()
        .map_or(0, |h| u64::from(h.timeout_secs()));
    Duration::from_secs(secs + sides * health) + LOAD_SLACK
}

/// What every round of one run shares.
struct Ctx<'a> {
    shared: &'a Arc<Shared>,
    pr: &'a PrRef,
    act: u64,
    stop: &'a Arc<StopFlag>,
    run_id: &'a str,
    job: &'a LoadJob,
    deadline: tokio::time::Instant,
    last_batch: Option<Instant>,
}

/// The run: fresh state, warm-ups, then the rounds; the results stored after every round and
/// at the end.
async fn run(
    shared: Arc<Shared>,
    pr: PrRef,
    act: u64,
    stop: Arc<StopFlag>,
    run_id: String,
    job: LoadJob,
) {
    let mut cx = Ctx {
        shared: &shared,
        pr: &pr,
        act,
        stop: &stop,
        run_id: &run_id,
        job: &job,
        deadline: tokio::time::Instant::now() + budget(&job),
        last_batch: None,
    };
    let record = |side: &SideSystem| SideRecord {
        side: side.side,
        sha: side.sha.clone(),
        input_hash: job.input_hash.clone(),
        runner: RunnerKind::Container,
        rounds: Vec::new(),
        series: Series::default(),
        errors: Vec::new(),
        stopped: false,
    };
    let mut records: Vec<SideRecord> = job.sides.iter().map(record).collect();
    let outcome = rounds(&mut cx, &mut records).await;
    let compare = records.len() > 1;
    if !compare && let CompareOutcome::Failed { message, .. } = &outcome {
        let round = error_round(&job.item, RunSide::Pr, 1, &records[0].sha, message);
        records[0].rounds.push(round.clone());
        publish_round(&cx, round);
    }
    store(&cx, &records, outcome).await;
}

/// Fresh state, warm-ups and rounds, in order; how the run ended.
async fn rounds(cx: &mut Ctx<'_>, records: &mut [SideRecord]) -> CompareOutcome {
    let job = cx.job;
    for side in &job.sides {
        if let Some(project) = &side.project
            && let Err(message) = fresh_state(cx, side, project).await
        {
            return message;
        }
    }
    let mut schedule: Vec<(usize, u32)> = Vec::new();
    if job.load.warmup_secs > 0 {
        schedule.extend((0..job.sides.len()).map(|at| (at, 0)));
    }
    for round in 1..=rounds_of(job) {
        schedule.extend((0..job.sides.len()).map(|at| (at, round)));
    }
    for (at, round) in schedule {
        if cx.stop.fired() {
            return CompareOutcome::Stopped;
        }
        if tokio::time::Instant::now() >= cx.deadline {
            return CompareOutcome::TimedOut;
        }
        let side = &job.sides[at];
        let Some((result, points)) = one_round(cx, side, round).await else {
            return CompareOutcome::Failed {
                message: stopped_text(side.side).into(),
                side: Some(side.side),
            };
        };
        if round == 0 {
            continue;
        }
        let stopped = result.end == RoundEnd::Stopped;
        let record = &mut records[at];
        record.rounds.push(result.clone());
        if result.end == RoundEnd::Finished {
            let mut series = Series::default();
            for point in points {
                series.push(point);
            }
            record.series = series;
            record.errors = result.errors.clone();
        }
        if stopped {
            record.stopped = true;
        }
        store(cx, records, CompareOutcome::Running).await;
        publish_round(cx, result);
        scenarios::tell_cockpit(cx.shared, cx.pr).await;
        if stopped {
            return CompareOutcome::Stopped;
        }
        // A side that went down while its round ran makes the round's numbers meaningless.
        if !still_running(cx.shared, cx.pr, side.side) {
            return CompareOutcome::Failed {
                message: stopped_text(side.side).into(),
                side: Some(side.side),
            };
        }
    }
    CompareOutcome::Done
}

fn publish_round(cx: &Ctx<'_>, result: RoundResult) {
    cx.shared.publish(
        topics::TESTS,
        Event::CockpitRound {
            pr: cx.pr.clone(),
            run: cx.run_id.to_string(),
            result: Box::new(result),
        },
    );
}

/// Writes the run's results: `single` for one side, `compare` for two, with `outcome`.
async fn store(cx: &Ctx<'_>, records: &[SideRecord], outcome: CompareOutcome) {
    let key = cx.job.item.key();
    let run = cx.run_id.to_string();
    let records = records.to_vec();
    env::update_record(cx.shared, cx.pr, |record| {
        let results = record.cockpit_results.entry(key).or_default();
        match records.as_slice() {
            [pr, main] => {
                results.compare = Some(CompareRecord {
                    run,
                    pr: pr.clone(),
                    main: main.clone(),
                    outcome,
                    at: now_unix(),
                });
            }
            [pr] if !pr.rounds.is_empty() => results.single = Some(pr.clone()),
            _ => {}
        }
    })
    .await;
}

/// A round that ended before any request, with `message` as why.
fn error_round(item: &ItemRef, side: RunSide, round: u32, sha: &str, message: &str) -> RoundResult {
    RoundResult {
        item: item.clone(),
        side,
        round,
        sha: sha.to_string(),
        passed: None,
        end: RoundEnd::Error,
        exit_code: None,
        metrics: BTreeMap::new(),
        outputs: BTreeMap::new(),
        errors: Vec::new(),
        message: Some(message.to_string()),
        tail: String::new(),
        took_ms: 0,
        at: now_unix(),
    }
}

/// The engine of `side`'s system: the one it was made on, or the one running now.
async fn docker_of(shared: &Shared, side: &SideSystem) -> Option<Docker> {
    match &side.docker {
        Some(docker) => Some(docker.clone()),
        None => env::docker_now(shared).await,
    }
}

/// Restarts `side`'s compose project and waits for its system to answer its health check
/// again, so each side starts from the same state. The app's own container keeps running.
async fn fresh_state(
    cx: &mut Ctx<'_>,
    side: &SideSystem,
    project: &str,
) -> Result<(), CompareOutcome> {
    let shared = cx.shared;
    let Some(docker) = docker_of(shared, side).await else {
        return Err(CompareOutcome::Failed {
            message: "No container engine found.".into(),
            side: None,
        });
    };
    let cmd = docker.command(["compose", "-p", project, "restart"]);
    let out = tokio::select! {
        out = shared.test_exec.output(&cmd, COMPOSE_TIMEOUT) => out,
        _ = cx.stop.notified() => return Err(CompareOutcome::Stopped),
    };
    let ok = matches!(&out, Ok(out) if out.code == Some(0) && !out.timed_out);
    if !ok {
        return Err(CompareOutcome::Failed {
            message: format!("The services of {} did not restart", side_name(side.side)),
            side: Some(side.side),
        });
    }
    let Some(health) = &cx.job.health else {
        return Ok(());
    };
    let deadline =
        tokio::time::Instant::now() + Duration::from_secs(u64::from(health.timeout_secs()));
    let every = shared.tests.health_every();
    loop {
        if cx.stop.fired() {
            return Err(CompareOutcome::Stopped);
        }
        if !still_running(shared, cx.pr, side.side) {
            return Err(CompareOutcome::Failed {
                message: stopped_text(side.side).into(),
                side: Some(side.side),
            });
        }
        if healthy(cx, side, health, &docker).await {
            return Ok(());
        }
        if tokio::time::Instant::now() >= deadline {
            return Err(CompareOutcome::Failed {
                message: format!(
                    "The system of {} did not answer its health check after its services restarted",
                    side_name(side.side)
                ),
                side: Some(side.side),
            });
        }
        tokio::select! {
            _ = tokio::time::sleep(every) => {}
            _ = cx.stop.notified() => {}
        }
    }
}

fn side_name(side: RunSide) -> &'static str {
    match side {
        RunSide::Pr => "this pull request",
        RunSide::Main => "main",
    }
}

/// One health check of `side`'s system.
async fn healthy(cx: &Ctx<'_>, side: &SideSystem, health: &HealthSpec, docker: &Docker) -> bool {
    match health {
        HealthSpec::Http { port, path, .. } => {
            let host = cx.shared.tests.with(cx.pr, |entry| {
                slot(entry, side.side)
                    .and_then(|run| run.ports.iter().find(|p| p.name == *port))
                    .and_then(|p| p.host_port)
            });
            match host {
                Some(host) => {
                    system_http::check(cx.shared, cx.pr, side.side, host, path)
                        .await
                        .0
                }
                None => false,
            }
        }
        HealthSpec::Command { command, .. } => {
            let names = cx.shared.tests.with(cx.pr, |entry| {
                slot(entry, side.side).map(|run| run.names.clone())
            });
            let Some(names) = names else {
                return false;
            };
            let cmd = docker.command(health_exec_args(&names, command));
            let limit = Duration::from_secs(HEALTH_COMMAND_SECS);
            matches!(
                cx.shared.test_exec.output(&cmd, limit).await,
                Ok(out) if out.code == Some(0) && !out.timed_out
            )
        }
    }
}

/// One round on one side: a warm-up (round 0, nothing kept) or a measured round. `None` when
/// the side's system is no longer up to be sent to.
async fn one_round(
    cx: &mut Ctx<'_>,
    side: &SideSystem,
    round: u32,
) -> Option<(RoundResult, Vec<Sample>)> {
    let (shared, pr, job) = (cx.shared, cx.pr, cx.job);
    // Asked again right before the round: a system stopped since is never loaded.
    if !still_running(shared, pr, side.side) {
        return None;
    }
    let url =
        system_http::guarded(shared, pr, side.side, side.host_port, &job.request.target).ok()?;
    set_activity(
        shared,
        pr,
        cx.act,
        CockpitActivity::Running {
            run: cx.run_id.to_string(),
            item: job.item.clone(),
            side: side.side,
            round,
            rounds: rounds_of(job),
            done_items: 0,
            total_items: 1,
        },
    );
    scenarios::tell_cockpit(shared, pr).await;
    let warmup = round == 0;
    let left = cx
        .deadline
        .saturating_duration_since(tokio::time::Instant::now());
    let window = Duration::from_secs(u64::from(if warmup {
        job.load.warmup_secs
    } else {
        job.load.secs
    }))
    .min(left);
    // A warm-up is all warm-up: nothing of it is counted.
    let (warm, measure) = if warmup {
        (window, Duration::ZERO)
    } else {
        (Duration::ZERO, window)
    };
    let mut request = job.request.clone();
    request.port = side.host_port;
    let mode: LoadMode = job.load.mode;
    let plan = LoadPlan::of(
        url,
        &request,
        job.load.connections,
        mode,
        warm,
        measure,
        Duration::from_secs(LOAD_REQUEST_SECS),
    );
    let mut batch = SampleBatch {
        shared,
        pr,
        run: cx.run_id,
        item: &job.item,
        side: side.side,
        round,
        pending: Vec::new(),
        last: cx.last_batch,
    };
    let mut points: Vec<Sample> = Vec::new();
    let docker = docker_of(shared, side).await;
    let sampler_stop = StopFlag::new();
    let began = Instant::now();
    let report = {
        let mut push = |point: Sample| {
            if !warmup {
                points.push(point.clone());
                batch.point(point);
            }
        };
        let generated = async {
            let report = load_gen::generate(plan, cx.stop).await;
            sampler_stop.fire();
            report
        };
        let sampled = async {
            if let Some(docker) = docker {
                let probe = Probe::Container {
                    docker,
                    name: side.container.clone(),
                };
                sample(shared.test_exec.as_ref(), probe, &sampler_stop, &mut push).await;
            }
        };
        let (report, ()) = tokio::join!(generated, sampled);
        report
    };
    batch.send();
    cx.last_batch = batch.last;
    let mut result = RoundResult {
        item: job.item.clone(),
        side: side.side,
        round,
        sha: side.sha.clone(),
        passed: None,
        end: if report.stopped {
            RoundEnd::Stopped
        } else {
            RoundEnd::Finished
        },
        exit_code: None,
        metrics: BTreeMap::new(),
        outputs: BTreeMap::new(),
        errors: report.errors(),
        message: None,
        tail: String::new(),
        took_ms: u64::try_from(began.elapsed().as_millis()).unwrap_or(u64::MAX),
        at: now_unix(),
    };
    if result.end == RoundEnd::Finished {
        result.metrics = report.metrics();
        add_usage(&mut result.metrics, &points, None);
    }
    Some((result, points))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stopped_side_says_which() {
        assert_eq!(
            stopped_text(RunSide::Pr),
            "The system of this pull request stopped"
        );
        assert_eq!(stopped_text(RunSide::Main), "The system of main stopped");
    }
}
