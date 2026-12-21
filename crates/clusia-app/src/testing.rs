//! A headless app for unit tests: MinimalPlugins, no window, no GPU, no daemon. Asks are
//! recorded in `Asks::recorded`. Each task that adds a logic plugin registers it in `app`.

use bevy::camera::NormalizedRenderTarget;
use bevy::clipboard::Clipboard;
use bevy::input::ButtonInput;
use bevy::input::mouse::MouseScrollUnit;
use bevy::input::touch::TouchPhase;
use bevy::input_focus::InputFocus;
use bevy::picking::backend::HitData;
use bevy::picking::events::{Click, Drag, DragEnd, Move, Out, Pointer, Press, Scroll};
use bevy::picking::pointer::{Location, PointerButton, PointerId};
use bevy::prelude::*;
use bevy::text::{EditableText, FontCx, LayoutCx, TextEdit, TextSpan};
use bevy::ui::{ComputedNode, UiGlobalTransform};
use bevy::ui_widgets::Activate;
use bevy::window::{RequestRedraw, WindowThemeChanged};
use clusia_core::keywords::{KEYWORDS_KEY, KeywordMap};
use clusia_core::revalidation::{
    CommitLine, Decision, Proposal, Revalidation, RoundState, Verdict, fingerprint,
};
use clusia_core::{
    Anchor, Density, DraftItem, DraftKind, ItemStatus, Origin, Paths, PrRef, Review, Side,
};
use clusia_diagram::keywords::Scene3D;
use clusia_protocol::WindowTarget;
use std::time::Duration;

use crate::app::{AppPaths, StartTarget};
use crate::bridge::{
    self, Ask, Asks, ChecksTell, Connection, Model, Outbox, RevalidationTell, ShowRequested, Tell,
    TestsTell, Toasts,
};
use crate::clock::Clock;
use crate::fixture;
use crate::fonts::UiFonts;
use crate::nav::{Nav, NavPlugin};
use crate::platform_open::OpenUrls;
use crate::review_state::{
    KeywordsUi, Phase, Ready, ReviewSection, ReviewStatePlugin, ReviewTabs, Tab,
};
use crate::screens::config::ConfigPlugin;
use crate::screens::first_run::FirstRunPlugin;
use crate::screens::home::HomePlugin;
use crate::screens::open_pr::OpenPrPlugin;
use crate::screens::review::ReviewPlugin;
use crate::screens::review::diagrams::keywords::{
    KeywordsCanvas, KeywordsRuntime, SceneImage, input, render,
};
use crate::snapshot::{self, Snapshot};
use crate::theme::{LIGHT, Theme, ThemePlugin};
use crate::ui::emoji::EmojiPlugin;
use crate::ui::kit::KitPlugin;

pub const NOW: i64 = 1_790_000_000;

/// How far each update of a test app moves its `Time`.
pub const FRAME: std::time::Duration = std::time::Duration::from_millis(16);

pub fn app(snapshot: Snapshot) -> App {
    let (inbox, outbox) = bridge::local_link();
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default()))
        .init_asset::<Image>()
        .init_asset::<Mesh>()
        .init_asset::<StandardMaterial>()
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<InputFocus>()
        .add_message::<WindowThemeChanged>()
        .add_message::<ShowRequested>()
        .add_message::<RequestRedraw>()
        .insert_resource(UiFonts::default())
        .insert_resource(Clock(Some(NOW)))
        .insert_resource(AppPaths(Paths::new("/tmp/clusia-test-home")))
        .insert_resource(StartTarget(WindowTarget::Home))
        .insert_resource(Theme::new(false, 13, Density::Comfortable))
        .insert_resource(ClearColor(LIGHT.bg))
        .insert_resource(Model {
            snapshot,
            connection: Connection::Live,
            ..Model::default()
        })
        // Every update advances `Time` by the same step, whatever the machine's load.
        .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(FRAME))
        .init_resource::<Asks>()
        .init_resource::<Toasts>()
        .insert_resource(inbox)
        .insert_resource(outbox)
        .add_systems(PreUpdate, bridge::pump)
        .add_plugins((
            ThemePlugin,
            KitPlugin,
            EmojiPlugin,
            NavPlugin,
            HomePlugin,
            ConfigPlugin,
        ))
        .add_plugins(FirstRunPlugin)
        .add_plugins(crate::fonts::FaceFollowPlugin)
        .add_plugins(ReviewStatePlugin)
        .add_plugins(crate::tab_memory::TabMemoryPlugin)
        .add_plugins(ReviewPlugin)
        .add_plugins(OpenPrPlugin)
        .init_resource::<OpenUrls>()
        .init_resource::<crate::platform_sound::PlayedSounds>()
        .init_resource::<crate::platform_window::Foregrounds>()
        .init_resource::<crate::ui::markdown::CopiedText>();
    app.update();
    app
}

/// `app` on an 800 × 600 target that lays UI out as the window does (no GPU), for tests that
/// measure where nodes land. `size` is the target in logical pixels.
pub fn layout_app(snapshot: Snapshot, size: UVec2) -> App {
    use bevy::camera::{Camera, ComputedCameraValues, RenderTargetInfo, Viewport};

    let mut app = app(snapshot);
    app.add_plugins((
        bevy::input::InputPlugin,
        bevy::window::WindowPlugin {
            primary_window: None,
            exit_condition: bevy::window::ExitCondition::DontExit,
            ..default()
        },
        bevy::transform::TransformPlugin,
        bevy::image::ImagePlugin::default(),
        bevy::text::TextPlugin,
        bevy::picking::DefaultPickingPlugins,
        bevy::ui::UiPlugin,
    ))
    .init_asset::<bevy::image::TextureAtlasLayout>();
    app.world_mut().spawn((
        Camera2d,
        Camera {
            computed: ComputedCameraValues {
                target_info: Some(RenderTargetInfo {
                    physical_size: size,
                    scale_factor: 1.0,
                }),
                ..default()
            },
            viewport: Some(Viewport {
                physical_size: size,
                ..default()
            }),
            ..default()
        },
    ));
    app
}

/// The laid-out box of `entity`: (left, top, width, height) in logical pixels.
pub fn frame(app: &App, entity: Entity) -> (f32, f32, f32, f32) {
    use bevy::ui::{ComputedNode, UiGlobalTransform};
    let node = app.world().get::<ComputedNode>(entity).expect("laid out");
    let at = app
        .world()
        .get::<UiGlobalTransform>(entity)
        .expect("positioned")
        .translation;
    let scale = node.inverse_scale_factor;
    let (w, h) = (node.size.x * scale, node.size.y * scale);
    (at.x * scale - w / 2.0, at.y * scale - h / 2.0, w, h)
}

/// The width a text's lines take. A text can sit in a box stretched to its parent while one
/// line, or one word that cannot break, runs past it, so its widest line counts, without the
/// space it broke at. Only a text that also breaks inside a word is as wide as its box: it
/// cannot run past it.
fn lines_width(app: &App, text: Entity, boxed: f32) -> f32 {
    let breaks_inside_words = app
        .world()
        .get::<TextLayout>(text)
        .is_some_and(|l| l.linebreak == bevy::text::LineBreak::WordOrCharacter);
    let (Some(node), Some(block)) = (
        app.world().get::<ComputedNode>(text),
        app.world().get::<bevy::text::ComputedTextBlock>(text),
    ) else {
        return boxed;
    };
    if breaks_inside_words {
        return boxed;
    }
    let widest = block
        .buffer()
        .lines()
        .map(|line| {
            let m = line.metrics();
            m.advance - m.trailing_whitespace
        })
        .fold(0.0, f32::max);
    boxed.max(widest * node.inverse_scale_factor)
}

fn inside_panel_column(app: &App, from: Entity) -> bool {
    std::iter::successors(Some(from), |&e| {
        app.world().get::<ChildOf>(e).map(|c| c.parent())
    })
    .any(|e| {
        app.world()
            .get::<crate::screens::review::agent::PanelColumn>(e)
            .is_some()
    })
}

/// Walks up from `start`, whose lines or box occupy `(x, y, w, h)`, and says how it runs past
/// an ancestor that does not scroll that way: `Some(Some(why))`, or `Some(None)` when it is
/// inside all of them. `None` when it is hidden (`Display::None`, or a `Preview`, which cuts
/// on purpose). The scroll boxes among the ancestors are checked against their own parents by
/// `overflowing_text`: a scroll box bigger than its parent shelters nothing.
fn escape(app: &App, start: Entity, (x, y, w, h): (f32, f32, f32, f32)) -> Option<Option<String>> {
    use bevy::ui::OverflowAxis;
    // Edges land on whole pixels at each of several nested boxes, and a glyph such as ▶ or ▼ is
    // 2 px taller than its line box; anything beyond that is a real overrun.
    const SLACK: f32 = 2.5;
    let (mut scrolls_x, mut scrolls_y) = (false, false);
    let mut at = start;
    let mut found = None;
    while let Some(parent) = app.world().get::<ChildOf>(at).map(|c| c.parent()) {
        at = parent;
        let Some(node) = app.world().get::<Node>(at) else {
            continue;
        };
        // A drawing's texts are placed by the diagram engine, which measures them with its own
        // font metrics, inside a box the reader pans: they are not laid out by the UI.
        if node.display == Display::None
            || app.world().get::<crate::ui::kit::Preview>(at).is_some()
            || app
                .world()
                .get::<crate::screens::review::diagrams::canvas::ContentNode>(at)
                .is_some()
        {
            return None;
        }
        scrolls_x |= node.overflow.x == OverflowAxis::Scroll;
        scrolls_y |= node.overflow.y == OverflowAxis::Scroll;
        if app.world().get::<ComputedNode>(at).is_none() {
            continue;
        }
        let (px, py, pw, ph) = frame(app, at);
        // The review's right panel, hidden, has no width and clips what is in it.
        if pw < 1.0 && inside_panel_column(app, at) {
            return None;
        }
        if found.is_none() && !scrolls_x && x + w > px + pw + SLACK {
            found = Some(format!(
                "right by {:.0}px of {at:?} at {x:.0}+{w:.0}, parent {px:.0}+{pw:.0}",
                x + w - px - pw
            ));
        }
        if found.is_none() && !scrolls_y && y + h > py + ph + SLACK && ph > 0.0 {
            found = Some(format!("below by {:.0}px of {at:?}", y + h - py - ph));
        }
    }
    Some(found)
}

/// Every `Text` that runs past the right edge of an ancestor with nothing between them that
/// scrolls sideways (or past the bottom edge with nothing that scrolls down), as
/// `"<text> ..."` lines, and every scroll box that is itself bigger than what holds it
/// (`"scroll box ..."`). Clipped text is lost, so it counts as overflowing too, but a
/// `Preview` cuts on purpose. Hidden nodes (`Display::None`, zero size) are skipped.
pub fn overflowing_text(app: &mut App) -> Vec<String> {
    use bevy::ui::OverflowAxis;
    let texts: Vec<Entity> = {
        let mut q = app.world_mut().query_filtered::<Entity, With<Text>>();
        q.iter(app.world()).collect()
    };
    let mut out = Vec::new();
    for text in texts {
        let Some(node) = app.world().get::<ComputedNode>(text) else {
            continue;
        };
        if node.size.x <= 0.0 || node.size.y <= 0.0 {
            continue;
        }
        let (x, y, w, h) = frame(app, text);
        let w = lines_width(app, text, w);
        let Some(Some(why)) = escape(app, text, (x, y, w, h)) else {
            continue;
        };
        let mut shown = app
            .world()
            .get::<Text>(text)
            .map(|t| t.0.clone())
            .unwrap_or_default();
        for span in app.world().get::<Children>(text).into_iter().flatten() {
            shown.push_str(app.world().get::<TextSpan>(*span).map_or("", |s| &s.0));
        }
        out.push(format!(
            "{:?} {why}",
            shown.chars().take(60).collect::<String>()
        ));
    }
    let boxes: Vec<Entity> = {
        let mut q = app.world_mut().query::<(Entity, &Node, &ComputedNode)>();
        q.iter(app.world())
            .filter(|(_, n, c)| {
                c.size.x > 0.0
                    && c.size.y > 0.0
                    && (n.overflow.x == OverflowAxis::Scroll
                        || n.overflow.y == OverflowAxis::Scroll)
            })
            .map(|(e, _, _)| e)
            .collect()
    };
    for scroller in boxes {
        if let Some(Some(why)) = escape(app, scroller, frame(app, scroller)) {
            out.push(format!("scroll box {scroller:?} {why}"));
        }
    }
    out
}

/// The texts under `root` whose lines run past its right edge (the lines, not the box a
/// stretched text sits in), as `"<text> by <n>px"`.
pub fn texts_past_right(app: &mut App, root: Entity) -> Vec<String> {
    let (rx, _, rw, _) = frame(app, root);
    let texts: Vec<Entity> = {
        let mut q = app.world_mut().query_filtered::<Entity, With<Text>>();
        q.iter(app.world()).collect()
    };
    let mut out = Vec::new();
    for text in texts {
        let under = std::iter::successors(Some(text), |&e| {
            app.world().get::<ChildOf>(e).map(|c| c.parent())
        })
        .any(|e| e == root);
        let Some(node) = app.world().get::<ComputedNode>(text) else {
            continue;
        };
        if !under || node.size.x <= 0.0 {
            continue;
        }
        let (x, _, w, _) = frame(app, text);
        let w = lines_width(app, text, w);
        let past = x + w - rx - rw;
        if past > 1.5 {
            let shown = app.world().get::<Text>(text).map_or("", |t| t.0.as_str());
            out.push(format!(
                "{:?} by {past:.0}px",
                shown.chars().take(40).collect::<String>()
            ));
        }
    }
    out
}

/// The centre of `entity`'s laid-out box.
pub fn center(app: &App, entity: Entity) -> Vec2 {
    let (x, y, w, h) = frame(app, entity);
    Vec2::new(x + w / 2.0, y + h / 2.0)
}

/// Takes the asks recorded since the last call, without the avatar downloads every screen with
/// an author asks for (`recorded_with_avatars` keeps them).
pub fn recorded(app: &mut App) -> Vec<Ask> {
    let mut asks = recorded_with_avatars(app);
    asks.retain(|ask| !matches!(ask, Ask::FetchMedia(url) if is_avatar(url)));
    asks
}

/// Takes every ask recorded since the last call.
pub fn recorded_with_avatars(app: &mut App) -> Vec<Ask> {
    std::mem::take(&mut app.world_mut().resource_mut::<Asks>().recorded)
}

fn is_avatar(url: &str) -> bool {
    url.starts_with("https://avatars.githubusercontent.com/")
}

/// A primary press and release on `entity` with the button widgets listening, so it becomes the
/// `Activate` of the nearest button, as in the window.
pub fn click_button(app: &mut App, entity: Entity) {
    use bevy::ui_widgets::ButtonPlugin;
    if !app.is_plugin_added::<ButtonPlugin>() {
        app.add_plugins(ButtonPlugin);
    }
    press_code(app, entity, Vec2::ZERO);
    click(app, entity);
}

pub fn count<C: Component>(app: &mut App) -> usize {
    app.world_mut().query::<&C>().iter(app.world()).count()
}

/// The first entity whose `C` satisfies `want`.
pub fn find<C: Component>(app: &mut App, want: impl Fn(&C) -> bool) -> Entity {
    let mut q = app.world_mut().query::<(Entity, &C)>();
    q.iter(app.world())
        .find(|(_, c)| want(c))
        .map(|(e, _)| e)
        .expect("a matching entity")
}

/// Clicks `entity` (as `bevy_ui_widgets` would) and runs a frame.
pub fn activate(app: &mut App, entity: Entity) {
    app.world_mut().trigger(Activate { entity });
    app.update();
}

/// A primary-button click with `count` clicks in a row (2 is a double-click) on `entity`, that
/// bubbles as a real one does, and a frame.
pub fn click_n(app: &mut App, entity: Entity, count: u8) {
    use bevy::camera::NormalizedRenderTarget;
    use bevy::picking::backend::HitData;
    use bevy::picking::events::{Click, Pointer};
    use bevy::picking::pointer::{Location, PointerButton, PointerId};

    let location = Location {
        target: NormalizedRenderTarget::None {
            width: 1,
            height: 1,
        },
        position: Vec2::ZERO,
    };
    app.world_mut().trigger(Pointer::new(
        PointerId::Mouse,
        location,
        Click {
            button: PointerButton::Primary,
            hit: HitData::new(Entity::PLACEHOLDER, 0.0, None, None),
            duration: std::time::Duration::ZERO,
            count,
        },
        entity,
    ));
    app.update();
}

/// A primary-button click on `entity` that bubbles as a real one does, and a frame.
pub fn click(app: &mut App, entity: Entity) {
    click_n(app, entity, 1);
}

/// Changes the config as the daemon would and runs a frame.
pub fn set_config_locally(app: &mut App, key: &str, value: &str) {
    let mut model = app.world_mut().resource_mut::<Model>();
    snapshot::apply_config_locally(&mut model.snapshot.config, key, value).unwrap();
    app.update();
}

/// Types `text` into the `EditableText` on `entity` at its cursor, as a keyboard would.
pub fn type_into(app: &mut App, entity: Entity, text: &str) {
    app.world_mut()
        .get_mut::<EditableText>(entity)
        .expect("an editable text")
        .queue_edit(TextEdit::Insert(text.into()));
    apply_edits(app, entity);
}

/// Applies the edits queued on the `EditableText` on `entity`, as the window's text plugin does
/// each frame (the headless app has no such plugin).
pub fn apply_edits(app: &mut App, entity: Entity) {
    // The app's own text contexts, when it has them, so moves that need a layout (to the start
    // of the text) work as in the window.
    let own_fonts = app.world_mut().remove_resource::<FontCx>();
    let own_layout = app.world_mut().remove_resource::<LayoutCx>();
    let (had_fonts, had_layout) = (own_fonts.is_some(), own_layout.is_some());
    let mut fonts = own_fonts.unwrap_or_default();
    let mut layout = own_layout.unwrap_or_default();
    app.world_mut()
        .get_mut::<EditableText>(entity)
        .expect("an editable text")
        .apply_pending_edits(&mut fonts, &mut layout.0, &mut Clipboard::default(), |_| {
            true
        });
    if had_fonts {
        app.world_mut().insert_resource(fonts);
    }
    if had_layout {
        app.world_mut().insert_resource(layout);
    }
}

/// The screen the window shows and the setting (config key) it was asked to bring into view.
pub fn config_focus(app: &App) -> (crate::nav::Screen, Option<&'static str>) {
    let nav = app.world().resource::<crate::nav::Nav>();
    (nav.screen.clone(), nav.focus)
}

/// Presses the button that opens Config at the setting `key`.
pub fn open_setting(app: &mut App, key: &str) {
    let button = find::<crate::screens::review::shell::OpenSetting>(app, |s| s.0 == key);
    activate(app, button);
}

/// Runs frames until rebuilt screens have settled.
pub fn settle(app: &mut App) {
    for _ in 0..3 {
        app.update();
    }
}

/// Runs frames until no tween or fade-out is left (at most 100), then one more for what waits
/// on their end (a column hidden once it has slid out), and says how many it ran.
pub fn run_tweens(app: &mut App) -> usize {
    use crate::ui::tween::{DespawnAfter, Tween};
    for n in 0..100 {
        if count::<Tween>(app) == 0 && count::<DespawnAfter>(app) == 0 {
            app.update();
            return n + 1;
        }
        app.update();
    }
    panic!("a tween never ended");
}

/// The veils still showing: a cleared one stays, hidden, until its parent is rebuilt.
pub fn showing_veils(app: &mut App) -> usize {
    let mut q = app
        .world_mut()
        .query_filtered::<&Visibility, With<crate::ui::tween::Veil>>();
    q.iter(app.world())
        .filter(|v| **v != Visibility::Hidden)
        .count()
}

/// The veil laid over `parent`'s contents, if one still shows.
pub fn veil_over(app: &mut App, parent: Entity) -> Option<Entity> {
    let mut q = app
        .world_mut()
        .query_filtered::<(Entity, &ChildOf, &Visibility), With<crate::ui::tween::Veil>>();
    q.iter(app.world())
        .find(|(_, c, v)| c.parent() == parent && **v != Visibility::Hidden)
        .map(|(e, _, _)| e)
}

/// Waits for the pictures being decoded in the background, then settles, so they are shown.
pub fn decoded(app: &mut App) {
    crate::ui::media::finish_decodes(app.world_mut());
    settle(app);
}

/// Delivers `tell` as the bridge would (through `pump`) and runs a frame.
pub fn tell(app: &mut App, tell: Tell) {
    let _ = app.world().resource::<Outbox>().0.send(tell);
    app.update();
}

/// Tells `view` as the tests of `pr` and settles.
pub fn open_tests(app: &mut App, pr: &PrRef, view: clusia_core::tests::TestsView) {
    tell(
        app,
        Tell::Tests(TestsTell::Loaded {
            pr: pr.clone(),
            view: Box::new(view),
        }),
    );
    settle(app);
}

/// Opens the Tests tab of `pr` ready on its Functions sub-tab and tells `view` as its changed
/// functions, then settles.
pub fn open_functions(app: &mut App, pr: &PrRef, view: clusia_core::functions::FunctionsView) {
    use crate::screens::review::tests_tab::{SubTab, TestsModels};
    let mut tests = tests_view(app, pr, clusia_core::tests::TestsPhase::Ready);
    // The machine a test already told stays.
    tests.env = app
        .world()
        .resource::<TestsModels>()
        .0
        .get(pr)
        .and_then(|m| m.view.as_ref())
        .and_then(|v| v.env.clone());
    tests.plan = Some(tests_plan(Vec::new(), true));
    tests.recipe = Some(tests_recipe());
    open_tests(app, pr, tests);
    app.world_mut()
        .resource_mut::<TestsModels>()
        .0
        .entry(pr.clone())
        .or_default()
        .sub = SubTab::Functions;
    tell(
        app,
        Tell::Functions(crate::bridge::FunctionsTell::Loaded {
            pr: pr.clone(),
            view: Box::new(view),
        }),
    );
    settle(app);
}

/// Opens the Tests tab of `pr` ready, with a recipe and a plan, on its Auto sub-tab, and
/// settles. The Tests section is the one shown.
pub fn open_tests_with_recipe(app: &mut App, pr: &PrRef) {
    let mut tests = tests_view(app, pr, clusia_core::tests::TestsPhase::Ready);
    tests.plan = Some(tests_plan(Vec::new(), true));
    tests.recipe = Some(tests_recipe());
    open_tests(app, pr, tests);
}

/// Opens the Tests tab of `pr` ready with a recipe on the cockpit, the cockpit asked at the
/// review tab's head and `view` told as what it answered, then settles.
pub fn open_cockpit(app: &mut App, pr: &PrRef, view: clusia_core::cockpit::CockpitView) {
    use crate::screens::review::tests_tab::cockpit::CockpitModels;
    use crate::screens::review::tests_tab::{SubTab, TestsModels};
    open_tests_with_recipe(app, pr);
    app.world_mut()
        .resource_mut::<TestsModels>()
        .0
        .entry(pr.clone())
        .or_default()
        .sub = SubTab::Cockpit;
    let head = ready(app, pr).view.review.head_sha.clone();
    {
        let mut models = app.world_mut().resource_mut::<CockpitModels>();
        let model = models.0.entry(pr.clone()).or_default();
        let _ = model.ask_load(pr, &head);
    }
    tell(
        app,
        Tell::Cockpit(crate::bridge::CockpitTell::Loaded {
            pr: pr.clone(),
            view: Box::new(view),
        }),
    );
    settle(app);
}

/// Opens the Tests section of `pr` with `tests` on its System sub-tab, the system asked at the
/// review tab's head and the key of `tests`, and `system` told as what it answered, then
/// settles.
pub fn open_system(
    app: &mut App,
    pr: &PrRef,
    tests: clusia_core::tests::TestsView,
    system: clusia_core::system::SystemView,
) {
    use crate::screens::review::tests_tab::system::{SystemModels, system_key};
    use crate::screens::review::tests_tab::{SubTab, TestsModels};
    let key = system_key(&tests);
    set_section(app, pr, ReviewSection::Tests);
    open_tests(app, pr, tests);
    app.world_mut()
        .resource_mut::<TestsModels>()
        .0
        .entry(pr.clone())
        .or_default()
        .sub = SubTab::System;
    let head = ready(app, pr).view.review.head_sha.clone();
    {
        let mut models = app.world_mut().resource_mut::<SystemModels>();
        let model = models.0.entry(pr.clone()).or_default();
        let _ = model.ask_load(pr, &head, key);
    }
    tell(
        app,
        Tell::System(crate::bridge::SystemTell::Loaded {
            pr: pr.clone(),
            kind: crate::bridge::SystemAskKind::Load,
            view: Box::new(system),
        }),
    );
    settle(app);
}

/// The demo app with the demo review open and ready (`fixture::demo_review` without its
/// What's new rows, so no modal opens) on its Diff section, and no recorded asks.
pub fn demo_review_app() -> App {
    let mut app = app(crate::fixture::demo(NOW));
    let pr = crate::fixture::demo_pr();
    app.world_mut()
        .resource_mut::<Nav>()
        .go(&WindowTarget::Review { pr: pr.clone() });
    app.update();
    on_diff(&mut app, &pr);
    let (view, _) = crate::fixture::demo_review(NOW);
    tell(
        &mut app,
        Tell::Opened {
            pr,
            view: Box::new(view),
            news: Vec::new(),
        },
    );
    settle(&mut app);
    recorded(&mut app);
    app
}

/// Puts the tab of `pr` on its Diff section. A newly opened review starts on Look first; the
/// tests of the diff and its modes start from Diff.
pub fn on_diff(app: &mut App, pr: &PrRef) {
    if let Some(tab) = app.world_mut().resource_mut::<ReviewTabs>().0.get_mut(pr) {
        tab.ui.section = crate::review_state::ReviewSection::Diff;
    }
}

/// A copy of the tab of `pr`.
pub fn tab(app: &App, pr: &clusia_core::PrRef) -> Tab {
    app.world().resource::<ReviewTabs>().0[pr].clone()
}

/// The ready review of `pr` (panics when it is not ready).
pub fn ready(app: &App, pr: &clusia_core::PrRef) -> Ready {
    match tab(app, pr).phase {
        Phase::Ready(r) => *r,
        other => panic!("not ready: {other:?}"),
    }
}

/// Shows `rzorzal/clusia#123` and opens it with `fixture::demo_review` (its What's new rows
/// only when `news`) on its Diff section, settles, and drops the asks recorded on the way.
pub fn open_ready(app: &mut App, news: bool) -> PrRef {
    let pr: PrRef = "rzorzal/clusia#123".parse().expect("valid ref");
    app.world_mut()
        .write_message(ShowRequested(WindowTarget::Review { pr: pr.clone() }));
    app.update();
    on_diff(app, &pr);
    let (view, items) = fixture::demo_review(NOW);
    tell(
        app,
        Tell::Opened {
            pr: pr.clone(),
            view: Box::new(view),
            news: if news { items } else { Vec::new() },
        },
    );
    settle(app);
    recorded(app);
    pr
}

/// The text a rendered markdown body shows: each wrapping row of words read as one sentence,
/// and every other `Text` as it is.
pub fn shown_text(app: &mut App) -> Vec<String> {
    let mut out = Vec::new();
    let mut texts = app.world_mut().query::<(Entity, &Text)>();
    for (entity, text) in texts.iter(app.world()) {
        // A text with runs reads as one: its own text, then each run's.
        let mut whole = text.0.clone();
        for span in app.world().get::<Children>(entity).into_iter().flatten() {
            whole.push_str(app.world().get::<TextSpan>(*span).map_or("", |s| &s.0));
        }
        out.push(whole);
    }
    let mut rows = app.world_mut().query::<(&Node, &Children)>();
    for (node, children) in rows.iter(app.world()) {
        if node.flex_wrap != FlexWrap::Wrap {
            continue;
        }
        let words: Vec<&str> = children
            .iter()
            .filter_map(|c| app.world().get::<Text>(c))
            .map(|t| t.0.as_str())
            .collect();
        out.push(
            words
                .join(" ")
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" "),
        );
    }
    out
}

/// Whether `needle` appears in what the window shows (`shown_text`).
pub fn shows(app: &mut App, needle: &str) -> bool {
    shown_text(app).iter().any(|t| t.contains(needle))
}

/// A readable outline of the tree under `root`: texts, emoji and image slots, weights, fills
/// and links, children in parentheses. Two bodies built from the same markdown have the same
/// outline.
pub fn tree_signature(app: &App, root: Entity) -> String {
    fn walk(world: &World, e: Entity, out: &mut String) {
        if let Some(t) = world.get::<Text>(e) {
            out.push_str(&format!("{:?}", t.0));
            if let Some(f) = world.get::<TextFont>(e) {
                out.push_str(&format!(" w{}", f.weight.0));
            }
        } else {
            out.push('N');
        }
        if let Some(e) = world.get::<crate::ui::markdown::MdEmoji>(e) {
            out.push_str(&format!(" emoji:{}", e.0));
        }
        if let Some(i) = world.get::<crate::ui::markdown::MdImage>(e) {
            out.push_str(&format!(" image:{}", i.0));
        }
        if let Some(l) = world.get::<crate::ui::markdown::MdLink>(e) {
            out.push_str(&format!(" link:{}", l.0));
        }
        if let Some(f) = world.get::<crate::ui::kit::Fill>(e) {
            out.push_str(&format!(" fill:{:?}", f.0));
        }
        if let Some(children) = world.get::<Children>(e) {
            out.push('(');
            for c in children {
                walk(world, *c, out);
                out.push(',');
            }
            out.push(')');
        }
    }
    let mut out = String::new();
    walk(app.world(), root, &mut out);
    out
}

/// Shows `rzorzal/clusia#123` (its tab starts loading) without answering the open.
pub fn app_show_review(app: &mut App) {
    let pr = fixture::demo_pr();
    app.world_mut()
        .write_message(ShowRequested(WindowTarget::Review { pr }));
    app.update();
    recorded(app);
}

/// Tells the demo's two check results for `pr` and settles.
pub fn open_checks(app: &mut App, pr: &PrRef) {
    let (results, states) = fixture::demo_checks(NOW);
    tell(
        app,
        Tell::Checks(ChecksTell::Loaded {
            pr: pr.clone(),
            results,
            states,
            accepted: Vec::new(),
            dismissed: Vec::new(),
        }),
    );
    settle(app);
}

/// Tells the demo's two drawings (`fixture::demo_diagrams_tell`) for `pr` and settles.
pub fn open_diagrams(app: &mut App, pr: &PrRef) {
    tell(app, fixture::demo_diagrams_tell(pr, NOW));
    settle(app);
}

/// Selects `section` in the tab of `pr` and settles.
pub fn set_section(app: &mut App, pr: &PrRef, section: ReviewSection) {
    app.world_mut()
        .resource_mut::<ReviewTabs>()
        .0
        .get_mut(pr)
        .expect("an open tab")
        .ui
        .section = section;
    settle(app);
}

/// A machine with Colima as its container engine, running or stopped.
pub fn tests_env(running: bool) -> clusia_core::tests::EnvState {
    use clusia_core::tests::{Engine, EngineKind, EnvState, Existing, RepoSignals, RunnerKind};
    EnvState {
        head: "4f2a91c".into(),
        probed_at: NOW - 120,
        engine: Some(Engine {
            kind: EngineKind::Colima,
            cli: "docker".into(),
            endpoint: "unix:///Users/rzorzal/.colima/default/docker.sock".into(),
            context: Some("colima".into()),
            running,
            start: Some("colima start".into()),
            compose: Some("docker compose".into()),
        }),
        runner: RunnerKind::Container,
        note: None,
        sandbox_ok: true,
        signals: RepoSignals::default(),
        existing: Existing::default(),
        inputs_hash: "in1".into(),
    }
}

/// An empty tests view at the review's current head, in `phase`.
pub fn tests_view(
    app: &App,
    pr: &PrRef,
    phase: clusia_core::tests::TestsPhase,
) -> clusia_core::tests::TestsView {
    let mut view = clusia_core::tests::TestsView::new(ready(app, pr).view.review.head_sha.clone());
    view.phase = phase;
    view
}

/// A finished run of the demo recipe at `head`: 48.2 s in the container, nothing listed.
pub fn tests_run(
    head: &str,
    started_at: i64,
    outcome: clusia_core::tests::RunOutcome,
    totals: clusia_core::tests::Totals,
) -> clusia_core::tests::TestRun {
    use clusia_core::tests::{RunnerKind, TestRun, TestScope};
    TestRun {
        id: format!("r{started_at}"),
        head: head.into(),
        scope: TestScope::NearChange,
        runner: RunnerKind::Container,
        command: "cargo test -p store".into(),
        started_at,
        duration_ms: 48_200,
        exit_code: Some(0),
        outcome,
        totals,
        results: Vec::new(),
        log: None,
        tail: String::new(),
    }
}

/// The recipe the demo review's tests use.
pub fn tests_recipe() -> clusia_core::tests::RecipeSummary {
    use clusia_core::tests::{RecipeSummary, ResultsFormat, RunnerChoice};
    RecipeSummary {
        hash: "h1".into(),
        by_hand: false,
        runner: RunnerChoice::Container,
        image: Some("dockerfile: Dockerfile".into()),
        setup: Vec::new(),
        all: "cargo test".into(),
        one: Some("cargo test -- --exact {name}".into()),
        some: None,
        list: Some("cargo test -- --list".into()),
        results: ResultsFormat::Libtest,
        env: Default::default(),
        functions: Default::default(),
        services: Vec::new(),
        problems: Vec::new(),
    }
}

/// A setup plan over `steps`; `approved` also makes it ready.
pub fn tests_plan(
    steps: Vec<clusia_core::tests::PlanStep>,
    approved: bool,
) -> clusia_core::tests::SetupPlan {
    clusia_core::tests::SetupPlan {
        recipe_hash: "h1".into(),
        steps,
        commands: Vec::new(),
        commands_approved: approved,
        ready: approved,
        blocked: None,
        system: None,
    }
}

fn right(path: &str, line: u32, commit: &str) -> Anchor {
    Anchor {
        path: path.into(),
        line,
        start_line: None,
        side: Side::Right,
        commit: commit.into(),
    }
}

/// A round over the demo draft, which gains `i4` and `i5`: `i1` kept, `i2` moved (the agent
/// proposes line 92; `before` is line 81), `i3` obsolete, `i4` with new wording and `i5` with
/// no result. The comments of `review` are left as they are but for the two new ones.
pub fn demo_round(review: &mut Review, state: RoundState) -> Revalidation {
    let head = review.head_sha.clone();
    review.draft.next_id = review.draft.next_id.max(5);
    for (id, line) in [("i4", 64), ("i5", 46)] {
        review.draft.items.push(DraftItem {
            id: id.into(),
            kind: DraftKind::LineComment,
            origin: Origin::Human,
            anchor: Some(right("src/auth/refresh.rs", line, &head)),
            thread: None,
            body: format!("Comment {id}."),
            status: ItemStatus::Ok,
            accepted: true,
            created_at: NOW,
        });
    }
    let item = |id: &str| {
        review
            .draft
            .items
            .iter()
            .find(|i| i.id == id)
            .expect("a demo item")
    };
    let proposal = |id: &str, before: Anchor, verdict: Verdict| Proposal {
        item: id.into(),
        before: Some(before),
        verdict,
        decision: Decision::Pending,
        fingerprint: fingerprint(item(id)),
    };
    let proposals = vec![
        proposal("i1", right("src/auth/refresh.rs", 44, &head), Verdict::Kept),
        proposal(
            "i2",
            right("src/auth/store.rs", 81, &head),
            Verdict::Moved {
                anchor: right("src/auth/store.rs", 92, &head),
                reason: "The function gained four lines above this one.".into(),
            },
        ),
        proposal(
            "i3",
            right("src/client/http.rs", 20, &head),
            Verdict::Obsolete {
                reason: "The retry loop was removed.".into(),
            },
        ),
        proposal(
            "i4",
            right("src/auth/refresh.rs", 64, &head),
            Verdict::Reword {
                text: "The new test covers two writers; a reader is still missing.".into(),
                reason: None,
            },
        ),
        proposal(
            "i5",
            right("src/auth/refresh.rs", 46, &head),
            Verdict::NotChecked,
        ),
    ];
    Revalidation {
        from_head: "1111111".into(),
        to_head: head,
        commits: vec![
            CommitLine {
                sha: "a1b2c3d".into(),
                title: "refactor: one retry path".into(),
            },
            CommitLine {
                sha: "e4f5a6b".into(),
                title: "fix: refresh early".into(),
            },
        ],
        before: proposals
            .iter()
            .map(|p| (p.item.clone(), p.before.clone()))
            .collect(),
        sp1_moved: 1,
        sp1_obsolete: 1,
        state,
        proposals,
        unreadable: 0,
        asked: 5,
        finished_at: Some(NOW),
        notified: false,
        diagrams_stale: None,
    }
}

/// How many working marks (rings and beating dots) `root` holds, itself included.
pub fn marks_in(app: &App, root: Entity) -> usize {
    let world = app.world();
    let mut count = 0;
    let mut stack = vec![root];
    while let Some(e) = stack.pop() {
        count += usize::from(
            world.get::<crate::ui::spinner::Spinner>(e).is_some()
                || world.get::<crate::ui::spinner::Beat>(e).is_some(),
        );
        if let Some(children) = world.get::<Children>(e) {
            stack.extend(children.iter());
        }
    }
    count
}

/// Opens the demo review with `demo_round` in `state` told by the daemon, and settles.
pub fn open_round(app: &mut App, state: RoundState) -> PrRef {
    let pr = open_ready(app, false);
    let round = {
        let mut tabs = app.world_mut().resource_mut::<ReviewTabs>();
        let ready = tabs
            .0
            .get_mut(&pr)
            .and_then(Tab::ready_mut)
            .expect("a ready tab");
        demo_round(&mut ready.view.review, state)
    };
    tell(
        app,
        Tell::Revalidation(RevalidationTell::Round {
            pr: pr.clone(),
            round: Some(round),
        }),
    );
    settle(app);
    recorded(app);
    pr
}

// ---- the 3D keyword view

/// Where the keyword view's image node sits on the window in tests.
pub const KEYWORDS_ORIGIN: Vec2 = Vec2::new(300.0, 120.0);

/// Opens the demo review on the keyword view of `fixture::keywords_map()`.
pub fn open_keywords(app: &mut App) -> PrRef {
    open_keywords_with(app, fixture::keywords_map(), |_| {})
}

/// Opens the demo review on the keyword view of `map`, after `edit` set the tab's keyword state
/// (so the scene is built from it).
pub fn open_keywords_with(
    app: &mut App,
    map: KeywordMap,
    edit: impl FnOnce(&mut KeywordsUi),
) -> PrRef {
    let pr = open_ready(app, false);
    {
        let mut tabs = app.world_mut().resource_mut::<ReviewTabs>();
        let ui = &mut tabs.0.get_mut(&pr).expect("an open tab").ui;
        ui.section = ReviewSection::Diagrams;
        ui.diagram = Some(KEYWORDS_KEY.into());
        edit(&mut ui.keywords);
    }
    let versions = fixture::with_keywords_map(fixture::demo_diagrams(NOW, &pr), map);
    tell(app, fixture::diagrams_tell_of(&pr, versions));
    settle(app);
    pr
}

/// Edits the keyword state of the tab of `pr` and runs a frame.
pub fn set_keywords(app: &mut App, pr: &PrRef, edit: impl FnOnce(&mut KeywordsUi)) {
    {
        let mut tabs = app.world_mut().resource_mut::<ReviewTabs>();
        edit(&mut tabs.0.get_mut(pr).expect("an open tab").ui.keywords);
    }
    settle(app);
}

pub fn keywords_ui(app: &App, pr: &PrRef) -> KeywordsUi {
    tab(app, pr).ui.keywords
}

/// The runtime of the keyword canvas of `pr`.
pub fn runtime<'a>(app: &'a App, pr: &PrRef) -> &'a KeywordsRuntime {
    app.world()
        .iter_entities()
        .find_map(|e| {
            let canvas = e.get::<KeywordsCanvas>()?;
            (canvas.0 == *pr).then(|| e.get::<KeywordsRuntime>())?
        })
        .expect("a keyword canvas with its runtime")
}

/// The scene and the hovered point of `pr`'s keyword view.
pub fn keywords_runtime(app: &App, pr: &PrRef) -> (Scene3D, Option<u32>) {
    let rt = runtime(app, pr);
    (rt.scene.clone(), rt.hover)
}

/// Every entity with a `C`.
pub fn entities<C: Component>(app: &mut App) -> Vec<Entity> {
    let mut q = app.world_mut().query_filtered::<Entity, With<C>>();
    q.iter(app.world()).collect()
}

/// Gives `entity` the size and place layout would: `origin` is its top-left corner on the
/// window, in logical pixels. The test app has no window, so its layout leaves a node it was
/// given a size for alone (`a_node_given_a_size_keeps_it_across_frames` pins that).
pub fn place_node(app: &mut App, entity: Entity, origin: Vec2, size: Vec2) {
    app.world_mut().entity_mut(entity).insert((
        ComputedNode {
            size,
            ..ComputedNode::DEFAULT
        },
        UiGlobalTransform::from_translation(origin + size / 2.0),
    ));
}

/// Lays the keyword image out at `size` (logical pixels) at `KEYWORDS_ORIGIN` and runs frames;
/// returns the origin.
pub fn size_keywords(app: &mut App, pr: &PrRef, size: Vec2) -> Vec2 {
    let image = find::<SceneImage>(app, |s| s.0 == *pr);
    place_node(app, image, KEYWORDS_ORIGIN, size);
    settle(app);
    KEYWORDS_ORIGIN
}

/// Where point `index` of `pr`'s scene is on the window (the image must have been sized).
pub fn point_screen_pos(app: &mut App, pr: &PrRef, index: u32) -> Vec2 {
    let image = find::<SceneImage>(app, |s| s.0 == *pr);
    let size = app
        .world()
        .get::<ComputedNode>(image)
        .expect("a sized image")
        .size;
    let rt = runtime(app, pr);
    let point = &rt.scene.points[index as usize];
    let (at, _) = render::project(&rt.pose, rt.lens, size, render::world(point.pos))
        .expect("the point is in front of the camera");
    KEYWORDS_ORIGIN + at
}

// ---- the pointer on the 3D keyword view

fn location(position: Vec2) -> Location {
    Location {
        target: NormalizedRenderTarget::None {
            width: 1,
            height: 1,
        },
        position,
    }
}

fn nowhere() -> HitData {
    HitData::new(Entity::PLACEHOLDER, 0.0, None, None)
}

fn image_of(app: &mut App, pr: &PrRef) -> Entity {
    find::<SceneImage>(app, |s| s.0 == *pr)
}

fn press_at(app: &mut App, image: Entity, position: Vec2) {
    app.world_mut().trigger(Pointer::new(
        PointerId::Mouse,
        location(position),
        Press {
            button: PointerButton::Primary,
            hit: nowhere(),
            count: 1,
        },
        image,
    ));
}

fn click_event(app: &mut App, image: Entity, position: Vec2) {
    app.world_mut().trigger(Pointer::new(
        PointerId::Mouse,
        location(position),
        Click {
            button: PointerButton::Primary,
            hit: nowhere(),
            duration: Duration::from_millis(80),
            count: 1,
        },
        image,
    ));
}

/// The pointer moves to `position` (window pixels) over the 3D image.
pub fn hover_at(app: &mut App, pr: &PrRef, position: Vec2) {
    let image = image_of(app, pr);
    app.world_mut().trigger(Pointer::new(
        PointerId::Mouse,
        location(position),
        Move {
            hit: nowhere(),
            delta: Vec2::ZERO,
        },
        image,
    ));
    app.update();
}

/// The pointer leaves the 3D image.
pub fn leave(app: &mut App, pr: &PrRef) {
    let image = image_of(app, pr);
    app.world_mut().trigger(Pointer::new(
        PointerId::Mouse,
        location(Vec2::ZERO),
        Out { hit: nowhere() },
        image,
    ));
    app.update();
}

/// A press and a click at `position`.
pub fn click_at(app: &mut App, pr: &PrRef, position: Vec2) {
    let image = image_of(app, pr);
    press_at(app, image, position);
    click_event(app, image, position);
    settle(app);
}

/// A press at `from`, one drag of `delta`, the release, and the click the picking backend
/// sends when the button is released over what was pressed.
pub fn drag_by(app: &mut App, pr: &PrRef, from: Vec2, delta: Vec2) {
    let image = image_of(app, pr);
    press_at(app, image, from);
    app.world_mut().trigger(Pointer::new(
        PointerId::Mouse,
        location(from + delta),
        Drag {
            button: PointerButton::Primary,
            distance: delta,
            delta,
        },
        image,
    ));
    app.world_mut().trigger(Pointer::new(
        PointerId::Mouse,
        location(from + delta),
        DragEnd {
            button: PointerButton::Primary,
            distance: delta,
        },
        image,
    ));
    click_event(app, image, from + delta);
    settle(app);
}

/// The wheel turns `lines` (positive: up) over `entity`.
pub fn wheel(app: &mut App, entity: Entity, lines: f32) {
    app.world_mut().trigger(Pointer::new(
        PointerId::Mouse,
        location(Vec2::ZERO),
        Scroll {
            unit: MouseScrollUnit::Line,
            x: 0.0,
            y: lines,
            hit: nowhere(),
            phase: TouchPhase::Moved,
        },
        entity,
    ));
    settle(app);
}

/// The wheel turns `lines` (positive: up) over the 3D image.
pub fn scroll_at(app: &mut App, pr: &PrRef, position: Vec2, lines: f32) {
    let image = image_of(app, pr);
    app.world_mut().trigger(Pointer::new(
        PointerId::Mouse,
        location(position),
        Scroll {
            unit: MouseScrollUnit::Line,
            x: 0.0,
            y: lines,
            hit: nowhere(),
            phase: TouchPhase::Moved,
        },
        image,
    ));
    settle(app);
}

/// The points a click at their own centre would pick (nothing nearer covers them).
pub fn pickable(app: &mut App, pr: &PrRef) -> Vec<u32> {
    let image = image_of(app, pr);
    let size = app
        .world()
        .get::<ComputedNode>(image)
        .expect("a sized image")
        .size;
    let ui = keywords_ui(app, pr);
    let rt = runtime(app, pr);
    (0..rt.scene.points.len() as u32)
        .filter(|&i| {
            let point = &rt.scene.points[i as usize];
            let Some((at, _)) = render::project(&rt.pose, rt.lens, size, render::world(point.pos))
            else {
                return false;
            };
            input::pick(&rt.scene, &ui, &rt.pose, rt.lens, size, at) == Some(i)
        })
        .collect()
}

/// Where byte `offset` of the code `Text` on `line` sits, in logical window pixels: on its first
/// visual line, at the left edge of the character that starts there.
pub fn code_point(app: &App, line: Entity, offset: usize) -> Vec2 {
    use bevy::text::ComputedTextBlock;
    let block = app
        .world()
        .get::<ComputedTextBlock>(line)
        .expect("a laid-out text");
    let node = app.world().get::<ComputedNode>(line).expect("laid out");
    let layout = &crate::ui::code_select::drawn_layout(block, node);
    let cursor = parley::editing::Cursor::from_byte_index(
        layout,
        offset,
        parley::layout::Affinity::Downstream,
    );
    let g = cursor.geometry(layout, 1.0);
    let node = app.world().get::<ComputedNode>(line).expect("laid out");
    let at = app
        .world()
        .get::<UiGlobalTransform>(line)
        .expect("positioned");
    let scale = node.inverse_scale_factor;
    let top_left = at.translation - node.size / 2.0;
    (top_left + Vec2::new(g.x0 as f32, ((g.y0 + g.y1) / 2.0) as f32)) * scale
}

/// A primary press on the code `Text` `line` at `at`, and a frame.
pub fn press_code(app: &mut App, line: Entity, at: Vec2) {
    app.world_mut().trigger(Pointer::new(
        PointerId::Mouse,
        location(at),
        Press {
            button: PointerButton::Primary,
            hit: nowhere(),
            count: 1,
        },
        line,
    ));
    app.update();
}

/// The pointer, held since a press on `line` at `from`, moves to `to`: a drag, and a frame.
pub fn drag_code(app: &mut App, line: Entity, from: Vec2, to: Vec2) {
    app.world_mut().trigger(Pointer::new(
        PointerId::Mouse,
        location(to),
        Drag {
            button: PointerButton::Primary,
            distance: to - from,
            delta: to - from,
        },
        line,
    ));
    app.update();
}

/// The key `code` goes down with the Cmd key held, as the window sends it, and a frame.
pub fn chord(app: &mut App, code: KeyCode) {
    use bevy::input::ButtonState;
    use bevy::input::keyboard::{Key, KeyboardInput};
    for key in [KeyCode::SuperLeft, code] {
        app.world_mut().write_message(KeyboardInput {
            key_code: key,
            logical_key: Key::Unidentified(bevy::input::keyboard::NativeKey::Unidentified),
            state: ButtonState::Pressed,
            text: None,
            repeat: false,
            window: Entity::PLACEHOLDER,
        });
    }
    app.update();
}

/// The left mouse button goes down where no code is, as the window sends it, and a frame.
pub fn left_press(app: &mut App) {
    use bevy::input::ButtonState;
    use bevy::input::mouse::{MouseButton, MouseButtonInput};
    app.world_mut().write_message(MouseButtonInput {
        button: MouseButton::Left,
        state: ButtonState::Pressed,
        window: Entity::PLACEHOLDER,
    });
    app.update();
}

/// Esc goes down and comes up, as the window sends it, and the frames that settle.
pub fn press_escape(app: &mut App) {
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::Escape);
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    settle(app);
}

/// A click on the dimmed layer of the functions' driver dialog, and the frames that settle.
pub fn click_backdrop(app: &mut App) {
    use crate::review_state::Modal;
    use crate::screens::review::shell::ModalFor;
    let root = find::<ModalFor>(app, |m| m.modal == Modal::DriverCode);
    click(app, root);
    settle(app);
}

/// Gives the diff of `pr` a patch for `file` in which `line` of the new side can carry a
/// comment, replacing the file's own patch.
pub fn allow_comments_on(app: &mut App, pr: &PrRef, file: &str, line: u32) {
    let patch = format!("@@ -{line},1 +{line},1 @@\n-old\n+new\n");
    let mut tabs = app.world_mut().resource_mut::<ReviewTabs>();
    let ready = tabs
        .0
        .get_mut(pr)
        .and_then(|t| t.ready_mut())
        .expect("a ready review");
    ready.view.diff.retain(|f| f.path != file);
    ready.view.diff.push(clusia_core::FileDiff {
        path: file.into(),
        previous_path: None,
        status: "modified".into(),
        additions: 1,
        deletions: 1,
        patch: Some(patch),
    });
    app.update();
}

/// The daemon is gone: the window is read-only.
pub fn go_offline(app: &mut App) {
    app.world_mut().resource_mut::<Model>().connection = bridge::Connection::Lost("gone".into());
    app.update();
}
