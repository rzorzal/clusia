//! The Homebrew formula installs the release's four programs (or builds them with `--HEAD`) and
//! leaves every change to the system (the app bundle, launchd, the Keychain) to `clusia install`.

const FORMULA: &str = include_str!("../../../../packaging/homebrew/clusia.rb");
const WORKSPACE: &str = include_str!("../../../../Cargo.toml");

fn caveats() -> &'static str {
    FORMULA
        .split("def caveats")
        .nth(1)
        .and_then(|rest| rest.split("\n  end").next())
        .expect("the formula has caveats")
}

fn workspace_version() -> &'static str {
    WORKSPACE
        .lines()
        .find_map(|l| l.strip_prefix("version = "))
        .expect("workspace version")
        .trim_matches('"')
}

#[test]
fn installs_the_four_programs_of_the_release_or_builds_them_at_head() {
    assert!(FORMULA.contains("%w[clusia clusiad clusia-tray clusia-app]"));
    assert!(FORMULA.contains(r#"(libexec/"bin").install programs"#));
    assert!(FORMULA.contains(r#"bin.install_symlink libexec/"bin/clusia""#));
    let head = FORMULA
        .split("  head do")
        .nth(1)
        .and_then(|rest| rest.split("\n  end").next())
        .expect("a head block");
    assert!(
        head.contains(r#"depends_on "rust" => :build"#),
        "only a head build needs Rust"
    );
    assert!(FORMULA.contains("if build.head?"));
    assert!(FORMULA.contains("std_cargo_args(root: libexec"));
}

#[test]
fn the_stable_url_is_the_release_tarball_of_the_workspace_version() {
    let version = workspace_version();
    assert!(FORMULA.contains(&format!(
        "\n  url \"https://github.com/rzorzal/clusia/releases/download/v{version}/clusia-macos-universal.tar.gz\""
    )));
    assert!(FORMULA.contains(&format!("\n  version \"{version}\"")));
    let sha = FORMULA
        .lines()
        .find_map(|l| l.trim().strip_prefix("sha256 \""))
        .and_then(|rest| rest.strip_suffix('"'))
        .expect("a sha256");
    assert!(
        sha.len() == 64 && sha.bytes().all(|b| b.is_ascii_hexdigit()),
        "{sha}"
    );
}

#[test]
fn the_repository_is_the_workspace_repository() {
    let repository = WORKSPACE
        .lines()
        .find_map(|l| l.strip_prefix("repository = "))
        .expect("workspace repository")
        .trim_matches('"');
    assert!(FORMULA.contains(&format!("homepage \"{repository}\"")));
    assert!(FORMULA.contains(&format!("url \"{repository}.git\", branch: \"main\"")));
}

#[test]
fn launchd_and_the_system_belong_to_clusia_install() {
    for forbidden in ["service do", "launchctl", "sudo", "/Library/LaunchAgents"] {
        assert!(!FORMULA.contains(forbidden), "{forbidden} in the formula");
    }
    let caveats = caveats();
    assert!(caveats.contains("clusia install --from #{opt_libexec}/bin"));
    assert!(caveats.contains("/Applications"));
    assert!(caveats.contains("brew upgrade"));
    assert!(caveats.contains("clusia uninstall"));
    assert!(caveats.contains("notifications"));
}

#[test]
fn the_formula_test_changes_nothing() {
    let test = FORMULA
        .split("  test do")
        .nth(1)
        .expect("the formula has a test");
    assert!(test.contains("--dry-run"));
    assert!(test.contains("Clusia.app"));
}

#[test]
fn the_caveats_say_when_macos_asks_about_notifications() {
    // The tray asks a few seconds after you open the app, not at the first notification.
    assert!(
        caveats().contains("after you open Clusia.app"),
        "{}",
        caveats()
    );
    assert!(!caveats().contains("has something to tell you"));
}

#[test]
fn bump_formula_points_the_stable_url_at_a_release_and_keeps_head() {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let dir = tempfile::tempdir().unwrap();
    let formula = dir.path().join("clusia.rb");
    std::fs::write(&formula, FORMULA).unwrap();
    let sha = "ab".repeat(32);
    let sums = dir.path().join("SHA256SUMS");
    std::fs::write(&sums, format!("{sha}  clusia-macos-universal.tar.gz\n")).unwrap();
    let run = |tag: &str| {
        std::process::Command::new("bash")
            .arg(root.join("scripts/bump-formula.sh"))
            .arg(tag)
            .arg(&formula)
            .arg("--sums")
            .arg(&sums)
            .env("PATH", "/usr/bin:/bin")
            .output()
            .unwrap()
    };
    let out = run("v9.8.7");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let bumped = std::fs::read_to_string(&formula).unwrap();
    assert!(bumped.contains(
        "\n  url \"https://github.com/rzorzal/clusia/releases/download/v9.8.7/clusia-macos-universal.tar.gz\""
    ));
    assert!(bumped.contains("\n  version \"9.8.7\""));
    assert!(bumped.contains(&format!("\n  sha256 \"{sha}\"")));
    assert!(bumped.contains("    url \"https://github.com/rzorzal/clusia.git\", branch: \"main\""));
    assert_eq!(bumped.lines().count(), FORMULA.lines().count());

    assert_eq!(run("main").status.code(), Some(2), "only a release tag");
}
