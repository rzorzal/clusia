//! `clusia branches`: the local branches of a repository, to pick one for `clusia open --branch`.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use clusia_core::{LocalBranch, LocalBranches};
use clusia_protocol::{Command as Request, Reply};

use crate::agent::printable;
use crate::run::{CliError, Output, connect, unexpected};

pub(crate) async fn branches(
    paths: &clusia_core::Paths,
    home: Option<&Path>,
    path: Option<&str>,
) -> Result<Output, CliError> {
    let path = path.unwrap_or(".");
    let absolute = std::fs::canonicalize(path)
        .map_err(|e| CliError::Other(format!("cannot read {path}: {e}")))?;
    let list = match connect(paths, home)
        .await?
        .request(Request::ListLocalBranches {
            path: absolute.display().to_string(),
        })
        .await?
    {
        Reply::Branches(list) => list,
        other => return Err(unexpected(other)),
    };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let user_home = std::env::var("HOME").ok();
    Ok(Output {
        human: render(&list, now, user_home.as_deref()),
        json: serde_json::to_value(&list).unwrap_or_default(),
    })
}

/// `path` with the home folder written as `~`.
fn tilde(path: &str, home: Option<&str>) -> String {
    match home
        .map(|h| h.trim_end_matches('/'))
        .filter(|h| !h.is_empty())
    {
        Some(home) if path == home => "~".to_string(),
        Some(home) => match path.strip_prefix(home) {
            Some(rest) if rest.starts_with('/') => format!("~{rest}"),
            _ => path.to_string(),
        },
        None => path.to_string(),
    }
}

/// `5m ago`, `2h ago`, `3d ago`, `4w ago`; `just now` under a minute.
fn ago(now: i64, then: i64) -> String {
    let s = (now - then).max(0);
    match s {
        0..60 => "just now".into(),
        60..3600 => format!("{}m ago", s / 60),
        3600..86_400 => format!("{}h ago", s / 3600),
        86_400..604_800 => format!("{}d ago", s / 86_400),
        _ => format!("{}w ago", s / 604_800),
    }
}

/// Where the branch is checked out, as the list says it.
fn place(branch: &LocalBranch, home: Option<&str>) -> String {
    let Some(tree) = branch.worktree.as_deref() else {
        return String::new();
    };
    if branch.clusia {
        "Clúsia's review checkout".into()
    } else if branch.main_checkout {
        format!("main checkout {}", printable(&tilde(tree, home)))
    } else {
        format!("worktree {}", printable(&tilde(tree, home)))
    }
}

fn render(list: &LocalBranches, now: i64, home: Option<&str>) -> String {
    let repo = printable(&tilde(&list.repo, home));
    let mut out = match &list.base {
        Some(base) => format!("{repo} · compared with {}\n", printable(base)),
        None => format!("{repo} · no default branch: name one with --base\n"),
    };
    if list.branches.is_empty() {
        out.push_str("No local branches.\n");
        return out;
    }
    let names: Vec<String> = list.branches.iter().map(|b| printable(&b.name)).collect();
    let width = names.iter().map(|n| n.chars().count()).max().unwrap_or(0);
    for (branch, name) in list.branches.iter().zip(&names) {
        let mark = if branch.current { '*' } else { ' ' };
        let mut cols = vec![ago(now, branch.committed)];
        if let (Some(ahead), Some(behind)) = (branch.ahead, branch.behind)
            && list.base.as_deref() != Some(branch.name.as_str())
        {
            cols.push(format!("↑{ahead} ↓{behind}"));
        }
        let place = place(branch, home);
        if !place.is_empty() {
            cols.push(place);
        }
        cols.push(printable(&branch.subject));
        out.push_str(&format!("{mark} {name:<width$}  {}\n", cols.join(" · ")));
    }
    if list.left_out > 0 {
        out.push_str(&format!(
            "… and {} more, the least recently committed\n",
            list.left_out
        ));
    }
    out.push_str("Review one with: clusia open --branch <name> <path>");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_790_000_000;

    fn branch(name: &str, ago_secs: i64) -> LocalBranch {
        LocalBranch {
            name: name.into(),
            sha: "a".repeat(40),
            committed: NOW - ago_secs,
            subject: format!("{name}: work"),
            worktree: None,
            main_checkout: false,
            clusia: false,
            current: false,
            ahead: Some(0),
            behind: Some(0),
        }
    }

    #[test]
    fn the_list_marks_the_current_branch_and_says_where_each_is_checked_out() {
        let mut main = branch("main", 300);
        main.current = true;
        main.main_checkout = true;
        main.worktree = Some("/Users/octo/widgets".into());
        let mut login = branch("feature/login", 7200);
        login.worktree = Some("/Users/octo/wt/login".into());
        login.ahead = Some(2);
        login.behind = Some(1);
        login.subject = "feat: log\u{1b}[31m in".into();
        let mut theirs = branch("review", 3 * 86_400);
        theirs.worktree = Some("/x/clusia/worktrees/r".into());
        theirs.clusia = true;
        let list = LocalBranches {
            repo: "/Users/octo/widgets".into(),
            base: Some("main".into()),
            branches: vec![main, login, theirs],
            left_out: 4,
        };
        let out = render(&list, NOW, Some("/Users/octo"));
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines[0], "~/widgets · compared with main");
        assert_eq!(
            lines[1],
            "* main           5m ago · main checkout ~/widgets · main: work"
        );
        assert!(
            lines[2]
                .starts_with("  feature/login  2h ago · ↑2 ↓1 · worktree ~/wt/login · feat: log"),
            "{}",
            lines[2]
        );
        assert!(!lines[2].contains('\u{1b}'), "untrusted text is printable");
        assert_eq!(
            lines[3],
            "  review         3d ago · ↑0 ↓0 · Clúsia's review checkout · review: work"
        );
        assert_eq!(lines[4], "… and 4 more, the least recently committed");
        assert!(lines[5].starts_with("Review one with: clusia open --branch"));
    }

    #[test]
    fn ages_and_home_paths_read_short() {
        assert_eq!(ago(NOW, NOW - 10), "just now");
        assert_eq!(ago(NOW, NOW - 8 * 86_400), "1w ago");
        assert_eq!(tilde("/Users/octo", Some("/Users/octo/")), "~");
        assert_eq!(
            tilde("/Users/octopus/x", Some("/Users/octo")),
            "/Users/octopus/x"
        );
    }
}
