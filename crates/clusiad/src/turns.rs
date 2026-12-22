//! One `claude -p` process for one turn: its command line, its output, its deadline and its
//! end. The chat and the checks of a review run through here and differ only in the sink that
//! receives what the program says and in the session and places they use.

use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::process::{ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use clusia_core::PrRef;
use clusia_core::config::{Effort, Harness, HarnessKind};
use clusia_core::usage::TurnUsage;
use clusia_harness::{
    Agent, AgentEvent, BridgeSpec, ClaudeCode, ParseState, SessionArg, TurnSpec, parse_line,
};
use clusia_protocol::{AgentErrorKind, TurnOrigin};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::process::{Child, ChildStderr, Command};
use tokio::sync::{Notify, OwnedSemaphorePermit, Semaphore};

use crate::state::Shared;

/// How long a process gets to leave after SIGTERM before SIGKILL.
pub(crate) const KILL_GRACE: Duration = Duration::from_secs(2);
/// How much of the program's standard error is kept for the error line.
const STDERR_TAIL: usize = 2048;

/// Who asked for a running turn to end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Why {
    User,
    Shutdown,
    Ended,
    /// The pull request got a new head, so what the turn reads is out of date.
    Superseded,
}

impl Why {
    /// What the chat says about a turn that was stopped for this reason.
    pub(crate) fn message(self) -> &'static str {
        match self {
            Why::User => "Stopped by you",
            Why::Shutdown => "The daemon stopped while this turn was running",
            Why::Ended => "Stopped because the review ended",
            Why::Superseded => "Stopped because the pull request got new commits",
        }
    }
}

/// Asks a turn to stop, and says why.
pub(crate) struct Stop {
    notify: Notify,
    why: Mutex<Why>,
    fired: AtomicBool,
}

impl Stop {
    pub(crate) fn new() -> Arc<Self> {
        Arc::new(Self {
            notify: Notify::new(),
            why: Mutex::new(Why::User),
            fired: AtomicBool::new(false),
        })
    }

    pub(crate) fn fire(&self, why: Why) {
        *self.why.lock().unwrap_or_else(|p| p.into_inner()) = why;
        self.fired.store(true, Ordering::SeqCst);
        // Every turn that shares this stop hears it, not only the first one waiting.
        self.notify.notify_waiters();
    }

    pub(crate) fn why(&self) -> Why {
        *self.why.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Whether the turn was asked to stop, now or earlier.
    pub(crate) fn fired(&self) -> bool {
        self.fired.load(Ordering::SeqCst)
    }

    /// Resolves once the turn is asked to stop; a stop asked before resolves at once, so it is
    /// never lost, however many turns wait on it.
    pub(crate) async fn notified(&self) {
        let notified = self.notify.notified();
        // Taken before `fired` is read: a stop that comes after the read wakes this one.
        tokio::pin!(notified);
        notified.as_mut().enable();
        if self.fired() {
            return;
        }
        notified.await;
    }
}

/// Where the agent's command is: the program set in Config › Harness, else the daemon's own
/// override for the harness's kind, else the kind's command (`claude` or `codex`) on the
/// daemon's `PATH` or in the usual install folders. A name that is nowhere is returned as is,
/// so starting it fails with "not found". A custom command has no default and no lookup: its
/// path is the configured one, or empty when none is set.
pub(crate) fn program_path(shared: &Shared, harness: &Harness) -> PathBuf {
    let agent = Agent::from(harness.kind);
    if agent == Agent::Custom {
        return harness
            .program
            .as_deref()
            .map(str::trim)
            .map(PathBuf::from)
            .unwrap_or_default();
    }
    let configured = harness
        .program
        .as_deref()
        .map(str::trim)
        .filter(|p| !p.is_empty());
    let own = match agent {
        Agent::ClaudeCode => &shared.claude_program,
        Agent::Codex => &shared.codex_program,
        Agent::Custom => &None,
    };
    let name = match (configured, own) {
        (Some(program), _) => program,
        (None, Some(program)) => return program.clone(),
        (None, None) => agent.program(),
    };
    if name.contains('/') {
        return PathBuf::from(name);
    }
    let on_path = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect::<Vec<_>>())
        .unwrap_or_default();
    on_path
        .iter()
        .chain(&shared.harness_search_paths)
        .map(|dir| dir.join(name))
        .find(|candidate| candidate.is_file())
        .unwrap_or_else(|| PathBuf::from(name))
}

/// Reads what the program wrote to standard error, keeping only the end.
pub(crate) async fn read_tail(stderr: Option<ChildStderr>) -> String {
    let Some(mut stderr) = stderr else {
        return String::new();
    };
    let mut tail = Vec::new();
    let mut buffer = [0u8; 1024];
    loop {
        match stderr.read(&mut buffer).await {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                tail.extend_from_slice(&buffer[..n]);
                if tail.len() > STDERR_TAIL {
                    let extra = tail.len() - STDERR_TAIL;
                    tail.drain(..extra);
                }
            }
        }
    }
    String::from_utf8_lossy(&tail).into_owned()
}

/// What a program that wrote no result line said on standard error, as an error kind.
pub(crate) fn classify_stderr(text: &str) -> Option<AgentErrorKind> {
    let text = text.to_lowercase();
    if text.contains("not logged in") || text.contains("/login") || text.contains("invalid api key")
    {
        Some(AgentErrorKind::NotSignedIn)
    } else if text.contains("usage limit") || text.contains("rate limit") {
        Some(AgentErrorKind::UsageLimit)
    } else {
        None
    }
}

pub(crate) fn signal_group(pid: Option<u32>, signal: i32) {
    if let Some(pid) = pid {
        // SAFETY: `killpg` only sends a signal. The group is the one the child leads
        // (`process_group(0)` at spawn), so no other process is addressed.
        unsafe {
            libc::killpg(pid as i32, signal);
        }
    }
}

/// Whether the child has ended, without reaping it: until it is reaped its pid, and so the id
/// of the group it leads, cannot be reused, so the group can still be signalled safely.
pub(crate) fn has_exited(pid: u32) -> bool {
    loop {
        // SAFETY: `waitid` only writes into `info`, which is zeroed and owned here; `WNOWAIT`
        // leaves the child waitable for `Child::wait`.
        let (found, info) = unsafe {
            let mut info: libc::siginfo_t = std::mem::zeroed();
            let found = libc::waitid(
                libc::P_PID,
                pid as libc::id_t,
                &mut info,
                libc::WEXITED | libc::WNOHANG | libc::WNOWAIT,
            );
            (found, info)
        };
        if found == 0 {
            return info.si_signo == libc::SIGCHLD;
        }
        match std::io::Error::last_os_error().raw_os_error() {
            // A signal arrived during the call: it says nothing about the child, so ask again.
            Some(libc::EINTR) => continue,
            // No such child: it is already reaped, so there is nothing left to wait for.
            Some(libc::ECHILD) => return true,
            _ => return false,
        }
    }
}

/// Waits up to `limit` for the child to end, leaving it unreaped; whether it ended.
pub(crate) async fn exited_within(pid: u32, limit: Duration) -> bool {
    let give_up = Instant::now() + limit;
    loop {
        if has_exited(pid) {
            return true;
        }
        if Instant::now() >= give_up {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// SIGKILL to whatever is left of the child's group (tool processes it started that outlive
/// it), then reaps the child. Only called while the child is not yet reaped.
pub(crate) async fn sweep_and_reap(child: &mut Child, pid: Option<u32>) -> Option<ExitStatus> {
    signal_group(pid, libc::SIGKILL);
    child.wait().await.ok()
}

/// SIGTERM to the child's whole group, SIGKILL to the group once the child ended or after
/// `grace`, then reaps the child. The child is reaped last, so its group id is never reused
/// while it is signalled.
pub(crate) async fn terminate(child: &mut Child, grace: Duration) {
    let pid = child.id();
    signal_group(pid, libc::SIGTERM);
    if let Some(pid) = pid {
        exited_within(pid, grace).await;
    }
    sweep_and_reap(child, pid).await;
}

#[derive(Clone, Copy)]
enum Ending {
    Eof,
    Stopped,
    TimedOut,
}

/// A future that borrows its sink, so a sink can be used through `&mut dyn TurnSink`.
pub(crate) type Boxed<'a> = Pin<Box<dyn Future<Output = ()> + Send + 'a>>;

/// What a turn tells whoever runs it. Every call comes from the one task that runs the turn.
pub(crate) trait TurnSink: Send {
    /// No place was free: the turn waits for one. Called at most once.
    fn waiting(&mut self);
    /// The program started.
    fn started(&mut self);
    /// One event of the program's output.
    fn event<'a>(&'a mut self, event: AgentEvent) -> Boxed<'a>;
    /// The turn itself failed or was cut short (a bad setting, no program, a stop, a deadline);
    /// an error line of the program arrives through `event` instead.
    fn error(&mut self, kind: AgentErrorKind, message: String);
    /// Lets out whatever text the sink still holds back.
    fn release(&mut self);
    /// Writes down whatever the sink has not yet written.
    fn flush(&mut self);
    /// The program printed its result line.
    fn saw_final(&self) -> bool;
    /// An error was reported, by the program or by the turn.
    fn failed(&self) -> bool;
    /// What the harness said the turn spent. Only `run`'s own meter keeps it.
    fn usage(&mut self, _usage: TurnUsage) {}
}

/// Passes everything on to the sink of whoever runs the turn, and keeps for the usage meter
/// whether the program started and what the harness said it spent.
struct Metered<'a> {
    inner: &'a mut dyn TurnSink,
    started: bool,
    usage: Option<TurnUsage>,
}

impl TurnSink for Metered<'_> {
    fn waiting(&mut self) {
        self.inner.waiting();
    }
    fn started(&mut self) {
        self.started = true;
        self.inner.started();
    }
    fn event<'a>(&'a mut self, event: AgentEvent) -> Boxed<'a> {
        self.inner.event(event)
    }
    fn error(&mut self, kind: AgentErrorKind, message: String) {
        self.inner.error(kind, message);
    }
    fn release(&mut self) {
        self.inner.release();
    }
    fn flush(&mut self) {
        self.inner.flush();
    }
    fn saw_final(&self) -> bool {
        self.inner.saw_final()
    }
    fn failed(&self) -> bool {
        self.inner.failed()
    }
    fn usage(&mut self, usage: TurnUsage) {
        self.usage = Some(usage);
    }
}

/// Which session a turn runs in.
pub(crate) enum SessionSource {
    /// The review's chat: `--resume` its session, or `--session-id` for the first turn.
    Chat,
    /// A copy of the review's session that the chat never sees: `--resume <session>
    /// --fork-session --session-id <new id>`, or a session of its own when the review has none.
    /// Never recorded as the review's session.
    Fork,
    /// This session, whatever the review holds.
    #[allow(dead_code)]
    Given(SessionArg),
}

/// One turn to run.
pub(crate) struct TurnRun {
    pub pr: PrRef,
    /// The turn id, unique in the review: from `Sessions::next_turn`, or the chat's own.
    pub turn: u64,
    pub prompt: String,
    /// The prompt to use instead when a `Fork` finds no session to copy.
    pub fresh_prompt: Option<String>,
    pub session: SessionSource,
    /// Who the permission requests of this turn say asked. A turn that is not the chat is known
    /// to `Sessions` while its program runs, so the bridge's requests are accepted.
    pub origin: TurnOrigin,
    /// The places this turn waits for one of.
    pub places: Arc<Semaphore>,
    /// How long the program may run; the harness's turn limit when `None`.
    pub limit: Option<Duration>,
    pub stop: Arc<Stop>,
}

/// How a turn ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TurnEnd {
    /// The program printed its result and no error was reported.
    Done,
    /// An error was reported, or the program ended without a result.
    Failed,
    /// Stopped before it said its result.
    Stopped(Why),
    /// The program ran past the limit before it said its result.
    TimedOut,
}

/// Waits for one of `places`; `None` when stopped while waiting.
async fn wait_for_place(
    places: &Arc<Semaphore>,
    stop: &Stop,
    sink: &mut dyn TurnSink,
) -> Option<OwnedSemaphorePermit> {
    if let Ok(permit) = places.clone().try_acquire_owned() {
        return Some(permit);
    }
    sink.waiting();
    tokio::select! {
        permit = places.clone().acquire_owned() => permit.ok(),
        _ = stop.notified() => None,
    }
}

/// Runs one turn: waits for a place, starts the program, hands its output to `sink` and ends
/// it when it stops, when the limit passes or when asked. No process of the turn outlives this
/// call, and whatever permission it still asked for is cancelled. A turn whose program started
/// is written to the usage meter, with what its harness said it spent.
pub(crate) async fn run(shared: &Arc<Shared>, run: TurnRun, sink: &mut dyn TurnSink) -> TurnEnd {
    let TurnRun {
        pr,
        turn,
        prompt,
        fresh_prompt,
        session,
        origin,
        places,
        limit,
        stop,
    } = run;
    let Some(_place) = wait_for_place(&places, &stop, sink).await else {
        sink.error(
            AgentErrorKind::Interrupted,
            stop.why().message().to_string(),
        );
        return TurnEnd::Stopped(stop.why());
    };
    // A stop that came while the turn waited, or just as it got its place, starts nothing.
    if stop.fired() {
        sink.error(
            AgentErrorKind::Interrupted,
            stop.why().message().to_string(),
        );
        return TurnEnd::Stopped(stop.why());
    }
    if origin != TurnOrigin::Chat {
        shared.sessions.register_check(&pr, turn, origin);
    }
    let harness = harness_for(shared, &pr).await;
    let effort = harness.effort_for(origin);
    let mut metered = Metered {
        inner: sink,
        started: false,
        usage: None,
    };
    let end = execute(
        shared,
        &pr,
        turn,
        &harness,
        prompt,
        fresh_prompt,
        session,
        effort,
        limit,
        &stop,
        &mut metered,
    )
    .await;
    if metered.started {
        let usage = metered.usage.unwrap_or_default();
        crate::usage::record(shared, &pr, turn, origin, harness.kind, usage).await;
    }
    // Whatever the turn was still asking, it asks no more.
    crate::permissions::cancel_turn(shared, &pr, turn).await;
    if origin != TurnOrigin::Chat {
        shared.sessions.unregister_check(&pr, turn);
    }
    end
}

#[allow(clippy::too_many_arguments)]
async fn execute(
    shared: &Arc<Shared>,
    pr: &PrRef,
    turn: u64,
    harness: &Harness,
    prompt: String,
    fresh_prompt: Option<String>,
    session: SessionSource,
    effort: Option<Effort>,
    limit: Option<Duration>,
    stop: &Arc<Stop>,
    sink: &mut dyn TurnSink,
) -> TurnEnd {
    // Codex and a custom command run as they are: neither is given an effort.
    if harness.kind == HarnessKind::Custom {
        return execute_custom(
            shared,
            pr,
            turn,
            harness,
            prompt,
            fresh_prompt,
            session,
            limit,
            stop,
            sink,
        )
        .await;
    }
    if harness.kind == HarnessKind::Codex {
        return execute_codex(
            shared,
            pr,
            turn,
            prompt,
            fresh_prompt,
            session,
            limit,
            stop,
            sink,
        )
        .await;
    }
    let extra_args = match harness.extra_args_list() {
        Ok(args) => args,
        Err(message) => {
            sink.error(
                AgentErrorKind::Crashed,
                format!("Config › Harness: {message}"),
            );
            return TurnEnd::Failed;
        }
    };
    let agent = Agent::from(harness.kind);
    let cwd = shared.paths.worktree_for(pr);
    let Some(bridge_program) = shared
        .bridge_program
        .clone()
        .or_else(|| std::env::current_exe().ok())
    else {
        sink.error(
            AgentErrorKind::Crashed,
            "Clúsia cannot find its own program to ask you for permission".to_string(),
        );
        return TurnEnd::Failed;
    };
    // Claude Code gives up on a tool call after `MCP_TOOL_TIMEOUT`; the question to the
    // reviewer may take until our own deadline.
    let mut base_env: Vec<(std::ffi::OsString, std::ffi::OsString)> = std::env::vars_os().collect();
    base_env.retain(|(key, _)| key != "MCP_TOOL_TIMEOUT");
    base_env.push((
        "MCP_TOOL_TIMEOUT".into(),
        ((u64::from(harness.permission_timeout_secs) + 30) * 1000)
            .to_string()
            .into(),
    ));
    // Requests of this turn show, and are judged by, the sandbox its program runs with, even
    // when the setting changes before the turn ends.
    shared.sessions.set_turn_sandbox(pr, turn, harness.sandbox);
    let (session, prompt) = resolve_session(
        shared,
        pr,
        session,
        prompt,
        fresh_prompt,
        harness.kind,
        harness.program.as_deref(),
    );
    let spec = TurnSpec {
        program: program_path(shared, harness),
        prompt,
        cwd: cwd.clone(),
        session,
        use_cli_permissions: harness.use_cli_permissions,
        extra_args,
        effort,
        base_env,
        bridge: Some(BridgeSpec {
            program: bridge_program,
            socket: shared.paths.socket(),
            pr: pr.to_string(),
            turn,
        }),
        sandbox: harness.sandbox,
        // No rule goes on the command line: every request comes to the daemon, which decides
        // it with the review's rules.
        rules: Vec::new(),
    };
    let mut command = Command::from(ClaudeCode::command(&spec));
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .process_group(0);
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let kind = AgentErrorKind::NotInstalled;
            sink.error(kind, agent.message_for(kind));
            return TurnEnd::Failed;
        }
        Err(e) => {
            let kind = AgentErrorKind::Crashed;
            sink.error(kind, format!("{}: {e}", agent.message_for(kind)));
            return TurnEnd::Failed;
        }
    };
    sink.started();

    let stdout = child.stdout.take().expect("stdout is piped");
    let stderr = tokio::spawn(read_tail(child.stderr.take()));
    let mut stdout = BufReader::new(stdout);
    // Bytes, not text: a line that is not UTF-8 is converted lossily instead of ending the read.
    let mut line = Vec::new();
    let mut parse = ParseState::with_root(cwd);
    let limit = limit.unwrap_or_else(|| Duration::from_secs(u64::from(harness.turn_timeout_secs)));
    let deadline = tokio::time::sleep(limit);
    tokio::pin!(deadline);
    let started = Instant::now();
    let ending = loop {
        tokio::select! {
            read = stdout.read_until(b'\n', &mut line) => match read {
                Ok(n) if n > 0 => {
                    let text = String::from_utf8_lossy(&line);
                    for event in parse_line(text.trim_end_matches(['\n', '\r']), &mut parse) {
                        sink.event(event).await;
                    }
                    line.clear();
                }
                _ => break Ending::Eof,
            },
            _ = stop.notified() => break Ending::Stopped,
            _ = &mut deadline => break Ending::TimedOut,
        }
    };
    // The turn is over for the agent: nobody is left to hear an answer.
    crate::permissions::cancel_turn(shared, pr, turn).await;
    if let Some(usage) = parse.usage() {
        sink.usage(usage);
    }
    let tail = |task: tokio::task::JoinHandle<String>| async move {
        tokio::time::timeout(Duration::from_secs(1), task)
            .await
            .ok()
            .and_then(Result::ok)
            .unwrap_or_default()
    };
    // What the sink knew before the turn added its own ending: a turn that already said its
    // result keeps that ending, and so does one that already failed.
    let (said_result, had_failed) = (sink.saw_final(), sink.failed());
    match ending {
        Ending::Eof => {
            let pid = child.id();
            let status = match pid {
                Some(id) if !exited_within(id, KILL_GRACE).await => {
                    terminate(&mut child, KILL_GRACE).await;
                    None
                }
                _ => sweep_and_reap(&mut child, pid).await,
            };
            ended(agent, sink, status, &tail(stderr).await);
        }
        Ending::Stopped => {
            terminate(&mut child, KILL_GRACE).await;
            sink.release();
            if !said_result && !had_failed {
                sink.error(
                    AgentErrorKind::Interrupted,
                    stop.why().message().to_string(),
                );
            }
        }
        Ending::TimedOut if said_result || had_failed => {
            terminate(&mut child, KILL_GRACE).await;
            sink.release();
        }
        Ending::TimedOut => {
            terminate(&mut child, KILL_GRACE).await;
            sink.release();
            sink.error(
                AgentErrorKind::Interrupted,
                format!(
                    "The turn ran past its limit of {}s and was stopped",
                    limit.as_secs()
                ),
            );
        }
    }
    sink.flush();
    tracing::debug!(pr = %pr, turn, elapsed_ms = started.elapsed().as_millis() as u64, "agent turn ended");
    match (said_result, had_failed, ending) {
        (true, false, _) => TurnEnd::Done,
        (_, true, _) | (_, _, Ending::Eof) => TurnEnd::Failed,
        (_, _, Ending::Stopped) => TurnEnd::Stopped(stop.why()),
        (_, _, Ending::TimedOut) => TurnEnd::TimedOut,
    }
}

/// The harness a turn of `pr` runs with: the config's, except that the agent, the program, the
/// extra arguments and a custom command's name are the ones the review pinned when it opened, so
/// a change in Config › Harness applies to reviews opened afterwards. A review with nothing
/// pinned (a saved one that is not open) follows the config. The pin counts once the config
/// names another agent, or, for a custom command that was pinned with a program, another
/// program, arguments or name: while a built-in agent stays the same, an edit of its program or
/// arguments reaches the next turn as it always did.
pub(crate) async fn harness_for(shared: &Shared, pr: &PrRef) -> Harness {
    let mut harness = shared.config.read().await.harness.clone();
    if let Some(pinned) = shared.sessions.pinned(pr) {
        // A pin with no program is not a choice: a program set later is the one to run.
        let custom_changed = harness.kind == HarnessKind::Custom
            && pinned.program.is_some()
            && (pinned.program != harness.program
                || pinned.extra_args != harness.extra_args
                || pinned.custom_name != harness.custom_name);
        if pinned.kind != harness.kind || custom_changed {
            harness.kind = pinned.kind;
            harness.program = pinned.program;
            harness.extra_args = pinned.extra_args;
            harness.custom_name = pinned.custom_name;
        }
    }
    harness
}

/// The session `source` names, and the prompt to put to it: a fork of a review that has no
/// session of this kind to copy starts a session of its own, which has not read the review yet.
pub(crate) fn resolve_session(
    shared: &Shared,
    pr: &PrRef,
    source: SessionSource,
    prompt: String,
    fresh_prompt: Option<String>,
    kind: HarnessKind,
    program: Option<&str>,
) -> (SessionArg, String) {
    match source {
        SessionSource::Chat => (
            shared.sessions.session_for(shared, pr, kind, program),
            prompt,
        ),
        SessionSource::Fork => {
            let session = shared.sessions.fork_session(shared, pr, kind, program);
            let prompt = match (&session, fresh_prompt) {
                (SessionArg::New(_), Some(fresh)) => fresh,
                _ => prompt,
            };
            (session, prompt)
        }
        SessionSource::Given(session) => (session, prompt),
    }
}

/// Runs one turn on the user's own program. The chat resumes the session this program stored for
/// the review; a check or a revalidation starts a session of its own and gets the prompt that
/// does not rely on the chat's, so the chat's session is never reached.
#[allow(clippy::too_many_arguments)]
async fn execute_custom(
    shared: &Arc<Shared>,
    pr: &PrRef,
    turn: u64,
    harness: &Harness,
    prompt: String,
    fresh_prompt: Option<String>,
    session: SessionSource,
    limit: Option<Duration>,
    stop: &Arc<Stop>,
    sink: &mut dyn TurnSink,
) -> TurnEnd {
    let (session_id, prompt) = match session {
        SessionSource::Chat => (stored_custom_session(shared, pr, harness), prompt),
        SessionSource::Fork => (None, fresh_prompt.unwrap_or(prompt)),
        SessionSource::Given(SessionArg::Resume(id)) => (Some(id), prompt),
        SessionSource::Given(_) => (None, prompt),
    };
    crate::custom::run_turn(
        shared,
        pr,
        turn,
        harness,
        harness.display_name(),
        prompt,
        session_id,
        limit,
        stop,
        sink,
    )
    .await
}

/// The session the review's chat holds with this very program, if any.
fn stored_custom_session(shared: &Shared, pr: &PrRef, harness: &Harness) -> Option<String> {
    let review = crate::reviews::load_stored(shared, pr).ok().flatten()?;
    review
        .session_of(HarnessKind::Custom, harness.program.as_deref())
        .map(str::to_owned)
}

/// Runs one turn on `codex app-server`.
#[allow(clippy::too_many_arguments)]
async fn execute_codex(
    shared: &Arc<Shared>,
    pr: &PrRef,
    turn: u64,
    prompt: String,
    fresh_prompt: Option<String>,
    session: SessionSource,
    limit: Option<Duration>,
    stop: &Arc<Stop>,
    sink: &mut dyn TurnSink,
) -> TurnEnd {
    // Codex runs in its read-only sandbox, and asks only about what must leave it: accepting a
    // command runs it with the network and writes outside the worktree, so the request is shown
    // and judged as an unsandboxed one.
    shared.sessions.set_turn_sandbox(pr, turn, false);
    let (session, prompt) = resolve_session(
        shared,
        pr,
        session,
        prompt,
        fresh_prompt,
        HarnessKind::Codex,
        None,
    );
    crate::codex::run_turn(shared, pr, turn, session, prompt, limit, stop, sink).await
}

/// The program ended without a result line and without an error of its own: says what its
/// exit and its standard error tell.
fn ended(agent: Agent, sink: &mut dyn TurnSink, status: Option<ExitStatus>, stderr: &str) {
    sink.release();
    if sink.saw_final() || sink.failed() {
        return;
    }
    let kind = classify_stderr(stderr).unwrap_or(AgentErrorKind::Crashed);
    let said = stderr
        .lines()
        .rev()
        .map(str::trim)
        .find(|line| !line.is_empty());
    let mut message = agent.message_for(kind);
    match (said, status.and_then(|s| s.code())) {
        (Some(said), _) => message = format!("{message}: {said}"),
        (None, Some(0)) => message = format!("{} ended without an answer", agent.name()),
        (None, Some(code)) => message = format!("{message} (exit code {code})"),
        (None, None) => {}
    }
    sink.error(kind, message);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_stop_wakes_every_turn_that_waits_on_it_and_any_that_comes_later() {
        let stop = Stop::new();
        let waiters: Vec<_> = (0..4)
            .map(|_| {
                let stop = stop.clone();
                tokio::spawn(async move { stop.notified().await })
            })
            .collect();
        tokio::task::yield_now().await;
        stop.fire(Why::User);
        for waiter in waiters {
            tokio::time::timeout(Duration::from_secs(5), waiter)
                .await
                .expect("every waiter hears the stop")
                .unwrap();
        }
        tokio::time::timeout(Duration::from_secs(5), stop.notified())
            .await
            .expect("a stop asked before is not lost");
        tokio::time::timeout(Duration::from_secs(5), stop.notified())
            .await
            .expect("nor for a second late waiter");
    }
}
