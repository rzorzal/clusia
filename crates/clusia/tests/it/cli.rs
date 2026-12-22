//! End-to-end: the real `clusia` binary driving the real `clusiad` binary.
//! Requires `cargo test --workspace` (which builds `clusiad` next to `clusia`).

use std::path::PathBuf;
use std::process::{Command, Output};

fn clusiad_bin() -> PathBuf {
    // target/<profile>/deps/cli-<hash> → target/<profile>/clusiad
    let exe = std::env::current_exe().unwrap();
    let bin = exe.parent().unwrap().parent().unwrap().join("clusiad");
    assert!(
        bin.exists(),
        "clusiad not built at {}; run `cargo test --workspace`",
        bin.display()
    );
    bin
}

struct Home {
    dir: tempfile::TempDir,
}

impl Home {
    fn new() -> Self {
        Self {
            dir: tempfile::tempdir().unwrap(),
        }
    }

    fn clusia(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_clusia"))
            .arg("--home")
            .arg(self.dir.path())
            .args(args)
            .env("CLUSIA_DAEMON_BIN", clusiad_bin())
            .env("CLUSIA_GITHUB_API", "http://127.0.0.1:9")
            .env("CLUSIA_GH_BIN", "/nonexistent/gh")
            .env("CLUSIA_SECRET_STORE", "memory")
            .env("CLUSIA_TRAY_BIN", "none")
            .env("CLUSIA_CLAUDE_BIN", "/nonexistent/claude")
            .env("CLUSIA_CODEX_BIN", "/nonexistent/codex")
            .env("CLUSIA_DOCKER_BIN", "/nonexistent/docker")
            .env("CLUSIA_SANDBOX_EXEC_BIN", "/nonexistent/sandbox-exec")
            .env_remove("CLUSIA_GITHUB_TOKEN")
            .output()
            .unwrap()
    }
}

/// The pids of every clusiad serving `home`, whichever client started it.
fn daemons_of(home: &std::path::Path) -> Vec<String> {
    let name = home.file_name().unwrap().to_string_lossy();
    let out = Command::new("pgrep")
        .args(["-f", &format!("clusiad --home .*{name}")])
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout)
        .split_whitespace()
        .map(String::from)
        .collect()
}

impl Drop for Home {
    /// Stops the daemon the test started; one that does not stop in time is killed and waited
    /// for, so no test leaves a daemon running on a deleted home. One that outlives the kill
    /// too (a zombie, an unkillable process) fails the test instead of hanging it.
    fn drop(&mut self) {
        let _ = self.clusia(&["daemon", "stop"]);
        let start = std::time::Instant::now();
        let kill_after = std::time::Duration::from_secs(5);
        let give_up = std::time::Duration::from_secs(10);
        loop {
            let left = daemons_of(self.dir.path());
            if left.is_empty() {
                return;
            }
            if start.elapsed() > give_up {
                let message = format!("daemons still running after kill -9: {left:?}");
                // A panic while already unwinding would abort the whole test binary.
                if std::thread::panicking() {
                    eprintln!("{message}");
                    return;
                }
                panic!("{message}");
            }
            if start.elapsed() > kill_after {
                for pid in &left {
                    let _ = Command::new("kill").args(["-9", pid]).status();
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }
}

#[test]
fn a_dropped_home_leaves_no_daemon_behind() {
    let h = Home::new();
    assert!(h.clusia(&["daemon", "start"]).status.success());
    let dir = h.dir.path().to_path_buf();
    assert_eq!(daemons_of(&dir).len(), 1, "the started daemon is found");
    drop(h);
    assert!(daemons_of(&dir).is_empty());
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).trim().to_string()
}

#[test]
fn status_without_daemon_exits_3_with_hint() {
    let h = Home::new();
    let o = h.clusia(&["daemon", "status"]);
    assert_eq!(o.status.code(), Some(3));
    assert!(stderr(&o).contains("clusia daemon start"), "{}", stderr(&o));
}

#[test]
fn json_errors_are_machine_readable() {
    let h = Home::new();
    let o = h.clusia(&["--json", "daemon", "status"]);
    let v: serde_json::Value = serde_json::from_str(&stderr(&o)).unwrap();
    assert_eq!(v["error"]["kind"], "not_running");
}

#[test]
fn full_lifecycle() {
    let h = Home::new();
    let o = h.clusia(&["daemon", "start"]);
    assert!(o.status.success(), "{}", stderr(&o));
    assert!(stdout(&o).contains("started"), "{}", stdout(&o));

    let o = h.clusia(&["--json", "daemon", "status"]);
    assert!(o.status.success(), "{}", stderr(&o));
    let v: serde_json::Value = serde_json::from_str(&stdout(&o)).unwrap();
    assert!(v["pid"].as_u64().unwrap() > 0);

    let o = h.clusia(&["config", "set", "github.poll_interval_secs", "120"]);
    assert_eq!(
        stdout(&o),
        "github.poll_interval_secs = 120",
        "{}",
        stderr(&o)
    );
    assert_eq!(
        stdout(&h.clusia(&["config", "get", "github.poll_interval_secs"])),
        "120"
    );
    assert!(stdout(&h.clusia(&["config", "show"])).contains("poll_interval_secs = 120"));

    let o = h.clusia(&["daemon", "stop"]);
    assert!(o.status.success(), "{}", stderr(&o));
    assert_eq!(stdout(&o), "Clúsia daemon stopped");
    assert_eq!(h.clusia(&["daemon", "status"]).status.code(), Some(3));
}

#[test]
fn notifications_status_and_test_say_why_nothing_shows() {
    let h = Home::new();
    assert_eq!(
        h.clusia(&["notifications", "status"]).status.code(),
        Some(3)
    );
    assert!(h.clusia(&["daemon", "start"]).status.success());

    let o = h.clusia(&["--json", "notifications", "status"]);
    assert!(o.status.success(), "{}", stderr(&o));
    let v: serde_json::Value = serde_json::from_str(&stdout(&o)).unwrap();
    assert_eq!(v["tray_running"], false);
    assert_eq!(v["permission"], "not_determined");
    assert_eq!(v["permission_reported"], false);
    assert_eq!(v["follow_focus"], true);
    assert!(v["waiting"].is_u64(), "{v}");

    let o = h.clusia(&["notifications", "status"]);
    let text = stdout(&o);
    assert!(text.contains("macOS permission: unknown"), "{text}");
    assert!(text.contains("Tray:             not running"), "{text}");

    // No tray in tests: the test notification is refused before it gets anywhere.
    let o = h.clusia(&["notifications", "test"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(stderr(&o).contains("tray is not running"), "{}", stderr(&o));
}

#[test]
fn invalid_config_value_exits_1() {
    let h = Home::new();
    assert!(h.clusia(&["daemon", "start"]).status.success());
    let o = h.clusia(&["config", "set", "github.poll_interval_secs", "abc"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(
        stderr(&o).contains("github.poll_interval_secs"),
        "{}",
        stderr(&o)
    );
}

#[test]
fn switching_the_harness_clears_the_program_of_the_old_one() {
    let h = Home::new();
    assert!(h.clusia(&["daemon", "start"]).status.success());
    let o = h.clusia(&[
        "config",
        "set",
        "harness.program",
        "/opt/homebrew/bin/claude",
    ]);
    assert!(o.status.success(), "{}", stderr(&o));
    let o = h.clusia(&["config", "set", "harness.kind", "codex"]);
    assert!(o.status.success(), "{}", stderr(&o));
    assert_eq!(stdout(&h.clusia(&["config", "get", "harness.program"])), "");
    // Setting the same kind again leaves a program alone.
    let o = h.clusia(&["config", "set", "harness.program", "/opt/bin/codex"]);
    assert!(o.status.success(), "{}", stderr(&o));
    let o = h.clusia(&["config", "set", "harness.kind", "codex"]);
    assert!(o.status.success(), "{}", stderr(&o));
    assert_eq!(
        stdout(&h.clusia(&["config", "get", "harness.program"])),
        "/opt/bin/codex"
    );
}

#[test]
fn the_harness_can_be_switched_to_codex_and_keeps_its_own_flags() {
    let h = Home::new();
    assert!(h.clusia(&["daemon", "start"]).status.success());
    let o = h.clusia(&["config", "set", "harness.kind", "codex"]);
    assert_eq!(stdout(&o), "harness.kind = codex", "{}", stderr(&o));
    assert_eq!(
        stdout(&h.clusia(&["config", "get", "harness.kind"])),
        "codex"
    );
    // `--sandbox` is Codex's to set; `--permission-mode` is only Claude Code's.
    let o = h.clusia(&[
        "config",
        "set",
        "harness.extra_args",
        "--",
        "--sandbox read-only",
    ]);
    assert_eq!(o.status.code(), Some(1), "{}", stderr(&o));
    assert!(
        stderr(&o).contains("must not set --sandbox"),
        "{}",
        stderr(&o)
    );
    let o = h.clusia(&[
        "config",
        "set",
        "harness.extra_args",
        "--",
        "--permission-mode plan",
    ]);
    assert!(o.status.success(), "{}", stderr(&o));
    let o = h.clusia(&["config", "set", "harness.kind", "claude-code"]);
    assert_eq!(o.status.code(), Some(1), "{}", stderr(&o));
    assert!(
        stderr(&o).contains("must not set --permission-mode"),
        "{}",
        stderr(&o)
    );
    assert_eq!(
        stdout(&h.clusia(&["config", "get", "harness.kind"])),
        "codex"
    );
}

#[test]
fn a_custom_command_is_switched_on_named_and_cleared_on_the_way_out() {
    let h = Home::new();
    assert!(h.clusia(&["daemon", "start"]).status.success());
    let o = h.clusia(&["config", "set", "harness.kind", "custom"]);
    assert_eq!(stdout(&o), "harness.kind = custom", "{}", stderr(&o));
    let o = h.clusia(&["config", "set", "harness.program", "/opt/bin/echo-harness"]);
    assert!(o.status.success(), "{}", stderr(&o));
    let o = h.clusia(&["config", "set", "harness.custom_name", "Echo"]);
    assert_eq!(stdout(&o), "harness.custom_name = Echo", "{}", stderr(&o));
    // Setting the same kind again changes nothing.
    assert!(
        h.clusia(&["config", "set", "harness.kind", "custom"])
            .status
            .success()
    );
    assert_eq!(
        stdout(&h.clusia(&["config", "get", "harness.custom_name"])),
        "Echo"
    );

    let long = "x".repeat(41);
    let o = h.clusia(&["config", "set", "harness.custom_name", &long]);
    assert_eq!(o.status.code(), Some(1), "{}", stderr(&o));
    assert!(
        stderr(&o).contains("harness.custom_name must be at most 40 characters"),
        "{}",
        stderr(&o)
    );

    let o = h.clusia(&["config", "set", "harness.kind", "codex"]);
    assert!(o.status.success(), "{}", stderr(&o));
    for key in ["harness.program", "harness.custom_name"] {
        assert_eq!(stdout(&h.clusia(&["config", "get", key])), "", "{key}");
    }
}

#[test]
fn start_twice_reports_already_running() {
    let h = Home::new();
    assert!(h.clusia(&["daemon", "start"]).status.success());
    let o = h.clusia(&["daemon", "start"]);
    assert!(o.status.success());
    assert!(stdout(&o).contains("already running"), "{}", stdout(&o));
}

#[test]
fn commands_autostart_the_daemon() {
    let h = Home::new();
    let o = h.clusia(&["config", "get", "github.host"]);
    assert!(o.status.success(), "{}", stderr(&o));
    assert_eq!(stdout(&o), "github.com");
    assert!(
        stderr(&o).contains("started the Clúsia daemon"),
        "{}",
        stderr(&o)
    );
    assert!(h.clusia(&["daemon", "status"]).status.success());
}

impl Home {
    /// Like `clusia`, but the auto-started daemon talks to `api` with `token`.
    fn clusia_github(
        &self,
        api: &str,
        token: Option<&str>,
        args: &[&str],
        stdin: Option<&str>,
    ) -> Output {
        use std::io::Write;
        let mut child = self.spawn_github(api, token, args);
        {
            let mut input = child.stdin.take().unwrap();
            if let Some(s) = stdin {
                input.write_all(s.as_bytes()).unwrap();
            }
        }
        child.wait_with_output().unwrap()
    }

    /// Starts `clusia args` against `api` with piped stdio and returns it still running.
    fn spawn_github(&self, api: &str, token: Option<&str>, args: &[&str]) -> std::process::Child {
        self.spawn_with_stdin(api, token, args, std::process::Stdio::piped())
    }

    /// Like `spawn_github`, with `stdin` as the process's standard input.
    fn spawn_with_stdin(
        &self,
        api: &str,
        token: Option<&str>,
        args: &[&str],
        stdin: std::process::Stdio,
    ) -> std::process::Child {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_clusia"));
        cmd.arg("--home")
            .arg(self.dir.path())
            .args(args)
            .env("CLUSIA_DAEMON_BIN", clusiad_bin())
            .env("CLUSIA_GITHUB_API", api)
            .env("CLUSIA_GH_BIN", "/nonexistent/gh")
            .env("CLUSIA_SECRET_STORE", "memory")
            .env("CLUSIA_TRAY_BIN", "none")
            .env("CLUSIA_CLAUDE_BIN", "/nonexistent/claude")
            .env("CLUSIA_CODEX_BIN", "/nonexistent/codex")
            .env("CLUSIA_DOCKER_BIN", "/nonexistent/docker")
            .env("CLUSIA_SANDBOX_EXEC_BIN", "/nonexistent/sandbox-exec")
            .env_remove("CLUSIA_GITHUB_TOKEN")
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .stdin(stdin);
        if let Some(t) = token {
            cmd.env("CLUSIA_GITHUB_TOKEN", t);
        }
        cmd.spawn().unwrap()
    }
}

fn mock_github() -> (tokio::runtime::Runtime, wiremock::MockServer) {
    mock_github_with_delay(std::time::Duration::ZERO)
}

/// Every search response is delayed by `delay`, so a slow first sync is observable.
fn mock_github_with_delay(
    delay: std::time::Duration,
) -> (tokio::runtime::Runtime, wiremock::MockServer) {
    use serde_json::json;
    use wiremock::matchers::{method, path, query_param};
    use wiremock::{Mock, ResponseTemplate};
    let rt = tokio::runtime::Runtime::new().unwrap();
    let server = rt.block_on(async {
        let server = wiremock::MockServer::start().await;
        let issue = |n: u64, repo: &str, draft: bool| json!({
            "number": n, "title": format!("PR {n}"), "html_url": format!("https://github.com/{repo}/pull/{n}"),
            "user": { "login": "maria" }, "draft": draft, "updated_at": "2026-10-01T12:00:00Z",
            "comments": 0, "repository_url": format!("https://api.github.com/repos/{repo}")
        });
        Mock::given(method("GET")).and(path("/search/issues"))
            .and(query_param("q", "is:pr is:open archived:false review-requested:@me"))
            .respond_with(ResponseTemplate::new(200).set_delay(delay).set_body_json(json!({ "items": [issue(7, "acme/widgets", false)] })))
            .mount(&server).await;
        Mock::given(method("GET")).and(path("/search/issues"))
            .and(query_param("q", "is:pr is:open archived:false author:@me"))
            .respond_with(ResponseTemplate::new(200).set_delay(delay).set_body_json(json!({ "items": [issue(3, "me/tool", true)] })))
            .mount(&server).await;
        Mock::given(method("GET")).and(path("/user"))
            .respond_with(ResponseTemplate::new(200).insert_header("x-oauth-scopes", "repo").set_body_json(json!({ "login": "octo" })))
            .mount(&server).await;
        server
    });
    (rt, server)
}

#[test]
fn prs_lists_both_sections() {
    let (_rt, gh) = mock_github();
    let h = Home::new();
    assert!(
        h.clusia_github(&gh.uri(), Some("tok"), &["sync"], None)
            .status
            .success()
    );
    let o = h.clusia_github(&gh.uri(), Some("tok"), &["prs"], None);
    assert!(o.status.success(), "{}", stderr(&o));
    let out = stdout(&o);
    assert!(out.contains("Assigned to me (1)"), "{out}");
    assert!(out.contains("acme/widgets#7  PR 7  @maria"), "{out}");
    assert!(out.contains("Mine (1)"), "{out}");
    assert!(out.contains("me/tool#3  PR 3  @maria [draft]"), "{out}");
}

#[test]
fn prs_lists_on_a_cold_start() {
    let (_rt, gh) = mock_github_with_delay(std::time::Duration::from_millis(500));
    let h = Home::new();
    let o = h.clusia_github(&gh.uri(), Some("tok"), &["prs"], None);
    assert!(o.status.success(), "{}", stderr(&o));
    let out = stdout(&o);
    assert!(out.contains("Assigned to me (1)"), "{out}");
    assert!(out.contains("acme/widgets#7"), "{out}");
}

#[test]
fn prs_json_respects_filters() {
    let (_rt, gh) = mock_github();
    let h = Home::new();
    assert!(
        h.clusia_github(&gh.uri(), Some("tok"), &["sync"], None)
            .status
            .success()
    );
    let o = h.clusia_github(&gh.uri(), Some("tok"), &["--json", "prs", "--mine"], None);
    let v: serde_json::Value = serde_json::from_str(&stdout(&o)).unwrap();
    assert!(v.get("assigned").is_none());
    assert_eq!(v["mine"][0]["pr"], "me/tool#3");
    assert_eq!(v["sync"]["state"], "online");
}

#[test]
fn prs_without_token_explains_sync_state() {
    let (_rt, gh) = mock_github();
    let h = Home::new();
    let o = h.clusia_github(&gh.uri(), None, &["prs"], None);
    assert!(o.status.success(), "{}", stderr(&o));
    assert!(stdout(&o).contains("(none)"));
    let o = h.clusia_github(&gh.uri(), None, &["sync"], None);
    assert!(stdout(&o).contains("sync: unauthorized"), "{}", stdout(&o));
}

#[test]
fn auth_login_reads_piped_stdin_and_status_never_prints_token() {
    let (_rt, gh) = mock_github();
    let h = Home::new();
    let o = h.clusia_github(
        &gh.uri(),
        None,
        &["auth", "login"],
        Some("ghp_secret_value\n"),
    );
    assert!(o.status.success(), "{}", stderr(&o));
    assert_eq!(stdout(&o), "Token saved to the Keychain");
    let o = h.clusia_github(&gh.uri(), None, &["auth", "status"], None);
    assert!(o.status.success(), "{}", stderr(&o));
    let out = stdout(&o);
    assert!(
        out.contains("Logged in to github.com as @octo (token from pat)"),
        "{out}"
    );
    assert!(out.contains("scopes: repo"));
    assert!(!out.contains("ghp_secret_value") && !stderr(&o).contains("ghp_secret_value"));
    let o = h.clusia_github(&gh.uri(), None, &["auth", "logout"], None);
    assert_eq!(stdout(&o), "Token removed");
    assert_eq!(
        h.clusia_github(&gh.uri(), None, &["auth", "status"], None)
            .status
            .code(),
        Some(1)
    );
}

#[test]
fn auth_login_with_empty_stdin_fails() {
    let (_rt, gh) = mock_github();
    let h = Home::new();
    let o = h.clusia_github(&gh.uri(), None, &["auth", "login"], Some(""));
    assert_eq!(o.status.code(), Some(1));
}

#[test]
fn worktree_rejects_invalid_pr() {
    let h = Home::new();
    let o = h.clusia(&["worktree", "not-a-pr"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(stderr(&o).contains("owner/repo#number"), "{}", stderr(&o));
}

#[test]
fn too_long_home_fails_before_running() {
    let h = Home::new();
    let base = h.dir.path().display().to_string();
    let long = format!(
        "{base}/{}",
        "h".repeat(110usize.saturating_sub(base.len() + 1))
    );
    assert!(long.len() >= 110);
    for args in [
        &["daemon", "status"][..],
        &["config", "get", "github.host"][..],
    ] {
        let o = Command::new(env!("CARGO_BIN_EXE_clusia"))
            .arg("--home")
            .arg(&long)
            .args(args)
            .env("CLUSIA_DAEMON_BIN", clusiad_bin())
            .env("CLUSIA_TRAY_BIN", "none")
            .env("CLUSIA_CLAUDE_BIN", "/nonexistent/claude")
            .env("CLUSIA_CODEX_BIN", "/nonexistent/codex")
            .env("CLUSIA_DOCKER_BIN", "/nonexistent/docker")
            .env("CLUSIA_SANDBOX_EXEC_BIN", "/nonexistent/sandbox-exec")
            .output()
            .unwrap();
        assert_eq!(o.status.code(), Some(1), "{}", stderr(&o));
        assert!(stderr(&o).contains("at most 103"), "{}", stderr(&o));
    }
}

mod review_flow {
    use super::*;
    use clusia_harness::testkit::{
        FakeClaude, Script, Turn, diagram_block, diagram_plan_block, finding_block,
        keyword_placement_block, keyword_plan_block, pass_block, revalidation_block, story_block,
    };
    use serde_json::json;
    use std::path::{Path, PathBuf};
    use wiremock::matchers::{body_partial_json, body_string_contains, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    /// Answers GraphQL requests whose body contains `contains` (and whose `input` includes
    /// `input`, when given) with `data`.
    fn graphql(contains: &str, input: Option<serde_json::Value>, data: serde_json::Value) -> Mock {
        let mut mock = Mock::given(method("POST"))
            .and(path("/graphql"))
            .and(body_string_contains(contains));
        if let Some(input) = input {
            mock = mock.and(body_partial_json(
                json!({ "variables": { "input": input } }),
            ));
        }
        mock.respond_with(ResponseTemplate::new(200).set_body_json(json!({ "data": data })))
    }

    fn git(dir: &Path, args: &[&str]) -> String {
        let out = Command::new("git")
            .args([
                "-c",
                "user.name=T",
                "-c",
                "user.email=t@example.com",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    #[test]
    fn open_branch_reviews_a_local_branch_without_github() {
        let h = Home::new();
        let tmp = tempfile::tempdir().unwrap();
        let repo = tmp.path().join("widgets");
        std::fs::create_dir(&repo).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        std::fs::write(repo.join("lib.rs"), "fn a() {}\n").unwrap();
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-qm", "init"]);
        git(&repo, &["checkout", "-qb", "feature/login"]);
        std::fs::write(repo.join("lib.rs"), "fn a() {}\nfn login() {}\n").unwrap();
        git(&repo, &["commit", "-qam", "feat: log in"]);
        git(&repo, &["checkout", "-q", "main"]);

        let repo_arg = repo.to_str().unwrap();
        let o = h.clusia(&["open", "--branch", "feature/login", repo_arg]);
        assert!(o.status.success(), "{}", stderr(&o));
        let out = stdout(&o);
        assert!(
            out.starts_with("_local/widgets#1000000001 · feat: log in (@T)"),
            "{out}"
        );
        assert!(out.contains("+1 −0 · 1 file · you are reviewing"), "{out}");
        assert!(
            out.contains("local branch feature/login against main: nothing is published to GitHub"),
            "{out}"
        );
        assert!(
            stderr(&o).contains("_local/widgets#1000000001 · feature/login compared with main"),
            "{}",
            stderr(&o)
        );

        let o = h.clusia(&[
            "review",
            "publish",
            "_local/widgets#1000000001",
            "--verdict",
            "approve",
        ]);
        assert_eq!(o.status.code(), Some(1));
        assert!(
            stderr(&o).contains("nothing is published to GitHub"),
            "{}",
            stderr(&o)
        );

        let o = h.clusia(&["open", "--branch", "nope", repo_arg]);
        assert_eq!(o.status.code(), Some(1));
        assert!(
            stderr(&o).contains("no branch named \"nope\""),
            "{}",
            stderr(&o)
        );
        let o = h.clusia(&["open", "--base", "main", "acme/widgets#7"]);
        assert_eq!(o.status.code(), Some(2), "--base needs --branch");

        let o = h.clusia(&["branches", repo_arg]);
        assert!(o.status.success(), "{}", stderr(&o));
        let out = stdout(&o);
        let lines: Vec<&str> = out.lines().collect();
        assert!(lines[0].ends_with("widgets · compared with main"), "{out}");
        assert!(lines[1].starts_with("* main  "), "{out}");
        assert!(lines[2].starts_with("  feature/login  "), "{out}");
        assert!(lines[2].contains("↑1 ↓0 · feat: log in"), "{out}");
        let o = h.clusia(&["--json", "branches", repo_arg]);
        assert!(o.status.success(), "{}", stderr(&o));
        let v: serde_json::Value = serde_json::from_str(&stdout(&o)).unwrap();
        assert_eq!(v["base"], "main");
        assert_eq!(v["branches"][0]["name"], "main");
        assert_eq!(v["branches"][0]["current"], true);
        assert_eq!(v["branches"][1]["ahead"], 1);
        let o = h.clusia(&["branches", tmp.path().to_str().unwrap()]);
        assert_eq!(o.status.code(), Some(1));
        assert!(
            stderr(&o).contains("is not inside a git repository"),
            "{}",
            stderr(&o)
        );
    }

    /// origin.git with main, plus PR #7 whose feature.txt is "one\ntwo\nthree\n". Returns (origin, base, head).
    fn origin(root: &Path) -> (PathBuf, String, String) {
        let origin = root.join("origin.git");
        let seed = root.join("seed");
        git(
            root,
            &[
                "init",
                "-q",
                "--bare",
                "-b",
                "main",
                origin.to_str().unwrap(),
            ],
        );
        git(root, &["init", "-q", "-b", "main", seed.to_str().unwrap()]);
        std::fs::write(seed.join("README.md"), "hi\n").unwrap();
        git(&seed, &["add", "."]);
        git(&seed, &["commit", "-q", "-m", "init"]);
        git(
            &seed,
            &["remote", "add", "origin", origin.to_str().unwrap()],
        );
        git(&seed, &["push", "-q", "origin", "main"]);
        let base = git(&seed, &["rev-parse", "HEAD"]);
        git(&seed, &["checkout", "-q", "-b", "feature"]);
        let head = advance(root, "one\ntwo\nthree\n");
        (origin, base, head)
    }

    fn advance(root: &Path, content: &str) -> String {
        let seed = root.join("seed");
        std::fs::write(seed.join("feature.txt"), content).unwrap();
        git(&seed, &["add", "."]);
        git(&seed, &["commit", "-q", "-m", "change"]);
        git(
            &seed,
            &["push", "-q", "-f", "origin", "feature:refs/pull/7/head"],
        );
        git(&seed, &["rev-parse", "HEAD"])
    }

    async fn mount(server: &MockServer, head: &str, base: &str, clone_url: &str) {
        let ok = |body: serde_json::Value| ResponseTemplate::new(200).set_body_json(body);
        let p = "/repos/acme/widgets";
        Mock::given(method("GET")).and(path(format!("{p}/pulls/7"))).respond_with(ok(json!({
            "number": 7, "title": "Add feature", "html_url": "https://github.com/acme/widgets/pull/7",
            "user": { "login": "maria" }, "updated_at": "2026-10-01T12:00:00Z",
            "additions": 3, "deletions": 0, "changed_files": 1,
            "base": { "ref": "main", "sha": base, "repo": { "clone_url": clone_url } },
            "head": { "ref": "feature", "sha": head, "repo": null }
        }))).mount(server).await;
        Mock::given(method("GET")).and(path(format!("{p}/pulls/7/files"))).respond_with(ok(json!([
            { "filename": "feature.txt", "status": "added", "additions": 3, "deletions": 0, "patch": "@@ -0,0 +1,4 @@\n+zero\n+one\n+two\n+three" }
        ]))).mount(server).await;
        for list in [
            "pulls/7/comments",
            "issues/7/comments",
            "pulls/7/reviews",
            "pulls/7/commits",
        ] {
            Mock::given(method("GET"))
                .and(path(format!("{p}/{list}")))
                .respond_with(ok(json!([])))
                .mount(server)
                .await;
        }
        Mock::given(method("GET"))
            .and(path(format!("{p}/commits/{head}/check-runs")))
            .respond_with(ok(json!({ "total_count": 0, "check_runs": [] })))
            .mount(server)
            .await;
        // `sync` polls the search API; an empty inbox is enough to go online.
        Mock::given(method("GET"))
            .and(path("/search/issues"))
            .respond_with(ok(json!({ "items": [] })))
            .mount(server)
            .await;
        Mock::given(method("GET"))
            .and(path("/user"))
            .respond_with(ok(json!({ "login": "me" })))
            .mount(server)
            .await;
        graphql(
            "headRefOid",
            None,
            json!({ "repository": { "pullRequest": {
                "id": "PR_7", "headRefOid": head, "reviews": { "nodes": [] }
            } } }),
        )
        .mount(server)
        .await;
        graphql(
            "reviewThreads",
            None,
            json!({ "repository": { "pullRequest": { "reviewThreads": {
                "pageInfo": { "hasNextPage": false, "endCursor": null }, "nodes": []
            } } } }),
        )
        .mount(server)
        .await;
    }

    #[test]
    fn open_failure_shows_the_failed_step() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let (_origin, base, head) = origin(tmp.path());
        let missing = tmp.path().join("no-such-origin.git");
        let server = rt.block_on(async {
            let s = MockServer::start().await;
            mount(&s, &head, &base, missing.to_str().unwrap()).await;
            s
        });
        let h = Home::new();
        let roots = tmp.path().join("roots");
        std::fs::create_dir_all(&roots).unwrap();
        let api = server.uri();
        let run = |args: &[&str]| h.clusia_github(&api, Some("tok"), args, None);
        let o = run(&[
            "config",
            "set",
            "repositories.roots",
            &format!("[\"{}\"]", roots.display()),
        ]);
        assert!(o.status.success(), "{}", stderr(&o));

        let o = run(&["open", "acme/widgets#7"]);
        assert!(!o.status.success());
        assert!(stderr(&o).contains("✗ repo"), "stderr={:?}", stderr(&o));
    }

    #[test]
    fn open_comment_relocate_publish() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let (origin, base, head) = origin(tmp.path());
        let clone_url = origin.to_str().unwrap().to_string();
        let server = rt.block_on(async {
            let s = MockServer::start().await;
            mount(&s, &head, &base, &clone_url).await;
            s
        });
        let h = Home::new();
        let roots = tmp.path().join("roots");
        std::fs::create_dir_all(&roots).unwrap();
        let api = server.uri();
        let run = |args: &[&str]| h.clusia_github(&api, Some("tok"), args, None);

        let o = run(&[
            "config",
            "set",
            "repositories.roots",
            &format!("[\"{}\"]", roots.display()),
        ]);
        assert!(o.status.success(), "{}", stderr(&o));

        let o = run(&["open", "acme/widgets#7"]);
        assert!(o.status.success(), "{}", stderr(&o));
        assert!(
            stdout(&o).contains("acme/widgets#7 · Add feature (@maria)"),
            "{}",
            stdout(&o)
        );
        assert!(stdout(&o).contains("worktree: "), "{}", stdout(&o));
        assert!(stderr(&o).contains("✓ branch"), "stderr={:?}", stderr(&o));

        let o = run(&["review", "look", "acme/widgets#7"]);
        assert!(o.status.success(), "{}", stderr(&o));
        let look = stdout(&o);
        assert!(look.starts_with("About 2 min to read"), "{look}");
        assert!(look.contains("  1. feature.txt:1–4  +4 −0"), "{look}");
        let o = run(&["--json", "review", "look", "acme/widgets#7"]);
        let page: serde_json::Value = serde_json::from_str(&stdout(&o)).unwrap();
        assert_eq!(page["ranked"][0]["path"], "feature.txt", "{page}");

        let o = run(&[
            "review",
            "comment",
            "acme/widgets#7",
            "feature.txt:2",
            "rename this",
        ]);
        assert_eq!(stdout(&o), "i1 added", "{}", stderr(&o));
        assert_eq!(
            run(&["review", "comment", "acme/widgets#7", "feature.txt:40", "x"])
                .status
                .code(),
            Some(1)
        );
        assert!(run(&["review", "close", "acme/widgets#7"]).status.success());

        // A new commit lands above the commented line.
        let new_head = advance(tmp.path(), "zero\none\ntwo\nthree\n");
        rt.block_on(async {
            server.reset().await;
            mount(&server, &new_head, &base, &clone_url).await;
        });
        assert!(run(&["sync"]).status.success());
        let status = stdout(&run(&["review", "status", "acme/widgets#7"]));
        assert!(status.contains("outdated"), "{status}");
        assert!(
            status.contains("feature.txt:3 (right)  rename this [moved from feature.txt:2]"),
            "{status}"
        );

        assert!(run(&["open", "acme/widgets#7"]).status.success());
        rt.block_on(async {
            let url = "https://github.com/acme/widgets/pull/7#pullrequestreview-1";
            graphql(
                "addPullRequestReview(",
                Some(json!({
                    "commitOID": new_head,
                    "threads": [{ "path": "feature.txt", "line": 3, "side": "RIGHT", "body": "rename this" }]
                })),
                json!({ "addPullRequestReview": { "pullRequestReview": {
                    "id": "PRR_1", "databaseId": 1, "url": url, "state": "PENDING"
                } } }),
            )
            .expect(1)
            .mount(&server)
            .await;
            graphql(
                "submitPullRequestReview",
                Some(json!({
                    "pullRequestReviewId": "PRR_1", "event": "REQUEST_CHANGES", "body": "Please rename."
                })),
                json!({ "submitPullRequestReview": { "pullRequestReview": {
                    "id": "PRR_1", "databaseId": 1, "url": url, "state": "CHANGES_REQUESTED"
                } } }),
            )
            .expect(1)
            .mount(&server)
            .await;
        });
        let o = run(&[
            "review",
            "publish",
            "acme/widgets#7",
            "--verdict",
            "request-changes",
            "--summary",
            "Please rename.",
        ]);
        assert!(o.status.success(), "{}", stderr(&o));
        assert_eq!(
            stdout(&o),
            "Published review: https://github.com/acme/widgets/pull/7#pullrequestreview-1"
        );
        assert_eq!(stdout(&run(&["review", "status"])), "No saved reviews");
        assert!(stdout(&run(&["activity"])).contains("Reviews published: 1 this week · 1 total"));
    }

    #[test]
    fn bad_location_fails_before_the_daemon() {
        let h = Home::new();
        let o = h.clusia(&["review", "comment", "acme/widgets#7", "nocolon", "x"]);
        assert_eq!(o.status.code(), Some(1));
        assert!(stderr(&o).contains("path:line"), "{}", stderr(&o));
        assert_eq!(
            h.clusia(&["daemon", "status"]).status.code(),
            Some(3),
            "no daemon was started"
        );
    }

    /// The fake `claude` answer: some text and one valid suggestion block.
    const ANSWER: &str = "The rename is needed.\n\n```clusia-suggestion\n{\"file\":\"feature.txt\",\"line\":2,\"body\":\"Rename this variable.\"}\n```\n";

    /// acme/widgets#7 on a mock GitHub and a local origin, a daemon that waits for the first
    /// question (no summary turn), and a fake `claude` running `script`.
    struct AgentWorld {
        home: Home,
        _server: MockServer,
        _rt: tokio::runtime::Runtime,
        tmp: tempfile::TempDir,
        api: String,
    }

    impl AgentWorld {
        fn new(script: Script) -> Self {
            let rt = tokio::runtime::Runtime::new().unwrap();
            let tmp = tempfile::tempdir().unwrap();
            let (origin, base, head) = origin(tmp.path());
            let clone_url = origin.to_str().unwrap().to_string();
            let server = rt.block_on(async {
                let s = MockServer::start().await;
                mount(&s, &head, &base, &clone_url).await;
                s
            });
            let roots = tmp.path().join("roots");
            std::fs::create_dir_all(&roots).unwrap();
            let fake = FakeClaude::install(&tmp.path().join("fake"), script);
            let world = Self {
                home: Home::new(),
                api: server.uri(),
                _server: server,
                _rt: rt,
                tmp,
            };
            for (key, value) in [
                ("repositories.roots", format!("[\"{}\"]", roots.display())),
                ("harness.on_open", "wait".to_string()),
                ("harness.check_security", "false".to_string()),
                ("harness.audit", "false".to_string()),
                ("harness.keywords_3d", "false".to_string()),
                ("harness.program", fake.display().to_string()),
            ] {
                let o = world.run(&["config", "set", key, &value]);
                assert!(o.status.success(), "{key}: {}", stderr(&o));
            }
            world
        }

        fn run(&self, args: &[&str]) -> Output {
            self.home.clusia_github(&self.api, Some("tok"), args, None)
        }

        /// Starts `clusia args` the way `run` does and leaves it running.
        fn spawn(&self, args: &[&str]) -> std::process::Child {
            self.home.spawn_github(&self.api, Some("tok"), args)
        }

        fn fake_dir(&self) -> PathBuf {
            self.tmp.path().join("fake")
        }

        /// Pushes a commit that puts a line on top of `feature.txt` and serves it, with that
        /// commit as the pull request's only one.
        fn push(&self) {
            let head = advance(self.tmp.path(), "zero\none\ntwo\nthree\n");
            let seed = self.tmp.path().join("seed");
            let base = git(&seed, &["rev-parse", "main"]);
            let origin = self.tmp.path().join("origin.git");
            self._rt.block_on(async {
                self._server.reset().await;
                mount(&self._server, &head, &base, origin.to_str().unwrap()).await;
                Mock::given(method("GET"))
                    .and(path("/repos/acme/widgets/pulls/7/commits"))
                    .respond_with(ResponseTemplate::new(200).set_body_json(json!([{
                        "sha": head, "author": { "login": "maria" },
                        "commit": {
                            "message": "Move things\n\nlong text",
                            "author": { "name": "Maria", "date": "2026-10-02T12:00:00Z" }
                        }
                    }])))
                    .with_priority(1)
                    .mount(&self._server)
                    .await;
            });
        }

        /// Every GitHub read now takes `secs` and then fails.
        fn slow_github(&self, secs: u64) {
            self._rt.block_on(
                Mock::given(method("GET"))
                    .respond_with(
                        ResponseTemplate::new(500).set_delay(std::time::Duration::from_secs(secs)),
                    )
                    .with_priority(1)
                    .mount(&self._server),
            );
        }
    }

    #[test]
    fn ask_streams_the_answer_and_lists_the_suggestions() {
        let w = AgentWorld::new(Script::one(Turn::answer(ANSWER)));
        let o = w.run(&["ask", "acme/widgets#7", "Is", "the", "rename", "needed?"]);
        assert!(o.status.success(), "{}", stderr(&o));
        let out = stdout(&o);
        assert!(out.contains("The rename is needed."), "{out}");
        assert!(out.contains("Suggested comments:"), "{out}");
        assert!(
            out.contains("feature.txt:2  Rename this variable."),
            "{out}"
        );

        let calls = FakeClaude::calls(&w.fake_dir());
        assert_eq!(calls.len(), 1, "one turn, one process");
        assert!(calls[0].argv.iter().any(|a| a == "Is the rename needed?"));
        assert!(calls[0].argv.iter().any(|a| a == "--session-id"));
        assert!(
            calls[0].cwd.to_string_lossy().contains("worktrees"),
            "{:?}",
            calls[0].cwd
        );

        let log = stdout(&w.run(&["agent", "log", "acme/widgets#7"]));
        assert!(log.contains("you: Is the rename needed?"), "{log}");
        assert!(log.contains("The rename is needed."), "{log}");
        assert!(
            log.contains("suggestion feature.txt:2  Rename this variable."),
            "{log}"
        );
    }

    #[test]
    fn ask_json_prints_one_event_per_line() {
        let w = AgentWorld::new(Script::one(Turn::answer(ANSWER)));
        let o = w.run(&["--json", "ask", "acme/widgets#7", "Is it needed?"]);
        assert!(o.status.success(), "{}", stderr(&o));
        let events: Vec<serde_json::Value> = stdout(&o)
            .lines()
            .map(|l| serde_json::from_str(l).expect(l))
            .collect();
        let has = |name: &str| events.iter().any(|e| e.get(name).is_some());
        assert!(has("agent_chunk") && has("agent_suggestion"), "{events:?}");
        assert!(
            events.last().unwrap().get("agent_done").is_some(),
            "{events:?}"
        );
    }

    #[test]
    fn stop_ends_a_turn_that_hangs() {
        let w = AgentWorld::new(Script::one(Turn::hanging()));
        std::thread::scope(|s| {
            let asking = s.spawn(|| w.run(&["ask", "acme/widgets#7", "wait for me"]));
            let start = std::time::Instant::now();
            while FakeClaude::calls(&w.fake_dir()).is_empty() {
                assert!(
                    start.elapsed().as_secs() < 30,
                    "the fake claude never started"
                );
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            let o = w.run(&["agent", "stop", "acme/widgets#7"]);
            assert!(o.status.success(), "{}", stderr(&o));
            assert_eq!(stdout(&o), "Asked the agent to stop");
            let asked = asking.join().unwrap();
            assert!(!asked.status.success());
            assert!(
                stderr(&asked).contains("Stopped by you"),
                "{}",
                stderr(&asked)
            );
        });
    }

    #[test]
    fn ctrl_c_on_ask_only_detaches_and_says_how_to_stop() {
        let w = AgentWorld::new(Script::one(Turn::hanging()));
        let asking = w.spawn(&["ask", "acme/widgets#7", "wait for me"]);
        let start = std::time::Instant::now();
        while FakeClaude::calls(&w.fake_dir()).is_empty() {
            assert!(
                start.elapsed().as_secs() < 30,
                "the fake claude never started"
            );
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        // SAFETY: signals a child this test spawned and still owns.
        assert_eq!(unsafe { libc::kill(asking.id() as i32, libc::SIGINT) }, 0);
        let asked = asking.wait_with_output().unwrap();
        let hint = stderr(&asked);
        assert_eq!(
            hint.matches("clusia agent stop acme/widgets#7").count(),
            1,
            "{hint}"
        );
        assert!(hint.contains("keeps working"), "{hint}");
        assert_eq!(asked.status.code(), Some(130), "{hint}");
        // The turn lives in the daemon: it is still running until it is stopped.
        let o = w.run(&["agent", "stop", "acme/widgets#7"]);
        assert!(o.status.success(), "{}", stderr(&o));
    }

    #[test]
    fn ctrl_c_while_the_review_opens_says_nothing_was_asked() {
        let w = AgentWorld::new(Script::one(Turn::hanging()));
        w.slow_github(8);
        let asking = w.spawn(&["ask", "acme/widgets#7", "wait for me"]);
        std::thread::sleep(std::time::Duration::from_millis(1500));
        // SAFETY: signals a child this test spawned and still owns.
        assert_eq!(unsafe { libc::kill(asking.id() as i32, libc::SIGINT) }, 0);
        let asked = asking.wait_with_output().unwrap();
        let said = stderr(&asked);
        assert_eq!(asked.status.code(), Some(130), "{said}");
        assert!(said.contains("nothing was asked"), "{said}");
        assert!(FakeClaude::calls(&w.fake_dir()).is_empty());
    }

    /// What the fake `claude` answers to a check: two Security findings (the second with a
    /// control character in its title), one Audit finding and one pass. Each run keeps the blocks
    /// of its own kind and counts the others as unreadable.
    fn check_answer() -> Turn {
        Turn::answer_blocks(
            "Found.",
            &[
                finding_block(json!({
                    "area": "security", "severity": "high", "title": "Token in the log",
                    "file": "feature.txt", "line": 2, "body": "b"
                })),
                finding_block(json!({
                    "area": "security", "severity": "low", "title": "Bad\u{1b}[2K title",
                    "file": "feature.txt", "line": 3, "body": "b"
                })),
                finding_block(json!({
                    "area": "correctness", "title": "Off by one",
                    "file": "feature.txt", "line": 3, "body": "b"
                })),
                pass_block(json!({
                    "area": "concurrency", "text": "No shared state",
                    "where": "checked 2 call sites"
                })),
            ],
        )
    }

    fn has_line(text: &str, line: &str) -> bool {
        text.lines().any(|l| l == line)
    }

    #[test]
    fn findings_are_printed_filtered() {
        let w = AgentWorld::new(Script::one(check_answer()));
        let o = w.run(&["check", "acme/widgets#7"]);
        assert!(o.status.success(), "{}", stderr(&o));
        let out = stdout(&o);
        assert!(has_line(&out, "Security"), "{out}");
        assert!(
            has_line(&out, "HIGH  feature.txt:2  Token in the log"),
            "{out}"
        );
        assert!(
            has_line(&out, "LOW  feature.txt:3  Bad\\u{1b}[2K title"),
            "a control character is shown as an escape: {out}"
        );
        assert!(!out.contains('\u{1b}'), "{out:?}");
        assert!(has_line(&out, "Audit · Correctness"), "{out}");
        assert!(has_line(&out, "feature.txt:3  Off by one"), "{out}");
        assert!(has_line(&out, "Audit · Concurrency"), "{out}");
        assert!(has_line(&out, "No findings in this area."), "{out}");
        assert!(
            has_line(&out, "ok  No shared state  (checked 2 call sites)"),
            "{out}"
        );
        assert_eq!(
            out.lines().filter(|l| *l == "Not checked").count(),
            4,
            "an area the agent wrote nothing about is never ok: {out}"
        );
        let progress = stderr(&o);
        assert!(progress.contains("Security: done"), "{progress}");
        assert!(progress.contains("Audit: done"), "{progress}");

        let calls = FakeClaude::calls(&w.fake_dir());
        assert_eq!(calls.len(), 2, "one process for each kind");
        assert!(
            calls
                .iter()
                .all(|c| c.argv.iter().any(|a| a == "--session-id")),
            "a review with no chat has no session to fork"
        );
    }

    #[test]
    fn diagrams_list_the_keyword_map_and_json_holds_it() {
        // The flow and the keyword map are drawn at once; the words come late, so the flow is
        // over by the time the map is placed.
        let w = AgentWorld::new(Script::turns(vec![
            Turn::answer_blocks(
                "One diagram.",
                &[diagram_plan_block(json!([
                    {"key": "flow", "kind": "flow", "title": "Token refresh", "purpose": "The path"}
                ]))],
            ),
            Turn::answer_blocks(
                "The words.",
                &[keyword_plan_block(json!({
                    "title": "Where the words live", "caption": "c",
                    "axes": [
                        {"name": "Layer", "low": "a", "high": "b"},
                        {"name": "Time", "low": "a", "high": "b"},
                        {"name": "Risk", "low": "a", "high": "b"}
                    ],
                    "families": [{"id": "count", "label": "count",
                        "seed": {"word": "two", "path": "feature.txt", "line": 2},
                        "words": ["two", "three"]}],
                    "use_cases": [{"id": "feature", "name": "The feature"}]
                }))],
            )
            .delay_ms(300),
            Turn::answer_blocks(
                "Placed.",
                &[keyword_placement_block(json!({
                    "regions": [{"path": "feature.txt", "use_case": "feature", "at": [0.5, 0.5, 0.5]}]
                }))],
            ),
        ])
        .route(
            &to_draw("flow"),
            Turn::answer_blocks(
                "Drawn.",
                &[diagram_block(json!({
                    "key": "flow", "kind": "flow", "title": "Token refresh", "caption": "c",
                    "nodes": [{"id": "a", "label": "refresh()", "shape": "box"}]
                }))],
            ),
        ));
        let on = w.run(&["config", "set", "harness.keywords_3d", "true"]);
        assert!(on.status.success(), "{}", stderr(&on));
        let o = w.run(&["diagrams", "acme/widgets#7", "--draw"]);
        assert!(o.status.success(), "{}", stderr(&o));
        assert!(
            has_line(
                &stdout(&o),
                "keywords  Keywords 3D  Where the words live  ready · 1 family · 2 places"
            ),
            "{}",
            stdout(&o)
        );
        assert!(
            stderr(&o)
                .contains("drawing 2 of 2: Where the words live · Placing files on the axes…"),
            "{}",
            stderr(&o)
        );
        let json = w.run(&["--json", "diagrams", "acme/widgets#7"]);
        let printed: serde_json::Value = serde_json::from_str(&stdout(&json)).unwrap();
        let entry = &printed["version"]["entries"][1];
        assert_eq!(entry["plan"]["kind"], json!("keywords"));
        assert_eq!(entry["state"]["state"], json!("ready_map"));
        assert_eq!(
            entry["state"]["map"]["places"].as_array().map(Vec::len),
            Some(2)
        );
    }

    /// What only the draw prompt of `key` holds: the diagrams of a plan are drawn at once, so
    /// their turns are picked by it, not by the order they start in.
    fn to_draw(key: &str) -> String {
        format!("The diagram to draw (data): {{\"key\":\"{key}\"")
    }

    /// A plan of two diagrams, the first with a control character in its title, then a good
    /// drawing of the first and two answers that are no drawing for the second. The second's
    /// answers come late, so the first is over while the second is still drawn.
    fn diagrams_script() -> Script {
        Script::turns(vec![Turn::answer_blocks(
            "Two diagrams.",
            &[diagram_plan_block(json!([
                {"key": "flow", "kind": "flow", "title": "Token\u{1b}[2K refresh", "purpose": "The path"},
                {"key": "graph", "kind": "graph", "title": "Modules", "purpose": "Who calls whom"}
            ]))],
        )])
        .route(
            "Your previous answer was not accepted",
            Turn::answer("Still no block.").delay_ms(200),
        )
        .route(
            &to_draw("flow"),
            Turn::answer_blocks(
                "Drawn.",
                &[diagram_block(json!({
                    "key": "flow", "kind": "flow", "title": "Token refresh", "caption": "c",
                    "nodes": [{"id": "a", "label": "refresh()", "shape": "box"}]
                }))],
            ),
        )
        .route(&to_draw("graph"), Turn::answer("No block.").delay_ms(200))
    }

    #[test]
    fn diagrams_with_no_flag_says_there_are_none() {
        let w = AgentWorld::new(Script::one(Turn::answer("unused")));
        let o = w.run(&["diagrams", "acme/widgets#7"]);
        assert!(o.status.success(), "{}", stderr(&o));
        assert_eq!(
            stdout(&o),
            "No diagrams yet. Draw them with: clusia diagrams <pr> --draw"
        );
        let o = w.run(&["--json", "diagrams", "acme/widgets#7"]);
        let printed: serde_json::Value = serde_json::from_str(&stdout(&o)).unwrap();
        assert_eq!(printed, json!({"version": null, "stale": false}));
        assert!(FakeClaude::calls(&w.fake_dir()).is_empty());
    }

    #[test]
    fn diagrams_draw_follows_the_run_lists_the_entries_and_fails_when_one_failed() {
        let w = AgentWorld::new(diagrams_script());
        let o = w.run(&["diagrams", "acme/widgets#7", "--draw"]);
        assert_eq!(o.status.code(), Some(1), "an entry failed: {}", stderr(&o));
        let out = stdout(&o);
        assert!(!out.contains('\u{1b}'), "{out:?}");
        assert!(
            has_line(&out, "flow  Flow  Token\\u{1b}[2K refresh  ready"),
            "{out}"
        );
        assert!(
            out.lines()
                .any(|l| l.starts_with("graph  Graph  Modules  failed")),
            "{out}"
        );
        assert!(
            out.contains("Version 1 · drawn by Claude Code from "),
            "{out}"
        );
        let progress = stderr(&o);
        assert!(progress.contains("planning the diagrams"), "{progress}");
        assert!(progress.contains("drawing 1 of 2: Token"), "{progress}");
        assert!(progress.contains("drawing 2 of 2: Modules"), "{progress}");
        assert!(
            progress.contains("1 diagram could not be drawn"),
            "{progress}"
        );
        assert_eq!(
            FakeClaude::calls(&w.fake_dir()).len(),
            4,
            "one repair for the second"
        );

        // The listing later says the same, and --json holds the specs.
        let again = w.run(&["diagrams", "acme/widgets#7"]);
        assert_eq!(again.status.code(), Some(1));
        assert_eq!(stdout(&again), out);
        let json = w.run(&["--json", "diagrams", "acme/widgets#7"]);
        assert_eq!(json.status.code(), Some(1));
        let printed: serde_json::Value = serde_json::from_str(&stdout(&json)).unwrap();
        assert_eq!(printed["stale"], json!(false));
        assert_eq!(printed["version"]["number"], json!(1));
        assert_eq!(
            printed["version"]["entries"][0]["state"]["state"],
            json!("ready")
        );
        assert_eq!(
            printed["version"]["entries"][0]["state"]["spec"]["nodes"][0]["label"],
            json!("refresh()")
        );
    }

    #[test]
    fn diagrams_draw_joins_a_run_that_already_exists_and_lists_when_it_ends() {
        let w = AgentWorld::new(Script::one(Turn::hanging()));
        let mut first = w.spawn(&["diagrams", "acme/widgets#7", "--draw"]);
        let start = std::time::Instant::now();
        while FakeClaude::calls(&w.fake_dir()).is_empty() {
            assert!(
                start.elapsed().as_secs() < 30,
                "the fake claude never started"
            );
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let mut second = w.spawn(&["diagrams", "acme/widgets#7", "--draw"]);
        let (said, heard) = std::sync::mpsc::channel();
        let stderr = second.stderr.take().unwrap();
        std::thread::spawn(move || {
            use std::io::BufRead;
            for line in std::io::BufReader::new(stderr)
                .lines()
                .map_while(Result::ok)
            {
                let _ = said.send(line);
            }
        });
        let joined = loop {
            match heard.recv_timeout(std::time::Duration::from_secs(30)) {
                Ok(line) if line.contains("following that drawing") => break line,
                Ok(_) => {}
                Err(e) => {
                    let _ = second.kill();
                    let _ = first.kill();
                    panic!("the second command never joined the run: {e}");
                }
            }
        };
        assert_eq!(
            joined,
            "Diagrams are already being drawn; following that drawing."
        );
        // SAFETY: signals a child this test spawned and still owns.
        assert_eq!(unsafe { libc::kill(first.id() as i32, libc::SIGINT) }, 0);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        let status = loop {
            if let Some(status) = second.try_wait().unwrap() {
                break status;
            }
            if std::time::Instant::now() > deadline {
                let _ = second.kill();
                let _ = first.kill();
                panic!("the command that joined the run never ended");
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        };
        assert!(status.success(), "{status:?}");
        let mut listed = String::new();
        std::io::Read::read_to_string(&mut second.stdout.take().unwrap(), &mut listed).unwrap();
        assert_eq!(
            listed.trim_end(),
            stdout(&w.run(&["diagrams", "acme/widgets#7"])),
            "it prints the listing the run ended with"
        );
        assert_eq!(first.wait().unwrap().code(), Some(130), "Ctrl-C exits 130");
    }

    /// A story of the one file of acme/widgets#7: its three lines in one step.
    fn story_answer(sentence: &str, history: Option<&str>) -> Turn {
        let mut step = json!({
            "id": "feature", "title": "The feature file", "subtitle": "feature.txt",
            "explanation": "It adds three lines.",
            "hunks": [{"path": "feature.txt", "start_line": 1, "end_line": 3}]
        });
        if let Some(history) = history {
            step["history"] = json!(history);
        }
        Turn::answer_blocks(
            "Written.",
            &[story_block(json!({"sentence": sentence, "steps": [step]}))],
        )
    }

    #[test]
    fn story_with_no_flag_lists_the_static_order_and_runs_no_agent() {
        let w = AgentWorld::new(Script::one(Turn::answer("unused")));
        let o = w.run(&["story", "acme/widgets#7"]);
        assert!(o.status.success(), "{}", stderr(&o));
        let out = stdout(&o);
        assert!(
            out.lines().next().unwrap().starts_with("1. Other files"),
            "{out}"
        );
        assert_eq!(out.lines().last(), Some("Static order"), "{out}");
        let json = w.run(&["--json", "story", "acme/widgets#7"]);
        let printed: serde_json::Value = serde_json::from_str(&stdout(&json)).unwrap();
        assert_eq!(printed["latest"], json!(null));
        assert_eq!(printed["static_steps"][0]["other"], json!(true));
        assert_eq!(printed["state"], json!({"state": "idle"}));
        assert_eq!(printed["read"], json!([]));
        assert!(FakeClaude::calls(&w.fake_dir()).is_empty());
    }

    #[test]
    fn story_write_follows_the_run_lists_the_story_and_a_second_write_makes_version_two() {
        let w = AgentWorld::new(Script::turns(vec![
            story_answer("Adds the feature file.", None),
            story_answer("Adds the feature file, again.", Some("same")),
        ]));
        let o = w.run(&["story", "acme/widgets#7", "--write"]);
        assert!(o.status.success(), "{}", stderr(&o));
        let out = stdout(&o);
        assert!(
            out.starts_with("1. The feature file · feature.txt"),
            "{out}"
        );
        assert!(
            out.lines()
                .last()
                .unwrap()
                .starts_with("Written by Claude Code from commit "),
            "{out}"
        );
        assert!(stderr(&o).contains("writing the story"), "{}", stderr(&o));
        assert_eq!(FakeClaude::calls(&w.fake_dir()).len(), 1);

        let again = w.run(&["story", "acme/widgets#7"]);
        assert_eq!(stdout(&again), out, "the listing says the same later");
        let json = w.run(&["--json", "story", "acme/widgets#7"]);
        let printed: serde_json::Value = serde_json::from_str(&stdout(&json)).unwrap();
        assert_eq!(printed["latest"]["state"], json!({"state": "written"}));
        assert_eq!(
            printed["latest"]["spec"]["steps"][0]["id"],
            json!("feature")
        );
        assert_eq!(printed["versions"].as_array().map(Vec::len), Some(1));

        let second = w.run(&["story", "acme/widgets#7", "--write"]);
        assert!(second.status.success(), "{}", stderr(&second));
        let json = w.run(&["--json", "story", "acme/widgets#7"]);
        let printed: serde_json::Value = serde_json::from_str(&stdout(&json)).unwrap();
        assert_eq!(printed["versions"].as_array().map(Vec::len), Some(2));
        assert_eq!(printed["latest"]["number"], json!(2));
        assert_eq!(FakeClaude::calls(&w.fake_dir()).len(), 2);
    }

    #[test]
    fn story_write_that_fails_prints_the_static_order_and_exits_1() {
        let w = AgentWorld::new(Script::turns(vec![
            Turn::answer("No block."),
            Turn::answer("Still no block."),
        ]));
        let o = w.run(&["story", "acme/widgets#7", "--write"]);
        assert_eq!(o.status.code(), Some(1), "{}", stderr(&o));
        let out = stdout(&o);
        assert!(out.contains("Static order"), "{out}");
        assert!(
            out.lines()
                .last()
                .unwrap()
                .starts_with("The story could not be written: "),
            "{out}"
        );
        assert!(
            stderr(&o).contains("the story could not be written"),
            "{}",
            stderr(&o)
        );
        assert_eq!(FakeClaude::calls(&w.fake_dir()).len(), 2, "one repair turn");
    }

    #[test]
    fn calls_with_no_supported_language_says_so_and_json_is_null() {
        let w = AgentWorld::new(Script::one(Turn::answer("unused")));
        let o = w.run(&["calls", "acme/widgets#7"]);
        assert!(o.status.success(), "{}", stderr(&o));
        assert_eq!(
            stdout(&o).lines().next(),
            Some(
                "No call graph for this pull request: no changed function in a supported language."
            )
        );
        let json = w.run(&["--json", "calls", "acme/widgets#7"]);
        assert_eq!(stdout(&json), "null");
        assert!(FakeClaude::calls(&w.fake_dir()).is_empty());
    }

    #[test]
    fn calls_for_a_function_that_does_not_exist_fails() {
        let w = AgentWorld::new(Script::one(Turn::answer("unused")));
        let o = w.run(&["calls", "acme/widgets#7", "ghost_fn"]);
        assert_eq!(o.status.code(), Some(1));
        assert!(
            stderr(&o).contains("no function matches \"ghost_fn\""),
            "{}",
            stderr(&o)
        );
    }

    #[test]
    fn calls_with_a_depth_out_of_range_fails_before_the_daemon() {
        let h = Home::new();
        for depth in ["0", "6"] {
            let o = h.clusia(&["calls", "acme/widgets#7", "--depth", depth]);
            assert_eq!(o.status.code(), Some(2), "{}", stderr(&o));
            assert!(
                stderr(&o).contains(&format!("--depth must be between 1 and 5, got {depth}")),
                "{}",
                stderr(&o)
            );
        }
        assert_eq!(
            h.clusia(&["daemon", "status"]).status.code(),
            Some(3),
            "no daemon was started"
        );
    }

    #[test]
    fn story_and_calls_with_a_bad_pull_request_fail_before_the_daemon() {
        let h = Home::new();
        for args in [["story", "nope"], ["calls", "nope"]] {
            let o = h.clusia(&args);
            assert!(!o.status.success());
        }
        assert_eq!(
            h.clusia(&["daemon", "status"]).status.code(),
            Some(3),
            "no daemon was started"
        );
    }

    /// The id a `review comment` or `review note` prints: `<id> added`.
    fn added_id(o: &Output) -> String {
        stdout(o).split_whitespace().next().unwrap().to_string()
    }

    #[test]
    fn revalidate_prints_one_line_for_each_comment_filtered() {
        let w = AgentWorld::new(Script::one(Turn::hanging()));
        let pr = "acme/widgets#7";
        assert!(w.run(&["open", pr]).status.success());
        let a = added_id(&w.run(&["review", "comment", pr, "feature.txt:2", "Rename this."]));
        let b = added_id(&w.run(&["review", "comment", pr, "feature.txt:3", "Drop this."]));
        let n = added_id(&w.run(&["review", "note", pr, "Looks good."]));
        assert!(w.run(&["review", "close", pr]).status.success());
        let answer = Turn::answer_blocks(
            "Checked.",
            &[
                revalidation_block(json!({
                    "item": a, "verdict": "moved", "path": "feature.txt", "line": 1,
                    "reason": "Follows\u{1b}[2K the code."
                })),
                revalidation_block(json!({
                    "item": b, "verdict": "obsolete", "reason": "The line was deleted."
                })),
                revalidation_block(json!({
                    "item": n, "verdict": "reword", "text": "Looks good;\none nit."
                })),
                "```clusia-revalidation\nnot json\n```".to_string(),
            ],
        );
        FakeClaude::install(&w.fake_dir(), Script::turns(vec![answer.clone(), answer]));
        w.push();

        let o = w.run(&["revalidate", pr]);

        assert!(o.status.success(), "{}", stderr(&o));
        let out = stdout(&o);
        assert_eq!(
            out.lines().collect::<Vec<_>>(),
            [
                "Claude Code checked your 3 comments against 1 new commit.",
                "MOVED  feature.txt:1  Follows\\u{1b}[2K the code.",
                "OBSOLETE  feature.txt:4  The line was deleted.",
                "REWORD  general  Looks good; one nit.",
                "1 result could not be read",
            ]
        );
        assert!(!out.contains('\u{1b}'), "{out:?}");
        assert!(stderr(&o).contains("Revalidation: done"), "{}", stderr(&o));
        let calls = FakeClaude::calls(&w.fake_dir());
        assert_eq!(calls.len(), 1, "one process for the round");
        // The draft was not touched by what the agent said.
        let status = stdout(&w.run(&["review", "status", pr]));
        assert!(status.contains("Rename this."), "{status}");
        assert!(status.contains("[moved from feature.txt:2]"), "{status}");
        assert!(!status.contains("feature.txt:1 "), "{status}");
        // The command opened a saved review, so it leaves it saved: the daemon keeps following
        // its pull request in the background.
        assert!(status.contains("· saved"), "{status}");

        // A finished round is printed as it is; --again runs it once more.
        let again = w.run(&["revalidate", pr]);
        assert!(again.status.success(), "{}", stderr(&again));
        assert_eq!(stdout(&again), out, "the stored round, as it was");
        assert_eq!(FakeClaude::calls(&w.fake_dir()).len(), 1, "nothing ran");
        let rerun = w.run(&["revalidate", "--again", pr]);
        assert!(rerun.status.success(), "{}", stderr(&rerun));
        assert_eq!(FakeClaude::calls(&w.fake_dir()).len(), 2, "it ran again");
        assert_eq!(stdout(&rerun), out);
    }

    #[test]
    fn revalidate_json_prints_the_round_once_and_a_review_without_new_commits_exits_1() {
        let w = AgentWorld::new(Script::one(Turn::hanging()));
        let pr = "acme/widgets#7";
        assert!(w.run(&["open", pr]).status.success());
        let a = added_id(&w.run(&["review", "comment", pr, "feature.txt:2", "Rename this."]));
        assert!(w.run(&["review", "close", pr]).status.success());

        let none = w.run(&["revalidate", pr]);
        assert_eq!(none.status.code(), Some(1), "{}", stderr(&none));
        assert!(
            stderr(&none).contains("no new commits"),
            "{}",
            stderr(&none)
        );

        FakeClaude::install(
            &w.fake_dir(),
            Script::one(Turn::answer_blocks(
                "Checked.",
                &[revalidation_block(json!({"item": a, "verdict": "kept"}))],
            )),
        );
        w.push();
        let o = w.run(&["--json", "revalidate", pr]);
        assert!(o.status.success(), "{}", stderr(&o));
        let value: serde_json::Value = serde_json::from_str(&stdout(&o)).expect("one JSON value");
        assert_eq!(value["revalidation"]["state"]["state"], "done");
        assert_eq!(
            value["revalidation"]["proposals"][0]["verdict"]["verdict"],
            "kept"
        );
        assert!(
            stderr(&o).is_empty(),
            "no progress with --json: {}",
            stderr(&o)
        );
    }

    #[test]
    fn revalidate_needs_a_pull_request_and_refuses_a_bad_one_before_the_daemon() {
        let h = Home::new();
        let missing = h.clusia(&["revalidate"]);
        assert_eq!(missing.status.code(), Some(2), "{}", stderr(&missing));
        let bad = h.clusia(&["revalidate", "nocolon"]);
        assert_eq!(bad.status.code(), Some(1), "{}", stderr(&bad));
        assert_eq!(
            h.clusia(&["daemon", "status"]).status.code(),
            Some(3),
            "no daemon was started"
        );
    }

    #[test]
    fn check_with_a_flag_runs_only_that_kind() {
        let w = AgentWorld::new(Script::one(check_answer()));
        let o = w.run(&["check", "acme/widgets#7", "--security"]);
        assert!(o.status.success(), "{}", stderr(&o));
        let out = stdout(&o);
        assert!(
            has_line(&out, "HIGH  feature.txt:2  Token in the log"),
            "{out}"
        );
        assert!(!out.contains("Audit"), "{out}");
        assert_eq!(FakeClaude::calls(&w.fake_dir()).len(), 1);
    }

    #[test]
    fn check_json_prints_the_results_once() {
        let w = AgentWorld::new(Script::one(check_answer()));
        let o = w.run(&["--json", "check", "acme/widgets#7", "--audit"]);
        assert!(o.status.success(), "{}", stderr(&o));
        let value: serde_json::Value = serde_json::from_str(&stdout(&o)).expect("one JSON value");
        let results = value["results"].as_array().unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0]["kind"], "audit");
        assert_eq!(results[0]["findings"][0]["title"], "Off by one");
        assert_eq!(value["dismissed"], json!([]));
        assert_eq!(value["accepted"], json!([]));
        assert!(
            stderr(&o).is_empty(),
            "no progress with --json: {}",
            stderr(&o)
        );
    }

    #[test]
    fn a_failed_check_exits_1_and_says_so() {
        let w = AgentWorld::new(Script::one(Turn::lines(&[]).exit(1)));
        let o = w.run(&["check", "acme/widgets#7", "--security"]);
        assert_eq!(o.status.code(), Some(1), "{}", stderr(&o));
        assert!(
            stderr(&o).contains("Security check failed"),
            "{}",
            stderr(&o)
        );
    }

    #[test]
    fn check_refuses_both_flags_and_a_bad_pull_request_before_the_daemon() {
        let h = Home::new();
        let both = h.clusia(&["check", "acme/widgets#7", "--security", "--audit"]);
        assert_eq!(both.status.code(), Some(2), "{}", stderr(&both));
        let bad = h.clusia(&["check", "nocolon"]);
        assert_eq!(bad.status.code(), Some(1), "{}", stderr(&bad));
        assert_eq!(
            h.clusia(&["daemon", "status"]).status.code(),
            Some(3),
            "no daemon was started"
        );
    }

    #[test]
    fn ctrl_c_on_check_stops_the_checks_it_started() {
        let w = AgentWorld::new(Script::one(Turn::hanging()));
        let checking = w.spawn(&["check", "acme/widgets#7", "--security"]);
        let start = std::time::Instant::now();
        let call = loop {
            if let Some(call) = FakeClaude::calls(&w.fake_dir()).into_iter().next() {
                break call;
            }
            assert!(
                start.elapsed().as_secs() < 30,
                "the fake claude never started"
            );
            std::thread::sleep(std::time::Duration::from_millis(50));
        };
        // SAFETY: signals a child this test spawned and still owns.
        assert_eq!(unsafe { libc::kill(checking.id() as i32, libc::SIGINT) }, 0);
        let checked = checking.wait_with_output().unwrap();
        assert_eq!(checked.status.code(), Some(130), "{}", stderr(&checked));
        assert!(
            stderr(&checked).contains("Stopped the checks"),
            "{}",
            stderr(&checked)
        );
        let give_up = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while FakeClaude::is_running(call.pid) {
            assert!(
                std::time::Instant::now() < give_up,
                "the check's process outlived the command"
            );
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }

    #[test]
    fn an_empty_question_fails_before_the_daemon() {
        let h = Home::new();
        let o = h.clusia(&["ask", "acme/widgets#7", " "]);
        assert_eq!(o.status.code(), Some(1));
        assert!(stderr(&o).contains("question"), "{}", stderr(&o));
        assert_eq!(h.clusia(&["daemon", "status"]).status.code(), Some(3));
    }

    /// The command the fake `claude` asks permission for, on turn 1 of a question.
    fn asks_to_run_the_tests() -> Script {
        Script::one(
            Turn::answer("Done.")
                .ask_permission("Bash", json!({"command": "cargo test -p clusia-core"})),
        )
    }

    /// A pseudo-terminal: the master end the test types on, and the slave end the process
    /// reads as its terminal.
    fn pty() -> (std::fs::File, std::process::Stdio) {
        use std::os::fd::{FromRawFd, OwnedFd};
        let (mut master, mut slave) = (0, 0);
        // SAFETY: `openpty` fills the two descriptors; each is wrapped exactly once below.
        let opened = unsafe {
            libc::openpty(
                &mut master,
                &mut slave,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        assert_eq!(opened, 0, "no pseudo-terminal");
        // SAFETY: both descriptors are open and owned by nobody else.
        let (master, slave) =
            unsafe { (OwnedFd::from_raw_fd(master), OwnedFd::from_raw_fd(slave)) };
        (
            std::fs::File::from(master),
            std::process::Stdio::from(slave),
        )
    }

    /// Collects what `reader` produces, as it comes (a prompt has no line end to wait for).
    fn collect(
        reader: impl std::io::Read + Send + 'static,
    ) -> std::sync::Arc<std::sync::Mutex<String>> {
        collect_joinable(reader).0
    }

    /// Like `collect`, with the thread to join once the pipe is closed.
    fn collect_joinable(
        mut reader: impl std::io::Read + Send + 'static,
    ) -> (
        std::sync::Arc<std::sync::Mutex<String>>,
        std::thread::JoinHandle<()>,
    ) {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
        let sink = seen.clone();
        let reading = std::thread::spawn(move || {
            let mut buffer = [0u8; 512];
            while let Ok(n) = reader.read(&mut buffer) {
                if n == 0 {
                    return;
                }
                sink.lock()
                    .unwrap()
                    .push_str(&String::from_utf8_lossy(&buffer[..n]));
            }
        });
        (seen, reading)
    }

    /// A line typed at once after a question appears is ignored on purpose: wait it out, as a
    /// reader who has read the question would.
    fn let_the_question_settle() {
        std::thread::sleep(std::time::Duration::from_millis(400));
    }

    fn wait_until(seen: &std::sync::Mutex<String>, needle: &str) {
        let start = std::time::Instant::now();
        while !seen.lock().unwrap().contains(needle) {
            assert!(
                start.elapsed().as_secs() < 30,
                "never saw {needle:?}; got {:?}",
                seen.lock().unwrap()
            );
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }

    /// Runs `clusia ask` on a terminal, types `typed` once the question is on the screen, and
    /// returns (standard output, standard error) when it ends.
    fn ask_on_a_terminal(w: &AgentWorld, typed: &str) -> (String, String) {
        use std::io::Write;
        let (mut master, slave) = pty();
        let mut child = w.home.spawn_with_stdin(
            &w.api,
            Some("tok"),
            &["ask", "acme/widgets#7", "run the tests"],
            slave,
        );
        let (out, out_thread) = collect_joinable(child.stdout.take().unwrap());
        let (err, err_thread) = collect_joinable(child.stderr.take().unwrap());
        wait_until(&err, "/ [d]eny? ");
        let_the_question_settle();
        master.write_all(typed.as_bytes()).unwrap();
        let status = child.wait().unwrap();
        assert!(status.success(), "{}", err.lock().unwrap());
        out_thread.join().unwrap();
        err_thread.join().unwrap();
        let (out, err) = (out.lock().unwrap().clone(), err.lock().unwrap().clone());
        (out, err)
    }

    #[test]
    fn ask_on_a_terminal_asks_and_allow_once_runs_the_command() {
        let w = AgentWorld::new(asks_to_run_the_tests());
        let (out, err) = ask_on_a_terminal(&w, "o\n");
        assert!(
            err.contains(
                "Claude Code wants to run: cargo test -p clusia-core  [o]nce / [r]eview (cargo test) / [d]eny? "
            ),
            "{err}"
        );
        assert!(
            err.contains("✓ ran cargo test -p clusia-core (you allowed it)"),
            "{err}"
        );
        assert!(out.contains("Done."), "{out}");
        let answers = FakeClaude::permission_answers(&w.fake_dir());
        assert_eq!(answers.len(), 1);
        assert!(answers[0].allow);
        let log = stdout(&w.run(&["agent", "log", "acme/widgets#7"]));
        assert!(
            log.contains("  ✓ ran cargo test -p clusia-core (you allowed it)"),
            "{log}"
        );
    }

    #[test]
    fn ask_on_a_terminal_review_saves_the_prefix_and_enter_alone_denies() {
        let w = AgentWorld::new(asks_to_run_the_tests());
        let (_, err) = ask_on_a_terminal(&w, "r\n");
        assert!(
            err.contains("✓ ran cargo test -p clusia-core (allowed for this review)"),
            "{err}"
        );
        assert!(FakeClaude::permission_answers(&w.fake_dir())[0].allow);

        let denying = AgentWorld::new(asks_to_run_the_tests());
        let (out, err) = ask_on_a_terminal(&denying, "\n");
        assert!(err.contains("⊘ Denied: cargo test -p clusia-core"), "{err}");
        assert!(out.contains("Done."), "the agent goes on without it: {out}");
        assert!(!FakeClaude::permission_answers(&denying.fake_dir())[0].allow);
    }

    /// What a fake daemon was told: the answers that reached it, as (request id, answer).
    type Answers =
        std::sync::Arc<std::sync::Mutex<Vec<(String, clusia_protocol::PermissionAnswerKind)>>>;

    /// A daemon that asks permission once for `cargo test -p clusia-core` as soon as a question
    /// arrives, then ends the turn when the answer comes. It stands where the real one would,
    /// so the terminal side is tested on its own.
    fn daemon_that_asks(rt: &tokio::runtime::Runtime, socket: &Path) -> Answers {
        daemon_that_asks_after(rt, socket, None, None)
    }

    /// Like `daemon_that_asks`, but the request is only announced once `gate` is released.
    /// `connected` fires when the question has been accepted: the client is connected and about
    /// to read its terminal.
    fn daemon_that_asks_after(
        rt: &tokio::runtime::Runtime,
        socket: &Path,
        gate: Option<tokio::sync::oneshot::Receiver<()>>,
        connected: Option<tokio::sync::oneshot::Sender<()>>,
    ) -> Answers {
        let (mut gate, mut connected) = (gate, connected);
        use clusia_protocol::{
            ClientMessage, Command as Request, Event, MessageReader, Outcome, PROTOCOL_VERSION,
            PermissionAnswerKind, PermissionOutcome, Reply, ServerMessage, write_message,
        };
        let listener = {
            let _guard = rt.enter();
            tokio::net::UnixListener::bind(socket).unwrap()
        };
        let answers = Answers::default();
        let told = answers.clone();
        rt.spawn(async move {
            let Ok((stream, _)) = listener.accept().await else {
                return;
            };
            let (read, mut write) = stream.into_split();
            let mut read = MessageReader::new(read);
            let Ok(Some(ClientMessage::Hello { .. })) = read.next::<ClientMessage>().await else {
                return;
            };
            let welcome = ServerMessage::Welcome {
                protocol: PROTOCOL_VERSION,
                daemon: "9.9.9".into(),
            };
            write_message(&mut write, &welcome).await.unwrap();
            let pr: clusia_core::PrRef = "acme/widgets#7".parse().unwrap();
            let event = |event| ServerMessage::Event {
                topic: "agent".into(),
                event,
            };
            while let Ok(Some(ClientMessage::Request { id, cmd })) =
                read.next::<ClientMessage>().await
            {
                let is_send = matches!(cmd, Request::AgentSend { .. });
                let (reply, then) = match cmd {
                    Request::AgentSend { .. } => (
                        Reply::AgentTurn { turn: 1 },
                        vec![event(Event::PermissionRequested {
                            id: "perm-1".into(),
                            pr: pr.clone(),
                            turn: 1,
                            tool: "Bash".into(),
                            summary: "cargo test -p clusia-core".into(),
                            reason: None,
                            prefix: Some("cargo test".into()),
                            sandbox: true,
                            deadline: 0,
                            detail: None,
                            origin: clusia_protocol::TurnOrigin::Chat,
                        })],
                    ),
                    Request::PermissionAnswer { id: asked, answer } => {
                        told.lock().unwrap().push((asked.clone(), answer));
                        let outcome = match answer {
                            PermissionAnswerKind::Once => PermissionOutcome::Allowed,
                            PermissionAnswerKind::Review => PermissionOutcome::AllowedForReview,
                            PermissionAnswerKind::Deny => PermissionOutcome::Denied,
                        };
                        (
                            Reply::Ack,
                            vec![
                                event(Event::PermissionResolved {
                                    origin: clusia_protocol::TurnOrigin::Chat,
                                    id: asked,
                                    pr: pr.clone(),
                                    tool: "Bash".into(),
                                    summary: "cargo test -p clusia-core".into(),
                                    outcome,
                                }),
                                event(Event::AgentChunk {
                                    pr: pr.clone(),
                                    turn: 1,
                                    text: "Done.".into(),
                                }),
                                event(Event::AgentDone {
                                    pr: pr.clone(),
                                    turn: 1,
                                    duration_ms: 1,
                                }),
                            ],
                        )
                    }
                    _ => (Reply::Ack, Vec::new()),
                };
                let response = ServerMessage::Response {
                    id,
                    result: Outcome::Ok(reply),
                };
                write_message(&mut write, &response).await.unwrap();
                if is_send && let Some(connected) = connected.take() {
                    let _ = connected.send(());
                }
                if is_send && let Some(gate) = gate.take() {
                    let _ = gate.await;
                }
                for message in then {
                    write_message(&mut write, &message).await.unwrap();
                }
            }
        });
        answers
    }

    /// `clusia ask` on a terminal against `daemon_that_asks`, with `typed` typed at the prompt.
    /// Returns (standard output, standard error, what the daemon was told).
    fn ask_the_fake_daemon(
        typed: &str,
    ) -> (
        String,
        String,
        Vec<(String, clusia_protocol::PermissionAnswerKind)>,
    ) {
        ask_the_fake_daemon_after(None, typed)
    }

    /// Like `ask_the_fake_daemon`, with `stray` typed while no question is open yet.
    fn ask_the_fake_daemon_after(
        stray: Option<&str>,
        typed: &str,
    ) -> (
        String,
        String,
        Vec<(String, clusia_protocol::PermissionAnswerKind)>,
    ) {
        use std::io::Write;
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let (release, gate) = tokio::sync::oneshot::channel();
        let (connected, is_connected) = tokio::sync::oneshot::channel();
        let answers = daemon_that_asks_after(
            &rt,
            &clusia_core::Paths::new(dir.path()).socket(),
            stray.map(|_| gate),
            stray.map(|_| connected),
        );
        let (mut master, slave) = pty();
        let mut child = fake_daemon_ask(dir.path(), slave);
        let (out, out_thread) = collect_joinable(child.stdout.take().unwrap());
        let (err, err_thread) = collect_joinable(child.stderr.take().unwrap());
        if let Some(stray) = stray {
            is_connected.blocking_recv().unwrap();
            master.write_all(stray.as_bytes()).unwrap();
            release.send(()).unwrap();
        }
        wait_until(&err, "/ [d]eny? ");
        let_the_question_settle();
        master.write_all(typed.as_bytes()).unwrap();
        let status = child.wait().unwrap();
        out_thread.join().unwrap();
        err_thread.join().unwrap();
        let (out, err) = (out.lock().unwrap().clone(), err.lock().unwrap().clone());
        assert!(status.success(), "{err}");
        let told = answers.lock().unwrap().clone();
        (out, err, told)
    }

    fn fake_daemon_ask(home: &Path, stdin: std::process::Stdio) -> std::process::Child {
        Command::new(env!("CARGO_BIN_EXE_clusia"))
            .arg("--home")
            .arg(home)
            .args(["ask", "acme/widgets#7", "run the tests"])
            .env("CLUSIA_CLAUDE_BIN", "/nonexistent/claude")
            .env("CLUSIA_CODEX_BIN", "/nonexistent/codex")
            .env("CLUSIA_DOCKER_BIN", "/nonexistent/docker")
            .env("CLUSIA_SANDBOX_EXEC_BIN", "/nonexistent/sandbox-exec")
            .stdin(stdin)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap()
    }

    #[test]
    fn a_line_typed_before_the_question_is_shown_never_answers_it() {
        use clusia_protocol::PermissionAnswerKind::Deny;
        let (_, err, told) = ask_the_fake_daemon_after(Some("o\n"), "\n");
        assert_eq!(told, [("perm-1".to_string(), Deny)], "{err}");
    }

    #[test]
    fn ctrl_c_at_the_prompt_detaches_and_answers_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let answers = daemon_that_asks(&rt, &clusia_core::Paths::new(dir.path()).socket());
        let (_master, slave) = pty();
        let mut child = fake_daemon_ask(dir.path(), slave);
        let (err, err_thread) = collect_joinable(child.stderr.take().unwrap());
        wait_until(&err, "/ [d]eny? ");
        // SAFETY: the child is ours and still running (it waits at the prompt).
        unsafe { libc::kill(child.id() as i32, libc::SIGINT) };
        let status = child.wait().unwrap();
        err_thread.join().unwrap();
        assert_eq!(status.code(), Some(130), "{}", err.lock().unwrap());
        assert!(
            err.lock()
                .unwrap()
                .contains("Detached: the agent keeps working"),
            "{}",
            err.lock().unwrap()
        );
        assert!(answers.lock().unwrap().is_empty());
    }

    #[test]
    fn the_terminal_sends_the_line_typed_at_the_prompt() {
        use clusia_protocol::PermissionAnswerKind::{Deny, Once, Review};
        for (typed, answer, line) in [
            (
                "o\n",
                Once,
                "✓ ran cargo test -p clusia-core (you allowed it)",
            ),
            (
                "review\n",
                Review,
                "✓ ran cargo test -p clusia-core (allowed for this review)",
            ),
            ("\n", Deny, "⊘ Denied: cargo test -p clusia-core"),
            ("sure\n", Deny, "⊘ Denied: cargo test -p clusia-core"),
        ] {
            let (out, err, told) = ask_the_fake_daemon(typed);
            assert_eq!(told, [("perm-1".to_string(), answer)], "{typed:?}");
            assert!(err.contains(line), "{typed:?}: {err}");
            assert!(
                err.contains("Claude Code wants to run: cargo test -p clusia-core  [o]nce / [r]eview (cargo test) / [d]eny? "),
                "{err}"
            );
            assert!(out.contains("Done."), "{out}");
        }
    }

    #[test]
    fn ask_without_a_terminal_waits_for_the_window() {
        use clusia_protocol::{Client, Command as Request, Event, PermissionAnswerKind, topics};
        let w = AgentWorld::new(asks_to_run_the_tests());
        let socket = clusia_core::Paths::new(w.home.dir.path()).socket();
        // A window that is already listening, as a real one is.
        let mut window = w._rt.block_on(async {
            let mut client = Client::connect(&socket, "test-window").await.unwrap();
            client
                .request(Request::Subscribe {
                    topics: vec![topics::AGENT.into()],
                })
                .await
                .unwrap();
            client
        });
        let mut asking = w.spawn(&["ask", "acme/widgets#7", "run the tests"]);
        let err = collect(asking.stderr.take().unwrap());
        wait_until(
            &err,
            "waiting for an answer in the window: Claude Code wants to run: cargo test -p clusia-core",
        );
        w._rt.block_on(async {
            loop {
                let (_, event) =
                    tokio::time::timeout(std::time::Duration::from_secs(10), window.next_event())
                        .await
                        .expect("the request is announced")
                        .unwrap();
                if let Event::PermissionRequested { id, .. } = event {
                    window
                        .request(Request::PermissionAnswer {
                            id,
                            answer: PermissionAnswerKind::Once,
                        })
                        .await
                        .unwrap();
                    return;
                }
            }
        });
        let done = asking.wait_with_output().unwrap();
        assert!(done.status.success(), "{}", stderr(&done));
        assert!(stdout(&done).contains("Done."), "{}", stdout(&done));
        assert!(FakeClaude::permission_answers(&w.fake_dir())[0].allow);
        assert!(
            err.lock()
                .unwrap()
                .contains("✓ ran cargo test -p clusia-core (you allowed it)"),
            "{}",
            err.lock().unwrap()
        );
    }

    #[test]
    fn the_prompt_closes_when_the_request_is_answered_in_the_window() {
        use clusia_protocol::{Client, Command as Request, Event, PermissionAnswerKind, topics};
        let w = AgentWorld::new(asks_to_run_the_tests());
        let socket = clusia_core::Paths::new(w.home.dir.path()).socket();
        let mut window = w._rt.block_on(async {
            let mut client = Client::connect(&socket, "test-window").await.unwrap();
            client
                .request(Request::Subscribe {
                    topics: vec![topics::AGENT.into()],
                })
                .await
                .unwrap();
            client
        });
        let (_master, slave) = pty();
        let mut child = w.home.spawn_with_stdin(
            &w.api,
            Some("tok"),
            &["ask", "acme/widgets#7", "run the tests"],
            slave,
        );
        let (out, out_thread) = collect_joinable(child.stdout.take().unwrap());
        let (err, err_thread) = collect_joinable(child.stderr.take().unwrap());
        wait_until(&err, "/ [d]eny? ");
        w._rt.block_on(async {
            loop {
                let (_, event) =
                    tokio::time::timeout(std::time::Duration::from_secs(10), window.next_event())
                        .await
                        .expect("the request is announced")
                        .unwrap();
                if let Event::PermissionRequested { id, .. } = event {
                    window
                        .request(Request::PermissionAnswer {
                            id,
                            answer: PermissionAnswerKind::Once,
                        })
                        .await
                        .unwrap();
                    return;
                }
            }
        });
        assert!(child.wait().unwrap().success());
        out_thread.join().unwrap();
        err_thread.join().unwrap();
        let (out, err) = (out.lock().unwrap().clone(), err.lock().unwrap().clone());
        assert!(out.contains("Done."), "{out}");
        assert!(
            err.contains("/ [d]eny? \n✓ ran cargo test -p clusia-core (you allowed it)"),
            "{err}"
        );
    }
}

#[test]
fn install_dry_run_prints_the_plan_and_changes_nothing() {
    let home = Home::new();
    let apps = tempfile::tempdir().unwrap();
    let bin = tempfile::tempdir().unwrap();
    let out = home.clusia(&[
        "install",
        "--dry-run",
        "--applications",
        apps.path().to_str().unwrap(),
        "--bin-dir",
        bin.path().to_str().unwrap(),
        "--from",
        "/tmp/built",
    ]);
    assert!(out.status.success(), "{out:?}");
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("main executable clusia-tray"), "{text}");
    assert!(text.contains("<key>LSUIElement</key>"), "{text}");
    assert!(text.contains("<key>RunAtLoad</key>"), "{text}");
    assert!(
        text.contains(&format!("{}/clusia", bin.path().display())),
        "{text}"
    );
    assert_eq!(std::fs::read_dir(apps.path()).unwrap().count(), 0);
    assert_eq!(std::fs::read_dir(bin.path()).unwrap().count(), 0);
}

#[test]
fn install_for_another_data_folder_is_refused_unless_isolated() {
    let home = Home::new();
    let dir = tempfile::tempdir().unwrap();
    let (apps, bin) = (dir.path().join("apps"), dir.path().join("bin"));
    // A folder with no binaries: should the refusal ever go missing, nothing gets installed.
    let from = dir.path().join("built");
    let out = home.clusia(&[
        "install",
        "--applications",
        apps.to_str().unwrap(),
        "--bin-dir",
        bin.to_str().unwrap(),
        "--from",
        from.to_str().unwrap(),
    ]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(stderr(&out).contains("--no-launchctl"), "{}", stderr(&out));
    assert!(!apps.exists() && !bin.exists());
}

#[test]
fn uninstall_removes_the_bundle_the_agent_and_the_link_in_the_given_folders() {
    let home = Home::new();
    let dir = tempfile::tempdir().unwrap();
    let (apps, bin, agents) = (
        dir.path().join("apps"),
        dir.path().join("bin"),
        dir.path().join("agents"),
    );
    let contents = apps.join("Clusia.app/Contents");
    std::fs::create_dir_all(contents.join("MacOS")).unwrap();
    std::fs::write(
        contents.join("Info.plist"),
        r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>CFBundleIdentifier</key><string>io.github.rzorzal.clusia</string></dict></plist>"#,
    )
    .unwrap();
    std::fs::write(contents.join("MacOS/clusia"), "").unwrap();
    std::fs::create_dir_all(&agents).unwrap();
    let agent = agents.join("io.github.rzorzal.clusia.daemon.plist");
    std::fs::write(
        &agent,
        r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>Label</key><string>io.github.rzorzal.clusia.daemon</string></dict></plist>"#,
    )
    .unwrap();
    std::fs::create_dir_all(&bin).unwrap();
    std::os::unix::fs::symlink(contents.join("MacOS/clusia"), bin.join("clusia")).unwrap();
    std::fs::write(bin.join("other"), "x").unwrap();

    let out = home.clusia(&[
        "--json",
        "uninstall",
        "--applications",
        apps.to_str().unwrap(),
        "--bin-dir",
        bin.to_str().unwrap(),
        "--agents-dir",
        agents.to_str().unwrap(),
        "--no-launchctl",
    ]);
    assert!(out.status.success(), "{out:?}");
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["removed"].as_array().unwrap().len(), 3, "{v}");
    assert!(
        v["kept"].as_array().unwrap().iter().any(|k| k
            .as_str()
            .unwrap()
            .contains(home.dir.path().to_str().unwrap())),
        "the data folder is the one given with --home: {v}"
    );
    assert!(!apps.join("Clusia.app").exists());
    assert!(!agent.exists());
    assert!(bin.join("clusia").symlink_metadata().is_err());
    assert!(bin.join("other").exists(), "nothing else is touched");
}

#[test]
fn tests_flags_that_need_another_are_usage_errors() {
    let home = Home::new();
    for args in [
        &["tests", "acme/widgets#7", "--yes"][..],
        &["tests", "acme/widgets#7", "--near"][..],
        &["tests", "acme/widgets#7", "--one", "store::refresh"][..],
        &["tests", "acme/widgets#7", "--run", "--all", "--near"][..],
        &["tests", "acme/widgets#7", "--run", "--near", "--one", "x"][..],
        &["tests", "acme/widgets#7", "--function", "x"][..],
        &["tests", "acme/widgets#7", "--run-cases", "--case", "a1"][..],
        &["tests", "acme/widgets#7", "--case", "a1", "--function", "x"][..],
        &["tests", "acme/widgets#7", "--on-main"][..],
        &["tests", "acme/widgets#7", "--scenario", "x"][..],
        &["tests", "acme/widgets#7", "--write"][..],
        &["tests", "acme/widgets#7", "--describe", "x"][..],
        &["tests", "acme/widgets#7", "--bench", "x", "--scenario", "y"][..],
        &["tests", "acme/widgets#7", "--copilot", "explain"][..],
        &[
            "tests",
            "acme/widgets#7",
            "--bench",
            "x",
            "--write",
            "--copilot",
            "hi",
        ][..],
        &[
            "tests",
            "acme/widgets#7",
            "--approve-scenario",
            "x",
            "--yes",
            "--on-main",
        ][..],
    ] {
        let out = home.clusia(args);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
    }
}

/// `clusia check` against a daemon whose every answer the test writes.
mod check_against_a_scripted_daemon {
    use std::path::Path;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};

    use clusia_core::checks::{CheckKind, CheckResult, Finding};
    use clusia_protocol::{
        CheckState, CheckStatus, ClientMessage, Command as Request, Event, MessageReader, Outcome,
        PROTOCOL_VERSION, Reply, ServerMessage, write_message,
    };
    use tokio::sync::mpsc::UnboundedSender;

    type Say = UnboundedSender<ServerMessage>;

    fn pr() -> clusia_core::PrRef {
        "acme/widgets#7".parse().unwrap()
    }

    fn state(kind: CheckKind, state: CheckState) -> ServerMessage {
        ServerMessage::Event {
            topic: "agent".into(),
            event: Event::CheckState {
                pr: pr(),
                kind,
                state,
            },
        }
    }

    fn result(title: &str, at: i64) -> CheckResult {
        CheckResult {
            kind: CheckKind::Security,
            head: "h".into(),
            files: 1,
            findings: vec![Finding {
                id: format!("id-{title}"),
                kind: CheckKind::Security,
                area: "security".into(),
                severity: Some(clusia_core::checks::Severity::High),
                title: title.into(),
                file: "feature.txt".into(),
                line: Some(2),
                start_line: None,
                end_line: None,
                body: "b".into(),
                comment: "c".into(),
                code: None,
                anchored: true,
            }],
            passes: Vec::new(),
            unreadable: 0,
            areas: Vec::new(),
            at,
        }
    }

    fn checks(results: Vec<CheckResult>, now: CheckState) -> Option<Reply> {
        Some(Reply::Checks {
            results,
            states: vec![CheckStatus {
                kind: CheckKind::Security,
                state: now,
            }],
            accepted: Vec::new(),
            dismissed: Vec::new(),
        })
    }

    /// Serves every client that connects on `socket`: each request gets what `answer` returns,
    /// or no answer at all for `None`. `answer` may send events, now or later, through the `Say`
    /// it is given.
    pub(super) fn daemon(
        rt: &tokio::runtime::Runtime,
        socket: &Path,
        mut answer: impl FnMut(&Request, &Say) -> Option<Reply> + Send + 'static,
    ) {
        daemon_result(rt, socket, move |cmd, say| answer(cmd, say).map(Ok));
    }

    /// `daemon`, where the answer may also be a refusal.
    pub(super) fn daemon_result(
        rt: &tokio::runtime::Runtime,
        socket: &Path,
        answer: impl FnMut(&Request, &Say) -> Option<Result<Reply, clusia_protocol::ProtocolError>>
        + Send
        + 'static,
    ) {
        let listener = {
            let _guard = rt.enter();
            tokio::net::UnixListener::bind(socket).unwrap()
        };
        let answer = Arc::new(std::sync::Mutex::new(answer));
        rt.spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                tokio::spawn(serve(stream, answer.clone()));
            }
        });
    }

    /// One client of `daemon`: the hello, then every request answered as `answer` says.
    async fn serve<F>(stream: tokio::net::UnixStream, answer: Arc<std::sync::Mutex<F>>)
    where
        F: FnMut(&Request, &Say) -> Option<Result<Reply, clusia_protocol::ProtocolError>>
            + Send
            + 'static,
    {
        let (read, mut write) = stream.into_split();
        let mut read = MessageReader::new(read);
        let Ok(Some(ClientMessage::Hello { .. })) = read.next::<ClientMessage>().await else {
            return;
        };
        let (say, mut said) = tokio::sync::mpsc::unbounded_channel::<ServerMessage>();
        tokio::spawn(async move {
            while let Some(message) = said.recv().await {
                if write_message(&mut write, &message).await.is_err() {
                    return;
                }
            }
        });
        let _ = say.send(ServerMessage::Welcome {
            protocol: PROTOCOL_VERSION,
            daemon: "9.9.9".into(),
        });
        while let Ok(Some(ClientMessage::Request { id, cmd })) = read.next::<ClientMessage>().await
        {
            let reply = (answer.lock().unwrap())(&cmd, &say);
            let result = match reply {
                Some(Ok(reply)) => Outcome::Ok(reply),
                Some(Err(e)) => Outcome::Err(e),
                None => continue,
            };
            let _ = say.send(ServerMessage::Response { id, result });
        }
    }

    fn check(home: &Path) -> std::process::Child {
        std::process::Command::new(env!("CARGO_BIN_EXE_clusia"))
            .arg("--home")
            .arg(home)
            .args(["check", "acme/widgets#7", "--security"])
            .env("CLUSIA_CLAUDE_BIN", "/nonexistent/claude")
            .env("CLUSIA_CODEX_BIN", "/nonexistent/codex")
            .env("CLUSIA_DOCKER_BIN", "/nonexistent/docker")
            .env("CLUSIA_SANDBOX_EXEC_BIN", "/nonexistent/sandbox-exec")
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap()
    }

    /// Waits up to `limit` for `child`; kills it and returns `None` when it is still running.
    pub(super) fn ended_within(child: &mut std::process::Child, limit: Duration) -> Option<i32> {
        let give_up = Instant::now() + limit;
        while Instant::now() < give_up {
            if let Some(status) = child.try_wait().unwrap() {
                return status.code();
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = child.kill();
        let _ = child.wait();
        None
    }

    pub(super) fn stderr_of(child: &mut std::process::Child) -> String {
        use std::io::Read;
        let mut text = String::new();
        child
            .stderr
            .take()
            .unwrap()
            .read_to_string(&mut text)
            .unwrap();
        text
    }

    pub(super) fn stdout_of(child: &mut std::process::Child) -> String {
        use std::io::Read;
        let mut text = String::new();
        child
            .stdout
            .take()
            .unwrap()
            .read_to_string(&mut text)
            .unwrap();
        text
    }

    #[test]
    fn check_reports_the_run_it_started_not_an_older_ending() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let finished = Arc::new(AtomicBool::new(false));
        let done = finished.clone();
        daemon(
            &rt,
            &clusia_core::Paths::new(dir.path()).socket(),
            move |cmd, say| match cmd {
                Request::GetChecks { .. } if done.load(Ordering::SeqCst) => {
                    checks(vec![result("New finding", 1)], CheckState::Done)
                }
                Request::GetChecks { .. } => {
                    checks(vec![result("Old finding", 1)], CheckState::Done)
                }
                Request::RunCheck { kind, .. } => {
                    // What the open told about the old result arrives before the new run.
                    let _ = say.send(state(*kind, CheckState::Stale));
                    let (say, done, kind) = (say.clone(), done.clone(), *kind);
                    tokio::spawn(async move {
                        tokio::time::sleep(Duration::from_millis(500)).await;
                        let _ = say.send(state(kind, CheckState::Waiting));
                        let _ = say.send(state(kind, CheckState::Running { activity: None }));
                        done.store(true, Ordering::SeqCst);
                        let _ = say.send(state(kind, CheckState::Done));
                    });
                    Some(Reply::Ack)
                }
                _ => Some(Reply::Ack),
            },
        );
        let mut child = check(dir.path());
        let code = ended_within(&mut child, Duration::from_secs(20));
        let (out, err) = (stdout_of(&mut child), stderr_of(&mut child));
        assert_eq!(code, Some(0), "{err}");
        assert!(out.contains("New finding"), "{out}");
        assert!(!out.contains("Old finding"), "{out}");
    }

    /// A daemon that runs the Security check and never answers its Stop.
    fn deaf_to_stop(rt: &tokio::runtime::Runtime, home: &Path) -> std::sync::mpsc::Receiver<()> {
        let (running, is_running) = std::sync::mpsc::channel();
        daemon(
            rt,
            &clusia_core::Paths::new(home).socket(),
            move |cmd, say| match cmd {
                Request::GetChecks { .. } => checks(Vec::new(), CheckState::NotRun),
                Request::RunCheck { kind, .. } => {
                    let _ = say.send(state(*kind, CheckState::Waiting));
                    let _ = say.send(state(*kind, CheckState::Running { activity: None }));
                    let _ = running.send(());
                    Some(Reply::Ack)
                }
                Request::StopCheck { .. } => None,
                _ => Some(Reply::Ack),
            },
        );
        is_running
    }

    pub(super) fn interrupt(child: &std::process::Child) {
        // SAFETY: signals a child this test spawned and still owns.
        assert_eq!(unsafe { libc::kill(child.id() as i32, libc::SIGINT) }, 0);
    }

    #[test]
    fn a_second_ctrl_c_ends_check_while_the_daemon_does_not_answer() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let running = deaf_to_stop(&rt, dir.path());
        let mut child = check(dir.path());
        running.recv_timeout(Duration::from_secs(30)).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        interrupt(&child);
        std::thread::sleep(Duration::from_millis(500));
        interrupt(&child);
        let code = ended_within(&mut child, Duration::from_secs(3));
        let err = stderr_of(&mut child);
        assert_eq!(code, Some(130), "{err}");
        assert!(
            err.contains(
                "The daemon did not answer; the checks may still run (Stop in the window)."
            ),
            "{err}"
        );
    }

    #[test]
    fn a_stop_the_daemon_does_not_answer_gives_up() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let running = deaf_to_stop(&rt, dir.path());
        let mut child = check(dir.path());
        running.recv_timeout(Duration::from_secs(30)).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        interrupt(&child);
        let code = ended_within(&mut child, Duration::from_secs(12));
        let err = stderr_of(&mut child);
        assert_eq!(code, Some(130), "{err}");
        assert!(err.contains("The daemon did not answer"), "{err}");
    }
}

mod tests_against_a_scripted_daemon {
    use std::io::Write;
    use std::path::Path;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use clusia_core::tests::{
        Engine, EngineKind, EnvState, Existing, PlanStep, RepoSignals, RunOutcome, RunnerKind,
        SetupPlan, StepPlace, StepState, TestCaseResult, TestRun, TestScope, TestStatus,
        TestsPhase, TestsView, Totals,
    };
    use clusia_protocol::{Command as Request, Event, Reply, ServerMessage};
    use tokio::sync::mpsc::UnboundedSender;

    use super::check_against_a_scripted_daemon::{
        daemon, ended_within, interrupt, stderr_of, stdout_of,
    };

    fn pr() -> clusia_core::PrRef {
        "acme/widgets#7".parse().unwrap()
    }

    fn env() -> EnvState {
        EnvState {
            head: "9be1d07".into(),
            probed_at: 1_761_600_000,
            engine: Some(Engine {
                kind: EngineKind::Colima,
                cli: "/opt/homebrew/bin/docker".into(),
                endpoint: "unix:///Users/octo/.colima/default/docker.sock".into(),
                context: Some("colima".into()),
                running: true,
                start: Some("colima start".into()),
                compose: Some("2.29.1".into()),
            }),
            runner: RunnerKind::Container,
            note: None,
            sandbox_ok: true,
            signals: RepoSignals::default(),
            existing: Existing::default(),
            inputs_hash: "ab".into(),
        }
    }

    pub(super) fn view(phase: TestsPhase, plan: Option<SetupPlan>) -> TestsView {
        TestsView {
            head: "9be1d07".into(),
            phase,
            env: Some(env()),
            recipe: None,
            proposal: None,
            plan,
            runs: Vec::new(),
            near: Vec::new(),
            github_checks: Vec::new(),
            refresh_available: false,
            listed: None,
        }
    }

    fn event(event: Event) -> ServerMessage {
        ServerMessage::Event {
            topic: "tests".into(),
            event,
        }
    }

    fn tests_cmd(home: &Path, args: &[&str]) -> std::process::Child {
        std::process::Command::new(env!("CARGO_BIN_EXE_clusia"))
            .arg("--home")
            .arg(home)
            .args(["tests", "acme/widgets#7"])
            .args(args)
            .env("CLUSIA_CLAUDE_BIN", "/nonexistent/claude")
            .env("CLUSIA_CODEX_BIN", "/nonexistent/codex")
            .env("CLUSIA_DOCKER_BIN", "/nonexistent/docker")
            .env("CLUSIA_SANDBOX_EXEC_BIN", "/nonexistent/sandbox-exec")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap()
    }

    #[test]
    fn run_output_is_printed_filtered() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        daemon(
            &rt,
            &clusia_core::Paths::new(dir.path()).socket(),
            move |cmd, say| match cmd {
                Request::GetTests { .. } => {
                    Some(Reply::Tests(Box::new(view(TestsPhase::Ready, None))))
                }
                Request::RunTests { scope, .. } => {
                    assert_eq!(*scope, TestScope::All, "--run alone runs all the tests");
                    let say = say.clone();
                    tokio::spawn(async move {
                        tokio::time::sleep(Duration::from_millis(200)).await;
                        let result = |name: &str, status, ms| TestCaseResult {
                            name: name.into(),
                            file: None,
                            status,
                            duration_ms: ms,
                            message: None,
                        };
                        for r in [
                            result("store::ok\u{1b}[2J", TestStatus::Passed, Some(12)),
                            result("store::bad\u{202e}name", TestStatus::Failed, None),
                        ] {
                            let _ = say.send(event(Event::TestResult {
                                pr: pr(),
                                run: "run-1".into(),
                                result: r,
                            }));
                        }
                        let mut failed = result("store::bad\u{202e}name", TestStatus::Failed, None);
                        failed.message = Some("left\u{1b}]8;;http://x\u{7}: 1".into());
                        let run = TestRun {
                            id: "run-1".into(),
                            head: "9be1d07".into(),
                            scope: TestScope::All,
                            runner: RunnerKind::Container,
                            command: "cargo test --workspace".into(),
                            started_at: 1_761_600_000,
                            duration_ms: 4_200,
                            exit_code: Some(3),
                            outcome: RunOutcome::Failed,
                            totals: Totals {
                                passed: 1,
                                failed: 1,
                                skipped: 0,
                            },
                            results: vec![
                                result("store::ok\u{1b}[2J", TestStatus::Passed, Some(12)),
                                failed,
                            ],
                            log: None,
                            tail: "boom \u{1b}[31mred\u{1b}[0m\n\u{202e}gnp.exe\n".into(),
                        };
                        let _ = say.send(event(Event::TestRunDone {
                            pr: pr(),
                            run: Box::new(run),
                        }));
                    });
                    Some(Reply::TestRunStarted {
                        run: "run-1".into(),
                    })
                }
                _ => Some(Reply::Ack),
            },
        );
        let mut child = tests_cmd(dir.path(), &["--run"]);
        let code = ended_within(&mut child, Duration::from_secs(20));
        let (out, err) = (stdout_of(&mut child), stderr_of(&mut child));
        assert_eq!(code, Some(3), "the run's own exit code\n{out}\n{err}");
        for text in [&out, &err] {
            assert!(!text.contains('\u{1b}'), "{text:?}");
            assert!(!text.contains('\u{202e}'), "{text:?}");
            assert!(!text.contains('\u{7}'), "{text:?}");
        }
        assert!(out.contains("PASS  store::ok\\u{1b}[2J  12 ms"), "{out}");
        assert!(out.contains("FAIL  store::bad\\u{202e}name"), "{out}");
        assert!(out.contains("Command: cargo test --workspace"), "{out}");
        assert!(out.contains("Runner: container · Colima"), "{out}");
        assert!(out.contains("Exit code: 3"), "{out}");
        assert!(out.contains("  boom \\u{1b}[31mred\\u{1b}[0m"), "{out}");
        assert_eq!(
            out.trim_end().lines().last(),
            Some("1 passed, 1 failed, 0 skipped in 4.2 s (container · Colima)"),
            "{out}"
        );
        assert!(err.contains("tests failed (exit code 3)"), "{err}");
    }

    #[test]
    fn a_declined_setup_approves_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let asked: Arc<Mutex<Vec<String>>> = Arc::default();
        let seen = asked.clone();
        let plan = SetupPlan {
            recipe_hash: "ab".into(),
            steps: vec![PlanStep {
                id: "work:0".into(),
                title: "Fetch dependencies".into(),
                command: "cargo fetch".into(),
                place: StepPlace::Container,
                network: true,
                hint: None,
                state: StepState::Missing,
                approved: false,
                tail: None,
            }],
            commands: Vec::new(),
            commands_approved: false,
            ready: false,
            blocked: None,
            system: None,
        };
        daemon(
            &rt,
            &clusia_core::Paths::new(dir.path()).socket(),
            move |cmd, _| {
                seen.lock().unwrap().push(format!("{cmd:?}"));
                match cmd {
                    Request::GetTests { .. } => Some(Reply::Tests(Box::new(view(
                        TestsPhase::NeedsSetup,
                        Some(plan.clone()),
                    )))),
                    _ => Some(Reply::Ack),
                }
            },
        );
        let mut child = tests_cmd(dir.path(), &["--setup"]);
        child.stdin.take().unwrap().write_all(b"n\n").unwrap();
        let code = ended_within(&mut child, Duration::from_secs(20));
        let err = stderr_of(&mut child);
        assert_eq!(code, Some(1), "{err}");
        assert!(
            err.contains("$ cargo fetch"),
            "the plan is shown first: {err}"
        );
        assert!(
            err.contains("Approve all 1 steps and the test commands? [y/N]"),
            "{err}"
        );
        assert!(err.contains("Setup not approved; nothing ran."), "{err}");
        assert!(
            !asked
                .lock()
                .unwrap()
                .iter()
                .any(|c| c.starts_with("PrepareTests")),
            "{:?}",
            asked.lock().unwrap()
        );
    }

    fn one_step_plan(title: &str, hint: Option<&str>, state: StepState) -> SetupPlan {
        SetupPlan {
            recipe_hash: "ab12".into(),
            steps: vec![PlanStep {
                id: "work:0".into(),
                title: title.into(),
                command: "cargo fetch".into(),
                place: StepPlace::Container,
                network: true,
                hint: hint.map(String::from),
                state,
                approved: false,
                tail: None,
            }],
            commands: Vec::new(),
            commands_approved: false,
            ready: false,
            blocked: None,
            system: None,
        }
    }

    /// A daemon that records every request and answers `GetTests` with `view`; `then` runs on
    /// the request after its answer, with a way to send events.
    fn recording_daemon(
        dir: &Path,
        rt: &tokio::runtime::Runtime,
        view: TestsView,
        mut then: impl FnMut(&Request, &UnboundedSender<ServerMessage>) -> Option<Reply>
        + Send
        + 'static,
    ) -> Arc<Mutex<Vec<String>>> {
        let asked: Arc<Mutex<Vec<String>>> = Arc::default();
        let seen = asked.clone();
        daemon(
            rt,
            &clusia_core::Paths::new(dir).socket(),
            move |cmd, say| {
                seen.lock().unwrap().push(format!("{cmd:?}"));
                match cmd {
                    Request::GetTests { .. } => Some(Reply::Tests(Box::new(view.clone()))),
                    other => then(other, say),
                }
            },
        );
        asked
    }

    #[test]
    fn a_line_typed_before_the_question_is_no_answer() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let plan = one_step_plan("Fetch dependencies", None, StepState::Missing);
        let asked = recording_daemon(
            dir.path(),
            &rt,
            view(TestsPhase::NeedsSetup, Some(plan)),
            |_, _| Some(Reply::Ack),
        );
        let mut child = tests_cmd(dir.path(), &["--setup"]);
        // Already waiting in stdin when the question prints: it was aimed at something else.
        child.stdin.take().unwrap().write_all(b"y\n").unwrap();
        let code = ended_within(&mut child, Duration::from_secs(20));
        let err = stderr_of(&mut child);
        assert_eq!(code, Some(1), "{err}");
        assert!(
            err.contains("(A line typed before the question was ignored.)"),
            "{err}"
        );
        assert!(err.contains("Setup not approved; nothing ran."), "{err}");
        assert!(
            !asked
                .lock()
                .unwrap()
                .iter()
                .any(|c| c.starts_with("PrepareTests"))
        );
    }

    #[test]
    fn the_setup_sends_the_hash_it_showed_and_ends_on_ready_right_after_the_ack() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let plan = one_step_plan("Fetch dependencies", None, StepState::Missing);
        let asked = recording_daemon(
            dir.path(),
            &rt,
            view(TestsPhase::NeedsSetup, Some(plan)),
            |cmd, say| match cmd {
                Request::PrepareTests { .. } => {
                    let say = say.clone();
                    tokio::spawn(async move {
                        tokio::time::sleep(Duration::from_millis(100)).await;
                        let _ = say.send(event(Event::TestEnv {
                            pr: pr(),
                            view: Box::new(view(TestsPhase::Ready, None)),
                        }));
                    });
                    Some(Reply::Ack)
                }
                _ => Some(Reply::Ack),
            },
        );
        let mut child = tests_cmd(dir.path(), &["--setup", "--yes"]);
        let code = ended_within(&mut child, Duration::from_secs(20));
        let err = stderr_of(&mut child);
        assert_eq!(code, Some(0), "{err}");
        assert!(
            err.contains("$ cargo fetch"),
            "--yes still prints the plan: {err}"
        );
        let asked = asked.lock().unwrap();
        let prepare = asked
            .iter()
            .find(|c| c.starts_with("PrepareTests"))
            .expect("approved");
        assert!(prepare.contains("recipe_hash: \"ab12\""), "{prepare}");
    }

    #[test]
    fn a_ready_told_before_the_ack_still_ends_the_setup() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let plan = one_step_plan("Fetch dependencies", None, StepState::Missing);
        let prepared = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let done = prepared.clone();
        let asked: Arc<Mutex<Vec<String>>> = Arc::default();
        let seen = asked.clone();
        daemon(
            &rt,
            &clusia_core::Paths::new(dir.path()).socket(),
            move |cmd, say| {
                seen.lock().unwrap().push(format!("{cmd:?}"));
                match cmd {
                    Request::GetTests { .. } if done.load(std::sync::atomic::Ordering::SeqCst) => {
                        Some(Reply::Tests(Box::new(view(TestsPhase::Ready, None))))
                    }
                    Request::GetTests { .. } => Some(Reply::Tests(Box::new(view(
                        TestsPhase::NeedsSetup,
                        Some(plan.clone()),
                    )))),
                    Request::PrepareTests { .. } => {
                        // Nothing had to run: the end is told before the request is answered.
                        let _ = say.send(event(Event::TestEnv {
                            pr: pr(),
                            view: Box::new(view(TestsPhase::Ready, None)),
                        }));
                        done.store(true, std::sync::atomic::Ordering::SeqCst);
                        Some(Reply::Ack)
                    }
                    _ => Some(Reply::Ack),
                }
            },
        );
        let mut child = tests_cmd(dir.path(), &["--setup", "--yes"]);
        let code = ended_within(&mut child, Duration::from_secs(20));
        assert_eq!(code, Some(0), "{}", stderr_of(&mut child));
        let asked = asked.lock().unwrap();
        let mut after = asked
            .iter()
            .skip_while(|c| !c.starts_with("PrepareTests"))
            .skip(1);
        assert!(
            after.any(|c| c.starts_with("GetTests")),
            "the view is read once after the Ack: {asked:?}"
        );
    }

    #[test]
    fn an_unfinished_end_told_before_the_ack_still_ends_the_setup() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        // The daemon's plan gained a step nobody approved (the engine stopped), so the setup
        // ends at once in NeedsSetup, told before the Ack; every later read looks the same.
        let plan = one_step_plan("Fetch dependencies", None, StepState::Missing);
        let needs = view(TestsPhase::NeedsSetup, Some(plan));
        let told = needs.clone();
        recording_daemon(dir.path(), &rt, needs, move |cmd, say| match cmd {
            Request::PrepareTests { .. } => {
                let _ = say.send(event(Event::TestEnv {
                    pr: pr(),
                    view: Box::new(told.clone()),
                }));
                Some(Reply::Ack)
            }
            _ => Some(Reply::Ack),
        });
        let mut child = tests_cmd(dir.path(), &["--setup", "--yes"]);
        let code = ended_within(&mut child, Duration::from_secs(20));
        let err = stderr_of(&mut child);
        assert_eq!(code, Some(1), "{err}");
        assert!(err.contains("Setup did not finish"), "{err}");
    }

    #[test]
    fn setup_texts_from_the_pr_are_printed_filtered() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let plan = one_step_plan(
            "Fetch\u{1b}[2J deps",
            Some("about\u{202e} 1 min"),
            StepState::Missing,
        );
        let failed = one_step_plan(
            "Fetch\u{1b}[2J deps",
            None,
            StepState::Failed {
                message: "boom\u{1b}[31m\u{202e}".into(),
            },
        );
        recording_daemon(
            dir.path(),
            &rt,
            view(TestsPhase::NeedsSetup, Some(plan)),
            move |cmd, say| match cmd {
                Request::PrepareTests { .. } => {
                    let (say, failed) = (say.clone(), failed.clone());
                    tokio::spawn(async move {
                        tokio::time::sleep(Duration::from_millis(100)).await;
                        let _ = say.send(event(Event::TestStep {
                            pr: pr(),
                            step: "work:0".into(),
                            state: StepState::Failed {
                                message: "boom\u{1b}[31m\u{202e}".into(),
                            },
                            tail: Some("x\u{1b}[2K".into()),
                        }));
                        let _ = say.send(event(Event::TestEnv {
                            pr: pr(),
                            view: Box::new(view(TestsPhase::NeedsSetup, Some(failed))),
                        }));
                    });
                    Some(Reply::Ack)
                }
                _ => Some(Reply::Ack),
            },
        );
        let mut child = tests_cmd(dir.path(), &["--setup", "--yes"]);
        let code = ended_within(&mut child, Duration::from_secs(20));
        let (out, err) = (stdout_of(&mut child), stderr_of(&mut child));
        assert_eq!(code, Some(1), "{err}");
        for text in [&out, &err] {
            assert!(
                !text.contains('\u{1b}') && !text.contains('\u{202e}'),
                "{text:?}"
            );
        }
        assert!(err.contains("about\\u{202e} 1 min"), "{err}");
        assert!(
            err.contains("Fetch\\u{1b}[2J deps: failed: boom\\u{1b}[31m\\u{202e}"),
            "{err}"
        );
        assert!(
            err.contains("Setup did not finish: boom\\u{1b}[31m\\u{202e}"),
            "{err}"
        );
    }

    #[test]
    fn a_ctrl_c_during_a_request_stops_the_tests_and_exits_130() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let (sent, is_sent) = std::sync::mpsc::channel();
        let asked = recording_daemon(
            dir.path(),
            &rt,
            view(TestsPhase::Ready, None),
            move |cmd, _| match cmd {
                // The run is accepted daemon-side but never answered.
                Request::RunTests { .. } => {
                    let _ = sent.send(());
                    None
                }
                _ => Some(Reply::Ack),
            },
        );
        let mut child = tests_cmd(dir.path(), &["--run"]);
        is_sent.recv_timeout(Duration::from_secs(20)).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        interrupt(&child);
        let code = ended_within(&mut child, Duration::from_secs(20));
        assert_eq!(code, Some(130), "{}", stderr_of(&mut child));
        assert!(
            asked
                .lock()
                .unwrap()
                .iter()
                .any(|c| c.starts_with("StopTests")),
            "{:?}",
            asked.lock().unwrap()
        );
    }

    #[test]
    fn a_bare_tests_only_reads() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let asked = recording_daemon(dir.path(), &rt, view(TestsPhase::Ready, None), |_, _| {
            Some(Reply::Ack)
        });
        let mut child = tests_cmd(dir.path(), &[]);
        let code = ended_within(&mut child, Duration::from_secs(20));
        assert_eq!(code, Some(0), "{}", stderr_of(&mut child));
        let asked = asked.lock().unwrap();
        assert!(asked.iter().all(|c| c.starts_with("GetTests")), "{asked:?}");
    }

    use clusia_core::functions::{
        CASES_CHANGED, CaseOrigin, CaseResult, CaseScope, CaseStatus, CaseView, Expect,
        FunctionChange, FunctionLang, FunctionView, FunctionsActivity, FunctionsView, Support,
    };

    const REFRESH: &str = "tokenstore_refresh-0123456789";

    fn fresult(case: &str, hash: &str, status: CaseStatus, ms: u64) -> CaseResult {
        CaseResult {
            case: case.into(),
            head: "9be1d07".into(),
            hash: hash.into(),
            status,
            returned: None,
            returned_expected: None,
            error: None,
            state: Vec::new(),
            output: String::new(),
            took_ms: ms,
            runner: RunnerKind::Container,
            exit_code: Some(0),
            message: None,
            at: 1_761_600_000,
        }
    }

    fn fcase(id: &str, name: &str, hash: &str) -> CaseView {
        CaseView {
            id: id.into(),
            name: name.into(),
            origin: CaseOrigin::Agent,
            edited: false,
            values: Default::default(),
            expect: Expect::default(),
            hash: hash.into(),
            result: None,
        }
    }

    fn fview(hash_of_function: &str) -> FunctionsView {
        FunctionsView {
            functions: vec![FunctionView {
                slug: REFRESH.into(),
                qualified: "TokenStore::refresh".into(),
                name: "refresh".into(),
                file: "store/refresh.rs".into(),
                lang: Some(FunctionLang::Rust),
                change: FunctionChange::Changed,
                signature: "pub async fn refresh(&self)".into(),
                start_line: 40,
                diff_lines: None,
                params: Vec::new(),
                state_label: None,
                support: Support::Ready,
                cases: vec![
                    fcase("a1", "Endpoint fails, old token kept", "h1"),
                    fcase("a2", "Valid token, no exchange", "h2"),
                ],
                driver: None,
                hash: hash_of_function.into(),
            }],
            unsupported: vec!["ui/badge.swift".into()],
            hash: "view-hash".into(),
            ..FunctionsView::new("9be1d07")
        }
    }

    fn changed(view: FunctionsView) -> ServerMessage {
        event(Event::FunctionsChanged {
            pr: pr(),
            view: Box::new(view),
        })
    }

    fn done(case: &str, status: CaseStatus, ms: u64) -> ServerMessage {
        let mut result = fresult(case, if case == "a1" { "h1" } else { "h2" }, status, ms);
        if status == CaseStatus::Failed {
            result.returned = Some("Err(RefreshError::Http(500))".into());
            result.output = "WARN refresh failed: 500\n".into();
        }
        event(Event::CaseDone {
            pr: pr(),
            run: "run-1".into(),
            function: REFRESH.into(),
            result: Box::new(result),
        })
    }

    #[test]
    fn functions_are_listed_and_nothing_runs() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let asked =
            recording_daemon(
                dir.path(),
                &rt,
                view(TestsPhase::Ready, None),
                |cmd, _| match cmd {
                    Request::GetFunctions { .. } => {
                        Some(Reply::ChangedFunctions(Box::new(fview("fh"))))
                    }
                    _ => Some(Reply::Ack),
                },
            );
        let mut child = tests_cmd(dir.path(), &["--functions"]);
        let code = ended_within(&mut child, Duration::from_secs(20));
        let (out, err) = (stdout_of(&mut child), stderr_of(&mut child));
        assert_eq!(code, Some(0), "{out}\n{err}");
        assert!(
            out.contains("TokenStore::refresh  store/refresh.rs · changed · 2 cases"),
            "{out}"
        );
        assert!(
            out.contains("  ----  a1  Endpoint fails, old token kept"),
            "{out}"
        );
        assert!(out.contains("ui/badge.swift · not supported yet"), "{out}");
        assert!(
            !asked
                .lock()
                .unwrap()
                .iter()
                .any(|c| c.starts_with("RunCases")),
            "{:?}",
            asked.lock().unwrap()
        );
    }

    #[test]
    fn a_view_still_being_read_is_waited_for() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let _ = recording_daemon(
            dir.path(),
            &rt,
            view(TestsPhase::Ready, None),
            |cmd, say| match cmd {
                Request::GetFunctions { .. } => {
                    let reading = FunctionsView {
                        reading: true,
                        ..FunctionsView::new("9be1d07")
                    };
                    let say = say.clone();
                    tokio::spawn(async move {
                        tokio::time::sleep(Duration::from_millis(200)).await;
                        let _ = say.send(changed(fview("fh")));
                    });
                    Some(Reply::ChangedFunctions(Box::new(reading)))
                }
                _ => Some(Reply::Ack),
            },
        );
        let mut child = tests_cmd(dir.path(), &["--functions"]);
        let code = ended_within(&mut child, Duration::from_secs(20));
        let (out, err) = (stdout_of(&mut child), stderr_of(&mut child));
        assert_eq!(code, Some(0), "{out}\n{err}");
        assert!(out.contains("TokenStore::refresh"), "{out}");
    }

    #[test]
    fn run_cases_streams_each_case_and_ends_with_the_totals_and_the_code() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let asked = recording_daemon(
            dir.path(),
            &rt,
            view(TestsPhase::Ready, None),
            |cmd, say| match cmd {
                Request::GetFunctions { .. } => {
                    Some(Reply::ChangedFunctions(Box::new(fview("fh"))))
                }
                Request::RunCases { scope, seen, .. } => {
                    assert_eq!(*scope, CaseScope::All);
                    assert_eq!(seen, "view-hash", "the hash it read");
                    let say = say.clone();
                    tokio::spawn(async move {
                        tokio::time::sleep(Duration::from_millis(150)).await;
                        let mut running = fview("fh");
                        running.activity = Some(FunctionsActivity::Running {
                            run: "run-1".into(),
                            scope: CaseScope::All,
                            total: 2,
                            done: 0,
                            current: None,
                        });
                        let _ = say.send(changed(running));
                        let _ = say.send(done("a1", CaseStatus::Failed, 210));
                        let _ = say.send(done("a2", CaseStatus::Passed, 10));
                        let _ = say.send(changed(fview("fh")));
                    });
                    Some(Reply::CasesStarted {
                        run: "run-1".into(),
                    })
                }
                _ => Some(Reply::Ack),
            },
        );
        let mut child = tests_cmd(dir.path(), &["--run-cases"]);
        let code = ended_within(&mut child, Duration::from_secs(20));
        let (out, err) = (stdout_of(&mut child), stderr_of(&mut child));
        assert_eq!(code, Some(1), "{out}\n{err}");
        assert!(
            out.contains("FAIL  TokenStore::refresh  a1  Endpoint fails, old token kept  210 ms"),
            "{out}"
        );
        assert!(
            out.contains("PASS  TokenStore::refresh  a2  Valid token, no exchange  10 ms"),
            "{out}"
        );
        assert!(
            out.contains("  returned: Err(RefreshError::Http(500))"),
            "{out}"
        );
        assert!(out.contains("    WARN refresh failed: 500"), "{out}");
        assert_eq!(
            out.trim_end().lines().last(),
            Some("1 passed, 1 failed in 220 ms (container · Colima)"),
            "{out}"
        );
        assert!(err.contains("cases failed"), "{err}");
        assert!(
            asked
                .lock()
                .unwrap()
                .iter()
                .any(|c| c.starts_with("RunCases"))
        );
    }

    #[test]
    fn a_passing_run_exits_0_and_json_streams_the_results() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let _ = recording_daemon(
            dir.path(),
            &rt,
            view(TestsPhase::Ready, None),
            |cmd, say| match cmd {
                Request::GetFunctions { .. } => {
                    Some(Reply::ChangedFunctions(Box::new(fview("fh"))))
                }
                Request::RunCases { scope, seen, .. } => {
                    assert_eq!(
                        *scope,
                        CaseScope::Case {
                            function: REFRESH.into(),
                            case: "a2".into()
                        }
                    );
                    assert_eq!(seen, "fh", "a function's own hash");
                    let say = say.clone();
                    tokio::spawn(async move {
                        tokio::time::sleep(Duration::from_millis(150)).await;
                        let _ = say.send(done("a2", CaseStatus::Passed, 10));
                    });
                    Some(Reply::CasesStarted {
                        run: "run-1".into(),
                    })
                }
                _ => Some(Reply::Ack),
            },
        );
        let mut child = tests_cmd(
            dir.path(),
            &[
                "--run-cases",
                "--function",
                "TokenStore::refresh",
                "--case",
                "a2",
                "--json",
            ],
        );
        let code = ended_within(&mut child, Duration::from_secs(20));
        let (out, err) = (stdout_of(&mut child), stderr_of(&mut child));
        assert_eq!(code, Some(0), "{out}\n{err}");
        let lines: Vec<serde_json::Value> = out
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(lines[0]["case"], "a2", "{out}");
        let last = lines.last().unwrap();
        assert_eq!(last["cases"]["passed"], 1, "{out}");
        assert_eq!(last["cases"]["failed"], 0, "{out}");
    }

    #[test]
    fn a_changed_hash_is_read_again_once_and_asked_again() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let reads = Arc::new(Mutex::new(0u32));
        let seen_hashes: Arc<Mutex<Vec<String>>> = Arc::default();
        let (counted, hashes) = (reads.clone(), seen_hashes.clone());
        super::check_against_a_scripted_daemon::daemon_result(
            &rt,
            &clusia_core::Paths::new(dir.path()).socket(),
            move |cmd, say| match cmd {
                Request::GetTests { .. } => {
                    Some(Ok(Reply::Tests(Box::new(view(TestsPhase::Ready, None)))))
                }
                Request::GetFunctions { .. } => {
                    let mut n = counted.lock().unwrap();
                    *n += 1;
                    let hash = if *n == 1 { "old" } else { "new" };
                    Some(Ok(Reply::ChangedFunctions(Box::new(fview(hash)))))
                }
                Request::RunCases { seen, .. } => {
                    hashes.lock().unwrap().push(seen.clone());
                    if seen == "old" {
                        return Some(Err(clusia_protocol::ProtocolError::new(
                            clusia_protocol::ErrorCode::InvalidState,
                            CASES_CHANGED,
                        )));
                    }
                    let say = say.clone();
                    tokio::spawn(async move {
                        tokio::time::sleep(Duration::from_millis(100)).await;
                        let _ = say.send(done("a1", CaseStatus::Passed, 5));
                        let _ = say.send(done("a2", CaseStatus::Passed, 5));
                    });
                    Some(Ok(Reply::CasesStarted {
                        run: "run-1".into(),
                    }))
                }
                _ => Some(Ok(Reply::Ack)),
            },
        );
        let mut child = tests_cmd(dir.path(), &["--run-cases", "--function", REFRESH]);
        let code = ended_within(&mut child, Duration::from_secs(20));
        let (out, err) = (stdout_of(&mut child), stderr_of(&mut child));
        assert_eq!(code, Some(0), "{out}\n{err}");
        assert_eq!(*seen_hashes.lock().unwrap(), ["old", "new"], "{err}");
        assert_eq!(*reads.lock().unwrap(), 2, "one re-read, no more");
    }

    #[test]
    fn a_second_refusal_ends_the_command() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        super::check_against_a_scripted_daemon::daemon_result(
            &rt,
            &clusia_core::Paths::new(dir.path()).socket(),
            move |cmd, _| match cmd {
                Request::GetTests { .. } => {
                    Some(Ok(Reply::Tests(Box::new(view(TestsPhase::Ready, None)))))
                }
                Request::GetFunctions { .. } => {
                    Some(Ok(Reply::ChangedFunctions(Box::new(fview("fh")))))
                }
                Request::RunCases { .. } => Some(Err(clusia_protocol::ProtocolError::new(
                    clusia_protocol::ErrorCode::InvalidState,
                    CASES_CHANGED,
                ))),
                _ => Some(Ok(Reply::Ack)),
            },
        );
        let mut child = tests_cmd(dir.path(), &["--run-cases"]);
        let code = ended_within(&mut child, Duration::from_secs(20));
        let err = stderr_of(&mut child);
        assert_eq!(code, Some(1), "{err}");
        assert!(err.contains(CASES_CHANGED), "{err}");
    }

    #[test]
    fn an_ambiguous_function_name_exits_2_and_runs_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let mut two = fview("fh");
        let mut other = two.functions[0].clone();
        other.slug = "tokenstore_refresh-ffffffffff".into();
        two.functions.push(other);
        let asked = recording_daemon(
            dir.path(),
            &rt,
            view(TestsPhase::Ready, None),
            move |cmd, _| match cmd {
                Request::GetFunctions { .. } => {
                    Some(Reply::ChangedFunctions(Box::new(two.clone())))
                }
                _ => Some(Reply::Ack),
            },
        );
        let mut child = tests_cmd(
            dir.path(),
            &["--run-cases", "--function", "TokenStore::refresh"],
        );
        let code = ended_within(&mut child, Duration::from_secs(20));
        let err = stderr_of(&mut child);
        assert_eq!(code, Some(2), "{err}");
        assert!(
            err.contains(REFRESH) && err.contains("tokenstore_refresh-ffffffffff"),
            "{err}"
        );
        assert!(
            !asked
                .lock()
                .unwrap()
                .iter()
                .any(|c| c.starts_with("RunCases"))
        );
    }

    #[test]
    fn setup_approves_the_printed_steps_not_all() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let plan = one_step_plan("Fetch dependencies", None, StepState::Missing);
        let asked = recording_daemon(
            dir.path(),
            &rt,
            view(TestsPhase::NeedsSetup, Some(plan)),
            |cmd, say| match cmd {
                Request::PrepareTests { .. } => {
                    let say = say.clone();
                    tokio::spawn(async move {
                        tokio::time::sleep(Duration::from_millis(100)).await;
                        let _ = say.send(event(Event::TestEnv {
                            pr: pr(),
                            view: Box::new(view(TestsPhase::Ready, None)),
                        }));
                    });
                    Some(Reply::Ack)
                }
                _ => Some(Reply::Ack),
            },
        );
        let mut child = tests_cmd(dir.path(), &["--setup", "--yes"]);
        let code = ended_within(&mut child, Duration::from_secs(20));
        let err = stderr_of(&mut child);
        assert_eq!(code, Some(0), "{err}");
        let asked = asked.lock().unwrap();
        let prepare = asked
            .iter()
            .find(|c| c.starts_with("PrepareTests"))
            .expect("approved");
        assert!(
            prepare.contains("Steps([\"work:0\", \"tests\"])"),
            "{prepare}"
        );
        assert!(!prepare.contains("All"), "{prepare}");
    }

    fn running(view: &mut FunctionsView, total: u32, scope: CaseScope) {
        view.activity = Some(FunctionsActivity::Running {
            run: "run-1".into(),
            scope,
            total,
            done: 0,
            current: None,
        });
    }

    fn case_scope_a2() -> CaseScope {
        CaseScope::Case {
            function: REFRESH.into(),
            case: "a2".into(),
        }
    }

    #[test]
    fn the_final_view_of_a_run_that_ended_by_its_count_is_not_running() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let _ = recording_daemon(
            dir.path(),
            &rt,
            view(TestsPhase::Ready, None),
            |cmd, say| match cmd {
                Request::GetFunctions { .. } => {
                    Some(Reply::ChangedFunctions(Box::new(fview("fh"))))
                }
                Request::RunCases { .. } => {
                    let say = say.clone();
                    tokio::spawn(async move {
                        tokio::time::sleep(Duration::from_millis(150)).await;
                        let mut live = fview("fh");
                        running(&mut live, 1, case_scope_a2());
                        let _ = say.send(changed(live));
                        let _ = say.send(done("a2", CaseStatus::Passed, 10));
                    });
                    Some(Reply::CasesStarted {
                        run: "run-1".into(),
                    })
                }
                _ => Some(Reply::Ack),
            },
        );
        let mut child = tests_cmd(
            dir.path(),
            &[
                "--run-cases",
                "--function",
                REFRESH,
                "--case",
                "a2",
                "--json",
            ],
        );
        let code = ended_within(&mut child, Duration::from_secs(20));
        let (out, err) = (stdout_of(&mut child), stderr_of(&mut child));
        assert_eq!(code, Some(0), "{out}\n{err}");
        let last: serde_json::Value = serde_json::from_str(out.lines().last().unwrap()).unwrap();
        assert!(last["functions"]["activity"].is_null(), "{out}");
        let a2 = &last["functions"]["functions"][0]["cases"][1];
        assert_eq!(a2["result"]["status"], "passed", "{out}");
    }

    #[test]
    fn a_run_stopped_before_any_case_ran_exits_130() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let _ = recording_daemon(
            dir.path(),
            &rt,
            view(TestsPhase::Ready, None),
            |cmd, say| match cmd {
                Request::GetFunctions { .. } => {
                    Some(Reply::ChangedFunctions(Box::new(fview("fh"))))
                }
                Request::RunCases { .. } => {
                    let say = say.clone();
                    tokio::spawn(async move {
                        tokio::time::sleep(Duration::from_millis(150)).await;
                        let mut live = fview("fh");
                        running(&mut live, 2, CaseScope::All);
                        let _ = say.send(changed(live));
                        let _ = say.send(changed(fview("fh")));
                    });
                    Some(Reply::CasesStarted {
                        run: "run-1".into(),
                    })
                }
                _ => Some(Reply::Ack),
            },
        );
        let mut child = tests_cmd(dir.path(), &["--run-cases"]);
        let code = ended_within(&mut child, Duration::from_secs(20));
        let err = stderr_of(&mut child);
        assert_eq!(code, Some(130), "{err}");
        assert!(err.contains("the run was stopped"), "{err}");
    }

    #[test]
    fn a_case_done_of_another_run_is_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let _ = recording_daemon(
            dir.path(),
            &rt,
            view(TestsPhase::Ready, None),
            |cmd, say| match cmd {
                Request::GetFunctions { .. } => {
                    Some(Reply::ChangedFunctions(Box::new(fview("fh"))))
                }
                Request::RunCases { .. } => {
                    let say = say.clone();
                    tokio::spawn(async move {
                        tokio::time::sleep(Duration::from_millis(150)).await;
                        let _ = say.send(event(Event::CaseDone {
                            pr: pr(),
                            run: "run-0".into(),
                            function: REFRESH.into(),
                            result: Box::new(fresult("a1", "h1", CaseStatus::Failed, 99)),
                        }));
                        let _ = say.send(done("a2", CaseStatus::Passed, 10));
                    });
                    Some(Reply::CasesStarted {
                        run: "run-1".into(),
                    })
                }
                _ => Some(Reply::Ack),
            },
        );
        let mut child = tests_cmd(
            dir.path(),
            &["--run-cases", "--function", REFRESH, "--case", "a2"],
        );
        let code = ended_within(&mut child, Duration::from_secs(20));
        let (out, err) = (stdout_of(&mut child), stderr_of(&mut child));
        assert_eq!(code, Some(0), "{out}\n{err}");
        assert!(!out.contains("99 ms") && !out.contains("FAIL"), "{out}");
        assert!(out.contains("1 passed, 0 failed in 10 ms"), "{out}");
    }

    fn refused_without_running(
        edit: impl Fn(&mut FunctionsView) + Send + 'static,
        args: &[&str],
    ) -> String {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let asked = recording_daemon(
            dir.path(),
            &rt,
            view(TestsPhase::Ready, None),
            move |cmd, _| match cmd {
                Request::GetFunctions { .. } => {
                    let mut v = fview("fh");
                    edit(&mut v);
                    Some(Reply::ChangedFunctions(Box::new(v)))
                }
                _ => Some(Reply::Ack),
            },
        );
        let mut child = tests_cmd(dir.path(), args);
        let code = ended_within(&mut child, Duration::from_secs(20));
        let err = stderr_of(&mut child);
        assert_eq!(code, Some(1), "{err}");
        assert!(
            !asked
                .lock()
                .unwrap()
                .iter()
                .any(|c| c.starts_with("RunCases"))
        );
        err
    }

    #[test]
    fn nothing_to_run_ends_with_no_cases() {
        let err = refused_without_running(|v| v.functions[0].cases.clear(), &["--run-cases"]);
        assert!(err.contains(clusia_core::functions::NO_CASES), "{err}");
    }

    #[test]
    fn a_function_that_cannot_run_ends_with_its_reason() {
        let err = refused_without_running(
            |v| v.functions[0].support = Support::NoCases,
            &["--run-cases", "--function", REFRESH],
        );
        assert!(
            err.contains("No cases written yet; run with --generate"),
            "{err}"
        );
    }

    #[test]
    fn a_retry_that_shrinks_the_run_still_passes_with_exit_0() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let reads = Arc::new(Mutex::new(0u32));
        super::check_against_a_scripted_daemon::daemon_result(
            &rt,
            &clusia_core::Paths::new(dir.path()).socket(),
            move |cmd, say| match cmd {
                Request::GetTests { .. } => {
                    Some(Ok(Reply::Tests(Box::new(view(TestsPhase::Ready, None)))))
                }
                Request::GetFunctions { .. } => {
                    let mut n = reads.lock().unwrap();
                    *n += 1;
                    let mut v = fview(if *n == 1 { "old" } else { "new" });
                    if *n > 1 {
                        v.functions[0].cases.truncate(1);
                    }
                    Some(Ok(Reply::ChangedFunctions(Box::new(v))))
                }
                Request::RunCases { seen, .. } => {
                    if seen == "old" {
                        return Some(Err(clusia_protocol::ProtocolError::new(
                            clusia_protocol::ErrorCode::InvalidState,
                            CASES_CHANGED,
                        )));
                    }
                    let say = say.clone();
                    tokio::spawn(async move {
                        tokio::time::sleep(Duration::from_millis(100)).await;
                        let _ = say.send(done("a1", CaseStatus::Passed, 5));
                    });
                    Some(Ok(Reply::CasesStarted {
                        run: "run-1".into(),
                    }))
                }
                _ => Some(Ok(Reply::Ack)),
            },
        );
        let mut child = tests_cmd(dir.path(), &["--run-cases", "--function", REFRESH]);
        let code = ended_within(&mut child, Duration::from_secs(20));
        let (out, err) = (stdout_of(&mut child), stderr_of(&mut child));
        assert_eq!(code, Some(0), "{out}\n{err}");
        assert!(out.contains("1 passed, 0 failed"), "{out}");
    }

    use clusia_core::cockpit::*;
    use clusia_core::tests::{Approve, STEP_TESTS};

    const SLUG: &str = "two-requests-refresh-at-once";

    fn cscenario(approval: ScenarioApproval) -> ScenarioView {
        ScenarioView {
            slug: SLUG.into(),
            title: "Two requests refresh at once".into(),
            purpose: "Only one exchange may happen.".into(),
            steps: vec!["Store an expired token".into()],
            inputs: vec![InputView {
                input: Input {
                    name: "callers".into(),
                    label: "Callers".into(),
                    kind: InputKind::Integer,
                    choices: Vec::new(),
                    default: "2".into(),
                },
                value: "2".into(),
                edited: false,
            }],
            run: "python3 {script}".into(),
            command: Some("python3 \"$CLUSIA_SCENARIO_DIR/run.py\"".into()),
            scripts: vec![ScriptMeta {
                name: "run.py".into(),
                bytes: 12,
                sha: "s".into(),
                edited: false,
            }],
            rounds: 3,
            timeout_secs: 120,
            edited: false,
            approval,
            approval_hash: "approval-1".into(),
            input_hash: "i".into(),
            support: ItemSupport::Ready,
            last: None,
            comparison: None,
            status: String::new(),
            hash: "scenario-hash".into(),
        }
    }

    fn cview(
        scenario: ScenarioView,
        phase: MainPhase,
        activity: Option<CockpitActivity>,
    ) -> CockpitView {
        let mut view = CockpitView::new("9be1d07");
        view.runner = Some(RunnerKind::Container);
        view.scenarios = vec![scenario];
        view.main.phase = phase;
        view.activity = activity;
        view.hash = scenarios_hash(&view.scenarios);
        view
    }

    fn crunning(round: u32) -> CockpitActivity {
        CockpitActivity::Running {
            run: "run-1".into(),
            item: ItemRef {
                kind: ItemKind::Scenario,
                id: SLUG.into(),
            },
            side: RunSide::Pr,
            round,
            rounds: 3,
            done_items: 0,
            total_items: 1,
        }
    }

    fn cround(
        side: RunSide,
        k: u32,
        end: RoundEnd,
        passed: Option<bool>,
        ms: u64,
    ) -> ServerMessage {
        event(Event::CockpitRound {
            pr: pr(),
            run: "run-1".into(),
            result: Box::new(RoundResult {
                item: ItemRef {
                    kind: ItemKind::Scenario,
                    id: SLUG.into(),
                },
                side,
                round: k,
                sha: "9be1d07".into(),
                passed,
                end,
                exit_code: Some(0),
                metrics: Default::default(),
                outputs: Default::default(),
                errors: Vec::new(),
                message: None,
                tail: String::new(),
                took_ms: ms,
                at: 1,
            }),
        })
    }

    fn cchanged(view: CockpitView) -> ServerMessage {
        event(Event::CockpitChanged {
            pr: pr(),
            view: Box::new(view),
        })
    }

    #[test]
    fn scenarios_are_listed_with_their_status_and_filtered_text() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let mut hostile = cscenario(ScenarioApproval::NotApproved);
        hostile.title = "Two\u{202e} requests".into();
        let shown = cview(hostile, MainPhase::NotCreated, None);
        let asked = recording_daemon(
            dir.path(),
            &rt,
            view(TestsPhase::Ready, None),
            move |cmd, _| match cmd {
                Request::GetCockpit { .. } => Some(Reply::Cockpit(Box::new(shown.clone()))),
                _ => Some(Reply::Ack),
            },
        );
        let mut child = tests_cmd(dir.path(), &["--scenarios"]);
        let code = ended_within(&mut child, Duration::from_secs(20));
        let (out, err) = (stdout_of(&mut child), stderr_of(&mut child));
        assert_eq!(code, Some(0), "{out}\n{err}");
        assert!(out.contains("SCENARIOS · 1"), "{out}");
        assert!(
            out.contains(&format!("{SLUG}  Two\\u{{202e}} requests  · not approved")),
            "{out}"
        );
        assert!(!out.contains('\u{202e}'), "{out}");
        let asked = asked.lock().unwrap();
        assert!(
            asked
                .iter()
                .all(|c| !c.contains("RunCockpit") && !c.contains("WriteScenarios")),
            "{asked:?}"
        );
    }

    #[test]
    fn run_scenarios_streams_the_rounds_and_ends_with_the_table_and_the_verdict() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let before = cview(
            cscenario(ScenarioApproval::Approved),
            MainPhase::NotCreated,
            None,
        );
        let hash = before.hash.clone();
        let mut after = before.clone();
        after.scenarios[0].last = Some(SideView {
            freshness: Freshness::Current,
            sha: "9be1d07".into(),
            rounds: 1,
            pass: Some(PassCount {
                passed: 1,
                rounds: 1,
            }),
            series: Series::default(),
            errors: Vec::new(),
            outputs: [("exchanges".to_string(), "1".to_string())].into(),
            stopped: false,
        });
        let (first, then) = (before.clone(), after.clone());
        let reads = Arc::new(Mutex::new(0));
        let asked = recording_daemon(
            dir.path(),
            &rt,
            view(TestsPhase::Ready, None),
            move |cmd, say| match cmd {
                Request::GetCockpit { .. } => {
                    let mut n = reads.lock().unwrap();
                    *n += 1;
                    Some(Reply::Cockpit(Box::new(if *n == 1 {
                        first.clone()
                    } else {
                        then.clone()
                    })))
                }
                Request::RunCockpit {
                    scope,
                    on_main,
                    seen,
                    ..
                } => {
                    assert_eq!(*scope, CockpitScope::Scenarios);
                    assert!(!*on_main);
                    assert_eq!(*seen, hash, "the hash it read");
                    let say = say.clone();
                    let done = then.clone();
                    tokio::spawn(async move {
                        tokio::time::sleep(Duration::from_millis(150)).await;
                        let _ = say.send(cchanged(cview(
                            cscenario(ScenarioApproval::Approved),
                            MainPhase::NotCreated,
                            Some(crunning(1)),
                        )));
                        let _ =
                            say.send(cround(RunSide::Pr, 1, RoundEnd::Finished, Some(true), 210));
                        let _ = say.send(cchanged(done));
                    });
                    Some(Reply::CockpitStarted {
                        run: "run-1".into(),
                        skipped: vec!["bad\u{1b}[2Jone".into()],
                    })
                }
                _ => Some(Reply::Ack),
            },
        );
        let mut child = tests_cmd(dir.path(), &["--run-scenarios"]);
        let code = ended_within(&mut child, Duration::from_secs(20));
        let (out, err) = (stdout_of(&mut child), stderr_of(&mut child));
        assert_eq!(code, Some(0), "{out}\n{err}");
        assert!(out.contains("  this PR round 1  passed  210 ms"), "{out}");
        assert!(
            out.contains(&format!("{SLUG}  Two requests refresh at once  · passed")),
            "{out}"
        );
        assert!(err.contains("Skipped: bad\\u{1b}[2Jone"), "{err}");
        assert!(!err.contains('\u{1b}'), "{err}");
        let asked = asked.lock().unwrap();
        assert!(
            !asked
                .iter()
                .any(|c| c.contains("OpenMain") || c.contains("PrepareMain")),
            "{asked:?}"
        );
    }

    #[test]
    fn run_scenarios_refuses_a_scenario_that_is_not_approved_before_sending_anything() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let shown = cview(
            cscenario(ScenarioApproval::Changed),
            MainPhase::NotCreated,
            None,
        );
        let asked = recording_daemon(
            dir.path(),
            &rt,
            view(TestsPhase::Ready, None),
            move |cmd, _| match cmd {
                Request::GetCockpit { .. } => Some(Reply::Cockpit(Box::new(shown.clone()))),
                _ => Some(Reply::Ack),
            },
        );
        let mut child = tests_cmd(dir.path(), &["--run-scenarios", "--scenario", SLUG]);
        let code = ended_within(&mut child, Duration::from_secs(20));
        let err = stderr_of(&mut child);
        assert_eq!(code, Some(1), "{err}");
        assert!(
            err.contains(&format!(
                "{NOT_APPROVED}; run with --approve-scenario {SLUG}"
            )),
            "{err}"
        );
        assert!(
            !asked
                .lock()
                .unwrap()
                .iter()
                .any(|c| c.contains("RunCockpit"))
        );
    }

    #[test]
    fn run_scenarios_exits_130_when_stopped() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let before = cview(
            cscenario(ScenarioApproval::Approved),
            MainPhase::NotCreated,
            None,
        );
        let mut stopped = before.clone();
        stopped.scenarios[0].comparison = None;
        let (first, last) = (before.clone(), stopped);
        recording_daemon(
            dir.path(),
            &rt,
            view(TestsPhase::Ready, None),
            move |cmd, say| match cmd {
                Request::GetCockpit { .. } => Some(Reply::Cockpit(Box::new(first.clone()))),
                Request::RunCockpit { .. } => {
                    let say = say.clone();
                    let last = last.clone();
                    tokio::spawn(async move {
                        tokio::time::sleep(Duration::from_millis(150)).await;
                        let _ = say.send(cchanged(cview(
                            cscenario(ScenarioApproval::Approved),
                            MainPhase::NotCreated,
                            Some(crunning(1)),
                        )));
                        let _ = say.send(cround(RunSide::Pr, 1, RoundEnd::Stopped, None, 40));
                        let _ = say.send(cchanged(last));
                    });
                    Some(Reply::CockpitStarted {
                        run: "run-1".into(),
                        skipped: Vec::new(),
                    })
                }
                _ => Some(Reply::Ack),
            },
        );
        let mut child = tests_cmd(dir.path(), &["--run-scenarios"]);
        let code = ended_within(&mut child, Duration::from_secs(20));
        let (out, err) = (stdout_of(&mut child), stderr_of(&mut child));
        assert_eq!(code, Some(130), "{out}\n{err}");
        assert!(out.contains("  this PR round 1  stopped  40 ms"), "{out}");
        assert!(err.contains("the run was stopped"), "{err}");
    }

    #[test]
    fn a_failing_scenario_exits_1_and_a_timeout_124_whatever_main_says() {
        for (end, passed, expected) in [
            (RoundEnd::Finished, Some(false), 1),
            (RoundEnd::TimedOut, None, 124),
            (RoundEnd::Finished, Some(true), 0),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let rt = tokio::runtime::Runtime::new().unwrap();
            let shown = cview(
                cscenario(ScenarioApproval::Approved),
                MainPhase::NotCreated,
                None,
            );
            recording_daemon(
                dir.path(),
                &rt,
                view(TestsPhase::Ready, None),
                move |cmd, say| match cmd {
                    Request::GetCockpit { .. } => Some(Reply::Cockpit(Box::new(shown.clone()))),
                    Request::RunCockpit { .. } => {
                        let (say, shown) = (say.clone(), shown.clone());
                        tokio::spawn(async move {
                            tokio::time::sleep(Duration::from_millis(150)).await;
                            let _ = say.send(cchanged(cview(
                                cscenario(ScenarioApproval::Approved),
                                MainPhase::NotCreated,
                                Some(crunning(1)),
                            )));
                            let _ =
                                say.send(cround(RunSide::Main, 1, RoundEnd::Error, Some(false), 5));
                            let _ = say.send(cround(RunSide::Pr, 1, end, passed, 50));
                            let _ = say.send(cchanged(shown));
                        });
                        Some(Reply::CockpitStarted {
                            run: "run-1".into(),
                            skipped: Vec::new(),
                        })
                    }
                    _ => Some(Reply::Ack),
                },
            );
            let mut child = tests_cmd(dir.path(), &["--run-scenarios"]);
            let code = ended_within(&mut child, Duration::from_secs(20));
            let (out, err) = (stdout_of(&mut child), stderr_of(&mut child));
            assert_eq!(code, Some(expected), "{end:?}: {out}\n{err}");
        }
    }

    #[test]
    fn a_changed_scenario_is_read_again_once() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let old = cview(
            cscenario(ScenarioApproval::Approved),
            MainPhase::NotCreated,
            None,
        );
        let mut newer = old.clone();
        newer.scenarios[0].hash = "scenario-hash-2".into();
        newer.hash = scenarios_hash(&newer.scenarios);
        let seen_hashes: Arc<Mutex<Vec<String>>> = Arc::default();
        let read_count = Arc::new(Mutex::new(0));
        let (seen, reads) = (seen_hashes.clone(), read_count.clone());
        let (old_hash, new_hash) = (old.hash.clone(), newer.hash.clone());
        let (first_hash, second_hash) = (old.hash.clone(), newer.hash.clone());
        super::check_against_a_scripted_daemon::daemon_result(
            &rt,
            &clusia_core::Paths::new(dir.path()).socket(),
            move |cmd, say| match cmd {
                Request::GetTests { .. } => {
                    Some(Ok(Reply::Tests(Box::new(view(TestsPhase::Ready, None)))))
                }
                Request::GetCockpit { .. } => {
                    let mut n = reads.lock().unwrap();
                    *n += 1;
                    Some(Ok(Reply::Cockpit(Box::new(if *n == 1 {
                        old.clone()
                    } else {
                        newer.clone()
                    }))))
                }
                Request::RunCockpit { seen: s, .. } => {
                    seen.lock().unwrap().push(s.clone());
                    if s == &old_hash {
                        return Some(Err(clusia_protocol::ProtocolError::new(
                            clusia_protocol::ErrorCode::InvalidState,
                            COCKPIT_CHANGED,
                        )));
                    }
                    assert_eq!(s, &new_hash);
                    let (say, newer) = (say.clone(), newer.clone());
                    tokio::spawn(async move {
                        tokio::time::sleep(Duration::from_millis(100)).await;
                        let _ = say.send(cchanged(cview(
                            cscenario(ScenarioApproval::Approved),
                            MainPhase::NotCreated,
                            Some(crunning(1)),
                        )));
                        let _ =
                            say.send(cround(RunSide::Pr, 1, RoundEnd::Finished, Some(true), 10));
                        let _ = say.send(cchanged(newer));
                    });
                    Some(Ok(Reply::CockpitStarted {
                        run: "run-1".into(),
                        skipped: Vec::new(),
                    }))
                }
                _ => Some(Ok(Reply::Ack)),
            },
        );
        let mut child = tests_cmd(dir.path(), &["--run-scenarios"]);
        let code = ended_within(&mut child, Duration::from_secs(20));
        let (out, err) = (stdout_of(&mut child), stderr_of(&mut child));
        assert_eq!(code, Some(0), "{out}\n{err}");
        assert_eq!(
            *seen_hashes.lock().unwrap(),
            [first_hash, second_hash],
            "the stale hash, then the one read again"
        );
        assert_eq!(*read_count.lock().unwrap(), 2, "one re-read, no more");
    }

    #[test]
    fn a_second_cockpit_refusal_ends_the_command() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let shown = cview(
            cscenario(ScenarioApproval::Approved),
            MainPhase::NotCreated,
            None,
        );
        let sent = Arc::new(Mutex::new(0));
        let count = sent.clone();
        super::check_against_a_scripted_daemon::daemon_result(
            &rt,
            &clusia_core::Paths::new(dir.path()).socket(),
            move |cmd, _| match cmd {
                Request::GetTests { .. } => {
                    Some(Ok(Reply::Tests(Box::new(view(TestsPhase::Ready, None)))))
                }
                Request::GetCockpit { .. } => Some(Ok(Reply::Cockpit(Box::new(shown.clone())))),
                Request::RunCockpit { .. } => {
                    *count.lock().unwrap() += 1;
                    Some(Err(clusia_protocol::ProtocolError::new(
                        clusia_protocol::ErrorCode::InvalidState,
                        COCKPIT_CHANGED,
                    )))
                }
                _ => Some(Ok(Reply::Ack)),
            },
        );
        let mut child = tests_cmd(dir.path(), &["--run-scenarios"]);
        let code = ended_within(&mut child, Duration::from_secs(20));
        let err = stderr_of(&mut child);
        assert_eq!(code, Some(1), "{err}");
        assert!(err.contains(COCKPIT_CHANGED), "{err}");
        assert_eq!(*sent.lock().unwrap(), 2, "asked twice, never a third time");
    }

    #[test]
    fn on_main_prepares_main_with_its_own_approval_before_the_run() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let mut plan = one_step_plan("Fetch dependencies on main", None, StepState::Missing);
        plan.recipe_hash = "main-hash".into();
        let mut needs = cview(
            cscenario(ScenarioApproval::Approved),
            MainPhase::NeedsSetup,
            None,
        );
        needs.main.plan = Some(plan);
        needs.main.base = Some("b0b0b0b0b0b0".into());
        needs.main.image = Some("clusia/blog:abc".into());
        let ready = cview(
            cscenario(ScenarioApproval::Approved),
            MainPhase::Ready,
            None,
        );
        let phase = Arc::new(Mutex::new(0u8));
        let (n, r) = (needs.clone(), ready.clone());
        let asked = recording_daemon(
            dir.path(),
            &rt,
            view(TestsPhase::Ready, None),
            move |cmd, say| match cmd {
                Request::GetCockpit { .. } => {
                    let p = *phase.lock().unwrap();
                    Some(Reply::Cockpit(Box::new(if p == 0 {
                        n.clone()
                    } else {
                        r.clone()
                    })))
                }
                Request::PrepareMain {
                    main_hash, approve, ..
                } => {
                    assert_eq!(main_hash, "main-hash", "main's own hash, not the PR's");
                    assert_eq!(
                        *approve,
                        Approve::Steps(vec!["work:0".into(), STEP_TESTS.into()])
                    );
                    *phase.lock().unwrap() = 1;
                    Some(Reply::Ack)
                }
                Request::RunCockpit { on_main, .. } => {
                    assert!(*on_main);
                    assert_eq!(*phase.lock().unwrap(), 1, "main is ready before the run");
                    let (say, r) = (say.clone(), r.clone());
                    tokio::spawn(async move {
                        tokio::time::sleep(Duration::from_millis(100)).await;
                        let _ = say.send(cchanged(cview(
                            cscenario(ScenarioApproval::Approved),
                            MainPhase::Ready,
                            Some(crunning(0)),
                        )));
                        let _ =
                            say.send(cround(RunSide::Pr, 1, RoundEnd::Finished, Some(true), 10));
                        let _ =
                            say.send(cround(RunSide::Main, 1, RoundEnd::Finished, Some(true), 12));
                        let _ = say.send(cchanged(r));
                    });
                    Some(Reply::CockpitStarted {
                        run: "run-1".into(),
                        skipped: Vec::new(),
                    })
                }
                _ => Some(Reply::Ack),
            },
        );
        let mut child = tests_cmd(dir.path(), &["--run-scenarios", "--on-main", "--yes"]);
        let code = ended_within(&mut child, Duration::from_secs(20));
        let (out, err) = (stdout_of(&mut child), stderr_of(&mut child));
        assert_eq!(code, Some(0), "{out}\n{err}");
        assert!(
            err.contains("Prepare main") && err.contains("Fetch dependencies on main"),
            "{err}"
        );
        assert!(out.contains("  main round 1  passed  12 ms"), "{out}");
        let asked = asked.lock().unwrap().clone();
        let at = |needle: &str| {
            asked
                .iter()
                .position(|c| c.contains(needle))
                .unwrap_or(usize::MAX)
        };
        assert!(at("PrepareMain") < at("RunCockpit"), "{asked:?}");
    }

    #[test]
    fn a_main_change_told_before_the_read_that_shows_it_busy_is_not_lost() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let shown = |phase| cview(cscenario(ScenarioApproval::Approved), phase, None);
        let mut needs = shown(MainPhase::NeedsSetup);
        let mut plan = one_step_plan("Fetch dependencies on main", None, StepState::Missing);
        plan.recipe_hash = "main-hash".into();
        needs.main.plan = Some(plan);
        let ready = shown(MainPhase::Ready);
        let reads = Arc::new(Mutex::new(0u8));
        let asked = recording_daemon(
            dir.path(),
            &rt,
            view(TestsPhase::Ready, None),
            move |cmd, say| match cmd {
                Request::GetCockpit { .. } => {
                    let mut n = reads.lock().unwrap();
                    *n += 1;
                    // Main's job ends while the read is answered: its change is told first,
                    // and the read still shows main busy.
                    let reply = match *n {
                        1 => shown(MainPhase::NotCreated),
                        2 => {
                            let _ = say.send(cchanged(needs.clone()));
                            shown(MainPhase::Creating)
                        }
                        3 => {
                            let _ = say.send(cchanged(ready.clone()));
                            shown(MainPhase::Preparing {
                                step: "work:0".into(),
                            })
                        }
                        _ => ready.clone(),
                    };
                    Some(Reply::Cockpit(Box::new(reply)))
                }
                Request::RunCockpit { .. } => {
                    let (say, r) = (say.clone(), ready.clone());
                    tokio::spawn(async move {
                        tokio::time::sleep(Duration::from_millis(100)).await;
                        let _ = say.send(cchanged(cview(
                            cscenario(ScenarioApproval::Approved),
                            MainPhase::Ready,
                            Some(crunning(0)),
                        )));
                        let _ =
                            say.send(cround(RunSide::Pr, 1, RoundEnd::Finished, Some(true), 10));
                        let _ =
                            say.send(cround(RunSide::Main, 1, RoundEnd::Finished, Some(true), 12));
                        let _ = say.send(cchanged(r));
                    });
                    Some(Reply::CockpitStarted {
                        run: "run-1".into(),
                        skipped: Vec::new(),
                    })
                }
                _ => Some(Reply::Ack),
            },
        );
        let mut child = tests_cmd(dir.path(), &["--run-scenarios", "--on-main", "--yes"]);
        let code = ended_within(&mut child, Duration::from_secs(20));
        let (out, err) = (stdout_of(&mut child), stderr_of(&mut child));
        assert_eq!(code, Some(0), "{out}\n{err}");
        let asked = asked.lock().unwrap().clone();
        for request in ["OpenMain", "PrepareMain", "RunCockpit"] {
            assert!(asked.iter().any(|c| c.contains(request)), "{asked:?}");
        }
    }

    #[test]
    fn main_that_is_not_approved_in_the_terminal_runs_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let mut needs = cview(
            cscenario(ScenarioApproval::Approved),
            MainPhase::NeedsSetup,
            None,
        );
        needs.main.plan = Some(one_step_plan(
            "Fetch dependencies on main",
            None,
            StepState::Missing,
        ));
        let asked = recording_daemon(
            dir.path(),
            &rt,
            view(TestsPhase::Ready, None),
            move |cmd, _| match cmd {
                Request::GetCockpit { .. } => Some(Reply::Cockpit(Box::new(needs.clone()))),
                _ => Some(Reply::Ack),
            },
        );
        let mut child = tests_cmd(dir.path(), &["--run-scenarios", "--on-main"]);
        drop(child.stdin.take());
        let code = ended_within(&mut child, Duration::from_secs(20));
        let err = stderr_of(&mut child);
        assert_eq!(code, Some(1), "{err}");
        assert!(
            err.contains("Approve every step and the commands on main? [y/N]"),
            "{err}"
        );
        let asked = asked.lock().unwrap();
        assert!(
            !asked
                .iter()
                .any(|c| c.contains("PrepareMain") || c.contains("RunCockpit")),
            "{asked:?}"
        );
    }

    #[test]
    fn approving_a_scenario_prints_the_text_and_sends_the_hash_it_showed() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let shown = cview(
            cscenario(ScenarioApproval::NotApproved),
            MainPhase::NotCreated,
            None,
        );
        let approved = cview(
            cscenario(ScenarioApproval::Approved),
            MainPhase::NotCreated,
            None,
        );
        let sent: Arc<Mutex<Vec<String>>> = Arc::default();
        let log = sent.clone();
        recording_daemon(
            dir.path(),
            &rt,
            view(TestsPhase::Ready, None),
            move |cmd, _| match cmd {
                Request::GetCockpit { .. } => Some(Reply::Cockpit(Box::new(shown.clone()))),
                Request::GetScenarioScript { .. } => {
                    Some(Reply::ScenarioScript(Box::new(ScenarioScript {
                        scenario: SLUG.into(),
                        files: vec![("run.py".into(), "print('ok')\n".into())],
                        approval_hash: "approval-1".into(),
                    })))
                }
                Request::ApproveScenario { hash, .. } => {
                    log.lock().unwrap().push(hash.clone());
                    Some(Reply::Cockpit(Box::new(approved.clone())))
                }
                _ => Some(Reply::Ack),
            },
        );
        let mut child = tests_cmd(dir.path(), &["--approve-scenario", SLUG, "--yes"]);
        let code = ended_within(&mut child, Duration::from_secs(20));
        let (out, err) = (stdout_of(&mut child), stderr_of(&mut child));
        assert_eq!(code, Some(0), "{out}\n{err}");
        for line in [
            "Run this scenario?",
            "Script · run.py",
            "  print('ok')",
            "Main runs the same files from a read-only copy.",
        ] {
            assert!(err.contains(line), "{line}: {err}");
        }
        assert_eq!(
            *sent.lock().unwrap(),
            ["approval-1"],
            "the hash the text was made from"
        );
    }

    #[test]
    fn a_scenario_that_is_not_approved_at_the_terminal_sends_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let shown = cview(
            cscenario(ScenarioApproval::NotApproved),
            MainPhase::NotCreated,
            None,
        );
        let asked = recording_daemon(
            dir.path(),
            &rt,
            view(TestsPhase::Ready, None),
            move |cmd, _| match cmd {
                Request::GetCockpit { .. } => Some(Reply::Cockpit(Box::new(shown.clone()))),
                Request::GetScenarioScript { .. } => {
                    Some(Reply::ScenarioScript(Box::new(ScenarioScript {
                        scenario: SLUG.into(),
                        files: vec![("run.py".into(), "print('ok')\n".into())],
                        approval_hash: "approval-1".into(),
                    })))
                }
                _ => Some(Reply::Ack),
            },
        );
        let mut child = tests_cmd(dir.path(), &["--approve-scenario", SLUG]);
        drop(child.stdin.take());
        let code = ended_within(&mut child, Duration::from_secs(20));
        let err = stderr_of(&mut child);
        assert_eq!(code, Some(1), "{err}");
        assert!(err.contains("Not approved; nothing ran."), "{err}");
        assert!(
            !asked
                .lock()
                .unwrap()
                .iter()
                .any(|c| c.contains("ApproveScenario"))
        );
    }

    #[test]
    fn write_scenarios_waits_for_the_turn_and_prints_a_failure() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let writing = cview(
            cscenario(ScenarioApproval::NotApproved),
            MainPhase::NotCreated,
            Some(CockpitActivity::Writing {
                what: "scenarios".into(),
            }),
        );
        let mut failed = cview(
            cscenario(ScenarioApproval::NotApproved),
            MainPhase::NotCreated,
            None,
        );
        failed.failed = Some("Claude Code's scenario is not valid: title must be between 1 and 80 characters on one line".into());
        let (w, f) = (writing.clone(), failed.clone());
        let asked = recording_daemon(
            dir.path(),
            &rt,
            view(TestsPhase::Ready, None),
            move |cmd, say| match cmd {
                Request::GetCockpit { .. } => Some(Reply::Cockpit(Box::new(f.clone()))),
                Request::WriteScenarios { ask, .. } => {
                    assert_eq!(
                        *ask,
                        ScenarioAsk::Describe {
                            text: "Token endpoint is down".into()
                        }
                    );
                    let (say, w, f) = (say.clone(), w.clone(), f.clone());
                    tokio::spawn(async move {
                        tokio::time::sleep(Duration::from_millis(100)).await;
                        let _ = say.send(cchanged(w));
                        let _ = say.send(cchanged(f));
                    });
                    Some(Reply::Ack)
                }
                _ => Some(Reply::Ack),
            },
        );
        let mut child = tests_cmd(
            dir.path(),
            &["--write-scenarios", "--describe", "Token endpoint is down"],
        );
        let code = ended_within(&mut child, Duration::from_secs(20));
        let err = stderr_of(&mut child);
        assert_eq!(code, Some(1), "{err}");
        assert!(
            err.contains("Writing the scenarios failed: Claude Code's scenario is not valid"),
            "{err}"
        );
        assert!(
            asked
                .lock()
                .unwrap()
                .iter()
                .any(|c| c.contains("WriteScenarios"))
        );
    }

    #[test]
    fn the_copilot_answer_is_printed_as_plain_text_with_its_suggestions() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let idle = cview(
            cscenario(ScenarioApproval::Approved),
            MainPhase::NotCreated,
            None,
        );
        let mut busy = idle.clone();
        busy.copilot.busy = true;
        let mut answered = idle.clone();
        answered.copilot.messages = vec![
            CopilotMessage {
                id: 1,
                at: 1,
                from: CopilotFrom::Reviewer,
                item: None,
                text: "Why is p95 worse?".into(),
                suggestions: Vec::new(),
            },
            CopilotMessage {
                id: 2,
                at: 2,
                from: CopilotFrom::Agent,
                item: None,
                text: "Main reuses the token\u{202e}.\n[click](https://example.com)".into(),
                suggestions: vec![Suggestion {
                    kind: ItemKind::Bench,
                    title: "p95 of refresh".into(),
                    why: "It is the hot path\u{1b}[31m".into(),
                    function: Some("TokenStore::refresh".into()),
                }],
            },
        ];
        let (i, b, a) = (idle.clone(), busy.clone(), answered.clone());
        recording_daemon(
            dir.path(),
            &rt,
            view(TestsPhase::Ready, None),
            move |cmd, say| match cmd {
                Request::GetCockpit { .. } => Some(Reply::Cockpit(Box::new(i.clone()))),
                Request::AskCopilot { item, ask, .. } => {
                    assert_eq!(
                        *ask,
                        CopilotAsk::Free {
                            text: "Why is p95 worse?".into()
                        }
                    );
                    assert_eq!(item.as_ref().map(|i| i.id.as_str()), Some(SLUG));
                    let (say, b, a) = (say.clone(), b.clone(), a.clone());
                    tokio::spawn(async move {
                        tokio::time::sleep(Duration::from_millis(100)).await;
                        let _ = say.send(cchanged(b));
                        let _ = say.send(cchanged(a));
                    });
                    Some(Reply::Ack)
                }
                _ => Some(Reply::Ack),
            },
        );
        let mut child = tests_cmd(
            dir.path(),
            &["--copilot", "Why is p95 worse?", "--scenario", SLUG],
        );
        let code = ended_within(&mut child, Duration::from_secs(20));
        let (out, err) = (stdout_of(&mut child), stderr_of(&mut child));
        assert_eq!(code, Some(0), "{out}\n{err}");
        assert!(out.contains("Main reuses the token\\u{202e}."), "{out}");
        assert!(
            out.contains("[click](https://example.com)"),
            "plain text: {out}"
        );
        assert!(
            out.contains("Suggestion · bench: p95 of refresh — It is the hot path\\u{1b}[31m"),
            "{out}"
        );
        assert!(
            !out.contains('\u{202e}') && !out.contains('\u{1b}'),
            "{out}"
        );
    }

    #[test]
    fn as_comment_prints_the_suggested_comment() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let shown = cview(
            cscenario(ScenarioApproval::Approved),
            MainPhase::NotCreated,
            None,
        );
        recording_daemon(
            dir.path(),
            &rt,
            view(TestsPhase::Ready, None),
            move |cmd, _| match cmd {
                Request::GetCockpit { .. } => Some(Reply::Cockpit(Box::new(shown.clone()))),
                Request::GetScenarioScript { .. } => {
                    Some(Reply::ScenarioScript(Box::new(ScenarioScript {
                        scenario: SLUG.into(),
                        files: vec![("run.py".into(), "print('ok')\n".into())],
                        approval_hash: "approval-1".into(),
                    })))
                }
                _ => Some(Reply::Ack),
            },
        );
        let mut child = tests_cmd(dir.path(), &["--as-comment", SLUG]);
        let code = ended_within(&mut child, Duration::from_secs(20));
        let (out, err) = (stdout_of(&mut child), stderr_of(&mut child));
        assert_eq!(code, Some(0), "{out}\n{err}");
        assert!(
            out.starts_with(
                "Suggested test: Two requests refresh at once\n\nOnly one exchange may happen."
            ),
            "{out}"
        );
        assert!(out.contains("run.py:\n```\nprint('ok')\n```"), "{out}");
    }

    fn cload() -> clusia_core::load::LoadView {
        clusia_core::load::LoadView {
            slug: "mint-tokens".into(),
            title: "Mint\u{202e} tokens".into(),
            endpoint: "POST /oauth/token".into(),
            method: clusia_core::system::HttpMethod::Post,
            path: "/oauth/token".into(),
            port: "api".into(),
            headers: Default::default(),
            body: None,
            params: Default::default(),
            inputs: Vec::new(),
            mode: clusia_core::load::LoadMode::Closed,
            connections: 10,
            secs: 1,
            warmup_secs: 0,
            rounds: 1,
            edited: false,
            support: ItemSupport::Ready,
            input_hash: "i".into(),
            last: None,
            comparison: None,
            status: String::new(),
            hash: "load-hash".into(),
        }
    }

    fn lround(side: RunSide) -> ServerMessage {
        let mut metrics = std::collections::BTreeMap::new();
        metrics.insert(Metric::P95, 41_200_000);
        metrics.insert(Metric::RequestsPerSec, 812_400);
        event(Event::CockpitRound {
            pr: pr(),
            run: "run-1".into(),
            result: Box::new(RoundResult {
                item: ItemRef {
                    kind: ItemKind::Load,
                    id: "mint-tokens".into(),
                },
                side,
                round: 1,
                sha: "9be1d07".into(),
                passed: None,
                end: RoundEnd::Finished,
                exit_code: None,
                metrics,
                outputs: Default::default(),
                errors: Vec::new(),
                message: None,
                tail: String::new(),
                took_ms: 1000,
                at: 1,
            }),
        })
    }

    #[test]
    fn run_load_on_main_streams_the_rounds_and_exits_1_when_worse() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let mut before = cview(
            cscenario(ScenarioApproval::Approved),
            MainPhase::Ready,
            None,
        );
        before.loads = vec![cload()];
        let mut after = before.clone();
        let side = |freshness| SideView {
            freshness,
            sha: "9be1d07".into(),
            rounds: 1,
            pass: None,
            series: Series::default(),
            errors: Vec::new(),
            outputs: Default::default(),
            stopped: false,
        };
        let verdict = Verdict::Worse {
            metrics: vec![Metric::P95],
        };
        after.loads[0].comparison = Some(ComparisonView {
            run: "run-1".into(),
            pr: side(Freshness::Current),
            main: side(Freshness::Current),
            rows: Vec::new(),
            line: verdict_line(&verdict),
            verdict,
            exercises: None,
            outcome: CompareOutcome::Done,
            at: 1,
        });
        let mut running = before.clone();
        running.activity = Some(CockpitActivity::Running {
            run: "run-1".into(),
            item: ItemRef {
                kind: ItemKind::Load,
                id: "mint-tokens".into(),
            },
            side: RunSide::Pr,
            round: 1,
            rounds: 1,
            done_items: 0,
            total_items: 1,
        });
        let asked = recording_daemon(
            dir.path(),
            &rt,
            view(TestsPhase::Ready, None),
            move |cmd, say| match cmd {
                Request::GetCockpit { .. } => Some(Reply::Cockpit(Box::new(before.clone()))),
                Request::RunCockpit { .. } => {
                    let (say, running, after) = (say.clone(), running.clone(), after.clone());
                    tokio::spawn(async move {
                        tokio::time::sleep(Duration::from_millis(150)).await;
                        let _ = say.send(cchanged(running));
                        let _ = say.send(lround(RunSide::Pr));
                        let _ = say.send(lround(RunSide::Main));
                        let _ = say.send(cchanged(after));
                    });
                    Some(Reply::CockpitStarted {
                        run: "run-1".into(),
                        skipped: Vec::new(),
                    })
                }
                _ => Some(Reply::Ack),
            },
        );
        let mut child = tests_cmd(dir.path(), &["--run-load", "mint-tokens", "--on-main"]);
        let code = ended_within(&mut child, Duration::from_secs(20));
        let (out, err) = (stdout_of(&mut child), stderr_of(&mut child));
        assert_eq!(code, Some(1), "{out}\n{err}");
        assert!(
            out.contains("round 1/1 · this PR · p95 41.2 ms · "),
            "{out}"
        );
        assert!(out.contains("round 1/1 · main · p95 41.2 ms · "), "{out}");
        assert!(out.contains("Mint\\u{202e} tokens"), "{out}");
        assert!(!out.contains('\u{202e}'), "{out}");
        assert!(err.contains("worse than main"), "{err}");
        let asked = asked.lock().unwrap();
        let run = asked.iter().find(|c| c.starts_with("RunCockpit")).unwrap();
        assert!(run.contains("kind: Load"), "{run}");
        assert!(run.contains("on_main: true"), "{run}");
        assert!(run.contains("seen: \"load-hash\""), "{run}");
        assert!(
            asked
                .iter()
                .all(|c| !c.starts_with("OpenMain") && !c.starts_with("PrepareMain")),
            "a load run never prepares main: {asked:?}"
        );
    }

    #[test]
    fn run_load_on_main_with_yes_prepares_main_first_and_says_how_to_start_its_system() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let mut plan = one_step_plan("Fetch dependencies on main", None, StepState::Missing);
        plan.recipe_hash = "main-hash".into();
        let mut needs = cview(
            cscenario(ScenarioApproval::Approved),
            MainPhase::NeedsSetup,
            None,
        );
        needs.main.plan = Some(plan);
        needs.loads = vec![cload()];
        let mut ready = cview(
            cscenario(ScenarioApproval::Approved),
            MainPhase::Ready,
            None,
        );
        ready.loads = vec![cload()];
        let phase = Arc::new(Mutex::new(0u8));
        let asked: Arc<Mutex<Vec<String>>> = Arc::default();
        let seen = asked.clone();
        super::check_against_a_scripted_daemon::daemon_result(
            &rt,
            &clusia_core::Paths::new(dir.path()).socket(),
            move |cmd, _| {
                seen.lock().unwrap().push(format!("{cmd:?}"));
                match cmd {
                    Request::GetTests { .. } => {
                        Some(Ok(Reply::Tests(Box::new(view(TestsPhase::Ready, None)))))
                    }
                    Request::GetCockpit { .. } => {
                        let p = *phase.lock().unwrap();
                        Some(Ok(Reply::Cockpit(Box::new(if p == 0 {
                            needs.clone()
                        } else {
                            ready.clone()
                        }))))
                    }
                    Request::PrepareMain { main_hash, .. } => {
                        assert_eq!(main_hash, "main-hash");
                        *phase.lock().unwrap() = 1;
                        Some(Ok(Reply::Ack))
                    }
                    // Main is ready, but its system was never started.
                    Request::RunCockpit { .. } => Some(Err(clusia_protocol::ProtocolError::new(
                        clusia_protocol::ErrorCode::InvalidState,
                        clusia_core::load::LOAD_NEEDS_MAIN,
                    ))),
                    _ => Some(Ok(Reply::Ack)),
                }
            },
        );
        let mut child = tests_cmd(
            dir.path(),
            &["--run-load", "mint-tokens", "--on-main", "--yes"],
        );
        let code = ended_within(&mut child, Duration::from_secs(20));
        let (out, err) = (stdout_of(&mut child), stderr_of(&mut child));
        assert_eq!(code, Some(1), "{out}\n{err}");
        assert!(
            err.contains("Start main's system first: clusia system start acme/widgets#7 --main"),
            "{err}"
        );
        let asked = asked.lock().unwrap().clone();
        let at = |needle: &str| {
            asked
                .iter()
                .position(|c| c.starts_with(needle))
                .unwrap_or(usize::MAX)
        };
        assert!(at("PrepareMain") < at("RunCockpit"), "{asked:?}");
    }

    #[test]
    fn write_loads_asks_for_one_endpoint_and_waits_for_the_turn() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let mut shown = cview(
            cscenario(ScenarioApproval::Approved),
            MainPhase::NotCreated,
            None,
        );
        shown.loads = vec![cload()];
        let mut writing = shown.clone();
        writing.activity = Some(CockpitActivity::Writing {
            what: "loads".into(),
        });
        let asked = recording_daemon(
            dir.path(),
            &rt,
            view(TestsPhase::Ready, None),
            move |cmd, say| match cmd {
                Request::GetCockpit { .. } => Some(Reply::Cockpit(Box::new(shown.clone()))),
                Request::WriteLoads { .. } => {
                    let (say, writing, shown) = (say.clone(), writing.clone(), shown.clone());
                    tokio::spawn(async move {
                        tokio::time::sleep(Duration::from_millis(100)).await;
                        let _ = say.send(cchanged(writing));
                        let _ = say.send(cchanged(shown));
                    });
                    Some(Reply::Ack)
                }
                _ => Some(Reply::Ack),
            },
        );
        let mut child = tests_cmd(
            dir.path(),
            &["--write-loads", "--endpoint", "POST /oauth/token"],
        );
        let code = ended_within(&mut child, Duration::from_secs(20));
        let (out, err) = (stdout_of(&mut child), stderr_of(&mut child));
        assert_eq!(code, Some(0), "{out}\n{err}");
        assert!(out.contains("LOAD · THIS PR VS MAIN · 1"), "{out}");
        assert!(
            out.contains(
                "  mint-tokens  POST /oauth/token · 10 connections · as fast as it goes · not run"
            ),
            "{out}"
        );
        let asked = asked.lock().unwrap();
        let write = asked.iter().find(|c| c.starts_with("WriteLoads")).unwrap();
        assert!(
            write.contains("Endpoint { endpoint: \"POST /oauth/token\" }"),
            "{write}"
        );
    }
}

mod system_against_a_scripted_daemon {
    use std::collections::BTreeMap;
    use std::path::Path;
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use clusia_core::PrRef;
    use clusia_core::cockpit::RunSide;
    use clusia_core::system::*;
    use clusia_core::tests::{
        PlanStep, RECIPE_CHANGED, SetupPlan, StepPlace, StepState, TestsPhase, TestsView,
    };
    use clusia_protocol::{
        Command as Request, ErrorCode, Event, ProtocolError, Reply, ServerMessage,
    };
    use tokio::sync::mpsc::UnboundedSender;

    use super::check_against_a_scripted_daemon::{
        daemon_result, ended_within, interrupt, stderr_of, stdout_of,
    };
    use super::tests_against_a_scripted_daemon::view as tests_view;

    type Say = UnboundedSender<ServerMessage>;
    type Answer = Option<Result<Reply, ProtocolError>>;

    fn pr() -> PrRef {
        "acme/widgets#7".parse().unwrap()
    }

    fn ok(reply: Reply) -> Answer {
        Some(Ok(reply))
    }

    fn refused(text: &str) -> Answer {
        Some(Err(ProtocolError::new(ErrorCode::InvalidState, text)))
    }

    fn endpoint(method: HttpMethod, path: &str, why: &str, curl: &str) -> EndpointView {
        let endpoint = Endpoint {
            method,
            path: path.into(),
            port: "api".into(),
            why: why.into(),
            new: false,
            headers: BTreeMap::new(),
            body: None,
            params: BTreeMap::new(),
        };
        EndpointView {
            id: endpoint.id(),
            endpoint,
            curl: Some(curl.into()),
            last: None,
        }
    }

    /// A system view in `state`, with the ports, spec, endpoints and processes of a running one.
    fn sview(state: SystemState) -> SystemView {
        let mut v = SystemView::new("9be1d07");
        v.support = SystemSupport::Ready;
        v.state = state;
        v.started_head = Some("9be1d07".into());
        v.running_since = Some(1_000_000);
        v.ports = vec![PortView {
            name: "api".into(),
            port: 8080,
            path: "/".into(),
            host_port: Some(49152),
            url: Some("http://127.0.0.1:49152/".into()),
        }];
        v.health = Some(HealthCheck {
            ok: true,
            result: "200".into(),
            at: 1,
            failing_since: None,
        });
        v.spec = Some(SystemSpecView {
            start: "cargo run -q".into(),
            note: None,
            ports: vec![SystemPort {
                name: "api".into(),
                port: 8080,
                path: "/".into(),
            }],
            health: Some("GET /health on api".into()),
            health_timeout_secs: Some(60),
            services: Vec::new(),
            env: BTreeMap::new(),
        });
        v.endpoints = EndpointsView {
            list: vec![
                endpoint(
                    HttpMethod::Post,
                    "/oauth/token",
                    "Refresh goes through the queue.",
                    "curl -s -X POST http://127.0.0.1:49152/oauth/token",
                ),
                endpoint(
                    HttpMethod::Get,
                    "/oauth/status",
                    "New status route.",
                    "curl -s http://127.0.0.1:49152/oauth/status",
                ),
            ],
            written_head: Some("9be1d07".into()),
            ..EndpointsView::default()
        };
        v.processes = vec![
            ProcessView {
                id: "start".into(),
                label: "api".into(),
                last: 2,
                log: None,
            },
            ProcessView {
                id: "service:postgres".into(),
                label: "postgres".into(),
                last: 1,
                log: None,
            },
        ];
        v
    }

    fn starting(stage: StartStage) -> SystemView {
        sview(SystemState::Starting { stage })
    }

    fn failed_view() -> SystemView {
        let mut v = sview(SystemState::Failed);
        v.failure = Some(SystemFailure {
            command: "docker create".into(),
            place: StepPlace::Container,
            exit_code: Some(125),
            message: "no such image".into(),
            process: None,
            tail: "first line\nlast line\n".into(),
        });
        v
    }

    fn plan_step(id: &str, state: StepState) -> PlanStep {
        PlanStep {
            id: id.into(),
            title: format!("Step {id}"),
            command: "true".into(),
            place: StepPlace::Container,
            network: false,
            hint: None,
            state,
            approved: false,
            tail: None,
        }
    }

    /// A setup plan with a SYSTEM section: `approved` is both the plan's `ready` and the
    /// system's `approved`.
    fn plan(approved: bool) -> SetupPlan {
        SetupPlan {
            recipe_hash: "h1".into(),
            steps: vec![plan_step("image", StepState::Done)],
            commands: Vec::new(),
            commands_approved: approved,
            ready: approved,
            blocked: None,
            system: Some(SystemPlan {
                steps: if approved {
                    Vec::new()
                } else {
                    vec![plan_step("system:forwarder", StepState::Missing)]
                },
                start: "cargo run -q".into(),
                health: Some("GET /health on api · up to 60 s".into()),
                ports: vec![SystemPort {
                    name: "api".into(),
                    port: 8080,
                    path: "/".into(),
                }],
                env: BTreeMap::new(),
                services: Vec::new(),
                network: false,
                endpoints: vec!["POST /oauth/token".into()],
                approved,
                blocked: None,
            }),
        }
    }

    fn changed(view: SystemView) -> ServerMessage {
        ServerMessage::Event {
            topic: "tests".into(),
            event: Event::SystemChanged {
                pr: pr(),
                view: Box::new(view),
            },
        }
    }

    /// Tells each view in turn, `gap` apart, on a task of the daemon's runtime.
    fn tell(say: &Say, gap: u64, views: Vec<SystemView>) {
        let say = say.clone();
        tokio::spawn(async move {
            for view in views {
                tokio::time::sleep(Duration::from_millis(gap)).await;
                let _ = say.send(changed(view));
            }
        });
    }

    /// The commands the scripted daemon got, as their Debug text.
    type Asked = Arc<Mutex<Vec<String>>>;
    type Tests = Arc<Mutex<TestsView>>;

    fn tests_of(plan: SetupPlan) -> Tests {
        Arc::new(Mutex::new(tests_view(TestsPhase::Ready, Some(plan))))
    }

    /// Records every request, answers `GetTests` with `tests`, `Subscribe` and `OpenReview`
    /// with an `Ack`, and leaves the rest to `then`.
    fn scripted(
        dir: &Path,
        rt: &tokio::runtime::Runtime,
        tests: Tests,
        mut then: impl FnMut(&Request, &Say) -> Answer + Send + 'static,
    ) -> Asked {
        let asked: Asked = Arc::default();
        let seen = asked.clone();
        daemon_result(
            rt,
            &clusia_core::Paths::new(dir).socket(),
            move |cmd, say| {
                seen.lock().unwrap().push(format!("{cmd:?}"));
                match cmd {
                    Request::GetTests { .. } => {
                        ok(Reply::Tests(Box::new(tests.lock().unwrap().clone())))
                    }
                    Request::Subscribe { .. } | Request::OpenReview { .. } => ok(Reply::Ack),
                    other => then(other, say),
                }
            },
        );
        asked
    }

    fn system_cmd_with(home: &Path, globals: &[&str], args: &[&str]) -> std::process::Child {
        std::process::Command::new(env!("CARGO_BIN_EXE_clusia"))
            .arg("--home")
            .arg(home)
            .args(globals)
            .arg("system")
            .args(args)
            .env("CLUSIA_CLAUDE_BIN", "/nonexistent/claude")
            .env("CLUSIA_CODEX_BIN", "/nonexistent/codex")
            .env("CLUSIA_DOCKER_BIN", "/nonexistent/docker")
            .env("CLUSIA_SANDBOX_EXEC_BIN", "/nonexistent/sandbox-exec")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap()
    }

    fn system_cmd(home: &Path, args: &[&str]) -> std::process::Child {
        system_cmd_with(home, &[], args)
    }

    const WAIT: Duration = Duration::from_secs(20);

    /// What a finished child said.
    struct Done {
        code: Option<i32>,
        out: String,
        err: String,
    }

    fn finish(mut child: std::process::Child) -> Done {
        let code = ended_within(&mut child, WAIT);
        Done {
            code,
            out: stdout_of(&mut child),
            err: stderr_of(&mut child),
        }
    }

    /// The names of the requests that start with one of `names`, in the order they came.
    fn names(asked: &Asked, wanted: &[&str]) -> Vec<String> {
        asked
            .lock()
            .unwrap()
            .iter()
            .filter_map(|c| {
                let name = c.split([' ', '{']).next().unwrap_or("");
                wanted.contains(&name).then(|| name.to_string())
            })
            .collect()
    }

    fn sent(asked: &Asked, name: &str) -> Vec<String> {
        asked
            .lock()
            .unwrap()
            .iter()
            .filter(|c| c.starts_with(name))
            .cloned()
            .collect()
    }

    /// Waits until the daemon got a request that starts with `name`.
    fn wait_for(asked: &Asked, name: &str) {
        let give_up = Instant::now() + Duration::from_secs(20);
        while Instant::now() < give_up {
            if !sent(asked, name).is_empty() {
                return;
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        panic!("the daemon never got {name}");
    }

    #[test]
    fn start_asks_prepares_and_starts_kept_then_exits_0_when_running() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let asked = scripted(
            dir.path(),
            &rt,
            tests_of(plan(false)),
            |cmd, say| match cmd {
                Request::StartSystem { .. } => {
                    // The daemon keeps what a terminal start asked to keep.
                    let mut running = sview(SystemState::Running);
                    running.keep = true;
                    tell(
                        say,
                        100,
                        vec![
                            starting(StartStage::Start),
                            starting(StartStage::Health),
                            running,
                        ],
                    );
                    ok(Reply::System(Box::new(starting(StartStage::Services))))
                }
                _ => ok(Reply::Ack),
            },
        );
        let done = finish(system_cmd(
            dir.path(),
            &["start", "acme/widgets#7", "--yes"],
        ));
        assert_eq!(done.code, Some(0), "{}", done.err);
        assert_eq!(
            names(&asked, &["GetTests", "PrepareTests", "StartSystem"]),
            ["GetTests", "PrepareTests", "GetTests", "StartSystem"]
        );
        let prepare = &sent(&asked, "PrepareTests")[0];
        assert!(prepare.contains("recipe_hash: \"h1\""), "{prepare}");
        assert!(
            prepare.contains("Steps([\"system:forwarder\", \"tests\", \"system\"])"),
            "{prepare}"
        );
        let start = &sent(&asked, "StartSystem")[0];
        assert!(start.contains("side: Pr"), "{start}");
        assert!(start.contains("recipe_hash: \"h1\""), "{start}");
        assert!(start.contains("keep: true"), "{start}");
        let at = |needle: &str| {
            done.err
                .find(needle)
                .unwrap_or_else(|| panic!("{needle} missing: {}", done.err))
        };
        assert!(at("Starting · services…") < at("Starting · start command…"));
        assert!(at("Starting · start command…") < at("Starting · waiting for health…"));
        assert!(
            done.err.contains("SYSTEM · IN THE CONTAINER"),
            "{}",
            done.err
        );
        for expected in [
            "Running · healthy · up",
            "  api  :8080 → 127.0.0.1:49152",
            "    http://127.0.0.1:49152/",
            "Outbound network off for this review",
            STOPS_WHEN_KEPT,
        ] {
            assert!(done.out.contains(expected), "{expected}\n{}", done.out);
        }
    }

    #[test]
    fn a_start_that_approved_a_new_recipe_restarts_a_system_running_the_old_one() {
        for prepared in [true, false] {
            let dir = tempfile::tempdir().unwrap();
            let rt = tokio::runtime::Runtime::new().unwrap();
            let asked = scripted(
                dir.path(),
                &rt,
                tests_of(plan(!prepared)),
                |cmd, say| match cmd {
                    Request::StartSystem { .. } => {
                        let mut older = sview(SystemState::Running);
                        older.note = Some(OLDER_RECIPE_TEXT.into());
                        ok(Reply::System(Box::new(older)))
                    }
                    Request::RestartSystem { .. } => {
                        tell(
                            say,
                            100,
                            vec![starting(StartStage::Start), sview(SystemState::Running)],
                        );
                        ok(Reply::System(Box::new(sview(SystemState::Stopping))))
                    }
                    _ => ok(Reply::Ack),
                },
            );
            let done = finish(system_cmd(
                dir.path(),
                &["start", "acme/widgets#7", "--yes"],
            ));
            assert_eq!(done.code, Some(0), "{}", done.err);
            let restarts = sent(&asked, "RestartSystem");
            if prepared {
                assert_eq!(restarts.len(), 1, "{:?}", asked.lock().unwrap());
                assert!(restarts[0].contains("recipe_hash: \"h1\""), "{restarts:?}");
                assert!(done.out.contains("Running"), "{}", done.out);
            } else {
                // Nothing was approved now: the system is left as it is, with its note.
                assert!(restarts.is_empty(), "{restarts:?}");
            }
        }
    }

    #[test]
    fn start_sets_up_again_when_a_system_step_is_not_done() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let mut gone = plan(true);
        gone.system.as_mut().unwrap().steps =
            vec![plan_step("system:forwarder", StepState::Missing)];
        let asked = scripted(dir.path(), &rt, tests_of(gone), |cmd, _| match cmd {
            Request::StartSystem { .. } => ok(Reply::System(Box::new(sview(SystemState::Running)))),
            _ => ok(Reply::Ack),
        });
        let done = finish(system_cmd(
            dir.path(),
            &["start", "acme/widgets#7", "--yes"],
        ));
        assert_eq!(done.code, Some(0), "{}", done.err);
        assert_eq!(
            names(&asked, &["PrepareTests", "StartSystem"]),
            ["PrepareTests", "StartSystem"]
        );
    }

    #[test]
    fn start_with_no_system_section_says_so_and_asks_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let mut without = plan(true);
        without.system = None;
        let asked = scripted(dir.path(), &rt, tests_of(without), |_, _| ok(Reply::Ack));
        let done = finish(system_cmd(
            dir.path(),
            &["start", "acme/widgets#7", "--yes"],
        ));
        assert_eq!(done.code, Some(1), "{}", done.err);
        assert!(
            done.err.contains("This recipe has no [system] section"),
            "{}",
            done.err
        );
        assert!(names(&asked, &["PrepareTests", "StartSystem"]).is_empty());
    }

    #[test]
    fn start_without_a_recipe_says_to_generate_first() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let tests: Tests = Arc::new(Mutex::new(tests_view(TestsPhase::NotGenerated, None)));
        let asked = scripted(dir.path(), &rt, tests, |_, _| ok(Reply::Ack));
        let done = finish(system_cmd(
            dir.path(),
            &["start", "acme/widgets#7", "--yes"],
        ));
        assert_eq!(done.code, Some(1), "{}", done.err);
        assert!(
            done.err.contains(
                "There is no recipe yet; run clusia tests acme/widgets#7 --generate first"
            ),
            "{}",
            done.err
        );
        assert!(names(&asked, &["PrepareTests", "StartSystem"]).is_empty());
    }

    #[test]
    fn start_without_yes_and_a_no_answer_runs_nothing() {
        use std::io::Write;
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let asked = scripted(dir.path(), &rt, tests_of(plan(false)), |_, _| {
            ok(Reply::Ack)
        });
        let mut child = system_cmd(dir.path(), &["start", "acme/widgets#7"]);
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(b"n\n").unwrap();
        drop(stdin);
        let done = finish(child);
        assert_eq!(done.code, Some(1), "{}", done.err);
        assert!(
            done.err.contains("Setup not approved; nothing ran."),
            "{}",
            done.err
        );
        assert!(
            done.err
                .contains("Approve the setup, the system and its test commands? [y/N]"),
            "{}",
            done.err
        );
        assert!(names(&asked, &["PrepareTests", "StartSystem"]).is_empty());
    }

    #[test]
    fn start_exits_1_when_failed_and_prints_the_block() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        scripted(
            dir.path(),
            &rt,
            tests_of(plan(true)),
            |cmd, say| match cmd {
                Request::StartSystem { .. } => {
                    tell(say, 100, vec![failed_view()]);
                    ok(Reply::System(Box::new(starting(StartStage::Start))))
                }
                _ => ok(Reply::Ack),
            },
        );
        let done = finish(system_cmd(
            dir.path(),
            &["start", "acme/widgets#7", "--yes"],
        ));
        assert_eq!(done.code, Some(1), "{}", done.err);
        for expected in [
            "WHAT RAN",
            "  command  docker create",
            "  exit     125",
            "    last line",
        ] {
            assert!(done.out.contains(expected), "{expected}\n{}", done.out);
        }
    }

    #[test]
    fn start_exits_124_when_unhealthy_and_says_it_is_still_running() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let asked = scripted(
            dir.path(),
            &rt,
            tests_of(plan(true)),
            |cmd, say| match cmd {
                Request::StartSystem { .. } => {
                    let mut unhealthy = sview(SystemState::Unhealthy);
                    unhealthy.health = Some(HealthCheck {
                        ok: false,
                        result: "503".into(),
                        at: 2,
                        failing_since: Some(1),
                    });
                    tell(say, 100, vec![unhealthy]);
                    ok(Reply::System(Box::new(starting(StartStage::Health))))
                }
                _ => ok(Reply::Ack),
            },
        );
        let done = finish(system_cmd(
            dir.path(),
            &["start", "acme/widgets#7", "--yes"],
        ));
        assert_eq!(done.code, Some(124), "{}", done.err);
        assert!(
            done.out
                .contains("GET /health on api answered 503 for 60 s."),
            "{}",
            done.out
        );
        assert!(
            done.out.contains("The system is still running."),
            "{}",
            done.out
        );
        assert!(sent(&asked, "StopSystem").is_empty());
    }

    #[test]
    fn system_start_exits_130_when_interrupted() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let asked = scripted(dir.path(), &rt, tests_of(plan(true)), |cmd, _| match cmd {
            Request::StartSystem { .. } => ok(Reply::System(Box::new(starting(StartStage::Start)))),
            Request::StopSystem { .. } => ok(Reply::System(Box::new(sview(SystemState::Stopping)))),
            _ => ok(Reply::Ack),
        });
        let mut child = system_cmd(dir.path(), &["start", "acme/widgets#7", "--yes"]);
        wait_for(&asked, "StartSystem");
        std::thread::sleep(Duration::from_millis(300));
        interrupt(&child);
        let code = ended_within(&mut child, WAIT);
        let err = stderr_of(&mut child);
        assert_eq!(code, Some(130), "{err}");
        assert!(err.contains("Starting · start command…"), "{err}");
        assert!(err.contains("Stopped the system."), "{err}");
        let stop = &sent(&asked, "StopSystem");
        assert_eq!(stop.len(), 1, "{stop:?}");
        assert!(stop[0].contains("side: Pr"), "{stop:?}");
        assert!(sent(&asked, "StopTests").is_empty());
    }

    #[test]
    fn a_second_ctrl_c_exits_at_once() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let asked = scripted(dir.path(), &rt, tests_of(plan(true)), |cmd, _| match cmd {
            Request::StartSystem { .. } => ok(Reply::System(Box::new(starting(StartStage::Start)))),
            Request::StopSystem { .. } => None,
            _ => ok(Reply::Ack),
        });
        let mut child = system_cmd(dir.path(), &["start", "acme/widgets#7", "--yes"]);
        wait_for(&asked, "StartSystem");
        std::thread::sleep(Duration::from_millis(300));
        interrupt(&child);
        wait_for(&asked, "StopSystem");
        std::thread::sleep(Duration::from_millis(500));
        interrupt(&child);
        let code = ended_within(&mut child, Duration::from_secs(3));
        let err = stderr_of(&mut child);
        assert_eq!(code, Some(130), "{err}");
        assert!(err.contains("The daemon did not answer"), "{err}");
    }

    #[test]
    fn a_ctrl_c_before_anything_started_stops_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let asked: Asked = Arc::default();
        let seen = asked.clone();
        daemon_result(
            &rt,
            &clusia_core::Paths::new(dir.path()).socket(),
            move |cmd, _| {
                seen.lock().unwrap().push(format!("{cmd:?}"));
                match cmd {
                    Request::GetTests { .. } => None,
                    _ => ok(Reply::Ack),
                }
            },
        );
        let mut child = system_cmd(dir.path(), &["start", "acme/widgets#7", "--yes"]);
        wait_for(&asked, "GetTests");
        std::thread::sleep(Duration::from_millis(300));
        interrupt(&child);
        let code = ended_within(&mut child, WAIT);
        let err = stderr_of(&mut child);
        assert_eq!(code, Some(130), "{err}");
        assert!(err.contains("Interrupted: nothing ran."), "{err}");
        assert!(sent(&asked, "StopSystem").is_empty());
    }

    #[test]
    fn restart_never_asks_for_the_plan_and_a_refusal_exits_1() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let asked = scripted(dir.path(), &rt, tests_of(plan(true)), |cmd, _| match cmd {
            Request::RestartSystem { .. } => refused(SYSTEM_NOT_APPROVED),
            _ => ok(Reply::Ack),
        });
        let done = finish(system_cmd(dir.path(), &["restart", "acme/widgets#7"]));
        assert_eq!(done.code, Some(1), "{}", done.err);
        assert!(
            done.err
                .contains("Approve the system in the setup plan first"),
            "{}",
            done.err
        );
        assert!(sent(&asked, "PrepareTests").is_empty());

        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let asked = scripted(
            dir.path(),
            &rt,
            tests_of(plan(true)),
            |cmd, say| match cmd {
                Request::RestartSystem { .. } => {
                    tell(
                        say,
                        100,
                        vec![starting(StartStage::Start), sview(SystemState::Running)],
                    );
                    ok(Reply::System(Box::new(sview(SystemState::Stopping))))
                }
                _ => ok(Reply::Ack),
            },
        );
        let done = finish(system_cmd(dir.path(), &["restart", "acme/widgets#7"]));
        assert_eq!(done.code, Some(0), "{}", done.err);
        assert!(done.err.contains("Stopping…"), "{}", done.err);
        let restart = &sent(&asked, "RestartSystem")[0];
        assert!(restart.contains("side: Pr"), "{restart}");
        assert!(restart.contains("recipe_hash: \"h1\""), "{restart}");
        assert!(sent(&asked, "PrepareTests").is_empty());
    }

    #[test]
    fn stop_waits_for_stopped_and_prints_why() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        scripted(
            dir.path(),
            &rt,
            tests_of(plan(true)),
            |cmd, say| match cmd {
                Request::StopSystem { .. } => {
                    tell(
                        say,
                        100,
                        vec![sview(SystemState::Stopped {
                            why: StopWhy::Reviewer,
                        })],
                    );
                    ok(Reply::System(Box::new(sview(SystemState::Stopping))))
                }
                _ => ok(Reply::Ack),
            },
        );
        let done = finish(system_cmd(dir.path(), &["stop", "acme/widgets#7"]));
        assert_eq!(done.code, Some(0), "{}", done.err);
        assert_eq!(done.out.trim(), "Stopped");

        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        scripted(dir.path(), &rt, tests_of(plan(true)), |cmd, _| match cmd {
            Request::StopSystem { .. } => {
                ok(Reply::System(Box::new(sview(SystemState::Stopped {
                    why: StopWhy::ReviewClosed,
                }))))
            }
            _ => ok(Reply::Ack),
        });
        let done = finish(system_cmd(dir.path(), &["stop", "acme/widgets#7"]));
        assert_eq!(done.code, Some(0), "{}", done.err);
        assert_eq!(done.out.trim(), "Stopped when the review closed");

        // Never told Stopped: still waiting. The 60 s limit is `STOP_WAIT_SECS`.
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        scripted(dir.path(), &rt, tests_of(plan(true)), |cmd, _| match cmd {
            Request::StopSystem { .. } => ok(Reply::System(Box::new(sview(SystemState::Stopping)))),
            _ => ok(Reply::Ack),
        });
        let mut child = system_cmd(dir.path(), &["stop", "acme/widgets#7"]);
        std::thread::sleep(Duration::from_secs(2));
        assert!(
            child.try_wait().unwrap().is_none(),
            "it gave up on the stop early"
        );
        let _ = child.kill();
        let _ = child.wait();
    }

    #[test]
    fn status_exits_by_state_and_prints_json_with_the_global_flag() {
        for (state, code, title) in [
            (SystemState::Running, 0, "Running"),
            (SystemState::Unhealthy, 1, "Unhealthy"),
            (SystemState::Failed, 1, "Failed"),
            (SystemState::NotStarted, 4, "Not started"),
            (
                SystemState::Stopped {
                    why: StopWhy::AppQuit,
                },
                4,
                "Stopped",
            ),
            (SystemState::Stopping, 4, "Stopping…"),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let rt = tokio::runtime::Runtime::new().unwrap();
            let asked = scripted(
                dir.path(),
                &rt,
                tests_of(plan(true)),
                move |cmd, _| match cmd {
                    Request::GetSystem { .. } => ok(Reply::System(Box::new(sview(state)))),
                    _ => ok(Reply::Ack),
                },
            );
            let done = finish(system_cmd(dir.path(), &["status", "acme/widgets#7"]));
            assert_eq!(done.code, Some(code), "{state:?}: {}", done.err);
            assert!(done.out.starts_with(title), "{state:?}: {}", done.out);
            let all = asked.lock().unwrap().clone();
            assert_eq!(all.len(), 1, "status reads and nothing else: {all:?}");
            assert!(all[0].starts_with("GetSystem"), "{all:?}");
        }
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        scripted(dir.path(), &rt, tests_of(plan(true)), |cmd, _| match cmd {
            Request::GetSystem { .. } => ok(Reply::System(Box::new(sview(SystemState::Running)))),
            _ => ok(Reply::Ack),
        });
        let done = finish(system_cmd_with(
            dir.path(),
            &["--json"],
            &["status", "acme/widgets#7"],
        ));
        assert_eq!(done.code, Some(0), "{}", done.err);
        let json: serde_json::Value = serde_json::from_str(done.out.trim()).unwrap();
        assert_eq!(json["state"], "running");
    }

    /// A daemon whose system has two processes and whose tails are `a b` and `p`; with `events`
    /// it then tells the log events the follow test reads, and `Stopped`.
    fn log_daemon(dir: &Path, rt: &tokio::runtime::Runtime, events: bool) -> Asked {
        scripted(dir, rt, tests_of(plan(true)), move |cmd, say| match cmd {
            Request::GetSystem { .. } => ok(Reply::System(Box::new(sview(SystemState::Running)))),
            Request::GetSystemLogs { process, .. } => {
                let tail = if process == "start" {
                    LogTail {
                        process: process.clone(),
                        first: 1,
                        lines: vec!["a".into(), "b".into()],
                    }
                } else {
                    if events {
                        let say = say.clone();
                        tokio::spawn(async move {
                            let logs = |first: u64, lines: &[&str]| ServerMessage::Event {
                                topic: "tests".into(),
                                event: Event::SystemLogs {
                                    pr: pr(),
                                    side: RunSide::Pr,
                                    process: "start".into(),
                                    first,
                                    lines: lines.iter().map(|l| l.to_string()).collect(),
                                    skipped: 0,
                                },
                            };
                            tokio::time::sleep(Duration::from_millis(150)).await;
                            let _ = say.send(logs(3, &["c"]));
                            let _ = say.send(logs(6, &["f"]));
                            let _ = say.send(logs(6, &["f", "g"]));
                            let _ = say.send(changed(sview(SystemState::Stopped {
                                why: StopWhy::Reviewer,
                            })));
                        });
                    }
                    LogTail {
                        process: process.clone(),
                        first: 1,
                        lines: vec!["p".into()],
                    }
                };
                ok(Reply::SystemLogs(Box::new(tail)))
            }
            _ => ok(Reply::Ack),
        })
    }

    #[test]
    fn logs_print_every_process_prefixed_and_follow_fills_gaps_without_stopping_the_system() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        log_daemon(dir.path(), &rt, false);
        let done = finish(system_cmd(dir.path(), &["logs", "acme/widgets#7"]));
        assert_eq!(done.code, Some(0), "{}", done.err);
        assert_eq!(
            done.out.lines().collect::<Vec<_>>(),
            ["api │ a", "api │ b", "postgres │ p"]
        );

        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let asked = log_daemon(dir.path(), &rt, true);
        let done = finish(system_cmd(
            dir.path(),
            &["logs", "acme/widgets#7", "--follow"],
        ));
        assert_eq!(done.code, Some(0), "{}", done.err);
        assert_eq!(
            done.out.lines().collect::<Vec<_>>(),
            [
                "api │ a",
                "api │ b",
                "postgres │ p",
                "api │ c",
                "… 2 lines skipped …",
                "api │ f",
                "api │ g",
            ]
        );
        assert!(sent(&asked, "StopSystem").is_empty());
        assert!(sent(&asked, "StopTests").is_empty());

        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let asked = log_daemon(dir.path(), &rt, false);
        let done = finish(system_cmd(
            dir.path(),
            &["logs", "acme/widgets#7", "--process", "service:redis"],
        ));
        assert_eq!(done.code, Some(2), "{}", done.err);
        assert!(
            done.err
                .contains("No process service:redis in the system of acme/widgets#7"),
            "{}",
            done.err
        );
        assert!(sent(&asked, "GetSystemLogs").is_empty());

        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let asked = log_daemon(dir.path(), &rt, false);
        let done = finish(system_cmd(
            dir.path(),
            &["logs", "acme/widgets#7", "--lines", "0"],
        ));
        assert_eq!(done.code, Some(2), "{}", done.err);
        assert!(asked.lock().unwrap().is_empty());

        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let asked = log_daemon(dir.path(), &rt, false);
        let done = finish(system_cmd(
            dir.path(),
            &["logs", "acme/widgets#7", "--lines", "5000"],
        ));
        assert_eq!(done.code, Some(0), "{}", done.err);
        assert!(
            sent(&asked, "GetSystemLogs")
                .iter()
                .all(|c| c.contains("lines: 2000")),
            "{:?}",
            sent(&asked, "GetSystemLogs")
        );

        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        log_daemon(dir.path(), &rt, false);
        let done = finish(system_cmd_with(
            dir.path(),
            &["--json"],
            &["logs", "acme/widgets#7", "--process", "start"],
        ));
        assert_eq!(done.code, Some(0), "{}", done.err);
        let lines: Vec<serde_json::Value> = done
            .out
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(
            lines,
            [
                serde_json::json!({"process": "start", "n": 1, "line": "a"}),
                serde_json::json!({"process": "start", "n": 2, "line": "b"}),
            ]
        );
    }

    #[test]
    fn logs_follow_never_stops_the_system() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let asked = log_daemon(dir.path(), &rt, false);
        let mut child = system_cmd(dir.path(), &["logs", "acme/widgets#7", "--follow"]);
        let give_up = Instant::now() + WAIT;
        while sent(&asked, "GetSystemLogs").len() < 2 {
            assert!(Instant::now() < give_up, "the tails never came");
            std::thread::sleep(Duration::from_millis(30));
        }
        std::thread::sleep(Duration::from_millis(400));
        interrupt(&child);
        let code = ended_within(&mut child, WAIT);
        let err = stderr_of(&mut child);
        assert_eq!(code, Some(130), "{err}");
        assert!(err.contains("Interrupted."), "{err}");
        assert!(sent(&asked, "StopSystem").is_empty());
        assert!(sent(&asked, "StopTests").is_empty());
    }

    fn sent_result(endpoint: &str, status: Option<u16>, error: Option<&str>) -> SendResult {
        SendResult {
            endpoint: endpoint.into(),
            method: HttpMethod::Post,
            url: "http://127.0.0.1:49152/oauth/token".into(),
            status,
            reason: status.map(|_| "OK".to_string()),
            took_ms: 38,
            headers: vec![("content-type".into(), "application/json".into())],
            body: "{\"ok\":true}".into(),
            body_bytes: 11,
            truncated: false,
            error: error.map(str::to_string),
            at: 1,
        }
    }

    fn send_run(wanted: &str, answer: Answer) -> (Done, Asked) {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let answer = Mutex::new(Some(answer));
        let asked = scripted(
            dir.path(),
            &rt,
            tests_of(plan(true)),
            move |cmd, _| match cmd {
                Request::GetSystem { .. } => {
                    ok(Reply::System(Box::new(sview(SystemState::Running))))
                }
                Request::SendEndpoint { .. } => answer.lock().unwrap().take().unwrap(),
                _ => ok(Reply::Ack),
            },
        );
        let done = finish(system_cmd(dir.path(), &["send", "acme/widgets#7", wanted]));
        (done, asked)
    }

    #[test]
    fn send_prints_the_result_and_exits_by_status_and_unknown_endpoints_exit_2_before_any_request()
    {
        let (done, asked) = send_run(
            "1",
            ok(Reply::Sent(Box::new(sent_result(
                "POST /oauth/token",
                Some(200),
                None,
            )))),
        );
        assert_eq!(done.code, Some(0), "{}", done.err);
        assert!(done.out.starts_with("200 OK · 38 ms"), "{}", done.out);
        assert!(
            done.out.contains("  content-type: application/json"),
            "{}",
            done.out
        );
        let request = &sent(&asked, "SendEndpoint")[0];
        assert!(
            request.contains("endpoint: \"POST /oauth/token\""),
            "{request}"
        );
        assert!(request.contains("side: Pr"), "{request}");

        let (done, asked) = send_run(
            "GET /oauth/status",
            ok(Reply::Sent(Box::new(sent_result(
                "GET /oauth/status",
                Some(404),
                None,
            )))),
        );
        assert_eq!(done.code, Some(1), "{}", done.err);
        assert!(sent(&asked, "SendEndpoint")[0].contains("endpoint: \"GET /oauth/status\""));

        let (done, _) = send_run(
            "1",
            ok(Reply::Sent(Box::new(sent_result(
                "POST /oauth/token",
                None,
                Some(SEND_TIMEOUT_TEXT),
            )))),
        );
        assert_eq!(done.code, Some(124), "{}", done.err);
        assert!(done.out.contains(SEND_TIMEOUT_TEXT), "{}", done.out);

        let (done, asked) = send_run("9", ok(Reply::Ack));
        assert_eq!(done.code, Some(2), "{}", done.err);
        assert!(done.err.contains("No endpoint 9"), "{}", done.err);
        assert!(sent(&asked, "SendEndpoint").is_empty());

        let (done, _) = send_run("1", refused(NOT_UP));
        assert_eq!(done.code, Some(1), "{}", done.err);
        assert!(done.err.contains(NOT_UP), "{}", done.err);
    }

    #[test]
    fn network_sends_the_hash_and_follows_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let asked = scripted(
            dir.path(),
            &rt,
            tests_of(plan(true)),
            |cmd, say| match cmd {
                Request::SetSystemNetwork { .. } => {
                    let mut running = sview(SystemState::Running);
                    running.network = true;
                    tell(say, 100, vec![starting(StartStage::Start), running]);
                    ok(Reply::System(Box::new(sview(SystemState::Stopping))))
                }
                _ => ok(Reply::Ack),
            },
        );
        let done = finish(system_cmd(dir.path(), &["network", "acme/widgets#7", "on"]));
        assert_eq!(done.code, Some(0), "{}", done.err);
        assert!(
            done.out.contains("Outbound network on for this review"),
            "{}",
            done.out
        );
        let request = &sent(&asked, "SetSystemNetwork")[0];
        assert!(request.contains("allowed: true"), "{request}");
        assert!(request.contains("recipe_hash: \"h1\""), "{request}");

        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        scripted(dir.path(), &rt, tests_of(plan(true)), |cmd, _| match cmd {
            Request::SetSystemNetwork { .. } => {
                ok(Reply::System(Box::new(sview(SystemState::NotStarted))))
            }
            _ => ok(Reply::Ack),
        });
        let done = finish(system_cmd(
            dir.path(),
            &["network", "acme/widgets#7", "off"],
        ));
        assert_eq!(
            done.code,
            Some(0),
            "no live system, nothing to wait for: {}",
            done.err
        );
        assert!(
            done.out.contains("Outbound network off for this review"),
            "{}",
            done.out
        );

        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let asked = scripted(dir.path(), &rt, tests_of(plan(true)), |_, _| ok(Reply::Ack));
        let done = finish(system_cmd(
            dir.path(),
            &["network", "acme/widgets#7", "maybe"],
        ));
        assert_eq!(done.code, Some(2), "{}", done.err);
        assert!(
            asked.lock().unwrap().is_empty(),
            "a usage error asks nothing"
        );

        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        scripted(dir.path(), &rt, tests_of(plan(true)), |cmd, _| match cmd {
            Request::SetSystemNetwork { .. } => refused(RECIPE_CHANGED),
            _ => ok(Reply::Ack),
        });
        let done = finish(system_cmd(dir.path(), &["network", "acme/widgets#7", "on"]));
        assert_eq!(done.code, Some(1), "{}", done.err);
        assert!(done.err.contains(RECIPE_CHANGED), "{}", done.err);
    }

    /// A view with no endpoints that is writing, and one with them.
    fn endpoints_run(finally: SystemView, interrupt_it: bool) -> (Done, Asked) {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let mut base = sview(SystemState::Running);
        base.endpoints.list.clear();
        let reading = base.clone();
        let asked = scripted(
            dir.path(),
            &rt,
            tests_of(plan(true)),
            move |cmd, say| match cmd {
                Request::GetSystem { .. } => ok(Reply::System(Box::new(reading.clone()))),
                Request::WriteEndpoints { .. } => {
                    if !interrupt_it {
                        let mut writing = reading.clone();
                        writing.endpoints.writing = true;
                        tell(say, 100, vec![writing, finally.clone()]);
                    }
                    ok(Reply::Ack)
                }
                _ => ok(Reply::Ack),
            },
        );
        let child = system_cmd(dir.path(), &["endpoints", "acme/widgets#7", "--write"]);
        if interrupt_it {
            wait_for(&asked, "WriteEndpoints");
            std::thread::sleep(Duration::from_millis(400));
            interrupt(&child);
        }
        (finish(child), asked)
    }

    #[test]
    fn endpoints_write_waits_for_the_turn_and_reports_a_failure() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let asked = scripted(dir.path(), &rt, tests_of(plan(true)), |cmd, _| match cmd {
            Request::GetSystem { .. } => ok(Reply::System(Box::new(sview(SystemState::Running)))),
            _ => ok(Reply::Ack),
        });
        let done = finish(system_cmd(dir.path(), &["endpoints", "acme/widgets#7"]));
        assert_eq!(done.code, Some(0), "{}", done.err);
        assert!(done.out.contains("Where to test"), "{}", done.out);
        assert!(
            done.out
                .contains("  1. POST /oauth/token · api  Refresh goes through the queue."),
            "{}",
            done.out
        );
        assert_eq!(asked.lock().unwrap().len(), 1, "reads GetSystem only");

        let (done, asked) = endpoints_run(sview(SystemState::Running), false);
        assert_eq!(done.code, Some(0), "{}", done.err);
        assert!(
            done.out.contains("  2. GET /oauth/status · api"),
            "{}",
            done.out
        );
        assert_eq!(sent(&asked, "WriteEndpoints").len(), 1);

        let mut bad = sview(SystemState::Running);
        bad.endpoints.list.clear();
        bad.endpoints.failed = Some("Claude Code's endpoints are not valid: x".into());
        let (done, _) = endpoints_run(bad, false);
        assert_eq!(done.code, Some(1), "{}", done.err);
        assert!(
            done.err
                .contains("Claude Code's endpoints are not valid: x"),
            "{}",
            done.err
        );

        let (done, asked) = endpoints_run(sview(SystemState::Running), true);
        assert_eq!(done.code, Some(130), "{}", done.err);
        assert_eq!(sent(&asked, "StopTests").len(), 1);
        assert!(sent(&asked, "StopSystem").is_empty());
    }

    #[test]
    fn fix_waits_for_the_recipe_turn_and_prints_the_new_system_plan() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let tests = Arc::new(Mutex::new(tests_view(TestsPhase::Ready, Some(plan(false)))));
        let shared = tests.clone();
        scripted(dir.path(), &rt, tests, move |cmd, say| match cmd {
            Request::FixSystem { .. } => {
                *shared.lock().unwrap() =
                    tests_view(TestsPhase::Generating { activity: None }, Some(plan(false)));
                let (say, shared) = (say.clone(), shared.clone());
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(150)).await;
                    let mut fixed = plan(false);
                    fixed.system.as_mut().unwrap().start = "cargo run -q --release".into();
                    let ready = tests_view(TestsPhase::Ready, Some(fixed));
                    *shared.lock().unwrap() = ready.clone();
                    let _ = say.send(ServerMessage::Event {
                        topic: "tests".into(),
                        event: Event::TestEnv {
                            pr: pr(),
                            view: Box::new(ready),
                        },
                    });
                });
                ok(Reply::Ack)
            }
            Request::GetSystem { .. } => ok(Reply::System(Box::new(failed_view()))),
            _ => ok(Reply::Ack),
        });
        let done = finish(system_cmd(dir.path(), &["fix", "acme/widgets#7"]));
        assert_eq!(done.code, Some(0), "{}", done.err);
        assert!(
            done.out.contains("SYSTEM · IN THE CONTAINER"),
            "{}",
            done.out
        );
        assert!(
            done.out.contains("  start    cargo run -q --release"),
            "{}",
            done.out
        );

        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        scripted(dir.path(), &rt, tests_of(plan(true)), |cmd, _| match cmd {
            Request::FixSystem { .. } => refused(NOTHING_TO_FIX),
            _ => ok(Reply::Ack),
        });
        let done = finish(system_cmd(dir.path(), &["fix", "acme/widgets#7"]));
        assert_eq!(done.code, Some(1), "{}", done.err);
        assert!(
            done.err.contains("The system has not failed"),
            "{}",
            done.err
        );
    }

    #[test]
    fn a_json_fix_prints_the_system_view() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let tests = tests_of(plan(true));
        let shared = tests.clone();
        let asked = scripted(dir.path(), &rt, tests, move |cmd, say| match cmd {
            Request::FixSystem { .. } => {
                *shared.lock().unwrap() =
                    tests_view(TestsPhase::Generating { activity: None }, Some(plan(true)));
                let (say, shared) = (say.clone(), shared.clone());
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(150)).await;
                    let ready = tests_view(TestsPhase::Ready, Some(plan(false)));
                    *shared.lock().unwrap() = ready.clone();
                    let _ = say.send(ServerMessage::Event {
                        topic: "tests".into(),
                        event: Event::TestEnv {
                            pr: pr(),
                            view: Box::new(ready),
                        },
                    });
                });
                ok(Reply::Ack)
            }
            Request::GetSystem { .. } => ok(Reply::System(Box::new(failed_view()))),
            _ => ok(Reply::Ack),
        });
        let done = finish(system_cmd_with(
            dir.path(),
            &["--json"],
            &["fix", "acme/widgets#7"],
        ));
        assert_eq!(done.code, Some(0), "{}", done.err);
        let json: serde_json::Value =
            serde_json::from_str(done.out.trim()).unwrap_or_else(|e| panic!("{e}: {}", done.out));
        assert_eq!(json["state"], "failed", "{json}");
        assert_eq!(json["failure"]["command"], "docker create", "{json}");
        assert!(!sent(&asked, "GetSystem").is_empty());
    }

    #[test]
    fn a_hostile_daemon_cannot_repaint_the_terminal() {
        let hostile = "x\u{1b}[2J\u{202e}y\rz";
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        scripted(
            dir.path(),
            &rt,
            tests_of(plan(true)),
            move |cmd, _| match cmd {
                Request::GetSystem { .. } => {
                    let mut v = sview(SystemState::NotStarted);
                    v.note = Some(hostile.into());
                    v.support = SystemSupport::Unavailable {
                        reason: hostile.into(),
                    };
                    v.endpoints.list[0].endpoint.why = hostile.into();
                    v.endpoints.list[0].endpoint.path = format!("/{hostile}");
                    ok(Reply::System(Box::new(v)))
                }
                Request::GetSystemLogs { process, .. } => {
                    ok(Reply::SystemLogs(Box::new(LogTail {
                        process: process.clone(),
                        first: 1,
                        lines: vec![hostile.into()],
                    })))
                }
                _ => ok(Reply::Ack),
            },
        );
        let done = finish(system_cmd(dir.path(), &["status", "acme/widgets#7"]));
        let logs = finish(system_cmd(dir.path(), &["logs", "acme/widgets#7"]));
        for text in [&done.out, &done.err, &logs.out, &logs.err] {
            assert!(
                !text.contains('\u{1b}') && !text.contains('\u{202e}') && !text.contains('\r'),
                "{text:?}"
            );
        }
        assert!(done.out.contains("x\\u{1b}[2J"), "{}", done.out);
        assert!(logs.out.contains("api │ x\\u{1b}[2J"), "{}", logs.out);
    }

    #[test]
    fn json_prints_the_view_or_result_also_when_the_command_ends_with_a_code() {
        for (state, code, wanted) in [
            (SystemState::NotStarted, 4, "not_started"),
            (SystemState::Failed, 1, "failed"),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let rt = tokio::runtime::Runtime::new().unwrap();
            scripted(
                dir.path(),
                &rt,
                tests_of(plan(true)),
                move |cmd, _| match cmd {
                    Request::GetSystem { .. } => ok(Reply::System(Box::new(sview(state)))),
                    _ => ok(Reply::Ack),
                },
            );
            let done = finish(system_cmd_with(
                dir.path(),
                &["--json"],
                &["status", "acme/widgets#7"],
            ));
            assert_eq!(done.code, Some(code), "{}", done.err);
            let json: serde_json::Value = serde_json::from_str(done.out.trim())
                .unwrap_or_else(|e| panic!("{e}: {}", done.out));
            assert_eq!(json["state"], wanted);
        }

        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        scripted(dir.path(), &rt, tests_of(plan(true)), |cmd, _| match cmd {
            Request::GetSystem { .. } => ok(Reply::System(Box::new(sview(SystemState::Running)))),
            Request::SendEndpoint { .. } => ok(Reply::Sent(Box::new(sent_result(
                "POST /oauth/token",
                Some(404),
                None,
            )))),
            _ => ok(Reply::Ack),
        });
        let done = finish(system_cmd_with(
            dir.path(),
            &["--json"],
            &["send", "acme/widgets#7", "1"],
        ));
        assert_eq!(done.code, Some(1), "{}", done.err);
        let json: serde_json::Value =
            serde_json::from_str(done.out.trim()).unwrap_or_else(|e| panic!("{e}: {}", done.out));
        assert_eq!(json["status"], 404);

        let mut bad = sview(SystemState::Running);
        bad.endpoints.list.clear();
        bad.endpoints.failed = Some("Claude Code's endpoints are not valid: x".into());
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let mut base = sview(SystemState::Running);
        base.endpoints.list.clear();
        scripted(
            dir.path(),
            &rt,
            tests_of(plan(true)),
            move |cmd, say| match cmd {
                Request::GetSystem { .. } => ok(Reply::System(Box::new(base.clone()))),
                Request::WriteEndpoints { .. } => {
                    let mut writing = base.clone();
                    writing.endpoints.writing = true;
                    tell(say, 100, vec![writing, bad.clone()]);
                    ok(Reply::Ack)
                }
                _ => ok(Reply::Ack),
            },
        );
        let done = finish(system_cmd_with(
            dir.path(),
            &["--json"],
            &["endpoints", "acme/widgets#7", "--write"],
        ));
        assert_eq!(done.code, Some(1), "{}", done.err);
        let json: serde_json::Value =
            serde_json::from_str(done.out.trim()).unwrap_or_else(|e| panic!("{e}: {}", done.out));
        assert!(json["endpoints"]["failed"].is_string());
    }

    /// A daemon whose `start` tail is `a b`, that then tells a run reaching line 5, a restart
    /// (two `Starting` views around the new run's line 1 or, when false, none), the new run's
    /// lines from 1, and `Stopped`.
    fn restarting_log_daemon(dir: &Path, rt: &tokio::runtime::Runtime, starting: bool) -> Asked {
        scripted(dir, rt, tests_of(plan(true)), move |cmd, say| match cmd {
            Request::GetSystem { .. } => ok(Reply::System(Box::new(sview(SystemState::Running)))),
            Request::GetSystemLogs { process, .. } => {
                let tail = if process == "start" {
                    vec!["a".into(), "b".into()]
                } else {
                    let say = say.clone();
                    tokio::spawn(async move {
                        let logs = |first: u64, lines: &[&str]| ServerMessage::Event {
                            topic: "tests".into(),
                            event: Event::SystemLogs {
                                pr: pr(),
                                side: RunSide::Pr,
                                process: "start".into(),
                                first,
                                lines: lines.iter().map(|l| l.to_string()).collect(),
                                skipped: 0,
                            },
                        };
                        tokio::time::sleep(Duration::from_millis(150)).await;
                        let _ = say.send(logs(3, &["c", "d", "e"]));
                        if starting {
                            let _ = say.send(changed(sview(SystemState::Starting {
                                stage: StartStage::Services,
                            })));
                        }
                        let _ = say.send(logs(1, &["x"]));
                        if starting {
                            let _ = say.send(changed(sview(SystemState::Starting {
                                stage: StartStage::Start,
                            })));
                        }
                        let _ = say.send(logs(2, &["y"]));
                        let _ = say.send(changed(sview(SystemState::Stopped {
                            why: StopWhy::Reviewer,
                        })));
                    });
                    vec!["p".into()]
                };
                ok(Reply::SystemLogs(Box::new(LogTail {
                    process: process.clone(),
                    first: 1,
                    lines: tail,
                })))
            }
            _ => ok(Reply::Ack),
        })
    }

    #[test]
    fn a_follow_prints_the_new_run_after_a_restart() {
        for starting in [true, false] {
            let dir = tempfile::tempdir().unwrap();
            let rt = tokio::runtime::Runtime::new().unwrap();
            restarting_log_daemon(dir.path(), &rt, starting);
            let done = finish(system_cmd(
                dir.path(),
                &["logs", "acme/widgets#7", "--follow"],
            ));
            assert_eq!(done.code, Some(0), "{}", done.err);
            assert_eq!(
                done.out.lines().collect::<Vec<_>>(),
                [
                    "api │ a",
                    "api │ b",
                    "postgres │ p",
                    "api │ c",
                    "api │ d",
                    "api │ e",
                    "api │ x",
                    "api │ y",
                ],
                "with a Starting view: {starting}"
            );
        }
    }

    #[test]
    fn a_json_follow_tells_a_gap_as_json() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        log_daemon(dir.path(), &rt, true);
        let done = finish(system_cmd_with(
            dir.path(),
            &["--json"],
            &["logs", "acme/widgets#7", "--follow"],
        ));
        assert_eq!(done.code, Some(0), "{}", done.err);
        let lines: Vec<serde_json::Value> = done
            .out
            .lines()
            .map(|l| serde_json::from_str(l).unwrap_or_else(|e| panic!("{e}: {l}")))
            .collect();
        assert!(
            lines.contains(&serde_json::json!({"process": "start", "skipped": 2})),
            "{lines:?}"
        );
    }

    fn main_view(state: SystemState) -> SystemView {
        let mut v = sview(state);
        v.side = RunSide::Main;
        v
    }

    #[test]
    fn a_ready_main_whose_system_is_not_approved_is_approved_before_the_start() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let mut cockpit = clusia_core::cockpit::CockpitView::new("9be1d07");
        cockpit.main.phase = clusia_core::cockpit::MainPhase::Ready;
        let mut main_plan = plan(true);
        main_plan.recipe_hash = "m1".into();
        main_plan.system.as_mut().unwrap().approved = false;
        cockpit.main.plan = Some(main_plan);
        let prepared = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let asked = scripted(
            dir.path(),
            &rt,
            tests_of(plan(true)),
            move |cmd, say| match cmd {
                Request::GetCockpit { .. } => {
                    let mut view = cockpit.clone();
                    if prepared.load(std::sync::atomic::Ordering::SeqCst) {
                        view.main
                            .plan
                            .as_mut()
                            .unwrap()
                            .system
                            .as_mut()
                            .unwrap()
                            .approved = true;
                    }
                    ok(Reply::Cockpit(Box::new(view)))
                }
                Request::PrepareMain { .. } => {
                    prepared.store(true, std::sync::atomic::Ordering::SeqCst);
                    ok(Reply::Ack)
                }
                Request::StartSystem { .. } => {
                    tell(say, 100, vec![main_view(SystemState::Running)]);
                    ok(Reply::System(Box::new(main_view(SystemState::Starting {
                        stage: StartStage::Start,
                    }))))
                }
                _ => ok(Reply::Ack),
            },
        );
        let done = finish(system_cmd(
            dir.path(),
            &["start", "acme/widgets#7", "--main", "--yes"],
        ));
        assert_eq!(done.code, Some(0), "{}\n{}", done.out, done.err);
        let prepare = &sent(&asked, "PrepareMain")[0];
        assert!(prepare.contains("\"system\""), "{prepare}");
        assert!(
            sent(&asked, "OpenMain").is_empty(),
            "a ready main is not opened again"
        );
        assert!(sent(&asked, "StartSystem")[0].contains("side: Main"));
    }

    #[test]
    fn system_main_flag_sends_side_main() {
        // Status reads main's system.
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let asked = scripted(dir.path(), &rt, tests_of(plan(true)), |cmd, _| match cmd {
            Request::GetSystem { side, .. } => ok(Reply::System(Box::new(match side {
                RunSide::Main => main_view(SystemState::Running),
                RunSide::Pr => sview(SystemState::NotStarted),
            }))),
            _ => ok(Reply::Ack),
        });
        let done = finish(system_cmd(
            dir.path(),
            &["status", "acme/widgets#7", "--main"],
        ));
        assert_eq!(done.code, Some(0), "{}", done.err);
        assert!(sent(&asked, "GetSystem")[0].contains("side: Main"));

        // A stop of main's system waits for main's view; the pull request's says nothing.
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let asked = scripted(
            dir.path(),
            &rt,
            tests_of(plan(true)),
            |cmd, say| match cmd {
                Request::StopSystem { .. } => {
                    tell(
                        say,
                        100,
                        vec![
                            sview(SystemState::Stopped {
                                why: StopWhy::ReviewClosed,
                            }),
                            main_view(SystemState::Stopped {
                                why: StopWhy::Reviewer,
                            }),
                        ],
                    );
                    ok(Reply::System(Box::new(main_view(SystemState::Stopping))))
                }
                _ => ok(Reply::Ack),
            },
        );
        let done = finish(system_cmd(
            dir.path(),
            &["stop", "acme/widgets#7", "--main"],
        ));
        assert_eq!(done.code, Some(0), "{}", done.err);
        assert_eq!(done.out.trim(), "Stopped");
        assert!(sent(&asked, "StopSystem")[0].contains("side: Main"));

        // A start of main's system starts from main's plan once main is ready.
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let mut cockpit = clusia_core::cockpit::CockpitView::new("9be1d07");
        cockpit.main.phase = clusia_core::cockpit::MainPhase::Ready;
        let mut main_plan = plan(true);
        main_plan.recipe_hash = "m1".into();
        cockpit.main.plan = Some(main_plan);
        let asked = scripted(
            dir.path(),
            &rt,
            tests_of(plan(true)),
            move |cmd, say| match cmd {
                Request::GetCockpit { .. } => ok(Reply::Cockpit(Box::new(cockpit.clone()))),
                Request::StartSystem { .. } => {
                    tell(
                        say,
                        100,
                        vec![sview(SystemState::Failed), main_view(SystemState::Running)],
                    );
                    ok(Reply::System(Box::new(main_view(SystemState::Starting {
                        stage: StartStage::Start,
                    }))))
                }
                _ => ok(Reply::Ack),
            },
        );
        let done = finish(system_cmd(
            dir.path(),
            &["start", "acme/widgets#7", "--main"],
        ));
        assert_eq!(done.code, Some(0), "{}\n{}", done.out, done.err);
        let start = &sent(&asked, "StartSystem")[0];
        assert!(start.contains("side: Main"), "{start}");
        assert!(start.contains("recipe_hash: \"m1\""), "{start}");
        assert!(
            sent(&asked, "PrepareMain").is_empty() && sent(&asked, "PrepareTests").is_empty(),
            "a ready main is not prepared again"
        );

        // Send goes to main's port.
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let asked = scripted(dir.path(), &rt, tests_of(plan(true)), |cmd, _| match cmd {
            Request::GetSystem { .. } => {
                ok(Reply::System(Box::new(main_view(SystemState::Running))))
            }
            Request::SendEndpoint { .. } => refused("main's system is not up"),
            _ => ok(Reply::Ack),
        });
        let done = finish(system_cmd(
            dir.path(),
            &["send", "acme/widgets#7", "1", "--main"],
        ));
        assert_eq!(done.code, Some(1), "{}", done.err);
        assert!(sent(&asked, "SendEndpoint")[0].contains("side: Main"));

        // The network stays per review.
        let dir = tempfile::tempdir().unwrap();
        let done = finish(system_cmd(
            dir.path(),
            &["network", "acme/widgets#7", "on", "--main"],
        ));
        assert_eq!(done.code, Some(2), "{}", done.err);
    }
}

/// `clusia prs` against a daemon that answers with fixed lists, in GitHub's search order.
mod prs_against_a_scripted_daemon {
    use std::path::Path;
    use std::time::Duration;

    use clusia_core::{Attention, MyVerdict, PrFilter, PrSummary};
    use clusia_protocol::{
        Command as Request, ErrorCode, ProtocolError, Reply, SyncState, SyncStatus,
    };

    use super::check_against_a_scripted_daemon::{
        daemon_result, ended_within, stderr_of, stdout_of,
    };

    fn pr(
        slug: &str,
        title: &str,
        draft: bool,
        requested: &str,
        attention: Attention,
    ) -> PrSummary {
        let (repo, number) = slug.split_once('#').unwrap();
        PrSummary {
            pr: slug.parse().unwrap(),
            title: title.into(),
            author: "hubot".into(),
            url: format!("https://github.com/{repo}/pull/{number}"),
            draft,
            updated_at: "2026-12-01T09:00:00Z".into(),
            comments: 0,
            requested_at: Some(requested.into()),
            attention,
        }
    }

    /// GitHub's order: an old request, a newer draft, then the newest request.
    fn assigned() -> Vec<PrSummary> {
        vec![
            pr(
                "acme/widgets#7",
                "Retry flaky uploads",
                false,
                "2026-12-01T10:00:00Z",
                Attention::Requested,
            ),
            pr(
                "acme/widgets#9",
                "Draft: new widget API",
                true,
                "2026-12-15T10:00:00Z",
                Attention::Requested,
            ),
            pr(
                "octo/mona#12",
                "Fix login redirect",
                false,
                "2026-12-10T10:00:00Z",
                Attention::Requested,
            ),
        ]
    }

    /// A review of mine with commits since, then a team hand-off.
    fn related() -> Vec<PrSummary> {
        vec![
            pr(
                "octo/mona#4",
                "Cache avatars",
                false,
                "2026-12-12T10:00:00Z",
                Attention::Reviewed {
                    verdict: MyVerdict::Approved,
                    new_commits: true,
                },
            ),
            pr(
                "acme/widgets#5",
                "Bump the parser",
                false,
                "2026-12-11T10:00:00Z",
                Attention::Team {
                    slug: "core".into(),
                },
            ),
        ]
    }

    /// Serves the lists; with `old`, the related list is refused like a daemon that predates it.
    fn serve(home: &Path, old: bool) -> tokio::runtime::Runtime {
        let rt = tokio::runtime::Runtime::new().unwrap();
        daemon_result(
            &rt,
            &clusia_core::Paths::new(home).socket(),
            move |cmd, _| {
                Some(match cmd {
                    Request::ListPrs { filter } => match filter {
                        PrFilter::Assigned => Ok(Reply::Prs(assigned())),
                        PrFilter::Related if old => Err(ProtocolError::new(
                            ErrorCode::BadRequest,
                            "unknown variant `related`",
                        )),
                        PrFilter::Related => Ok(Reply::Prs(related())),
                        PrFilter::Mine => Ok(Reply::Prs(Vec::new())),
                    },
                    Request::GetSyncStatus => Ok(Reply::Sync(SyncStatus {
                        state: SyncState::Online,
                        last_sync_unix: Some(1),
                        next_sync_unix: Some(61),
                        message: None,
                        paused: false,
                    })),
                    _ => Ok(Reply::Ack),
                })
            },
        );
        rt
    }

    /// Runs `clusia args` against the scripted daemon; returns (exit code, stdout, stderr).
    fn run(home: &Path, args: &[&str]) -> (Option<i32>, String, String) {
        let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_clusia"))
            .arg("--home")
            .arg(home)
            .args(args)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let (out, err) = (stdout_of(&mut child), stderr_of(&mut child));
        (ended_within(&mut child, Duration::from_secs(10)), out, err)
    }

    fn position(out: &str, slug: &str) -> usize {
        out.find(slug)
            .unwrap_or_else(|| panic!("{slug} missing: {out}"))
    }

    #[test]
    fn assigned_puts_the_newest_request_first_and_drafts_last() {
        let dir = tempfile::tempdir().unwrap();
        let _rt = serve(dir.path(), false);
        for args in [&["prs"][..], &["prs", "--assigned"]] {
            let (code, out, err) = run(dir.path(), args);
            assert_eq!(code, Some(0), "{err}");
            assert!(out.contains("Assigned to me (3)"), "{out}");
            let order =
                ["octo/mona#12", "acme/widgets#7", "acme/widgets#9"].map(|s| position(&out, s));
            assert!(order.is_sorted(), "{out}");
            assert!(
                out.contains("acme/widgets#9  Draft: new widget API  @hubot [draft]"),
                "{out}"
            );
        }
    }

    #[test]
    fn the_follow_ups_come_after_the_requests_with_why_they_are_there() {
        let dir = tempfile::tempdir().unwrap();
        let _rt = serve(dir.path(), false);
        let (code, out, err) = run(dir.path(), &["prs", "--assigned"]);
        assert_eq!(code, Some(0), "{err}");
        let heading = position(&out, "Reviewed by you / handed to your team (2)");
        assert!(position(&out, "acme/widgets#9") < heading, "{out}");
        assert!(
            out.contains("acme/widgets#5  Bump the parser  @hubot · team · core"),
            "{out}"
        );
        assert!(
            out.contains("octo/mona#4  Cache avatars  @hubot · you approved · new commits"),
            "{out}"
        );
        assert!(
            position(&out, "acme/widgets#5") < position(&out, "octo/mona#4"),
            "hand-offs before my reviews: {out}"
        );
        let (_, mine, _) = run(dir.path(), &["prs", "--mine"]);
        assert!(!mine.contains("Reviewed by you"), "{mine}");
    }

    #[test]
    fn json_keeps_its_keys_and_adds_the_related_list() {
        let dir = tempfile::tempdir().unwrap();
        let _rt = serve(dir.path(), false);
        let (code, out, err) = run(dir.path(), &["--json", "prs"]);
        assert_eq!(code, Some(0), "{err}");
        let v: serde_json::Value = serde_json::from_str(&out).unwrap();
        let slugs = |key: &str| -> Vec<String> {
            v[key]
                .as_array()
                .unwrap()
                .iter()
                .map(|p| p["pr"].as_str().unwrap().to_string())
                .collect()
        };
        assert_eq!(
            slugs("assigned"),
            ["octo/mona#12", "acme/widgets#7", "acme/widgets#9"]
        );
        assert_eq!(slugs("related"), ["acme/widgets#5", "octo/mona#4"]);
        assert_eq!(v["related"][1]["attention"]["verdict"], "approved");
        assert_eq!(v["related"][1]["attention"]["new_commits"], true);
        assert!(v["mine"].as_array().unwrap().is_empty());
        assert_eq!(v["sync"]["state"], "online");
    }

    #[test]
    fn a_daemon_without_the_related_list_still_lists_the_requests() {
        let dir = tempfile::tempdir().unwrap();
        let _rt = serve(dir.path(), true);
        let (code, out, err) = run(dir.path(), &["prs"]);
        assert_eq!(code, Some(0), "{err}");
        assert!(out.contains("Assigned to me (3)"), "{out}");
        assert!(!out.contains("Reviewed by you"), "{out}");
        let (_, json, _) = run(dir.path(), &["--json", "prs", "--assigned"]);
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(v["related"], serde_json::json!([]));
    }
}
