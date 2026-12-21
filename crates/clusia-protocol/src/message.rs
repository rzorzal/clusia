//! Every message that crosses the socket.

use clusia_calls::{CallGraph, StaticStep};
pub use clusia_core::OpenTarget;
use clusia_core::cockpit::{
    BenchAsk, BenchInput, CockpitScope, CockpitView, CopilotAsk, ItemRef, RoundResult, RunSide,
    Sample, ScenarioAsk, ScenarioInput, ScenarioScript,
};
use clusia_core::diagram::{DiagramVersion, DiagramVersionInfo, EntryState};
use clusia_core::functions::{
    CaseInput, CaseResult, CaseScope, CasesAsk, DriverCode, FunctionsView,
};
use clusia_core::load::{LoadAsk, LoadInput};
use clusia_core::look::LookFirst;
use clusia_core::revalidation::Revalidation;
use clusia_core::story::{StoryVersion, StoryVersionState};
use clusia_core::system::{LogTail, SendResult, SystemView};
use clusia_core::tests::{
    Approve, DiskReport, KnownTest, StepState, TestCaseResult, TestEngineInfo, TestRun, TestScope,
    TestsView,
};
use clusia_core::{
    ActivitySummary, CheckKind, CheckResult, ChecksSummary, Config, DraftItem, DraftKind,
    EventKind, FileDiff, Finding, HiddenComments, LocalBranches, LocalReview, MediaKind, OpenTabs,
    Pass, PrConversation, PrDetail, PrFilter, PrRef, PrSummary, Profile, Review, ReviewState, Role,
    Side, ThreadRef, Verdict,
};
use serde::{Deserialize, Serialize};

/// Topics a client can subscribe to.
pub mod topics {
    pub const CONFIG: &str = "config";
    pub const PRS: &str = "prs";
    pub const SYNC: &str = "sync";
    pub const REVIEWS: &str = "reviews";
    /// Window requests from other launches (`OpenWindow`).
    pub const WINDOW: &str = "window";
    /// What the tray shows and posts: `Notify` and `InboxChanged`.
    pub const TRAY: &str = "tray";
    /// The review agent's chat: every `Agent*` event and `SessionState`.
    pub const AGENT: &str = "agent";
    /// The test setup, the test runs, the function cases and the QA cockpit: every `Test*`,
    /// `FunctionsChanged`, `CaseDone`, `CockpitChanged`, `CockpitSamples`, `CockpitRound`,
    /// `SystemChanged` and `SystemLogs` event.
    pub const TESTS: &str = "tests";
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientMessage {
    /// Must be the first message on every connection.
    Hello {
        protocol: u32,
        client: String,
        version: String,
    },
    Request {
        id: u64,
        cmd: Command,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
#[allow(clippy::large_enum_variant)] // PrDetail is large; boxing would change the pinned test API
pub enum ServerMessage {
    Welcome {
        protocol: u32,
        daemon: String,
    },
    /// Sent instead of `Welcome` when protocol versions differ; the daemon then closes the connection.
    Incompatible {
        daemon_protocol: u32,
        message: String,
    },
    Response {
        id: u64,
        result: Outcome,
    },
    Event {
        topic: String,
        event: Event,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Command {
    DaemonStatus,
    Shutdown,
    GetConfig,
    GetConfigValue {
        key: String,
    },
    SetConfigValue {
        key: String,
        value: String,
    },
    Subscribe {
        topics: Vec<String>,
    },
    /// Cached list; refreshed by the background sync or `SyncNow`.
    ListPrs {
        filter: PrFilter,
    },
    /// Live fetch of one pull request.
    GetPr {
        pr: PrRef,
    },
    /// Sync with GitHub now and return the resulting status.
    SyncNow,
    GetSyncStatus,
    /// Stop background syncing until `ResumeSync` (not persisted across daemon restarts).
    PauseSync,
    ResumeSync,
    AuthStatus,
    /// Store a personal access token in the Keychain for the configured host.
    SetToken {
        token: Secret,
    },
    ClearToken,
    /// Fetch the PR head and create/update its worktree.
    PrepareWorktree {
        pr: PrRef,
    },
    /// Name a local branch for review: `branch` of the repository at `path`, compared with
    /// `base` (the repository's default branch when `None`). Answers `Reply::Local` with the
    /// `_local/<repo>#<n>` it is reviewed as; `OpenReview` opens it. Nothing reaches GitHub.
    AddLocalReview {
        path: String,
        branch: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        base: Option<String>,
    },
    /// The local branches of the repository at `path` (absolute), for picking one to review:
    /// where each is checked out and how far it is from the default branch. Answers
    /// `Reply::Branches`; `bad_request` when the path is not in a git repository.
    ListLocalBranches {
        path: String,
    },
    /// Refresh everything from GitHub, prepare the worktree, and create or reopen the review.
    OpenReview {
        pr: PrRef,
    },
    /// The stored review file, without network.
    GetReview {
        pr: PrRef,
    },
    /// The review as the last successful open saw it, without network ("Open from cache").
    GetCachedReview {
        pr: PrRef,
    },
    /// Leave: saved if the draft has content, otherwise forgotten.
    CloseReview {
        pr: PrRef,
    },
    DiscardReview {
        pr: PrRef,
    },
    /// The window starts: its saved tabs (`Reply::OpenTabs`). A tab not looked at for
    /// `TAB_IDLE_DAYS`, with nothing in its draft, is closed first like `CloseReview`.
    RestoreTabs,
    /// The window's tabs now, so they come back with it. The daemon keeps when each was seen.
    SetOpenTabs {
        tabs: OpenTabs,
    },
    GetDiff {
        pr: PrRef,
    },
    GetConversation {
        pr: PrRef,
    },
    AddDraftItem {
        pr: PrRef,
        kind: DraftKind,
        anchor: Option<AnchorInput>,
        body: String,
        /// The review thread a `reply` or `resolve` points at.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        thread: Option<ThreadRef>,
    },
    UpdateDraftItem {
        pr: PrRef,
        id: String,
        body: String,
    },
    RemoveDraftItem {
        pr: PrRef,
        id: String,
    },
    Publish {
        pr: PrRef,
        verdict: Verdict,
        summary: String,
    },
    GetWhatsNew {
        pr: PrRef,
    },
    MarkSeen {
        pr: PrRef,
    },
    ListReviews,
    GetActivity,
    /// Ask an open window to show `target`; replies `Delivered(n)` with the number of windows
    /// that heard it (0: none is listening).
    OpenWindow {
        target: WindowTarget,
    },
    /// Open `path` at `line` in the configured editor. Only files inside the Clúsia home.
    OpenInEditor {
        path: String,
        #[serde(default)]
        line: Option<u32>,
    },
    /// Download an image or GIF into the media cache and answer with its local file.
    FetchMedia {
        url: String,
    },
    /// The public profile of a GitHub user, for the hover card.
    GetProfile {
        login: String,
    },
    /// Giphy search (`query` empty: trending), 24 results from `offset`.
    SearchGifs {
        query: String,
        offset: u32,
    },
    /// Store the Giphy API key in the Keychain.
    SetGiphyKey {
        key: Secret,
    },
    ClearGiphyKey,
    /// Whether a Giphy key is stored (the key itself never leaves the daemon).
    GiphyKeyStatus,
    /// What the first-run screen needs: the GitHub login, repository folders and agent CLIs.
    FirstRunStatus,
    /// The tray's report of what macOS lets Clúsia do; sent on start and whenever it changes.
    NotificationPermission {
        status: PermissionStatus,
    },
    /// Send a notification through the whole path, regardless of the event settings. The
    /// reply is `Value` with the banner's id, which the tray's `NotificationOutcome` names.
    TestNotification,
    /// The tray's report of one banner: posted by macOS, or refused and why.
    NotificationOutcome {
        report: DeliveryReport,
    },
    /// Where notifications stand: the permission, the settings that silence them and what
    /// happened to the last ones.
    GetNotificationState,
    /// Turn the login item on or off (rewrites its `RunAtLoad`).
    SetStartAtLogin {
        on: bool,
    },
    /// The notification inbox, newest first.
    GetInbox,
    /// Mark inbox rows seen; no ids marks them all.
    MarkInboxSeen {
        ids: Vec<String>,
    },
    /// A message to the review's agent. It runs now, waits behind the running turn, or is
    /// refused with `ErrorCode::Busy` when one is already waiting.
    AgentSend {
        pr: PrRef,
        text: String,
    },
    /// Stop the review's running turn and drop the one waiting behind it.
    AgentCancel {
        pr: PrRef,
    },
    /// Turn a suggestion into a draft item, with `body` instead of the agent's text when set.
    AcceptSuggestion {
        pr: PrRef,
        id: String,
        #[serde(default)]
        body: Option<String>,
    },
    /// Never show this suggestion again.
    DismissSuggestion {
        pr: PrRef,
        id: String,
    },
    /// Everything the agent chat of this review said, oldest first.
    GetAgentLog {
        pr: PrRef,
    },
    /// Ask the configured agent program for its version.
    HarnessProbe,
    /// The agent wants to use a tool it is not already allowed to use. Sent only by
    /// `clusiad permission-bridge`; answered with `Reply::PermissionDecision`.
    PermissionAsk {
        pr: PrRef,
        turn: u64,
        tool: String,
        input: serde_json::Value,
    },
    /// The reviewer's answer to a `PermissionRequested`. The first answer wins; a later one is
    /// refused with `ErrorCode::NotFound`.
    PermissionAnswer {
        id: String,
        answer: PermissionAnswerKind,
    },
    /// Stop allowing what a rule of this review allowed (`Bash(cargo test:*)`).
    RevokeRule {
        pr: PrRef,
        rule: String,
    },
    /// The rules this review's reviewer allowed so far.
    GetRules {
        pr: PrRef,
    },
    /// The requests of this review that still wait for an answer, for a window that was not
    /// listening when they were made.
    GetPermissions {
        pr: PrRef,
    },
    /// This connection shows the review (`held`) or stopped showing it. While some connection
    /// holds a review, its permission requests and finished turns are not sent to the tray: the
    /// window shows them. A connection lets go of everything it held when it ends.
    HoldReview {
        pr: PrRef,
        held: bool,
    },
    /// Run the security check or the audit of this review now, or again.
    RunCheck {
        pr: PrRef,
        kind: CheckKind,
    },
    /// Stop that check if it runs or waits.
    StopCheck {
        pr: PrRef,
        kind: CheckKind,
    },
    /// The results and the state of both checks of this review.
    GetChecks {
        pr: PrRef,
    },
    /// What the tests of this review know (`Reply::Tests`). Any pull request answers.
    GetTests {
        pr: PrRef,
    },
    /// Probe the machine and ask the agent for a recipe, or ask again for a new one.
    GenerateTests {
        pr: PrRef,
    },
    /// Approve setup steps and run them. `recipe_hash` is the hash of the recipe whose plan the
    /// reviewer saw; an approval of another recipe is refused.
    PrepareTests {
        pr: PrRef,
        recipe_hash: String,
        approve: Approve,
    },
    /// Run tests (`Reply::TestRunStarted`).
    RunTests {
        pr: PrRef,
        scope: TestScope,
    },
    /// Stop the setup, run or list that runs or waits for this review.
    StopTests {
        pr: PrRef,
    },
    /// The tests the recipe's `list` command names (`Reply::TestList`).
    ListTests {
        pr: PrRef,
    },
    /// Write the recipe the agent proposed over the reviewer's file (`Reply::Tests`). It is
    /// refused when the proposal waiting now is not the one with `recipe_hash`.
    AcceptRecipe {
        pr: PrRef,
        recipe_hash: String,
    },
    /// What the test runs keep on this machine (`Reply::TestDisk`).
    GetTestDisk,
    /// Remove what the test runs keep of `repo` (`owner/repo`), or of every repository
    /// (`Reply::TestDisk`).
    CleanUpTests {
        repo: Option<String>,
    },
    /// The engine, the sandbox and the cores the tests would run with now (`Reply::TestEngine`).
    /// With `pr` naming an open review, that review's stored environment is read again and its
    /// view told on topic `tests`. Spends no agent turn.
    CheckTestEngine {
        pr: Option<PrRef>,
    },
    /// The pull request's changed functions with their cases and results
    /// (`Reply::ChangedFunctions`). Any pull request answers.
    GetFunctions {
        pr: PrRef,
    },
    /// Save the reviewer's values of one case, or add a case when `case.id` is none
    /// (`Reply::ChangedFunctions`).
    SaveCase {
        pr: PrRef,
        function: String,
        case: CaseInput,
    },
    /// Drop the reviewer's edits of one of the agent's cases (`Reply::ChangedFunctions`).
    ResetCase {
        pr: PrRef,
        function: String,
        case: String,
    },
    /// Delete one of the reviewer's cases (`Reply::ChangedFunctions`).
    RemoveCase {
        pr: PrRef,
        function: String,
        case: String,
    },
    /// Ask the agent for cases, more cases or new values of one case, in the background.
    WriteCases {
        pr: PrRef,
        function: String,
        ask: CasesAsk,
    },
    /// Run cases (`Reply::CasesStarted`). `seen` is the hash of the function, or of the whole
    /// view for `All`, that the reviewer saw; another one is refused.
    RunCases {
        pr: PrRef,
        scope: CaseScope,
        seen: String,
    },
    /// The driver of one function (`Reply::Driver`).
    GetDriver {
        pr: PrRef,
        function: String,
    },
    /// The QA cockpit of a pull request (`Reply::Cockpit`).
    GetCockpit {
        pr: PrRef,
    },
    /// The system of a pull request, or of main with `side: Main` (`Reply::System`).
    GetSystem {
        pr: PrRef,
        #[serde(default)]
        side: RunSide,
    },
    /// Starts the system of the review, which must be approved for `recipe_hash`
    /// (`Reply::System`). `keep` leaves it running when the app quits.
    StartSystem {
        pr: PrRef,
        #[serde(default)]
        side: RunSide,
        recipe_hash: String,
        keep: bool,
    },
    /// Stops the system (`Reply::System`).
    StopSystem {
        pr: PrRef,
        #[serde(default)]
        side: RunSide,
    },
    /// Stops the system and starts it again (`Reply::System`).
    RestartSystem {
        pr: PrRef,
        #[serde(default)]
        side: RunSide,
        recipe_hash: String,
    },
    /// Allows or refuses the system outbound network for this review, restarting a live system
    /// (`Reply::System`).
    SetSystemNetwork {
        pr: PrRef,
        allowed: bool,
        recipe_hash: String,
    },
    /// The last `lines` lines of one process's log (`Reply::SystemLogs`).
    GetSystemLogs {
        pr: PrRef,
        #[serde(default)]
        side: RunSide,
        process: String,
        lines: u32,
    },
    /// Asks the agent to read the endpoints the pull request changes, in the background
    /// (`Reply::Ack`).
    WriteEndpoints {
        pr: PrRef,
    },
    /// Asks the agent to fix a system that failed to start or is unhealthy, in the background
    /// (`Reply::Ack`).
    FixSystem {
        pr: PrRef,
    },
    /// Sends one endpoint to the running system (`Reply::Sent`).
    SendEndpoint {
        pr: PrRef,
        #[serde(default)]
        side: RunSide,
        endpoint: String,
    },
    /// Saves the reviewer's overlay of one scenario (`Reply::Cockpit`).
    SaveScenario {
        pr: PrRef,
        scenario: String,
        input: ScenarioInput,
    },
    /// Drops the reviewer's edits of one scenario (`Reply::Cockpit`).
    ResetScenario {
        pr: PrRef,
        scenario: String,
    },
    /// Removes one scenario, its approval and its results (`Reply::Cockpit`).
    RemoveScenario {
        pr: PrRef,
        scenario: String,
    },
    /// Approves the command and script of one scenario. `hash` is the approval hash the reviewer
    /// read; another one is refused (`Reply::Cockpit`).
    ApproveScenario {
        pr: PrRef,
        scenario: String,
        hash: String,
    },
    /// The script files and the approval hash of one scenario (`Reply::ScenarioScript`).
    GetScenarioScript {
        pr: PrRef,
        scenario: String,
    },
    /// Asks the agent for scenarios, in the background (`Reply::Ack`).
    WriteScenarios {
        pr: PrRef,
        ask: ScenarioAsk,
    },
    /// Saves the reviewer's overlay of one benchmark (`Reply::Cockpit`).
    SaveBench {
        pr: PrRef,
        function: String,
        input: BenchInput,
    },
    /// Drops the reviewer's edits of one benchmark (`Reply::Cockpit`).
    ResetBench {
        pr: PrRef,
        function: String,
    },
    /// Asks the agent for the benchmark of one function, in the background (`Reply::Ack`).
    WriteBench {
        pr: PrRef,
        function: String,
        ask: BenchAsk,
    },
    /// Saves the reviewer's overlay of one load test (`Reply::Cockpit`).
    SaveLoad {
        pr: PrRef,
        load: String,
        input: LoadInput,
    },
    /// Drops the reviewer's edits of one load test (`Reply::Cockpit`).
    ResetLoad {
        pr: PrRef,
        load: String,
    },
    /// Removes one load test and its results (`Reply::Cockpit`).
    RemoveLoad {
        pr: PrRef,
        load: String,
    },
    /// Asks the agent for load tests of the changed endpoints, in the background (`Reply::Ack`).
    WriteLoads {
        pr: PrRef,
        ask: LoadAsk,
    },
    /// Creates main's worktree at the pull request's base (`Reply::Ack`).
    OpenMain {
        pr: PrRef,
    },
    /// Approves main's setup plan and runs it. `main_hash` is the hash of the plan the reviewer
    /// saw (`Reply::Ack`).
    PrepareMain {
        pr: PrRef,
        main_hash: String,
        approve: Approve,
    },
    /// Runs scenarios or one item, on the pull request alone or against main
    /// (`Reply::CockpitStarted`). `seen` is `CockpitView.hash` for `Scenarios`, or the item's
    /// `hash`; another one is refused.
    RunCockpit {
        pr: PrRef,
        scope: CockpitScope,
        on_main: bool,
        seen: String,
    },
    /// Asks the QA copilot, in the background (`Reply::Ack`).
    AskCopilot {
        pr: PrRef,
        item: Option<ItemRef>,
        ask: CopilotAsk,
    },
    /// *Look here first* for an opened review (`Reply::LookFirst`): its changes ranked by
    /// risk with their reasons, what is safe to skim and a reading time. No agent turn. With
    /// `wait`, the answer waits a few seconds for the call graph to count callers.
    GetLookFirst {
        pr: PrRef,
        #[serde(default)]
        wait: bool,
    },
    /// The comments hidden in this pull request (`Reply::HiddenComments`).
    GetHiddenComments {
        pr: PrRef,
    },
    /// Hides the comment or thread `key` (see `clusia_core::hidden`), which holds `posts`
    /// posts now, or shows it again when `posts` is `None`. Answers like `GetHiddenComments`.
    /// The set stays on this machine; nothing goes to GitHub.
    SetCommentHidden {
        pr: PrRef,
        key: String,
        #[serde(default)]
        posts: Option<u32>,
    },
    /// Shows every comment in `keys` again at once. Answers like `GetHiddenComments`.
    ShowComments {
        pr: PrRef,
        keys: Vec<String>,
    },
    /// Turn a finding into a draft item, with `body` instead of the proposed comment when set.
    AcceptFinding {
        pr: PrRef,
        id: String,
        #[serde(default)]
        body: Option<String>,
    },
    /// Never show this finding again for this review.
    DismissFinding {
        pr: PrRef,
        id: String,
    },
    /// Revalidate the draft of this review now. A review with no round has no new commits to
    /// check, so it answers `InvalidState`.
    Revalidate {
        pr: PrRef,
    },
    /// Stop the revalidation if it runs or waits.
    StopRevalidation {
        pr: PrRef,
    },
    /// The revalidation round of this review, if it has one.
    GetRevalidation {
        pr: PrRef,
    },
    /// Plan the diagrams of this review and draw them, one agent turn each. It answers
    /// `InvalidState` while the review's diagrams are being drawn.
    DrawDiagrams {
        pr: PrRef,
    },
    /// Draw one diagram of the latest version again: a retry of one that failed or was not drawn,
    /// or a redraw of one that is ready.
    DrawDiagram {
        pr: PrRef,
        key: String,
    },
    /// Stop planning or drawing; what was not drawn yet is marked as such.
    StopDiagrams {
        pr: PrRef,
    },
    /// Every version of the review's diagrams, without their drawings, and the latest in full.
    GetDiagrams {
        pr: PrRef,
    },
    /// One version of the review's diagrams in full.
    GetDiagramVersion {
        pr: PrRef,
        number: u32,
    },
    /// The code box `node` of diagram `key` in version `number` points at, a few lines around it.
    ReadDiagramCode {
        pr: PrRef,
        number: u32,
        key: String,
        node: String,
    },
    /// Comment on box `node` of diagram `key` in version `number`: the comment joins the draft,
    /// on the box's lines when GitHub can take them there, as a general comment naming them
    /// otherwise. The lines come from the stored drawing, never from the client. Answers like
    /// `AddDraftItem`.
    AddDiagramComment {
        pr: PrRef,
        number: u32,
        key: String,
        node: String,
        body: String,
    },
    /// Write the Story of this review's head commit. It answers `Busy` while a story is being
    /// written, and `InvalidState` ("A story already exists; use Rewrite") when the review holds
    /// a version of any state.
    WriteStory {
        pr: PrRef,
    },
    /// Write the Story again as a new version, even when the head already has one.
    RewriteStory {
        pr: PrRef,
    },
    /// Stop the story if it runs or waits.
    StopStory {
        pr: PrRef,
    },
    /// Every version of the review's Story without its steps, the latest in full, the static
    /// order of the changed functions, what the reviewer has read, and what the daemon is doing.
    GetStory {
        pr: PrRef,
    },
    /// One version of the review's Story in full.
    GetStoryVersion {
        pr: PrRef,
        number: u32,
    },
    /// Mark step `step` of version `number` as read or unread. `number` 0 is the static Story.
    /// Only the latest version takes marks.
    MarkStepRead {
        pr: PrRef,
        number: u32,
        step: String,
        read: bool,
    },
    /// Comment on step `step` of version `number` (0 is the static Story): the comment joins the
    /// draft as a general comment that names the step (`On "<title>": …`), never on a hunk. The
    /// title comes from the stored Story, never from the client. Answers like `AddDraftItem`.
    AddStepComment {
        pr: PrRef,
        number: u32,
        step: String,
        body: String,
    },
    /// The call graph around a function. `center` is a function id (none: the first changed
    /// function), `depth` how many levels it shows and `expand` the levels (negative: callers,
    /// positive: callees) that raise their level's limit of shown neighbours: each entry adds
    /// `PER_LEVEL` more.
    GetCalls {
        pr: PrRef,
        #[serde(default)]
        center: Option<String>,
        #[serde(default)]
        depth: Option<u8>,
        #[serde(default)]
        expand: Vec<i8>,
    },
    /// The functions of the review's head commit whose name matches `query`.
    FindFunction {
        pr: PrRef,
        query: String,
    },
    /// The code of `function`, at the review's head commit; a function the change removed is read
    /// at the merge base.
    ReadFunctionCode {
        pr: PrRef,
        function: String,
    },
    /// Comment on `function`: the comment joins the draft on the function's changed lines when
    /// GitHub can take them there, as a general comment naming the function otherwise. Answers
    /// like `AddDraftItem`.
    AddCallsComment {
        pr: PrRef,
        function: String,
        body: String,
    },
    /// Accept or reject what the revalidation proposed for one draft item.
    DecideProposal {
        pr: PrRef,
        item: String,
        accept: bool,
    },
    /// Accept every proposal that still waits and still matches its item.
    AcceptAllProposals {
        pr: PrRef,
    },
    /// Point a draft item at another line, or turn a line comment into a general one (`None`).
    ReanchorDraftItem {
        pr: PrRef,
        id: String,
        #[serde(default)]
        anchor: Option<AnchorInput>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[allow(clippy::large_enum_variant)] // PrDetail is large; boxing would change the pinned test API
pub enum Outcome {
    Ok(Reply),
    Err(ProtocolError),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[allow(clippy::large_enum_variant)] // a story and a call graph are moved out whole, never copied around
pub enum Reply {
    Ack,
    Status(DaemonStatus),
    Config(Config),
    Value(String),
    Prs(Vec<PrSummary>),
    Pr(PrDetail),
    Sync(SyncStatus),
    Auth(AuthInfo),
    Worktree(WorktreeInfo),
    /// The local review `AddLocalReview` named.
    Local(LocalReview),
    /// The branches `ListLocalBranches` read.
    Branches(LocalBranches),
    Review(Box<ReviewView>),
    ReviewFile(Box<Review>),
    Cached(Box<CachedReview>),
    OpenTabs(OpenTabs),
    LookFirst(LookFirst),
    /// The comments hidden in one pull request.
    HiddenComments(HiddenComments),
    Diff(Vec<FileDiff>),
    Conversation(PrConversation),
    DraftItem(DraftItem),
    Published(PublishResult),
    WhatsNew(Vec<NewsItem>),
    Reviews(Vec<ReviewSummary>),
    Activity(ActivitySummary),
    Delivered(usize),
    NotificationState(NotificationState),
    Media(MediaFile),
    Profile(Profile),
    Gifs(GifPage),
    FirstRun(FirstRun),
    GiphyKeyStatus(GiphyKeyStatus),
    Inbox(Vec<InboxItem>),
    /// The id of the turn that `AgentSend` started or queued.
    AgentTurn {
        turn: u64,
    },
    AgentLog(Vec<AgentLogEntry>),
    Probe(ProbeResult),
    /// What the bridge tells the agent: run the tool, or refuse it with `message`.
    PermissionDecision {
        allow: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        message: Option<String>,
    },
    /// The rule strings of `GetRules`, in name order.
    Rules(Vec<String>),
    /// The waiting requests of `GetPermissions`, oldest first.
    Permissions(Vec<PermissionRequest>),
    /// What `GetChecks` knows. The results are whole: the finding ids in `dismissed` are still
    /// in them, and `accepted` says which already joined the draft.
    Checks {
        results: Vec<CheckResult>,
        states: Vec<CheckStatus>,
        accepted: Vec<String>,
        dismissed: Vec<String>,
    },
    /// What `GetRevalidation` knows.
    Revalidation(Option<Revalidation>),
    /// What `GetDiagrams` knows: the versions in order, the latest one in full, what the daemon
    /// is doing now, and the commit the review is at. `stale` is true when the latest version
    /// was drawn from another commit; `stale_reason` is what the agent said about it, if it did.
    Diagrams {
        versions: Vec<DiagramVersionInfo>,
        latest: Option<Box<DiagramVersion>>,
        state: DiagramsState,
        head: String,
        stale: bool,
        #[serde(default)]
        stale_reason: Option<String>,
    },
    /// One version, for `GetDiagramVersion`.
    DiagramVersion(Box<DiagramVersion>),
    /// The code of a box, for `ReadDiagramCode`.
    DiagramCode(DiagramCode),
    /// What `GetStory` knows. `read` holds the ids of the steps read in `latest` (in the static
    /// steps when there is no version), `head` the commit the review is at, and `new_commits`
    /// how many commits `head` is ahead of `latest` (0 when there is no version).
    Story {
        versions: Vec<StoryVersionInfo>,
        latest: Option<StoryVersion>,
        state: StoryState,
        static_steps: Vec<StaticStep>,
        read: Vec<String>,
        head: String,
        new_commits: u32,
    },
    /// One version, for `GetStoryVersion`.
    StoryVersion(StoryVersion),
    /// What `GetTests` and `AcceptRecipe` know.
    Tests(Box<TestsView>),
    /// A run was accepted and has this id; its events follow on topic `tests`.
    TestRunStarted {
        run: String,
    },
    TestList(Vec<KnownTest>),
    TestDisk(DiskReport),
    TestEngine(TestEngineInfo),
    /// What `GetFunctions` and the case writes know.
    ChangedFunctions(Box<FunctionsView>),
    /// A case run was accepted and has this id; its events follow on topic `tests`.
    CasesStarted {
        run: String,
    },
    /// What `GetCockpit` and every cockpit write know.
    Cockpit(Box<CockpitView>),
    /// What `GetSystem` and every system write know.
    System(Box<SystemView>),
    /// The end of one process's log.
    SystemLogs(Box<LogTail>),
    /// What one endpoint answered.
    Sent(Box<SendResult>),
    /// The script files of one scenario and the hash an approval must name.
    ScenarioScript(Box<ScenarioScript>),
    /// A cockpit run was accepted and has this id; its events follow on topic `tests`.
    /// `skipped` names the scenarios that were not run: not approved, or not runnable.
    CockpitStarted {
        run: String,
        skipped: Vec<String>,
    },
    Driver(Box<DriverCode>),
    /// What `GetCalls` knows: the graph (none while the index is not ready), the state of the
    /// index, and the files of languages Clúsia does not read.
    Calls {
        graph: Option<CallGraph>,
        index: CallsIndexState,
        unsupported: Vec<String>,
    },
    /// The functions `FindFunction` found.
    Functions(Vec<FunctionHit>),
    /// The code of a function, for `ReadFunctionCode`.
    FunctionCode(DiagramCode),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DaemonStatus {
    pub version: String,
    pub pid: u32,
    pub uptime_secs: u64,
    pub clients: usize,
    pub socket: String,
    /// What the tray last reported about macOS notifications.
    #[serde(default)]
    pub notifications_permission: PermissionStatus,
}

/// Whether macOS lets Clúsia post notifications.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PermissionStatus {
    Allowed,
    Denied,
    /// macOS has not been asked yet.
    #[default]
    NotDetermined,
    /// Allowed quietly: notifications go to Notification Center without a banner or a sound.
    Provisional,
}

/// What became of one notification, on its way to macOS or before it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeliveryReport {
    pub id: String,
    /// The event kind (`review_requested`, …), `test` for a test notification.
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pr: Option<PrRef>,
    pub posted: bool,
    /// Why it was not posted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// Unix seconds.
    pub at: i64,
}

/// `GetNotificationState`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotificationState {
    /// What the tray last reported; `NotDetermined` also when no tray reported yet.
    pub permission: PermissionStatus,
    /// A tray reported the permission since the daemon started.
    pub permission_reported: bool,
    pub tray_running: bool,
    /// Banners stay silent while a macOS Focus is on.
    pub follow_focus: bool,
    pub quiet_hours: QuietHours,
    /// Banners waiting for a tray to start.
    pub waiting: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_posted: Option<DeliveryReport>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_refused: Option<DeliveryReport>,
}

/// The quiet hours as configured, and whether they hold now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuietHours {
    pub enabled: bool,
    /// `HH:MM`.
    pub from: String,
    pub to: String,
    pub now: bool,
}

/// One row of the notification inbox.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InboxItem {
    pub id: String,
    pub kind: EventKind,
    pub pr: Option<PrRef>,
    pub title: String,
    pub body: String,
    pub at: i64,
    pub seen: bool,
}

/// A secret on the wire (e.g. a GitHub token). Serializes as a plain string; `Debug` never shows it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Secret(String);

impl Secret {
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(***)")
    }
}

impl std::ops::Deref for Secret {
    type Target = str;
    fn deref(&self) -> &str {
        &self.0
    }
}

impl From<String> for Secret {
    fn from(s: String) -> Self {
        Self(s)
    }
}

impl From<&str> for Secret {
    fn from(s: &str) -> Self {
        Self(s.to_string())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SyncStatus {
    pub state: SyncState,
    pub last_sync_unix: Option<i64>,
    pub next_sync_unix: Option<i64>,
    pub message: Option<String>,
    /// Background syncing is paused (`PauseSync`); `SyncNow` still syncs once.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub paused: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SyncState {
    #[default]
    NotYet,
    Online,
    Offline,
    RateLimited,
    Unauthorized,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthInfo {
    pub source: Option<TokenSource>,
    pub login: Option<String>,
    pub scopes: Vec<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TokenSource {
    Env,
    GhCli,
    Pat,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorktreeInfo {
    pub path: String,
    pub head_sha: String,
    /// The repository the worktree belongs to (the user's clone, or Clúsia's cache clone).
    pub clone: String,
    /// True when Clúsia had to clone because no local clone was found.
    pub cloned: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProtocolError {
    pub code: ErrorCode,
    pub message: String,
}

impl ProtocolError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    BadRequest,
    UnknownConfigKey,
    InvalidConfigValue,
    Internal,
    Unauthorized,
    NotFound,
    RateLimited,
    Offline,
    /// GitHub answered with an unexpected error.
    Upstream,
    Git,
    /// The PR moved under the draft.
    Conflict,
    /// E.g. no open review.
    InvalidState,
    /// The request was understood but is not allowed (a host or file type media never loads).
    Refused,
    /// A needed setting is missing (e.g. no Giphy key).
    NotConfigured,
    /// The review's agent already has a turn running and one waiting.
    Busy,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Event {
    ConfigChanged {
        key: String,
        value: String,
    },
    PrsUpdated {
        assigned: usize,
        mine: usize,
    },
    SyncChanged(SyncStatus),
    LoadStep(LoadStep),
    ReviewChanged {
        pr: PrRef,
        state: ReviewState,
        items: usize,
    },
    ReviewOutdated {
        pr: PrRef,
        moved: usize,
        obsolete: usize,
    },
    WindowRequested {
        target: WindowTarget,
    },
    /// The Giphy key was set or removed (topic `config`).
    GiphyKeyChanged,
    /// The user's review history from GitHub changed: `GetActivity` answers differently
    /// (topic `prs`).
    ActivityChanged,
    /// A macOS notification for the tray to post (topic `tray`).
    Notify {
        id: String,
        title: String,
        subtitle: String,
        body: String,
        /// The id of the bundled sound to play; `None` is silent.
        sound: Option<String>,
        /// Where a click on the notification goes.
        open: OpenTarget,
        /// Break through a macOS Focus (interruption level `timeSensitive`); off is `active`.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        time_sensitive: bool,
        /// What the banner is about; `None` for a test notification.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        kind: Option<EventKind>,
    },
    /// The number of unseen inbox rows changed (topic `tray`).
    InboxChanged {
        unseen: u32,
    },
    /// The daemon is shutting down on request (`Shutdown`); clients should close.
    Stopping,
    /// Part of the agent's answer (topic `agent`).
    AgentChunk {
        pr: PrRef,
        turn: u64,
        text: String,
    },
    /// The agent used a tool, e.g. "Read src/auth/store.rs" (topic `agent`).
    AgentToolUse {
        pr: PrRef,
        turn: u64,
        summary: String,
    },
    /// A tool the agent was not allowed to use (topic `agent`).
    AgentDenied {
        pr: PrRef,
        turn: u64,
        tool: String,
        detail: String,
    },
    /// A comment the agent suggests; it joins the draft only through `AcceptSuggestion`
    /// (topic `agent`).
    AgentSuggestion {
        pr: PrRef,
        turn: u64,
        suggestion: Suggestion,
    },
    /// The turn ended (topic `agent`).
    AgentDone {
        pr: PrRef,
        turn: u64,
        duration_ms: u64,
    },
    /// The turn failed or was interrupted (topic `agent`).
    AgentError {
        pr: PrRef,
        turn: u64,
        kind: AgentErrorKind,
        message: String,
    },
    /// Where the review's agent session stands (topic `agent`).
    SessionState {
        pr: PrRef,
        state: SessionStateKind,
    },
    /// The agent waits for the reviewer to decide (topic `agent`).
    PermissionRequested {
        id: String,
        pr: PrRef,
        turn: u64,
        tool: String,
        /// The exact command, or the path of the file.
        summary: String,
        /// Why the agent wants it, when it said.
        reason: Option<String>,
        /// What "Allow for this review" would grant; `None` when only Allow once is offered.
        prefix: Option<String>,
        /// Whether the turn runs in the sandbox.
        sandbox: bool,
        /// When the request is denied for lack of an answer, in Unix milliseconds.
        deadline: i64,
        /// An excerpt of what the tool would do (for an edit, the old and the new text), at
        /// most 2000 characters.
        detail: Option<String>,
        /// Who asked: the chat, or one of the checks.
        #[serde(default, skip_serializing_if = "TurnOrigin::is_chat")]
        origin: TurnOrigin,
    },
    /// A request ended, whoever or whatever ended it, or a rule or the worktree check decided
    /// it without asking (topic `agent`).
    PermissionResolved {
        id: String,
        pr: PrRef,
        tool: String,
        /// The command or the path, as in `PermissionRequested`.
        summary: String,
        outcome: PermissionOutcome,
        /// Who asked, as in `PermissionRequested`.
        #[serde(default, skip_serializing_if = "TurnOrigin::is_chat")]
        origin: TurnOrigin,
    },
    /// The review's rules changed (topic `agent`).
    RulesChanged {
        pr: PrRef,
        rules: Vec<String>,
    },
    /// A check changed state (topic `agent`).
    CheckState {
        pr: PrRef,
        kind: CheckKind,
        state: CheckState,
    },
    /// A running check found a problem (topic `agent`).
    CheckFinding {
        pr: PrRef,
        kind: CheckKind,
        finding: Finding,
    },
    /// A running check reported something that is fine (topic `agent`).
    CheckPass {
        pr: PrRef,
        kind: CheckKind,
        pass: Pass,
    },
    /// A check finished; `result` is what it keeps (topic `agent`).
    CheckDone {
        pr: PrRef,
        kind: CheckKind,
        result: CheckResult,
    },
    /// A finding was accepted into the draft or dismissed, from any window (topic `agent`).
    FindingSettled {
        pr: PrRef,
        id: String,
        accepted: bool,
    },
    /// The revalidation round of a review changed: its state, its proposals or a decision
    /// (topic `reviews`).
    RevalidationChanged {
        pr: PrRef,
        revalidation: Option<Revalidation>,
    },
    /// What the daemon does for the review's diagrams changed (topic `agent`).
    DiagramsChanged {
        pr: PrRef,
        state: DiagramsState,
    },
    /// A plan was made: a new version exists, with every entry waiting (topic `agent`).
    DiagramsPlanned {
        pr: PrRef,
        version: Box<DiagramVersion>,
    },
    /// One entry of a version changed state (topic `agent`).
    DiagramEntryChanged {
        pr: PrRef,
        number: u32,
        key: String,
        state: EntryState,
    },
    /// What the daemon does for the review's Story changed (topic `agent`).
    StoryChanged {
        pr: PrRef,
        state: StoryState,
    },
    /// The call index of the review's head commit changed state (topic `agent`).
    CallsIndexChanged {
        pr: PrRef,
        state: CallsIndexState,
    },
    /// The machine, the recipe, the plan or the phase of a review's tests changed (topic
    /// `tests`).
    TestEnv {
        pr: PrRef,
        view: Box<TestsView>,
    },
    /// A setup step changed state (topic `tests`); `tail` is the end of its output.
    TestStep {
        pr: PrRef,
        step: String,
        state: StepState,
        tail: Option<String>,
    },
    /// The end of a run's output so far (topic `tests`), at most every `OUTPUT_EVERY_MS`.
    TestOutput {
        pr: PrRef,
        run: String,
        tail: String,
    },
    /// One test of a run reported (topic `tests`).
    TestResult {
        pr: PrRef,
        run: String,
        result: TestCaseResult,
    },
    /// A run ended, whatever the outcome (topic `tests`).
    TestRunDone {
        pr: PrRef,
        run: Box<TestRun>,
    },
    /// The changed functions, their cases or what runs for them changed (topic `tests`).
    FunctionsChanged {
        pr: PrRef,
        view: Box<FunctionsView>,
    },
    /// One case of a run ended (topic `tests`).
    CaseDone {
        pr: PrRef,
        run: String,
        function: String,
        result: Box<CaseResult>,
    },
    /// The cockpit's scenarios, benchmarks, main, activity or copilot changed (topic `tests`).
    CockpitChanged {
        pr: PrRef,
        view: Box<CockpitView>,
    },
    /// New samples of a measured round, a few at a time (topic `tests`).
    CockpitSamples {
        pr: PrRef,
        run: String,
        item: ItemRef,
        side: RunSide,
        round: u32,
        points: Vec<Sample>,
    },
    /// One measured round ended (topic `tests`).
    CockpitRound {
        pr: PrRef,
        run: String,
        result: Box<RoundResult>,
    },
    /// The system's state, ports, health, endpoints or network changed (topic `tests`).
    SystemChanged {
        pr: PrRef,
        view: Box<SystemView>,
    },
    /// New lines of one process's log, at most one batch per process every 250 ms (topic
    /// `tests`). `first` numbers `lines[0]`; `skipped` counts the older pending lines a flood
    /// left out of the batch.
    ///
    /// Each run numbers its lines from 1: a view that turns `Starting` (a start, a restart, a
    /// network change) begins a new numbering from 1, and a follower resets the next line it
    /// expects to 1. A batch with `first == 1` after later lines is the same new run.
    SystemLogs {
        pr: PrRef,
        side: RunSide,
        process: String,
        first: u64,
        lines: Vec<String>,
        skipped: u32,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnchorInput {
    pub path: String,
    pub line: u32,
    #[serde(default)]
    pub start_line: Option<u32>,
    pub side: Side,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileSummary {
    pub path: String,
    pub previous_path: Option<String>,
    pub status: String,
    pub additions: u64,
    pub deletions: u64,
}

impl From<&FileDiff> for FileSummary {
    fn from(f: &FileDiff) -> Self {
        Self {
            path: f.path.clone(),
            previous_path: f.previous_path.clone(),
            status: f.status.clone(),
            additions: f.additions,
            deletions: f.deletions,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewView {
    pub review: Review,
    pub pr: PrDetail,
    pub files: Vec<FileSummary>,
    pub role: Role,
    pub worktree: Option<String>,
    pub viewer: Option<String>,
    /// Checks on the head commit; `None` when GitHub could not say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checks: Option<ChecksSummary>,
    /// Comments, reviews and review threads, read while opening.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversation: Option<PrConversation>,
    /// The files with their patches, exactly as fetched while opening.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub diff: Vec<FileDiff>,
}

/// A review view rebuilt from the cache, and when its GitHub data was fetched.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CachedReview {
    pub view: ReviewView,
    pub fetched_at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoadStepKind {
    Repo,
    Branch,
    Pr,
    Agent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepStatus {
    Running,
    Done,
    Failed,
    Skipped,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoadStep {
    pub pr: PrRef,
    pub step: LoadStepKind,
    pub status: StepStatus,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NewsKind {
    Commits,
    Comment,
    Review,
    Checks,
    Local,
    Moved,
    /// The agent re-read the draft after new commits.
    Revalidated,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewsItem {
    pub kind: NewsKind,
    /// Where it came from: `GitHub`, `GitHub Actions`, `You via clusia`, `Clúsia`.
    pub source: String,
    pub who: Option<String>,
    pub at: i64,
    pub summary: String,
    pub url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewSummary {
    pub pr: PrRef,
    pub title: String,
    pub state: ReviewState,
    pub items: usize,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublishResult {
    pub url: Option<String>,
    pub closed: bool,
    /// Review threads marked to resolve that GitHub left open.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unresolved: Vec<String>,
    /// The review was published but closing the pull request failed (`closed` is false).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub close_error: Option<String>,
}

/// A downloaded image in the daemon's media cache. The window reads `path` and nothing else
/// in that directory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaFile {
    pub path: String,
    pub kind: MediaKind,
    pub bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GifItem {
    pub id: String,
    pub title: String,
    /// The small animated rendition for the picker grid.
    pub preview_url: String,
    /// The rendition inserted into the comment.
    pub url: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GifPage {
    pub items: Vec<GifItem>,
    /// Where the next page starts; `None` at the end.
    pub next_offset: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct GiphyKeyStatus {
    pub configured: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum GithubLogin {
    SignedIn { login: String, scopes: Vec<String> },
    SignedOut,
    Error { message: String },
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoFolder {
    pub path: String,
    pub exists: bool,
    /// Repositories found up to two levels down.
    pub repos: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HarnessKind {
    ClaudeCode,
    Codex,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Harness {
    pub kind: HarnessKind,
    pub path: Option<String>,
    pub version: Option<String>,
}

/// A review comment the agent proposes. The human accepts, edits or dismisses it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Suggestion {
    /// `sug-` and the first 12 hex digits of the hash of file, lines and body: the same
    /// suggestion always has the same id.
    pub id: String,
    /// Path relative to the repository root.
    pub file: String,
    /// A single line; `None` when the suggestion is a range.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_line: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_line: Option<u32>,
    pub body: String,
}

impl Suggestion {
    /// The line a comment on this suggestion sits on, and where its range starts: the single
    /// line when there is one, else the end of a range that has both ends. The draft item and
    /// the window's editor both anchor here.
    pub fn anchor_lines(&self) -> Option<(u32, Option<u32>)> {
        match (self.line, self.start_line, self.end_line) {
            (Some(line), _, _) => Some((line, None)),
            (None, Some(start), Some(end)) => Some((end, Some(start))),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentErrorKind {
    NotInstalled,
    NotSignedIn,
    UsageLimit,
    Crashed,
    Interrupted,
    Unparsed,
    Busy,
}

impl AgentErrorKind {
    /// The chat line for this failure when the program said nothing more specific. `name` is
    /// the harness's display name and `sign_in_hint` what to do when it is not signed in.
    pub fn message_for(self, name: &str, sign_in_hint: &str) -> String {
        match self {
            Self::NotInstalled => format!("Install {name} or set its path"),
            Self::NotSignedIn => sign_in_hint.to_string(),
            Self::UsageLimit => format!("{name} reached its usage limit"),
            Self::Crashed => format!("{name} stopped unexpectedly"),
            Self::Interrupted => "The turn was interrupted".to_string(),
            Self::Unparsed => format!("{name} answered in a format Clúsia does not know"),
            Self::Busy => "The agent is busy: wait for the current turn".to_string(),
        }
    }
}

impl From<HarnessKind> for clusia_core::config::HarnessKind {
    fn from(kind: HarnessKind) -> Self {
        match kind {
            HarnessKind::ClaudeCode => Self::ClaudeCode,
            HarnessKind::Codex => Self::Codex,
        }
    }
}

/// A custom command is never scanned for, so it has no scan kind.
impl TryFrom<clusia_core::config::HarnessKind> for HarnessKind {
    type Error = ();

    fn try_from(kind: clusia_core::config::HarnessKind) -> Result<Self, ()> {
        match kind {
            clusia_core::config::HarnessKind::ClaudeCode => Ok(Self::ClaudeCode),
            clusia_core::config::HarnessKind::Codex => Ok(Self::Codex),
            clusia_core::config::HarnessKind::Custom => Err(()),
        }
    }
}

/// Where a review's agent session stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionStateKind {
    /// No session: nothing was asked yet, or the review ended.
    None,
    Ready,
    Running,
    /// A message is waiting for the running turn to end.
    Queued,
}

/// One line of the agent chat as the daemon logged it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AgentLogEntry {
    /// What the human sent.
    User {
        at: i64,
        turn: u64,
        text: String,
    },
    Text {
        at: i64,
        turn: u64,
        text: String,
    },
    ToolUse {
        at: i64,
        turn: u64,
        summary: String,
    },
    Denied {
        at: i64,
        turn: u64,
        tool: String,
        detail: String,
    },
    Suggestion {
        at: i64,
        turn: u64,
        suggestion: Suggestion,
    },
    Done {
        at: i64,
        turn: u64,
        duration_ms: u64,
    },
    Error {
        at: i64,
        turn: u64,
        kind: AgentErrorKind,
        message: String,
    },
    /// A tool request that needed the reviewer, or a rule, to decide.
    Permission {
        at: i64,
        turn: u64,
        tool: String,
        /// The command or the path.
        summary: String,
        outcome: PermissionOutcome,
    },
    /// A check changed state: `waiting`, `running`, `done`, `failed` or `stopped`. Not part of
    /// the chat: `GetAgentLog` leaves these out.
    Check {
        at: i64,
        turn: u64,
        kind: CheckKind,
        state: String,
    },
    /// A revalidation changed state: `waiting`, `running`, `done`, `failed` or `stopped`. Not
    /// part of the chat: `GetAgentLog` leaves these out.
    Revalidation {
        at: i64,
        turn: u64,
        state: String,
    },
    /// A turn of the diagrams run (the plan, or the drawing of `key`) changed state: `waiting`,
    /// `running`, `done`, `failed` or `stopped`. Not part of the chat: `GetAgentLog` leaves
    /// these out.
    Diagrams {
        at: i64,
        turn: u64,
        state: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        key: Option<String>,
    },
    /// The story turn changed state: `waiting`, `running`, `done`, `failed` or `stopped`. Not
    /// part of the chat: `GetAgentLog` leaves these out.
    Story {
        at: i64,
        turn: u64,
        state: String,
    },
    /// The recipe turn changed state: `waiting`, `running`, `done`, `failed` or `stopped`. Not
    /// part of the chat: `GetAgentLog` leaves these out.
    Tests {
        at: i64,
        turn: u64,
        state: String,
    },
}

/// A permission request waiting for the reviewer: the fields of `Event::PermissionRequested`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PermissionRequest {
    pub id: String,
    pub pr: PrRef,
    pub turn: u64,
    pub tool: String,
    pub summary: String,
    pub reason: Option<String>,
    pub prefix: Option<String>,
    pub sandbox: bool,
    /// Unix milliseconds.
    pub deadline: i64,
    pub detail: Option<String>,
    #[serde(default, skip_serializing_if = "TurnOrigin::is_chat")]
    pub origin: TurnOrigin,
}

/// Who runs a turn of the agent: the review chat, one of the two checks, the revalidation, the
/// drawing of diagrams, the writing of the Story, the recipe or the cases of the tests, or the
/// scenarios, the benchmark or the QA copilot of the cockpit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TurnOrigin {
    #[default]
    Chat,
    Security,
    Audit,
    Revalidation,
    Diagrams,
    Story,
    Recipe,
    Cases,
    Scenarios,
    Bench,
    Copilot,
    /// The endpoints turn of the system.
    System,
    /// The load tests turn of the cockpit.
    Load,
}

impl TurnOrigin {
    pub fn is_chat(&self) -> bool {
        *self == TurnOrigin::Chat
    }
}

impl From<CheckKind> for TurnOrigin {
    fn from(kind: CheckKind) -> Self {
        match kind {
            CheckKind::Security => TurnOrigin::Security,
            CheckKind::Audit => TurnOrigin::Audit,
        }
    }
}

/// Where one check of a review stands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckState {
    /// It has not run for this review, or it was stopped.
    NotRun,
    /// It waits for one of the places of the daemon.
    Waiting,
    /// It runs; `activity` is the last thing the agent did, such as `Reading src/a.rs`.
    Running {
        activity: Option<String>,
    },
    Done,
    Failed {
        message: String,
    },
    /// Its result is for an older commit than the review's head.
    Stale,
}

/// What the daemon does for a review's diagrams.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum DiagramsState {
    /// Nothing runs.
    Idle,
    /// The plan turn runs or waits (also while the summary turn that comes first runs).
    Planning,
    /// Entry `key` is being drawn; `done` entries are over, out of `total`. `step` says what a
    /// drawing of several stages does now.
    Drawing {
        done: u32,
        total: u32,
        key: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        step: Option<String>,
    },
    /// The run could not go on: the plan could not be made, or the run broke.
    Failed { message: String },
}

/// What the daemon does for a review's Story.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum StoryState {
    /// Nothing runs.
    Idle,
    /// The story turn waits for the agent.
    Waiting,
    /// The story is being written.
    Writing,
    /// The story could not be written.
    Failed { message: String },
}

/// What the daemon does for a review's call index.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum CallsIndexState {
    /// No index was asked for.
    Idle,
    /// The head commit is being read.
    Building,
    /// The index of `commit` is ready; `cut` when the repository was too big to read whole.
    Ready { commit: String, cut: bool },
    /// The index could not be built.
    Failed { message: String },
}

/// A version of a Story without its steps.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoryVersionInfo {
    pub number: u32,
    pub commit: String,
    pub state: StoryVersionState,
}

impl From<&StoryVersion> for StoryVersionInfo {
    fn from(v: &StoryVersion) -> Self {
        Self {
            number: v.number,
            commit: v.commit.clone(),
            state: v.state.clone(),
        }
    }
}

/// A function `FindFunction` found. `kind` is how the pull request changed it, `None` (always on
/// the wire, as `null`) for a function it did not touch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FunctionHit {
    pub id: String,
    pub qualified: String,
    pub path: String,
    pub line: u32,
    pub changed: bool,
    pub kind: Option<clusia_calls::ChangeKind>,
}

/// The code a diagram box points at, at the commit the diagram was drawn from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagramCode {
    pub path: String,
    pub commit: String,
    /// The number of the first line in `lines`.
    pub start_line: u32,
    pub lines: Vec<CodeLine>,
    /// Why there are no lines, when the code cannot be shown.
    #[serde(default)]
    pub unavailable: Option<String>,
}

/// One line of code; `changed` when the pull request adds it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeLine {
    pub number: u32,
    pub text: String,
    pub changed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckStatus {
    pub kind: CheckKind,
    pub state: CheckState,
}

/// What the reviewer chose.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionAnswerKind {
    /// Allow this request only.
    Once,
    /// Allow it and everything its prefix covers for the rest of the review.
    Review,
    Deny,
}

/// How a permission request ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionOutcome {
    Allowed,
    AllowedForReview,
    Denied,
    /// Nobody answered before the deadline.
    Expired,
    /// The turn or the review ended first.
    Cancelled,
}

/// The answer to `HarnessProbe`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProbeResult {
    pub ok: bool,
    /// What the program printed for `--version`.
    pub version: Option<String>,
    /// The program that was run.
    pub program: String,
    pub elapsed_ms: u64,
    /// Why it failed, when `ok` is false.
    pub error: Option<String>,
    /// The display name of the harness that was probed ("Claude Code", "Codex").
    #[serde(default)]
    pub harness: String,
    /// Whether the harness has a login; `None` when the probe does not check (Claude Code).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signed_in: Option<bool>,
    /// What the login check said, such as "Logged in using ChatGPT", with any API key masked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FirstRun {
    pub github: GithubLogin,
    pub folders: Vec<RepoFolder>,
    pub harnesses: Vec<Harness>,
}

/// What the window should show.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WindowTarget {
    Home,
    Config,
    /// Config on one of its pages, by name (`git`, `notifications`); an unknown name shows
    /// Appearance.
    ConfigPage {
        page: String,
    },
    Review {
        pr: PrRef,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    use clusia_core::tests::*;

    #[test]
    fn a_suggestion_anchors_at_its_line_first_then_at_its_range() {
        let s = |line, start_line, end_line| Suggestion {
            id: "sug-1".into(),
            file: "src/a.rs".into(),
            line,
            start_line,
            end_line,
            body: "Why?".into(),
        };
        assert_eq!(s(Some(44), None, None).anchor_lines(), Some((44, None)));
        assert_eq!(
            s(Some(44), Some(40), Some(46)).anchor_lines(),
            Some((44, None))
        );
        assert_eq!(
            s(None, Some(40), Some(44)).anchor_lines(),
            Some((44, Some(40)))
        );
        assert_eq!(s(None, Some(40), None).anchor_lines(), None);
        assert_eq!(s(None, None, Some(44)).anchor_lines(), None);
    }

    #[test]
    fn pause_messages_wire_format() {
        let pause = ClientMessage::Request {
            id: 4,
            cmd: Command::PauseSync,
        };
        assert_eq!(
            wire(&pause),
            r#"{"type":"request","id":4,"cmd":"pause_sync"}"#
        );
        let resume = ClientMessage::Request {
            id: 5,
            cmd: Command::ResumeSync,
        };
        assert_eq!(
            wire(&resume),
            r#"{"type":"request","id":5,"cmd":"resume_sync"}"#
        );
        let stopping = ServerMessage::Event {
            topic: topics::SYNC.into(),
            event: Event::Stopping,
        };
        assert_eq!(
            wire(&stopping),
            r#"{"type":"event","topic":"sync","event":"stopping"}"#
        );
        let paused = SyncStatus {
            paused: true,
            ..SyncStatus::default()
        };
        assert_eq!(
            serde_json::to_string(&paused).unwrap(),
            r#"{"state":"not_yet","last_sync_unix":null,"next_sync_unix":null,"message":null,"paused":true}"#
        );
        round_trip(Command::PauseSync);
        round_trip(Command::ResumeSync);
        round_trip(Event::Stopping);
        round_trip(paused);
    }

    #[test]
    fn paused_flag_is_omitted_when_false() {
        assert_eq!(
            serde_json::to_string(&SyncStatus::default()).unwrap(),
            r#"{"state":"not_yet","last_sync_unix":null,"next_sync_unix":null,"message":null}"#
        );
        let old: SyncStatus = serde_json::from_str(
            r#"{"state":"online","last_sync_unix":1,"next_sync_unix":2,"message":null}"#,
        )
        .unwrap();
        assert!(!old.paused, "old daemons are never paused");
    }

    fn wire<T: Serialize>(m: &T) -> String {
        serde_json::to_string(m).unwrap()
    }

    fn round_trip<T: Serialize + for<'de> Deserialize<'de> + PartialEq + std::fmt::Debug>(m: T) {
        let back: T = serde_json::from_str(&wire(&m)).unwrap();
        assert_eq!(back, m);
    }

    #[test]
    fn client_messages_wire_format() {
        let hello = ClientMessage::Hello {
            protocol: 1,
            client: "clusia".into(),
            version: "0.1.0".into(),
        };
        assert_eq!(
            wire(&hello),
            r#"{"type":"hello","protocol":1,"client":"clusia","version":"0.1.0"}"#
        );

        let status = ClientMessage::Request {
            id: 7,
            cmd: Command::DaemonStatus,
        };
        assert_eq!(
            wire(&status),
            r#"{"type":"request","id":7,"cmd":"daemon_status"}"#
        );

        let set = ClientMessage::Request {
            id: 8,
            cmd: Command::SetConfigValue {
                key: "github.poll_interval_secs".into(),
                value: "120".into(),
            },
        };
        assert_eq!(
            wire(&set),
            r#"{"type":"request","id":8,"cmd":{"set_config_value":{"key":"github.poll_interval_secs","value":"120"}}}"#
        );

        let sub = ClientMessage::Request {
            id: 9,
            cmd: Command::Subscribe {
                topics: vec![topics::CONFIG.into()],
            },
        };
        assert_eq!(
            wire(&sub),
            r#"{"type":"request","id":9,"cmd":{"subscribe":{"topics":["config"]}}}"#
        );
    }

    #[test]
    fn server_messages_wire_format() {
        let welcome = ServerMessage::Welcome {
            protocol: 1,
            daemon: "0.1.0".into(),
        };
        assert_eq!(
            wire(&welcome),
            r#"{"type":"welcome","protocol":1,"daemon":"0.1.0"}"#
        );

        let incompatible = ServerMessage::Incompatible {
            daemon_protocol: 1,
            message: "x".into(),
        };
        assert_eq!(
            wire(&incompatible),
            r#"{"type":"incompatible","daemon_protocol":1,"message":"x"}"#
        );

        let ack = ServerMessage::Response {
            id: 7,
            result: Outcome::Ok(Reply::Ack),
        };
        assert_eq!(
            wire(&ack),
            r#"{"type":"response","id":7,"result":{"ok":"ack"}}"#
        );

        let value = ServerMessage::Response {
            id: 7,
            result: Outcome::Ok(Reply::Value("120".into())),
        };
        assert_eq!(
            wire(&value),
            r#"{"type":"response","id":7,"result":{"ok":{"value":"120"}}}"#
        );

        let err = ServerMessage::Response {
            id: 9,
            result: Outcome::Err(ProtocolError::new(
                ErrorCode::UnknownConfigKey,
                "unknown config key \"x\"",
            )),
        };
        assert_eq!(
            wire(&err),
            r#"{"type":"response","id":9,"result":{"err":{"code":"unknown_config_key","message":"unknown config key \"x\""}}}"#
        );

        let status = ServerMessage::Response {
            id: 1,
            result: Outcome::Ok(Reply::Status(DaemonStatus {
                version: "0.1.0".into(),
                pid: 42,
                uptime_secs: 5,
                clients: 1,
                socket: "/tmp/c/clusiad.sock".into(),
                notifications_permission: PermissionStatus::NotDetermined,
            })),
        };
        assert_eq!(
            wire(&status),
            r#"{"type":"response","id":1,"result":{"ok":{"status":{"version":"0.1.0","pid":42,"uptime_secs":5,"clients":1,"socket":"/tmp/c/clusiad.sock","notifications_permission":"not_determined"}}}}"#
        );

        let event = ServerMessage::Event {
            topic: topics::CONFIG.into(),
            event: Event::ConfigChanged {
                key: "appearance.theme".into(),
                value: "dark".into(),
            },
        };
        assert_eq!(
            wire(&event),
            r#"{"type":"event","topic":"config","event":{"config_changed":{"key":"appearance.theme","value":"dark"}}}"#
        );
    }

    #[test]
    fn every_message_round_trips() {
        round_trip(ClientMessage::Hello {
            protocol: 1,
            client: "t".into(),
            version: "0".into(),
        });
        for cmd in [
            Command::DaemonStatus,
            Command::Shutdown,
            Command::GetConfig,
            Command::GetConfigValue { key: "a.b".into() },
            Command::SetConfigValue {
                key: "a.b".into(),
                value: "1".into(),
            },
            Command::Subscribe {
                topics: vec!["config".into()],
            },
        ] {
            round_trip(ClientMessage::Request { id: 1, cmd });
        }
        for reply in [
            Reply::Ack,
            Reply::Config(Config::default()),
            Reply::Value("v".into()),
            Reply::Status(DaemonStatus {
                version: "0".into(),
                pid: 1,
                uptime_secs: 2,
                clients: 3,
                socket: "/s".into(),
                notifications_permission: PermissionStatus::Allowed,
            }),
        ] {
            round_trip(ServerMessage::Response {
                id: 2,
                result: Outcome::Ok(reply),
            });
        }
        round_trip(ServerMessage::Welcome {
            protocol: 1,
            daemon: "0".into(),
        });
        round_trip(ServerMessage::Incompatible {
            daemon_protocol: 1,
            message: "m".into(),
        });
        round_trip(ServerMessage::Event {
            topic: "config".into(),
            event: Event::ConfigChanged {
                key: "k".into(),
                value: "v".into(),
            },
        });
        for code in [
            ErrorCode::BadRequest,
            ErrorCode::UnknownConfigKey,
            ErrorCode::InvalidConfigValue,
            ErrorCode::Internal,
        ] {
            round_trip(ServerMessage::Response {
                id: 3,
                result: Outcome::Err(ProtocolError::new(code, "m")),
            });
        }
    }

    #[test]
    fn m5_messages_wire_format() {
        let open = |id, target| ClientMessage::Request {
            id,
            cmd: Command::OpenWindow { target },
        };
        assert_eq!(
            wire(&open(1, WindowTarget::Home)),
            r#"{"type":"request","id":1,"cmd":{"open_window":{"target":"home"}}}"#
        );
        assert_eq!(
            wire(&open(2, WindowTarget::Review { pr: acme7() })),
            r#"{"type":"request","id":2,"cmd":{"open_window":{"target":{"review":{"pr":"acme/widgets#7"}}}}}"#
        );
        assert_eq!(
            wire(&open(9, WindowTarget::ConfigPage { page: "git".into() })),
            r#"{"type":"request","id":9,"cmd":{"open_window":{"target":{"config_page":{"page":"git"}}}}}"#
        );
        let editor = ClientMessage::Request {
            id: 3,
            cmd: Command::OpenInEditor {
                path: "/w/src/lib.rs".into(),
                line: Some(12),
            },
        };
        assert_eq!(
            wire(&editor),
            r#"{"type":"request","id":3,"cmd":{"open_in_editor":{"path":"/w/src/lib.rs","line":12}}}"#
        );
        let delivered = ServerMessage::Response {
            id: 1,
            result: Outcome::Ok(Reply::Delivered(1)),
        };
        assert_eq!(
            wire(&delivered),
            r#"{"type":"response","id":1,"result":{"ok":{"delivered":1}}}"#
        );
        let event = ServerMessage::Event {
            topic: topics::WINDOW.into(),
            event: Event::WindowRequested {
                target: WindowTarget::Config,
            },
        };
        assert_eq!(
            wire(&event),
            r#"{"type":"event","topic":"window","event":{"window_requested":{"target":"config"}}}"#
        );
    }

    #[test]
    fn m5_messages_round_trip() {
        for target in [
            WindowTarget::Home,
            WindowTarget::Config,
            WindowTarget::Review { pr: acme7() },
        ] {
            round_trip(Command::OpenWindow {
                target: target.clone(),
            });
            round_trip(Event::WindowRequested { target });
        }
        round_trip(Command::OpenInEditor {
            path: "/w/x".into(),
            line: None,
        });
        round_trip(Reply::Delivered(0));
    }

    fn acme7() -> clusia_core::PrRef {
        "acme/widgets#7".parse().unwrap()
    }

    fn summary() -> clusia_core::PrSummary {
        clusia_core::PrSummary {
            pr: acme7(),
            title: "Fix cache".into(),
            author: "maria".into(),
            url: "https://github.com/acme/widgets/pull/7".into(),
            draft: false,
            updated_at: "2026-10-01T12:00:00Z".into(),
            comments: 3,
            requested_at: None,
            attention: Default::default(),
        }
    }

    #[test]
    fn m2_messages_wire_format() {
        let list = ClientMessage::Request {
            id: 1,
            cmd: Command::ListPrs {
                filter: clusia_core::PrFilter::Assigned,
            },
        };
        assert_eq!(
            wire(&list),
            r#"{"type":"request","id":1,"cmd":{"list_prs":{"filter":"assigned"}}}"#
        );

        let get = ClientMessage::Request {
            id: 2,
            cmd: Command::GetPr { pr: acme7() },
        };
        assert_eq!(
            wire(&get),
            r#"{"type":"request","id":2,"cmd":{"get_pr":{"pr":"acme/widgets#7"}}}"#
        );

        let sync = ClientMessage::Request {
            id: 3,
            cmd: Command::SyncNow,
        };
        assert_eq!(wire(&sync), r#"{"type":"request","id":3,"cmd":"sync_now"}"#);

        let status = ServerMessage::Response {
            id: 3,
            result: Outcome::Ok(Reply::Sync(SyncStatus {
                state: SyncState::RateLimited,
                last_sync_unix: Some(100),
                next_sync_unix: Some(160),
                message: Some("rate limit".into()),
                paused: false,
            })),
        };
        assert_eq!(
            wire(&status),
            r#"{"type":"response","id":3,"result":{"ok":{"sync":{"state":"rate_limited","last_sync_unix":100,"next_sync_unix":160,"message":"rate limit"}}}}"#
        );

        let auth = ServerMessage::Response {
            id: 4,
            result: Outcome::Ok(Reply::Auth(AuthInfo {
                source: Some(TokenSource::GhCli),
                login: Some("octo".into()),
                scopes: vec!["repo".into()],
                error: None,
            })),
        };
        assert_eq!(
            wire(&auth),
            r#"{"type":"response","id":4,"result":{"ok":{"auth":{"source":"gh-cli","login":"octo","scopes":["repo"],"error":null}}}}"#
        );

        let updated = ServerMessage::Event {
            topic: topics::PRS.into(),
            event: Event::PrsUpdated {
                assigned: 2,
                mine: 1,
            },
        };
        assert_eq!(
            wire(&updated),
            r#"{"type":"event","topic":"prs","event":{"prs_updated":{"assigned":2,"mine":1}}}"#
        );

        let err = ServerMessage::Response {
            id: 5,
            result: Outcome::Err(ProtocolError::new(ErrorCode::Unauthorized, "m")),
        };
        assert_eq!(
            wire(&err),
            r#"{"type":"response","id":5,"result":{"err":{"code":"unauthorized","message":"m"}}}"#
        );
    }

    #[test]
    fn m2_messages_round_trip() {
        for cmd in [
            Command::ListPrs {
                filter: clusia_core::PrFilter::Mine,
            },
            Command::GetPr { pr: acme7() },
            Command::SyncNow,
            Command::GetSyncStatus,
            Command::AuthStatus,
            Command::SetToken { token: "t".into() },
            Command::ClearToken,
            Command::PrepareWorktree { pr: acme7() },
            Command::AddLocalReview {
                path: "/Users/octo/widgets".into(),
                branch: "feature/login".into(),
                base: None,
            },
            Command::AddLocalReview {
                path: "/Users/octo/widgets".into(),
                branch: "fix".into(),
                base: Some("origin/main".into()),
            },
            Command::ListLocalBranches {
                path: "/Users/octo/widgets".into(),
            },
        ] {
            round_trip(ClientMessage::Request { id: 1, cmd });
        }
        let detail = clusia_core::PrDetail {
            summary: summary(),
            base_ref: "main".into(),
            head_ref: "fix".into(),
            base_sha: "a".repeat(40),
            head_sha: "b".repeat(40),
            additions: 10,
            deletions: 2,
            changed_files: 3,
            clone_url: "https://github.com/acme/widgets.git".into(),
            closed: false,
            merged: false,
            body: String::new(),
        };
        for reply in [
            Reply::Prs(vec![summary()]),
            Reply::Pr(detail),
            Reply::Sync(SyncStatus::default()),
            Reply::Auth(AuthInfo {
                source: None,
                login: None,
                scopes: vec![],
                error: Some("no token".into()),
            }),
            Reply::Worktree(WorktreeInfo {
                path: "/w".into(),
                head_sha: "b".repeat(40),
                clone: "/c".into(),
                cloned: false,
            }),
            Reply::Local(clusia_core::LocalReview {
                pr: "_local/widgets#1000000001".parse().unwrap(),
                repo: "/Users/octo/widgets".into(),
                branch: "feature/login".into(),
                base: "main".into(),
            }),
            Reply::Branches(clusia_core::LocalBranches {
                repo: "/Users/octo/widgets".into(),
                base: Some("main".into()),
                branches: vec![clusia_core::LocalBranch {
                    name: "feature/login".into(),
                    sha: "b".repeat(40),
                    committed: 1_790_000_000,
                    subject: "feat: log in".into(),
                    worktree: Some("/Users/octo/widgets-login".into()),
                    main_checkout: false,
                    clusia: false,
                    current: false,
                    ahead: Some(2),
                    behind: Some(1),
                }],
                left_out: 3,
            }),
        ] {
            round_trip(ServerMessage::Response {
                id: 2,
                result: Outcome::Ok(reply),
            });
        }
        for code in [
            ErrorCode::Unauthorized,
            ErrorCode::NotFound,
            ErrorCode::RateLimited,
            ErrorCode::Offline,
            ErrorCode::Upstream,
            ErrorCode::Git,
        ] {
            round_trip(ServerMessage::Response {
                id: 3,
                result: Outcome::Err(ProtocolError::new(code, "m")),
            });
        }
        round_trip(ServerMessage::Event {
            topic: topics::SYNC.into(),
            event: Event::SyncChanged(SyncStatus {
                state: SyncState::Online,
                ..SyncStatus::default()
            }),
        });
        assert_eq!(SyncStatus::default().state, SyncState::NotYet);
    }

    #[test]
    fn set_token_debug_is_redacted() {
        let msg = ClientMessage::Request {
            id: 1,
            cmd: Command::SetToken {
                token: "ghp_supersecret".into(),
            },
        };
        let dbg = format!("{msg:?}");
        assert!(!dbg.contains("supersecret"), "{dbg}");
        assert!(dbg.contains("Secret(***)"));
    }

    #[test]
    fn set_token_wire_format() {
        let msg = ClientMessage::Request {
            id: 9,
            cmd: Command::SetToken {
                token: "ghp_x".into(),
            },
        };
        assert_eq!(
            wire(&msg),
            r#"{"type":"request","id":9,"cmd":{"set_token":{"token":"ghp_x"}}}"#
        );
    }

    #[test]
    fn m3_messages_wire_format() {
        let open = ClientMessage::Request {
            id: 1,
            cmd: Command::OpenReview { pr: acme7() },
        };
        assert_eq!(
            wire(&open),
            r#"{"type":"request","id":1,"cmd":{"open_review":{"pr":"acme/widgets#7"}}}"#
        );

        let add = ClientMessage::Request {
            id: 2,
            cmd: Command::AddDraftItem {
                pr: acme7(),
                kind: clusia_core::DraftKind::LineComment,
                anchor: Some(AnchorInput {
                    path: "a.rs".into(),
                    line: 3,
                    start_line: None,
                    side: clusia_core::Side::Right,
                }),
                body: "nit".into(),
                thread: None,
            },
        };
        assert_eq!(
            wire(&add),
            r#"{"type":"request","id":2,"cmd":{"add_draft_item":{"pr":"acme/widgets#7","kind":"line_comment","anchor":{"path":"a.rs","line":3,"start_line":null,"side":"right"},"body":"nit"}}}"#
        );

        let publish = ClientMessage::Request {
            id: 3,
            cmd: Command::Publish {
                pr: acme7(),
                verdict: clusia_core::Verdict::RequestChanges,
                summary: "fix".into(),
            },
        };
        assert_eq!(
            wire(&publish),
            r#"{"type":"request","id":3,"cmd":{"publish":{"pr":"acme/widgets#7","verdict":"request_changes","summary":"fix"}}}"#
        );

        let step = ServerMessage::Event {
            topic: topics::REVIEWS.into(),
            event: Event::LoadStep(LoadStep {
                pr: acme7(),
                step: LoadStepKind::Branch,
                status: StepStatus::Done,
                message: None,
            }),
        };
        assert_eq!(
            wire(&step),
            r#"{"type":"event","topic":"reviews","event":{"load_step":{"pr":"acme/widgets#7","step":"branch","status":"done","message":null}}}"#
        );

        let outdated = ServerMessage::Event {
            topic: topics::REVIEWS.into(),
            event: Event::ReviewOutdated {
                pr: acme7(),
                moved: 2,
                obsolete: 1,
            },
        };
        assert_eq!(
            wire(&outdated),
            r#"{"type":"event","topic":"reviews","event":{"review_outdated":{"pr":"acme/widgets#7","moved":2,"obsolete":1}}}"#
        );
    }

    #[test]
    fn look_first_messages_round_trip() {
        assert_eq!(
            wire(&Command::GetLookFirst {
                pr: acme7(),
                wait: false
            }),
            r#"{"get_look_first":{"pr":"acme/widgets#7","wait":false}}"#
        );
        let old: Command =
            serde_json::from_str(r#"{"get_look_first":{"pr":"acme/widgets#7"}}"#).unwrap();
        assert_eq!(
            old,
            Command::GetLookFirst {
                pr: acme7(),
                wait: false
            }
        );
        round_trip(Reply::LookFirst(LookFirst::default()));
    }

    #[test]
    fn hidden_comments_messages_round_trip() {
        let mut set = clusia_core::HiddenComments::default();
        set.hide("thread:PRRT_1", 2);
        assert_eq!(
            wire(&Command::GetHiddenComments { pr: acme7() }),
            r#"{"get_hidden_comments":{"pr":"acme/widgets#7"}}"#
        );
        assert_eq!(
            wire(&Command::SetCommentHidden {
                pr: acme7(),
                key: "thread:PRRT_1".into(),
                posts: Some(2),
            }),
            r#"{"set_comment_hidden":{"pr":"acme/widgets#7","key":"thread:PRRT_1","posts":2}}"#
        );
        round_trip(Command::GetHiddenComments { pr: acme7() });
        round_trip(Command::SetCommentHidden {
            pr: acme7(),
            key: "comment:9".into(),
            posts: None,
        });
        assert_eq!(
            wire(&Command::ShowComments {
                pr: acme7(),
                keys: vec!["comment:9".into(), "thread:PRRT_1".into()],
            }),
            r#"{"show_comments":{"pr":"acme/widgets#7","keys":["comment:9","thread:PRRT_1"]}}"#
        );
        round_trip(Reply::HiddenComments(set));
    }

    #[test]
    fn m3_messages_round_trip() {
        let review = clusia_core::Review::new(acme7(), "Fix".into(), "b".into(), "h".into(), 1);
        for cmd in [
            Command::OpenReview { pr: acme7() },
            Command::GetReview { pr: acme7() },
            Command::CloseReview { pr: acme7() },
            Command::DiscardReview { pr: acme7() },
            Command::RestoreTabs,
            Command::SetOpenTabs {
                tabs: OpenTabs {
                    tabs: vec![OpenTabs::tab(acme7(), "comments")],
                    selected: Some(acme7()),
                },
            },
            Command::GetDiff { pr: acme7() },
            Command::GetConversation { pr: acme7() },
            Command::UpdateDraftItem {
                pr: acme7(),
                id: "i1".into(),
                body: "b".into(),
            },
            Command::RemoveDraftItem {
                pr: acme7(),
                id: "i1".into(),
            },
            Command::GetWhatsNew { pr: acme7() },
            Command::MarkSeen { pr: acme7() },
            Command::ListReviews,
            Command::GetActivity,
        ] {
            round_trip(ClientMessage::Request { id: 1, cmd });
        }
        let file = clusia_core::FileDiff {
            path: "a.rs".into(),
            previous_path: None,
            status: "modified".into(),
            additions: 1,
            deletions: 0,
            patch: None,
        };
        assert_eq!(FileSummary::from(&file).path, "a.rs");
        for reply in [
            Reply::ReviewFile(Box::new(review.clone())),
            Reply::OpenTabs(OpenTabs::default()),
            Reply::Diff(vec![file]),
            Reply::Conversation(clusia_core::PrConversation::default()),
            Reply::Published(PublishResult {
                url: Some("u".into()),
                closed: false,
                unresolved: vec![],
                close_error: None,
            }),
            Reply::WhatsNew(vec![NewsItem {
                kind: NewsKind::Commits,
                source: "GitHub".into(),
                who: Some("maria".into()),
                at: 5,
                summary: "2 new commits".into(),
                url: None,
            }]),
            Reply::Reviews(vec![ReviewSummary {
                pr: acme7(),
                title: "Fix".into(),
                state: clusia_core::ReviewState::Saved,
                items: 2,
                updated_at: 9,
            }]),
            Reply::Activity(clusia_core::ActivitySummary {
                heatmap: vec![],
                published_this_week: 0,
                published_total: 0,
                avg_review_secs: None,
                history: None,
            }),
            Reply::Activity(clusia_core::ActivitySummary {
                heatmap: vec![clusia_core::DayCount {
                    date: "2026-10-01".into(),
                    count: 3,
                    via_clusia: 2,
                }],
                history: Some(clusia_core::HistoryStats {
                    this_week: 3,
                    this_week_via_clusia: 2,
                    total: 3,
                    total_via_clusia: 2,
                    fetched_unix: 7,
                }),
                ..Default::default()
            }),
        ] {
            round_trip(ServerMessage::Response {
                id: 2,
                result: Outcome::Ok(reply),
            });
        }
        for code in [ErrorCode::Conflict, ErrorCode::InvalidState] {
            round_trip(ServerMessage::Response {
                id: 3,
                result: Outcome::Err(ProtocolError::new(code, "m")),
            });
        }
        round_trip(ServerMessage::Event {
            topic: topics::REVIEWS.into(),
            event: Event::ReviewChanged {
                pr: acme7(),
                state: clusia_core::ReviewState::Active,
                items: 1,
            },
        });
    }

    fn view() -> ReviewView {
        let review = clusia_core::Review::new(acme7(), "Fix".into(), "b".into(), "h".into(), 1);
        ReviewView {
            review,
            pr: clusia_core::PrDetail {
                summary: summary(),
                base_ref: "main".into(),
                head_ref: "fix".into(),
                base_sha: "b".into(),
                head_sha: "h".into(),
                additions: 1,
                deletions: 0,
                changed_files: 1,
                clone_url: "https://github.com/acme/widgets.git".into(),
                closed: false,
                merged: false,
                body: String::new(),
            },
            files: vec![],
            role: Role::Reviewer,
            worktree: None,
            viewer: Some("octo".into()),
            checks: None,
            conversation: None,
            diff: vec![],
        }
    }

    #[test]
    fn m5b_messages_wire_format() {
        let reply = ClientMessage::Request {
            id: 4,
            cmd: Command::AddDraftItem {
                pr: acme7(),
                kind: DraftKind::Reply,
                anchor: None,
                body: "Agreed.".into(),
                thread: Some(ThreadRef {
                    id: "PRRT_1".into(),
                    author: "mona".into(),
                    path: Some("src/a.rs".into()),
                    line: Some(41),
                }),
            },
        };
        assert_eq!(
            wire(&reply),
            r#"{"type":"request","id":4,"cmd":{"add_draft_item":{"pr":"acme/widgets#7","kind":"reply","anchor":null,"body":"Agreed.","thread":{"id":"PRRT_1","author":"mona","path":"src/a.rs","line":41}}}}"#
        );
        let old: Command = serde_json::from_str(
            r#"{"add_draft_item":{"pr":"acme/widgets#7","kind":"general","anchor":null,"body":"x"}}"#,
        )
        .unwrap();
        assert!(matches!(old, Command::AddDraftItem { thread: None, .. }));

        let published = PublishResult {
            url: Some("u".into()),
            closed: false,
            unresolved: vec!["PRRT_2".into()],
            close_error: None,
        };
        assert_eq!(
            wire(&published),
            r#"{"url":"u","closed":false,"unresolved":["PRRT_2"]}"#
        );
        let all_resolved = PublishResult {
            unresolved: vec![],
            ..published
        };
        assert_eq!(wire(&all_resolved), r#"{"url":"u","closed":false}"#);
        let old: PublishResult = serde_json::from_str(r#"{"url":null,"closed":true}"#).unwrap();
        assert!(old.unresolved.is_empty());
        assert_eq!(old.close_error, None);
        let close_failed = PublishResult {
            url: Some("u".into()),
            closed: false,
            unresolved: vec!["PRRT_2".into()],
            close_error: Some("GitHub said no".into()),
        };
        assert_eq!(
            wire(&close_failed),
            r#"{"url":"u","closed":false,"unresolved":["PRRT_2"],"close_error":"GitHub said no"}"#
        );
    }

    #[test]
    fn review_view_new_fields_are_optional_on_the_wire() {
        let bare = serde_json::to_value(view()).unwrap();
        for key in ["checks", "conversation", "diff"] {
            assert!(bare.get(key).is_none(), "{key} is omitted when empty");
        }
        let back: ReviewView = serde_json::from_value(bare).unwrap();
        assert_eq!(back, view());

        let full = ReviewView {
            checks: Some(clusia_core::ChecksSummary {
                total: 2,
                passed: 2,
                failed: 0,
                pending: 0,
            }),
            conversation: Some(PrConversation::default()),
            diff: vec![FileDiff {
                path: "a.rs".into(),
                previous_path: None,
                status: "modified".into(),
                additions: 1,
                deletions: 0,
                patch: Some("@@ -1 +1 @@\n-a\n+b".into()),
            }],
            ..view()
        };
        let v = serde_json::to_value(&full).unwrap();
        assert_eq!(
            v["checks"].to_string(),
            r#"{"failed":0,"passed":2,"pending":0,"total":2}"#
        );
        assert_eq!(
            v["conversation"].to_string(),
            r#"{"comments":[],"review_threads":[],"reviews":[],"threads":[]}"#
        );
        assert_eq!(
            v["diff"].to_string(),
            r#"[{"additions":1,"deletions":0,"patch":"@@ -1 +1 @@\n-a\n+b","path":"a.rs","previous_path":null,"status":"modified"}]"#
        );
        round_trip(Reply::Review(Box::new(full)));
    }

    #[test]
    fn cached_review_wire_format() {
        let get = ClientMessage::Request {
            id: 5,
            cmd: Command::GetCachedReview { pr: acme7() },
        };
        assert_eq!(
            wire(&get),
            r#"{"type":"request","id":5,"cmd":{"get_cached_review":{"pr":"acme/widgets#7"}}}"#
        );
        let cached = ServerMessage::Response {
            id: 5,
            result: Outcome::Ok(Reply::Cached(Box::new(CachedReview {
                view: view(),
                fetched_at: 9,
            }))),
        };
        let text = wire(&cached);
        assert!(
            text.starts_with(
                r#"{"type":"response","id":5,"result":{"ok":{"cached":{"view":{"review":{"#
            ),
            "{text}"
        );
        assert!(
            text.ends_with(r#""viewer":"octo"},"fetched_at":9}}}}"#),
            "{text}"
        );
        round_trip(cached);
        round_trip(Command::GetCachedReview { pr: acme7() });
    }

    #[test]
    fn media_giphy_first_run_messages_wire_format() {
        let req = |id, cmd| wire(&ClientMessage::Request { id, cmd });
        assert_eq!(
            req(
                1,
                Command::FetchMedia {
                    url: "https://github.com/user-attachments/assets/a1".into()
                }
            ),
            r#"{"type":"request","id":1,"cmd":{"fetch_media":{"url":"https://github.com/user-attachments/assets/a1"}}}"#
        );
        assert_eq!(
            req(
                2,
                Command::SearchGifs {
                    query: "cat".into(),
                    offset: 24
                }
            ),
            r#"{"type":"request","id":2,"cmd":{"search_gifs":{"query":"cat","offset":24}}}"#
        );
        assert_eq!(
            req(3, Command::SetGiphyKey { key: "gk_x".into() }),
            r#"{"type":"request","id":3,"cmd":{"set_giphy_key":{"key":"gk_x"}}}"#
        );
        assert_eq!(
            req(4, Command::ClearGiphyKey),
            r#"{"type":"request","id":4,"cmd":"clear_giphy_key"}"#
        );
        assert_eq!(
            req(8, Command::GiphyKeyStatus),
            r#"{"type":"request","id":8,"cmd":"giphy_key_status"}"#
        );
        assert_eq!(
            wire(&ServerMessage::Response {
                id: 8,
                result: Outcome::Ok(Reply::GiphyKeyStatus(GiphyKeyStatus { configured: true })),
            }),
            r#"{"type":"response","id":8,"result":{"ok":{"giphy_key_status":{"configured":true}}}}"#
        );
        assert_eq!(
            req(5, Command::FirstRunStatus),
            r#"{"type":"request","id":5,"cmd":"first_run_status"}"#
        );
        let reply = |reply| {
            wire(&ServerMessage::Response {
                id: 6,
                result: Outcome::Ok(reply),
            })
        };
        assert_eq!(
            reply(Reply::Media(MediaFile {
                path: "/h/cache/media/ab.png".into(),
                kind: MediaKind::Png,
                bytes: 67
            })),
            r#"{"type":"response","id":6,"result":{"ok":{"media":{"path":"/h/cache/media/ab.png","kind":"png","bytes":67}}}}"#
        );
        assert_eq!(
            reply(Reply::Gifs(GifPage {
                items: vec![GifItem {
                    id: "g1".into(),
                    title: "Happy cat".into(),
                    preview_url: "https://media0.giphy.com/p.gif".into(),
                    url: "https://media0.giphy.com/d.gif".into(),
                    width: 200,
                    height: 150
                }],
                next_offset: Some(24)
            })),
            r#"{"type":"response","id":6,"result":{"ok":{"gifs":{"items":[{"id":"g1","title":"Happy cat","preview_url":"https://media0.giphy.com/p.gif","url":"https://media0.giphy.com/d.gif","width":200,"height":150}],"next_offset":24}}}}"#
        );
        assert_eq!(
            reply(Reply::FirstRun(FirstRun {
                github: GithubLogin::SignedIn {
                    login: "octo".into(),
                    scopes: vec!["repo".into()]
                },
                folders: vec![RepoFolder {
                    path: "~/Repos".into(),
                    exists: true,
                    repos: 3
                }],
                harnesses: vec![Harness {
                    kind: HarnessKind::ClaudeCode,
                    path: Some("/opt/homebrew/bin/claude".into()),
                    version: Some("2.0.1".into())
                }]
            })),
            r#"{"type":"response","id":6,"result":{"ok":{"first_run":{"github":{"state":"signed_in","login":"octo","scopes":["repo"]},"folders":[{"path":"~/Repos","exists":true,"repos":3}],"harnesses":[{"kind":"claude_code","path":"/opt/homebrew/bin/claude","version":"2.0.1"}]}}}}"#
        );
        for (github, text) in [
            (GithubLogin::SignedOut, r#"{"state":"signed_out"}"#),
            (GithubLogin::Unknown, r#"{"state":"unknown"}"#),
            (
                GithubLogin::Error {
                    message: "boom".into(),
                },
                r#"{"state":"error","message":"boom"}"#,
            ),
        ] {
            assert_eq!(wire(&github), text);
        }
        assert_eq!(
            wire(&ServerMessage::Response {
                id: 7,
                result: Outcome::Err(ProtocolError::new(ErrorCode::Refused, "svg is not shown")),
            }),
            r#"{"type":"response","id":7,"result":{"err":{"code":"refused","message":"svg is not shown"}}}"#
        );
        assert_eq!(wire(&ErrorCode::NotConfigured), r#""not_configured""#);
        assert_eq!(
            wire(&ServerMessage::Event {
                topic: topics::CONFIG.into(),
                event: Event::GiphyKeyChanged
            }),
            r#"{"type":"event","topic":"config","event":"giphy_key_changed"}"#
        );
    }

    #[test]
    fn profile_messages_wire_format_and_round_trip() {
        let request = Command::GetProfile {
            login: "octo".into(),
        };
        assert_eq!(
            wire(&ClientMessage::Request {
                id: 1,
                cmd: request.clone()
            }),
            r#"{"type":"request","id":1,"cmd":{"get_profile":{"login":"octo"}}}"#
        );
        round_trip(request);
        let profile = Profile {
            login: "octo".into(),
            name: Some("Octo Cat".into()),
            company: None,
            bio: Some("Builds things".into()),
            avatar_url: None,
        };
        assert_eq!(
            wire(&ServerMessage::Response {
                id: 2,
                result: Outcome::Ok(Reply::Profile(profile.clone()))
            }),
            r#"{"type":"response","id":2,"result":{"ok":{"profile":{"login":"octo","name":"Octo Cat","bio":"Builds things"}}}}"#
        );
        round_trip(Reply::Profile(profile));
    }

    #[test]
    fn media_giphy_first_run_messages_round_trip() {
        round_trip(Command::FetchMedia { url: "u".into() });
        round_trip(Command::SearchGifs {
            query: String::new(),
            offset: 0,
        });
        round_trip(Command::SetGiphyKey { key: "k".into() });
        round_trip(Command::ClearGiphyKey);
        round_trip(Command::FirstRunStatus);
        round_trip(Command::GiphyKeyStatus);
        round_trip(Reply::GiphyKeyStatus(GiphyKeyStatus { configured: false }));
        round_trip(Reply::Media(MediaFile {
            path: "p".into(),
            kind: MediaKind::Gif,
            bytes: 1,
        }));
        round_trip(Reply::Gifs(GifPage {
            items: vec![],
            next_offset: None,
        }));
        round_trip(Reply::FirstRun(FirstRun {
            github: GithubLogin::Unknown,
            folders: vec![],
            harnesses: vec![Harness {
                kind: HarnessKind::Codex,
                path: None,
                version: None,
            }],
        }));
        round_trip(Event::GiphyKeyChanged);
        round_trip(Event::ActivityChanged);
    }

    #[test]
    fn the_giphy_key_never_shows_in_debug() {
        let msg = Command::SetGiphyKey {
            key: "gk_supersecret".into(),
        };
        let dbg = format!("{msg:?}");
        assert!(!dbg.contains("supersecret"), "{dbg}");
    }

    #[test]
    fn notify_and_install_messages_wire_format() {
        let notify = ServerMessage::Event {
            topic: topics::TRAY.into(),
            event: Event::Notify {
                id: "n1".into(),
                title: "Review requested".into(),
                subtitle: "acme/widgets #7".into(),
                body: "@octo asked you to review".into(),
                sound: Some("leaf".into()),
                open: OpenTarget::Review {
                    pr: acme7(),
                    thread: Some("PRRT_1".into()),
                },
                time_sensitive: false,
                kind: Some(EventKind::ReviewRequested),
            },
        };
        assert_eq!(
            wire(&notify),
            r#"{"type":"event","topic":"tray","event":{"notify":{"id":"n1","title":"Review requested","subtitle":"acme/widgets #7","body":"@octo asked you to review","sound":"leaf","open":{"review":{"pr":"acme/widgets#7","thread":"PRRT_1"}},"kind":"review_requested"}}}"#
        );
        let silent = Event::Notify {
            id: "n2".into(),
            title: "t".into(),
            subtitle: String::new(),
            body: "b".into(),
            sound: None,
            open: OpenTarget::Config { page: "git".into() },
            time_sensitive: false,
            kind: None,
        };
        assert_eq!(
            wire(&silent),
            r#"{"notify":{"id":"n2","title":"t","subtitle":"","body":"b","sound":null,"open":{"config":{"page":"git"}}}}"#
        );
        let focus_override = Event::Notify {
            id: "n3".into(),
            title: "t".into(),
            subtitle: String::new(),
            body: "b".into(),
            sound: None,
            open: OpenTarget::Home { pr: None },
            time_sensitive: true,
            kind: None,
        };
        assert_eq!(
            wire(&focus_override),
            r#"{"notify":{"id":"n3","title":"t","subtitle":"","body":"b","sound":null,"open":{"home":{}},"time_sensitive":true}}"#
        );
        let old_notify: Event = serde_json::from_str(
            r#"{"notify":{"id":"n2","title":"t","subtitle":"","body":"b","sound":null,"open":{"config":{"page":"git"}}}}"#,
        )
        .unwrap();
        assert!(matches!(
            old_notify,
            Event::Notify {
                time_sensitive: false,
                kind: None,
                ..
            }
        ));
        assert_eq!(wire(&OpenTarget::Home { pr: None }), r#"{"home":{}}"#);
        assert_eq!(
            wire(&OpenTarget::Home { pr: Some(acme7()) }),
            r#"{"home":{"pr":"acme/widgets#7"}}"#
        );
        assert_eq!(
            wire(&OpenTarget::Review {
                pr: acme7(),
                thread: None
            }),
            r#"{"review":{"pr":"acme/widgets#7"}}"#
        );
        assert_eq!(
            wire(&Event::InboxChanged { unseen: 3 }),
            r#"{"inbox_changed":{"unseen":3}}"#
        );

        let req = |cmd| wire(&ClientMessage::Request { id: 1, cmd });
        assert_eq!(
            req(Command::NotificationPermission {
                status: PermissionStatus::NotDetermined
            }),
            r#"{"type":"request","id":1,"cmd":{"notification_permission":{"status":"not_determined"}}}"#
        );
        assert_eq!(
            req(Command::TestNotification),
            r#"{"type":"request","id":1,"cmd":"test_notification"}"#
        );
        assert_eq!(
            req(Command::SetStartAtLogin { on: false }),
            r#"{"type":"request","id":1,"cmd":{"set_start_at_login":{"on":false}}}"#
        );
        assert_eq!(
            req(Command::GetInbox),
            r#"{"type":"request","id":1,"cmd":"get_inbox"}"#
        );
        assert_eq!(
            req(Command::MarkInboxSeen {
                ids: vec!["n1".into()]
            }),
            r#"{"type":"request","id":1,"cmd":{"mark_inbox_seen":{"ids":["n1"]}}}"#
        );

        let inbox = Reply::Inbox(vec![InboxItem {
            id: "n1".into(),
            kind: EventKind::ReviewRequested,
            pr: Some(acme7()),
            title: "Review requested".into(),
            body: "b".into(),
            at: 100,
            seen: false,
        }]);
        assert_eq!(
            wire(&ServerMessage::Response {
                id: 2,
                result: Outcome::Ok(inbox)
            }),
            r#"{"type":"response","id":2,"result":{"ok":{"inbox":[{"id":"n1","kind":"review_requested","pr":"acme/widgets#7","title":"Review requested","body":"b","at":100,"seen":false}]}}}"#
        );
        for (status, text) in [
            (PermissionStatus::Allowed, r#""allowed""#),
            (PermissionStatus::Denied, r#""denied""#),
            (PermissionStatus::NotDetermined, r#""not_determined""#),
            (PermissionStatus::Provisional, r#""provisional""#),
        ] {
            assert_eq!(wire(&status), text);
        }
        assert_eq!(PermissionStatus::default(), PermissionStatus::NotDetermined);
    }

    #[test]
    fn notify_and_install_messages_round_trip() {
        round_trip(Event::InboxChanged { unseen: 0 });
        round_trip(Event::Notify {
            id: "n".into(),
            title: "t".into(),
            subtitle: "s".into(),
            body: "b".into(),
            sound: Some("tick".into()),
            open: OpenTarget::Home { pr: Some(acme7()) },
            time_sensitive: false,
            kind: Some(EventKind::Mentioned),
        });
        round_trip(Event::Notify {
            id: "n".into(),
            title: "t".into(),
            subtitle: String::new(),
            body: "b".into(),
            sound: None,
            open: OpenTarget::Home { pr: None },
            time_sensitive: true,
            kind: None,
        });
        for cmd in [
            Command::TestNotification,
            Command::GetInbox,
            Command::SetStartAtLogin { on: true },
            Command::MarkInboxSeen { ids: vec![] },
            Command::NotificationPermission {
                status: PermissionStatus::Denied,
            },
            Command::GetNotificationState,
            Command::NotificationOutcome {
                report: DeliveryReport {
                    id: "test-1".into(),
                    kind: "test".into(),
                    pr: Some(acme7()),
                    posted: false,
                    reason: Some("permission denied".into()),
                    at: 5,
                },
            },
        ] {
            round_trip(ClientMessage::Request { id: 1, cmd });
        }
        round_trip(Reply::NotificationState(NotificationState {
            permission: PermissionStatus::Provisional,
            permission_reported: true,
            tray_running: false,
            follow_focus: true,
            quiet_hours: QuietHours {
                enabled: true,
                from: "19:00".into(),
                to: "09:00".into(),
                now: false,
            },
            waiting: 1,
            last_posted: None,
            last_refused: Some(DeliveryReport {
                id: "n".into(),
                kind: "mentioned".into(),
                pr: None,
                posted: false,
                reason: None,
                at: 1,
            }),
        }));
    }

    #[test]
    fn older_daemons_and_caches_omit_the_new_fields() {
        let status: DaemonStatus = serde_json::from_str(
            r#"{"version":"0.1.0","pid":1,"uptime_secs":2,"clients":0,"socket":"/s"}"#,
        )
        .unwrap();
        assert_eq!(
            status.notifications_permission,
            PermissionStatus::NotDetermined
        );
        let review: clusia_core::ReviewInfo = serde_json::from_str(
            r#"{"id":1,"author":"ana","state":"APPROVED","body":"","submitted_at":null,"url":"u"}"#,
        )
        .unwrap();
        assert_eq!(review.commit_id, None);
        let with_commit = clusia_core::ReviewInfo {
            commit_id: Some("abc123".into()),
            ..review
        };
        assert!(wire(&with_commit).ends_with(r#""url":"u","commit_id":"abc123"}"#));
        let without = clusia_core::ReviewInfo {
            commit_id: None,
            ..with_commit
        };
        assert!(wire(&without).ends_with(r#""url":"u"}"#));
    }

    fn acme() -> PrRef {
        "acme/widgets#7".parse().unwrap()
    }

    fn suggestion() -> Suggestion {
        Suggestion {
            id: "sug-0123456789ab".into(),
            file: "src/auth/store.rs".into(),
            line: Some(44),
            start_line: None,
            end_line: None,
            body: "Check the expiry.".into(),
        }
    }

    #[test]
    fn agent_messages_wire_format() {
        let request = |cmd| wire(&ClientMessage::Request { id: 4, cmd });
        assert_eq!(
            request(Command::AgentSend {
                pr: acme(),
                text: "is the expiry checked?".into()
            }),
            r#"{"type":"request","id":4,"cmd":{"agent_send":{"pr":"acme/widgets#7","text":"is the expiry checked?"}}}"#
        );
        assert_eq!(
            request(Command::AgentCancel { pr: acme() }),
            r#"{"type":"request","id":4,"cmd":{"agent_cancel":{"pr":"acme/widgets#7"}}}"#
        );
        assert_eq!(
            request(Command::AcceptSuggestion {
                pr: acme(),
                id: "sug-1".into(),
                body: None
            }),
            r#"{"type":"request","id":4,"cmd":{"accept_suggestion":{"pr":"acme/widgets#7","id":"sug-1","body":null}}}"#
        );
        assert_eq!(
            request(Command::AcceptSuggestion {
                pr: acme(),
                id: "sug-1".into(),
                body: Some("Better text".into())
            }),
            r#"{"type":"request","id":4,"cmd":{"accept_suggestion":{"pr":"acme/widgets#7","id":"sug-1","body":"Better text"}}}"#
        );
        assert_eq!(
            request(Command::DismissSuggestion {
                pr: acme(),
                id: "sug-1".into()
            }),
            r#"{"type":"request","id":4,"cmd":{"dismiss_suggestion":{"pr":"acme/widgets#7","id":"sug-1"}}}"#
        );
        assert_eq!(
            request(Command::GetAgentLog { pr: acme() }),
            r#"{"type":"request","id":4,"cmd":{"get_agent_log":{"pr":"acme/widgets#7"}}}"#
        );
        assert_eq!(
            request(Command::HarnessProbe),
            r#"{"type":"request","id":4,"cmd":"harness_probe"}"#
        );
        let old: Command =
            serde_json::from_str(r#"{"accept_suggestion":{"pr":"acme/widgets#7","id":"sug-1"}}"#)
                .unwrap();
        assert_eq!(
            old,
            Command::AcceptSuggestion {
                pr: acme(),
                id: "sug-1".into(),
                body: None
            },
            "body is optional on the wire"
        );
    }

    #[test]
    fn agent_turn_reply_wire_format() {
        assert_eq!(
            wire(&ServerMessage::Response {
                id: 4,
                result: Outcome::Ok(Reply::AgentTurn { turn: 3 }),
            }),
            r#"{"type":"response","id":4,"result":{"ok":{"agent_turn":{"turn":3}}}}"#
        );
        assert_eq!(
            wire(&ServerMessage::Response {
                id: 4,
                result: Outcome::Err(ProtocolError::new(
                    ErrorCode::Busy,
                    AgentErrorKind::Busy.message_for("Claude Code", "")
                )),
            }),
            r#"{"type":"response","id":4,"result":{"err":{"code":"busy","message":"The agent is busy: wait for the current turn"}}}"#
        );
    }

    #[test]
    fn agent_events_wire_format() {
        let event = |event| {
            wire(&ServerMessage::Event {
                topic: topics::AGENT.into(),
                event,
            })
        };
        assert_eq!(topics::AGENT, "agent");
        assert_eq!(
            event(Event::AgentChunk {
                pr: acme(),
                turn: 1,
                text: "Hi".into()
            }),
            r#"{"type":"event","topic":"agent","event":{"agent_chunk":{"pr":"acme/widgets#7","turn":1,"text":"Hi"}}}"#
        );
        assert_eq!(
            event(Event::AgentToolUse {
                pr: acme(),
                turn: 1,
                summary: "Read src/auth/store.rs".into()
            }),
            r#"{"type":"event","topic":"agent","event":{"agent_tool_use":{"pr":"acme/widgets#7","turn":1,"summary":"Read src/auth/store.rs"}}}"#
        );
        assert_eq!(
            event(Event::AgentDenied {
                pr: acme(),
                turn: 1,
                tool: "Bash".into(),
                detail: "cargo --version".into()
            }),
            r#"{"type":"event","topic":"agent","event":{"agent_denied":{"pr":"acme/widgets#7","turn":1,"tool":"Bash","detail":"cargo --version"}}}"#
        );
        assert_eq!(
            event(Event::AgentSuggestion {
                pr: acme(),
                turn: 1,
                suggestion: suggestion()
            }),
            r#"{"type":"event","topic":"agent","event":{"agent_suggestion":{"pr":"acme/widgets#7","turn":1,"suggestion":{"id":"sug-0123456789ab","file":"src/auth/store.rs","line":44,"body":"Check the expiry."}}}}"#
        );
        assert_eq!(
            event(Event::AgentDone {
                pr: acme(),
                turn: 1,
                duration_ms: 6000
            }),
            r#"{"type":"event","topic":"agent","event":{"agent_done":{"pr":"acme/widgets#7","turn":1,"duration_ms":6000}}}"#
        );
        assert_eq!(
            event(Event::AgentError {
                pr: acme(),
                turn: 2,
                kind: AgentErrorKind::NotSignedIn,
                message: "Run `claude` once in a terminal".into()
            }),
            r#"{"type":"event","topic":"agent","event":{"agent_error":{"pr":"acme/widgets#7","turn":2,"kind":"not_signed_in","message":"Run `claude` once in a terminal"}}}"#
        );
        assert_eq!(
            event(Event::SessionState {
                pr: acme(),
                state: SessionStateKind::Queued
            }),
            r#"{"type":"event","topic":"agent","event":{"session_state":{"pr":"acme/widgets#7","state":"queued"}}}"#
        );
    }

    #[test]
    fn agent_log_and_probe_wire_format() {
        let ok = |reply| {
            wire(&ServerMessage::Response {
                id: 5,
                result: Outcome::Ok(reply),
            })
        };
        assert_eq!(
            ok(Reply::AgentLog(vec![
                AgentLogEntry::User {
                    at: 100,
                    turn: 1,
                    text: "hi".into()
                },
                AgentLogEntry::Suggestion {
                    at: 101,
                    turn: 1,
                    suggestion: Suggestion {
                        line: None,
                        start_line: Some(40),
                        end_line: Some(44),
                        ..suggestion()
                    }
                },
                AgentLogEntry::Error {
                    at: 102,
                    turn: 1,
                    kind: AgentErrorKind::UsageLimit,
                    message: "limit".into()
                },
            ])),
            r#"{"type":"response","id":5,"result":{"ok":{"agent_log":[{"type":"user","at":100,"turn":1,"text":"hi"},{"type":"suggestion","at":101,"turn":1,"suggestion":{"id":"sug-0123456789ab","file":"src/auth/store.rs","start_line":40,"end_line":44,"body":"Check the expiry."}},{"type":"error","at":102,"turn":1,"kind":"usage_limit","message":"limit"}]}}}"#
        );
        assert_eq!(
            ok(Reply::Probe(ProbeResult {
                ok: true,
                version: Some("2.1.294 (Claude Code)".into()),
                program: "claude".into(),
                elapsed_ms: 410,
                error: None,
                harness: "Claude Code".into(),
                signed_in: None,
                account: None,
            })),
            r#"{"type":"response","id":5,"result":{"ok":{"probe":{"ok":true,"version":"2.1.294 (Claude Code)","program":"claude","elapsed_ms":410,"error":null,"harness":"Claude Code"}}}}"#
        );
        assert_eq!(
            ok(Reply::Probe(ProbeResult {
                ok: true,
                version: Some("0.162.1".into()),
                program: "codex".into(),
                elapsed_ms: 400,
                error: None,
                harness: "Codex".into(),
                signed_in: Some(true),
                account: Some("Logged in using ChatGPT".into()),
            })),
            r#"{"type":"response","id":5,"result":{"ok":{"probe":{"ok":true,"version":"0.162.1","program":"codex","elapsed_ms":400,"error":null,"harness":"Codex","signed_in":true,"account":"Logged in using ChatGPT"}}}}"#
        );
        let old: ProbeResult = serde_json::from_str(
            r#"{"ok":true,"version":"2.1.294","program":"claude","elapsed_ms":1,"error":null}"#,
        )
        .unwrap();
        assert_eq!(
            (old.harness.as_str(), old.signed_in, old.account),
            ("", None, None)
        );
    }

    #[test]
    fn agent_enums_use_snake_case_and_read_aloud() {
        let kinds = [
            (AgentErrorKind::NotInstalled, "not_installed"),
            (AgentErrorKind::NotSignedIn, "not_signed_in"),
            (AgentErrorKind::UsageLimit, "usage_limit"),
            (AgentErrorKind::Crashed, "crashed"),
            (AgentErrorKind::Interrupted, "interrupted"),
            (AgentErrorKind::Unparsed, "unparsed"),
            (AgentErrorKind::Busy, "busy"),
        ];
        for (kind, name) in kinds {
            assert_eq!(wire(&kind), format!("\"{name}\""));
            assert!(!kind.message_for("Claude Code", "hint").is_empty());
        }
        let said = |kind: AgentErrorKind, name: &str| kind.message_for(name, "Run `x` once");
        assert_eq!(
            said(AgentErrorKind::NotInstalled, "Claude Code"),
            "Install Claude Code or set its path"
        );
        assert_eq!(
            said(AgentErrorKind::NotInstalled, "Codex"),
            "Install Codex or set its path"
        );
        assert_eq!(said(AgentErrorKind::NotSignedIn, "Codex"), "Run `x` once");
        assert_eq!(
            said(AgentErrorKind::UsageLimit, "Codex"),
            "Codex reached its usage limit"
        );
        assert_eq!(
            said(AgentErrorKind::Crashed, "Codex"),
            "Codex stopped unexpectedly"
        );
        assert_eq!(
            said(AgentErrorKind::Unparsed, "Codex"),
            "Codex answered in a format Clúsia does not know"
        );
        for (state, name) in [
            (SessionStateKind::None, "none"),
            (SessionStateKind::Ready, "ready"),
            (SessionStateKind::Running, "running"),
            (SessionStateKind::Queued, "queued"),
        ] {
            assert_eq!(wire(&state), format!("\"{name}\""));
        }
        assert_eq!(wire(&ErrorCode::Busy), r#""busy""#);
    }

    #[test]
    fn every_agent_message_round_trips() {
        for cmd in [
            Command::AgentSend {
                pr: acme(),
                text: "t".into(),
            },
            Command::AgentCancel { pr: acme() },
            Command::AcceptSuggestion {
                pr: acme(),
                id: "s".into(),
                body: Some("b".into()),
            },
            Command::DismissSuggestion {
                pr: acme(),
                id: "s".into(),
            },
            Command::GetAgentLog { pr: acme() },
            Command::HarnessProbe,
        ] {
            round_trip(ClientMessage::Request { id: 1, cmd });
        }
        for event in [
            Event::AgentChunk {
                pr: acme(),
                turn: 1,
                text: "t".into(),
            },
            Event::AgentSuggestion {
                pr: acme(),
                turn: 1,
                suggestion: suggestion(),
            },
            Event::AgentError {
                pr: acme(),
                turn: 1,
                kind: AgentErrorKind::Crashed,
                message: "m".into(),
            },
            Event::SessionState {
                pr: acme(),
                state: SessionStateKind::None,
            },
        ] {
            round_trip(ServerMessage::Event {
                topic: topics::AGENT.into(),
                event,
            });
        }
        for reply in [
            Reply::AgentTurn { turn: 9 },
            Reply::AgentLog(vec![AgentLogEntry::Done {
                at: 1,
                turn: 1,
                duration_ms: 2,
            }]),
            Reply::Probe(ProbeResult {
                ok: false,
                version: None,
                program: "claude".into(),
                elapsed_ms: 3,
                error: Some("not found".into()),
                harness: "Claude Code".into(),
                signed_in: None,
                account: None,
            }),
        ] {
            round_trip(ServerMessage::Response {
                id: 2,
                result: Outcome::Ok(reply),
            });
        }
    }

    #[test]
    fn permission_messages_wire_format() {
        let request = |cmd| wire(&ClientMessage::Request { id: 4, cmd });
        assert_eq!(
            request(Command::PermissionAsk {
                pr: acme(),
                turn: 3,
                tool: "Bash".into(),
                input: serde_json::json!({"command": "cargo test"}),
            }),
            r#"{"type":"request","id":4,"cmd":{"permission_ask":{"pr":"acme/widgets#7","turn":3,"tool":"Bash","input":{"command":"cargo test"}}}}"#
        );
        assert_eq!(
            request(Command::PermissionAnswer {
                id: "perm-1".into(),
                answer: PermissionAnswerKind::Review,
            }),
            r#"{"type":"request","id":4,"cmd":{"permission_answer":{"id":"perm-1","answer":"review"}}}"#
        );
        assert_eq!(
            request(Command::RevokeRule {
                pr: acme(),
                rule: "Bash(cargo test:*)".into(),
            }),
            r#"{"type":"request","id":4,"cmd":{"revoke_rule":{"pr":"acme/widgets#7","rule":"Bash(cargo test:*)"}}}"#
        );
        assert_eq!(
            request(Command::GetRules { pr: acme() }),
            r#"{"type":"request","id":4,"cmd":{"get_rules":{"pr":"acme/widgets#7"}}}"#
        );
        assert_eq!(
            request(Command::GetPermissions { pr: acme() }),
            r#"{"type":"request","id":4,"cmd":{"get_permissions":{"pr":"acme/widgets#7"}}}"#
        );
        assert_eq!(
            request(Command::HoldReview {
                pr: acme(),
                held: true,
            }),
            r#"{"type":"request","id":4,"cmd":{"hold_review":{"pr":"acme/widgets#7","held":true}}}"#
        );
        let reply = |reply| {
            wire(&ServerMessage::Response {
                id: 4,
                result: Outcome::Ok(reply),
            })
        };
        assert_eq!(
            reply(Reply::PermissionDecision {
                allow: true,
                message: None
            }),
            r#"{"type":"response","id":4,"result":{"ok":{"permission_decision":{"allow":true}}}}"#
        );
        assert_eq!(
            reply(Reply::PermissionDecision {
                allow: false,
                message: Some("The reviewer said no.".into())
            }),
            r#"{"type":"response","id":4,"result":{"ok":{"permission_decision":{"allow":false,"message":"The reviewer said no."}}}}"#
        );
        assert_eq!(
            reply(Reply::Rules(vec!["Edit".into()])),
            r#"{"type":"response","id":4,"result":{"ok":{"rules":["Edit"]}}}"#
        );
        assert_eq!(
            reply(Reply::Permissions(vec![PermissionRequest {
                id: "perm-1".into(),
                pr: acme(),
                turn: 3,
                tool: "Edit".into(),
                summary: "src/lib.rs".into(),
                reason: None,
                prefix: Some("Edit".into()),
                sandbox: false,
                deadline: 5,
                detail: Some("a\n→\nb".into()),
                origin: TurnOrigin::Chat,
            }])),
            r#"{"type":"response","id":4,"result":{"ok":{"permissions":[{"id":"perm-1","pr":"acme/widgets#7","turn":3,"tool":"Edit","summary":"src/lib.rs","reason":null,"prefix":"Edit","sandbox":false,"deadline":5,"detail":"a\n→\nb"}]}}}"#
        );
    }

    #[test]
    fn permission_events_wire_format() {
        let event = |event| {
            wire(&ServerMessage::Event {
                topic: topics::AGENT.into(),
                event,
            })
        };
        assert_eq!(
            event(Event::PermissionRequested {
                id: "perm-1".into(),
                pr: acme(),
                turn: 3,
                tool: "Bash".into(),
                summary: "cargo test -p clusia-core".into(),
                reason: Some("To check the expiry test.".into()),
                prefix: Some("cargo test".into()),
                sandbox: true,
                deadline: 1_760_000_120_000,
                detail: None,
                origin: TurnOrigin::Chat,
            }),
            r#"{"type":"event","topic":"agent","event":{"permission_requested":{"id":"perm-1","pr":"acme/widgets#7","turn":3,"tool":"Bash","summary":"cargo test -p clusia-core","reason":"To check the expiry test.","prefix":"cargo test","sandbox":true,"deadline":1760000120000,"detail":null}}}"#
        );
        assert_eq!(
            event(Event::PermissionResolved {
                id: "perm-1".into(),
                pr: acme(),
                tool: "Bash".into(),
                summary: "cargo test".into(),
                outcome: PermissionOutcome::AllowedForReview,
                origin: TurnOrigin::Chat,
            }),
            r#"{"type":"event","topic":"agent","event":{"permission_resolved":{"id":"perm-1","pr":"acme/widgets#7","tool":"Bash","summary":"cargo test","outcome":"allowed_for_review"}}}"#
        );
        assert_eq!(
            event(Event::RulesChanged {
                pr: acme(),
                rules: vec!["Bash(cargo test:*)".into()],
            }),
            r#"{"type":"event","topic":"agent","event":{"rules_changed":{"pr":"acme/widgets#7","rules":["Bash(cargo test:*)"]}}}"#
        );
    }

    fn finding() -> Finding {
        Finding {
            id: "0123456789abcdef".into(),
            kind: CheckKind::Security,
            area: "security".into(),
            severity: Some(clusia_core::Severity::High),
            title: "Token written to the log".into(),
            file: "src/auth/store.rs".into(),
            line: Some(52),
            start_line: None,
            end_line: None,
            body: "The token is logged.".into(),
            comment: "Do not log the token.".into(),
            code: None,
            anchored: true,
        }
    }

    fn check_result() -> CheckResult {
        CheckResult {
            kind: CheckKind::Security,
            head: "a".repeat(40),
            files: 7,
            findings: vec![finding()],
            passes: vec![Pass {
                area: "security".into(),
                text: "Inputs are escaped.".into(),
                place: Some("src/a.rs".into()),
            }],
            unreadable: 0,
            areas: Vec::new(),
            at: 1_700_000_000,
        }
    }

    #[test]
    fn check_commands_wire_format() {
        let request = |cmd| wire(&ClientMessage::Request { id: 5, cmd });
        assert_eq!(
            request(Command::RunCheck {
                pr: acme(),
                kind: CheckKind::Security,
            }),
            r#"{"type":"request","id":5,"cmd":{"run_check":{"pr":"acme/widgets#7","kind":"security"}}}"#
        );
        assert_eq!(
            request(Command::StopCheck {
                pr: acme(),
                kind: CheckKind::Audit,
            }),
            r#"{"type":"request","id":5,"cmd":{"stop_check":{"pr":"acme/widgets#7","kind":"audit"}}}"#
        );
        assert_eq!(
            request(Command::GetChecks { pr: acme() }),
            r#"{"type":"request","id":5,"cmd":{"get_checks":{"pr":"acme/widgets#7"}}}"#
        );
        assert_eq!(
            request(Command::AcceptFinding {
                pr: acme(),
                id: "0123456789abcdef".into(),
                body: Some("Edited.".into()),
            }),
            r#"{"type":"request","id":5,"cmd":{"accept_finding":{"pr":"acme/widgets#7","id":"0123456789abcdef","body":"Edited."}}}"#
        );
        assert_eq!(
            request(Command::DismissFinding {
                pr: acme(),
                id: "0123456789abcdef".into(),
            }),
            r#"{"type":"request","id":5,"cmd":{"dismiss_finding":{"pr":"acme/widgets#7","id":"0123456789abcdef"}}}"#
        );
        let bare: ClientMessage = serde_json::from_str(
            r#"{"type":"request","id":5,"cmd":{"accept_finding":{"pr":"acme/widgets#7","id":"x"}}}"#,
        )
        .unwrap();
        assert_eq!(
            bare,
            ClientMessage::Request {
                id: 5,
                cmd: Command::AcceptFinding {
                    pr: acme(),
                    id: "x".into(),
                    body: None
                }
            }
        );
    }

    #[test]
    fn check_replies_and_events_wire_format() {
        let reply = |reply| {
            wire(&ServerMessage::Response {
                id: 5,
                result: Outcome::Ok(reply),
            })
        };
        assert_eq!(
            reply(Reply::Checks {
                results: Vec::new(),
                states: vec![
                    CheckStatus {
                        kind: CheckKind::Security,
                        state: CheckState::Running {
                            activity: Some("Reading src/a.rs".into()),
                        },
                    },
                    CheckStatus {
                        kind: CheckKind::Audit,
                        state: CheckState::Failed {
                            message: "ran past its limit".into(),
                        },
                    },
                ],
                accepted: vec!["a1".into()],
                dismissed: Vec::new(),
            }),
            r#"{"type":"response","id":5,"result":{"ok":{"checks":{"results":[],"states":[{"kind":"security","state":{"running":{"activity":"Reading src/a.rs"}}},{"kind":"audit","state":{"failed":{"message":"ran past its limit"}}}],"accepted":["a1"],"dismissed":[]}}}}"#
        );
        for (state, text) in [
            (CheckState::NotRun, r#""not_run""#),
            (CheckState::Waiting, r#""waiting""#),
            (CheckState::Done, r#""done""#),
            (CheckState::Stale, r#""stale""#),
        ] {
            assert_eq!(wire(&state), text);
        }
        let event = |event| {
            wire(&ServerMessage::Event {
                topic: topics::AGENT.into(),
                event,
            })
        };
        assert_eq!(
            event(Event::CheckState {
                pr: acme(),
                kind: CheckKind::Audit,
                state: CheckState::Waiting,
            }),
            r#"{"type":"event","topic":"agent","event":{"check_state":{"pr":"acme/widgets#7","kind":"audit","state":"waiting"}}}"#
        );
        assert_eq!(
            event(Event::FindingSettled {
                pr: acme(),
                id: "a1".into(),
                accepted: true,
            }),
            r#"{"type":"event","topic":"agent","event":{"finding_settled":{"pr":"acme/widgets#7","id":"a1","accepted":true}}}"#
        );
        assert_eq!(
            event(Event::CheckPass {
                pr: acme(),
                kind: CheckKind::Audit,
                pass: Pass {
                    area: "tests".into(),
                    text: "Covered.".into(),
                    place: None,
                },
            }),
            r#"{"type":"event","topic":"agent","event":{"check_pass":{"pr":"acme/widgets#7","kind":"audit","pass":{"area":"tests","text":"Covered.","where":null}}}}"#
        );
    }

    #[test]
    fn check_events_with_findings_round_trip() {
        round_trip(Event::CheckFinding {
            pr: acme(),
            kind: CheckKind::Security,
            finding: finding(),
        });
        round_trip(Event::CheckDone {
            pr: acme(),
            kind: CheckKind::Security,
            result: check_result(),
        });
        round_trip(Reply::Checks {
            results: vec![check_result()],
            states: Vec::new(),
            accepted: Vec::new(),
            dismissed: vec!["0123456789abcdef".into()],
        });
    }

    #[test]
    fn a_permission_request_names_who_asked() {
        let request = |origin| Event::PermissionRequested {
            id: "perm-1".into(),
            pr: acme(),
            turn: 4,
            tool: "Bash".into(),
            summary: "cargo test".into(),
            reason: None,
            prefix: None,
            sandbox: true,
            deadline: 5,
            detail: None,
            origin,
        };
        let chat = serde_json::to_string(&request(TurnOrigin::Chat)).unwrap();
        assert!(
            !chat.contains("origin"),
            "a chat request reads as before: {chat}"
        );
        let security = serde_json::to_string(&request(TurnOrigin::Security)).unwrap();
        assert!(security.ends_with(r#""origin":"security"}}"#), "{security}");
        for origin in [TurnOrigin::Chat, TurnOrigin::Security, TurnOrigin::Audit] {
            round_trip(request(origin));
        }
        assert_eq!(TurnOrigin::default(), TurnOrigin::Chat);
        assert_eq!(TurnOrigin::from(CheckKind::Audit), TurnOrigin::Audit);
    }

    #[test]
    fn a_resolved_request_names_who_asked_unless_it_was_the_chat() {
        let resolved = |origin| Event::PermissionResolved {
            id: "perm-1".into(),
            pr: acme(),
            tool: "Bash".into(),
            summary: "cargo test".into(),
            outcome: PermissionOutcome::Cancelled,
            origin,
        };
        let chat = serde_json::to_string(&resolved(TurnOrigin::Chat)).unwrap();
        assert!(!chat.contains("origin"), "{chat}");
        let audit = serde_json::to_string(&resolved(TurnOrigin::Audit)).unwrap();
        assert!(audit.ends_with(r#""origin":"audit"}}"#), "{audit}");
        for origin in [TurnOrigin::Chat, TurnOrigin::Security, TurnOrigin::Audit] {
            round_trip(resolved(origin));
        }
        let old: Event = serde_json::from_str(
            r#"{"permission_resolved":{"id":"p","pr":"acme/widgets#7","tool":"Bash","summary":"ls","outcome":"allowed"}}"#,
        )
        .unwrap();
        assert_eq!(
            old,
            Event::PermissionResolved {
                id: "p".into(),
                pr: acme(),
                tool: "Bash".into(),
                summary: "ls".into(),
                outcome: PermissionOutcome::Allowed,
                origin: TurnOrigin::Chat,
            }
        );
    }

    #[test]
    fn a_check_log_line_wire_format() {
        let entry = AgentLogEntry::Check {
            at: 10,
            turn: 5,
            kind: CheckKind::Security,
            state: "running".into(),
        };
        assert_eq!(
            wire(&entry),
            r#"{"type":"check","at":10,"turn":5,"kind":"security","state":"running"}"#
        );
        round_trip(entry);
    }

    #[test]
    fn permission_enums_and_log_line_wire_format() {
        for (kind, text) in [
            (PermissionAnswerKind::Once, "once"),
            (PermissionAnswerKind::Review, "review"),
            (PermissionAnswerKind::Deny, "deny"),
        ] {
            assert_eq!(wire(&kind), format!("\"{text}\""));
        }
        for (outcome, text) in [
            (PermissionOutcome::Allowed, "allowed"),
            (PermissionOutcome::AllowedForReview, "allowed_for_review"),
            (PermissionOutcome::Denied, "denied"),
            (PermissionOutcome::Expired, "expired"),
            (PermissionOutcome::Cancelled, "cancelled"),
        ] {
            assert_eq!(wire(&outcome), format!("\"{text}\""));
        }
        assert_eq!(
            wire(&ServerMessage::Response {
                id: 5,
                result: Outcome::Ok(Reply::AgentLog(vec![AgentLogEntry::Permission {
                    at: 100,
                    turn: 1,
                    tool: "Bash".into(),
                    summary: "cargo test".into(),
                    outcome: PermissionOutcome::Expired,
                }]))
            }),
            r#"{"type":"response","id":5,"result":{"ok":{"agent_log":[{"type":"permission","at":100,"turn":1,"tool":"Bash","summary":"cargo test","outcome":"expired"}]}}}"#
        );
    }

    #[test]
    fn every_permission_message_round_trips() {
        for cmd in [
            Command::PermissionAsk {
                pr: acme(),
                turn: 1,
                tool: "Edit".into(),
                input: serde_json::json!({"file_path": "src/lib.rs"}),
            },
            Command::PermissionAnswer {
                id: "p".into(),
                answer: PermissionAnswerKind::Once,
            },
            Command::RevokeRule {
                pr: acme(),
                rule: "Edit".into(),
            },
            Command::GetRules { pr: acme() },
            Command::GetPermissions { pr: acme() },
            Command::HoldReview {
                pr: acme(),
                held: false,
            },
        ] {
            round_trip(ClientMessage::Request { id: 1, cmd });
        }
        for event in [
            Event::PermissionRequested {
                id: "p".into(),
                pr: acme(),
                turn: 1,
                tool: "Bash".into(),
                summary: "ls".into(),
                reason: None,
                prefix: None,
                sandbox: false,
                deadline: 5,
                detail: Some("x".into()),
                origin: TurnOrigin::Chat,
            },
            Event::PermissionResolved {
                id: "p".into(),
                pr: acme(),
                tool: "Edit".into(),
                summary: "src/lib.rs".into(),
                outcome: PermissionOutcome::Cancelled,
                origin: TurnOrigin::Chat,
            },
            Event::RulesChanged {
                pr: acme(),
                rules: vec![],
            },
        ] {
            round_trip(ServerMessage::Event {
                topic: topics::AGENT.into(),
                event,
            });
        }
        for reply in [
            Reply::PermissionDecision {
                allow: false,
                message: Some("no".into()),
            },
            Reply::Rules(vec!["Edit".into()]),
            Reply::Permissions(Vec::new()),
        ] {
            round_trip(ServerMessage::Response {
                id: 2,
                result: Outcome::Ok(reply),
            });
        }
    }

    fn round() -> Revalidation {
        use clusia_core::revalidation::{CommitLine, Decision, Proposal, RoundState, Verdict};
        Revalidation {
            from_head: "h1".into(),
            to_head: "h2".into(),
            commits: vec![CommitLine {
                sha: "abc1234".into(),
                title: "Handle expiry".into(),
            }],
            before: std::collections::BTreeMap::new(),
            sp1_moved: 1,
            sp1_obsolete: 0,
            state: RoundState::Running {
                activity: Some("Reading src/a.rs".into()),
            },
            proposals: vec![Proposal {
                item: "i1".into(),
                before: None,
                verdict: Verdict::Obsolete {
                    reason: "gone".into(),
                },
                decision: Decision::Pending,
                fingerprint: "0123456789abcdef".into(),
            }],
            unreadable: 0,
            asked: 1,
            finished_at: None,
            notified: false,
            diagrams_stale: None,
        }
    }

    #[test]
    fn revalidation_commands_wire_format() {
        let request = |cmd| wire(&ClientMessage::Request { id: 5, cmd });
        assert_eq!(
            request(Command::Revalidate { pr: acme() }),
            r#"{"type":"request","id":5,"cmd":{"revalidate":{"pr":"acme/widgets#7"}}}"#
        );
        assert_eq!(
            request(Command::StopRevalidation { pr: acme() }),
            r#"{"type":"request","id":5,"cmd":{"stop_revalidation":{"pr":"acme/widgets#7"}}}"#
        );
        assert_eq!(
            request(Command::GetRevalidation { pr: acme() }),
            r#"{"type":"request","id":5,"cmd":{"get_revalidation":{"pr":"acme/widgets#7"}}}"#
        );
        assert_eq!(
            request(Command::DecideProposal {
                pr: acme(),
                item: "i1".into(),
                accept: true,
            }),
            r#"{"type":"request","id":5,"cmd":{"decide_proposal":{"pr":"acme/widgets#7","item":"i1","accept":true}}}"#
        );
        assert_eq!(
            request(Command::AcceptAllProposals { pr: acme() }),
            r#"{"type":"request","id":5,"cmd":{"accept_all_proposals":{"pr":"acme/widgets#7"}}}"#
        );
        assert_eq!(
            request(Command::ReanchorDraftItem {
                pr: acme(),
                id: "i1".into(),
                anchor: Some(AnchorInput {
                    path: "src/a.rs".into(),
                    line: 44,
                    start_line: None,
                    side: Side::Right,
                }),
            }),
            r#"{"type":"request","id":5,"cmd":{"reanchor_draft_item":{"pr":"acme/widgets#7","id":"i1","anchor":{"path":"src/a.rs","line":44,"start_line":null,"side":"right"}}}}"#
        );
        let general: ClientMessage = serde_json::from_str(
            r#"{"type":"request","id":5,"cmd":{"reanchor_draft_item":{"pr":"acme/widgets#7","id":"i1"}}}"#,
        )
        .unwrap();
        assert_eq!(
            general,
            ClientMessage::Request {
                id: 5,
                cmd: Command::ReanchorDraftItem {
                    pr: acme(),
                    id: "i1".into(),
                    anchor: None,
                }
            },
            "no anchor turns the comment into a general one"
        );
    }

    #[test]
    fn revalidation_replies_events_and_origins_wire_format() {
        round_trip(Reply::Revalidation(None));
        round_trip(Reply::Revalidation(Some(round())));
        assert_eq!(
            wire(&ServerMessage::Response {
                id: 5,
                result: Outcome::Ok(Reply::Revalidation(None)),
            }),
            r#"{"type":"response","id":5,"result":{"ok":{"revalidation":null}}}"#
        );
        let changed = Event::RevalidationChanged {
            pr: acme(),
            revalidation: Some(round()),
        };
        round_trip(changed.clone());
        let text = wire(&ServerMessage::Event {
            topic: topics::REVIEWS.into(),
            event: changed,
        });
        assert!(
            text.starts_with(r#"{"type":"event","topic":"reviews","event":{"revalidation_changed":{"pr":"acme/widgets#7","revalidation":{"from_head":"h1""#),
            "{text}"
        );
        assert!(
            text.contains(r#""state":{"state":"running","activity":"Reading src/a.rs"}"#),
            "{text}"
        );
        round_trip(Event::RevalidationChanged {
            pr: acme(),
            revalidation: None,
        });
        assert_eq!(wire(&TurnOrigin::Revalidation), r#""revalidation""#);
        let request = Event::PermissionRequested {
            id: "perm-1".into(),
            pr: acme(),
            turn: 4,
            tool: "Bash".into(),
            summary: "cargo test".into(),
            reason: None,
            prefix: None,
            sandbox: true,
            deadline: 5,
            detail: None,
            origin: TurnOrigin::Revalidation,
        };
        assert!(wire(&request).ends_with(r#""origin":"revalidation"}}"#));
        round_trip(request);
        assert_eq!(wire(&NewsKind::Revalidated), r#""revalidated""#);
        let entry = AgentLogEntry::Revalidation {
            at: 9,
            turn: 3,
            state: "running".into(),
        };
        assert_eq!(
            wire(&entry),
            r#"{"type":"revalidation","at":9,"turn":3,"state":"running"}"#
        );
        round_trip(entry);
    }

    #[test]
    fn the_two_harness_kinds_convert_both_ways() {
        use clusia_core::config::HarnessKind as Config;
        for (wire_kind, config) in [
            (HarnessKind::ClaudeCode, Config::ClaudeCode),
            (HarnessKind::Codex, Config::Codex),
        ] {
            assert_eq!(Config::from(wire_kind), config);
            assert_eq!(HarnessKind::try_from(config), Ok(wire_kind));
        }
        assert_eq!(HarnessKind::try_from(Config::Custom), Err(()));
        assert_eq!(wire(&HarnessKind::Codex), r#""codex""#);
    }

    fn drawing() -> clusia_core::diagram::DiagramSpec {
        serde_json::from_value(serde_json::json!({
            "key": "flow",
            "kind": "flow",
            "title": "Token refresh",
            "caption": "How a token is refreshed",
            "nodes": [{"id": "a", "label": "refresh()", "shape": "box"}]
        }))
        .expect("a minimal drawing")
    }

    fn drawn_version() -> clusia_core::diagram::DiagramVersion {
        use clusia_core::diagram::{
            DiagramEntry, DiagramKind, DiagramVersion, EntryState, PlanEntry, VersionPhase,
        };
        let plan = |key: &str| PlanEntry {
            key: key.into(),
            kind: DiagramKind::Flow,
            title: "Token refresh".into(),
            purpose: "Shows the new path".into(),
        };
        DiagramVersion {
            number: 2,
            commit: "a".repeat(40),
            harness: "Claude Code".into(),
            drawn_at: 1_700_000_000,
            phase: VersionPhase::Done,
            entries: vec![
                DiagramEntry {
                    plan: plan("flow"),
                    state: EntryState::Ready {
                        spec: drawing(),
                        notes: vec!["1 arrow dropped".into()],
                    },
                },
                DiagramEntry {
                    plan: plan("graph"),
                    state: EntryState::Failed {
                        reason: "no boxes".into(),
                    },
                },
                DiagramEntry {
                    plan: plan("states"),
                    state: EntryState::NotDrawn,
                },
            ],
        }
    }

    #[test]
    fn diagram_commands_wire_format() {
        let request = |cmd| wire(&ClientMessage::Request { id: 5, cmd });
        assert_eq!(
            request(Command::DrawDiagrams { pr: acme() }),
            r#"{"type":"request","id":5,"cmd":{"draw_diagrams":{"pr":"acme/widgets#7"}}}"#
        );
        assert_eq!(
            request(Command::DrawDiagram {
                pr: acme(),
                key: "flow".into(),
            }),
            r#"{"type":"request","id":5,"cmd":{"draw_diagram":{"pr":"acme/widgets#7","key":"flow"}}}"#
        );
        assert_eq!(
            request(Command::StopDiagrams { pr: acme() }),
            r#"{"type":"request","id":5,"cmd":{"stop_diagrams":{"pr":"acme/widgets#7"}}}"#
        );
        assert_eq!(
            request(Command::GetDiagrams { pr: acme() }),
            r#"{"type":"request","id":5,"cmd":{"get_diagrams":{"pr":"acme/widgets#7"}}}"#
        );
        assert_eq!(
            request(Command::GetDiagramVersion {
                pr: acme(),
                number: 2,
            }),
            r#"{"type":"request","id":5,"cmd":{"get_diagram_version":{"pr":"acme/widgets#7","number":2}}}"#
        );
    }

    #[test]
    fn diagram_code_commands_and_replies_wire_format() {
        let request = |cmd| wire(&ClientMessage::Request { id: 5, cmd });
        assert_eq!(
            request(Command::ReadDiagramCode {
                pr: acme(),
                number: 2,
                key: "flow".into(),
                node: "a".into(),
            }),
            r#"{"type":"request","id":5,"cmd":{"read_diagram_code":{"pr":"acme/widgets#7","number":2,"key":"flow","node":"a"}}}"#
        );
        assert_eq!(
            request(Command::AddDiagramComment {
                pr: acme(),
                number: 2,
                key: "flow".into(),
                node: "a".into(),
                body: "Why?".into(),
            }),
            r#"{"type":"request","id":5,"cmd":{"add_diagram_comment":{"pr":"acme/widgets#7","number":2,"key":"flow","node":"a","body":"Why?"}}}"#
        );
        round_trip(Reply::DiagramCode(DiagramCode {
            path: "src/a.rs".into(),
            commit: "a".repeat(40),
            start_line: 8,
            lines: vec![CodeLine {
                number: 8,
                text: "fn refresh() {".into(),
                changed: true,
            }],
            unavailable: None,
        }));
        round_trip(Reply::DiagramCode(DiagramCode {
            path: "src/a.rs".into(),
            commit: "a".repeat(40),
            start_line: 1,
            lines: Vec::new(),
            unavailable: Some("The code at aaaaaaa is no longer available.".into()),
        }));
    }

    #[test]
    fn diagrams_state_wire_format() {
        assert_eq!(wire(&DiagramsState::Idle), r#"{"state":"idle"}"#);
        assert_eq!(wire(&DiagramsState::Planning), r#"{"state":"planning"}"#);
        assert_eq!(
            wire(&DiagramsState::Drawing {
                done: 1,
                total: 5,
                key: "flow".into(),
                step: None,
            }),
            r#"{"state":"drawing","done":1,"total":5,"key":"flow"}"#
        );
        assert_eq!(
            wire(&DiagramsState::Failed {
                message: "no plan".into(),
            }),
            r#"{"state":"failed","message":"no plan"}"#
        );
        assert_eq!(
            wire(&DiagramsState::Drawing {
                done: 2,
                total: 3,
                key: "keywords".into(),
                step: Some("Placing files on the axes…".into()),
            }),
            r#"{"state":"drawing","done":2,"total":3,"key":"keywords","step":"Placing files on the axes…"}"#
        );
        let old: DiagramsState =
            serde_json::from_str(r#"{"state":"drawing","done":0,"total":1,"key":"flow"}"#).unwrap();
        assert_eq!(
            old,
            DiagramsState::Drawing {
                done: 0,
                total: 1,
                key: "flow".into(),
                step: None,
            }
        );
    }

    #[test]
    fn diagram_events_and_replies_round_trip() {
        let version = drawn_version();
        round_trip(Event::DiagramsChanged {
            pr: acme(),
            state: DiagramsState::Planning,
        });
        round_trip(Event::DiagramsPlanned {
            pr: acme(),
            version: Box::new(version.clone()),
        });
        round_trip(Event::DiagramEntryChanged {
            pr: acme(),
            number: 2,
            key: "flow".into(),
            state: EntryState::Failed {
                reason: "no boxes".into(),
            },
        });
        round_trip(Reply::DiagramVersion(Box::new(version.clone())));
        round_trip(Reply::Diagrams {
            versions: vec![version.info()],
            latest: Some(Box::new(version)),
            state: DiagramsState::Idle,
            head: "b".repeat(40),
            stale: true,
            stale_reason: Some("The new commits touch the same files".into()),
        });
        round_trip(Reply::Diagrams {
            versions: Vec::new(),
            latest: None,
            state: DiagramsState::Failed {
                message: "no plan".into(),
            },
            head: String::new(),
            stale: false,
            stale_reason: None,
        });
    }

    #[test]
    fn a_diagrams_turn_is_not_a_chat_turn() {
        assert_eq!(wire(&TurnOrigin::Diagrams), r#""diagrams""#);
        assert!(!TurnOrigin::Diagrams.is_chat());
        let entry = AgentLogEntry::Diagrams {
            at: 9,
            turn: 3,
            state: "running".into(),
            key: Some("flow".into()),
        };
        assert_eq!(
            wire(&entry),
            r#"{"type":"diagrams","at":9,"turn":3,"state":"running","key":"flow"}"#
        );
        round_trip(entry);
        let plan = AgentLogEntry::Diagrams {
            at: 9,
            turn: 2,
            state: "done".into(),
            key: None,
        };
        assert_eq!(
            wire(&plan),
            r#"{"type":"diagrams","at":9,"turn":2,"state":"done"}"#
        );
        round_trip(plan);
    }

    fn story_spec() -> clusia_core::story::StorySpec {
        serde_json::from_value(serde_json::json!({
            "sentence": "Tokens refresh once.",
            "steps": [{"id": "a", "title": "The lock", "hunks": [{"path": "src/a.rs", "start_line": 1, "end_line": 3}]}]
        }))
        .expect("a minimal story")
    }

    fn story_version(
        number: u32,
        state: clusia_core::story::StoryVersionState,
    ) -> clusia_core::story::StoryVersion {
        clusia_core::story::StoryVersion {
            number,
            commit: "a".repeat(40),
            harness: "Claude Code".into(),
            started_at: "2026-10-19T12:00:00Z".into(),
            state,
            spec: Some(story_spec()),
            notes: vec!["one note".into()],
        }
    }

    fn static_step() -> clusia_calls::StaticStep {
        clusia_calls::StaticStep {
            id: "TokenStore::refresh".into(),
            title: "TokenStore::refresh".into(),
            subtitle: "src/store.rs".into(),
            hunks: vec![clusia_core::hunks::HunkRef { path: "src/store.rs".into(), start_line: 12, end_line: 30 }],
            other: false,
            explanation: "Changed body · called by AuthMiddleware::check (+3) · comes first because nothing it calls changed".into(),
        }
    }

    fn call_graph() -> clusia_calls::CallGraph {
        let key = "src/store.rs#TokenStore::refresh#12".to_string();
        clusia_calls::CallGraph {
            center: key.clone(),
            depth: 3,
            nodes: vec![clusia_calls::GraphNode {
                key: key.clone(),
                label: "TokenStore::refresh".into(),
                sub: "+4 −1 · body changed".into(),
                kind: clusia_calls::NodeKind::Changed,
                level: 0,
                function: Some(clusia_calls::FunctionId(key.clone())),
                path: Some("src/store.rs".into()),
                line: Some(12),
                signature: "pub fn refresh(&self) -> Result<Token>".into(),
                more: 0,
                ambiguous: Vec::new(),
                callers: 4,
            }],
            edges: vec![clusia_calls::GraphEdge {
                from: key,
                to: "outside:tokio::sleep".into(),
                line: 20,
                changed: true,
            }],
            hidden_edges: 0,
            breadcrumb: vec!["TokenStore::refresh".into()],
            changed: 1,
            touched: 0,
            cut: false,
        }
    }

    #[test]
    fn story_commands_wire_format() {
        let request = |cmd| wire(&ClientMessage::Request { id: 5, cmd });
        assert_eq!(
            request(Command::WriteStory { pr: acme() }),
            r#"{"type":"request","id":5,"cmd":{"write_story":{"pr":"acme/widgets#7"}}}"#
        );
        assert_eq!(
            request(Command::RewriteStory { pr: acme() }),
            r#"{"type":"request","id":5,"cmd":{"rewrite_story":{"pr":"acme/widgets#7"}}}"#
        );
        assert_eq!(
            request(Command::StopStory { pr: acme() }),
            r#"{"type":"request","id":5,"cmd":{"stop_story":{"pr":"acme/widgets#7"}}}"#
        );
        assert_eq!(
            request(Command::GetStory { pr: acme() }),
            r#"{"type":"request","id":5,"cmd":{"get_story":{"pr":"acme/widgets#7"}}}"#
        );
        assert_eq!(
            request(Command::GetStoryVersion {
                pr: acme(),
                number: 2
            }),
            r#"{"type":"request","id":5,"cmd":{"get_story_version":{"pr":"acme/widgets#7","number":2}}}"#
        );
        assert_eq!(
            request(Command::MarkStepRead {
                pr: acme(),
                number: 2,
                step: "auth".into(),
                read: true
            }),
            r#"{"type":"request","id":5,"cmd":{"mark_step_read":{"pr":"acme/widgets#7","number":2,"step":"auth","read":true}}}"#
        );
        assert_eq!(
            request(Command::AddStepComment {
                pr: acme(),
                number: 2,
                step: "auth".into(),
                body: "Why?".into()
            }),
            r#"{"type":"request","id":5,"cmd":{"add_step_comment":{"pr":"acme/widgets#7","number":2,"step":"auth","body":"Why?"}}}"#
        );
    }

    #[test]
    fn calls_commands_wire_format_and_get_calls_may_leave_its_options_out() {
        let request = |cmd| wire(&ClientMessage::Request { id: 5, cmd });
        assert_eq!(
            request(Command::GetCalls {
                pr: acme(),
                center: Some("src/a.rs#f#1".into()),
                depth: Some(2),
                expand: vec![-1, 2]
            }),
            r#"{"type":"request","id":5,"cmd":{"get_calls":{"pr":"acme/widgets#7","center":"src/a.rs#f#1","depth":2,"expand":[-1,2]}}}"#
        );
        let bare: Command =
            serde_json::from_str(r#"{"get_calls":{"pr":"acme/widgets#7"}}"#).unwrap();
        assert_eq!(
            bare,
            Command::GetCalls {
                pr: acme(),
                center: None,
                depth: None,
                expand: Vec::new()
            }
        );
        assert_eq!(
            request(Command::FindFunction {
                pr: acme(),
                query: "refresh".into()
            }),
            r#"{"type":"request","id":5,"cmd":{"find_function":{"pr":"acme/widgets#7","query":"refresh"}}}"#
        );
        assert_eq!(
            request(Command::ReadFunctionCode {
                pr: acme(),
                function: "src/a.rs#f#1".into()
            }),
            r#"{"type":"request","id":5,"cmd":{"read_function_code":{"pr":"acme/widgets#7","function":"src/a.rs#f#1"}}}"#
        );
        assert_eq!(
            request(Command::AddCallsComment {
                pr: acme(),
                function: "src/a.rs#f#1".into(),
                body: "Why?".into()
            }),
            r#"{"type":"request","id":5,"cmd":{"add_calls_comment":{"pr":"acme/widgets#7","function":"src/a.rs#f#1","body":"Why?"}}}"#
        );
    }

    #[test]
    fn story_and_calls_states_wire_format() {
        assert_eq!(wire(&StoryState::Idle), r#"{"state":"idle"}"#);
        assert_eq!(wire(&StoryState::Waiting), r#"{"state":"waiting"}"#);
        assert_eq!(wire(&StoryState::Writing), r#"{"state":"writing"}"#);
        assert_eq!(
            wire(&StoryState::Failed {
                message: "no block".into()
            }),
            r#"{"state":"failed","message":"no block"}"#
        );
        assert_eq!(wire(&CallsIndexState::Idle), r#"{"state":"idle"}"#);
        assert_eq!(wire(&CallsIndexState::Building), r#"{"state":"building"}"#);
        assert_eq!(
            wire(&CallsIndexState::Ready {
                commit: "abc1234".into(),
                cut: true
            }),
            r#"{"state":"ready","commit":"abc1234","cut":true}"#
        );
        assert_eq!(
            wire(&CallsIndexState::Failed {
                message: "no git".into()
            }),
            r#"{"state":"failed","message":"no git"}"#
        );
    }

    #[test]
    fn story_and_calls_replies_and_events_round_trip() {
        use clusia_core::story::StoryVersionState::{Failed, NotWritten, Written};
        let written = story_version(2, Written);
        round_trip(Reply::Story {
            versions: vec![
                StoryVersionInfo::from(&story_version(1, NotWritten)),
                StoryVersionInfo::from(&written),
                StoryVersionInfo::from(&story_version(
                    3,
                    Failed {
                        message: "no block".into(),
                    },
                )),
            ],
            latest: Some(written.clone()),
            state: StoryState::Writing,
            static_steps: vec![static_step()],
            read: vec!["TokenStore::refresh".into()],
            head: "b".repeat(40),
            new_commits: 3,
        });
        round_trip(Reply::Story {
            versions: Vec::new(),
            latest: None,
            state: StoryState::Idle,
            static_steps: Vec::new(),
            read: Vec::new(),
            head: String::new(),
            new_commits: 0,
        });
        round_trip(Reply::StoryVersion(written.clone()));
        round_trip(Reply::Calls {
            graph: Some(call_graph()),
            index: CallsIndexState::Ready {
                commit: "abc1234".into(),
                cut: false,
            },
            unsupported: vec!["main.go".into()],
        });
        round_trip(Reply::Calls {
            graph: None,
            index: CallsIndexState::Building,
            unsupported: Vec::new(),
        });
        round_trip(Reply::Functions(vec![FunctionHit {
            id: "src/store.rs#TokenStore::refresh#12".into(),
            qualified: "TokenStore::refresh".into(),
            path: "src/store.rs".into(),
            line: 12,
            changed: true,
            kind: Some(clusia_calls::ChangeKind::Signature),
        }]));
        round_trip(Reply::Functions(vec![FunctionHit {
            id: "src/auth.rs#check#4".into(),
            qualified: "check".into(),
            path: "src/auth.rs".into(),
            line: 4,
            changed: false,
            kind: None,
        }]));
        assert_eq!(
            wire(&FunctionHit {
                id: "a#f#1".into(),
                qualified: "f".into(),
                path: "a".into(),
                line: 1,
                changed: true,
                kind: Some(clusia_calls::ChangeKind::Moved)
            }),
            r#"{"id":"a#f#1","qualified":"f","path":"a","line":1,"changed":true,"kind":"moved"}"#
        );
        assert_eq!(
            wire(&FunctionHit {
                id: "a#f#1".into(),
                qualified: "f".into(),
                path: "a".into(),
                line: 1,
                changed: false,
                kind: None
            }),
            r#"{"id":"a#f#1","qualified":"f","path":"a","line":1,"changed":false,"kind":null}"#
        );
        round_trip(Reply::FunctionCode(DiagramCode {
            path: "src/store.rs".into(),
            commit: "a".repeat(40),
            start_line: 12,
            lines: vec![CodeLine {
                number: 12,
                text: "pub fn refresh(&self) {".into(),
                changed: true,
            }],
            unavailable: None,
        }));
        round_trip(Event::StoryChanged {
            pr: acme(),
            state: StoryState::Waiting,
        });
        round_trip(Event::CallsIndexChanged {
            pr: acme(),
            state: CallsIndexState::Failed {
                message: "x".into(),
            },
        });
        assert_eq!(
            wire(&Event::StoryChanged {
                pr: acme(),
                state: StoryState::Idle
            }),
            r#"{"story_changed":{"pr":"acme/widgets#7","state":{"state":"idle"}}}"#
        );
    }

    #[test]
    fn a_version_info_keeps_the_number_the_commit_and_the_state() {
        let info = StoryVersionInfo::from(&story_version(
            4,
            clusia_core::story::StoryVersionState::Written,
        ));
        assert_eq!(
            info,
            StoryVersionInfo {
                number: 4,
                commit: "a".repeat(40),
                state: clusia_core::story::StoryVersionState::Written
            }
        );
    }

    #[test]
    fn a_story_turn_is_not_a_chat_turn() {
        assert_eq!(wire(&TurnOrigin::Story), r#""story""#);
        assert!(!TurnOrigin::Story.is_chat());
        let entry = AgentLogEntry::Story {
            at: 9,
            turn: 3,
            state: "running".into(),
        };
        assert_eq!(
            wire(&entry),
            r#"{"type":"story","at":9,"turn":3,"state":"running"}"#
        );
        round_trip(entry);
    }

    #[test]
    fn test_commands_wire_format() {
        let request = |cmd| wire(&ClientMessage::Request { id: 5, cmd });
        assert_eq!(
            request(Command::GetTests { pr: acme() }),
            r#"{"type":"request","id":5,"cmd":{"get_tests":{"pr":"acme/widgets#7"}}}"#
        );
        assert_eq!(
            request(Command::GenerateTests { pr: acme() }),
            r#"{"type":"request","id":5,"cmd":{"generate_tests":{"pr":"acme/widgets#7"}}}"#
        );
        assert_eq!(
            request(Command::PrepareTests {
                pr: acme(),
                recipe_hash: "abc".into(),
                approve: Approve::Steps(vec!["image".into()]),
            }),
            r#"{"type":"request","id":5,"cmd":{"prepare_tests":{"pr":"acme/widgets#7","recipe_hash":"abc","approve":{"steps":["image"]}}}}"#
        );
        assert_eq!(
            request(Command::RunTests {
                pr: acme(),
                scope: TestScope::One {
                    name: "a::b".into()
                },
            }),
            r#"{"type":"request","id":5,"cmd":{"run_tests":{"pr":"acme/widgets#7","scope":{"one":{"name":"a::b"}}}}}"#
        );
        assert_eq!(
            request(Command::StopTests { pr: acme() }),
            r#"{"type":"request","id":5,"cmd":{"stop_tests":{"pr":"acme/widgets#7"}}}"#
        );
        assert_eq!(
            request(Command::ListTests { pr: acme() }),
            r#"{"type":"request","id":5,"cmd":{"list_tests":{"pr":"acme/widgets#7"}}}"#
        );
        assert_eq!(
            request(Command::AcceptRecipe {
                pr: acme(),
                recipe_hash: "abc".into()
            }),
            r#"{"type":"request","id":5,"cmd":{"accept_recipe":{"pr":"acme/widgets#7","recipe_hash":"abc"}}}"#
        );
        assert_eq!(
            request(Command::GetTestDisk),
            r#"{"type":"request","id":5,"cmd":"get_test_disk"}"#
        );
        assert_eq!(
            request(Command::CleanUpTests { repo: None }),
            r#"{"type":"request","id":5,"cmd":{"clean_up_tests":{"repo":null}}}"#
        );
        assert_eq!(
            request(Command::CleanUpTests {
                repo: Some("acme/widgets".into())
            }),
            r#"{"type":"request","id":5,"cmd":{"clean_up_tests":{"repo":"acme/widgets"}}}"#
        );
    }

    #[test]
    fn the_engine_check_wire_format() {
        use clusia_core::tests::TestEngineInfo;
        let request = |cmd| wire(&ClientMessage::Request { id: 5, cmd });
        assert_eq!(
            request(Command::CheckTestEngine { pr: None }),
            r#"{"type":"request","id":5,"cmd":{"check_test_engine":{"pr":null}}}"#
        );
        assert_eq!(
            request(Command::CheckTestEngine { pr: Some(acme()) }),
            r#"{"type":"request","id":5,"cmd":{"check_test_engine":{"pr":"acme/widgets#7"}}}"#
        );
        let info = TestEngineInfo {
            engine: None,
            sandbox_ok: true,
            note: None,
            cores: 10,
        };
        assert_eq!(
            wire(&ServerMessage::Response {
                id: 5,
                result: Outcome::Ok(Reply::TestEngine(info)),
            }),
            r#"{"type":"response","id":5,"result":{"ok":{"test_engine":{"engine":null,"sandbox_ok":true,"note":null,"cores":10}}}}"#
        );
        round_trip(Command::CheckTestEngine { pr: None });
    }

    #[test]
    fn function_commands_wire_format() {
        use clusia_core::functions::{CaseInput, CaseScope, CasesAsk};
        let request = |cmd| wire(&ClientMessage::Request { id: 5, cmd });
        let f = "tokenstore_refresh-0123456789";
        assert_eq!(
            request(Command::GetFunctions { pr: acme() }),
            r#"{"type":"request","id":5,"cmd":{"get_functions":{"pr":"acme/widgets#7"}}}"#
        );
        assert_eq!(
            request(Command::SaveCase {
                pr: acme(),
                function: f.into(),
                case: CaseInput {
                    id: None,
                    name: "New case".into(),
                    values: [("now".to_string(), "+15 s".to_string())].into(),
                },
            }),
            r#"{"type":"request","id":5,"cmd":{"save_case":{"pr":"acme/widgets#7","function":"tokenstore_refresh-0123456789","case":{"id":null,"name":"New case","values":{"now":"+15 s"}}}}}"#
        );
        assert_eq!(
            request(Command::ResetCase {
                pr: acme(),
                function: f.into(),
                case: "a1".into()
            }),
            r#"{"type":"request","id":5,"cmd":{"reset_case":{"pr":"acme/widgets#7","function":"tokenstore_refresh-0123456789","case":"a1"}}}"#
        );
        assert_eq!(
            request(Command::RemoveCase {
                pr: acme(),
                function: f.into(),
                case: "r1".into()
            }),
            r#"{"type":"request","id":5,"cmd":{"remove_case":{"pr":"acme/widgets#7","function":"tokenstore_refresh-0123456789","case":"r1"}}}"#
        );
        assert_eq!(
            request(Command::WriteCases {
                pr: acme(),
                function: f.into(),
                ask: CasesAsk::Values { case: "a1".into() },
            }),
            r#"{"type":"request","id":5,"cmd":{"write_cases":{"pr":"acme/widgets#7","function":"tokenstore_refresh-0123456789","ask":{"values":{"case":"a1"}}}}}"#
        );
        assert_eq!(
            request(Command::WriteCases {
                pr: acme(),
                function: f.into(),
                ask: CasesAsk::More
            }),
            r#"{"type":"request","id":5,"cmd":{"write_cases":{"pr":"acme/widgets#7","function":"tokenstore_refresh-0123456789","ask":"more"}}}"#
        );
        assert_eq!(
            request(Command::RunCases {
                pr: acme(),
                scope: CaseScope::Case {
                    function: f.into(),
                    case: "a1".into()
                },
                seen: "abc".into(),
            }),
            r#"{"type":"request","id":5,"cmd":{"run_cases":{"pr":"acme/widgets#7","scope":{"case":{"function":"tokenstore_refresh-0123456789","case":"a1"}},"seen":"abc"}}}"#
        );
        assert_eq!(
            request(Command::RunCases {
                pr: acme(),
                scope: CaseScope::All,
                seen: "abc".into()
            }),
            r#"{"type":"request","id":5,"cmd":{"run_cases":{"pr":"acme/widgets#7","scope":"all","seen":"abc"}}}"#
        );
        assert_eq!(
            request(Command::GetDriver {
                pr: acme(),
                function: f.into()
            }),
            r#"{"type":"request","id":5,"cmd":{"get_driver":{"pr":"acme/widgets#7","function":"tokenstore_refresh-0123456789"}}}"#
        );
        round_trip(Command::RunCases {
            pr: acme(),
            scope: CaseScope::Function { function: f.into() },
            seen: "abc".into(),
        });
    }

    #[test]
    fn function_replies_and_events_wire_format() {
        use clusia_core::functions::{CaseResult, CaseStatus, DriverCode, FunctionsView};
        use clusia_core::tests::RunnerKind;
        let reply = |reply| {
            wire(&ServerMessage::Response {
                id: 5,
                result: Outcome::Ok(reply),
            })
        };
        let view = FunctionsView::new("abc");
        assert_eq!(
            reply(Reply::ChangedFunctions(Box::new(view.clone()))),
            format!(
                r#"{{"type":"response","id":5,"result":{{"ok":{{"changed_functions":{}}}}}}}"#,
                wire(&view)
            )
        );
        assert_eq!(
            reply(Reply::CasesStarted {
                run: "cases-1-2".into()
            }),
            r#"{"type":"response","id":5,"result":{"ok":{"cases_started":{"run":"cases-1-2"}}}}"#
        );
        let code = DriverCode {
            function: "f-0123456789".into(),
            path: ".clusia/functions/f-0123456789/driver.py".into(),
            text: "print(1)\n".into(),
            hash: "d".into(),
        };
        assert_eq!(
            reply(Reply::Driver(Box::new(code.clone()))),
            r#"{"type":"response","id":5,"result":{"ok":{"driver":{"function":"f-0123456789","path":".clusia/functions/f-0123456789/driver.py","text":"print(1)\n","hash":"d"}}}}"#
        );
        round_trip(Reply::Driver(Box::new(code)));
        let event = |event| {
            wire(&ServerMessage::Event {
                topic: topics::TESTS.into(),
                event,
            })
        };
        assert_eq!(
            event(Event::FunctionsChanged {
                pr: acme(),
                view: Box::new(view.clone())
            }),
            format!(
                r#"{{"type":"event","topic":"tests","event":{{"functions_changed":{{"pr":"acme/widgets#7","view":{}}}}}}}"#,
                wire(&view)
            )
        );
        let result = CaseResult {
            case: "a1".into(),
            head: "abc".into(),
            hash: "h".into(),
            status: CaseStatus::Failed,
            returned: Some("Err(RefreshError::Http(500))".into()),
            returned_expected: None,
            error: None,
            state: Vec::new(),
            output: "WARN refresh failed: 500".into(),
            took_ms: 210,
            runner: RunnerKind::Container,
            exit_code: Some(0),
            message: None,
            at: 9,
        };
        assert_eq!(
            event(Event::CaseDone {
                pr: acme(),
                run: "cases-1-2".into(),
                function: "f-0123456789".into(),
                result: Box::new(result.clone()),
            }),
            format!(
                r#"{{"type":"event","topic":"tests","event":{{"case_done":{{"pr":"acme/widgets#7","run":"cases-1-2","function":"f-0123456789","result":{}}}}}}}"#,
                wire(&result)
            )
        );
        round_trip(Event::CaseDone {
            pr: acme(),
            run: "r".into(),
            function: "f-0123456789".into(),
            result: Box::new(result),
        });
        round_trip(Event::FunctionsChanged {
            pr: acme(),
            view: Box::new(view),
        });
    }

    #[test]
    fn a_cases_turn_is_not_a_chat_turn() {
        assert_eq!(wire(&TurnOrigin::Cases), r#""cases""#);
        assert!(!TurnOrigin::Cases.is_chat());
    }

    #[test]
    fn cockpit_commands_wire_format() {
        use clusia_core::cockpit::*;
        let request = |cmd| wire(&ClientMessage::Request { id: 5, cmd });
        let item = ItemRef {
            kind: ItemKind::Scenario,
            id: "two-requests-refresh-at-once".into(),
        };
        assert_eq!(
            request(Command::GetCockpit { pr: acme() }),
            r#"{"type":"request","id":5,"cmd":{"get_cockpit":{"pr":"acme/widgets#7"}}}"#
        );
        assert_eq!(
            request(Command::RunCockpit {
                pr: acme(),
                scope: CockpitScope::Item { item: item.clone() },
                on_main: true,
                seen: "abc".into(),
            }),
            r#"{"type":"request","id":5,"cmd":{"run_cockpit":{"pr":"acme/widgets#7","scope":{"item":{"item":{"kind":"scenario","id":"two-requests-refresh-at-once"}}},"on_main":true,"seen":"abc"}}}"#
        );
        assert_eq!(
            request(Command::RunCockpit {
                pr: acme(),
                scope: CockpitScope::Scenarios,
                on_main: false,
                seen: "abc".into(),
            }),
            r#"{"type":"request","id":5,"cmd":{"run_cockpit":{"pr":"acme/widgets#7","scope":"scenarios","on_main":false,"seen":"abc"}}}"#
        );
        assert_eq!(
            request(Command::WriteScenarios {
                pr: acme(),
                ask: ScenarioAsk::Describe {
                    text: "Token endpoint is down".into()
                },
            }),
            r#"{"type":"request","id":5,"cmd":{"write_scenarios":{"pr":"acme/widgets#7","ask":{"describe":{"text":"Token endpoint is down"}}}}}"#
        );
        assert_eq!(
            request(Command::WriteScenarios {
                pr: acme(),
                ask: ScenarioAsk::Fresh
            }),
            r#"{"type":"request","id":5,"cmd":{"write_scenarios":{"pr":"acme/widgets#7","ask":"fresh"}}}"#
        );
        assert_eq!(
            request(Command::WriteScenarios {
                pr: acme(),
                ask: ScenarioAsk::Values {
                    scenario: "refresh".into()
                },
            }),
            r#"{"type":"request","id":5,"cmd":{"write_scenarios":{"pr":"acme/widgets#7","ask":{"values":{"scenario":"refresh"}}}}}"#
        );
        assert_eq!(
            request(Command::AskCopilot {
                pr: acme(),
                item: None,
                ask: CopilotAsk::Next
            }),
            r#"{"type":"request","id":5,"cmd":{"ask_copilot":{"pr":"acme/widgets#7","item":null,"ask":"next"}}}"#
        );
        assert_eq!(
            request(Command::AskCopilot {
                pr: acme(),
                item: Some(item.clone()),
                ask: CopilotAsk::Free {
                    text: "Why?".into()
                },
            }),
            r#"{"type":"request","id":5,"cmd":{"ask_copilot":{"pr":"acme/widgets#7","item":{"kind":"scenario","id":"two-requests-refresh-at-once"},"ask":{"free":{"text":"Why?"}}}}}"#
        );
        assert_eq!(
            request(Command::PrepareMain {
                pr: acme(),
                main_hash: "abc".into(),
                approve: Approve::All,
            }),
            r#"{"type":"request","id":5,"cmd":{"prepare_main":{"pr":"acme/widgets#7","main_hash":"abc","approve":"all"}}}"#
        );
        assert_eq!(
            request(Command::OpenMain { pr: acme() }),
            r#"{"type":"request","id":5,"cmd":{"open_main":{"pr":"acme/widgets#7"}}}"#
        );
        assert_eq!(
            request(Command::ApproveScenario {
                pr: acme(),
                scenario: "refresh".into(),
                hash: "h".into()
            }),
            r#"{"type":"request","id":5,"cmd":{"approve_scenario":{"pr":"acme/widgets#7","scenario":"refresh","hash":"h"}}}"#
        );
        assert_eq!(
            request(Command::GetScenarioScript {
                pr: acme(),
                scenario: "refresh".into()
            }),
            r#"{"type":"request","id":5,"cmd":{"get_scenario_script":{"pr":"acme/widgets#7","scenario":"refresh"}}}"#
        );
        assert_eq!(
            request(Command::WriteBench {
                pr: acme(),
                function: "f-0123456789".into(),
                ask: BenchAsk::Values
            }),
            r#"{"type":"request","id":5,"cmd":{"write_bench":{"pr":"acme/widgets#7","function":"f-0123456789","ask":"values"}}}"#
        );
        for cmd in [
            Command::SaveScenario {
                pr: acme(),
                scenario: "refresh".into(),
                input: ScenarioInput {
                    values: [("callers".to_string(), "3".to_string())].into(),
                    files: Default::default(),
                    run: None,
                    rounds: Some(5),
                    timeout_secs: None,
                },
            },
            Command::ResetScenario {
                pr: acme(),
                scenario: "refresh".into(),
            },
            Command::RemoveScenario {
                pr: acme(),
                scenario: "refresh".into(),
            },
            Command::SaveBench {
                pr: acme(),
                function: "f-0123456789".into(),
                input: BenchInput {
                    values: Default::default(),
                    warmup: Some(10),
                    secs: None,
                    rounds: None,
                },
            },
            Command::ResetBench {
                pr: acme(),
                function: "f-0123456789".into(),
            },
            Command::SaveLoad {
                pr: acme(),
                load: "token-grant".into(),
                input: clusia_core::load::LoadInput {
                    mode: Some(clusia_core::load::LoadMode::Open { rate: 200 }),
                    connections: Some(4),
                    ..Default::default()
                },
            },
            Command::ResetLoad {
                pr: acme(),
                load: "token-grant".into(),
            },
            Command::RemoveLoad {
                pr: acme(),
                load: "token-grant".into(),
            },
            Command::WriteLoads {
                pr: acme(),
                ask: clusia_core::load::LoadAsk::Fresh,
            },
            Command::WriteLoads {
                pr: acme(),
                ask: clusia_core::load::LoadAsk::Endpoint {
                    endpoint: "POST /oauth/token".into(),
                },
            },
        ] {
            round_trip(cmd);
        }
    }

    #[test]
    fn load_wire_format() {
        use clusia_core::cockpit::CockpitView;
        let request = |cmd| wire(&ClientMessage::Request { id: 5, cmd });
        assert_eq!(
            request(Command::WriteLoads {
                pr: acme(),
                ask: clusia_core::load::LoadAsk::Fresh,
            }),
            r#"{"type":"request","id":5,"cmd":{"write_loads":{"pr":"acme/widgets#7","ask":"fresh"}}}"#
        );
        assert_eq!(wire(&TurnOrigin::Load), r#""load""#);
        assert!(!TurnOrigin::Load.is_chat());
        // A view from a daemon without load tests reads with none.
        let mut json = serde_json::to_value(CockpitView::new("abc")).unwrap();
        json.as_object_mut().unwrap().remove("loads");
        let old: CockpitView = serde_json::from_value(json).unwrap();
        assert!(old.loads.is_empty());
    }

    #[test]
    fn cockpit_replies_and_events_wire_format() {
        use clusia_core::cockpit::*;
        let reply = |reply| {
            wire(&ServerMessage::Response {
                id: 5,
                result: Outcome::Ok(reply),
            })
        };
        let view = CockpitView::new("abc");
        assert_eq!(
            reply(Reply::Cockpit(Box::new(view.clone()))),
            format!(
                r#"{{"type":"response","id":5,"result":{{"ok":{{"cockpit":{}}}}}}}"#,
                wire(&view)
            )
        );
        assert_eq!(
            reply(Reply::CockpitStarted {
                run: "cockpit-1-2".into(),
                skipped: vec!["refresh".into()]
            }),
            r#"{"type":"response","id":5,"result":{"ok":{"cockpit_started":{"run":"cockpit-1-2","skipped":["refresh"]}}}}"#
        );
        let script = ScenarioScript {
            scenario: "refresh".into(),
            files: vec![("run.py".into(), "print(1)\n".into())],
            approval_hash: "a".into(),
        };
        assert_eq!(
            reply(Reply::ScenarioScript(Box::new(script.clone()))),
            r#"{"type":"response","id":5,"result":{"ok":{"scenario_script":{"scenario":"refresh","files":[["run.py","print(1)\n"]],"approval_hash":"a"}}}}"#
        );
        round_trip(Reply::ScenarioScript(Box::new(script)));
        let event = |event| {
            wire(&ServerMessage::Event {
                topic: topics::TESTS.into(),
                event,
            })
        };
        assert_eq!(
            event(Event::CockpitChanged {
                pr: acme(),
                view: Box::new(view.clone())
            }),
            format!(
                r#"{{"type":"event","topic":"tests","event":{{"cockpit_changed":{{"pr":"acme/widgets#7","view":{}}}}}}}"#,
                wire(&view)
            )
        );
        let item = ItemRef {
            kind: ItemKind::Bench,
            id: "f-0123456789".into(),
        };
        assert_eq!(
            event(Event::CockpitSamples {
                pr: acme(),
                run: "r".into(),
                item: item.clone(),
                side: RunSide::Main,
                round: 2,
                points: vec![Sample {
                    t_ms: 250,
                    rss_kb: Some(51_200),
                    cpu_milli: None
                }],
            }),
            r#"{"type":"event","topic":"tests","event":{"cockpit_samples":{"pr":"acme/widgets#7","run":"r","item":{"kind":"bench","id":"f-0123456789"},"side":"main","round":2,"points":[{"t_ms":250,"rss_kb":51200,"cpu_milli":null}]}}}"#
        );
        let result = RoundResult {
            item,
            side: RunSide::Pr,
            round: 1,
            sha: "abc".into(),
            passed: None,
            end: RoundEnd::Finished,
            exit_code: Some(0),
            metrics: [(Metric::P95, 12_500)].into(),
            outputs: Default::default(),
            errors: vec![ErrorLine {
                text: "x".into(),
                count: 2,
                first_ms: 10,
            }],
            message: None,
            tail: String::new(),
            took_ms: 6_000,
            at: 9,
        };
        assert_eq!(
            event(Event::CockpitRound {
                pr: acme(),
                run: "r".into(),
                result: Box::new(result.clone())
            }),
            format!(
                r#"{{"type":"event","topic":"tests","event":{{"cockpit_round":{{"pr":"acme/widgets#7","run":"r","result":{}}}}}}}"#,
                wire(&result)
            )
        );
        assert!(wire(&result).contains(r#""metrics":{"p95":12500}"#));
        round_trip(Event::CockpitRound {
            pr: acme(),
            run: "r".into(),
            result: Box::new(result),
        });
        round_trip(Event::CockpitChanged {
            pr: acme(),
            view: Box::new(view),
        });
    }

    #[test]
    fn the_cockpit_turns_are_not_chat_turns() {
        for (origin, wire_name) in [
            (TurnOrigin::Scenarios, r#""scenarios""#),
            (TurnOrigin::Bench, r#""bench""#),
            (TurnOrigin::Copilot, r#""copilot""#),
        ] {
            assert_eq!(wire(&origin), wire_name);
            assert!(!origin.is_chat());
            round_trip(origin);
        }
    }

    #[test]
    fn system_commands_wire_format() {
        let request = |cmd| wire(&ClientMessage::Request { id: 5, cmd });
        let body = |cmd| {
            let text = request(cmd);
            text.strip_prefix(r#"{"type":"request","id":5,"cmd":"#)
                .unwrap()
                .strip_suffix('}')
                .unwrap()
                .to_string()
        };
        assert_eq!(
            body(Command::GetSystem {
                pr: acme(),
                side: RunSide::Pr,
            }),
            r#"{"get_system":{"pr":"acme/widgets#7","side":"pr"}}"#
        );
        let old: Command =
            serde_json::from_str(r#"{"get_system":{"pr":"acme/widgets#7"}}"#).unwrap();
        assert_eq!(
            old,
            Command::GetSystem {
                pr: acme(),
                side: RunSide::Pr,
            }
        );
        round_trip(Command::GetSystem {
            pr: acme(),
            side: RunSide::Main,
        });
        assert_eq!(
            body(Command::StartSystem {
                pr: acme(),
                side: RunSide::Pr,
                recipe_hash: "abc".into(),
                keep: false
            }),
            r#"{"start_system":{"pr":"acme/widgets#7","side":"pr","recipe_hash":"abc","keep":false}}"#
        );
        let read: Command = serde_json::from_str(
            r#"{"start_system":{"pr":"acme/widgets#7","recipe_hash":"abc","keep":true}}"#,
        )
        .unwrap();
        assert_eq!(
            read,
            Command::StartSystem {
                pr: acme(),
                side: RunSide::Pr,
                recipe_hash: "abc".into(),
                keep: true
            }
        );
        assert_eq!(
            body(Command::SetSystemNetwork {
                pr: acme(),
                allowed: true,
                recipe_hash: "abc".into()
            }),
            r#"{"set_system_network":{"pr":"acme/widgets#7","allowed":true,"recipe_hash":"abc"}}"#
        );
        assert_eq!(
            body(Command::GetSystemLogs {
                pr: acme(),
                side: RunSide::Pr,
                process: "service:postgres".into(),
                lines: 200
            }),
            r#"{"get_system_logs":{"pr":"acme/widgets#7","side":"pr","process":"service:postgres","lines":200}}"#
        );
        assert_eq!(
            body(Command::SendEndpoint {
                pr: acme(),
                side: RunSide::Pr,
                endpoint: "POST /widgets".into()
            }),
            r#"{"send_endpoint":{"pr":"acme/widgets#7","side":"pr","endpoint":"POST /widgets"}}"#
        );
        for cmd in [
            Command::StopSystem {
                pr: acme(),
                side: RunSide::Main,
            },
            Command::RestartSystem {
                pr: acme(),
                side: RunSide::Pr,
                recipe_hash: "h".into(),
            },
            Command::WriteEndpoints { pr: acme() },
            Command::FixSystem { pr: acme() },
        ] {
            round_trip(cmd);
        }
        let stop: Command =
            serde_json::from_str(r#"{"stop_system":{"pr":"acme/widgets#7"}}"#).unwrap();
        assert_eq!(
            stop,
            Command::StopSystem {
                pr: acme(),
                side: RunSide::Pr
            }
        );
    }

    #[test]
    fn system_replies_and_events_wire_format() {
        use clusia_core::system::{LogTail, SystemView};
        let reply = |reply| {
            wire(&ServerMessage::Response {
                id: 5,
                result: Outcome::Ok(reply),
            })
        };
        let view = SystemView::new("abc");
        assert_eq!(
            reply(Reply::System(Box::new(view.clone()))),
            format!(
                r#"{{"type":"response","id":5,"result":{{"ok":{{"system":{}}}}}}}"#,
                wire(&view)
            )
        );
        let tail = LogTail {
            process: "start".into(),
            first: 1,
            lines: vec!["a".into()],
        };
        assert_eq!(
            reply(Reply::SystemLogs(Box::new(tail.clone()))),
            r#"{"type":"response","id":5,"result":{"ok":{"system_logs":{"process":"start","first":1,"lines":["a"]}}}}"#
        );
        round_trip(Reply::SystemLogs(Box::new(tail)));
        let event = |event| {
            wire(&ServerMessage::Event {
                topic: topics::TESTS.into(),
                event,
            })
        };
        assert_eq!(
            event(Event::SystemChanged {
                pr: acme(),
                view: Box::new(view.clone())
            }),
            format!(
                r#"{{"type":"event","topic":"tests","event":{{"system_changed":{{"pr":"acme/widgets#7","view":{}}}}}}}"#,
                wire(&view)
            )
        );
        assert_eq!(
            event(Event::SystemLogs {
                pr: acme(),
                side: RunSide::Pr,
                process: "start".into(),
                first: 3,
                lines: vec!["x".into()],
                skipped: 0
            }),
            r#"{"type":"event","topic":"tests","event":{"system_logs":{"pr":"acme/widgets#7","side":"pr","process":"start","first":3,"lines":["x"],"skipped":0}}}"#
        );
        round_trip(Event::SystemChanged {
            pr: acme(),
            view: Box::new(view),
        });
        assert_eq!(wire(&TurnOrigin::System), r#""system""#);
        assert!(!TurnOrigin::System.is_chat());
    }

    #[test]
    fn a_sent_reply_carries_the_result() {
        use clusia_core::system::{HttpMethod, SendResult};
        let result = SendResult {
            endpoint: "GET /x".into(),
            method: HttpMethod::Get,
            url: "http://127.0.0.1:49152/x".into(),
            status: Some(200),
            reason: Some("OK".into()),
            took_ms: 38,
            headers: vec![("content-type".into(), "text/plain".into())],
            body: "ok".into(),
            body_bytes: 2,
            truncated: false,
            error: None,
            at: 9,
        };
        let text = wire(&ServerMessage::Response {
            id: 5,
            result: Outcome::Ok(Reply::Sent(Box::new(result.clone()))),
        });
        assert!(
            text.contains(r#""ok":{"sent":{"endpoint":"GET /x","method":"GET""#),
            "{text}"
        );
        round_trip(Reply::Sent(Box::new(result)));
    }

    #[test]
    fn test_replies_and_events_wire_format() {
        let reply = |reply| {
            wire(&ServerMessage::Response {
                id: 5,
                result: Outcome::Ok(reply),
            })
        };
        assert_eq!(
            reply(Reply::TestRunStarted { run: "r1".into() }),
            r#"{"type":"response","id":5,"result":{"ok":{"test_run_started":{"run":"r1"}}}}"#
        );
        assert_eq!(
            reply(Reply::TestList(vec![KnownTest {
                name: "auth::refresh".into(),
                file: None,
                module: Some("auth".into()),
            }])),
            r#"{"type":"response","id":5,"result":{"ok":{"test_list":[{"name":"auth::refresh","file":null,"module":"auth"}]}}}"#
        );
        assert_eq!(
            reply(Reply::TestDisk(DiskReport {
                items: vec![DiskItem {
                    kind: DiskKind::Image,
                    name: "clusia/acme-widgets-1a2b3c:0123456789abcdef".into(),
                    repo: Some("acme/widgets".into()),
                    bytes: 1024,
                }],
                total_bytes: 1024,
                note: None,
            })),
            r#"{"type":"response","id":5,"result":{"ok":{"test_disk":{"items":[{"kind":"image","name":"clusia/acme-widgets-1a2b3c:0123456789abcdef","repo":"acme/widgets","bytes":1024}],"total_bytes":1024,"note":null}}}}"#
        );
        let view = TestsView::new("abc");
        assert_eq!(
            reply(Reply::Tests(Box::new(view.clone()))),
            format!(
                r#"{{"type":"response","id":5,"result":{{"ok":{{"tests":{}}}}}}}"#,
                wire(&view)
            )
        );

        let event = |event| {
            wire(&ServerMessage::Event {
                topic: topics::TESTS.into(),
                event,
            })
        };
        assert_eq!(topics::TESTS, "tests");
        assert_eq!(
            event(Event::TestStep {
                pr: acme(),
                step: "image".into(),
                state: StepState::Running,
                tail: None,
            }),
            r#"{"type":"event","topic":"tests","event":{"test_step":{"pr":"acme/widgets#7","step":"image","state":"running","tail":null}}}"#
        );
        assert_eq!(
            event(Event::TestOutput {
                pr: acme(),
                run: "r1".into(),
                tail: "ok".into()
            }),
            r#"{"type":"event","topic":"tests","event":{"test_output":{"pr":"acme/widgets#7","run":"r1","tail":"ok"}}}"#
        );
        assert_eq!(
            event(Event::TestResult {
                pr: acme(),
                run: "r1".into(),
                result: TestCaseResult {
                    name: "t".into(),
                    file: None,
                    status: TestStatus::Passed,
                    duration_ms: Some(3),
                    message: None,
                },
            }),
            r#"{"type":"event","topic":"tests","event":{"test_result":{"pr":"acme/widgets#7","run":"r1","result":{"name":"t","file":null,"status":"passed","duration_ms":3,"message":null}}}}"#
        );
        round_trip(Event::TestEnv {
            pr: acme(),
            view: Box::new(view),
        });
    }

    #[test]
    fn a_recipe_turn_is_not_a_chat_turn() {
        assert_eq!(wire(&TurnOrigin::Recipe), r#""recipe""#);
        assert!(!TurnOrigin::Recipe.is_chat());
        let entry = AgentLogEntry::Tests {
            at: 9,
            turn: 3,
            state: "running".into(),
        };
        assert_eq!(
            wire(&entry),
            r#"{"type":"tests","at":9,"turn":3,"state":"running"}"#
        );
        round_trip(entry);
    }
}
