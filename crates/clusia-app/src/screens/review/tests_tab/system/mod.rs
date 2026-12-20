//! The System sub-tab's model: the system view the daemon sent, the asks still owed, the logs
//! of each process as they stream, and the Send results. Everything the daemon sent comes from
//! the pull request, its agent or its running code: nothing in this module draws it, opens it or
//! acts on it.

pub mod endpoints;
pub mod frame;
pub mod logs;
pub mod network;
pub mod status;
pub mod views;

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::mem::discriminant;

use bevy::prelude::*;
use clusia_core::PrRef;
use clusia_core::printable::printable_lines;
use clusia_core::system::{
    ENDPOINTS_MAX, LOG_LINES_MAX, LogTail, SYSTEM_NOT_APPROVED, SendResult, SystemState, SystemView,
};
use clusia_core::tests::{RECIPE_CHANGED, RunnerKind, StepState, TestsPhase, TestsView};

use super::{SubTab, TabState, TestsModel, TestsModels, body, tab_state};
use crate::bridge::{Ask, Asks, Connection, Model, SystemAskKind, SystemTell};
use crate::nav::{MinuteTick, Nav};
use crate::review_state::{ReviewSection, ReviewTabs};
use crate::screens::review::ReviewSystems;

pub use views::*;

/// One line of a process's log; `n == 0` for a marker the window wrote ("… 3 lines skipped …").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogEntry {
    pub n: u64,
    pub text: String,
}

/// What the window holds of one process's log: at most `LOG_LINES_MAX` entries, the number of
/// the next line it expects, and whether the tail was read for this run.
#[derive(Debug, Clone, PartialEq)]
pub struct ProcessLog {
    pub entries: VecDeque<LogEntry>,
    pub next: u64,
    pub read: bool,
    /// A batch skipped lines it never sent: the tail is read again once.
    pub rereading: bool,
    /// The run generation a tail read was asked in, while it is in flight.
    pub asked: Option<u64>,
    /// The daemon refused the tail: it is asked again only once another process was shown.
    pub refused: bool,
    pub version: u64,
}

impl Default for ProcessLog {
    fn default() -> Self {
        Self {
            entries: VecDeque::new(),
            next: 1,
            read: false,
            rereading: false,
            asked: None,
            refused: false,
            version: 0,
        }
    }
}

impl ProcessLog {
    fn trim(&mut self) {
        while self.entries.len() > LOG_LINES_MAX {
            self.entries.pop_front();
        }
    }

    /// A batch of lines numbered from `first`: a new run starts over, skipped lines leave a
    /// marker, lines already held are dropped and a hole asks for the tail again.
    fn batch(&mut self, first: u64, lines: &[String], skipped: u32) {
        if first == 1 && self.next > 1 {
            self.entries.clear();
            self.next = 1;
            self.read = false;
        }
        if skipped > 0 {
            self.entries.push_back(LogEntry {
                n: 0,
                text: format!("… {skipped} lines skipped …"),
            });
        }
        if first > self.next + u64::from(skipped) {
            self.rereading = true;
        }
        for (i, line) in lines.iter().enumerate() {
            let n = first + i as u64;
            if n < self.next {
                continue;
            }
            self.entries.push_back(LogEntry {
                n,
                text: line.clone(),
            });
            self.next = n + 1;
        }
        self.trim();
        self.version += 1;
    }

    /// The tail read for this run, followed by the lines that came after it in batches.
    fn tail(&mut self, tail: &LogTail) {
        let end = tail.first + tail.lines.len() as u64;
        let later: Vec<LogEntry> = self.entries.drain(..).filter(|e| e.n >= end).collect();
        self.entries = tail
            .lines
            .iter()
            .enumerate()
            .map(|(i, text)| LogEntry {
                n: tail.first + i as u64,
                text: text.clone(),
            })
            .collect();
        let later_end = later.last().map_or(0, |e| e.n + 1);
        self.entries.extend(later);
        self.next = end.max(later_end).max(1);
        self.read = true;
        self.rereading = false;
        self.asked = None;
        self.trim();
        self.version += 1;
    }
}

/// What the System sub-tab's view depends on besides the system itself: the daemon tells no
/// system change when an approval, a setup step, the recipe or the runner moves it, so the
/// window asks for the system again when this differs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemKey {
    pub head: String,
    pub recipe_hash: Option<String>,
    pub ready: bool,
    pub blocked: Option<String>,
    pub system: Option<(bool, Option<String>, Vec<(String, StepState)>)>,
    pub runner: Option<RunnerKind>,
    pub generating: bool,
}

pub fn system_key(view: &TestsView) -> SystemKey {
    let plan = view.plan.as_ref();
    SystemKey {
        head: view.head.clone(),
        recipe_hash: plan.map(|p| p.recipe_hash.clone()),
        ready: plan.is_some_and(|p| p.ready),
        blocked: plan.and_then(|p| p.blocked.clone()),
        system: plan.and_then(|p| p.system.as_ref()).map(|s| {
            (
                s.approved,
                s.blocked.clone(),
                s.steps
                    .iter()
                    .map(|step| (step.id.clone(), step.state.clone()))
                    .collect(),
            )
        }),
        runner: view.env.as_ref().map(|e| e.runner),
        generating: matches!(view.phase, TestsPhase::Generating { .. }),
    }
}

pub struct SystemModel {
    pub view: Option<SystemView>,
    /// Whether the view was asked for and not lost with a connection.
    pub asked: bool,
    pub loaded: bool,
    /// The review head the view was last asked for.
    pub asked_head: Option<String>,
    pub asked_key: Option<SystemKey>,
    /// How many `Changed` tells were applied: a reply asked before one of them is older.
    pub changed_seq: u64,
    /// The view asks in flight, in the order they were sent, with `changed_seq` at sending.
    pub awaiting: VecDeque<(SystemAskKind, u64)>,
    /// The status card's ask in flight: Start, Stop, Restart or Network.
    pub pending: Option<SystemAskKind>,
    pub fixing: bool,
    pub writing_asked: bool,
    /// The endpoints whose Send is in flight.
    pub sending: BTreeSet<String>,
    /// The newest Send result of each endpoint, until the view holds one as new.
    pub sent: BTreeMap<String, SendResult>,
    pub selected_endpoint: Option<String>,
    pub headers_open: BTreeSet<String>,
    pub send_anyway: bool,
    /// Why the last Start, Restart or network change was refused, as printable lines.
    pub start_error: Option<String>,
    pub logs: BTreeMap<String, ProcessLog>,
    pub log_tab: Option<String>,
    pub follow: bool,
    /// The process of the failure whose log tab was selected for this run.
    pub failure_seen: Option<String>,
    /// The recipe hash an *Approve and start* waits to start with, once its setup is done.
    pub start_after_setup: Option<String>,
    /// The reviewer asked to allow the network: the confirmation is up.
    pub network_confirm: bool,
    /// A refusal said the recipe or its approval moved: the tests are read again.
    pub reask_tests: bool,
    /// Bumped by each new run, so a tail asked before it is dropped.
    pub run_gen: u64,
    /// Bumped by every change, so a region can tell its view may differ.
    pub version: u64,
}

fn is_view_ask(kind: SystemAskKind) -> bool {
    matches!(
        kind,
        SystemAskKind::Load
            | SystemAskKind::Start
            | SystemAskKind::Stop
            | SystemAskKind::Restart
            | SystemAskKind::Network
    )
}

fn is_card_ask(kind: SystemAskKind) -> bool {
    matches!(
        kind,
        SystemAskKind::Start
            | SystemAskKind::Stop
            | SystemAskKind::Restart
            | SystemAskKind::Network
    )
}

impl Default for SystemModel {
    /// A model that asked nothing yet; the logs follow.
    fn default() -> Self {
        Self {
            view: None,
            asked: false,
            loaded: false,
            asked_head: None,
            asked_key: None,
            changed_seq: 0,
            awaiting: VecDeque::new(),
            pending: None,
            fixing: false,
            writing_asked: false,
            sending: BTreeSet::new(),
            sent: BTreeMap::new(),
            selected_endpoint: None,
            headers_open: BTreeSet::new(),
            send_anyway: false,
            start_error: None,
            logs: BTreeMap::new(),
            log_tab: None,
            follow: true,
            failure_seen: None,
            start_after_setup: None,
            network_confirm: false,
            reask_tests: false,
            run_gen: 0,
            version: 0,
        }
    }
}

impl SystemModel {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn touch(&mut self) {
        self.version += 1;
    }

    /// Records the view ask and returns it.
    pub fn ask_load(&mut self, pr: &PrRef, head: &str, key: SystemKey) -> Ask {
        self.asked = true;
        self.asked_head = Some(head.to_string());
        self.asked_key = Some(key);
        self.sent_view_ask(SystemAskKind::Load);
        Ask::GetSystem(pr.clone())
    }

    /// Records an ask that went out, so its control stays off until the answer comes. A click
    /// of the status card takes back the refusal it showed, and a reviewer's Start or Stop
    /// takes back a start that waited for its setup.
    pub fn sent_view_ask(&mut self, kind: SystemAskKind) {
        if is_view_ask(kind) {
            self.awaiting.push_back((kind, self.changed_seq));
        }
        if is_card_ask(kind) {
            self.pending = Some(kind);
            self.start_error = None;
        }
        if matches!(kind, SystemAskKind::Start | SystemAskKind::Stop) {
            self.start_after_setup = None;
        }
        match kind {
            SystemAskKind::Write => self.writing_asked = true,
            SystemAskKind::Fix => self.fixing = true,
            _ => {}
        }
        self.touch();
    }

    /// Records that the Send of endpoint `id` went out.
    pub fn sent_send(&mut self, id: &str) {
        self.sending.insert(id.to_string());
        self.touch();
    }

    pub fn log_for(&self, process: &str) -> Option<&ProcessLog> {
        self.logs.get(process)
    }

    /// The process whose log the card shows: the chosen tab while the view lists it, else the
    /// first process.
    pub fn shown_process(&self) -> Option<&str> {
        let processes = &self.view.as_ref()?.processes;
        self.log_tab
            .as_deref()
            .filter(|tab| processes.iter().any(|p| p.id == *tab))
            .or_else(|| processes.first().map(|p| p.id.as_str()))
    }

    /// The shown process when its log was not read for this run and the system ran.
    pub fn logs_to_read(&self) -> Option<String> {
        let view = self.view.as_ref()?;
        if view.state == SystemState::NotStarted {
            return None;
        }
        let shown = self.shown_process()?;
        let read = self.logs.get(shown).is_some_and(|l| l.read);
        (!read).then(|| shown.to_string())
    }

    fn of_this_head(&self, view: &SystemView) -> bool {
        self.asked_head.as_deref().is_none_or(|h| h == view.head)
    }

    fn take_view(&mut self, view: &SystemView) {
        let old = self.view.as_ref().map(|v| v.state);
        let starting = |s: Option<SystemState>| matches!(s, Some(SystemState::Starting { .. }));
        if starting(Some(view.state)) && !starting(old) {
            self.logs.clear();
            self.run_gen += 1;
            self.failure_seen = None;
        }
        if old.is_some_and(|old| discriminant(&old) != discriminant(&view.state)) {
            self.send_anyway = false;
            self.start_error = None;
        }
        if let Some(process) = view.failure.as_ref().and_then(|f| f.process.as_ref())
            && self.failure_seen.as_ref() != Some(process)
        {
            self.log_tab = Some(process.clone());
            self.failure_seen = Some(process.clone());
        }
        let list = &view.endpoints.list;
        if let Some(id) = &self.selected_endpoint
            && !list.iter().any(|e| e.id == *id)
        {
            self.selected_endpoint = default_endpoint(view);
        }
        self.sent.retain(|id, result| {
            !list
                .iter()
                .any(|e| e.id == *id && e.last.as_ref().is_some_and(|last| last.at >= result.at))
        });
        self.view = Some(view.clone());
        self.loaded = true;
    }

    pub fn apply(&mut self, tell: &SystemTell) {
        match tell {
            SystemTell::Loaded { kind, view, .. } => {
                let (_, seq) = self
                    .awaiting
                    .pop_front()
                    .unwrap_or((SystemAskKind::Load, self.changed_seq));
                if self.pending == Some(*kind) {
                    self.pending = None;
                }
                if seq == self.changed_seq && self.of_this_head(view) {
                    self.take_view(view);
                    if matches!(
                        kind,
                        SystemAskKind::Start | SystemAskKind::Restart | SystemAskKind::Network
                    ) {
                        self.start_error = None;
                    }
                }
            }
            SystemTell::Changed { view, .. } => {
                if self.of_this_head(view) {
                    self.take_view(view);
                    self.changed_seq += 1;
                }
            }
            SystemTell::Logs {
                process,
                first,
                lines,
                skipped,
                ..
            } => {
                self.logs
                    .entry(process.clone())
                    .or_default()
                    .batch(*first, lines, *skipped);
            }
            SystemTell::Tail { tail, .. } => {
                let run = self.run_gen;
                if let Some(log) = self.logs.get_mut(&tail.process)
                    && log.asked == Some(run)
                {
                    log.tail(tail);
                }
            }
            SystemTell::Sent { result, .. } => {
                let id = result.endpoint.clone();
                self.sending.remove(&id);
                self.sent.insert(id.clone(), (**result).clone());
                while self.sent.len() > ENDPOINTS_MAX {
                    let oldest = self
                        .sent
                        .iter()
                        .min_by_key(|(_, r)| r.at)
                        .map(|(id, _)| id.clone());
                    match oldest {
                        Some(oldest) => self.sent.remove(&oldest),
                        None => break,
                    };
                }
                self.selected_endpoint = Some(id);
            }
            SystemTell::Acked { kind, .. } => self.landed(*kind),
            SystemTell::Refused {
                kind,
                target,
                message,
                ..
            } => {
                self.landed(*kind);
                if let Some(at) = self.awaiting.iter().position(|(k, _)| k == kind) {
                    self.awaiting.remove(at);
                }
                match kind {
                    SystemAskKind::Start | SystemAskKind::Restart | SystemAskKind::Network => {
                        self.start_error = Some(printable_lines(message));
                        self.start_after_setup = None;
                        if message == RECIPE_CHANGED || message == SYSTEM_NOT_APPROVED {
                            self.asked = false;
                            self.reask_tests = true;
                        }
                    }
                    SystemAskKind::Send => {
                        if let Some(id) = target {
                            self.sending.remove(id);
                        }
                    }
                    SystemAskKind::Logs => {
                        if let Some(log) = target.as_ref().and_then(|p| self.logs.get_mut(p)) {
                            log.asked = None;
                            log.rereading = false;
                            log.refused = true;
                        }
                    }
                    // A refused read is not asked again until the head, the key or the
                    // connection changes.
                    SystemAskKind::Load
                    | SystemAskKind::Stop
                    | SystemAskKind::Write
                    | SystemAskKind::Fix => {}
                }
            }
        }
        self.touch();
    }

    fn landed(&mut self, kind: SystemAskKind) {
        if self.pending == Some(kind) {
            self.pending = None;
        }
        match kind {
            SystemAskKind::Write => self.writing_asked = false,
            SystemAskKind::Fix => self.fixing = false,
            _ => {}
        }
    }
}

/// The endpoint selected when the reviewer chose none: the one sent last, else the first.
pub fn default_endpoint(view: &SystemView) -> Option<String> {
    let list = &view.endpoints.list;
    list.iter()
        .filter_map(|e| e.last.as_ref().map(|last| (last.at, e)))
        .max_by_key(|(at, _)| *at)
        .map(|(_, e)| e)
        .or_else(|| list.first())
        .map(|e| e.id.clone())
}

/// The systems of every open review.
#[derive(Resource, Default)]
pub struct SystemModels(pub HashMap<PrRef, SystemModel>);

impl SystemModels {
    pub fn apply(&mut self, tell: &SystemTell) {
        self.0.entry(tell.pr().clone()).or_default().apply(tell);
    }

    /// The answers still owed are lost with the connection: the view is asked again once it
    /// is back, never a write.
    pub fn lost(&mut self) {
        for model in self.0.values_mut() {
            model.asked = false;
            model.pending = None;
            model.awaiting.clear();
            model.sending.clear();
            model.fixing = false;
            model.writing_asked = false;
            model.network_confirm = false;
            model.reask_tests = false;
            model.start_after_setup = None;
            for log in model.logs.values_mut() {
                log.read = false;
                log.rereading = false;
                log.asked = None;
                log.refused = false;
            }
            model.touch();
        }
    }
}

/// Whether the Tests tab of this model shows its sub-tabs and the System one is chosen.
pub fn system_shown(model: &TestsModel) -> bool {
    model.sub == SubTab::System
        && model.view.as_ref().is_some_and(|view| {
            !matches!(
                tab_state(view, model.live.as_ref()),
                TabState::Empty
                    | TabState::Generating { .. }
                    | TabState::Failed { .. }
                    | TabState::Refused { .. }
            )
        })
}

/// Whether a region of the System sub-tab has anything to compare: one of the models it is
/// drawn from moved, or the minute turned (the uptime and the Send ages).
pub fn system_changed(
    models: Res<SystemModels>,
    tests: Res<TestsModels>,
    tabs: Res<ReviewTabs>,
    model: Res<Model>,
    tick: Res<MinuteTick>,
    fresh: Query<(), Added<frame::SystemBody>>,
    nav: Res<Nav>,
) -> bool {
    !fresh.is_empty()
        || nav.is_changed()
        || models.is_changed()
        || tests.is_changed()
        || tabs.is_changed()
        || model.is_changed()
        || tick.is_changed()
}

/// Asks for the system of each live review whose Tests tab shows the System sub-tab, or whose
/// view is held: the first time, after a new head, after a change of what the view depends on
/// (`system_key`), and after a connection came back. Then the log of the shown process, once
/// per run, and again after a hole in the batches. Only reads go out here. A review whose tab
/// closes forgets its system. Written around change detection and announced only when
/// something was written.
pub fn load_system(
    tabs: Res<ReviewTabs>,
    model: Res<Model>,
    mut tests: ResMut<TestsModels>,
    mut systems: ResMut<SystemModels>,
    mut asks: ResMut<Asks>,
) {
    let mut wrote = false;
    let mut wrote_tests = false;
    let models = systems.bypass_change_detection();
    let tests_in = tests.bypass_change_detection();
    let open = |pr: &PrRef| tabs.0.get(pr).is_some_and(|t| t.ready().is_some());
    if models.0.keys().any(|pr| !open(pr)) {
        models.0.retain(|pr, _| open(pr));
        wrote = true;
    }
    for (pr, m) in &mut models.0 {
        if m.reask_tests {
            m.reask_tests = false;
            wrote = true;
            if let Some(t) = tests_in.0.get_mut(pr) {
                t.asked = false;
                t.touch();
                wrote_tests = true;
            }
        }
    }
    if model.connection == Connection::Live {
        for (pr, tab) in &tabs.0 {
            let Some(ready) = tab.ready().filter(|r| r.cached_at.is_none()) else {
                continue;
            };
            let Some((t, tests_view)) =
                tests_in.0.get(pr).and_then(|t| Some((t, t.view.as_ref()?)))
            else {
                continue;
            };
            let on_tests = tab.ui.section == ReviewSection::Tests;
            let shown = on_tests && system_shown(t);
            // The cockpit's load tests read whether the system runs and what it serves.
            let wanted = shown || (on_tests && body::cockpit_open(Some(t)));
            let loaded = models.0.get(pr).is_some_and(|m| m.loaded);
            if !wanted && !loaded {
                continue;
            }
            let head = ready.view.review.head_sha.as_str();
            let key = system_key(tests_view);
            let m = models.0.entry(pr.clone()).or_default();
            if !m.asked
                || m.asked_head.as_deref() != Some(head)
                || m.asked_key.as_ref() != Some(&key)
            {
                asks.send(m.ask_load(pr, head, key));
                wrote = true;
            }
            if shown && m.loaded {
                wrote |= ask_logs(pr, m, &mut asks);
            }
        }
    }
    if wrote {
        systems.set_changed();
    }
    if wrote_tests {
        tests.set_changed();
    }
}

/// Asks the tail of the shown process when it was not read for this run, and of any process
/// whose batches left a hole; one read in flight per process.
fn ask_logs(pr: &PrRef, m: &mut SystemModel, asks: &mut Asks) -> bool {
    let shown = m.shown_process().map(str::to_string);
    for (id, log) in &mut m.logs {
        if log.refused && Some(id) != shown.as_ref() {
            log.refused = false;
        }
    }
    let mut want: Vec<String> = Vec::new();
    if let Some(process) = m.logs_to_read()
        && m.logs
            .get(&process)
            .is_none_or(|l| l.asked.is_none() && !l.refused)
    {
        want.push(process);
    }
    for (id, log) in &m.logs {
        if log.rereading && log.asked.is_none() && !want.contains(id) {
            want.push(id.clone());
        }
    }
    let run = m.run_gen;
    for process in &want {
        m.logs.entry(process.clone()).or_default().asked = Some(run);
        asks.send(Ask::GetSystemLogs {
            pr: pr.clone(),
            process: process.clone(),
            lines: LOG_LINES_MAX as u32,
        });
    }
    if !want.is_empty() {
        m.touch();
    }
    !want.is_empty()
}

/// Adds the systems' resource and the loader. The regions' fill systems join here, after the
/// Tests body that holds their nodes.
pub fn register(app: &mut App) {
    app.init_resource::<SystemModels>().add_systems(
        Update,
        (
            load_system.run_if(system_changed),
            frame::fill_frame.run_if(system_changed),
            status::fill_status.run_if(system_changed),
            status::fill_detail.run_if(system_changed),
            network::open_network_modal.run_if(system_changed),
            network::fill_network_modal.run_if(system_changed),
            network::cancel_network.run_if(network::network_modal_up),
            endpoints::fill_endpoints.run_if(system_changed),
            logs::frame_logs.run_if(system_changed),
            logs::fill_log_tabs.run_if(system_changed),
            logs::fill_log_pane.run_if(system_changed),
            logs::follow_scroll.run_if(system_changed),
        )
            .chain()
            .after(body::fill_tests)
            .after(ReviewSystems),
    );
}

#[cfg(test)]
mod tests;
