//! `clusia doctor`: checks the install and the tools Clúsia leans on, one line per check, each
//! failure with its fix. The checks are a pure function of `Facts`; `gather` reads the facts
//! from a `Machine` and the daemon's socket, so tests fake both.

use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use clusia_core::Paths;
use clusia_core::launch_agent;
use clusia_protocol::{Client, ClientError, Command as Request, PermissionStatus, Reply};
use serde::Serialize;
use serde_json::json;

use crate::notifications_cmd::SYSTEM_SETTINGS;
use crate::run::{CliError, Output};

/// How long one outside program may take before its check gives up on it.
const PROGRAM_LIMIT: Duration = Duration::from_secs(10);
/// Below this much free space, worktrees and test runs start to fail.
pub const MIN_FREE_BYTES: u64 = 10 * GB;
const GB: u64 = 1_000_000_000;
const REINSTALL: &str =
    "curl -fsSL https://raw.githubusercontent.com/rzorzal/clusia/main/install.sh | bash";
const BUNDLE: &str = "Clusia.app";

/// What a program printed and whether it succeeded.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Ran {
    pub success: bool,
    pub stdout: String,
}

/// The parts of the machine the checks read.
pub(crate) trait Machine {
    /// Runs `program` to its end; `None` when it cannot start or takes longer than `limit`.
    async fn run(&self, program: &Path, args: &[&str], limit: Duration) -> Option<Ran>;
    /// The executable a shell, or the daemon, would start for `name`.
    fn find(&self, name: &str) -> Option<PathBuf>;
    fn read_file(&self, path: &Path) -> Option<Vec<u8>>;
    /// Bytes free for this user on the volume of `path`.
    fn free_bytes(&self, path: &Path) -> Option<u64>;
}

/// The launchd job that keeps the daemon running.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Launchd {
    Running {
        pid: Option<u32>,
    },
    /// Registered, but no process right now.
    Loaded,
    NotLoaded,
    /// `launchctl` could not be run.
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Daemon {
    Answers {
        version: String,
        /// `None` when no tray has reported the permission since the daemon started.
        notifications: Option<PermissionStatus>,
    },
    NotRunning,
    Incompatible(String),
    Broken(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct App {
    pub path: PathBuf,
    pub version: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Gh {
    Missing,
    LoggedIn,
    NotLoggedIn,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Engine {
    Missing { colima: bool },
    Responds,
    Silent { colima: bool },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Facts {
    pub cli_version: String,
    pub launchd: Launchd,
    pub socket: PathBuf,
    pub daemon: Daemon,
    pub app: Option<App>,
    pub gh: Gh,
    /// `claude` and `codex`, each with where it was found.
    pub harnesses: Vec<(&'static str, Option<PathBuf>)>,
    pub engine: Engine,
    /// The data folder and the bytes free on its volume.
    pub disk: (PathBuf, Option<u64>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Pass,
    Fail,
    /// Nothing to say yet, such as a permission no one has reported.
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Check {
    pub id: &'static str,
    pub name: &'static str,
    pub status: Status,
    /// A failed required check makes `doctor` exit 1; an optional one only reports.
    pub required: bool,
    pub summary: String,
    pub fix: Option<String>,
}

fn pass(id: &'static str, name: &'static str, required: bool, summary: String) -> Check {
    Check {
        id,
        name,
        status: Status::Pass,
        required,
        summary,
        fix: None,
    }
}

fn fail(
    id: &'static str,
    name: &'static str,
    required: bool,
    summary: String,
    fix: String,
) -> Check {
    Check {
        id,
        name,
        status: Status::Fail,
        required,
        summary,
        fix: Some(fix),
    }
}

pub fn checks(f: &Facts) -> Vec<Check> {
    vec![
        launchd_check(f),
        socket_check(f),
        versions_check(f),
        gh_check(f),
        harness_check(f),
        engine_check(f),
        disk_check(f),
        notifications_check(f),
    ]
}

fn launchd_check(f: &Facts) -> Check {
    let (id, name) = ("launchd", "Login agent");
    let target = format!("gui/$(id -u)/{}", launch_agent::LABEL);
    match &f.launchd {
        Launchd::Running { pid: Some(pid) } => pass(
            id,
            name,
            true,
            format!("the daemon runs under launchd (pid {pid})"),
        ),
        Launchd::Running { pid: None } => {
            pass(id, name, true, "the daemon runs under launchd".into())
        }
        Launchd::Loaded => fail(
            id,
            name,
            true,
            "launchd knows the daemon but it is not running".into(),
            format!("launchctl kickstart {target}"),
        ),
        Launchd::NotLoaded => fail(
            id,
            name,
            true,
            "the daemon is not registered with launchd, so it does not start at login".into(),
            format!("run the installer again: {REINSTALL}"),
        ),
        Launchd::Unknown => Check {
            id,
            name,
            status: Status::Unknown,
            required: true,
            summary: "launchctl could not be run".into(),
            fix: None,
        },
    }
}

fn socket_check(f: &Facts) -> Check {
    let (id, name) = ("socket", "Daemon");
    let socket = f.socket.display();
    match &f.daemon {
        Daemon::Answers { version, .. } => pass(
            id,
            name,
            true,
            format!("clusiad {version} answers at {socket}"),
        ),
        Daemon::NotRunning => fail(
            id,
            name,
            true,
            format!("nothing answers at {socket}"),
            "clusia daemon start".into(),
        ),
        Daemon::Incompatible(why) => fail(
            id,
            name,
            true,
            format!("the daemon at {socket} speaks another protocol: {why}"),
            format!("run the installer again so the daemon and the CLI match: {REINSTALL}"),
        ),
        Daemon::Broken(why) => fail(
            id,
            name,
            true,
            format!("the daemon at {socket} did not answer: {why}"),
            "clusia daemon stop, then clusia daemon start".into(),
        ),
    }
}

fn versions_check(f: &Facts) -> Check {
    let (id, name) = ("versions", "Versions");
    let Some(app) = &f.app else {
        return fail(
            id,
            name,
            true,
            format!("{BUNDLE} is in neither /Applications nor ~/Applications"),
            format!("install it: {REINSTALL}"),
        );
    };
    let daemon = match &f.daemon {
        Daemon::Answers { version, .. } => Some(version.as_str()),
        Daemon::NotRunning | Daemon::Incompatible(_) | Daemon::Broken(_) => None,
    };
    let mut parts = vec![format!("CLI {}", f.cli_version)];
    parts.push(match daemon {
        Some(v) => format!("daemon {v}"),
        None => "daemon unknown".into(),
    });
    parts.push(match &app.version {
        Some(v) => format!("app {v}"),
        None => "app unknown".into(),
    });
    let listed = parts.join(", ");
    let differs = [daemon, app.version.as_deref()]
        .into_iter()
        .flatten()
        .any(|v| v != f.cli_version);
    if differs {
        fail(
            id,
            name,
            true,
            format!("{listed} differ"),
            format!(
                "run the installer again, then restart the daemon (clusia daemon stop): {REINSTALL}"
            ),
        )
    } else {
        pass(id, name, true, format!("{listed} ({})", app.path.display()))
    }
}

fn gh_check(f: &Facts) -> Check {
    let (id, name) = ("gh", "GitHub CLI");
    match f.gh {
        Gh::LoggedIn => pass(id, name, true, "gh is logged in".into()),
        Gh::NotLoggedIn => fail(
            id,
            name,
            true,
            "gh is not logged in".into(),
            "gh auth login (or store a token with clusia auth login)".into(),
        ),
        Gh::Missing => fail(
            id,
            name,
            true,
            "gh is not installed".into(),
            "brew install gh && gh auth login (or store a token with clusia auth login)".into(),
        ),
    }
}

fn harness_check(f: &Facts) -> Check {
    let (id, name) = ("harness", "Coding agent");
    let found: Vec<String> = f
        .harnesses
        .iter()
        .filter_map(|(n, at)| at.as_ref().map(|p| format!("{n} ({})", p.display())))
        .collect();
    if found.is_empty() {
        let names: Vec<&str> = f.harnesses.iter().map(|(n, _)| *n).collect();
        fail(
            id,
            name,
            true,
            format!("none of {} was found", names.join(", ")),
            "install Claude Code (https://claude.com/claude-code) or Codex, then open a new terminal"
                .into(),
        )
    } else {
        pass(id, name, true, format!("found {}", found.join(", ")))
    }
}

fn engine_check(f: &Facts) -> Check {
    let (id, name) = ("containers", "Containers (optional)");
    let why = "only needed to run a pull request's tests and system";
    match f.engine {
        Engine::Responds => pass(id, name, false, "docker answers".into()),
        Engine::Silent { colima: true } => fail(
            id,
            name,
            false,
            format!("docker does not answer; {why}"),
            "colima start".into(),
        ),
        Engine::Silent { colima: false } => fail(
            id,
            name,
            false,
            format!("docker does not answer; {why}"),
            "start Docker Desktop".into(),
        ),
        Engine::Missing { colima: true } => fail(
            id,
            name,
            false,
            format!("colima is installed but docker is not; {why}"),
            "brew install docker && colima start".into(),
        ),
        Engine::Missing { colima: false } => fail(
            id,
            name,
            false,
            format!("no docker or colima; {why}"),
            "brew install colima docker && colima start".into(),
        ),
    }
}

fn disk_check(f: &Facts) -> Check {
    let (id, name) = ("disk", "Free disk");
    let (dir, free) = &f.disk;
    match free {
        Some(free) if *free >= MIN_FREE_BYTES => pass(
            id,
            name,
            true,
            format!("{} free for {}", gigabytes(*free), dir.display()),
        ),
        Some(free) => fail(
            id,
            name,
            true,
            format!(
                "only {} free for {}; reviews need at least {}",
                gigabytes(*free),
                dir.display(),
                gigabytes(MIN_FREE_BYTES)
            ),
            "free some space, or close reviews you no longer need to remove their worktrees".into(),
        ),
        None => Check {
            id,
            name,
            status: Status::Unknown,
            required: true,
            summary: format!("cannot read the free space for {}", dir.display()),
            fix: None,
        },
    }
}

fn notifications_check(f: &Facts) -> Check {
    let (id, name) = ("notifications", "Notifications");
    let unknown = |summary: &str, fix: Option<&str>| Check {
        id,
        name,
        status: Status::Unknown,
        required: false,
        summary: summary.into(),
        fix: fix.map(String::from),
    };
    match &f.daemon {
        Daemon::Answers {
            notifications: Some(permission),
            ..
        } => match permission {
            PermissionStatus::Allowed => pass(id, name, false, "allowed".into()),
            PermissionStatus::Denied => fail(
                id,
                name,
                false,
                "macOS does not allow them".into(),
                format!("allow Clúsia in {SYSTEM_SETTINGS}"),
            ),
            PermissionStatus::NotDetermined => fail(
                id,
                name,
                false,
                "macOS has not asked yet".into(),
                "clusia notifications test".into(),
            ),
            PermissionStatus::Provisional => fail(
                id,
                name,
                false,
                "delivered quietly, without banners".into(),
                format!("choose Banners in {SYSTEM_SETTINGS}"),
            ),
        },
        Daemon::Answers {
            notifications: None,
            ..
        } => unknown(
            "no tray has reported the permission since the daemon started",
            Some("open Clusia.app"),
        ),
        Daemon::NotRunning | Daemon::Incompatible(_) | Daemon::Broken(_) => {
            unknown("unknown while the daemon does not answer", None)
        }
    }
}

fn gigabytes(bytes: u64) -> String {
    format!("{:.1} GB", bytes as f64 / GB as f64)
}

/// The report as the terminal shows it.
pub fn human(checks: &[Check]) -> String {
    let mut lines: Vec<String> = checks
        .iter()
        .map(|c| {
            let mark = match c.status {
                Status::Pass => "✓",
                Status::Fail => "✗",
                Status::Unknown => "?",
            };
            match &c.fix {
                Some(fix) => format!("{mark} {}: {}. Fix: {fix}", c.name, c.summary),
                None => format!("{mark} {}: {}", c.name, c.summary),
            }
        })
        .collect();
    let failed = failed(checks);
    lines.push(match failed {
        0 => "Everything Clúsia needs is in place.".into(),
        1 => "1 required check failed.".into(),
        n => format!("{n} required checks failed."),
    });
    lines.join("\n")
}

fn failed(checks: &[Check]) -> usize {
    checks
        .iter()
        .filter(|c| c.required && c.status == Status::Fail)
        .count()
}

/// Reads every fact. The daemon is only asked, never started.
pub(crate) async fn gather<M: Machine>(machine: &M, paths: &Paths, uid: u32) -> Facts {
    let launchd = launchd(machine, uid).await;
    let socket = paths.socket();
    let daemon = daemon(&socket).await;
    let gh = match machine.find("gh") {
        None => Gh::Missing,
        Some(gh) => match machine.run(&gh, &["auth", "status"], PROGRAM_LIMIT).await {
            Some(Ran { success: true, .. }) => Gh::LoggedIn,
            Some(_) | None => Gh::NotLoggedIn,
        },
    };
    let harnesses = ["claude", "codex"]
        .into_iter()
        .map(|name| (name, machine.find(name)))
        .collect();
    let colima = machine.find("colima").is_some();
    let engine = match machine.find("docker") {
        None => Engine::Missing { colima },
        Some(docker) => match machine
            .run(
                &docker,
                &["info", "--format", "{{.ServerVersion}}"],
                PROGRAM_LIMIT,
            )
            .await
        {
            Some(Ran { success: true, .. }) => Engine::Responds,
            Some(_) | None => Engine::Silent { colima },
        },
    };
    let data = paths.root().to_path_buf();
    let free = existing_ancestor(machine, &data).and_then(|dir| machine.free_bytes(&dir));
    Facts {
        cli_version: env!("CARGO_PKG_VERSION").to_string(),
        launchd,
        socket,
        daemon,
        app: app(machine),
        gh,
        harnesses,
        engine,
        disk: (data, free),
    }
}

/// The folder itself, or the nearest parent that exists: the data folder may not exist yet.
fn existing_ancestor<M: Machine>(machine: &M, dir: &Path) -> Option<PathBuf> {
    dir.ancestors()
        .find(|d| machine.free_bytes(d).is_some())
        .map(Path::to_path_buf)
}

async fn launchd<M: Machine>(machine: &M, uid: u32) -> Launchd {
    let target = format!("gui/{uid}/{}", launch_agent::LABEL);
    match machine
        .run(
            Path::new("/bin/launchctl"),
            &["print", &target],
            PROGRAM_LIMIT,
        )
        .await
    {
        None => Launchd::Unknown,
        Some(Ran { success: false, .. }) => Launchd::NotLoaded,
        Some(Ran { stdout, .. }) => parse_launchctl_print(&stdout),
    }
}

/// The job's state from `launchctl print`: its `state = running` and `pid = N` lines.
pub fn parse_launchctl_print(out: &str) -> Launchd {
    let value = |key: &str| {
        out.lines().find_map(|l| {
            let (k, v) = l.trim().split_once(" = ")?;
            (k == key).then(|| v.trim().to_string())
        })
    };
    let pid = value("pid").and_then(|p| p.parse().ok());
    match value("state").as_deref() {
        Some("running") => Launchd::Running { pid },
        _ if pid.is_some() => Launchd::Running { pid },
        _ => Launchd::Loaded,
    }
}

async fn daemon(socket: &Path) -> Daemon {
    let mut client = match Client::connect(socket, "clusia-doctor").await {
        Ok(client) => client,
        Err(ClientError::NotRunning(_)) => return Daemon::NotRunning,
        Err(e @ ClientError::Incompatible { .. }) => return Daemon::Incompatible(e.to_string()),
        Err(e) => return Daemon::Broken(e.to_string()),
    };
    let version = match client.request(Request::DaemonStatus).await {
        Ok(Reply::Status(s)) => s.version,
        Ok(other) => return Daemon::Broken(format!("unexpected reply {other:?}")),
        Err(e) => return Daemon::Broken(e.to_string()),
    };
    let notifications = match client.request(Request::GetNotificationState).await {
        Ok(Reply::NotificationState(s)) if s.permission_reported => Some(s.permission),
        Ok(_) | Err(_) => None,
    };
    Daemon::Answers {
        version,
        notifications,
    }
}

/// The installed bundle and the version its Info.plist carries.
fn app<M: Machine>(machine: &M) -> Option<App> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let candidates = [
        Some(PathBuf::from("/Applications")),
        home.map(|h| h.join("Applications")),
    ];
    candidates.into_iter().flatten().find_map(|dir| {
        let path = dir.join(BUNDLE);
        let plist = machine.read_file(&path.join("Contents/Info.plist"))?;
        Some(App {
            version: bundle_version(&plist),
            path,
        })
    })
}

pub fn bundle_version(plist: &[u8]) -> Option<String> {
    let value = plist::Value::from_reader(std::io::Cursor::new(plist)).ok()?;
    value
        .as_dictionary()?
        .get("CFBundleShortVersionString")?
        .as_string()
        .map(String::from)
}

/// `clusia doctor`: prints the report, and exits 1 when a required check failed.
pub async fn doctor(paths: &Paths, json: bool) -> Result<Output, CliError> {
    // SAFETY: getuid has no preconditions and cannot fail.
    let uid = unsafe { libc::getuid() };
    let facts = gather(&SystemMachine::from_env(), paths, uid).await;
    let checks = checks(&facts);
    let failed = failed(&checks);
    let output = Output {
        human: human(&checks),
        json: json!({ "ok": failed == 0, "checks": checks }),
    };
    if failed == 0 {
        return Ok(output);
    }
    // The report goes out before the error, which carries only the exit code's reason.
    if json {
        println!("{}", output.json);
    } else {
        println!("{}", output.human);
    }
    Err(CliError::Exit {
        code: 1,
        message: format!("{failed} required check(s) failed"),
    })
}

/// The real machine: programs on `$PATH` and the folders the daemon also searches.
pub struct SystemMachine {
    dirs: Vec<PathBuf>,
}

impl SystemMachine {
    fn from_env() -> Self {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        Self {
            dirs: search_dirs(std::env::var_os("PATH"), home),
        }
    }
}

/// `$PATH`, then the usual folders a login agent's `$PATH` lacks, as the daemon searches them.
pub fn search_dirs(path: Option<std::ffi::OsString>, home: Option<PathBuf>) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = path
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    let usual = [
        home.as_ref().map(|h| h.join(".local/bin")),
        home.as_ref().map(|h| h.join(".claude/local")),
        Some(PathBuf::from("/opt/homebrew/bin")),
        Some(PathBuf::from("/usr/local/bin")),
    ];
    for dir in usual.into_iter().flatten() {
        if !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
    dirs
}

fn executable(file: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(file).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

impl Machine for SystemMachine {
    async fn run(&self, program: &Path, args: &[&str], limit: Duration) -> Option<Ran> {
        let child = tokio::process::Command::new(program)
            .args(args)
            .stdin(std::process::Stdio::null())
            .kill_on_drop(true)
            .output();
        let out = tokio::time::timeout(limit, child).await.ok()?.ok()?;
        Some(Ran {
            success: out.status.success(),
            stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        })
    }

    fn find(&self, name: &str) -> Option<PathBuf> {
        // The same overrides the daemon follows, such as CLUSIA_GH_BIN.
        let key = format!("CLUSIA_{}_BIN", name.to_ascii_uppercase());
        if let Some(program) = std::env::var_os(key).filter(|p| !p.is_empty()) {
            let program = PathBuf::from(program);
            return executable(&program).then_some(program);
        }
        self.dirs
            .iter()
            .map(|dir| dir.join(name))
            .find(|candidate| executable(candidate))
    }

    fn read_file(&self, path: &Path) -> Option<Vec<u8>> {
        std::fs::read(path).ok()
    }

    fn free_bytes(&self, path: &Path) -> Option<u64> {
        let c = CString::new(path.as_os_str().as_bytes()).ok()?;
        let mut stat = std::mem::MaybeUninit::<libc::statvfs>::uninit();
        // SAFETY: `c` is a valid NUL-terminated path and `stat` is written by the call.
        if unsafe { libc::statvfs(c.as_ptr(), stat.as_mut_ptr()) } != 0 {
            return None;
        }
        // SAFETY: statvfs returned 0, so it filled `stat`.
        let stat = unsafe { stat.assume_init() };
        Some(u64::from(stat.f_bavail).saturating_mul(stat.f_frsize))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    use clusia_protocol::{
        ClientMessage, DaemonStatus, MessageReader, NotificationState, Outcome, PROTOCOL_VERSION,
        QuietHours, ServerMessage, write_message,
    };
    use tokio::net::UnixListener;

    /// A machine described by hand: programs by name, what each command prints, files, space.
    #[derive(Default)]
    struct FakeMachine {
        programs: HashMap<&'static str, PathBuf>,
        /// `program args…` to its result; a command not listed cannot start.
        replies: HashMap<String, Ran>,
        files: HashMap<PathBuf, Vec<u8>>,
        free: HashMap<PathBuf, u64>,
    }

    impl FakeMachine {
        fn program(mut self, name: &'static str) -> Self {
            self.programs
                .insert(name, PathBuf::from(format!("/opt/homebrew/bin/{name}")));
            self
        }

        fn reply(mut self, command: &str, success: bool, stdout: &str) -> Self {
            self.replies.insert(
                command.into(),
                Ran {
                    success,
                    stdout: stdout.into(),
                },
            );
            self
        }
    }

    impl Machine for FakeMachine {
        async fn run(&self, program: &Path, args: &[&str], _limit: Duration) -> Option<Ran> {
            let key = format!("{} {}", program.display(), args.join(" "));
            self.replies.get(&key).cloned()
        }

        fn find(&self, name: &str) -> Option<PathBuf> {
            self.programs.get(name).cloned()
        }

        fn read_file(&self, path: &Path) -> Option<Vec<u8>> {
            self.files.get(path).cloned()
        }

        fn free_bytes(&self, path: &Path) -> Option<u64> {
            self.free.get(path).copied()
        }
    }

    /// A daemon on `socket` that answers the status and the notification state, for as many
    /// connections as come.
    fn fake_daemon(socket: &Path, version: &str, permission: Option<PermissionStatus>) {
        let listener = UnixListener::bind(socket).unwrap();
        let version = version.to_string();
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let version = version.clone();
                tokio::spawn(async move {
                    let (r, mut w) = stream.into_split();
                    let mut r = MessageReader::new(r);
                    let _hello: ClientMessage = r.next().await.unwrap().unwrap();
                    let welcome = ServerMessage::Welcome {
                        protocol: PROTOCOL_VERSION,
                        daemon: version.clone(),
                    };
                    write_message(&mut w, &welcome).await.unwrap();
                    while let Ok(Some(ClientMessage::Request { id, cmd })) =
                        r.next::<ClientMessage>().await
                    {
                        let reply = match cmd {
                            Request::DaemonStatus => Reply::Status(DaemonStatus {
                                version: version.clone(),
                                pid: 42,
                                uptime_secs: 1,
                                clients: 1,
                                socket: String::new(),
                                notifications_permission: permission.unwrap_or_default(),
                            }),
                            Request::GetNotificationState => {
                                Reply::NotificationState(NotificationState {
                                    permission: permission.unwrap_or_default(),
                                    permission_reported: permission.is_some(),
                                    tray_running: true,
                                    follow_focus: true,
                                    quiet_hours: QuietHours {
                                        enabled: false,
                                        from: "19:00".into(),
                                        to: "09:00".into(),
                                        now: false,
                                    },
                                    waiting: 0,
                                    last_posted: None,
                                    last_refused: None,
                                })
                            }
                            other => panic!("doctor asked the daemon for {other:?}"),
                        };
                        let response = ServerMessage::Response {
                            id,
                            result: Outcome::Ok(reply),
                        };
                        write_message(&mut w, &response).await.unwrap();
                    }
                });
            }
        });
    }

    const RUNNING: &str = "gui/501/io.github.rzorzal.clusia.daemon = {\n\tactive count = 1\n\tstate = running\n\tpid = 4242\n}\n";

    fn healthy(data: &Path) -> FakeMachine {
        let mut m = FakeMachine::default()
            .program("gh")
            .program("claude")
            .program("docker")
            .reply(
                &format!("/bin/launchctl print gui/501/{}", launch_agent::LABEL),
                true,
                RUNNING,
            )
            .reply("/opt/homebrew/bin/gh auth status", true, "")
            .reply(
                "/opt/homebrew/bin/docker info --format {{.ServerVersion}}",
                true,
                "28.0.1\n",
            );
        m.free.insert(data.to_path_buf(), 200 * GB);
        m.files.insert(
            PathBuf::from("/Applications/Clusia.app/Contents/Info.plist"),
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict><key>CFBundleShortVersionString</key><string>{}</string></dict></plist>"#,
                env!("CARGO_PKG_VERSION")
            )
            .into_bytes(),
        );
        m
    }

    fn by_id<'a>(checks: &'a [Check], id: &str) -> &'a Check {
        checks
            .iter()
            .find(|c| c.id == id)
            .unwrap_or_else(|| panic!("no {id} check in {checks:#?}"))
    }

    #[tokio::test]
    async fn a_healthy_machine_passes_every_check() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::new(dir.path());
        fake_daemon(
            &paths.socket(),
            env!("CARGO_PKG_VERSION"),
            Some(PermissionStatus::Allowed),
        );
        let facts = gather(&healthy(dir.path()), &paths, 501).await;
        assert_eq!(facts.launchd, Launchd::Running { pid: Some(4242) });
        assert_eq!(
            facts.daemon,
            Daemon::Answers {
                version: env!("CARGO_PKG_VERSION").into(),
                notifications: Some(PermissionStatus::Allowed),
            }
        );
        let checks = checks(&facts);
        for c in &checks {
            assert_eq!(c.status, Status::Pass, "{c:#?}");
            assert_eq!(c.fix, None);
        }
        assert!(by_id(&checks, "harness").summary.contains("claude"));
        assert!(by_id(&checks, "disk").summary.contains("200.0 GB free"));
    }

    #[tokio::test]
    async fn a_stopped_daemon_fails_launchd_and_the_socket_and_leaves_notifications_unknown() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::new(dir.path());
        let mut machine = healthy(dir.path());
        machine.replies.insert(
            format!("/bin/launchctl print gui/501/{}", launch_agent::LABEL),
            Ran {
                success: false,
                stdout: String::new(),
            },
        );
        let facts = gather(&machine, &paths, 501).await;
        assert_eq!(facts.launchd, Launchd::NotLoaded);
        assert_eq!(facts.daemon, Daemon::NotRunning);
        let checks = checks(&facts);
        let launchd = by_id(&checks, "launchd");
        assert_eq!(launchd.status, Status::Fail);
        assert!(launchd.fix.as_deref().unwrap().contains("install.sh"));
        assert_eq!(
            by_id(&checks, "socket").fix.as_deref(),
            Some("clusia daemon start")
        );
        assert_eq!(by_id(&checks, "notifications").status, Status::Unknown);
    }

    fn facts() -> Facts {
        Facts {
            cli_version: "0.2.0".into(),
            launchd: Launchd::Running { pid: Some(1) },
            socket: PathBuf::from("/tmp/clusia.sock"),
            daemon: Daemon::Answers {
                version: "0.2.0".into(),
                notifications: Some(PermissionStatus::Allowed),
            },
            app: Some(App {
                path: PathBuf::from("/Applications/Clusia.app"),
                version: Some("0.2.0".into()),
            }),
            gh: Gh::LoggedIn,
            harnesses: vec![
                ("claude", None),
                ("codex", Some("/usr/local/bin/codex".into())),
            ],
            engine: Engine::Responds,
            disk: (PathBuf::from("/data"), Some(50 * GB)),
        }
    }

    #[test]
    fn every_failure_says_how_to_fix_it() {
        let f = Facts {
            launchd: Launchd::Loaded,
            daemon: Daemon::Incompatible("protocol 9".into()),
            app: None,
            gh: Gh::Missing,
            harnesses: vec![("claude", None), ("codex", None)],
            engine: Engine::Missing { colima: false },
            disk: (PathBuf::from("/data"), Some(2 * GB)),
            ..facts()
        };
        let checks = checks(&f);
        for c in &checks {
            if c.status == Status::Fail {
                assert!(c.fix.as_deref().is_some_and(|f| !f.is_empty()), "{c:#?}");
            }
        }
        assert!(
            by_id(&checks, "launchd")
                .fix
                .as_deref()
                .unwrap()
                .starts_with("launchctl kickstart gui/")
        );
        assert!(
            by_id(&checks, "gh")
                .fix
                .as_deref()
                .unwrap()
                .contains("brew install gh")
        );
        assert!(by_id(&checks, "disk").summary.contains("only 2.0 GB free"));
        let containers = by_id(&checks, "containers");
        assert!(!containers.required, "docker is optional");
        assert!(containers.fix.as_deref().unwrap().contains("colima"));
    }

    #[test]
    fn versions_that_differ_fail_and_list_all_three() {
        let f = Facts {
            daemon: Daemon::Answers {
                version: "0.1.0".into(),
                notifications: None,
            },
            ..facts()
        };
        let c = versions_check(&f);
        assert_eq!(c.status, Status::Fail);
        assert_eq!(c.summary, "CLI 0.2.0, daemon 0.1.0, app 0.2.0 differ");
        assert_eq!(versions_check(&facts()).status, Status::Pass);
        let unknown = Facts {
            daemon: Daemon::NotRunning,
            ..facts()
        };
        assert_eq!(
            versions_check(&unknown).status,
            Status::Pass,
            "an unknown daemon version is the socket check's failure, not a mismatch"
        );
    }

    #[test]
    fn docker_that_does_not_answer_points_at_what_is_installed() {
        let colima = Facts {
            engine: Engine::Silent { colima: true },
            ..facts()
        };
        assert_eq!(engine_check(&colima).fix.as_deref(), Some("colima start"));
        let desktop = Facts {
            engine: Engine::Silent { colima: false },
            ..facts()
        };
        assert_eq!(
            engine_check(&desktop).fix.as_deref(),
            Some("start Docker Desktop")
        );
    }

    #[test]
    fn each_notification_permission_has_its_line() {
        let with = |p| Facts {
            daemon: Daemon::Answers {
                version: "0.2.0".into(),
                notifications: p,
            },
            ..facts()
        };
        let check = |p| notifications_check(&with(p));
        assert_eq!(check(Some(PermissionStatus::Allowed)).status, Status::Pass);
        assert!(
            check(Some(PermissionStatus::Denied))
                .fix
                .unwrap()
                .contains("System Settings")
        );
        assert_eq!(
            check(Some(PermissionStatus::NotDetermined)).fix.as_deref(),
            Some("clusia notifications test")
        );
        assert!(
            check(Some(PermissionStatus::Provisional))
                .fix
                .unwrap()
                .contains("Banners")
        );
        assert_eq!(check(None).status, Status::Unknown);
    }

    #[test]
    fn the_report_has_one_line_per_check_and_counts_only_required_failures() {
        let f = Facts {
            gh: Gh::NotLoggedIn,
            engine: Engine::Missing { colima: false },
            ..facts()
        };
        let checks = checks(&f);
        let text = human(&checks);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), checks.len() + 1, "{text}");
        assert!(
            lines.contains(&"✗ GitHub CLI: gh is not logged in. Fix: gh auth login (or store a token with clusia auth login)"),
            "{text}"
        );
        assert!(
            lines.iter().any(|l| l.starts_with("✓ Login agent:")),
            "{text}"
        );
        assert!(
            lines
                .iter()
                .any(|l| l.starts_with("✗ Containers (optional):")),
            "{text}"
        );
        assert_eq!(lines.last(), Some(&"1 required check failed."));
        let json = serde_json::to_value(&checks).unwrap();
        assert_eq!(json[3]["id"], "gh");
        assert_eq!(json[3]["status"], "fail");
        assert_eq!(json[3]["required"], true);
    }

    #[test]
    fn launchctl_print_gives_the_state_and_the_pid() {
        assert_eq!(
            parse_launchctl_print(RUNNING),
            Launchd::Running { pid: Some(4242) }
        );
        assert_eq!(
            parse_launchctl_print("job = {\n\tstate = not running\n\tlast exit code = 1\n}\n"),
            Launchd::Loaded
        );
    }

    #[test]
    fn the_bundle_version_comes_from_info_plist() {
        let plist = br#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict><key>CFBundleShortVersionString</key><string>0.3.1</string></dict></plist>"#;
        assert_eq!(bundle_version(plist).as_deref(), Some("0.3.1"));
        assert_eq!(bundle_version(b"not a plist"), None);
    }

    #[test]
    fn programs_are_searched_on_path_then_where_a_login_agent_cannot_see() {
        assert_eq!(
            search_dirs(Some("/usr/bin".into()), Some(PathBuf::from("/Users/octo"))),
            [
                "/usr/bin",
                "/Users/octo/.local/bin",
                "/Users/octo/.claude/local",
                "/opt/homebrew/bin",
                "/usr/local/bin"
            ]
            .map(PathBuf::from)
        );
    }
}
