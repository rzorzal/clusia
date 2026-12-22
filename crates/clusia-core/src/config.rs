//! User configuration (`config.toml`). Pure data: loading and saving live in `clusia-store`.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{Deserialize, Deserializer, Serialize};

use crate::checks::{AuditArea, BUILTIN_AREA_IDS, default_areas, validate_area};
use crate::revalidation::{QUIET_DEFAULT_SECS, QUIET_RANGE};
use crate::tests::RunnerChoice;
use crate::usage::TurnOrigin;

pub const MIN_POLL_SECS: u64 = 15;
pub const MAX_POLL_SECS: u64 = 3600;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Config {
    pub general: General,
    pub appearance: Appearance,
    pub github: Github,
    pub repositories: Repositories,
    pub editor: Editor,
    pub notifications: Notifications,
    pub lists: Lists,
    pub media: Media,
    pub composer: Composer,
    pub harness: Harness,
    pub diff: Diff,
    pub tests: Tests,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Appearance {
    pub theme: Theme,
    /// Code font size in points: one of `CODE_SIZES`.
    pub code_size: u8,
    pub density: Density,
    /// How the Diff opens; each review can still switch.
    pub diff_view: DiffView,
    /// The family of every text but code: `INTER` (bundled), `SYSTEM_FONT` or an installed
    /// family by name. One that is not installed shows as Inter.
    pub text_font: String,
    /// Scales every text style, code included.
    pub text_size: TextSize,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            theme: Theme::System,
            code_size: 13,
            density: Density::Comfortable,
            diff_view: DiffView::Unified,
            text_font: INTER.into(),
            text_size: TextSize::Medium,
        }
    }
}

/// The bundled text font, and the default.
pub const INTER: &str = "Inter";
/// The macOS system font (whatever its file is called on this version of macOS).
pub const SYSTEM_FONT: &str = "SF Pro";
pub const MAX_FONT_NAME_CHARS: usize = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum TextSize {
    Small,
    #[default]
    Medium,
    Large,
}

impl TextSize {
    /// The factor on every text size: body text is 12, 13 or 15 points.
    pub fn scale(self) -> f32 {
        match self {
            TextSize::Small => 12.0 / 13.0,
            TextSize::Medium => 1.0,
            TextSize::Large => 15.0 / 13.0,
        }
    }
}

pub const CODE_SIZES: [u8; 4] = [12, 13, 14, 16];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Density {
    #[default]
    Comfortable,
    Compact,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum DiffView {
    #[default]
    Unified,
    Split,
    Story,
    Calls,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    Light,
    Dark,
    /// Follow the macOS appearance, including Auto.
    #[default]
    System,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Github {
    pub host: String,
    pub auth: AuthSource,
    pub poll_interval_secs: u64,
}

impl Default for Github {
    fn default() -> Self {
        Self {
            host: "github.com".into(),
            auth: AuthSource::GhCli,
            poll_interval_secs: 60,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum AuthSource {
    /// Reuse `gh auth token`.
    #[default]
    GhCli,
    /// Personal access token stored in the macOS Keychain.
    Pat,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Repositories {
    pub roots: Vec<String>,
    pub worktree_retention_days: u32,
}

impl Default for Repositories {
    fn default() -> Self {
        Self {
            roots: ["~/Repos", "~/Projects", "~/src", "~/code"]
                .map(String::from)
                .to_vec(),
            worktree_retention_days: 14,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Editor {
    pub kind: EditorKind,
    /// Used when `kind = "custom"`; `{path}` and `{line}` are substituted.
    pub custom_command: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum EditorKind {
    #[default]
    VsCode,
    Zed,
    Cursor,
    Custom,
}

/// Start-up behaviour.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct General {
    /// Whether the daemon's login item runs at login.
    pub start_at_login: bool,
}

impl Default for General {
    fn default() -> Self {
        Self {
            start_at_login: true,
        }
    }
}

/// What Clúsia tells you about, and where.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Notifications {
    /// One route per kind; a file that lists only some kinds keeps the defaults of the rest.
    #[serde(deserialize_with = "events_over_defaults")]
    pub events: BTreeMap<EventKind, Route>,
    pub sound: SoundId,
    pub dnd: Dnd,
    /// Silent while a macOS Focus is on (interruption level `active`); off, notifications
    /// break through (`timeSensitive`).
    pub follow_focus: bool,
    /// Several events for one pull request within two minutes become one notification.
    pub group_bursts: bool,
}

impl Default for Notifications {
    fn default() -> Self {
        Self {
            events: EventKind::ALL
                .into_iter()
                .map(|kind| (kind, Route::default_for(kind)))
                .collect(),
            sound: SoundId::default(),
            dnd: Dnd::default(),
            follow_focus: true,
            group_bursts: true,
        }
    }
}

impl Notifications {
    /// The route for `kind`, falling back to its default when the map lacks it.
    pub fn route(&self, kind: EventKind) -> Route {
        self.events
            .get(&kind)
            .copied()
            .unwrap_or_else(|| Route::default_for(kind))
    }
}

fn events_over_defaults<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<BTreeMap<EventKind, Route>, D::Error> {
    #[derive(Deserialize)]
    struct Patch {
        tray: Option<bool>,
        macos: Option<bool>,
        sound: Option<bool>,
    }
    let patches = BTreeMap::<String, Patch>::deserialize(deserializer)?;
    let mut events = Notifications::default().events;
    for (name, patch) in patches {
        let Some(route) = EventKind::parse(&name).and_then(|kind| events.get_mut(&kind)) else {
            continue;
        };
        route.tray = patch.tray.unwrap_or(route.tray);
        route.macos = patch.macos.unwrap_or(route.macos);
        route.sound = patch.sound.unwrap_or(route.sound);
    }
    Ok(events)
}

/// What can be notified about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    ReviewRequested,
    CommitsAfterReview,
    ReplyToYou,
    Mentioned,
    ChecksFailed,
    SyncProblem,
    StateRecovered,
    AgentFinished,
    AgentPermission,
}

impl EventKind {
    pub const ALL: [EventKind; 9] = [
        Self::ReviewRequested,
        Self::CommitsAfterReview,
        Self::ReplyToYou,
        Self::Mentioned,
        Self::ChecksFailed,
        Self::SyncProblem,
        Self::StateRecovered,
        Self::AgentFinished,
        Self::AgentPermission,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::ReviewRequested => "review_requested",
            Self::CommitsAfterReview => "commits_after_review",
            Self::ReplyToYou => "reply_to_you",
            Self::Mentioned => "mentioned",
            Self::ChecksFailed => "checks_failed",
            Self::SyncProblem => "sync_problem",
            Self::StateRecovered => "state_recovered",
            Self::AgentFinished => "agent_finished",
            Self::AgentPermission => "agent_permission",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.as_str() == s)
    }
}

impl fmt::Display for EventKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Where one kind of event shows up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Route {
    /// The tray's inbox and its dot.
    pub tray: bool,
    /// A macOS notification.
    pub macos: bool,
    /// The notification plays the chosen sound.
    pub sound: bool,
}

impl Route {
    pub fn default_for(kind: EventKind) -> Self {
        let (tray, macos, sound) = match kind {
            EventKind::ReviewRequested | EventKind::Mentioned | EventKind::AgentPermission => {
                (true, true, true)
            }
            EventKind::CommitsAfterReview
            | EventKind::ReplyToYou
            | EventKind::SyncProblem
            | EventKind::StateRecovered
            | EventKind::AgentFinished => (true, true, false),
            EventKind::ChecksFailed => (true, false, false),
        };
        Self { tray, macos, sound }
    }
}

/// The bundled notification sounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum SoundId {
    #[default]
    Leaf,
    Drop,
    Chime,
    Tick,
}

impl SoundId {
    pub const ALL: [SoundId; 4] = [Self::Leaf, Self::Drop, Self::Chime, Self::Tick];

    /// The id, also the file name (`<id>.aiff`) in the bundle.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Leaf => "leaf",
            Self::Drop => "drop",
            Self::Chime => "chime",
            Self::Tick => "tick",
        }
    }

    /// The name shown in the sound menu.
    pub fn label(self) -> &'static str {
        match self {
            Self::Leaf => "Leaf (Clúsia)",
            Self::Drop => "Drop",
            Self::Chime => "Chime",
            Self::Tick => "Tick",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|v| v.as_str() == s)
    }
}

/// Quiet hours: no macOS notification or sound inside the range on the chosen days. A range
/// whose `from` is later than `to` runs overnight and belongs to the day it starts on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Dnd {
    pub enabled: bool,
    pub from: HourMinute,
    pub to: HourMinute,
    pub days: BTreeSet<Weekday>,
}

impl Default for Dnd {
    fn default() -> Self {
        Self {
            enabled: false,
            from: HourMinute::new(19, 0).expect("19:00 is a time"),
            to: HourMinute::new(9, 0).expect("09:00 is a time"),
            days: [
                Weekday::Mon,
                Weekday::Tue,
                Weekday::Wed,
                Weekday::Thu,
                Weekday::Fri,
            ]
            .into(),
        }
    }
}

/// A time of day in local time, written `HH:MM` in the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct HourMinute(u16);

impl HourMinute {
    pub fn new(hour: u8, minute: u8) -> Option<Self> {
        (hour < 24 && minute < 60).then(|| Self(u16::from(hour) * 60 + u16::from(minute)))
    }

    /// Minutes since midnight, 0..1440.
    pub fn from_minutes(minutes: u16) -> Option<Self> {
        (minutes < 24 * 60).then_some(Self(minutes))
    }

    pub fn minutes(self) -> u16 {
        self.0
    }

    pub fn hour(self) -> u8 {
        (self.0 / 60) as u8
    }

    pub fn minute(self) -> u8 {
        (self.0 % 60) as u8
    }
}

impl fmt::Display for HourMinute {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:02}:{:02}", self.hour(), self.minute())
    }
}

impl std::str::FromStr for HourMinute {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, String> {
        let bad = || format!("{s:?} is not a time like 19:00");
        let (h, m) = s.trim().split_once(':').ok_or_else(bad)?;
        let digits = |t: &str| t.chars().all(|c| c.is_ascii_digit());
        if h.is_empty() || h.len() > 2 || m.len() != 2 || !digits(h) || !digits(m) {
            return Err(bad());
        }
        let hour: u8 = h.parse().map_err(|_| bad())?;
        let minute: u8 = m.parse().map_err(|_| bad())?;
        Self::new(hour, minute).ok_or_else(bad)
    }
}

impl TryFrom<String> for HourMinute {
    type Error = String;

    fn try_from(s: String) -> Result<Self, String> {
        s.parse()
    }
}

impl From<HourMinute> for String {
    fn from(t: HourMinute) -> String {
        t.to_string()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Weekday {
    Mon,
    Tue,
    Wed,
    Thu,
    Fri,
    Sat,
    Sun,
}

impl Weekday {
    pub const ALL: [Weekday; 7] = [
        Self::Mon,
        Self::Tue,
        Self::Wed,
        Self::Thu,
        Self::Fri,
        Self::Sat,
        Self::Sun,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Mon => "mon",
            Self::Tue => "tue",
            Self::Wed => "wed",
            Self::Thu => "thu",
            Self::Fri => "fri",
            Self::Sat => "sat",
            Self::Sun => "sun",
        }
    }

    /// Monday is 0.
    pub fn index(self) -> usize {
        match self {
            Self::Mon => 0,
            Self::Tue => 1,
            Self::Wed => 2,
            Self::Thu => 3,
            Self::Fri => 4,
            Self::Sat => 5,
            Self::Sun => 6,
        }
    }

    pub fn previous(self) -> Self {
        Self::ALL[(self.index() + 6) % 7]
    }
}

/// Images and GIFs in comments.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Media {
    /// Show images hosted outside GitHub and Giphy; off, they appear as links.
    pub load_external_images: bool,
}

/// How the pull request lists (tray and Home) are ordered, filtered and narrowed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Lists {
    pub assigned_sort: ListSort,
    pub saved_sort: ListSort,
    /// The window's "Mine" list (the tray does not show it).
    pub mine_sort: ListSort,
    /// Case-insensitive text matched against title, repository and #number, in both lists.
    pub filter: String,
    /// Only this repository (`owner/repo`); empty shows all.
    pub repository: String,
    /// Assigned also lists reviews requested from a team of mine that went to a teammate.
    pub include_team_requests: bool,
}

impl Default for Lists {
    fn default() -> Self {
        Self {
            assigned_sort: ListSort::Requested,
            saved_sort: ListSort::default(),
            mine_sort: ListSort::default(),
            filter: String::new(),
            repository: String::new(),
            include_team_requests: true,
        }
    }
}

pub const MAX_FILTER_CHARS: usize = 200;

/// How many emoji the composer remembers as recently used.
pub const MAX_RECENT_EMOJI: usize = 16;

/// What the comment composer remembers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Composer {
    /// The emoji picked last, newest first (at most `MAX_RECENT_EMOJI`).
    pub recent_emoji: Vec<String>,
}

pub const MIN_TURN_TIMEOUT_SECS: u32 = 60;
pub const MAX_TURN_TIMEOUT_SECS: u32 = 3600;
pub const MIN_PERMISSION_TIMEOUT_SECS: u32 = 30;
pub const MAX_PERMISSION_TIMEOUT_SECS: u32 = 600;
pub const DEFAULT_CHECK_TIMEOUT_SECS: u32 = 600;
pub const CHECK_TIMEOUT_RANGE: std::ops::RangeInclusive<u32> = 60..=1800;
pub const CALLS_DEPTH_RANGE: std::ops::RangeInclusive<u8> = 1..=5;

/// How the Diff's Call graph is drawn.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Diff {
    pub calls_depth: u8,
}

impl Default for Diff {
    fn default() -> Self {
        Self { calls_depth: 3 }
    }
}

pub const TEST_CPUS_MAX: u32 = 256;
pub const TEST_MEMORY_RANGE: std::ops::RangeInclusive<u32> = 512..=262_144;
pub const RUN_TIMEOUT_RANGE: std::ops::RangeInclusive<u32> = 60..=14_400;
pub const PARALLEL_RUNS_RANGE: std::ops::RangeInclusive<u32> = 1..=4;
pub const SYSTEMS_MAX_RANGE: std::ops::RangeInclusive<u32> = 1..=4;

/// How the PR's tests run: where, with how much, for how long and how many at once.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tests {
    pub runner: RunnerChoice,
    /// Cores for a container; 0 means half the machine's, at least one.
    pub cpus: u32,
    pub memory_mb: u32,
    pub run_timeout_secs: u32,
    /// Activities (setup steps, runs, lists) that may run at once across every review.
    pub parallel_runs: u32,
    /// Systems that may run at once across every review.
    pub systems_max: u32,
}

impl Default for Tests {
    fn default() -> Self {
        Self {
            runner: RunnerChoice::Auto,
            cpus: 0,
            memory_mb: 4096,
            run_timeout_secs: 1800,
            parallel_runs: 1,
            systems_max: 2,
        }
    }
}

impl Tests {
    /// The cores a container gets on a machine with `cores`.
    pub fn cpus_for(&self, cores: u32) -> u32 {
        if self.cpus == 0 {
            (cores / 2).max(1)
        } else {
            self.cpus
        }
    }
}

/// The agent behind the review chat.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Harness {
    pub kind: HarnessKind,
    /// The program to run instead of the one found on `PATH`. It is written as an empty
    /// string in `config.toml` when unset, so the key can always be read and set by name.
    #[serde(with = "empty_is_none")]
    pub program: Option<String>,
    /// What the pages call a custom command; empty until it is set or a probe fills it in.
    pub custom_name: String,
    /// Appended to every turn's command line, split like a shell would.
    pub extra_args: String,
    pub on_open: OnOpen,
    /// Also allow what the user's own Claude Code settings already allow.
    pub use_cli_permissions: bool,
    pub turn_timeout_secs: u32,
    /// Run the agent's commands with no network and writes only in the review worktree.
    pub sandbox: bool,
    /// How long a permission request waits for an answer before it is denied.
    pub permission_timeout_secs: u32,
    /// Check the change for security problems when a review opens.
    pub check_security: bool,
    /// Audit the change by area when a review opens.
    pub audit: bool,
    /// Draw diagrams of the change when a review opens.
    pub diagrams: bool,
    /// Add the 3D keyword view to every set of diagrams.
    pub keywords_3d: bool,
    /// What the audit looks at: the six built-in areas and the user's own.
    pub audit_areas: Vec<AuditArea>,
    /// How long one security check or audit may run before it is stopped.
    pub check_timeout_secs: u32,
    /// Ask the agent to re-read the draft when a saved review's pull request gets new commits.
    pub revalidate: bool,
    /// How long no push may arrive before the draft is revalidated.
    pub revalidate_quiet_secs: u32,
    /// Write the Diff's Story with the agent when the Story view opens.
    pub story: bool,
    /// Run the turns that write a batch of material (diagrams, scenarios, benchmarks, the test
    /// recipe and the function cases) at low effort: faster and cheaper, with shorter answers.
    pub fast_generation: bool,
}

impl Harness {
    pub const DEFAULT_TIMEOUT_SECS: u32 = 600;
    pub const DEFAULT_PERMISSION_TIMEOUT_SECS: u32 = 120;
    pub const MAX_CUSTOM_NAME_CHARS: usize = 40;

    /// `extra_args` split into words; an unbalanced quote is an error.
    pub fn extra_args_list(&self) -> Result<Vec<String>, String> {
        split_args(&self.extra_args)
    }

    /// The effort a turn of `origin` asks the agent for; `None` keeps the agent's own default.
    /// The only place that decides which turns Faster generation reaches.
    pub fn effort_for(&self, origin: TurnOrigin) -> Option<Effort> {
        (self.fast_generation && origin.is_bulk_generation()).then_some(Effort::Low)
    }

    /// What the pages call this harness: a custom command's own name, else the file name of its
    /// program, else the kind's name.
    pub fn display_name(&self) -> String {
        if self.kind != HarnessKind::Custom {
            return self.kind.name().to_owned();
        }
        let named = self.custom_name.trim();
        if !named.is_empty() {
            return named.to_owned();
        }
        self.program
            .as_deref()
            .and_then(|program| std::path::Path::new(program).file_name())
            .map(|file| file.to_string_lossy().into_owned())
            .filter(|file| !file.is_empty())
            .unwrap_or_else(|| HarnessKind::Custom.name().to_owned())
    }
}

impl Default for Harness {
    fn default() -> Self {
        Self {
            kind: HarnessKind::ClaudeCode,
            program: None,
            custom_name: String::new(),
            extra_args: String::new(),
            on_open: OnOpen::Summarize,
            use_cli_permissions: true,
            turn_timeout_secs: Self::DEFAULT_TIMEOUT_SECS,
            sandbox: true,
            permission_timeout_secs: Self::DEFAULT_PERMISSION_TIMEOUT_SECS,
            check_security: true,
            audit: true,
            diagrams: false,
            keywords_3d: true,
            audit_areas: default_areas(),
            check_timeout_secs: DEFAULT_CHECK_TIMEOUT_SECS,
            revalidate: true,
            revalidate_quiet_secs: QUIET_DEFAULT_SECS,
            story: true,
            fast_generation: true,
        }
    }
}

/// An effort level Clúsia asks Claude Code for (`--effort`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effort {
    Low,
}

impl Effort {
    /// The value of `--effort`.
    pub fn flag_value(self) -> &'static str {
        match self {
            Effort::Low => "low",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum HarnessKind {
    #[default]
    ClaudeCode,
    Codex,
    /// Any program that speaks Clúsia's JSON-lines protocol.
    Custom,
}

impl HarnessKind {
    /// What the pages and messages call this harness.
    pub fn name(self) -> &'static str {
        match self {
            Self::ClaudeCode => "Claude Code",
            Self::Codex => "Codex",
            Self::Custom => "Custom command",
        }
    }

    /// What to do when the harness is not signed in.
    pub fn sign_in_hint(self) -> &'static str {
        match self {
            Self::ClaudeCode => "Run `claude` once in a terminal",
            Self::Codex => "Run `codex login` once in a terminal",
            Self::Custom => "Sign in with the program's own login",
        }
    }
}

/// What happens when a review opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum OnOpen {
    /// The agent summarizes the pull request on its own.
    #[default]
    Summarize,
    /// The agent stays idle until the first question.
    Wait,
}

mod empty_is_none {
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(value: &Option<String>, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(value.as_deref().unwrap_or(""))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
        let text = String::deserialize(d)?;
        let text = text.trim();
        Ok((!text.is_empty()).then(|| text.to_string()))
    }
}

/// Splits `text` into words the way a POSIX shell does for quotes and backslashes (no
/// expansion of any kind).
pub fn split_args(text: &str) -> Result<Vec<String>, String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut in_word = false;
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            c if c.is_whitespace() => {
                if in_word {
                    words.push(std::mem::take(&mut word));
                    in_word = false;
                }
            }
            '\'' => {
                in_word = true;
                loop {
                    match chars.next() {
                        Some('\'') => break,
                        Some(c) => word.push(c),
                        None => return Err("a single quote is not closed".into()),
                    }
                }
            }
            '"' => {
                in_word = true;
                loop {
                    match chars.next() {
                        Some('"') => break,
                        Some('\\') => match chars.next() {
                            Some(c @ ('"' | '\\')) => word.push(c),
                            Some(c) => {
                                word.push('\\');
                                word.push(c);
                            }
                            None => return Err("a double quote is not closed".into()),
                        },
                        Some(c) => word.push(c),
                        None => return Err("a double quote is not closed".into()),
                    }
                }
            }
            '\\' => {
                in_word = true;
                word.push(chars.next().ok_or("the text ends with a backslash")?);
            }
            c => {
                in_word = true;
                word.push(c);
            }
        }
    }
    if in_word {
        words.push(word);
    }
    Ok(words)
}

/// How many values follow a reserved flag written as `--flag value`.
#[derive(Clone, Copy)]
enum Takes {
    /// A switch.
    Nothing,
    /// One value, unless the next word is another flag.
    One,
    /// Every word up to the next flag.
    Many,
}

/// Flags that decide what the agent may do, which settings load, which session it joins, which
/// prompt it follows and how it prints. Clúsia sets them itself, so the user's extra
/// arguments never carry them.
const CLAUDE_RESERVED: [(&str, Takes); 26] = [
    ("--dangerously-skip-permissions", Takes::Nothing),
    ("--allow-dangerously-skip-permissions", Takes::Nothing),
    ("--permission-mode", Takes::One),
    ("--permission-prompt-tool", Takes::One),
    ("--permission-prompts", Takes::One),
    ("--mcp-config", Takes::Many),
    ("--strict-mcp-config", Takes::Nothing),
    ("--allowedTools", Takes::Many),
    ("--allowed-tools", Takes::Many),
    ("--tools", Takes::Many),
    ("--settings", Takes::One),
    ("--setting-sources", Takes::One),
    ("--system-prompt", Takes::One),
    ("--system-prompt-file", Takes::One),
    ("--append-system-prompt", Takes::One),
    ("--append-system-prompt-file", Takes::One),
    ("--resume", Takes::One),
    ("-r", Takes::One),
    ("--session-id", Takes::One),
    ("--continue", Takes::Nothing),
    ("-c", Takes::Nothing),
    ("--fork-session", Takes::Nothing),
    ("-p", Takes::Nothing),
    ("--print", Takes::Nothing),
    ("--output-format", Takes::One),
    ("--input-format", Takes::One),
];

/// The same for Codex: flags that set its sandbox, approvals, config, hooks, profile or
/// transport, which Clúsia sets itself on every thread.
const CODEX_RESERVED: [(&str, Takes); 16] = [
    ("--dangerously-bypass-approvals-and-sandbox", Takes::Nothing),
    ("--yolo", Takes::Nothing),
    ("--dangerously-bypass-hook-trust", Takes::Nothing),
    ("--approve-for-me", Takes::Nothing),
    ("--not-so-yolo", Takes::Nothing),
    ("--full-auto", Takes::Nothing),
    ("--config", Takes::One),
    ("-c", Takes::One),
    ("--enable", Takes::One),
    ("--disable", Takes::One),
    ("--sandbox", Takes::One),
    ("-s", Takes::One),
    ("--ask-for-approval", Takes::One),
    ("-a", Takes::One),
    ("--profile", Takes::One),
    ("-p", Takes::One),
];

/// Codex's `--listen` and `--stdio` choose the transport Clúsia speaks.
const CODEX_TRANSPORT: [(&str, Takes); 2] = [("--listen", Takes::One), ("--stdio", Takes::Nothing)];

fn table(kind: HarnessKind) -> Vec<(&'static str, Takes)> {
    match kind {
        HarnessKind::ClaudeCode => CLAUDE_RESERVED.to_vec(),
        HarnessKind::Codex => CODEX_RESERVED
            .iter()
            .chain(&CODEX_TRANSPORT)
            .copied()
            .collect(),
        HarnessKind::Custom => Vec::new(),
    }
}

/// The names of the reserved flags of Claude Code.
pub fn reserved_flags() -> impl Iterator<Item = &'static str> {
    reserved_flags_for(HarnessKind::ClaudeCode)
}

/// The names of the reserved flags of `kind`.
pub fn reserved_flags_for(kind: HarnessKind) -> impl Iterator<Item = &'static str> {
    table(kind).into_iter().map(|(name, _)| name)
}

fn reserved(kind: HarnessKind, arg: &str) -> Option<(&'static str, Takes, bool)> {
    let (name, has_value) = match arg.split_once('=') {
        Some((name, _)) => (name, true),
        None => (arg, false),
    };
    table(kind)
        .into_iter()
        .find(|(flag, _)| *flag == name)
        .map(|(flag, takes)| (flag, takes, has_value))
        .or_else(|| cluster(kind, arg))
}

/// A single-dash word such as `-cp`, `-xr` or `-r<uuid>`: both agents read each leading letter
/// as a flag of its own and whatever follows as the value of the last one, so a word whose
/// leading run of letters holds a reserved letter is as reserved as the flag alone.
fn cluster(kind: HarnessKind, arg: &str) -> Option<(&'static str, Takes, bool)> {
    let word = arg.strip_prefix('-')?;
    if word.len() < 2 || word.starts_with('-') {
        return None;
    }
    let (flag, takes) = word
        .chars()
        .take_while(char::is_ascii_alphabetic)
        .find_map(|c| match (kind, c) {
            (HarnessKind::ClaudeCode, 'p') => Some(("-p", Takes::Nothing)),
            (HarnessKind::ClaudeCode, 'c') => Some(("-c", Takes::Nothing)),
            (HarnessKind::ClaudeCode, 'r') => Some(("-r", Takes::Nothing)),
            // Codex's short flags each take a value, which is the next word.
            (HarnessKind::Codex, 'p') => Some(("-p", Takes::One)),
            (HarnessKind::Codex, 'c') => Some(("-c", Takes::One)),
            (HarnessKind::Codex, 's') => Some(("-s", Takes::One)),
            (HarnessKind::Codex, 'a') => Some(("-a", Takes::One)),
            _ => None,
        })?;
    Some((flag, takes, false))
}

/// The first reserved flag of Claude Code in `args`, if any.
pub fn first_reserved_flag(args: &[String]) -> Option<&'static str> {
    first_reserved_flag_for(HarnessKind::ClaudeCode, args)
}

/// The first flag of `kind`'s reserved list in `args`, if any.
pub fn first_reserved_flag_for(kind: HarnessKind, args: &[String]) -> Option<&'static str> {
    args.iter()
        .find_map(|a| reserved(kind, a).map(|(flag, _, _)| flag))
}

/// `args` without Claude Code's reserved flags (see `strip_reserved_flags_for`).
pub fn strip_reserved_flags(args: &[String]) -> Vec<String> {
    strip_reserved_flags_for(HarnessKind::ClaudeCode, args)
}

/// `args` without the flags `kind` reserves and the values that follow them (`--flag value`; a
/// `--flag=value` is one word).
pub fn strip_reserved_flags_for(kind: HarnessKind, args: &[String]) -> Vec<String> {
    let mut kept = Vec::with_capacity(args.len());
    let mut rest = args.iter().peekable();
    while let Some(arg) = rest.next() {
        let Some((_, takes, has_value)) = reserved(kind, arg) else {
            kept.push(arg.clone());
            continue;
        };
        if has_value {
            continue;
        }
        let more = |next: Option<&&String>| next.is_some_and(|n| !n.starts_with('-'));
        match takes {
            Takes::Nothing => {}
            Takes::One => {
                if more(rest.peek()) {
                    rest.next();
                }
            }
            Takes::Many => {
                while more(rest.peek()) {
                    rest.next();
                }
            }
        }
    }
    kept
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum ListSort {
    /// Most recently requested first (Assigned only); `updated` when the request time is
    /// unknown.
    Requested,
    /// Most recently updated first.
    #[default]
    Updated,
    /// Least recently updated first.
    Oldest,
    /// `owner/repo` A-Z, then most recently updated.
    Repository,
    /// Highest pull request number first.
    Number,
}

impl ListSort {
    /// The next sort of a list without request times (Mine, Saved).
    pub fn next(self) -> Self {
        match self {
            Self::Requested | Self::Number => Self::Updated,
            Self::Updated => Self::Oldest,
            Self::Oldest => Self::Repository,
            Self::Repository => Self::Number,
        }
    }

    /// The next sort of Assigned, which also sorts by request time.
    pub fn next_assigned(self) -> Self {
        match self {
            Self::Number => Self::Requested,
            other => other.next(),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Requested => "Requested",
            Self::Updated => "Updated",
            Self::Oldest => "Oldest",
            Self::Repository => "Repository",
            Self::Number => "Number",
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Requested => "requested",
            Self::Updated => "updated",
            Self::Oldest => "oldest",
            Self::Repository => "repository",
            Self::Number => "number",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        [
            Self::Requested,
            Self::Updated,
            Self::Oldest,
            Self::Repository,
            Self::Number,
        ]
        .into_iter()
        .find(|v| v.as_str() == s)
    }
}

impl Lists {
    /// Applies one `ConfigChanged { key, value }`; `true` when a field changed.
    pub fn apply(&mut self, key: &str, value: &str) -> bool {
        let before = self.clone();
        match key {
            "lists.assigned_sort" => {
                if let Some(s) = ListSort::parse(value) {
                    self.assigned_sort = s;
                }
            }
            "lists.saved_sort" => {
                if let Some(s) = ListSort::parse(value) {
                    self.saved_sort = s;
                }
            }
            "lists.mine_sort" => {
                if let Some(s) = ListSort::parse(value) {
                    self.mine_sort = s;
                }
            }
            "lists.filter" => self.filter = value.to_string(),
            "lists.repository" => self.repository = value.to_string(),
            "lists.include_team_requests" => {
                if let Ok(on) = value.parse() {
                    self.include_team_requests = on;
                }
            }
            _ => {}
        }
        *self != before
    }
}

impl Config {
    /// Rules serde can't express. The message names the offending key.
    pub fn validate(&self) -> Result<(), String> {
        let poll = self.github.poll_interval_secs;
        if !(MIN_POLL_SECS..=MAX_POLL_SECS).contains(&poll) {
            return Err(format!(
                "github.poll_interval_secs must be between {MIN_POLL_SECS} and {MAX_POLL_SECS}, got {poll}"
            ));
        }
        if self.github.host.trim().is_empty() {
            return Err("github.host must not be empty".into());
        }
        if self.editor.kind == EditorKind::Custom && !self.editor.custom_command.contains("{path}")
        {
            return Err(
                "editor.custom_command must contain {path} when editor.kind is custom".into(),
            );
        }
        if self.lists.filter.chars().count() > MAX_FILTER_CHARS {
            return Err(format!(
                "lists.filter must be at most {MAX_FILTER_CHARS} characters"
            ));
        }
        if self.composer.recent_emoji.len() > MAX_RECENT_EMOJI {
            return Err(format!(
                "composer.recent_emoji must hold at most {MAX_RECENT_EMOJI} emoji"
            ));
        }
        let repo = &self.lists.repository;
        let owner_repo = repo.split_once('/').is_some_and(|(owner, name)| {
            !owner.is_empty() && !name.is_empty() && !name.contains('/')
        });
        if !repo.is_empty() && !owner_repo {
            return Err("lists.repository must be empty or owner/repo".into());
        }
        let size = self.appearance.code_size;
        if !CODE_SIZES.contains(&size) {
            return Err(format!(
                "appearance.code_size must be one of 12, 13, 14, 16, got {size}"
            ));
        }
        let font = &self.appearance.text_font;
        let chars = font.chars().count();
        if font.trim().is_empty()
            || chars > MAX_FONT_NAME_CHARS
            || font.chars().any(char::is_control)
        {
            return Err(format!(
                "appearance.text_font must be a font name of 1 to {MAX_FONT_NAME_CHARS} characters"
            ));
        }
        let timeout = self.harness.turn_timeout_secs;
        if !(MIN_TURN_TIMEOUT_SECS..=MAX_TURN_TIMEOUT_SECS).contains(&timeout) {
            return Err(format!(
                "harness.turn_timeout_secs must be between {MIN_TURN_TIMEOUT_SECS} and {MAX_TURN_TIMEOUT_SECS}, got {timeout}"
            ));
        }
        let wait = self.harness.permission_timeout_secs;
        if !(MIN_PERMISSION_TIMEOUT_SECS..=MAX_PERMISSION_TIMEOUT_SECS).contains(&wait) {
            return Err(format!(
                "harness.permission_timeout_secs must be between {MIN_PERMISSION_TIMEOUT_SECS} and {MAX_PERMISSION_TIMEOUT_SECS}, got {wait}"
            ));
        }
        let limit = self.harness.check_timeout_secs;
        if !CHECK_TIMEOUT_RANGE.contains(&limit) {
            return Err(format!(
                "harness.check_timeout_secs must be between {} and {}, got {limit}",
                CHECK_TIMEOUT_RANGE.start(),
                CHECK_TIMEOUT_RANGE.end()
            ));
        }
        let quiet = self.harness.revalidate_quiet_secs;
        if !QUIET_RANGE.contains(&quiet) {
            return Err(format!(
                "harness.revalidate_quiet_secs must be between {} and {}, got {quiet}",
                QUIET_RANGE.start(),
                QUIET_RANGE.end()
            ));
        }
        let depth = self.diff.calls_depth;
        if !CALLS_DEPTH_RANGE.contains(&depth) {
            return Err(format!(
                "diff.calls_depth must be between {} and {}, got {depth}",
                CALLS_DEPTH_RANGE.start(),
                CALLS_DEPTH_RANGE.end()
            ));
        }
        let tests = &self.tests;
        if tests.cpus > TEST_CPUS_MAX {
            return Err(format!(
                "tests.cpus must be between 0 and {TEST_CPUS_MAX}, got {}",
                tests.cpus
            ));
        }
        for (key, value, range) in [
            ("memory_mb", tests.memory_mb, &TEST_MEMORY_RANGE),
            (
                "run_timeout_secs",
                tests.run_timeout_secs,
                &RUN_TIMEOUT_RANGE,
            ),
            ("parallel_runs", tests.parallel_runs, &PARALLEL_RUNS_RANGE),
            ("systems_max", tests.systems_max, &SYSTEMS_MAX_RANGE),
        ] {
            if !range.contains(&value) {
                return Err(format!(
                    "tests.{key} must be between {} and {}, got {value}",
                    range.start(),
                    range.end()
                ));
            }
        }
        let mut seen = BTreeSet::new();
        for area in &self.harness.audit_areas {
            validate_area(area).map_err(|e| format!("harness.audit_areas: {e}"))?;
            if !seen.insert(area.id.as_str()) {
                return Err(format!("harness.audit_areas: duplicate id {}", area.id));
            }
        }
        if let Some(id) = BUILTIN_AREA_IDS.iter().find(|id| !seen.contains(**id)) {
            return Err(format!(
                "harness.audit_areas: the built-in area {id} cannot be removed; switch it off instead"
            ));
        }
        let name = &self.harness.custom_name;
        if name.chars().count() > Harness::MAX_CUSTOM_NAME_CHARS
            || name.chars().any(char::is_control)
        {
            return Err(
                "harness.custom_name must be at most 40 characters, with no control characters"
                    .into(),
            );
        }
        let args = self
            .harness
            .extra_args_list()
            .map_err(|e| format!("harness.extra_args: {e}"))?;
        if let Some(flag) = first_reserved_flag_for(self.harness.kind, &args) {
            return Err(format!(
                "harness.extra_args must not set {flag}: Clúsia sets permissions, settings, session, prompt and output itself"
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn composer_remembers_at_most_sixteen_emoji() {
        let mut c = Config::default();
        assert!(c.composer.recent_emoji.is_empty());
        c.composer.recent_emoji = (0..MAX_RECENT_EMOJI).map(|i| i.to_string()).collect();
        assert_eq!(c.validate(), Ok(()));
        c.composer.recent_emoji.push("🐢".into());
        assert!(c.validate().unwrap_err().contains("recent_emoji"));
    }

    #[test]
    fn defaults_match_spec() {
        let c = Config::default();
        assert_eq!(c.appearance.theme, Theme::System);
        assert_eq!(c.appearance.code_size, 13);
        assert_eq!(c.appearance.density, Density::Comfortable);
        assert_eq!(c.appearance.diff_view, DiffView::Unified);
        assert_eq!(c.lists.mine_sort, ListSort::Updated);
        assert_eq!(c.github.host, "github.com");
        assert_eq!(c.github.auth, AuthSource::GhCli);
        assert_eq!(c.github.poll_interval_secs, 60);
        assert_eq!(
            c.repositories.roots,
            vec!["~/Repos", "~/Projects", "~/src", "~/code"]
        );
        assert_eq!(c.repositories.worktree_retention_days, 14);
        assert_eq!(c.editor.kind, EditorKind::VsCode);
        assert_eq!(c.editor.custom_command, "");
        assert!(c.general.start_at_login);
        assert!(c.notifications.follow_focus);
        assert!(c.notifications.group_bursts);
        assert!(!c.media.load_external_images);
        assert_eq!(c.validate(), Ok(()));
    }

    #[test]
    fn appearance_wire_names_and_code_size_rule() {
        let c: Config = serde_json::from_str(
            r#"{"appearance":{"code_size":16,"density":"compact","diff_view":"split"}}"#,
        )
        .unwrap();
        assert_eq!(c.appearance.code_size, 16);
        assert_eq!(c.appearance.density, Density::Compact);
        assert_eq!(c.appearance.diff_view, DiffView::Split);
        assert_eq!(
            c.appearance.theme,
            Theme::System,
            "missing keys keep defaults"
        );
        assert_eq!(c.validate(), Ok(()));
        let mut bad = Config::default();
        bad.appearance.code_size = 15;
        assert_eq!(
            bad.validate().unwrap_err(),
            "appearance.code_size must be one of 12, 13, 14, 16, got 15"
        );
    }

    #[test]
    fn text_font_and_size_default_to_inter_at_medium() {
        let a = Appearance::default();
        assert_eq!(a.text_font, "Inter");
        assert_eq!(a.text_font, INTER);
        assert_eq!(a.text_size, TextSize::Medium);
        let c: Config = serde_json::from_str(
            r#"{"appearance":{"text_font":"Helvetica Neue","text_size":"large"}}"#,
        )
        .unwrap();
        assert_eq!(c.appearance.text_font, "Helvetica Neue");
        assert_eq!(c.appearance.text_size, TextSize::Large);
        assert_eq!(c.validate(), Ok(()));
        assert_eq!(
            serde_json::to_string(&TextSize::Small).unwrap(),
            r#""small""#
        );
        assert!(serde_json::from_str::<Config>(r#"{"appearance":{"text_size":"huge"}}"#).is_err());
    }

    #[test]
    fn text_sizes_scale_from_the_medium_body_size() {
        assert_eq!(TextSize::Medium.scale(), 1.0);
        assert_eq!(TextSize::Small.scale() * 13.0, 12.0);
        assert_eq!(TextSize::Large.scale() * 13.0, 15.0);
    }

    #[test]
    fn a_text_font_must_name_a_font() {
        for bad in [
            "",
            "   ",
            "Inter\nBold",
            &"x".repeat(MAX_FONT_NAME_CHARS + 1),
        ] {
            let mut c = Config::default();
            c.appearance.text_font = bad.to_string();
            assert_eq!(
                c.validate().unwrap_err(),
                format!(
                    "appearance.text_font must be a font name of 1 to {MAX_FONT_NAME_CHARS} characters"
                ),
                "{bad:?}"
            );
        }
        let mut c = Config::default();
        c.appearance.text_font = SYSTEM_FONT.into();
        assert_eq!(c.validate(), Ok(()));
    }

    #[test]
    fn mine_sort_applies() {
        let mut l = Lists::default();
        assert!(l.apply("lists.mine_sort", "number"));
        assert_eq!(l.mine_sort, ListSort::Number);
        assert!(
            !l.apply("lists.mine_sort", "sideways"),
            "unknown values are ignored"
        );
    }

    #[test]
    fn partial_input_fills_defaults() {
        let c: Config = serde_json::from_str(r#"{"github":{"host":"ghe.example.com"}}"#).unwrap();
        assert_eq!(c.github.host, "ghe.example.com");
        assert_eq!(c.github.poll_interval_secs, 60);
        assert_eq!(c.appearance.theme, Theme::System);
    }

    #[test]
    fn enum_wire_names() {
        let c: Config = serde_json::from_str(
            r#"{"appearance":{"theme":"dark"},"github":{"auth":"pat"},"editor":{"kind":"zed"}}"#,
        )
        .unwrap();
        assert_eq!(c.appearance.theme, Theme::Dark);
        assert_eq!(c.github.auth, AuthSource::Pat);
        assert_eq!(c.editor.kind, EditorKind::Zed);
        assert_eq!(
            serde_json::to_string(&EditorKind::VsCode).unwrap(),
            r#""vscode""#
        );
        assert_eq!(
            serde_json::to_string(&AuthSource::GhCli).unwrap(),
            r#""gh-cli""#
        );
    }

    #[test]
    fn validate_rejects_bad_poll_interval() {
        let mut c = Config::default();
        c.github.poll_interval_secs = 5;
        assert!(c.validate().unwrap_err().contains("poll_interval_secs"));
        c.github.poll_interval_secs = 4000;
        assert!(c.validate().is_err());
    }

    #[test]
    fn validate_rejects_empty_host() {
        let mut c = Config::default();
        c.github.host = "  ".into();
        assert!(c.validate().unwrap_err().contains("host"));
    }

    #[test]
    fn validate_requires_path_placeholder_for_custom_editor() {
        let mut c = Config::default();
        c.editor.kind = EditorKind::Custom;
        c.editor.custom_command = "myeditor".into();
        assert!(c.validate().unwrap_err().contains("{path}"));
        c.editor.custom_command = "myeditor {path}:{line}".into();
        assert_eq!(c.validate(), Ok(()));
    }

    #[test]
    fn list_preferences_default_and_cycle() {
        let c = Config::default();
        assert_eq!(c.lists.assigned_sort, ListSort::Requested);
        assert_eq!(c.lists.saved_sort, ListSort::Updated);
        assert!(c.lists.include_team_requests);
        assert_eq!(c.lists.filter, "");
        assert_eq!(c.lists.repository, "");
        let mut s = ListSort::Updated;
        let mut seen = vec![];
        for _ in 0..4 {
            seen.push(s.label());
            s = s.next();
        }
        assert_eq!(seen, ["Updated", "Oldest", "Repository", "Number"]);
        assert_eq!(s, ListSort::Updated);
        let mut s = ListSort::Requested;
        let mut seen = vec![];
        for _ in 0..5 {
            seen.push(s.label());
            s = s.next_assigned();
        }
        assert_eq!(
            seen,
            ["Requested", "Updated", "Oldest", "Repository", "Number"]
        );
        assert_eq!(s, ListSort::Requested);
        assert_eq!(ListSort::Requested.next(), ListSort::Updated);
        assert_eq!(ListSort::parse("repository"), Some(ListSort::Repository));
        assert_eq!(ListSort::parse("bogus"), None);
        assert_eq!(ListSort::Oldest.as_str(), "oldest");
    }

    #[test]
    fn lists_apply_config_changes() {
        let mut l = Lists::default();
        assert!(l.apply("lists.assigned_sort", "number"));
        assert_eq!(l.assigned_sort, ListSort::Number);
        assert!(
            !l.apply("lists.assigned_sort", "number"),
            "same value is not a change"
        );
        assert!(l.apply("lists.filter", "auth"));
        assert!(l.apply("lists.repository", "rzorzal/clusia"));
        assert!(!l.apply("lists.saved_sort", "bogus"));
        assert!(!l.apply("github.host", "x"));
        assert_eq!(
            l,
            Lists {
                assigned_sort: ListSort::Number,
                saved_sort: ListSort::Updated,
                mine_sort: ListSort::Updated,
                filter: "auth".into(),
                repository: "rzorzal/clusia".into(),
                include_team_requests: true,
            }
        );
        assert!(l.apply("lists.include_team_requests", "false"));
        assert!(!l.include_team_requests);
        assert!(!l.apply("lists.include_team_requests", "maybe"));
    }

    #[test]
    fn list_preferences_are_validated() {
        let mut c = Config::default();
        c.lists.filter = "x".repeat(201);
        assert!(c.validate().unwrap_err().contains("lists.filter"));
        c.lists.filter.clear();
        for bad in ["no-slash", "a//b", "/a/b", "a/b/", "/b", "a/"] {
            c.lists.repository = bad.into();
            assert!(
                c.validate().unwrap_err().contains("lists.repository"),
                "{bad}"
            );
        }
        c.lists.repository = "rzorzal/clusia".into();
        assert!(c.validate().is_ok());
    }

    #[test]
    fn media_section_defaults_and_round_trips() {
        let c: Config = serde_json::from_str(r#"{"media":{"load_external_images":true}}"#).unwrap();
        assert!(c.media.load_external_images);
        let none: Config = serde_json::from_str("{}").unwrap();
        assert_eq!(none.media, Media::default());
        assert_eq!(c.validate(), Ok(()));
    }

    #[test]
    fn default_routes_match_the_spec() {
        let n = Notifications::default();
        assert_eq!(n.events.len(), 9, "every kind has a route");
        let expected = [
            (EventKind::ReviewRequested, (true, true, true)),
            (EventKind::CommitsAfterReview, (true, true, false)),
            (EventKind::ReplyToYou, (true, true, false)),
            (EventKind::Mentioned, (true, true, true)),
            (EventKind::ChecksFailed, (true, false, false)),
            (EventKind::SyncProblem, (true, true, false)),
            (EventKind::StateRecovered, (true, true, false)),
            (EventKind::AgentFinished, (true, true, false)),
            (EventKind::AgentPermission, (true, true, true)),
        ];
        for (kind, (tray, macos, sound)) in expected {
            assert_eq!(n.route(kind), Route { tray, macos, sound }, "{kind}");
        }
        assert_eq!(n.sound, SoundId::Leaf);
        assert!(!n.dnd.enabled);
        assert_eq!(n.dnd.from.to_string(), "19:00");
        assert_eq!(n.dnd.to.to_string(), "09:00");
        assert_eq!(
            n.dnd.days.iter().copied().collect::<Vec<_>>(),
            [
                Weekday::Mon,
                Weekday::Tue,
                Weekday::Wed,
                Weekday::Thu,
                Weekday::Fri
            ]
        );
    }

    #[test]
    fn event_kinds_have_stable_names() {
        for kind in EventKind::ALL {
            assert_eq!(EventKind::parse(kind.as_str()), Some(kind));
            assert_eq!(
                serde_json::to_string(&kind).unwrap(),
                format!("\"{}\"", kind.as_str())
            );
            assert_eq!(kind.to_string(), kind.as_str());
        }
        assert_eq!(EventKind::parse("nope"), None);
        assert_eq!(EventKind::ALL.len(), 9);
        assert!(EventKind::ReviewRequested < EventKind::AgentPermission);
    }

    #[test]
    fn sounds_have_ids_and_labels() {
        let ids: Vec<_> = SoundId::ALL.iter().map(|s| s.as_str()).collect();
        assert_eq!(ids, ["leaf", "drop", "chime", "tick"]);
        assert_eq!(SoundId::Leaf.label(), "Leaf (Clúsia)");
        assert_eq!(SoundId::parse("chime"), Some(SoundId::Chime));
        assert_eq!(SoundId::parse("bell"), None);
        assert_eq!(serde_json::to_string(&SoundId::Tick).unwrap(), r#""tick""#);
    }

    #[test]
    fn times_and_weekdays_have_wire_forms() {
        assert_eq!(HourMinute::new(9, 5).unwrap().to_string(), "09:05");
        assert_eq!(
            "9:05".parse::<HourMinute>(),
            Ok(HourMinute::new(9, 5).unwrap())
        );
        assert_eq!(HourMinute::new(23, 59).unwrap().minutes(), 1439);
        assert_eq!(HourMinute::from_minutes(1440), None);
        assert_eq!(HourMinute::new(24, 0), None);
        assert_eq!(HourMinute::new(0, 60), None);
        for bad in [
            "", "19", "19:5", "7:00pm", "25:00", "12:60", "-1:00", "123:00", "+9:00", "09:+5",
        ] {
            assert!(bad.parse::<HourMinute>().is_err(), "{bad:?}");
        }
        assert_eq!(
            serde_json::to_string(&HourMinute::new(19, 0).unwrap()).unwrap(),
            r#""19:00""#
        );
        assert_eq!(
            serde_json::from_str::<HourMinute>(r#""07:30""#)
                .unwrap()
                .minutes(),
            450
        );
        assert!(serde_json::from_str::<HourMinute>(r#""late""#).is_err());
        assert_eq!(serde_json::to_string(&Weekday::Mon).unwrap(), r#""mon""#);
        assert_eq!(Weekday::Mon.previous(), Weekday::Sun);
        assert_eq!(Weekday::Wed.previous(), Weekday::Tue);
        assert_eq!(Weekday::ALL.map(Weekday::index), [0, 1, 2, 3, 4, 5, 6]);
        assert_eq!(Weekday::Sat.as_str(), "sat");
    }

    #[test]
    fn a_partial_events_table_keeps_the_other_defaults() {
        let c: Config = serde_json::from_str(
            r#"{"notifications":{"events":{"checks_failed":{"macos":true},"from_the_future":{"tray":false}},"sound":"chime"}}"#,
        )
        .unwrap();
        let defaults = Notifications::default();
        assert_eq!(
            c.notifications.route(EventKind::ChecksFailed),
            Route {
                tray: true,
                macos: true,
                sound: false
            }
        );
        assert_eq!(
            c.notifications.route(EventKind::Mentioned),
            defaults.route(EventKind::Mentioned)
        );
        assert_eq!(c.notifications.events.len(), 9, "unknown kinds are dropped");
        assert_eq!(c.notifications.sound, SoundId::Chime);
        assert_eq!(c.notifications.dnd, defaults.dnd);
        assert_eq!(c.validate(), Ok(()));
    }

    #[test]
    fn missing_routes_fall_back_to_the_default() {
        let mut n = Notifications::default();
        n.events.clear();
        assert_eq!(
            n.route(EventKind::ReviewRequested),
            Route::default_for(EventKind::ReviewRequested)
        );
    }

    #[test]
    fn general_defaults_to_start_at_login() {
        let c: Config = serde_json::from_str("{}").unwrap();
        assert!(c.general.start_at_login);
        let off: Config = serde_json::from_str(r#"{"general":{"start_at_login":false}}"#).unwrap();
        assert!(!off.general.start_at_login);
    }

    #[test]
    fn harness_defaults_match_spec() {
        let h = Config::default().harness;
        assert_eq!(h.kind, HarnessKind::ClaudeCode);
        assert_eq!(h.program, None);
        assert_eq!(h.extra_args, "");
        assert_eq!(h.on_open, OnOpen::Summarize);
        assert!(h.use_cli_permissions);
        assert_eq!(h.turn_timeout_secs, 600);
        assert_eq!(Harness::DEFAULT_TIMEOUT_SECS, 600);
        assert!(h.sandbox);
        assert_eq!(h.permission_timeout_secs, 120);
    }

    #[test]
    fn check_defaults_are_on_with_the_six_areas() {
        let h = Config::default().harness;
        assert!(h.check_security && h.audit);
        assert_eq!(h.check_timeout_secs, 600);
        assert_eq!(DEFAULT_CHECK_TIMEOUT_SECS, 600);
        assert_eq!(CHECK_TIMEOUT_RANGE, 60..=1800);
        assert_eq!(h.audit_areas, default_areas());
        assert_eq!(h.audit_areas.len(), 6);
    }

    #[test]
    fn diagrams_are_off_by_default_and_a_config_without_the_key_gets_that() {
        assert!(!Config::default().harness.diagrams);
        let c: Config = serde_json::from_str(r#"{"harness":{"check_security":false}}"#).unwrap();
        assert!(!c.harness.diagrams);
        let on: Config = serde_json::from_str(r#"{"harness":{"diagrams":true}}"#).unwrap();
        assert!(on.harness.diagrams);
        assert_eq!(on.validate(), Ok(()));
    }

    #[test]
    fn a_config_without_check_fields_gets_their_defaults() {
        let c: Config = serde_json::from_str(r#"{"harness":{"on_open":"wait"}}"#).unwrap();
        assert!(c.harness.check_security && c.harness.audit);
        assert_eq!(c.harness.audit_areas, default_areas());
        assert_eq!(c.harness.check_timeout_secs, 600);
        let off: Config = serde_json::from_str(
            r#"{"harness":{"check_security":false,"audit":false,"check_timeout_secs":90}}"#,
        )
        .unwrap();
        assert!(!off.harness.check_security && !off.harness.audit);
        assert_eq!(off.harness.check_timeout_secs, 90);
        assert_eq!(off.harness.audit_areas, default_areas());
        assert_eq!(off.validate(), Ok(()));
    }

    #[test]
    fn revalidation_defaults_are_on_with_five_minutes() {
        let h = Config::default().harness;
        assert!(h.revalidate);
        assert_eq!(h.revalidate_quiet_secs, 300);
        assert_eq!(QUIET_DEFAULT_SECS, 300);
        assert_eq!(QUIET_RANGE, 60..=3600);
        let old: Config = serde_json::from_str(r#"{"harness":{"on_open":"wait"}}"#).unwrap();
        assert!(old.harness.revalidate);
        assert_eq!(old.harness.revalidate_quiet_secs, 300);
        let off: Config =
            serde_json::from_str(r#"{"harness":{"revalidate":false,"revalidate_quiet_secs":90}}"#)
                .unwrap();
        assert!(!off.harness.revalidate);
        assert_eq!(off.harness.revalidate_quiet_secs, 90);
        assert_eq!(off.validate(), Ok(()));
    }

    #[test]
    fn the_quiet_period_is_bounded() {
        let mut c = Config::default();
        for bad in [0, 59, 3601] {
            c.harness.revalidate_quiet_secs = bad;
            assert_eq!(
                c.validate().unwrap_err(),
                format!("harness.revalidate_quiet_secs must be between 60 and 3600, got {bad}")
            );
        }
        for ok in [60, 300, 3600] {
            c.harness.revalidate_quiet_secs = ok;
            assert_eq!(c.validate(), Ok(()));
        }
    }

    #[test]
    fn the_check_timeout_is_bounded() {
        let mut c = Config::default();
        for bad in [0, 59, 1801] {
            c.harness.check_timeout_secs = bad;
            assert_eq!(
                c.validate().unwrap_err(),
                format!("harness.check_timeout_secs must be between 60 and 1800, got {bad}")
            );
        }
        for ok in [60, 600, 1800] {
            c.harness.check_timeout_secs = ok;
            assert_eq!(c.validate(), Ok(()));
        }
    }

    #[test]
    fn a_built_in_area_cannot_be_removed_only_switched_off() {
        let mut c = Config::default();
        c.harness.audit_areas.retain(|a| a.id != "concurrency");
        assert_eq!(
            c.validate().unwrap_err(),
            "harness.audit_areas: the built-in area concurrency cannot be removed; switch it off instead"
        );
        c.harness.audit_areas.clear();
        assert!(c.validate().unwrap_err().contains("correctness"));
        let mut c = Config::default();
        for area in &mut c.harness.audit_areas {
            area.enabled = false;
        }
        assert_eq!(c.validate(), Ok(()), "every area off is allowed");
    }

    #[test]
    fn audit_areas_are_validated() {
        let custom = |id: &str, name: &str| AuditArea {
            id: id.into(),
            name: name.into(),
            instruction: "Breaking changes.".into(),
            enabled: true,
            builtin: false,
        };
        let mut c = Config::default();
        c.harness.audit_areas.push(custom("api", "Public API"));
        assert_eq!(c.validate(), Ok(()));
        c.harness.audit_areas.push(custom("api", "Public API 2"));
        assert_eq!(
            c.validate().unwrap_err(),
            "harness.audit_areas: duplicate id api"
        );
        c.harness.audit_areas.pop();
        c.harness.audit_areas.push(custom("blank", " "));
        assert_eq!(
            c.validate().unwrap_err(),
            "harness.audit_areas: the name is empty"
        );
        c.harness.audit_areas.pop();
        c.harness.audit_areas.push(custom("Not A Slug", "Odd"));
        assert!(
            c.validate()
                .unwrap_err()
                .starts_with("harness.audit_areas: the id")
        );
    }

    #[test]
    fn permission_settings_read_a_file_without_them() {
        let c: Config = serde_json::from_str(r#"{"harness":{"on_open":"wait"}}"#).unwrap();
        assert!(c.harness.sandbox);
        assert_eq!(c.harness.permission_timeout_secs, 120);
        let off: Config =
            serde_json::from_str(r#"{"harness":{"sandbox":false,"permission_timeout_secs":45}}"#)
                .unwrap();
        assert!(!off.harness.sandbox);
        assert_eq!(off.harness.permission_timeout_secs, 45);
        assert_eq!(off.validate(), Ok(()));
    }

    #[test]
    fn permission_timeout_is_bounded() {
        let mut c = Config::default();
        c.harness.permission_timeout_secs = 29;
        assert_eq!(
            c.validate().unwrap_err(),
            "harness.permission_timeout_secs must be between 30 and 600, got 29"
        );
        c.harness.permission_timeout_secs = 601;
        assert!(c.validate().is_err());
        for ok in [30, 120, 600] {
            c.harness.permission_timeout_secs = ok;
            assert_eq!(c.validate(), Ok(()), "{ok}");
        }
    }

    #[test]
    fn harness_wire_names_and_empty_program() {
        let c: Config = serde_json::from_str(
            r#"{"harness":{"kind":"claude-code","program":"/opt/bin/claude","on_open":"wait","use_cli_permissions":false,"turn_timeout_secs":90}}"#,
        )
        .unwrap();
        assert_eq!(c.harness.program.as_deref(), Some("/opt/bin/claude"));
        assert_eq!(c.harness.on_open, OnOpen::Wait);
        assert!(!c.harness.use_cli_permissions);
        assert_eq!(c.validate(), Ok(()));
        let blank: Config = serde_json::from_str(r#"{"harness":{"program":"  "}}"#).unwrap();
        assert_eq!(blank.harness.program, None, "a blank program means PATH");
        let json = serde_json::to_value(Config::default()).unwrap();
        assert_eq!(json["harness"]["program"], "");
        assert_eq!(json["harness"]["on_open"], "summarize");
        assert_eq!(json["harness"]["kind"], "claude-code");
    }

    #[test]
    fn harness_timeout_is_bounded() {
        let mut c = Config::default();
        c.harness.turn_timeout_secs = 59;
        assert_eq!(
            c.validate().unwrap_err(),
            "harness.turn_timeout_secs must be between 60 and 3600, got 59"
        );
        c.harness.turn_timeout_secs = 3601;
        assert!(c.validate().is_err());
        c.harness.turn_timeout_secs = 60;
        assert_eq!(c.validate(), Ok(()));
        c.harness.turn_timeout_secs = 3600;
        assert_eq!(c.validate(), Ok(()));
    }

    #[test]
    fn split_args_follows_shell_quoting() {
        let words = |s: &str| split_args(s).unwrap();
        assert_eq!(words(""), Vec::<String>::new());
        assert_eq!(words("  --model   opus "), ["--model", "opus"]);
        assert_eq!(words(r#"--append "two words""#), ["--append", "two words"]);
        assert_eq!(words("--x 'a \"b\" c'"), ["--x", "a \"b\" c"]);
        assert_eq!(words(r#"--x "a \"b\" \\ \n""#), ["--x", "a \"b\" \\ \\n"]);
        assert_eq!(words(r"a\ b"), ["a b"]);
        assert_eq!(words("''"), [""], "an empty quoted word is a word");
        assert_eq!(words("--k='v w'"), ["--k=v w"]);
        for bad in ["--x 'open", "--x \"open", "tail\\"] {
            assert!(split_args(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn extra_args_reject_unbalanced_quotes_and_reserved_flags() {
        let mut c = Config::default();
        c.harness.extra_args = "--model opus --add-dir '../shared dir'".into();
        assert_eq!(c.validate(), Ok(()));
        assert_eq!(
            c.harness.extra_args_list().unwrap(),
            ["--model", "opus", "--add-dir", "../shared dir"]
        );
        c.harness.extra_args = "--model 'opus".into();
        assert!(c.validate().unwrap_err().starts_with("harness.extra_args:"));
        for bad in [
            "--dangerously-skip-permissions",
            "--allow-dangerously-skip-permissions",
            "--permission-mode bypassPermissions",
            "--permission-mode=acceptEdits",
            "--settings {}",
            "--setting-sources user",
            "--allowedTools Bash Edit",
            "--allowed-tools=Bash",
            "--tools Bash",
            "--system-prompt other",
            "--append-system-prompt=other",
            "--resume abc",
            "-r",
            "--session-id abc",
            "--continue",
            "-c",
            "--fork-session",
            "-p",
            "--print",
            "--output-format text",
            "--input-format stream-json",
            "--permission-prompt-tool mcp__other__approve",
            "--permission-prompts always",
            "--mcp-config {}",
            "--mcp-config=x.json",
            "--strict-mcp-config",
        ] {
            c.harness.extra_args = bad.into();
            assert!(c.validate().unwrap_err().contains("must not set"), "{bad}");
        }
        c.harness.extra_args = "--model opus --permission-mode plan".into();
        assert_eq!(
            c.validate().unwrap_err(),
            "harness.extra_args must not set --permission-mode: Clúsia sets permissions, settings, session, prompt and output itself"
        );
    }

    #[test]
    fn every_reserved_flag_is_refused_and_stripped() {
        let names: Vec<&str> = reserved_flags().collect();
        assert_eq!(names.len(), 26);
        for name in names {
            let args = vec![name.to_string(), "value".to_string()];
            assert_eq!(first_reserved_flag(&args), Some(name), "{name}");
            let kept = strip_reserved_flags(&args);
            assert!(!kept.contains(&name.to_string()), "{name}: {kept:?}");
            let joined = vec![format!("{name}=value")];
            assert_eq!(
                strip_reserved_flags(&joined),
                Vec::<String>::new(),
                "{name}"
            );
        }
    }

    #[test]
    fn reserved_flags_are_stripped_with_their_values() {
        let args: Vec<String> = [
            "--model",
            "opus",
            "--permission-mode",
            "bypassPermissions",
            "--dangerously-skip-permissions",
            "--settings=x.json",
            "--setting-sources",
            "user",
            "--allowedTools",
            "Bash",
            "Edit(*)",
            "--verbose",
            "--resume",
            "--add-dir",
            "../shared",
            "-c",
            "-p",
            "--tools=Bash",
        ]
        .map(String::from)
        .to_vec();
        assert_eq!(
            strip_reserved_flags(&args),
            ["--model", "opus", "--verbose", "--add-dir", "../shared"],
            "a value-less flag does not swallow the next flag"
        );
        assert_eq!(strip_reserved_flags(&[]), Vec::<String>::new());
    }

    #[test]
    fn short_flag_clusters_with_a_reserved_letter_are_reserved() {
        for cluster in [
            "-cp",
            "-rx",
            "-pc",
            "-xr",
            "-vc",
            "-r0a1b2c3d-4e5f-4a6b-8c7d-9e0f1a2b3c4d",
            "-pr0a1b2c3d-4e5f-4a6b-8c7d-9e0f1a2b3c4d",
            "-cp=x",
        ] {
            let args = vec![cluster.to_string()];
            assert!(first_reserved_flag(&args).is_some(), "{cluster}");
            assert_eq!(
                strip_reserved_flags(&args),
                Vec::<String>::new(),
                "{cluster}"
            );
        }
        for fine in ["-v", "-xy", "-d", "--model", "-"] {
            let args = vec![fine.to_string()];
            assert_eq!(first_reserved_flag(&args), None, "{fine}");
            assert_eq!(strip_reserved_flags(&args), args, "{fine}");
        }
    }

    #[test]
    fn custom_is_a_harness_kind_with_a_name_and_no_reserved_flags() {
        let c: Config = serde_json::from_str(r#"{"harness":{"kind":"custom"}}"#).unwrap();
        assert_eq!(c.harness.kind, HarnessKind::Custom);
        assert_eq!(
            serde_json::to_string(&HarnessKind::Custom).unwrap(),
            r#""custom""#
        );
        assert_eq!(HarnessKind::Custom.name(), "Custom command");
        assert_eq!(
            HarnessKind::Custom.sign_in_hint(),
            "Sign in with the program's own login"
        );
        assert_eq!(reserved_flags_for(HarnessKind::Custom).count(), 0);
        let mut c = Config::default();
        c.harness.kind = HarnessKind::Custom;
        c.harness.extra_args = "-p --model small --sandbox".into();
        assert_eq!(
            c.validate(),
            Ok(()),
            "a custom command has no reserved flags"
        );
        assert_eq!(
            c.harness.program, None,
            "a program is never required to validate"
        );
    }

    #[test]
    fn the_display_name_is_the_name_the_file_or_the_kind() {
        let mut h = Harness::default();
        assert_eq!(h.display_name(), "Claude Code");
        h.kind = HarnessKind::Codex;
        assert_eq!(h.display_name(), "Codex");
        h.kind = HarnessKind::Custom;
        assert_eq!(h.display_name(), "Custom command");
        h.program = Some("/usr/local/bin/echo-harness".into());
        assert_eq!(h.display_name(), "echo-harness");
        h.custom_name = "  Echo  ".into();
        assert_eq!(h.display_name(), "Echo");
        h.custom_name = "   ".into();
        assert_eq!(h.display_name(), "echo-harness");
        h.kind = HarnessKind::Codex;
        h.custom_name = "Echo".into();
        assert_eq!(
            h.display_name(),
            "Codex",
            "the name belongs to a custom command"
        );
    }

    #[test]
    fn the_custom_name_is_short_and_has_no_control_characters() {
        let mut c = Config::default();
        c.harness.custom_name = "x".repeat(40);
        assert_eq!(c.validate(), Ok(()));
        c.harness.custom_name = "x".repeat(41);
        let want = "harness.custom_name must be at most 40 characters, with no control characters";
        assert_eq!(c.validate(), Err(want.into()));
        c.harness.custom_name = "Ec\nho".into();
        assert_eq!(c.validate(), Err(want.into()));
    }

    #[test]
    fn a_config_without_a_custom_name_reads_it_as_empty() {
        let old: Config = serde_json::from_str(r#"{"harness":{"kind":"codex"}}"#).unwrap();
        assert_eq!(old.harness.custom_name, "");
        let text = serde_json::to_string(&Config::default()).unwrap();
        assert!(text.contains(r#""custom_name":"""#), "{text}");
    }

    #[test]
    fn codex_is_a_harness_kind_with_a_name() {
        let c: Config = serde_json::from_str(r#"{"harness":{"kind":"codex"}}"#).unwrap();
        assert_eq!(c.harness.kind, HarnessKind::Codex);
        assert_eq!(
            serde_json::to_string(&HarnessKind::Codex).unwrap(),
            r#""codex""#
        );
        assert_eq!(
            serde_json::to_string(&HarnessKind::ClaudeCode).unwrap(),
            r#""claude-code""#
        );
        assert_eq!(HarnessKind::ClaudeCode.name(), "Claude Code");
        assert_eq!(HarnessKind::Codex.name(), "Codex");
        assert_eq!(
            HarnessKind::Codex.sign_in_hint(),
            "Run `codex login` once in a terminal"
        );
        assert_eq!(
            HarnessKind::ClaudeCode.sign_in_hint(),
            "Run `claude` once in a terminal"
        );
    }

    fn words(text: &str) -> Vec<String> {
        text.split_whitespace().map(String::from).collect()
    }

    #[test]
    fn a_codex_cluster_takes_the_value_of_its_reserved_letter() {
        for said in [
            "-xs read-only --search",
            "-xa never --search",
            "-pc x --search",
        ] {
            assert_eq!(
                strip_reserved_flags_for(HarnessKind::Codex, &words(said)),
                words("--search"),
                "{said}"
            );
        }
    }

    #[test]
    fn every_codex_flag_that_changes_the_run_is_reserved() {
        let names: Vec<&str> = reserved_flags_for(HarnessKind::Codex).collect();
        for flag in [
            "--dangerously-bypass-approvals-and-sandbox",
            "--yolo",
            "--dangerously-bypass-hook-trust",
            "--approve-for-me",
            "--full-auto",
            "-c",
            "--config",
            "--enable",
            "--disable",
            "-s",
            "--sandbox",
            "-a",
            "--ask-for-approval",
            "--profile",
            "-p",
            "--listen",
            "--stdio",
        ] {
            assert!(names.contains(&flag), "{flag}");
            let args = words(flag);
            assert_eq!(
                first_reserved_flag_for(HarnessKind::Codex, &args),
                Some(flag)
            );
        }
        for (said, rest) in [
            ("--sandbox danger-full-access", ""),
            ("--sandbox=danger-full-access", ""),
            ("-c features.hooks=true", ""),
            ("--config notify=[]", ""),
            ("--model gpt-5 --yolo --search", "--model gpt-5 --search"),
            ("-a never --search", "--search"),
            ("--listen ws://127.0.0.1:1 --search", "--search"),
            ("-cfeatures.hooks=true", ""),
            ("--enable hooks --disable x --search", "--search"),
        ] {
            assert_eq!(
                strip_reserved_flags_for(HarnessKind::Codex, &words(said)),
                words(rest),
                "{said}"
            );
        }
        for fine in ["--search", "--model", "-m", "--add-dir", "-"] {
            assert_eq!(
                first_reserved_flag_for(HarnessKind::Codex, &words(fine)),
                None,
                "{fine}"
            );
        }
    }

    #[test]
    fn each_kind_refuses_only_its_own_flags() {
        // Claude Code's `-r` and `--resume` mean nothing to Codex, and Codex's `--yolo` nothing
        // to Claude Code.
        assert_eq!(
            first_reserved_flag_for(HarnessKind::Codex, &words("--resume abc -r")),
            None
        );
        assert_eq!(
            first_reserved_flag_for(HarnessKind::ClaudeCode, &words("--yolo --sandbox x -a")),
            None
        );
        assert_eq!(first_reserved_flag(&words("-r")), Some("-r"));
        assert_eq!(
            strip_reserved_flags(&words("--session-id x --keep")),
            ["--keep"]
        );
    }

    #[test]
    fn validation_checks_extra_args_against_the_kind_in_use() {
        let mut c = Config::default();
        c.harness.extra_args = "--sandbox danger-full-access".into();
        assert_eq!(c.validate(), Ok(()), "not reserved for Claude Code");
        c.harness.kind = HarnessKind::Codex;
        assert_eq!(
            c.validate().unwrap_err(),
            "harness.extra_args must not set --sandbox: Clúsia sets permissions, settings, session, prompt and output itself"
        );
        c.harness.extra_args = "--permission-mode plan".into();
        assert_eq!(c.validate(), Ok(()), "not reserved for Codex");
        c.harness.kind = HarnessKind::ClaudeCode;
        assert!(c.validate().unwrap_err().contains("must not set"));
    }

    #[test]
    fn the_program_is_trimmed_when_read() {
        let c: Config = serde_json::from_str(r#"{"harness":{"program":" /opt/claude "}}"#).unwrap();
        assert_eq!(c.harness.program.as_deref(), Some("/opt/claude"));
    }

    #[test]
    fn the_keyword_view_is_on_by_default_and_a_config_without_the_key_gets_that() {
        assert!(Config::default().harness.keywords_3d);
        let c: Config = serde_json::from_str("{}").unwrap();
        assert!(c.harness.keywords_3d);
        let c: Config = serde_json::from_str(r#"{"harness":{"diagrams":true}}"#).unwrap();
        assert!(c.harness.keywords_3d);
        let off: Config = serde_json::from_str(r#"{"harness":{"keywords_3d":false}}"#).unwrap();
        assert!(!off.harness.keywords_3d && !off.harness.diagrams);
    }

    #[test]
    fn the_diff_section_defaults_to_depth_three_and_is_validated() {
        assert_eq!(CALLS_DEPTH_RANGE, 1..=5);
        assert_eq!(Config::default().diff.calls_depth, 3);
        let c: Config = serde_json::from_str("{}").unwrap();
        assert_eq!(c.diff, Diff { calls_depth: 3 });
        let c: Config = serde_json::from_str(r#"{"diff":{}}"#).unwrap();
        assert_eq!(c.diff.calls_depth, 3);
        for depth in 1..=5 {
            let mut c = Config::default();
            c.diff.calls_depth = depth;
            assert_eq!(c.validate(), Ok(()));
        }
        for (depth, text) in [(0, "got 0"), (6, "got 6")] {
            let mut c = Config::default();
            c.diff.calls_depth = depth;
            assert_eq!(
                c.validate(),
                Err(format!("diff.calls_depth must be between 1 and 5, {text}"))
            );
        }
    }

    #[test]
    fn the_story_is_written_by_default_and_a_config_without_the_key_gets_that() {
        assert!(Config::default().harness.story);
        let c: Config = serde_json::from_str(r#"{"harness":{"diagrams":true}}"#).unwrap();
        assert!(c.harness.story);
        let off: Config = serde_json::from_str(r#"{"harness":{"story":false}}"#).unwrap();
        assert!(!off.harness.story);
        assert_eq!(off.validate(), Ok(()));
    }

    #[test]
    fn faster_generation_is_on_by_default_and_a_config_without_the_key_gets_that() {
        assert!(Config::default().harness.fast_generation);
        let old: Config = serde_json::from_str(r#"{"harness":{"story":false}}"#).unwrap();
        assert!(old.harness.fast_generation);
        let off: Config = serde_json::from_str(r#"{"harness":{"fast_generation":false}}"#).unwrap();
        assert!(!off.harness.fast_generation);
        let back: Config = serde_json::from_str(&serde_json::to_string(&off).unwrap()).unwrap();
        assert_eq!(back, off);
    }

    #[test]
    fn only_the_turns_that_write_a_batch_run_at_low_effort() {
        use crate::usage::TurnOrigin as O;
        let all = [
            O::Chat,
            O::Security,
            O::Audit,
            O::Revalidation,
            O::Diagrams,
            O::Story,
            O::Recipe,
            O::Cases,
            O::Scenarios,
            O::Bench,
            O::Copilot,
            O::System,
            O::Load,
        ];
        let on = Harness::default();
        let low: Vec<O> = all
            .into_iter()
            .filter(|o| on.effort_for(*o) == Some(Effort::Low))
            .collect();
        assert_eq!(
            low,
            [O::Diagrams, O::Recipe, O::Cases, O::Scenarios, O::Bench]
        );
        let off = Harness {
            fast_generation: false,
            ..Harness::default()
        };
        assert!(all.into_iter().all(|o| off.effort_for(o).is_none()));
        assert_eq!(Effort::Low.flag_value(), "low");
    }

    #[test]
    fn the_diff_view_remembers_story_and_calls() {
        for (view, text) in [
            (DiffView::Unified, "unified"),
            (DiffView::Split, "split"),
            (DiffView::Story, "story"),
            (DiffView::Calls, "calls"),
        ] {
            assert_eq!(serde_json::to_string(&view).unwrap(), format!("\"{text}\""));
            let c: Config =
                serde_json::from_str(&format!(r#"{{"appearance":{{"diff_view":"{text}"}}}}"#))
                    .unwrap();
            assert_eq!(c.appearance.diff_view, view);
        }
    }

    #[test]
    fn the_tests_settings_default_and_resolve_cpus() {
        let t = Config::default().tests;
        assert_eq!(
            t,
            Tests {
                runner: crate::tests::RunnerChoice::Auto,
                cpus: 0,
                memory_mb: 4096,
                run_timeout_secs: 1800,
                parallel_runs: 1,
                systems_max: 2,
            }
        );
        assert_eq!(t.cpus_for(10), 5);
        assert_eq!(t.cpus_for(1), 1, "at least one");
        assert_eq!(t.cpus_for(0), 1);
        let pinned = Tests { cpus: 3, ..t };
        assert_eq!(pinned.cpus_for(64), 3);
        let old: Config = serde_json::from_str(r#"{"harness":{"on_open":"wait"}}"#).unwrap();
        assert_eq!(old.tests, Tests::default());
        let some: Config =
            serde_json::from_str(r#"{"tests":{"runner":"local","parallel_runs":2}}"#).unwrap();
        assert_eq!(some.tests.runner, crate::tests::RunnerChoice::Local);
        assert_eq!((some.tests.parallel_runs, some.tests.memory_mb), (2, 4096));
        assert_eq!(some.tests.systems_max, 2);
    }

    #[test]
    fn the_tests_settings_are_bounded() {
        let mut c = Config::default();
        let mut check = |apply: &dyn Fn(&mut Tests), want: Option<&str>| {
            let before = c.tests.clone();
            apply(&mut c.tests);
            match want {
                Some(message) => assert_eq!(c.validate().unwrap_err(), message),
                None => assert_eq!(c.validate(), Ok(())),
            }
            c.tests = before;
        };
        check(
            &|t| t.cpus = 257,
            Some("tests.cpus must be between 0 and 256, got 257"),
        );
        check(&|t| t.cpus = 256, None);
        check(&|t| t.cpus = 0, None);
        check(
            &|t| t.memory_mb = 3,
            Some("tests.memory_mb must be between 512 and 262144, got 3"),
        );
        check(
            &|t| t.memory_mb = 262_145,
            Some("tests.memory_mb must be between 512 and 262144, got 262145"),
        );
        check(&|t| t.memory_mb = 512, None);
        check(
            &|t| t.run_timeout_secs = 59,
            Some("tests.run_timeout_secs must be between 60 and 14400, got 59"),
        );
        check(
            &|t| t.run_timeout_secs = 14_401,
            Some("tests.run_timeout_secs must be between 60 and 14400, got 14401"),
        );
        check(&|t| t.run_timeout_secs = 14_400, None);
        check(
            &|t| t.parallel_runs = 0,
            Some("tests.parallel_runs must be between 1 and 4, got 0"),
        );
        check(
            &|t| t.parallel_runs = 5,
            Some("tests.parallel_runs must be between 1 and 4, got 5"),
        );
        check(&|t| t.parallel_runs = 4, None);
        assert_eq!(Tests::default().systems_max, 2);
        check(
            &|t| t.systems_max = 0,
            Some("tests.systems_max must be between 1 and 4, got 0"),
        );
        check(
            &|t| t.systems_max = 5,
            Some("tests.systems_max must be between 1 and 4, got 5"),
        );
        check(&|t| t.systems_max = 4, None);
    }
}
