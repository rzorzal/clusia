//! `install.sh` downloads the latest release, or picks Homebrew or a direct build, ends with
//! `clusia install --from`, and only ever runs fakes here: every external program is a script
//! on PATH that records its argv.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn script() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../install.sh")
}

const REPO: &str = "https://github.com/rzorzal/clusia.git";

struct Sandbox {
    dir: tempfile::TempDir,
}

impl Sandbox {
    fn new() -> Sandbox {
        let sandbox = Sandbox {
            dir: tempfile::tempdir().unwrap(),
        };
        for d in ["bin", "home", "tmp", "prefix/opt/clusia/libexec/bin"] {
            std::fs::create_dir_all(sandbox.path(d)).unwrap();
        }
        sandbox.fake(
            "uname",
            r#"if [ "${1:-}" = "-m" ]; then echo "${FAKE_ARCH:-arm64}"; else echo "${FAKE_UNAME:-Darwin}"; fi"#,
        );
        sandbox.fake("xattr", "");
        sandbox.fake("open", "");
        sandbox.fake(
            "xcode-select",
            r#"[ "$1" = "-p" ] && [ -z "${FAKE_NO_CLT:-}" ]"#,
        );
        sandbox.fake(
            "git",
            r#"for last; do :; done; mkdir -p "$last"; printf '[workspace]\n' > "$last/Cargo.toml""#,
        );
        sandbox.fake(
            "brew",
            r#"case "$1" in
  --prefix) if [ -n "${2:-}" ] && [ -z "${FAKE_BREW_INSTALLED:-}" ]; then
      echo "Error: No available formula with the name \"$2\"" >&2; exit 1
    fi
    echo "$FAKE_PREFIX" ;;
  list) [ -n "${FAKE_BREW_INSTALLED:-}" ] ;;
esac"#,
        );
        // Release downloads fail unless the test serves a release from FAKE_RELEASE, as on
        // GitHub before the first release; anything else is the rustup installer.
        sandbox.fake(
            "curl",
            r#"url="${*: -1}"; out=""; prev=""
for a; do [ "$prev" = "-o" ] && out="$a"; prev="$a"; done
case "$url" in
  */releases/*)
    [ -n "${FAKE_RELEASE:-}" ] && [ -f "$FAKE_RELEASE/${url##*/}" ] || exit 22
    cp "$FAKE_RELEASE/${url##*/}" "$out" ;;
  *) cat <<'RUSTUP'
echo "rustup-init $*" >> "$FAKE_LOG"
mkdir -p "$HOME/.cargo/bin"
cp "$FAKE_BIN/cargo-real" "$HOME/.cargo/bin/cargo"
printf 'export PATH="$HOME/.cargo/bin:$PATH"\n' > "$HOME/.cargo/env"
RUSTUP
  ;;
esac"#,
        );
        sandbox.write_exec(
            "bin/cargo-real",
            &format!(
                "{}\nmkdir -p target/release\ncp \"$FAKE_BIN/clusia-real\" target/release/clusia\n",
                recorder("cargo")
            ),
        );
        sandbox.write_exec(
            "bin/cargo",
            &std::fs::read_to_string(sandbox.path("bin/cargo-real")).unwrap(),
        );
        sandbox.write_exec(
            "bin/clusia-real",
            &format!("#!/bin/bash\n{}\n", recorder("clusia")),
        );
        sandbox.write_exec(
            "prefix/opt/clusia/libexec/bin/clusia",
            &format!("#!/bin/bash\n{}\n", recorder("brew-clusia")),
        );
        sandbox
    }

    fn path(&self, rel: &str) -> PathBuf {
        self.dir.path().join(rel)
    }

    fn write_exec(&self, rel: &str, body: &str) {
        let file = self.path(rel);
        let body = if body.starts_with("#!") {
            body.to_string()
        } else {
            format!("#!/bin/bash\n{body}\n")
        };
        std::fs::write(&file, body).unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// A fake that records its argv, then runs `behaviour`.
    fn fake(&self, name: &str, behaviour: &str) {
        self.write_exec(
            &format!("bin/{name}"),
            &format!("{}\n{behaviour}", recorder(name)),
        );
    }

    fn remove(&self, name: &str) {
        std::fs::remove_file(self.path(&format!("bin/{name}"))).unwrap();
    }

    fn run(&self, args: &[&str], env: &[(&str, &str)]) -> Output {
        let bin = self.path("bin");
        Command::new("bash")
            .arg(script())
            .args(args)
            .env_clear()
            .env("HOME", self.path("home"))
            .env("TMPDIR", self.path("tmp"))
            .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
            .env("FAKE_LOG", self.path("log"))
            .env("FAKE_BIN", &bin)
            .env("FAKE_PREFIX", self.path("prefix"))
            .envs(env.iter().copied())
            .output()
            .unwrap()
    }

    fn log(&self) -> Vec<String> {
        std::fs::read_to_string(self.path("log"))
            .unwrap_or_default()
            .lines()
            .map(str::to_string)
            .collect()
    }
}

fn recorder(name: &str) -> String {
    format!(r#"echo "{name} $*" >> "$FAKE_LOG""#)
}

fn prefix(sandbox: &Sandbox) -> String {
    sandbox.path("prefix").display().to_string()
}

fn text(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

fn index(log: &[String], line: &str) -> usize {
    log.iter()
        .position(|l| l == line)
        .unwrap_or_else(|| panic!("{line:?} not in {log:#?}"))
}

/// The `clusia install` call that starts with `head`, as (position, applications folder).
/// The folder is /Applications when it is writable and ~/Applications otherwise, so the
/// test follows whichever the script chose and checks that `open` uses the same one.
fn installed(log: &[String], head: &str) -> (usize, String) {
    let at = log
        .iter()
        .position(|l| l.starts_with(&format!("{head} --applications ")))
        .unwrap_or_else(|| panic!("{head:?} not in {log:#?}"));
    let apps = log[at].rsplit(' ').next().unwrap().to_string();
    (at, apps)
}

fn opened(log: &[String], apps: &str) -> usize {
    index(log, &format!("open {apps}/Clusia.app"))
}

/// The clone target of a recorded `git clone`.
fn clone_dir(log: &[String]) -> String {
    log.iter()
        .find(|l| l.starts_with("git clone"))
        .and_then(|l| l.rsplit(' ').next())
        .unwrap_or_else(|| panic!("no git clone in {log:#?}"))
        .to_string()
}

#[test]
fn the_script_parses_and_never_asks_for_admin_rights() {
    let mode = std::fs::metadata(script()).unwrap().permissions().mode();
    assert!(mode & 0o111 != 0, "install.sh is not executable");
    assert!(
        Command::new("bash")
            .arg("-n")
            .arg(script())
            .status()
            .unwrap()
            .success()
    );
    let source = std::fs::read_to_string(script()).unwrap();
    assert!(!source.contains("sudo"));
    assert!(!source.contains("Application Support"));
}

#[test]
fn brew_not_installed_installs_the_head_formula_then_clusia_then_opens() {
    let s = Sandbox::new();
    let out = s.run(&[], &[]);
    assert!(out.status.success(), "{}", text(&out));
    let log = s.log();
    let p = prefix(&s);
    let brew = index(&log, "brew install --HEAD rzorzal/clusia/clusia");
    let (install, apps) = installed(
        &log,
        &format!("brew-clusia install --from {p}/opt/clusia/libexec/bin"),
    );
    let open = opened(&log, &apps);
    assert!(!log.iter().any(|l| l.starts_with("open -a")));
    assert!(brew < install && install < open, "{log:#?}");
    assert!(!log.iter().any(|l| l.starts_with("git ")));
}

#[test]
fn brew_already_installed_upgrades_from_head() {
    let s = Sandbox::new();
    let out = s.run(&[], &[("FAKE_BREW_INSTALLED", "1")]);
    assert!(out.status.success(), "{}", text(&out));
    let log = s.log();
    let upgrade = index(&log, "brew upgrade --fetch-HEAD clusia");
    let (install, _) = installed(
        &log,
        &format!(
            "brew-clusia install --from {}/opt/clusia/libexec/bin",
            prefix(&s)
        ),
    );
    assert!(upgrade < install);
    assert!(!log.iter().any(|l| l.starts_with("brew install")));
}

#[test]
fn without_brew_it_clones_builds_and_installs_from_the_build() {
    let s = Sandbox::new();
    s.remove("brew");
    let out = s.run(&[], &[]);
    assert!(out.status.success(), "{}", text(&out));
    let log = s.log();
    let dir = clone_dir(&log);
    assert!(dir.starts_with(&s.path("tmp").display().to_string()));
    let clone = index(
        &log,
        &format!("git clone --depth 1 --branch main {REPO} {dir}"),
    );
    let build = index(&log, "cargo build --release");
    let (install, apps) = installed(&log, &format!("clusia install --from {dir}/target/release"));
    let open = opened(&log, &apps);
    assert!(
        clone < build && build < install && install < open,
        "{log:#?}"
    );
    assert!(!Path::new(&dir).exists(), "the temp dir is cleaned up");
    assert!(!log.iter().any(|l| l.starts_with("rustup-init")));
}

#[test]
fn without_command_line_tools_it_asks_for_them_and_stops() {
    let s = Sandbox::new();
    s.remove("brew");
    let out = s.run(&[], &[("FAKE_NO_CLT", "1")]);
    assert!(!out.status.success());
    assert!(text(&out).contains("run me again"), "{}", text(&out));
    let log = s.log();
    index(&log, "xcode-select --install");
    assert!(
        !log.iter().any(|l| l.starts_with("git ")
            || l.contains("install --from")
            || l.starts_with("open"))
    );
}

#[test]
fn without_cargo_it_installs_rust_non_interactively_then_builds() {
    let s = Sandbox::new();
    s.remove("brew");
    s.remove("cargo");
    let out = s.run(&[], &[]);
    assert!(out.status.success(), "{}", text(&out));
    let log = s.log();
    let rustup = index(&log, "rustup-init -y --profile minimal");
    let build = index(&log, "cargo build --release");
    assert!(rustup < build, "{log:#?}");
}

#[test]
fn a_dry_run_prints_the_plan_and_changes_nothing() {
    for (brew, installed) in [(true, false), (true, true), (false, false)] {
        let s = Sandbox::new();
        if !brew {
            s.remove("brew");
            s.remove("cargo");
        }
        let env: &[(&str, &str)] = if installed {
            &[("FAKE_BREW_INSTALLED", "1")]
        } else {
            &[]
        };
        let out = s.run(&["--dry-run"], env);
        assert!(out.status.success(), "{}", text(&out));
        let shown = text(&out);
        assert!(shown.contains("install --from"), "{shown}");
        assert!(shown.contains("Dry run: nothing was changed"), "{shown}");
        assert!(!shown.contains("Done."), "{shown}");
        for line in s.log() {
            let read_only = line == "uname -s"
                || line.starts_with("brew --prefix")
                || line.starts_with("brew list")
                || line.starts_with("xcode-select -p");
            assert!(read_only, "dry run called {line:?}");
        }
        assert_eq!(std::fs::read_dir(s.path("tmp")).unwrap().count(), 0);
    }
}

#[test]
fn a_dry_run_quotes_paths_with_spaces_so_they_can_be_pasted() {
    let s = Sandbox::new();
    s.remove("brew");
    let out = s.run(&["--dry-run"], &[("HOME", "/tmp/a b")]);
    assert!(out.status.success(), "{}", text(&out));
    let shown = text(&out);
    assert!(
        shown.contains(r"+ open /tmp/a\ b/Applications/Clusia.app")
            || shown.contains("+ open /Applications/Clusia.app"),
        "{shown}"
    );
}

#[test]
fn building_with_a_cargo_that_rustup_does_not_manage_says_so() {
    let s = Sandbox::new();
    s.remove("brew");
    let out = s.run(&[], &[]);
    assert!(out.status.success(), "{}", text(&out));
    assert!(text(&out).contains("Rust 1.95 or newer"), "{}", text(&out));
}

#[test]
fn the_options_and_their_env_vars_work() {
    let s = Sandbox::new();
    let out = s.run(&["--no-open"], &[]);
    assert!(out.status.success(), "{}", text(&out));
    assert!(!s.log().iter().any(|l| l.starts_with("open")));

    let s = Sandbox::new();
    let out = s.run(&["--no-brew", "--ref", "v1.2.3"], &[]);
    assert!(out.status.success(), "{}", text(&out));
    let log = s.log();
    assert!(
        log.iter()
            .any(|l| l.starts_with("git clone --depth 1 --branch v1.2.3 "))
    );
    assert!(!log.iter().any(|l| l.starts_with("brew install")));

    let s = Sandbox::new();
    let out = s.run(
        &[],
        &[
            ("CLUSIA_NO_BREW", "1"),
            ("CLUSIA_NO_OPEN", "1"),
            ("CLUSIA_REF", "dev"),
        ],
    );
    assert!(out.status.success(), "{}", text(&out));
    let log = s.log();
    assert!(
        log.iter()
            .any(|l| l.starts_with("git clone --depth 1 --branch dev "))
    );
    assert!(!log.iter().any(|l| l.starts_with("open")));

    let s = Sandbox::new();
    let out = s.run(&[], &[("CLUSIA_DRY_RUN", "1")]);
    assert!(out.status.success());
    assert!(!s.log().iter().any(|l| l.starts_with("brew install")));
}

#[test]
fn an_unknown_option_is_refused() {
    let s = Sandbox::new();
    let out = s.run(&["--nope"], &[]);
    assert_eq!(out.status.code(), Some(2));
    assert!(s.log().is_empty());
}

#[test]
fn it_refuses_to_run_off_macos() {
    let s = Sandbox::new();
    let out = s.run(&[], &[("FAKE_UNAME", "Linux")]);
    assert!(!out.status.success());
    assert!(text(&out).contains("macOS"), "{}", text(&out));
    assert!(!s.log().iter().any(|l| l.starts_with("brew")));
}

#[test]
fn a_truncated_download_runs_nothing() {
    let source = std::fs::read_to_string(script()).unwrap();
    let lines: Vec<&str> = source.lines().filter(|l| !l.trim().is_empty()).collect();
    assert_eq!(lines.last().copied(), Some(r#"main "$@""#));
    let last = lines.len() - 1;
    let main_at = lines
        .iter()
        .position(|l| l.starts_with("main() {"))
        .unwrap();
    for l in &lines[..last] {
        let top_level = !l.starts_with([' ', '\t', '}', '#']);
        let allowed = l.starts_with("set -")
            || l.contains("() {")
            || l.starts_with("#!")
            || l.contains('=') && !l.contains(' ');
        assert!(!top_level || allowed, "top-level statement above main: {l}");
    }
    assert!(main_at < last);
}

#[test]
fn the_readme_and_the_formula_lead_with_the_one_command() {
    let readme =
        std::fs::read_to_string(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../README.md"))
            .unwrap();
    let curl = "curl -fsSL https://raw.githubusercontent.com/rzorzal/clusia/main/install.sh | bash";
    let at = readme.find(curl).expect("the README has the one-liner");
    let brew = readme.find("brew install --HEAD").unwrap();
    let read_first = readme.find("less install.sh").unwrap();
    assert!(at < brew && brew < read_first);
    assert!(readme.contains("CLUSIA_DRY_RUN"));
    assert!(readme.contains("| bash -s -- --no-brew"));
    assert!(!readme.contains("needs no admin rights"));
    let formula = include_str!("../../../../packaging/homebrew/clusia.rb");
    assert!(formula.contains("install.sh | bash"));
}

const TARBALL: &str = "clusia-macos-universal.tar.gz";

impl Sandbox {
    /// A release as the release workflow packs it, served to the fake curl from `release/`.
    /// `sums` replaces the real SHA256SUMS when given.
    fn release(&self, sums: Option<&str>) {
        let pkg = self.path("pkg/clusia-0.1.0");
        std::fs::create_dir_all(&pkg).unwrap();
        std::fs::create_dir_all(self.path("release")).unwrap();
        self.write_exec(
            "pkg/clusia-0.1.0/clusia",
            &format!("#!/bin/bash\n{}\n", recorder("release-clusia")),
        );
        let tar = Command::new("tar")
            .arg("-czf")
            .arg(self.path(&format!("release/{TARBALL}")))
            .arg("-C")
            .arg(self.path("pkg"))
            .arg("clusia-0.1.0")
            .status()
            .unwrap();
        assert!(tar.success());
        let sums = match sums {
            Some(sums) => sums.to_string(),
            None => {
                let out = Command::new("shasum")
                    .args(["-a", "256", TARBALL])
                    .current_dir(self.path("release"))
                    .output()
                    .unwrap();
                String::from_utf8(out.stdout).unwrap()
            }
        };
        std::fs::write(self.path("release/SHA256SUMS"), sums).unwrap();
    }

    fn release_env(&self) -> String {
        self.path("release").display().to_string()
    }
}

#[test]
fn a_release_is_downloaded_verified_and_installed_without_building() {
    let s = Sandbox::new();
    s.release(None);
    let release = s.release_env();
    let out = s.run(&[], &[("FAKE_RELEASE", &release)]);
    assert!(out.status.success(), "{}", text(&out));
    let log = s.log();
    let latest = "https://github.com/rzorzal/clusia/releases/latest/download";
    let sums = log
        .iter()
        .position(|l| l.starts_with("curl ") && l.ends_with(&format!("{latest}/SHA256SUMS")))
        .unwrap_or_else(|| panic!("no SHA256SUMS download in {log:#?}"));
    let tarball = log
        .iter()
        .position(|l| l.starts_with("curl ") && l.ends_with(&format!("{latest}/{TARBALL}")))
        .unwrap_or_else(|| panic!("no tarball download in {log:#?}"));
    let strip = log
        .iter()
        .position(|l| l.starts_with("xattr -dr com.apple.quarantine "))
        .unwrap_or_else(|| panic!("quarantine is not stripped in {log:#?}"));
    let extracted = log[strip].rsplit(' ').next().unwrap().to_string();
    assert!(
        extracted.starts_with(&s.path("tmp").display().to_string())
            && extracted.ends_with("/clusia"),
        "only the extracted folder loses quarantine: {extracted}"
    );
    let (install, apps) = installed(&log, &format!("release-clusia install --from {extracted}"));
    let open = opened(&log, &apps);
    assert!(
        sums < tarball && tarball < strip && strip < install && install < open,
        "{log:#?}"
    );
    assert!(
        !log.iter().any(|l| l.starts_with("git ")
            || l.starts_with("cargo ")
            || l.starts_with("brew install")
            || l.starts_with("brew upgrade")),
        "{log:#?}"
    );
    assert_eq!(std::fs::read_dir(s.path("tmp")).unwrap().count(), 0);
}

#[test]
fn a_tarball_that_does_not_match_its_checksum_installs_nothing() {
    let s = Sandbox::new();
    s.release(Some(&format!("{}  {TARBALL}\n", "0".repeat(64))));
    let release = s.release_env();
    let out = s.run(&[], &[("FAKE_RELEASE", &release)]);
    assert!(!out.status.success());
    assert!(
        text(&out).contains("does not match its SHA-256"),
        "{}",
        text(&out)
    );
    let log = s.log();
    assert!(
        !log.iter().any(|l| l.contains("install --from")
            || l.starts_with("xattr")
            || l.starts_with("git ")
            || l.starts_with("brew install")
            || l.starts_with("open")),
        "{log:#?}"
    );
}

#[test]
fn without_a_release_it_says_so_and_builds_from_source() {
    let s = Sandbox::new();
    s.remove("brew");
    let out = s.run(&[], &[]);
    assert!(out.status.success(), "{}", text(&out));
    assert!(text(&out).contains("No Clúsia release"), "{}", text(&out));
    let log = s.log();
    index(&log, "cargo build --release");
    assert!(!log.iter().any(|l| l.starts_with("xattr")));
}

#[test]
fn from_source_skips_the_release_even_when_there_is_one() {
    for (args, env) in [
        (&["--from-source"][..], &[][..]),
        (&[][..], &[("CLUSIA_FROM_SOURCE", "1")][..]),
    ] {
        let s = Sandbox::new();
        s.release(None);
        let release = s.release_env();
        let mut env = env.to_vec();
        env.push(("FAKE_RELEASE", &release));
        let out = s.run(args, &env);
        assert!(out.status.success(), "{}", text(&out));
        let log = s.log();
        index(&log, "brew install --HEAD rzorzal/clusia/clusia");
        assert!(!log.iter().any(|l| l.contains("/releases/")), "{log:#?}");
    }
}

#[test]
fn a_dry_run_shows_the_download_and_the_checksum() {
    let s = Sandbox::new();
    let out = s.run(&["--dry-run"], &[]);
    assert!(out.status.success(), "{}", text(&out));
    let shown = text(&out);
    assert!(shown.contains("SHA256SUMS"), "{shown}");
    assert!(shown.contains("com.apple.quarantine"), "{shown}");
    assert!(s.log().iter().all(|l| !l.starts_with("curl")));
}

#[test]
fn a_version_downloads_that_release_and_installs_it() {
    for (args, env) in [
        (&["--version", "0.1.1"][..], &[][..]),
        (&["--version", "v0.1.1"][..], &[][..]),
        (&[][..], &[("CLUSIA_VERSION", "0.1.1")][..]),
    ] {
        let s = Sandbox::new();
        s.release(None);
        let release = s.release_env();
        let mut env = env.to_vec();
        env.push(("FAKE_RELEASE", &release));
        let out = s.run(args, &env);
        assert!(out.status.success(), "{}", text(&out));
        let log = s.log();
        let tagged = "https://github.com/rzorzal/clusia/releases/download/v0.1.1";
        for file in ["SHA256SUMS", TARBALL] {
            assert!(
                log.iter()
                    .any(|l| l.starts_with("curl ") && l.ends_with(&format!("{tagged}/{file}"))),
                "no {file} download from v0.1.1 in {log:#?}"
            );
        }
        assert!(!log.iter().any(|l| l.contains("/latest/")), "{log:#?}");
        assert!(
            log.iter()
                .any(|l| l.starts_with("release-clusia install --from ")),
            "{log:#?}"
        );
    }
}

#[test]
fn latest_is_the_default_version_and_can_be_named() {
    let s = Sandbox::new();
    s.release(None);
    let release = s.release_env();
    let out = s.run(&["--version", "latest"], &[("FAKE_RELEASE", &release)]);
    assert!(out.status.success(), "{}", text(&out));
    let latest = "https://github.com/rzorzal/clusia/releases/latest/download";
    assert!(
        s.log()
            .iter()
            .any(|l| l.starts_with("curl ") && l.ends_with(&format!("{latest}/{TARBALL}"))),
        "{:#?}",
        s.log()
    );
}

#[test]
fn a_version_with_no_release_stops_without_building() {
    let s = Sandbox::new();
    let out = s.run(&["--version", "9.9.9"], &[]);
    assert!(!out.status.success());
    assert!(
        text(&out).contains("there is no Clúsia v9.9.9 release"),
        "{}",
        text(&out)
    );
    let log = s.log();
    assert!(
        !log.iter().any(|l| l.starts_with("git ")
            || l.starts_with("cargo ")
            || l.starts_with("brew install")
            || l.contains("install --from")),
        "{log:#?}"
    );
}

#[test]
fn a_version_that_is_not_one_or_comes_with_a_source_build_is_refused() {
    for args in [
        &["--version", "banana"][..],
        &["--version"][..],
        &["--version", "0.1.1", "--from-source"][..],
        &["--version", "0.1.1", "--ref", "main"][..],
    ] {
        let s = Sandbox::new();
        let out = s.run(args, &[]);
        assert_eq!(out.status.code(), Some(2), "{args:?}: {}", text(&out));
        assert!(!text(&out).contains(" 2\n"), "{}", text(&out));
        assert!(s.log().iter().all(|l| !l.starts_with("curl")), "{args:?}");
    }
}

#[test]
fn a_dry_run_shows_the_release_the_version_names() {
    let s = Sandbox::new();
    let out = s.run(&["--dry-run", "--version", "0.1.1"], &[]);
    assert!(out.status.success(), "{}", text(&out));
    let shown = text(&out);
    assert!(
        shown.contains("https://github.com/rzorzal/clusia/releases/download/v0.1.1/SHA256SUMS"),
        "{shown}"
    );
    assert!(s.log().iter().all(|l| !l.starts_with("curl")));
}
