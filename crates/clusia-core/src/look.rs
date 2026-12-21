//! Look here first: where the risk of a pull request is, from what Clúsia already knows. The
//! changes are ranked by plain signals (risky paths and code, callers, tests, findings, open
//! comments, size), each kept as a reason a person can check, and low-risk changes go to a
//! *safe to skim* group. Pure and deterministic: no agent turn, no I/O.

use std::cmp::Reverse;
use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::checks::{CheckKind, Finding, Severity};
use crate::hunks::parse_hunk_header;
use crate::prdata::{FileDiff, ReviewThread};

/// A hunk with fewer changed lines is too small to judge alone: the small hunks of a file are
/// ranked together.
pub const SMALL_HUNK: u32 = 4;
/// A change of at least this many lines says so in its reasons.
pub const LARGE_CHANGE: u32 = 80;
/// Fewer callers than this are not worth a reason.
pub const CALLERS_SHOWN: u32 = 3;
/// Seconds of reading per changed line of a ranked change, and per file it is in.
const SECS_PER_LINE: u32 = 8;
const SECS_PER_FILE: u32 = 30;
/// Seconds of reading per change that is safe to skim.
const SECS_PER_SKIM: u32 = 15;

/// Head-side lines of a change, first to last.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct LineSpan {
    pub start: u32,
    pub end: u32,
}

/// A risky kind of code or file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RiskArea {
    Auth,
    Crypto,
    Sql,
    Migration,
    Concurrency,
    Unsafe,
    Ci,
    Dependencies,
    Config,
}

/// Why a change is low risk.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkimKind {
    Lockfile,
    Generated,
    Renamed,
    Docs,
    Tests,
    Binary,
    Formatting,
}

/// One reason a change ranks where it does. Each one is a fact the reviewer can check.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Reason {
    /// A security finding on these lines; `high` when one of them is high severity.
    SecurityFinding {
        count: u32,
        high: bool,
    },
    AuditFinding {
        count: u32,
    },
    /// Review threads on these lines that are neither resolved nor outdated.
    OpenComments {
        count: u32,
    },
    Risk {
        area: RiskArea,
    },
    /// The most callers of a changed function in these lines, in the call graph.
    Callers {
        count: u32,
    },
    /// A changed function's signature changed.
    SignatureChanged,
    /// Source code changed, and no test file of the pull request goes with it.
    NoTestChanged,
    Large {
        lines: u32,
    },
    /// No other reason: just the size.
    Lines {
        lines: u32,
    },
}

impl Reason {
    /// How much the reason weighs in the ranking. Never shown.
    fn weight(&self) -> u32 {
        match *self {
            Reason::SecurityFinding { count, high } => {
                100 + if high { 60 } else { 0 } + 10 * count.min(5)
            }
            Reason::AuditFinding { count } => 60 + 10 * count.min(5),
            Reason::OpenComments { count } => 30 * count.min(3),
            Reason::Risk { area } => match area {
                RiskArea::Auth | RiskArea::Crypto | RiskArea::Sql | RiskArea::Migration => 50,
                RiskArea::Concurrency | RiskArea::Unsafe => 40,
                RiskArea::Ci => 35,
                RiskArea::Dependencies => 30,
                RiskArea::Config => 25,
            },
            Reason::Callers { count } => 2 * count.min(30),
            Reason::SignatureChanged => 20,
            Reason::NoTestChanged => 20,
            Reason::Large { .. } | Reason::Lines { .. } => 0,
        }
    }
}

/// A change to look at, with its reasons strongest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LookItem {
    pub path: String,
    /// `None`: the whole file (no patch, or a deleted file).
    pub lines: Option<LineSpan>,
    /// The hunks the item stands for: more than one when small hunks are ranked together.
    pub hunks: u32,
    pub added: u32,
    pub removed: u32,
    pub reasons: Vec<Reason>,
}

/// A change that is safe to skim.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkimItem {
    pub path: String,
    /// `None`: the whole file.
    pub lines: Option<LineSpan>,
    pub added: u32,
    pub removed: u32,
    pub why: SkimKind,
}

/// Whether the callers of changed functions were counted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CallersState {
    Counted,
    /// The call graph is being built; callers count once it is ready.
    Pending,
    /// The call graph could not be built, or was not asked for.
    #[default]
    Unavailable,
}

/// The opening page of a review.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct LookFirst {
    /// Strongest first.
    pub ranked: Vec<LookItem>,
    /// By path, then line.
    pub skim: Vec<SkimItem>,
    /// A guess at the minutes the whole pull request takes to read, and the share of them that
    /// is safe to skim.
    pub minutes: u32,
    pub skim_minutes: u32,
    #[serde(default)]
    pub callers: CallersState,
}

/// A changed function at head, as the call graph knows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangedSpan {
    pub path: String,
    pub start_line: u32,
    pub end_line: u32,
    pub callers: u32,
    pub signature_changed: bool,
}

/// What the page is ranked from.
#[derive(Debug, Clone, Copy, Default)]
pub struct LookInput<'a> {
    pub files: &'a [FileDiff],
    pub threads: &'a [ReviewThread],
    /// Open findings of the checks on the current head (not dismissed).
    pub findings: &'a [Finding],
    pub functions: &'a [ChangedSpan],
    pub callers: CallersState,
}

/// One hunk of a patch: its head-side changed lines and the text of its changed lines.
#[derive(Debug, Clone, Default)]
struct PatchHunk {
    span: Option<LineSpan>,
    added: u32,
    removed: u32,
    added_text: Vec<String>,
    removed_text: Vec<String>,
}

fn widen(span: &mut Option<LineSpan>, line: u32) {
    *span = Some(match *span {
        Some(s) => LineSpan {
            start: s.start.min(line),
            end: s.end.max(line),
        },
        None => LineSpan {
            start: line,
            end: line,
        },
    });
}

/// The hunks of a GitHub patch. A removed line sits at the head line that follows it.
fn patch_hunks(patch: &str) -> Vec<PatchHunk> {
    let mut hunks: Vec<PatchHunk> = Vec::new();
    let mut new_line = 0u32;
    for line in patch.lines() {
        if let Some(h) = parse_hunk_header(line) {
            new_line = h.new_start;
            hunks.push(PatchHunk::default());
            continue;
        }
        let Some(hunk) = hunks.last_mut() else {
            continue;
        };
        if let Some(text) = line.strip_prefix('+') {
            widen(&mut hunk.span, new_line.max(1));
            hunk.added += 1;
            hunk.added_text.push(text.to_string());
            new_line = new_line.saturating_add(1);
        } else if let Some(text) = line.strip_prefix('-') {
            widen(&mut hunk.span, new_line.max(1));
            hunk.removed += 1;
            hunk.removed_text.push(text.to_string());
        } else if line.starts_with('\\') {
            // `\ No newline at end of file`
        } else {
            new_line = new_line.saturating_add(1);
        }
    }
    hunks.retain(|h| h.added + h.removed > 0);
    hunks
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn extension(path: &str) -> Option<String> {
    let name = file_name(path);
    let (stem, ext) = name.rsplit_once('.')?;
    (!stem.is_empty()).then(|| ext.to_ascii_lowercase())
}

fn dirs(path: &str) -> impl DoubleEndedIterator<Item = String> + '_ {
    let mut parts: Vec<&str> = path.split('/').collect();
    parts.pop();
    parts.into_iter().map(str::to_ascii_lowercase)
}

const LOCKFILES: &[&str] = &[
    "cargo.lock",
    "package-lock.json",
    "npm-shrinkwrap.json",
    "yarn.lock",
    "pnpm-lock.yaml",
    "bun.lockb",
    "go.sum",
    "gemfile.lock",
    "poetry.lock",
    "pipfile.lock",
    "uv.lock",
    "composer.lock",
    "flake.lock",
    "podfile.lock",
    "mix.lock",
    "package.resolved",
];

const MANIFESTS: &[&str] = &[
    "cargo.toml",
    "package.json",
    "go.mod",
    "pyproject.toml",
    "requirements.txt",
    "pipfile",
    "setup.py",
    "setup.cfg",
    "gemfile",
    "pom.xml",
    "build.gradle",
    "build.gradle.kts",
    "composer.json",
    "mix.exs",
    "package.swift",
    "podfile",
];

const CODE: &[&str] = &[
    "rs", "go", "py", "ts", "tsx", "js", "jsx", "mjs", "cjs", "java", "kt", "kts", "rb", "swift",
    "c", "cc", "cpp", "cxx", "h", "hpp", "cs", "php", "scala", "m", "mm", "ex", "exs", "dart",
    "lua", "sh",
];

fn is_lockfile(path: &str) -> bool {
    LOCKFILES.contains(&file_name(path).to_ascii_lowercase().as_str())
}

fn is_manifest(path: &str) -> bool {
    let name = file_name(path).to_ascii_lowercase();
    MANIFESTS.contains(&name.as_str())
        || (name.starts_with("requirements") && name.ends_with(".txt"))
}

fn is_code(path: &str) -> bool {
    extension(path).is_some_and(|e| CODE.contains(&e.as_str()))
}

/// A test file by its path: in a test folder, or named as a test.
pub fn is_test_path(path: &str) -> bool {
    let name = file_name(path).to_ascii_lowercase();
    let stem = name.split('.').next().unwrap_or(&name);
    dirs(path).any(|d| {
        matches!(
            d.as_str(),
            "test" | "tests" | "__tests__" | "spec" | "specs" | "testdata" | "fixtures"
        )
    }) || stem.ends_with("_test")
        || stem.ends_with("_spec")
        || stem.starts_with("test_")
        || name.contains(".test.")
        || name.contains(".spec.")
        || name.ends_with(".snap")
}

fn is_docs(path: &str) -> bool {
    let name = file_name(path).to_ascii_lowercase();
    let ext = extension(path);
    matches!(ext.as_deref(), Some("md" | "mdx" | "rst" | "adoc"))
        || [
            "readme",
            "changelog",
            "license",
            "contributing",
            "authors",
            "notice",
        ]
        .iter()
        .any(|p| name.starts_with(p))
        || dirs(path).next().is_some_and(|d| d == "docs" || d == "doc")
}

fn is_generated_path(path: &str) -> bool {
    let name = file_name(path).to_ascii_lowercase();
    dirs(path).any(|d| {
        matches!(
            d.as_str(),
            "generated" | "__generated__" | "vendor" | "dist"
        )
    }) || name.ends_with(".min.js")
        || name.ends_with(".min.css")
        || name.ends_with(".pb.go")
        || name.ends_with("_pb2.py")
        || name.ends_with(".g.dart")
        || name.contains(".generated.")
}

fn says_generated(text: &[String]) -> bool {
    text.iter().take(20).any(|l| {
        l.contains("@generated") || l.contains("DO NOT EDIT") || l.contains("Code generated")
    })
}

/// The risky areas a path is in.
fn path_areas(path: &str) -> BTreeSet<RiskArea> {
    let lower = path.to_ascii_lowercase();
    let name = file_name(&lower);
    let mut areas = BTreeSet::new();
    if lower.starts_with(".github/workflows/")
        || lower.starts_with(".circleci/")
        || lower.starts_with(".buildkite/")
        || name == ".gitlab-ci.yml"
        || name == "jenkinsfile"
    {
        areas.insert(RiskArea::Ci);
    } else if is_manifest(path) {
        areas.insert(RiskArea::Dependencies);
    } else if matches!(
        extension(path).as_deref(),
        Some("toml" | "yaml" | "yml" | "ini" | "conf" | "cfg" | "properties" | "env")
    ) || name.starts_with(".env")
        || name == "dockerfile"
        || name.starts_with("docker-compose")
        || (name.ends_with(".json") && (name.contains("config") || name.contains("settings")))
    {
        areas.insert(RiskArea::Config);
    }
    let segments: Vec<&str> = lower
        .split(['/', '.', '_', '-'])
        .filter(|s| !s.is_empty())
        .collect();
    let has = |words: &[&str]| {
        segments
            .iter()
            .any(|s| words.iter().any(|w| s.starts_with(w)))
    };
    if has(&["migration", "migrate"]) {
        areas.insert(RiskArea::Migration);
    }
    if extension(path).as_deref() == Some("sql") && !areas.contains(&RiskArea::Migration) {
        areas.insert(RiskArea::Sql);
    }
    if has(&[
        "auth",
        "login",
        "oauth",
        "permission",
        "password",
        "credential",
        "keychain",
        "secret",
    ]) {
        areas.insert(RiskArea::Auth);
    }
    if has(&["crypto", "cipher", "tls", "ssl", "hmac"]) {
        areas.insert(RiskArea::Crypto);
    }
    areas
}

/// A comment line, whose words are not code.
fn is_comment(line: &str) -> bool {
    let t = line.trim_start();
    t.starts_with("//") || t.starts_with("/*") || t.starts_with('*') || t.starts_with("# ")
}

fn words(line: &str) -> impl Iterator<Item = String> + '_ {
    line.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_ascii_lowercase)
}

const SQL_PAIRS: &[(&str, &str)] = &[
    ("SELECT ", " FROM "),
    ("INSERT INTO", ""),
    ("UPDATE ", " SET "),
    ("DELETE FROM", ""),
    ("CREATE TABLE", ""),
    ("ALTER TABLE", ""),
    ("DROP TABLE", ""),
    ("CREATE INDEX", ""),
    (" JOIN ", " ON "),
];

/// The risky areas the changed code of a hunk is in.
fn code_areas(lines: &[&String]) -> BTreeSet<RiskArea> {
    let mut areas = BTreeSet::new();
    for line in lines.iter().filter(|l| !is_comment(l)) {
        if SQL_PAIRS
            .iter()
            .any(|(a, b)| line.contains(a) && (b.is_empty() || line.contains(b)))
        {
            areas.insert(RiskArea::Sql);
        }
        for w in words(line) {
            let w = w.as_str();
            if matches!(
                w,
                "password"
                    | "passwd"
                    | "bearer"
                    | "jwt"
                    | "csrf"
                    | "apikey"
                    | "credential"
                    | "credentials"
            ) || w.starts_with("authoriz")
                || w.starts_with("authentic")
                || w.starts_with("oauth")
            {
                areas.insert(RiskArea::Auth);
            }
            if matches!(
                w,
                "sha1"
                    | "sha256"
                    | "sha512"
                    | "md5"
                    | "hmac"
                    | "aes"
                    | "rsa"
                    | "ecdsa"
                    | "ed25519"
                    | "cipher"
                    | "nonce"
                    | "pbkdf2"
                    | "bcrypt"
                    | "argon2"
                    | "scrypt"
                    | "x509"
            ) || w.starts_with("encrypt")
                || w.starts_with("decrypt")
            {
                areas.insert(RiskArea::Crypto);
            }
            if matches!(
                w,
                "mutex"
                    | "rwlock"
                    | "condvar"
                    | "semaphore"
                    | "spawn"
                    | "lock"
                    | "unlock"
                    | "barrier"
                    | "waitgroup"
                    | "goroutine"
                    | "synchronized"
                    | "threading"
                    | "volatile"
            ) || w.starts_with("atomic")
            {
                areas.insert(RiskArea::Concurrency);
            }
            if w == "unsafe" {
                areas.insert(RiskArea::Unsafe);
            }
        }
    }
    areas
}

/// The text without whitespace: two hunks that differ only there are formatting.
fn squeezed(lines: &[String]) -> String {
    lines
        .iter()
        .flat_map(|l| l.chars())
        .filter(|c| !c.is_whitespace())
        .collect()
}

fn is_formatting(h: &PatchHunk) -> bool {
    squeezed(&h.added_text) == squeezed(&h.removed_text)
}

/// The test markers a hunk's added lines may carry.
fn adds_tests(h: &PatchHunk) -> bool {
    h.added_text.iter().any(|l| {
        let t = l.trim_start();
        t.starts_with("#[test]")
            || t.starts_with("#[tokio::test")
            || t.starts_with("#[cfg(test)]")
            || t.starts_with("mod tests")
            || t.starts_with("def test_")
            || t.starts_with("func Test")
            || t.starts_with("it(")
            || t.starts_with("test(")
            || t.starts_with("describe(")
    })
}

/// Whether a test file of the pull request goes with `path`: one named after its file.
fn tested_by(path: &str, tests: &[&str]) -> bool {
    let name = file_name(path).to_ascii_lowercase();
    let stem = name.split('.').next().unwrap_or(&name);
    let stem = if stem == "mod" || stem == "lib" || stem == "index" || stem == "main" {
        // The folder names the module.
        dirs(path).next_back().unwrap_or_default()
    } else {
        stem.to_string()
    };
    stem.len() >= 3
        && tests.iter().any(|t| {
            t.to_ascii_lowercase()
                .split(['/', '.', '_', '-'])
                .any(|s| s == stem)
        })
}

fn in_span(span: Option<LineSpan>, line: Option<u32>) -> bool {
    match (span, line) {
        (Some(s), Some(l)) => (s.start..=s.end).contains(&l),
        // A whole-file item takes every place in the file.
        (None, _) => true,
        (Some(_), None) => false,
    }
}

fn overlaps(span: Option<LineSpan>, start: u32, end: u32) -> bool {
    match span {
        Some(s) => s.start <= end && start <= s.end,
        None => true,
    }
}

/// The findings, comments, callers and signature changes on `span` of `path`.
fn evidence(input: &LookInput, path: &str, span: Option<LineSpan>, reasons: &mut Vec<Reason>) {
    let on: Vec<&Finding> = input
        .findings
        .iter()
        .filter(|f| f.file == path)
        .filter(|f| match (f.first_line(), f.last_line()) {
            (Some(a), Some(b)) => overlaps(span, a.min(b), a.max(b)),
            _ => true,
        })
        .collect();
    let security: Vec<&&Finding> = on
        .iter()
        .filter(|f| f.kind == CheckKind::Security)
        .collect();
    if !security.is_empty() {
        reasons.push(Reason::SecurityFinding {
            count: security.len() as u32,
            high: security.iter().any(|f| f.severity == Some(Severity::High)),
        });
    }
    let audit = on.iter().filter(|f| f.kind == CheckKind::Audit).count() as u32;
    if audit > 0 {
        reasons.push(Reason::AuditFinding { count: audit });
    }
    let comments = input
        .threads
        .iter()
        .filter(|t| t.path == path && !t.is_resolved && !t.is_outdated)
        .filter(|t| in_span(span, t.line))
        .count() as u32;
    if comments > 0 {
        reasons.push(Reason::OpenComments { count: comments });
    }
    let touched: Vec<&ChangedSpan> = input
        .functions
        .iter()
        .filter(|f| f.path == path && overlaps(span, f.start_line, f.end_line))
        .collect();
    let callers = touched.iter().map(|f| f.callers).max().unwrap_or(0);
    if callers >= CALLERS_SHOWN {
        reasons.push(Reason::Callers { count: callers });
    }
    if touched.iter().any(|f| f.signature_changed) {
        reasons.push(Reason::SignatureChanged);
    }
}

/// Orders reasons strongest first; equal ones keep the order they were found in.
fn finish(mut reasons: Vec<Reason>, added: u32, removed: u32) -> Vec<Reason> {
    let lines = added + removed;
    if lines >= LARGE_CHANGE {
        reasons.push(Reason::Large { lines });
    }
    if reasons.is_empty() {
        reasons.push(Reason::Lines { lines });
    }
    reasons.sort_by_key(|r| Reverse(r.weight()));
    reasons
}

/// What a file is when all of it is safe to skim.
fn file_skim(file: &FileDiff, hunks: &[PatchHunk]) -> Option<SkimKind> {
    let path = file.path.as_str();
    if is_lockfile(path) {
        return Some(SkimKind::Lockfile);
    }
    let added: Vec<String> = hunks.iter().flat_map(|h| h.added_text.clone()).collect();
    if is_generated_path(path) || says_generated(&added) {
        return Some(SkimKind::Generated);
    }
    if file.status == "renamed" && file.additions + file.deletions == 0 {
        return Some(SkimKind::Renamed);
    }
    if is_docs(path) {
        return Some(SkimKind::Docs);
    }
    if is_test_path(path) {
        return Some(SkimKind::Tests);
    }
    if file.patch.is_none() && file.additions + file.deletions == 0 {
        return Some(SkimKind::Binary);
    }
    if !hunks.is_empty() && hunks.iter().all(is_formatting) {
        return Some(SkimKind::Formatting);
    }
    None
}

fn count(n: u64) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// Ranks the changes of a pull request.
pub fn look_first(input: &LookInput) -> LookFirst {
    let tests: Vec<&str> = input
        .files
        .iter()
        .map(|f| f.path.as_str())
        .filter(|p| is_test_path(p))
        .collect();
    let mut ranked: Vec<(u32, LookItem)> = Vec::new();
    let mut skim: Vec<SkimItem> = Vec::new();
    let mut secs: u32 = 0;
    let mut skim_secs: u32 = 0;
    for file in input.files {
        let path = file.path.as_str();
        let hunks = file.patch.as_deref().map(patch_hunks).unwrap_or_default();
        let deleted = file.status == "removed";
        let whole: Option<LineSpan> = None;
        let mut flagged = Vec::new();
        evidence(input, path, whole, &mut flagged);
        let flagged = flagged.iter().any(|r| {
            matches!(
                r,
                Reason::SecurityFinding { .. }
                    | Reason::AuditFinding { .. }
                    | Reason::OpenComments { .. }
            )
        });
        if let Some(why) = file_skim(file, &hunks).filter(|_| !flagged) {
            skim.push(SkimItem {
                path: path.to_string(),
                lines: None,
                added: count(file.additions),
                removed: count(file.deletions),
                why,
            });
            skim_secs += SECS_PER_SKIM;
            continue;
        }
        let file_areas = path_areas(path);
        let source = is_code(path) && !is_test_path(path);
        let tested = tested_by(path, &tests) || hunks.iter().any(adds_tests);
        // A file with no hunks to read (no patch, or deleted) is one whole-file item.
        let groups: Vec<(Option<LineSpan>, Vec<&PatchHunk>)> = if hunks.is_empty() || deleted {
            vec![(None, hunks.iter().collect())]
        } else {
            let mut groups: Vec<(Option<LineSpan>, Vec<&PatchHunk>)> = Vec::new();
            let mut small: Vec<&PatchHunk> = Vec::new();
            let mut format: Vec<&PatchHunk> = Vec::new();
            for h in &hunks {
                if is_formatting(h) {
                    format.push(h);
                } else if h.added + h.removed < SMALL_HUNK {
                    small.push(h);
                } else {
                    groups.push((h.span, vec![h]));
                }
            }
            if !small.is_empty() {
                let span =
                    small
                        .iter()
                        .fold(None, |acc: Option<LineSpan>, h| match (acc, h.span) {
                            (Some(a), Some(b)) => Some(LineSpan {
                                start: a.start.min(b.start),
                                end: a.end.max(b.end),
                            }),
                            (a, b) => a.or(b),
                        });
                groups.push((span, small));
            }
            if !format.is_empty() {
                let first = format.iter().filter_map(|h| h.span).min();
                let last = format.iter().filter_map(|h| h.span).max();
                skim.push(SkimItem {
                    path: path.to_string(),
                    lines: first.zip(last).map(|(a, b)| LineSpan {
                        start: a.start,
                        end: b.end,
                    }),
                    added: format.iter().map(|h| h.added).sum(),
                    removed: format.iter().map(|h| h.removed).sum(),
                    why: SkimKind::Formatting,
                });
                skim_secs += SECS_PER_SKIM;
            }
            groups
        };
        secs += SECS_PER_FILE;
        for (span, group) in groups {
            let (added, removed) = if group.is_empty() {
                (count(file.additions), count(file.deletions))
            } else {
                (
                    group.iter().map(|h| h.added).sum(),
                    group.iter().map(|h| h.removed).sum(),
                )
            };
            let changed: Vec<&String> = group
                .iter()
                .flat_map(|h| h.added_text.iter().chain(&h.removed_text))
                .collect();
            let mut reasons = Vec::new();
            evidence(input, path, span, &mut reasons);
            let mut areas = file_areas.clone();
            areas.extend(code_areas(&changed));
            reasons.extend(areas.into_iter().map(|area| Reason::Risk { area }));
            if source && !tested && added > 0 {
                reasons.push(Reason::NoTestChanged);
            }
            let reasons = finish(reasons, added, removed);
            let size = (added + removed / 2) / 4;
            let weight = reasons.iter().map(Reason::weight).sum::<u32>() + size.min(40);
            secs += (added + removed) * SECS_PER_LINE;
            ranked.push((
                weight,
                LookItem {
                    path: path.to_string(),
                    lines: span,
                    hunks: group.len().max(1) as u32,
                    added,
                    removed,
                    reasons,
                },
            ));
        }
    }
    ranked.sort_by(|(wa, a), (wb, b)| {
        wb.cmp(wa)
            .then_with(|| (b.added + b.removed).cmp(&(a.added + a.removed)))
            .then_with(|| a.path.cmp(&b.path))
            .then_with(|| a.lines.cmp(&b.lines))
    });
    skim.sort_by(|a, b| a.path.cmp(&b.path).then_with(|| a.lines.cmp(&b.lines)));
    let total = secs + skim_secs;
    LookFirst {
        ranked: ranked.into_iter().map(|(_, item)| item).collect(),
        skim,
        minutes: if total == 0 { 0 } else { total.div_ceil(60) },
        skim_minutes: (skim_secs + 30) / 60,
        callers: input.callers,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draft::Side;

    fn file(path: &str, patch: &str) -> FileDiff {
        let added = patch.lines().filter(|l| l.starts_with('+')).count() as u64;
        let removed = patch.lines().filter(|l| l.starts_with('-')).count() as u64;
        FileDiff {
            path: path.into(),
            previous_path: None,
            status: "modified".into(),
            additions: added,
            deletions: removed,
            patch: Some(patch.into()),
        }
    }

    /// A hunk at `start` that adds `n` lines of `text`.
    fn adds(start: u32, n: u32, text: &str) -> String {
        let mut s = format!("@@ -{start},0 +{start},{n} @@\n");
        for _ in 0..n {
            s.push_str(&format!("+{text}\n"));
        }
        s
    }

    fn rank(files: &[FileDiff]) -> LookFirst {
        look_first(&LookInput {
            files,
            ..LookInput::default()
        })
    }

    fn finding(kind: CheckKind, file: &str, line: u32, severity: Option<Severity>) -> Finding {
        Finding {
            id: format!("{file}:{line}"),
            kind,
            area: "security".into(),
            severity,
            title: "t".into(),
            file: file.into(),
            line: Some(line),
            start_line: None,
            end_line: None,
            body: String::new(),
            comment: String::new(),
            code: None,
            anchored: true,
        }
    }

    fn thread(path: &str, line: u32, resolved: bool) -> ReviewThread {
        ReviewThread {
            id: format!("PRRT_{path}_{line}"),
            is_resolved: resolved,
            is_outdated: false,
            path: path.into(),
            line: Some(line),
            start_line: None,
            side: Side::Right,
            viewer_can_reply: true,
            viewer_can_resolve: true,
            comments: Vec::new(),
        }
    }

    #[test]
    fn a_sql_change_ranks_above_a_larger_plain_one() {
        let page = rank(&[
            file("src/view.rs", &adds(1, 30, "let label = name.to_string();")),
            file(
                "src/store.rs",
                &adds(10, 5, r#"db.run("SELECT id FROM users WHERE id = ?");"#),
            ),
        ]);
        assert_eq!(page.ranked[0].path, "src/store.rs");
        assert_eq!(
            page.ranked[0].reasons[0],
            Reason::Risk {
                area: RiskArea::Sql
            }
        );
        assert_eq!(page.ranked[0].lines, Some(LineSpan { start: 10, end: 14 }));
    }

    #[test]
    fn the_ranking_is_the_same_whatever_order_the_files_come_in() {
        let files = vec![
            file("src/a.rs", &adds(1, 6, "let x = 1;")),
            file("src/b.rs", &adds(1, 6, "let x = 1;")),
            file("src/auth/login.rs", &adds(1, 6, "let x = 1;")),
        ];
        let mut reversed = files.clone();
        reversed.reverse();
        assert_eq!(rank(&files), rank(&reversed));
        assert_eq!(rank(&files).ranked[0].path, "src/auth/login.rs");
    }

    #[test]
    fn a_security_finding_puts_its_hunk_first_and_says_so() {
        let files = vec![
            file("src/auth/login.rs", &adds(1, 40, "check_password(p);")),
            file("src/net.rs", &adds(20, 6, "let x = 1;")),
        ];
        let findings = vec![finding(
            CheckKind::Security,
            "src/net.rs",
            22,
            Some(Severity::High),
        )];
        let page = look_first(&LookInput {
            files: &files,
            findings: &findings,
            ..LookInput::default()
        });
        assert_eq!(page.ranked[0].path, "src/net.rs");
        assert_eq!(
            page.ranked[0].reasons[0],
            Reason::SecurityFinding {
                count: 1,
                high: true
            }
        );
    }

    #[test]
    fn open_comments_count_and_resolved_ones_do_not() {
        let files = vec![file("src/a.rs", &adds(1, 6, "let x = 1;"))];
        let threads = vec![
            thread("src/a.rs", 2, false),
            thread("src/a.rs", 3, true),
            thread("src/a.rs", 90, false),
        ];
        let page = look_first(&LookInput {
            files: &files,
            threads: &threads,
            ..LookInput::default()
        });
        assert!(
            page.ranked[0]
                .reasons
                .contains(&Reason::OpenComments { count: 1 })
        );
    }

    #[test]
    fn callers_and_a_changed_signature_come_from_the_call_graph() {
        let files = vec![file("src/store.rs", &adds(10, 6, "let x = 1;"))];
        let functions = vec![ChangedSpan {
            path: "src/store.rs".into(),
            start_line: 8,
            end_line: 30,
            callers: 12,
            signature_changed: true,
        }];
        let page = look_first(&LookInput {
            files: &files,
            functions: &functions,
            callers: CallersState::Counted,
            ..LookInput::default()
        });
        let reasons = &page.ranked[0].reasons;
        assert!(reasons.contains(&Reason::Callers { count: 12 }));
        assert!(reasons.contains(&Reason::SignatureChanged));
        assert_eq!(page.callers, CallersState::Counted);
    }

    #[test]
    fn few_callers_are_not_a_reason() {
        let files = vec![file("src/store.rs", &adds(10, 6, "let x = 1;"))];
        let functions = vec![ChangedSpan {
            path: "src/store.rs".into(),
            start_line: 8,
            end_line: 30,
            callers: 2,
            signature_changed: false,
        }];
        let page = look_first(&LookInput {
            files: &files,
            functions: &functions,
            ..LookInput::default()
        });
        assert!(
            !page.ranked[0]
                .reasons
                .iter()
                .any(|r| matches!(r, Reason::Callers { .. }))
        );
    }

    #[test]
    fn source_without_a_test_says_so_and_a_test_of_the_same_name_clears_it() {
        let alone = rank(&[file("src/store.rs", &adds(1, 6, "let x = 1;"))]);
        assert!(alone.ranked[0].reasons.contains(&Reason::NoTestChanged));
        let tested = rank(&[
            file("src/store.rs", &adds(1, 6, "let x = 1;")),
            file("tests/store.rs", &adds(1, 6, "assert!(true);")),
        ]);
        assert!(!tested.ranked[0].reasons.contains(&Reason::NoTestChanged));
        let inline = rank(&[file(
            "src/store.rs",
            &(adds(1, 6, "let x = 1;") + &adds(50, 2, "#[test]")),
        )]);
        assert!(!inline.ranked[0].reasons.contains(&Reason::NoTestChanged));
    }

    #[test]
    fn lockfiles_generated_docs_tests_and_renames_are_safe_to_skim() {
        let mut renamed = file("src/new_name.rs", "");
        renamed.status = "renamed".into();
        renamed.patch = None;
        let page = rank(&[
            file("Cargo.lock", &adds(1, 40, "name = \"serde\"")),
            file("src/gen/api.rs", &adds(1, 3, "// @generated by protoc")),
            file("README.md", &adds(1, 5, "Some words")),
            file("tests/it/store.rs", &adds(1, 9, "assert!(true);")),
            renamed,
        ]);
        assert!(page.ranked.is_empty(), "{:?}", page.ranked);
        let kinds: Vec<(&str, SkimKind)> =
            page.skim.iter().map(|s| (s.path.as_str(), s.why)).collect();
        assert_eq!(
            kinds,
            vec![
                ("Cargo.lock", SkimKind::Lockfile),
                ("README.md", SkimKind::Docs),
                ("src/gen/api.rs", SkimKind::Generated),
                ("src/new_name.rs", SkimKind::Renamed),
                ("tests/it/store.rs", SkimKind::Tests),
            ]
        );
    }

    #[test]
    fn a_formatting_only_hunk_is_safe_to_skim_and_the_rest_of_its_file_is_not() {
        let patch = "@@ -1,2 +1,2 @@\n-fn a(x:u32){\n+fn a(x: u32) {\n@@ -20,0 +20,5 @@\n+let m = Mutex::new(0);\n+a\n+b\n+c\n+d\n";
        let page = rank(&[file("src/a.rs", patch)]);
        assert_eq!(page.skim.len(), 1);
        assert_eq!(page.skim[0].why, SkimKind::Formatting);
        assert_eq!(page.skim[0].lines, Some(LineSpan { start: 1, end: 1 }));
        assert_eq!(page.ranked.len(), 1);
        assert!(page.ranked[0].reasons.contains(&Reason::Risk {
            area: RiskArea::Concurrency
        }));
    }

    #[test]
    fn a_comment_on_a_skimmable_file_brings_it_back_to_the_list() {
        let files = vec![file("docs/setup.md", &adds(1, 5, "Run it"))];
        let threads = vec![thread("docs/setup.md", 2, false)];
        let page = look_first(&LookInput {
            files: &files,
            threads: &threads,
            ..LookInput::default()
        });
        assert!(page.skim.is_empty());
        assert_eq!(page.ranked.len(), 1);
    }

    #[test]
    fn small_hunks_of_a_file_are_ranked_together() {
        let patch = adds(3, 1, "a") + &adds(40, 2, "b") + &adds(90, 1, "c") + &adds(120, 9, "d");
        let page = rank(&[file("src/a.rs", &patch)]);
        assert_eq!(page.ranked.len(), 2);
        let small = page.ranked.iter().find(|i| i.hunks == 3).expect("grouped");
        assert_eq!(small.lines, Some(LineSpan { start: 3, end: 90 }));
        assert_eq!(small.added, 4);
    }

    #[test]
    fn paths_say_ci_dependencies_config_and_migrations() {
        let page = rank(&[
            file(".github/workflows/ci.yml", &adds(1, 5, "run: cargo test")),
            file("Cargo.toml", &adds(1, 5, "serde = \"1\"")),
            file("config/app.yaml", &adds(1, 5, "port: 80")),
            file("db/migrations/0003_users.sql", &adds(1, 5, "add column")),
        ]);
        let area = |path: &str| {
            page.ranked
                .iter()
                .find(|i| i.path == path)
                .map(|i| i.reasons[0])
        };
        let risk = |area| Some(Reason::Risk { area });
        assert_eq!(area(".github/workflows/ci.yml"), risk(RiskArea::Ci));
        assert_eq!(area("Cargo.toml"), risk(RiskArea::Dependencies));
        assert_eq!(area("config/app.yaml"), risk(RiskArea::Config));
        assert_eq!(
            area("db/migrations/0003_users.sql"),
            risk(RiskArea::Migration)
        );
    }

    #[test]
    fn code_words_say_auth_crypto_concurrency_and_unsafe_but_comments_do_not() {
        let page = rank(&[
            file("src/a.rs", &adds(1, 5, "let ok = verify_password(&p);")),
            file("src/b.rs", &adds(1, 5, "let d = Sha256::digest(x);")),
            file("src/c.rs", &adds(1, 5, "tokio::spawn(async move {});")),
            file("src/d.rs", &adds(1, 5, "unsafe { ptr.read() }")),
            file("src/e.rs", &adds(1, 5, "// the password is never logged")),
        ]);
        let first = |path: &str| {
            page.ranked
                .iter()
                .find(|i| i.path == path)
                .map(|i| i.reasons[0])
        };
        let risk = |area| Some(Reason::Risk { area });
        assert_eq!(first("src/a.rs"), risk(RiskArea::Auth));
        assert_eq!(first("src/b.rs"), risk(RiskArea::Crypto));
        assert_eq!(first("src/c.rs"), risk(RiskArea::Concurrency));
        assert_eq!(first("src/d.rs"), risk(RiskArea::Unsafe));
        assert_eq!(first("src/e.rs"), Some(Reason::NoTestChanged));
    }

    #[test]
    fn a_large_change_says_its_size_and_a_plain_one_says_its_lines() {
        let page = rank(&[
            file("notes.txt", &adds(1, 3, "words")),
            file("src/big.rs", &adds(1, 90, "let x = 1;")),
        ]);
        let big = page.ranked.iter().find(|i| i.path == "src/big.rs").unwrap();
        assert!(big.reasons.contains(&Reason::Large { lines: 90 }));
        let plain = page.ranked.iter().find(|i| i.path == "notes.txt").unwrap();
        assert_eq!(plain.reasons, vec![Reason::Lines { lines: 3 }]);
    }

    #[test]
    fn a_deleted_file_is_one_item_for_the_whole_file() {
        let mut gone = file(
            "src/old.rs",
            "@@ -1,3 +0,0 @@\n-fn a() {}\n-fn b() {}\n-fn c() {}\n",
        );
        gone.status = "removed".into();
        let page = rank(&[gone]);
        assert_eq!(page.ranked.len(), 1);
        assert_eq!(page.ranked[0].lines, None);
        assert_eq!(page.ranked[0].removed, 3);
    }

    #[test]
    fn reading_time_counts_lines_files_and_skims() {
        let page = rank(&[
            file("src/a.rs", &adds(1, 30, "let x = 1;")),
            file("Cargo.lock", &adds(1, 400, "x")),
        ]);
        // 30 lines × 8 s + 30 s for the file + 15 s for the lockfile = 285 s.
        assert_eq!(page.minutes, 5);
        assert_eq!(page.skim_minutes, 0);
        assert_eq!(rank(&[]).minutes, 0);
    }

    #[test]
    fn the_page_reads_back_from_json() {
        let page = rank(&[file("src/a.rs", &adds(1, 6, "let x = 1;"))]);
        let json = serde_json::to_string(&page).unwrap();
        assert!(json.contains(r#""kind":"no_test_changed""#), "{json}");
        let back: LookFirst = serde_json::from_str(&json).unwrap();
        assert_eq!(back, page);
    }
}
