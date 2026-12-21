//! Command line: the window contract (`--home`, `--review`, `--config`) plus demo and
//! screenshot switches.

use std::path::PathBuf;

use clap::Parser;
use clusia_core::config::DiffView;
use clusia_core::diagram::DiagramKind;
use clusia_core::{PrRef, PrRefError};
use clusia_protocol::WindowTarget;

/// The demo states `--scene` can show.
#[derive(clap::ValueEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scene {
    Diff,
    Split,
    DiffSelected,
    SplitSelected,
    Comments,
    CommentsHidden,
    /// The review header with the author's profile card open under the name.
    PersonCard,
    Finalize,
    WhatsNew,
    Loading,
    Failed,
    Leave,
    Palette,
    /// The palette with a repository path typed and its branches listed.
    PaletteBranches,
    Composer,
    ComposerPreview,
    Emoji,
    Gif,
    Rendered,
    FirstRun,
    ConfigGeneral,
    ConfigNotifications,
    ConfigNotificationsBottom,
    ConfigMedia,
    ConfigAbout,
    ConfigAppearance,
    AgentChat,
    ConfigHarness,
    /// Config › Harness scrolled to *What the agent spent*.
    ConfigHarnessUsage,
    Permission,
    /// *Look here first*: the opening section of a review, ranked with its reasons.
    LookFirst,
    Security,
    Audits,
    AuditsAll,
    Revalidated,
    RevalidatedBanner,
    ConfigHarnessCodex,
    AgentChatCodex,
    PermissionCodex,
    FirstRunBoth,
    HomeFooter,
    ConfigHarnessCustom,
    AgentChatCustom,
    PermissionOther,
    FirstRunCustom,
    Diagrams,
    DiagramsDeps,
    DiagramsSequence,
    DiagramsEr,
    DiagramsUsecase,
    DiagramsDataflow,
    DiagramsStates,
    DiagramsClasses,
    DiagramNode,
    DiagramsDrawing,
    DiagramsCompare,
    /// The 3D keyword view, as Keywords3D.png.
    DiagramsKeywords,
    /// The 3D keyword view with the Token refresh use case focused.
    DiagramsKeywordsUsecase,
    /// The 3D keyword view with the code card of the changed `refresh` declaration open.
    KeywordsCard,
    /// The 3D keyword view as the first 2D projection.
    KeywordsXy,
    /// The Diagrams tab with nothing drawn and no harness set up.
    DiagramsNoHarness,
    /// The Diagrams tab with nothing drawn, a harness set up and drawing on open off.
    DiagramsNoAutoDraw,
    /// The Diff's Story view, written (DiffStory.png).
    DiffStory,
    /// The Diff's Story view before anything is written (DiffStory-static.png).
    DiffStoryStatic,
    /// The Diff's Story view written for an older commit (DiffStory-outdated.png).
    DiffStoryOutdated,
    /// The Diff's Story view with the changes since the previous version marked (DiffStory-compare.png).
    DiffStoryCompare,
    /// The Diff's Calls view around `TokenStore::refresh` (DiffCalls.png).
    DiffCalls,
    /// The Diff's Calls view for a change in a language with no call graph (DiffCalls-unsupported.png).
    DiffCallsUnsupported,
    /// Config › Harness opened at the *Draw diagrams* checkbox, as the Diagrams tab's link does.
    ConfigFocus,
    /// The window after a restart, its tabs back.
    Restored,
    /// The Tests tab before anything was generated (Tests-empty.png).
    TestsEmpty,
    /// The Tests tab while the recipe is written.
    TestsGenerating,
    /// Auto Tests with a finished run and a failure selected (Tests-tests.png).
    TestsAuto,
    /// Auto Tests while a run goes: the results so far and the log.
    TestsRunning,
    /// The Tests tab after a recipe that could not be used.
    TestsFailed,
    /// The Tests tab when Clúsia refuses to run the tests.
    TestsRefused,
    /// Auto Tests with a run of an older commit.
    TestsStale,
    /// Auto Tests over a recipe edited by hand, with the agent's proposal waiting.
    TestsProposal,
    /// The setup plan to approve, over the tab (Tests-setup.png).
    TestsSetup,
    /// The setup plan after the image build failed: the badge, the failed row, its output and
    /// Try again.
    TestsSetupFailed,
    /// The Run Function tests sub-tab as Tests-functions.png shows it: the changed functions,
    /// the failed case open and its result.
    TestsFunctions,
    /// The Run Function tests sub-tab while every case runs: the progress and Stop.
    TestsFunctionsRunning,
    /// The Run Function tests sub-tab with a function whose signature changed since its cases.
    TestsFunctionsStale,
    /// The Run Function tests sub-tab with a function's driver open as plain text.
    TestsFunctionsDriver,
    /// The Tests tab's Run Function tests sub-tab with the **Open the QA cockpit →** button.
    CockpitEntry,
    /// The QA cockpit of a review with nothing written yet.
    CockpitEmpty,
    /// The QA cockpit with three scenarios, two benchmarks and a comparison; *Refresh under
    /// steady traffic* is selected.
    CockpitScenario,
    /// The QA cockpit with a benchmark running live on main's side of its third round.
    CockpitBench,
    /// The QA cockpit with the approval modal of a scenario open.
    CockpitApprove,
    /// The QA cockpit with the Prepare main modal open.
    CockpitMain,
    /// The QA cockpit with a load test compared with main, both systems up.
    CockpitLoad,
    /// The QA cockpit with a load test to run on main while main's system is not started.
    CockpitLoadMain,
    /// The Tests tab's System sub-tab before the system started: the recipe and the endpoints.
    SystemIdle,
    /// The Tests tab's System sub-tab with the system running, a Send's result and the logs.
    SystemRunning,
    /// The Tests tab's System sub-tab with the system unhealthy and what ran.
    SystemUnhealthy,
    /// The Tests tab's System sub-tab with the setup plan open to start the system.
    SystemSetup,
    /// Config › Tests (Tests-config.png).
    ConfigTests,
}

impl Scene {
    /// The kind of diagram a scene selects (the Diagrams tab shows the drawing of that kind).
    pub fn diagram_kind(self) -> Option<DiagramKind> {
        match self {
            Scene::Diagrams | Scene::DiagramNode | Scene::DiagramsCompare => {
                Some(DiagramKind::Flow)
            }
            Scene::DiagramsDeps => Some(DiagramKind::Graph),
            Scene::DiagramsSequence => Some(DiagramKind::Sequence),
            Scene::DiagramsEr => Some(DiagramKind::EntityRelationship),
            Scene::DiagramsUsecase => Some(DiagramKind::UseCases),
            Scene::DiagramsDataflow => Some(DiagramKind::DataFlow),
            Scene::DiagramsStates => Some(DiagramKind::States),
            Scene::DiagramsClasses => Some(DiagramKind::Classes),
            Scene::DiagramsKeywords
            | Scene::DiagramsKeywordsUsecase
            | Scene::KeywordsCard
            | Scene::KeywordsXy => Some(DiagramKind::Keywords),
            _ => None,
        }
    }

    /// The scenes of the 3D keyword view, whose screenshots wait for the 3D camera.
    pub fn is_keywords(self) -> bool {
        self.diagram_kind() == Some(DiagramKind::Keywords)
    }

    /// The scenes of the Diagrams tab; each one hides the right panel, as the mockups have none.
    pub fn is_diagram(self) -> bool {
        self.diagram_kind().is_some() || self == Scene::DiagramsDrawing
    }

    /// The scenes that show a review's Tests tab; each one hides the right panel, as the
    /// mockups have none.
    pub fn is_tests(self) -> bool {
        matches!(
            self,
            Scene::TestsEmpty
                | Scene::TestsGenerating
                | Scene::TestsAuto
                | Scene::TestsRunning
                | Scene::TestsFailed
                | Scene::TestsRefused
                | Scene::TestsStale
                | Scene::TestsProposal
                | Scene::TestsSetup
                | Scene::TestsSetupFailed
                | Scene::TestsFunctions
                | Scene::TestsFunctionsRunning
                | Scene::TestsFunctionsStale
                | Scene::TestsFunctionsDriver
                | Scene::CockpitEntry
                | Scene::CockpitEmpty
                | Scene::CockpitScenario
                | Scene::CockpitBench
                | Scene::CockpitApprove
                | Scene::CockpitMain
                | Scene::CockpitLoad
                | Scene::CockpitLoadMain
                | Scene::SystemIdle
                | Scene::SystemRunning
                | Scene::SystemUnhealthy
                | Scene::SystemSetup
        )
    }

    /// The Diff view a scene shows, when it shows one (Config's *Open the Diff as* is not touched).
    pub fn diff_view(self) -> Option<DiffView> {
        match self {
            Scene::DiffStory
            | Scene::DiffStoryStatic
            | Scene::DiffStoryOutdated
            | Scene::DiffStoryCompare => Some(DiffView::Story),
            Scene::DiffCalls | Scene::DiffCallsUnsupported => Some(DiffView::Calls),
            _ => None,
        }
    }
}

#[derive(Parser, Debug, Clone, PartialEq)]
#[command(name = "clusia-app", version, about = "Clúsia window")]
pub struct Args {
    /// Clúsia home (defaults to CLUSIA_HOME or ~/Library/Application Support/Clusia).
    #[arg(long)]
    pub home: Option<PathBuf>,
    /// Open this review: owner/repo#n or a pull request URL.
    #[arg(long, value_name = "PR", conflicts_with = "config")]
    pub review: Option<String>,
    /// Open Config.
    #[arg(long)]
    pub config: bool,
    /// Open Config on one page (`general`, `git`, `notifications`, …).
    #[arg(long, value_name = "PAGE", conflicts_with_all = ["config", "review"])]
    pub config_page: Option<String>,
    /// Show demo data: no daemon, nothing is saved.
    #[arg(long)]
    pub demo: bool,
    /// With --demo: start in the dark theme.
    #[arg(long, requires = "demo")]
    pub dark: bool,
    /// With --demo: start in the light theme, whatever the macOS appearance is.
    #[arg(long, requires = "demo", conflicts_with = "dark")]
    pub light: bool,
    /// With --demo: the text size (`small`, `medium` or `large`).
    #[arg(long, value_name = "SIZE", requires = "demo", hide = true)]
    pub text_size: Option<String>,
    /// With --demo: the text font (`Inter`, `SF Pro` or an installed family).
    #[arg(long, value_name = "FAMILY", requires = "demo", hide = true)]
    pub text_font: Option<String>,
    /// With --demo: stage the demo review in one state (screenshots).
    #[arg(long, value_enum, requires = "demo", hide = true)]
    pub scene: Option<Scene>,
    /// Render the first frames to this PNG, then exit.
    #[arg(long, value_name = "PNG")]
    pub screenshot: Option<PathBuf>,
    /// With --screenshot: save this many consecutive frames (`<name>-0.png`, `<name>-1.png`, …).
    #[arg(long, requires = "screenshot", default_value_t = 1, hide = true)]
    pub frames: u32,
    /// With --screenshot: advance the clock this many milliseconds per frame (animations).
    #[arg(long, value_name = "MS", requires = "screenshot", hide = true)]
    pub frame_ms: Option<u64>,
}

impl Args {
    pub fn target(&self) -> Result<WindowTarget, PrRefError> {
        if let Some(pr) = &self.review {
            return Ok(WindowTarget::Review {
                pr: pr.parse::<PrRef>()?,
            });
        }
        if let Some(page) = &self.config_page {
            return Ok(WindowTarget::ConfigPage { page: page.clone() });
        }
        Ok(if self.config {
            WindowTarget::Config
        } else {
            WindowTarget::Home
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Args, clap::Error> {
        Args::try_parse_from(std::iter::once("clusia-app").chain(args.iter().copied()))
    }

    #[test]
    fn the_keyword_scenes_are_diagram_scenes_of_their_kind() {
        use clusia_core::diagram::DiagramKind;
        for (name, scene) in [
            ("diagrams-keywords", Scene::DiagramsKeywords),
            ("diagrams-keywords-usecase", Scene::DiagramsKeywordsUsecase),
            ("keywords-card", Scene::KeywordsCard),
            ("keywords-xy", Scene::KeywordsXy),
        ] {
            let a = parse(&["--demo", "--scene", name]).unwrap();
            assert_eq!(a.scene, Some(scene), "{name}");
            assert_eq!(scene.diagram_kind(), Some(DiagramKind::Keywords));
            assert!(scene.is_diagram() && scene.is_keywords(), "{name}");
        }
        assert!(!Scene::Diagrams.is_keywords());
        assert!(!Scene::DiagramsDrawing.is_keywords());
    }

    #[test]
    fn targets() {
        assert_eq!(parse(&[]).unwrap().target().unwrap(), WindowTarget::Home);
        assert_eq!(
            parse(&["--config"]).unwrap().target().unwrap(),
            WindowTarget::Config
        );
        let pr: PrRef = "acme/widgets#7".parse().unwrap();
        for form in ["acme/widgets#7", "https://github.com/acme/widgets/pull/7"] {
            assert_eq!(
                parse(&["--review", form]).unwrap().target().unwrap(),
                WindowTarget::Review { pr: pr.clone() }
            );
        }
        assert!(parse(&["--review", "nope"]).unwrap().target().is_err());
    }

    #[test]
    fn conflicting_and_dependent_flags() {
        assert!(parse(&["--review", "a/b#1", "--config"]).is_err());
        assert!(parse(&["--dark"]).is_err(), "--dark needs --demo");
        let a = parse(&[
            "--demo",
            "--dark",
            "--screenshot",
            "/tmp/x.png",
            "--home",
            "/h",
        ])
        .unwrap();
        assert!(a.demo && a.dark);
        assert_eq!(a.screenshot, Some(PathBuf::from("/tmp/x.png")));
        assert_eq!(a.home, Some(PathBuf::from("/h")));
        assert_eq!((a.frames, a.frame_ms), (1, None));
        assert!(
            parse(&["--frames", "8"]).is_err(),
            "--frames needs --screenshot"
        );
        let a = parse(&[
            "--screenshot",
            "/tmp/x.png",
            "--frames",
            "8",
            "--frame-ms",
            "150",
        ])
        .unwrap();
        assert_eq!((a.frames, a.frame_ms), (8, Some(150)));
    }

    #[test]
    fn scenes_need_demo() {
        assert!(parse(&["--scene", "diff"]).is_err());
        assert_eq!(
            parse(&["--demo", "--scene", "whats-new"]).unwrap().scene,
            Some(Scene::WhatsNew)
        );
        assert_eq!(parse(&["--demo"]).unwrap().scene, None);
        assert!(parse(&["--demo", "--scene", "nope"]).is_err());
    }

    #[test]
    fn composer_media_and_first_run_scenes_parse() {
        for (name, scene) in [
            ("palette-branches", Scene::PaletteBranches),
            ("composer", Scene::Composer),
            ("composer-preview", Scene::ComposerPreview),
            ("emoji", Scene::Emoji),
            ("gif", Scene::Gif),
            ("rendered", Scene::Rendered),
            ("first-run", Scene::FirstRun),
            ("config-general", Scene::ConfigGeneral),
            ("config-notifications", Scene::ConfigNotifications),
            (
                "config-notifications-bottom",
                Scene::ConfigNotificationsBottom,
            ),
            ("config-media", Scene::ConfigMedia),
            ("config-about", Scene::ConfigAbout),
            ("agent-chat", Scene::AgentChat),
            ("config-harness", Scene::ConfigHarness),
            ("config-harness-usage", Scene::ConfigHarnessUsage),
            ("permission", Scene::Permission),
            ("look-first", Scene::LookFirst),
            ("security", Scene::Security),
            ("audits", Scene::Audits),
            ("audits-all", Scene::AuditsAll),
            ("revalidated", Scene::Revalidated),
            ("revalidated-banner", Scene::RevalidatedBanner),
            ("config-harness-codex", Scene::ConfigHarnessCodex),
            ("agent-chat-codex", Scene::AgentChatCodex),
            ("permission-codex", Scene::PermissionCodex),
            ("first-run-both", Scene::FirstRunBoth),
            ("home-footer", Scene::HomeFooter),
            ("config-harness-custom", Scene::ConfigHarnessCustom),
            ("agent-chat-custom", Scene::AgentChatCustom),
            ("permission-other", Scene::PermissionOther),
            ("first-run-custom", Scene::FirstRunCustom),
            ("diagrams-no-harness", Scene::DiagramsNoHarness),
            ("diagrams-no-auto-draw", Scene::DiagramsNoAutoDraw),
            ("config-focus", Scene::ConfigFocus),
        ] {
            assert_eq!(
                parse(&["--demo", "--scene", name]).unwrap().scene,
                Some(scene),
                "{name}"
            );
        }
    }

    #[test]
    fn diagram_scenes_parse_and_know_their_kind() {
        for (name, scene, kind) in [
            ("diagrams", Scene::Diagrams, Some(DiagramKind::Flow)),
            (
                "diagrams-deps",
                Scene::DiagramsDeps,
                Some(DiagramKind::Graph),
            ),
            (
                "diagrams-sequence",
                Scene::DiagramsSequence,
                Some(DiagramKind::Sequence),
            ),
            (
                "diagrams-er",
                Scene::DiagramsEr,
                Some(DiagramKind::EntityRelationship),
            ),
            (
                "diagrams-usecase",
                Scene::DiagramsUsecase,
                Some(DiagramKind::UseCases),
            ),
            (
                "diagrams-dataflow",
                Scene::DiagramsDataflow,
                Some(DiagramKind::DataFlow),
            ),
            (
                "diagrams-states",
                Scene::DiagramsStates,
                Some(DiagramKind::States),
            ),
            (
                "diagrams-classes",
                Scene::DiagramsClasses,
                Some(DiagramKind::Classes),
            ),
            ("diagram-node", Scene::DiagramNode, Some(DiagramKind::Flow)),
            ("diagrams-drawing", Scene::DiagramsDrawing, None),
            (
                "diagrams-compare",
                Scene::DiagramsCompare,
                Some(DiagramKind::Flow),
            ),
        ] {
            assert_eq!(
                parse(&["--demo", "--scene", name]).unwrap().scene,
                Some(scene),
                "{name}"
            );
            assert_eq!(scene.diagram_kind(), kind, "{name}");
            assert!(scene.is_diagram(), "{name}");
        }
        assert!(!Scene::Diff.is_diagram() && !Scene::Audits.is_diagram());
    }

    #[test]
    fn the_tests_scenes_parse_and_say_which_are_in_a_review() {
        for (name, scene, in_review) in [
            ("tests-empty", Scene::TestsEmpty, true),
            ("tests-generating", Scene::TestsGenerating, true),
            ("tests-auto", Scene::TestsAuto, true),
            ("tests-running", Scene::TestsRunning, true),
            ("tests-failed", Scene::TestsFailed, true),
            ("tests-refused", Scene::TestsRefused, true),
            ("tests-stale", Scene::TestsStale, true),
            ("tests-proposal", Scene::TestsProposal, true),
            ("tests-setup", Scene::TestsSetup, true),
            ("tests-setup-failed", Scene::TestsSetupFailed, true),
            ("tests-functions", Scene::TestsFunctions, true),
            (
                "tests-functions-running",
                Scene::TestsFunctionsRunning,
                true,
            ),
            ("tests-functions-stale", Scene::TestsFunctionsStale, true),
            ("tests-functions-driver", Scene::TestsFunctionsDriver, true),
            ("cockpit-entry", Scene::CockpitEntry, true),
            ("cockpit-empty", Scene::CockpitEmpty, true),
            ("cockpit-scenario", Scene::CockpitScenario, true),
            ("cockpit-bench", Scene::CockpitBench, true),
            ("cockpit-approve", Scene::CockpitApprove, true),
            ("cockpit-main", Scene::CockpitMain, true),
            ("cockpit-load", Scene::CockpitLoad, true),
            ("cockpit-load-main", Scene::CockpitLoadMain, true),
            ("system-idle", Scene::SystemIdle, true),
            ("system-running", Scene::SystemRunning, true),
            ("system-unhealthy", Scene::SystemUnhealthy, true),
            ("system-setup", Scene::SystemSetup, true),
            ("config-tests", Scene::ConfigTests, false),
        ] {
            assert_eq!(
                parse(&["--demo", "--scene", name]).unwrap().scene,
                Some(scene),
                "{name}"
            );
            assert_eq!(scene.is_tests(), in_review, "{name}");
            assert!(!scene.is_diagram(), "{name}");
        }
        assert!(!Scene::Diff.is_tests() && !Scene::Audits.is_tests());
    }

    #[test]
    fn light_is_the_counterpart_of_dark() {
        assert!(parse(&["--demo", "--light"]).unwrap().light);
        assert!(parse(&["--light"]).is_err(), "--light needs --demo");
        assert!(parse(&["--demo", "--dark", "--light"]).is_err());
    }

    #[test]
    fn a_config_page_is_a_window_target() {
        assert_eq!(
            parse(&["--config-page", "git"]).unwrap().target().unwrap(),
            WindowTarget::ConfigPage { page: "git".into() }
        );
        assert!(parse(&["--config-page", "git", "--config"]).is_err());
        assert!(parse(&["--config-page", "git", "--review", "a/b#1"]).is_err());
    }

    #[test]
    fn the_diff_view_scenes_parse_and_know_their_view() {
        use clusia_core::config::DiffView;
        for (name, scene, view) in [
            ("diff-story", Scene::DiffStory, DiffView::Story),
            ("diff-story-static", Scene::DiffStoryStatic, DiffView::Story),
            (
                "diff-story-outdated",
                Scene::DiffStoryOutdated,
                DiffView::Story,
            ),
            (
                "diff-story-compare",
                Scene::DiffStoryCompare,
                DiffView::Story,
            ),
            ("diff-calls", Scene::DiffCalls, DiffView::Calls),
            (
                "diff-calls-unsupported",
                Scene::DiffCallsUnsupported,
                DiffView::Calls,
            ),
        ] {
            assert_eq!(
                parse(&["--demo", "--scene", name]).unwrap().scene,
                Some(scene),
                "{name}"
            );
            assert_eq!(scene.diff_view(), Some(view), "{name}");
            assert!(!scene.is_diagram(), "{name}");
        }
        for scene in [Scene::Diff, Scene::Split, Scene::Diagrams, Scene::Audits] {
            assert_eq!(scene.diff_view(), None, "{scene:?}");
        }
    }
}
