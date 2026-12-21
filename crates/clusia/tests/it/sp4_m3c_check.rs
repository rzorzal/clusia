//! The load owner-check script parses, keeps to the owner's own `rzorzal/*` pull requests and
//! asks before every step that spends or starts something; the docs document the feature.

use std::path::PathBuf;
use std::process::Command;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn source() -> String {
    std::fs::read_to_string(root().join("scripts/sp4-m3c-check.sh")).unwrap()
}

fn docs() -> String {
    std::fs::read_to_string(root().join("docs/run-the-change.md")).unwrap()
}

fn contributing() -> String {
    std::fs::read_to_string(root().join("CONTRIBUTING.md")).unwrap()
}

#[test]
fn the_script_parses() {
    let out = Command::new("bash")
        .arg("-n")
        .arg(root().join("scripts/sp4-m3c-check.sh"))
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn it_keeps_to_the_owners_pull_requests_and_asks_before_each_step() {
    let text = source();
    assert!(text.contains("[ -n \"$PR\" ] || PR=\"rzorzal/clusia-sample-node#1\""));
    assert!(text.contains("if [ \"$OWNER\" != rzorzal ]; then"));
    for command in [
        "clusia tests \"$PR\" --write-loads",
        "clusia system start \"$PR\" --main",
        "clusia tests \"$PR\" --run-load \"$SLUG\" --on-main",
    ] {
        let at = text.find(command).unwrap_or_else(|| panic!("{command}"));
        let asked = text[..at].rfind("go_on ").expect("a question first");
        assert!(
            !text[asked..at].contains("\nsay "),
            "{command} runs without its own question"
        );
    }
    // A system it started is stopped however it ends.
    assert!(text.contains("clusia system stop \"$PR\" --main >/dev/null"));
    assert!(!text.contains("--yes"), "it approves nothing for you");
}

#[test]
fn the_docs_document_load_this_pr_vs_main() {
    let text = docs();
    let section = text
        .split("## Load: this PR vs main\n")
        .nth(1)
        .expect("the section exists");
    let section = section.split("\n## ").next().unwrap();
    for needle in [
        "clusia system start owner/repo#123 --main",
        "--write-loads",
        "--loads",
        "--run-load SLUG",
        "--on-main",
        "alternate",
        "warm-up",
        "127.0.0.1",
        "round 2/3 · main · p95 41.2 ms · 812.4 req/s · 0 errors",
        "`130` stopped",
        "Never",
    ] {
        assert!(section.contains(needle), "{needle}");
    }
    let contributing = contributing();
    let line = contributing
        .lines()
        .find(|l| l.starts_with("- `sp4-m3c-check.sh"))
        .expect("CONTRIBUTING lists the check");
    assert!(line.contains("rzorzal/clusia-sample-node#1"), "{line}");
}
