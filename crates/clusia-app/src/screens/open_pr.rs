//! The `+` palette (mockup `OpenPR.png`): open any pull request by URL, `owner/repo#n` or a
//! title from the lists, saved reviews and open tabs; or review a local branch by typing a
//! repository path: its branches are listed (the current one, then those checked out in a
//! worktree, then the newest), more typing filters them, and `… main...feature/login` names
//! another base.

use std::fmt;

use bevy::ecs::hierarchy::ChildSpawnerCommands;
use bevy::input::ButtonInput;
use bevy::input_focus::AutoFocus;
use bevy::input_focus::tab_navigation::TabIndex;
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::text::EditableText;
use bevy::ui_widgets::{Activate, Button as WidgetButton, ScrollArea, observe};
use clusia_core::printable::printable;
use clusia_core::{LocalBranch, PrRef};
use clusia_protocol::WindowTarget;
use clusia_view::lists::is_saved;
use clusia_view::status::format_age;

use crate::bridge::{Ask, Asks, Model, RepoBranches};
use crate::clock::Clock;
use crate::fonts::UiFonts;
use crate::nav::{Nav, NavSystems, pr_title};
use crate::screens::first_run::tilde;
use crate::screens::review::agent::permission::PermissionModal;
use crate::snapshot::Snapshot;
use crate::theme::Swatch;
use crate::ui::kit::{
    Clickable, Fill, HoverFill, Preview, Stroke, Type, panel, text, text_field, wrapped_text,
};
use crate::ui::modal::{escape_pressed, modal_card, modal_root};

pub const MAX_ROWS: usize = 8;

/// The most branch rows the palette draws at once; typing narrows them.
pub const MAX_BRANCH_ROWS: usize = 40;

/// A branch's subject is cut to this many characters on its one line.
const SUBJECT_CHARS: usize = 90;

/// The palette's state; `open` spawns it, closing despawns it.
#[derive(Resource, Debug, Clone, Default, PartialEq, Eq)]
pub struct Palette {
    pub open: bool,
    pub query: String,
    /// The highlighted row.
    pub cursor: usize,
    /// The repository path whose branches were last asked for while the palette is open.
    pub asked: Option<String>,
}

/// A local branch to review, as typed: the repository's path and the branch, with the base
/// when one is named.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchPick {
    pub path: String,
    pub branch: String,
    pub base: Option<String>,
}

/// A repository path typed first in the palette, and the word after it, if any: a branch or
/// the start of one, or `<base>...<branch>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoQuery {
    /// Absolute, with `~` written out.
    pub path: String,
    pub rest: Option<String>,
}

/// `<path>` or `<path> <word>`, where the path starts with `/` or `~` (`~` is `home`). Paths
/// with spaces are not understood here; `clusia open --branch` takes them.
pub fn parse_repo_query(query: &str, home: Option<&str>) -> Option<RepoQuery> {
    let mut words = query.split_whitespace();
    let path = words.next()?;
    let rest = words.next().map(str::to_string);
    if words.next().is_some() {
        return None;
    }
    let path = match path.strip_prefix('~') {
        Some(tail) if tail.is_empty() || tail.starts_with('/') => format!("{}{tail}", home?),
        Some(_) => return None,
        None if path.starts_with('/') => path.to_string(),
        None => return None,
    };
    Some(RepoQuery { path, rest })
}

/// `<path> <branch>` or `<path> <base>...<branch>`: the branch as typed.
pub fn parse_branch_pick(query: &str, home: Option<&str>) -> Option<BranchPick> {
    typed_pick(&parse_repo_query(query, home)?)
}

fn typed_pick(query: &RepoQuery) -> Option<BranchPick> {
    let spec = query.rest.as_deref()?;
    let (base, branch) = match spec.split_once("...") {
        Some((base, branch)) => (Some(base.to_string()), branch.to_string()),
        None => (None, spec.to_string()),
    };
    let fine = |name: &str| !name.is_empty() && !name.starts_with('-');
    if !fine(&branch) || base.as_deref().is_some_and(|b| !fine(b)) {
        return None;
    }
    Some(BranchPick {
        path: query.path.clone(),
        branch,
        base,
    })
}

/// The branch list read for `path`, if the last one read is for it.
fn list_for<'a>(branches: Option<&'a RepoBranches>, path: &str) -> Option<&'a RepoBranches> {
    branches.filter(|b| b.path == path)
}

fn typed_row(pick: BranchPick) -> PaletteRow {
    let base = pick.base.as_deref().unwrap_or("the default branch");
    PaletteRow {
        title: format!(
            "{} compared with {base} in {} — nothing is sent to GitHub",
            pick.branch, pick.path
        ),
        detail: String::new(),
        target: PaletteTarget::Branch(pick),
        note: "local branch",
    }
}

/// `2h ago`, `just now`.
fn ago(now: i64, then: i64) -> String {
    match format_age(now, then).as_str() {
        "now" => "just now".to_string(),
        age => format!("{age} ago"),
    }
}

fn cut(text: &str, max: usize) -> String {
    let text = printable(text);
    if text.chars().count() <= max {
        return text;
    }
    let kept: String = text.chars().take(max.saturating_sub(1)).collect();
    format!("{}…", kept.trim_end())
}

fn branch_row(
    path: &str,
    branch: &LocalBranch,
    base: Option<&str>,
    now: i64,
    home: Option<&str>,
) -> PaletteRow {
    let mut detail = vec![ago(now, branch.committed)];
    if let (Some(ahead), Some(behind), Some(base)) = (branch.ahead, branch.behind, base)
        && base != branch.name
    {
        detail.push(format!("↑{ahead} ↓{behind} on {}", printable(base)));
    }
    if let Some(tree) = branch.worktree.as_deref() {
        detail.push(if branch.clusia {
            "in Clúsia's review checkout".to_string()
        } else {
            format!("checked out in {}", printable(&tilde(tree, home)))
        });
    }
    let note = if branch.current {
        "current branch"
    } else if branch.clusia {
        "Clúsia"
    } else if branch.main_checkout {
        "main checkout"
    } else if branch.worktree.is_some() {
        "worktree"
    } else {
        "local branch"
    };
    PaletteRow {
        target: PaletteTarget::Branch(BranchPick {
            path: path.to_string(),
            branch: branch.name.clone(),
            base: None,
        }),
        title: cut(&branch.subject, SUBJECT_CHARS),
        detail: detail.join(" · "),
        note,
    }
}

/// The rows for a typed repository path: its branches once read, but the base, filtered by the
/// word after the path (an exact name first); the branch as typed when the list cannot have it.
fn branch_rows(
    query: &RepoQuery,
    branches: Option<&RepoBranches>,
    now: i64,
    home: Option<&str>,
) -> Vec<PaletteRow> {
    let typed = typed_pick(query);
    if let Some(pick) = typed.as_ref().filter(|p| p.base.is_some()) {
        return vec![typed_row(pick.clone())];
    }
    let Some(list) = list_for(branches, &query.path).and_then(|b| b.result.as_ref().ok()) else {
        return typed.map(typed_row).into_iter().collect();
    };
    let word = query.rest.as_deref().unwrap_or("");
    let needle = word.to_lowercase();
    let mut hits: Vec<&LocalBranch> = list
        .branches
        .iter()
        // The base cannot be reviewed against itself.
        .filter(|b| list.base.as_deref() != Some(b.name.as_str()))
        .filter(|b| b.name.to_lowercase().contains(&needle))
        .collect();
    hits.sort_by_key(|b| b.name != word);
    let mut rows: Vec<PaletteRow> = hits
        .into_iter()
        .take(MAX_BRANCH_ROWS)
        .map(|b| branch_row(&query.path, b, list.base.as_deref(), now, home))
        .collect();
    if let Some(pick) = typed
        && !list.branches.iter().any(|b| b.name == pick.branch)
        && (rows.is_empty() || list.left_out > 0)
    {
        rows.push(typed_row(pick));
    }
    rows
}

/// The line above the rows when a repository path is typed: reading, why not, or what the list
/// holds.
pub fn palette_status(query: &str, branches: Option<&RepoBranches>) -> Option<String> {
    let home = std::env::var("HOME").ok();
    let home = home.as_deref();
    let query = parse_repo_query(query.trim(), home)?;
    if query.rest.as_deref().is_some_and(|r| r.contains("...")) {
        return None;
    }
    let Some(read) = list_for(branches, &query.path) else {
        return Some(format!(
            "Reading the branches of {}…",
            printable(&tilde(&query.path, home))
        ));
    };
    let list = match &read.result {
        Ok(list) => list,
        Err(message) => return Some(printable(message)),
    };
    let total = list.branches.len() + list.left_out;
    let mut line = format!(
        "{total} local branch{} in {}",
        if total == 1 { "" } else { "es" },
        printable(&tilde(&list.repo, home))
    );
    if let Some(base) = &list.base {
        line.push_str(&format!(
            ", compared with {}; type base...branch for another",
            printable(base)
        ));
    }
    if list.left_out > 0 {
        line.push_str(&format!(
            ". The {} least recent are not listed: type a name to open one",
            list.left_out
        ));
    }
    Some(line)
}

/// What a palette row opens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PaletteTarget {
    Pr(PrRef),
    Branch(BranchPick),
}

impl fmt::Display for PaletteTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Pr(pr) => write!(f, "{pr}"),
            Self::Branch(pick) => write!(f, "{}", pick.branch),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaletteRow {
    pub target: PaletteTarget,
    /// Empty when no list knows the pull request yet; a branch's last subject.
    pub title: String,
    /// A second line: a branch's age, distance from the base and worktree. Empty for a pull
    /// request.
    pub detail: String,
    pub note: &'static str,
}

/// The rows for `query`; `branches` is the last branch list read, used when `query` is a
/// repository path.
pub fn palette_matches(
    snap: &Snapshot,
    nav: &Nav,
    query: &str,
    branches: Option<&RepoBranches>,
    now: i64,
) -> Vec<PaletteRow> {
    let q = query.trim();
    let needle = q.to_lowercase();
    let mut rows: Vec<PaletteRow> = Vec::new();
    let home = std::env::var("HOME").ok();
    if let Some(repo) = parse_repo_query(q, home.as_deref()) {
        return branch_rows(&repo, branches, now, home.as_deref());
    }
    if let Ok(pr) = q.parse::<PrRef>() {
        rows.push(PaletteRow {
            title: pr_title(snap, &pr).unwrap_or("").to_string(),
            detail: String::new(),
            target: PaletteTarget::Pr(pr),
            note: "open",
        });
    }
    let tabs: Vec<(&PrRef, &str, &'static str)> = nav
        .reviews
        .iter()
        .map(|pr| (pr, pr_title(snap, pr).unwrap_or(""), "in your tabs"))
        .collect();
    let candidates = snap
        .assigned
        .iter()
        .map(|p| (&p.pr, p.title.as_str(), "assigned to you"))
        .chain(snap.mine.iter().map(|p| (&p.pr, p.title.as_str(), "yours")))
        .chain(
            snap.reviews
                .iter()
                .filter(|r| is_saved(r.state))
                .map(|r| (&r.pr, r.title.as_str(), "saved review")),
        )
        .chain(tabs);
    for (pr, title, note) in candidates {
        if rows.len() >= MAX_ROWS {
            break;
        }
        if rows
            .iter()
            .any(|r| matches!(&r.target, PaletteTarget::Pr(p) if p == pr))
        {
            continue;
        }
        let hit = needle.is_empty()
            || title.to_lowercase().contains(&needle)
            || pr.to_string().to_lowercase().contains(&needle);
        if hit {
            rows.push(PaletteRow {
                target: PaletteTarget::Pr(pr.clone()),
                title: title.to_string(),
                detail: String::new(),
                note,
            });
        }
    }
    rows
}

#[derive(Component, Debug)]
pub struct PaletteRoot;

/// The hint beside the palette field; it keeps one line and the field gives way.
#[derive(Component, Debug)]
pub struct PaletteHint;

#[derive(Component, Debug)]
pub struct PaletteField;

#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct PaletteRowButton(pub PaletteTarget);

/// The line above the rows that says what a typed repository path holds.
#[derive(Component, Debug)]
pub struct PaletteStatus;

type RowsKey = (Vec<PaletteRow>, usize, bool, Option<String>);

#[derive(Component)]
struct RowsPart {
    built: Option<RowsKey>,
}

pub struct OpenPrPlugin;

impl Plugin for OpenPrPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Palette>().add_systems(
            Update,
            (
                sync_root,
                live_query,
                ask_branches,
                palette_keys,
                rebuild_rows,
            )
                .chain()
                .after(NavSystems),
        );
    }
}

fn open_row(palette: &mut Palette, nav: &mut Nav, asks: &mut Asks, target: &PaletteTarget) {
    match target {
        PaletteTarget::Pr(pr) => nav.go(&WindowTarget::Review { pr: pr.clone() }),
        // The daemon names the branch's review; the window then shows it like any other.
        PaletteTarget::Branch(pick) => asks.send(Ask::OpenLocal {
            path: pick.path.clone(),
            branch: pick.branch.clone(),
            base: pick.base.clone(),
        }),
    }
    *palette = Palette::default();
}

/// Spawns the palette when it opens and removes it when it closes.
fn sync_root(
    mut commands: Commands,
    palette: Res<Palette>,
    fonts: Res<UiFonts>,
    roots: Query<Entity, With<PaletteRoot>>,
) {
    match (palette.open, roots.iter().next()) {
        (true, None) => {
            let fonts = &*fonts;
            commands
                .spawn((modal_root(), PaletteRoot))
                .insert(Node {
                    position_type: PositionType::Absolute,
                    left: px(0),
                    top: px(0),
                    width: percent(100),
                    height: percent(100),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::FlexStart,
                    padding: UiRect::top(px(64)),
                    ..default()
                })
                .with_children(|root| {
                    root.spawn(modal_card(600.0)).with_children(|card| {
                        palette_card(card, fonts, &palette.query);
                    });
                });
        }
        (false, Some(root)) => {
            commands.entity(root).despawn();
        }
        _ => {}
    }
}

fn palette_card(p: &mut ChildSpawnerCommands, fonts: &UiFonts, query: &str) {
    p.spawn((
        Node {
            padding: UiRect::axes(px(18), px(12)),
            column_gap: px(12),
            align_items: AlignItems::Center,
            border: UiRect::bottom(px(1)),
            ..default()
        },
        BorderColor::default(),
        Stroke(Swatch::Line),
    ))
    .with_children(|row| {
        // The field's width is replaced below: it takes what the hint leaves.
        row.spawn((
            text_field(fonts, query, 0.0, false),
            PaletteField,
            AutoFocus,
        ))
        .entry::<Node>()
        .and_modify(|mut node| {
            node.width = Val::Auto;
            node.min_width = px(0);
            node.flex_grow = 1.0;
            node.flex_shrink = 1.0;
        });
        row.spawn((
            text(
                fonts,
                "URL, owner/repo#n, a title or a repo path",
                Type::META,
            ),
            TextLayout::no_wrap(),
            Node {
                flex_shrink: 0.0,
                ..default()
            },
            PaletteHint,
        ));
    });
    p.spawn(Node {
        padding: UiRect::new(px(18), px(18), px(10), px(4)),
        ..default()
    })
    .with_children(|h| {
        h.spawn(text(fonts, "MATCHES", Type::META));
    });
    p.spawn((
        Node {
            flex_direction: FlexDirection::Column,
            min_height: px(0),
            padding: UiRect::bottom(px(6)),
            overflow: Overflow::scroll_y(),
            ..default()
        },
        ScrollArea,
        RowsPart { built: None },
    ));
    p.spawn((
        panel(
            Node {
                padding: UiRect::axes(px(18), px(10)),
                column_gap: px(16),
                align_items: AlignItems::Center,
                border: UiRect::top(px(1)),
                ..default()
            },
            Swatch::Chrome,
        ),
        BorderColor::default(),
        Stroke(Swatch::Line),
    ))
    .with_children(|f| {
        f.spawn(text(fonts, "↵ open   ↑↓ choose   esc close", Type::META));
        f.spawn(Node {
            flex_grow: 1.0,
            ..default()
        });
        f.spawn(text(
            fonts,
            "Any pull request you can read, not only your lists.",
            Type::META,
        ));
    });
}

/// Asks the daemon for the branches of a repository path as soon as one is typed, once per
/// path while the palette is open.
fn ask_branches(mut palette: ResMut<Palette>, mut asks: ResMut<Asks>) {
    if !palette.open {
        return;
    }
    let home = std::env::var("HOME").ok();
    let Some(query) = parse_repo_query(palette.query.trim(), home.as_deref()) else {
        return;
    };
    if palette.asked.as_deref() != Some(query.path.as_str()) {
        asks.send(Ask::ListBranches {
            path: query.path.clone(),
        });
        palette.asked = Some(query.path);
    }
}

fn live_query(
    fields: Query<&EditableText, (With<PaletteField>, Changed<EditableText>)>,
    mut palette: ResMut<Palette>,
) {
    for editable in &fields {
        let value = editable.value().to_string();
        if value != palette.query {
            palette.query = value;
            palette.cursor = 0;
        }
    }
}

/// The palette's keys. A permission modal over it owns the keyboard: Enter there must never
/// open a pull request and hide the question.
pub(crate) fn palette_keys(
    keys: Res<ButtonInput<KeyCode>>,
    model: Res<Model>,
    fields: Query<&EditableText, With<PaletteField>>,
    modals: Query<(), With<PermissionModal>>,
    mut palette: ResMut<Palette>,
    mut nav: ResMut<Nav>,
    mut asks: ResMut<Asks>,
    clock: Res<Clock>,
) {
    // Keys typed into an input method's composition are not commands.
    if !palette.open || fields.iter().any(EditableText::is_composing) || !modals.is_empty() {
        return;
    }
    if escape_pressed(&keys) {
        *palette = Palette::default();
        return;
    }
    let rows = palette_matches(
        &model.snapshot,
        &nav,
        &palette.query,
        model.branches.as_ref(),
        clock.now(),
    );
    let last = rows.len().saturating_sub(1);
    if keys.just_pressed(KeyCode::ArrowDown) && palette.cursor < last {
        palette.cursor += 1;
    }
    if keys.just_pressed(KeyCode::ArrowUp) && palette.cursor > 0 {
        palette.cursor -= 1;
    }
    if keys.just_pressed(KeyCode::Enter)
        && let Some(row) = rows.get(palette.cursor.min(last))
    {
        open_row(&mut palette, &mut nav, &mut asks, &row.target);
    }
}

fn rebuild_rows(
    mut commands: Commands,
    palette: Res<Palette>,
    model: Res<Model>,
    nav: Res<Nav>,
    fonts: Res<UiFonts>,
    clock: Res<Clock>,
    mut parts: Query<(Entity, &mut RowsPart)>,
) {
    for (entity, mut part) in &mut parts {
        let branches = model.branches.as_ref();
        let rows = palette_matches(&model.snapshot, &nav, &palette.query, branches, clock.now());
        let cursor = palette.cursor.min(rows.len().saturating_sub(1));
        let status = palette_status(&palette.query, branches);
        let key = (rows, cursor, palette.query.trim().is_empty(), status);
        if part.built.as_ref() == Some(&key) {
            continue;
        }
        let fonts = &*fonts;
        commands.entity(entity).despawn_related::<Children>();
        commands.entity(entity).with_children(|p| {
            rows_list(p, fonts, &key.0, key.1, key.2, key.3.as_deref());
        });
        part.built = Some(key);
    }
}

fn rows_list(
    p: &mut ChildSpawnerCommands,
    fonts: &UiFonts,
    rows: &[PaletteRow],
    cursor: usize,
    empty_query: bool,
    status: Option<&str>,
) {
    if let Some(status) = status {
        p.spawn((
            Node {
                padding: UiRect::new(px(18), px(18), px(2), px(6)),
                ..default()
            },
            PaletteStatus,
        ))
        .with_children(|s| {
            s.spawn(wrapped_text(fonts, status.to_string(), Type::META));
        });
        if rows.is_empty() {
            return;
        }
    }
    if rows.is_empty() {
        let message = if empty_query {
            "Nothing in your lists yet. Paste a pull request URL or owner/repo#n, or type a repository path and a branch to review it locally."
        } else {
            "No matches. Paste a pull request URL or owner/repo#n, or type a repository path and a branch."
        };
        p.spawn(Node {
            padding: UiRect::axes(px(18), px(10)),
            ..default()
        })
        .with_children(|e| {
            e.spawn(text(fonts, message, Type::MUTED));
        });
        return;
    }
    for (i, row) in rows.iter().enumerate() {
        let on = i == cursor;
        p.spawn((
            Node {
                padding: UiRect::axes(px(18), px(8)),
                column_gap: px(12),
                align_items: AlignItems::FlexStart,
                ..default()
            },
            WidgetButton,
            Hovered::default(),
            TabIndex(0),
            Clickable,
            BackgroundColor::default(),
            Fill(if on { Swatch::Selected } else { Swatch::Clear }),
            HoverFill(if on { Swatch::Selected } else { Swatch::Hover }),
            PaletteRowButton(row.target.clone()),
            observe(on_row),
        ))
        .with_children(|r| {
            r.spawn((
                Node {
                    width: px(170),
                    flex_shrink: 0.0,
                    ..default()
                },
                children![wrapped_text(
                    fonts,
                    row.target.to_string(),
                    Type::MONO.ink(Swatch::Fg)
                )],
            ));
            r.spawn(Node {
                flex_grow: 1.0,
                flex_basis: px(0),
                min_width: px(0),
                flex_direction: FlexDirection::Column,
                row_gap: px(2),
                ..default()
            })
            .with_children(|m| {
                if row.detail.is_empty() {
                    m.spawn(wrapped_text(fonts, row.title.clone(), Type::BODY));
                    return;
                }
                // A branch's subject is the repository's text: one line, cut at the box.
                m.spawn((
                    Node {
                        width: percent(100),
                        overflow: Overflow::clip(),
                        ..default()
                    },
                    Preview,
                ))
                .with_children(|t| {
                    t.spawn((
                        text(fonts, row.title.clone(), Type::BODY),
                        TextLayout::no_wrap(),
                    ));
                });
                m.spawn(wrapped_text(fonts, row.detail.clone(), Type::META));
            });
            r.spawn((
                text(fonts, row.note, Type::META),
                Node {
                    flex_shrink: 0.0,
                    ..default()
                },
            ));
        });
    }
}

fn on_row(
    activate: On<Activate>,
    rows: Query<&PaletteRowButton>,
    mut palette: ResMut<Palette>,
    mut nav: ResMut<Nav>,
    mut asks: ResMut<Asks>,
) {
    if let Ok(PaletteRowButton(target)) = rows.get(activate.entity) {
        open_row(&mut palette, &mut nav, &mut asks, target);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture;
    use crate::nav::{NewTabButton, Screen};
    use crate::testing::{self, NOW};

    fn pr(s: &str) -> PrRef {
        s.parse().unwrap()
    }

    fn rows(query: &str) -> Vec<(String, String, &'static str)> {
        let snap = fixture::demo(NOW);
        let mut nav = Nav::new(&WindowTarget::Home);
        nav.go(&WindowTarget::Review {
            pr: pr("acme/widgets#9"),
        });
        palette_matches(&snap, &nav, query, None, NOW)
            .into_iter()
            .map(|r| (r.target.to_string(), r.title, r.note))
            .collect()
    }

    fn press(app: &mut App, key: KeyCode) {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(key);
        app.update();
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.release(key);
        keys.clear();
    }

    #[test]
    fn a_ref_comes_first_then_known_titles() {
        let r = rows("rzorzal/site#12");
        assert_eq!(
            r[0],
            (
                "rzorzal/site#12".into(),
                "Dark mode for the docs".into(),
                "open"
            )
        );
        assert!(
            r.iter().skip(1).all(|(p, _, _)| p != "rzorzal/site#12"),
            "no duplicate of the parsed ref: {r:?}"
        );
        let url = rows("https://github.com/acme/widgets/pull/5");
        assert_eq!(url[0], ("acme/widgets#5".into(), String::new(), "open"));
    }

    #[test]
    fn titles_match_every_source_with_its_note() {
        assert_eq!(
            rows("auth"),
            [(
                "rzorzal/clusia#123".into(),
                "feat: auth refresh".into(),
                "assigned to you"
            )]
        );
        assert_eq!(rows("TRAY")[0].2, "yours");
        assert_eq!(
            rows("cache"),
            [(
                "rzorzal/clusia#77".into(),
                "fix: cache invalidation".into(),
                "saved review"
            )]
        );
        assert_eq!(
            rows("widgets"),
            [("acme/widgets#9".into(), String::new(), "in your tabs")]
        );
        assert!(rows("nothing like this").is_empty());
        let all = rows("");
        assert_eq!(all.len(), 8, "at most 8");
        assert_eq!(all[0].2, "assigned to you");
    }

    #[test]
    fn plus_opens_the_palette_and_enter_opens_a_review() {
        let mut app = testing::app(fixture::demo(NOW));
        testing::settle(&mut app);
        assert_eq!(testing::count::<PaletteRoot>(&mut app), 0);
        let plus = testing::find::<NewTabButton>(&mut app, |_| true);
        testing::activate(&mut app, plus);
        testing::settle(&mut app);
        assert!(app.world().resource::<Palette>().open);
        assert_eq!(testing::count::<PaletteRoot>(&mut app), 1);
        let field = testing::find::<PaletteField>(&mut app, |_| true);
        assert_eq!(
            app.world()
                .resource::<bevy::input_focus::InputFocus>()
                .get(),
            Some(field),
            "the field takes the focus"
        );
        app.world_mut()
            .entity_mut(field)
            .insert(EditableText::new("site"));
        testing::settle(&mut app);
        assert_eq!(app.world().resource::<Palette>().query, "site");
        assert_eq!(testing::count::<PaletteRowButton>(&mut app), 2);
        press(&mut app, KeyCode::ArrowDown);
        assert_eq!(app.world().resource::<Palette>().cursor, 1);
        press(&mut app, KeyCode::ArrowDown);
        assert_eq!(
            app.world().resource::<Palette>().cursor,
            1,
            "stays on the last row"
        );
        press(&mut app, KeyCode::ArrowUp);
        press(&mut app, KeyCode::Enter);
        let first = rows("site")[0].0.parse::<PrRef>().unwrap();
        assert_eq!(app.world().resource::<Nav>().screen, Screen::Review(first));
        assert!(!app.world().resource::<Palette>().open);
        testing::settle(&mut app);
        assert_eq!(testing::count::<PaletteRoot>(&mut app), 0);
    }

    #[test]
    fn click_opens_and_escape_closes() {
        let mut app = testing::app(fixture::demo(NOW));
        app.world_mut().resource_mut::<Palette>().open = true;
        testing::settle(&mut app);
        press(&mut app, KeyCode::Escape);
        assert!(!app.world().resource::<Palette>().open);
        app.world_mut().resource_mut::<Palette>().open = true;
        testing::settle(&mut app);
        let row = testing::find::<PaletteRowButton>(&mut app, |r| {
            r.0 == PaletteTarget::Pr(pr("rzorzal/clusia#98"))
        });
        testing::activate(&mut app, row);
        assert_eq!(
            app.world().resource::<Nav>().screen,
            Screen::Review(pr("rzorzal/clusia#98"))
        );
        assert!(!app.world().resource::<Palette>().open);
    }

    #[test]
    fn a_path_and_a_branch_make_a_local_branch_row() {
        let pick = |q: &str| parse_branch_pick(q, Some("/Users/octo"));
        assert_eq!(
            pick("~/Repos/widgets feature/login"),
            Some(BranchPick {
                path: "/Users/octo/Repos/widgets".into(),
                branch: "feature/login".into(),
                base: None,
            })
        );
        assert_eq!(
            pick(" /srv/widgets  origin/main...fix "),
            Some(BranchPick {
                path: "/srv/widgets".into(),
                branch: "fix".into(),
                base: Some("origin/main".into()),
            })
        );
        for not_one in [
            "",
            "acme/widgets#7",
            "widgets fix",
            "~octo/widgets fix",
            "~/widgets",
            "~/widgets fix extra",
            "~/widgets -fix",
            "~/widgets main...",
            "~/widgets ...fix",
        ] {
            assert_eq!(pick(not_one), None, "{not_one:?}");
        }
        assert_eq!(parse_branch_pick("~/widgets fix", None), None, "no home");
        let r = rows("/srv/widgets main...fix");
        assert_eq!(
            r,
            [(
                "fix".into(),
                "fix compared with main in /srv/widgets — nothing is sent to GitHub".into(),
                "local branch"
            )]
        );
    }

    #[test]
    fn enter_on_a_local_branch_asks_the_daemon_for_its_review() {
        let mut app = testing::app(fixture::demo(NOW));
        app.world_mut().resource_mut::<Palette>().open = true;
        testing::settle(&mut app);
        let field = testing::find::<PaletteField>(&mut app, |_| true);
        app.world_mut()
            .entity_mut(field)
            .insert(EditableText::new("/srv/widgets feature/login"));
        testing::settle(&mut app);
        press(&mut app, KeyCode::Enter);
        assert!(!app.world().resource::<Palette>().open);
        assert!(
            app.world()
                .resource::<Asks>()
                .recorded
                .contains(&Ask::OpenLocal {
                    path: "/srv/widgets".into(),
                    branch: "feature/login".into(),
                    base: None,
                }),
            "the daemon names the review"
        );
        assert_eq!(
            app.world().resource::<Nav>().screen,
            crate::nav::Screen::Home,
            "the window waits for the daemon's answer"
        );
    }

    fn read(path: &str) -> RepoBranches {
        RepoBranches {
            path: path.into(),
            result: Ok(fixture::demo_branches(path, NOW)),
        }
    }

    fn branch_rows_for(query: &str, branches: &RepoBranches) -> Vec<PaletteRow> {
        let snap = fixture::demo(NOW);
        let nav = Nav::new(&WindowTarget::Home);
        palette_matches(&snap, &nav, query, Some(branches), NOW)
    }

    fn names(rows: &[PaletteRow]) -> Vec<String> {
        rows.iter().map(|r| r.target.to_string()).collect()
    }

    #[test]
    fn a_repository_path_lists_its_branches_worktrees_first_and_typing_filters_them() {
        let list = read("/srv/widgets");
        let rows = branch_rows_for("/srv/widgets", &list);
        assert_eq!(
            names(&rows),
            [
                "feature/login",
                "hotfix/2.4.1",
                "feature/search",
                "chore/deps",
                "spike/new-renderer"
            ],
            "main is the base: it is not offered against itself"
        );
        let login = &rows[0];
        assert_eq!(login.title, "feat: keep the session across restarts");
        assert_eq!(
            login.detail,
            "2h ago · ↑3 ↓1 on main · checked out in /srv/widgets-login"
        );
        assert_eq!(login.note, "worktree");
        assert_eq!(rows[2].note, "local branch");
        assert_eq!(
            login.target,
            PaletteTarget::Branch(BranchPick {
                path: "/srv/widgets".into(),
                branch: "feature/login".into(),
                base: None,
            })
        );

        let feat = branch_rows_for("/srv/widgets FEAT", &list);
        assert_eq!(
            names(&feat),
            ["feature/login", "feature/search", "FEAT"],
            "older branches are left out, so the typed name stays offered last"
        );
        assert_eq!(feat[2].note, "local branch");
        let exact = branch_rows_for("/srv/widgets chore/deps", &list);
        assert_eq!(names(&exact), ["chore/deps"]);
        let based = branch_rows_for("/srv/widgets main...feature/login", &list);
        assert_eq!(
            based[0].title,
            "feature/login compared with main in /srv/widgets — nothing is sent to GitHub"
        );
        assert_eq!(based.len(), 1);

        let other = read("/srv/gadgets");
        assert!(
            branch_rows_for("/srv/widgets", &other).is_empty(),
            "not read yet"
        );
        assert_eq!(
            names(&branch_rows_for("/srv/widgets fix", &other)),
            ["fix"],
            "until the list comes, the branch as typed"
        );
    }

    #[test]
    fn untrusted_subjects_are_printable_and_cut_to_one_line() {
        let mut list = read("/srv/widgets");
        if let Ok(l) = list.result.as_mut() {
            l.branches[1].subject = format!("fix:\u{1b}[31m red\n{}", "x".repeat(200));
            l.branches[1].current = true;
            l.branches[1].worktree = None;
        }
        let rows = branch_rows_for("/srv/widgets", &list);
        let login = &rows[0];
        assert!(!login.title.contains('\u{1b}') && !login.title.contains('\n'));
        assert!(login.title.ends_with('…'));
        assert_eq!(login.title.chars().count(), SUBJECT_CHARS);
        assert_eq!(login.note, "current branch");
    }

    #[test]
    fn the_status_line_says_reading_why_not_or_what_the_list_holds() {
        assert_eq!(palette_status("acme/widgets#7", None), None);
        assert_eq!(
            palette_status("/srv/widgets", None).as_deref(),
            Some("Reading the branches of /srv/widgets…")
        );
        assert_eq!(
            palette_status("/srv/widgets main...fix", None),
            None,
            "a named base needs no list"
        );
        let refused = RepoBranches {
            path: "/srv".into(),
            result: Err("/srv is not inside a git repository".into()),
        };
        assert_eq!(
            palette_status("/srv ", Some(&refused)).as_deref(),
            Some("/srv is not inside a git repository")
        );
        assert_eq!(
            palette_status("/srv/widgets fe", Some(&read("/srv/widgets"))).as_deref(),
            Some(
                "15 local branches in /srv/widgets, compared with main; type base...branch for \
                 another. The 9 least recent are not listed: type a name to open one"
            )
        );
    }

    #[test]
    fn typing_a_path_asks_for_its_branches_once_and_enter_opens_the_first() {
        let mut app = testing::app(fixture::demo(NOW));
        app.world_mut().resource_mut::<Palette>().open = true;
        testing::settle(&mut app);
        let field = testing::find::<PaletteField>(&mut app, |_| true);
        for typed in ["/srv/widgets", "/srv/widgets ", "/srv/widgets f"] {
            app.world_mut()
                .entity_mut(field)
                .insert(EditableText::new(typed));
            testing::settle(&mut app);
        }
        let asked: Vec<&Ask> = app
            .world()
            .resource::<Asks>()
            .recorded
            .iter()
            .filter(|a| matches!(a, Ask::ListBranches { .. }))
            .collect();
        assert_eq!(
            asked,
            [&Ask::ListBranches {
                path: "/srv/widgets".into()
            }]
        );
        assert_eq!(testing::count::<PaletteStatus>(&mut app), 1, "reading");
        app.world_mut().resource_mut::<Model>().branches = Some(read("/srv/widgets"));
        testing::settle(&mut app);
        assert!(testing::shows(
            &mut app,
            "feat: keep the session across restarts"
        ));
        assert!(testing::shows(
            &mut app,
            "2h ago · ↑3 ↓1 on main · checked out in /srv/widgets-login"
        ));
        press(&mut app, KeyCode::ArrowDown);
        press(&mut app, KeyCode::Enter);
        assert!(
            app.world()
                .resource::<Asks>()
                .recorded
                .contains(&Ask::OpenLocal {
                    path: "/srv/widgets".into(),
                    branch: "hotfix/2.4.1".into(),
                    base: None,
                }),
            "the second row: f matches feature/login, then hotfix/2.4.1"
        );
        assert!(!app.world().resource::<Palette>().open);
    }

    #[test]
    fn the_hint_stays_on_one_line_and_the_field_takes_the_rest() {
        let mut app = testing::app(fixture::demo(NOW));
        let plus = testing::find::<NewTabButton>(&mut app, |_| true);
        testing::activate(&mut app, plus);
        testing::settle(&mut app);
        let hint = testing::find::<PaletteHint>(&mut app, |_| true);
        assert_eq!(
            app.world().get::<Text>(hint).unwrap().0,
            "URL, owner/repo#n, a title or a repo path"
        );
        assert_eq!(
            app.world().get::<TextLayout>(hint).unwrap().linebreak,
            LineBreak::NoWrap
        );
        assert_eq!(app.world().get::<Node>(hint).unwrap().flex_shrink, 0.0);
        let field = testing::find::<PaletteField>(&mut app, |_| true);
        let node = app.world().get::<Node>(field).unwrap();
        assert_eq!(
            (node.flex_grow, node.flex_shrink),
            (1.0, 1.0),
            "the field gives way"
        );
        assert_eq!(node.min_width, px(0));
    }
}
