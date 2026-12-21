//! Each review tab's state: its phase (loading, failed, ready) and its UI state
//! (section, file, Unified/Split, comment editor, modal). The bridge's tells move the phase;
//! screens read it and change the UI state.

use std::collections::{BTreeSet, HashMap};

use bevy::prelude::*;
use clusia_core::config::{DiffView, HarnessKind};
use clusia_core::look::LookFirst;
use clusia_core::{PrRef, Side, ThreadRef, Verdict};
use clusia_protocol::{
    ErrorCode, LoadStep, LoadStepKind, NewsItem, PublishResult, ReviewView, StepStatus,
};

use crate::bridge::{Ask, Asks, Model, Tell};
use crate::nav::{Nav, NavSystems};
use crate::ui::composer::ComposerMode;

/// Diff lines shown at first and added by each *Show more*.
pub const SHOW_STEP: usize = 500;

/// Under an editor whose write was in flight when the connection dropped.
pub const LOST_WHILE_SAVING: &str =
    "Lost the connection to clusiad — your text is kept; check the draft after reconnecting";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ReviewSection {
    /// *Look here first*: where the risk is. A newly opened review starts here.
    Look,
    Diagrams,
    Security,
    #[default]
    Diff,
    Audits,
    Comments,
    Tests,
}

impl ReviewSection {
    pub const ALL: [ReviewSection; 7] = [
        ReviewSection::Look,
        ReviewSection::Diagrams,
        ReviewSection::Security,
        ReviewSection::Diff,
        ReviewSection::Audits,
        ReviewSection::Comments,
        ReviewSection::Tests,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ReviewSection::Look => "Look first",
            ReviewSection::Diagrams => "Diagrams",
            ReviewSection::Security => "Security",
            ReviewSection::Diff => "Diff",
            ReviewSection::Audits => "Audits",
            ReviewSection::Comments => "Comments",
            ReviewSection::Tests => "Tests",
        }
    }

    /// The id the daemon keeps for a tab's section.
    pub fn id(self) -> &'static str {
        match self {
            ReviewSection::Look => "look",
            ReviewSection::Diagrams => "diagrams",
            ReviewSection::Security => "security",
            ReviewSection::Diff => "diff",
            ReviewSection::Audits => "audits",
            ReviewSection::Comments => "comments",
            ReviewSection::Tests => "tests",
        }
    }

    pub fn from_id(id: &str) -> Option<ReviewSection> {
        ReviewSection::ALL.into_iter().find(|s| s.id() == id)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum DiffMode {
    #[default]
    Unified,
    Split,
    Story,
    Calls,
}

impl From<DiffView> for DiffMode {
    fn from(view: DiffView) -> Self {
        match view {
            DiffView::Unified => DiffMode::Unified,
            DiffView::Split => DiffMode::Split,
            DiffView::Story => DiffMode::Story,
            DiffView::Calls => DiffMode::Calls,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum CommentsFilter {
    #[default]
    Open,
    Resolved,
    All,
}

/// Whether the revalidation screen replaces the review's tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum RevalView {
    /// It shows while a suggestion waits or a round is on its way, and not otherwise.
    #[default]
    Auto,
    /// *Back to review*: the tabs, until a new round opens.
    Closed,
    /// *Review them*: the screen, whatever waits.
    Open,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Modal {
    WhatsNew,
    Finalize,
    /// Closing a tab whose draft has items.
    Leave,
    /// The dialog of a diagram box, for `TabUi.diagram_node`.
    DiagramNode,
    /// The Full view of a Calls node, for `TabUi.calls_node`.
    CallsNode,
    /// The setup plan of a review's tests, for `TestsModel.plan`.
    TestSetup,
    /// The driver of a changed function, for `FunctionsModel.driver`.
    DriverCode,
    /// The approval of a scenario's command and script, for `CockpitModel.modal`.
    CockpitApprove,
    /// Main's setup plan in the cockpit, for `CockpitModel.modal`.
    CockpitMain,
    /// The confirmation to remove a scenario, for `CockpitModel.modal`.
    CockpitRemove,
    /// The confirmation to allow the system outbound network, for `SystemModel.network_confirm`.
    SystemNetwork,
}

/// What the comment editor writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditTarget {
    /// A new line comment; `start` for a range on the same side.
    Line {
        path: String,
        side: Side,
        start: Option<u32>,
        line: u32,
    },
    Reply(ThreadRef),
    General,
    /// An existing draft item, by id.
    Item(String),
    /// A waiting suggestion of the agent, being edited before it joins the draft. It is drawn
    /// in the diff under its line, like a line comment, on the head side.
    Suggestion {
        id: String,
        path: String,
        start: Option<u32>,
        line: u32,
    },
    /// A waiting finding of a check, being edited before it joins the draft. It is drawn under
    /// its card in Security or Audits, not in the diff.
    Finding(String),
    /// A comment on a diagram box: the drawing's version number, its key and the box's id. It
    /// is written in the box dialog, not in the diff or a panel.
    DiagramNode {
        number: u32,
        key: String,
        node: String,
    },
    /// A comment on a Story step: the version's number and the step's id. It is written in the
    /// step's card; the daemon builds the body with the step's title.
    StoryStep {
        number: u32,
        step: String,
    },
    /// A comment on a Calls node, by `FunctionId.0`. It is written in the node's panel or
    /// its Full view.
    CallsNode {
        function: String,
    },
}

impl EditTarget {
    /// Where the editor sits in a diff: the place of a line comment, or of the suggestion being
    /// edited (always the head side). `None` for the other targets.
    pub fn line_place(&self) -> Option<(&str, Side, Option<u32>, u32)> {
        match self {
            EditTarget::Line {
                path,
                side,
                start,
                line,
            } => Some((path, *side, *start, *line)),
            EditTarget::Suggestion {
                path, start, line, ..
            } => Some((path, Side::Right, *start, *line)),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Editor {
    pub target: EditTarget,
    pub text: String,
    /// The daemon's refusal, shown under the text (which is kept).
    pub error: Option<String>,
    /// Set while an `AddItem`/`UpdateItem` is in flight; the bridge answers with this ticket.
    pub ticket: Option<u64>,
    /// Write or Preview.
    pub mode: ComposerMode,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FinalizeForm {
    pub summary: String,
    pub verdict: Option<Verdict>,
    pub error: Option<String>,
    /// A `Publish` is in flight.
    pub busy: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabUi {
    pub section: ReviewSection,
    /// The file shown in Diff; `None`: the first one.
    pub file: Option<String>,
    pub mode: DiffMode,
    pub filter: CommentsFilter,
    pub modal: Option<Modal>,
    pub editor: Option<Editor>,
    /// Diff lines shown (steps of `SHOW_STEP`).
    pub shown: usize,
    pub finalize: FinalizeForm,
    /// Diff threads shown in full instead of as their first line (thread ids).
    pub expanded: BTreeSet<String>,
    /// An `OpenReview` for this tab is in flight.
    pub opening: bool,
    /// The fresh copy is shown and its news has not arrived yet.
    pub news_pending: bool,
    /// Why the last refresh of a tab that already shows a copy failed.
    pub open_error: Option<String>,
    /// The area selected in Audits (its id); `None`: **All** when the audit has findings, else the first area.
    pub audit_area: Option<String>,
    pub revalidation: RevalView,
    /// The draft item the Diff asks a new place for (*Keep and re-anchor*).
    pub reanchor: Option<String>,
    /// The config kind and display name when the tab was opened: they pin the agent until the
    /// review's session says which one it started with.
    pub opened_with: Option<(HarnessKind, String)>,
    /// The configured program when the tab was opened (a custom command's pin), so a session
    /// that belongs to another program does not name the review.
    pub opened_program: Option<String>,
    /// The diagram selected in Diagrams (its key); `None`: the first one that is ready.
    pub diagram: Option<String>,
    /// The version of the drawings shown; `None`: the latest.
    pub diagram_version: Option<u32>,
    /// *Show changes since version n* is on.
    pub diagram_compare: bool,
    /// The box whose modal is open: the version's number, the diagram's key and the node's id.
    pub diagram_node: Option<(u32, String, String)>,
    /// The line of the file shown in Diff that was asked for (*Open in diff* from a diagram
    /// box): its row is lit and scrolled into view. Choosing another file clears it.
    pub focus_line: Option<(Side, u32)>,
    /// Counts the requests for a line, so asking again scrolls again.
    pub focus_seq: u32,
    /// The key of the row whose ⋯ menu is open.
    pub diagram_menu: Option<String>,
    /// The 3D keyword view's state.
    pub keywords: KeywordsUi,
    /// The comments hidden in this pull request, as the daemon keeps them.
    pub hidden: clusia_core::HiddenComments,
    /// `GetHiddenComments` was asked for.
    pub hidden_asked: bool,
    /// The Story step shown as current (its id); `None`: the first.
    pub story_step: Option<String>,
    /// The Story version shown; `None`: the latest.
    pub story_version: Option<u32>,
    /// *Show changes since version n-1* is on.
    pub story_compare: bool,
    /// The function (`FunctionId.0`) the call graph is centred on; `None`: the first changed one.
    pub calls_center: Option<String>,
    /// The selected node's key; the Full view modal reads it.
    pub calls_node: Option<String>,
    /// The levels whose *+N more* was clicked.
    pub calls_expand: Vec<i8>,
    /// The graph's depth; `None`: `diff.calls_depth` of the config.
    pub calls_depth: Option<u8>,
    /// The Calls view's Depth menu is open.
    pub calls_depth_menu: bool,
    /// *Look here first* as the daemon ranked it last.
    pub look: Option<LookFirst>,
    /// The daemon could not rank the changes.
    pub look_failed: bool,
    /// `GetLookFirst` was asked for and nothing since made its answer old.
    pub look_asked: bool,
}

impl Default for TabUi {
    fn default() -> Self {
        Self {
            section: ReviewSection::Diff,
            file: None,
            mode: DiffMode::Unified,
            filter: CommentsFilter::Open,
            modal: None,
            editor: None,
            shown: SHOW_STEP,
            finalize: FinalizeForm::default(),
            expanded: BTreeSet::new(),
            opening: false,
            news_pending: false,
            open_error: None,
            audit_area: None,
            revalidation: RevalView::Auto,
            reanchor: None,
            opened_with: None,
            opened_program: None,
            diagram: None,
            diagram_version: None,
            diagram_compare: false,
            diagram_node: None,
            focus_line: None,
            focus_seq: 0,
            diagram_menu: None,
            keywords: KeywordsUi::default(),
            hidden: clusia_core::HiddenComments::default(),
            hidden_asked: false,
            story_step: None,
            story_version: None,
            story_compare: false,
            calls_center: None,
            calls_node: None,
            calls_expand: Vec::new(),
            calls_depth: None,
            calls_depth_menu: false,
            look: None,
            look_failed: false,
            look_asked: false,
        }
    }
}

/// Which view of the 3D keyword scene is shown: the free perspective one or a flat projection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum View3D {
    #[default]
    Free,
    XY,
    XZ,
    ZY,
}

/// An orbit camera: it looks at `target` from `distance`, at `yaw` around Y and `pitch` above
/// the floor (radians). `Default` is in `keywords::render`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CameraPose {
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
    pub target: [f32; 3],
}

// A pose is never NaN: every write clamps, and a view is built only from finite values.
impl Eq for CameraPose {}

/// What the reviewer chose in the 3D keyword view of a tab.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct KeywordsUi {
    pub view: View3D,
    /// The focused use case (index into the plan's use cases).
    pub use_case: Option<u16>,
    /// The point whose code card is open (index into the scene's points).
    pub card: Option<u32>,
    /// Bit `i` set: family `i` is hidden.
    pub hidden_families: u16,
    /// Bit `i` set: use case `i` is hidden.
    pub hidden_use_cases: u16,
    pub only_changed: bool,
    /// The pose the camera is asked to be at; the view moves there.
    pub camera: CameraPose,
    /// The version and entry the choices above were made on; another one starts them over.
    pub shown: Option<(u32, String)>,
}

/// An open review: the daemon's view (with the patches in `view.diff`) and what changed since
/// the user last looked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ready {
    pub view: ReviewView,
    pub news: Vec<NewsItem>,
    /// `Some(fetched_at)` when this is the cached copy (read-only).
    pub cached_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Phase {
    /// Opening with no cached copy to show; `steps` as the daemon reports them.
    Loading {
        steps: Vec<LoadStep>,
    },
    /// `step`: the step that failed, when the daemon said which.
    Failed {
        step: Option<LoadStepKind>,
        message: String,
    },
    Ready(Box<Ready>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tab {
    pub phase: Phase,
    pub ui: TabUi,
}

impl Tab {
    pub fn loading(mode: DiffMode) -> Self {
        Self {
            phase: Phase::Loading { steps: Vec::new() },
            ui: TabUi {
                mode,
                opening: true,
                ..TabUi::default()
            },
        }
    }

    pub fn ready(&self) -> Option<&Ready> {
        match &self.phase {
            Phase::Ready(r) => Some(r),
            _ => None,
        }
    }

    pub fn ready_mut(&mut self) -> Option<&mut Ready> {
        match &mut self.phase {
            Phase::Ready(r) => Some(r),
            _ => None,
        }
    }
}

#[derive(Resource, Debug, Default)]
pub struct ReviewTabs(pub HashMap<PrRef, Tab>);

impl ReviewTabs {
    /// *Try again*: opens again. A tab that shows a cached copy keeps showing it while the
    /// open runs; any other goes back to loading. Nothing happens while an open is running.
    pub fn retry(&mut self, pr: &PrRef, asks: &mut Asks) {
        let Some(tab) = self.0.get_mut(pr) else {
            return;
        };
        if tab.ui.opening {
            return;
        }
        tab.ui.opening = true;
        tab.ui.news_pending = false;
        tab.ui.open_error = None;
        if !tab.ready().is_some_and(|r| r.cached_at.is_some()) {
            tab.phase = Phase::Loading { steps: Vec::new() };
        }
        asks.send(Ask::OpenReview(pr.clone()));
    }
}

/// Tickets for draft writes, so a late answer never lands on another editor.
#[derive(Resource, Debug, Default)]
pub struct Tickets(u64);

impl Tickets {
    /// The next ticket; the first is 1.
    pub fn issue(&mut self) -> u64 {
        self.0 += 1;
        self.0
    }
}

/// Review outcomes for the screens: toasts, closing tabs, modal errors.
#[derive(Message, Debug, Clone, PartialEq)]
pub enum ReviewEvent {
    Published {
        pr: PrRef,
        result: PublishResult,
    },
    PublishFailed {
        pr: PrRef,
        code: ErrorCode,
        message: String,
    },
    /// Closed or discarded on the daemon.
    Left(PrRef),
}

pub struct ReviewStatePlugin;

impl Plugin for ReviewStatePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ReviewTabs>()
            .init_resource::<Tickets>()
            .init_resource::<crate::screens::review::agent::Chats>()
            .init_resource::<crate::screens::review::checks::Checks>()
            .init_resource::<crate::screens::review::diagrams::Diagrams>()
            .init_resource::<crate::screens::review::revalidation::Revalidations>()
            .init_resource::<crate::screens::review::story::model::Stories>()
            .init_resource::<crate::screens::review::calls::Calls>()
            .init_resource::<crate::screens::review::tests_tab::TestsModels>()
            .init_resource::<crate::screens::review::tests_tab::TestMachine>()
            .add_message::<ReviewEvent>()
            .add_systems(Update, open_new_tabs.after(NavSystems));
    }
}

/// Every review tab in `Nav` without a `Tab` starts loading (and asks `OpenReview`); tabs no
/// longer in `Nav` are forgotten.
pub fn open_new_tabs(
    nav: Res<Nav>,
    model: Res<Model>,
    mut tabs: ResMut<ReviewTabs>,
    mut asks: ResMut<Asks>,
    mut memory: ResMut<crate::tab_memory::TabMemory>,
) {
    if tabs.0.keys().any(|pr| !nav.reviews.contains(pr)) {
        tabs.0.retain(|pr, _| nav.reviews.contains(pr));
    }
    let new: Vec<PrRef> = nav
        .reviews
        .iter()
        .filter(|pr| !tabs.0.contains_key(*pr))
        .cloned()
        .collect();
    let mode = DiffMode::from(model.snapshot.config.appearance.diff_view);
    for pr in new {
        let mut tab = Tab::loading(mode);
        let harness = &model.snapshot.config.harness;
        tab.ui.opened_with = Some((harness.kind, harness.display_name()));
        tab.ui.opened_program = harness.program.clone();
        // A newly opened review starts on *Look here first*; a restored tab comes back in the
        // section it showed.
        tab.ui.section = ReviewSection::Look;
        if let Some(section) = memory.sections.remove(&pr) {
            tab.ui.section = section;
        }
        tabs.0.insert(pr.clone(), tab);
        asks.send(Ask::OpenReview(pr));
    }
}

/// What `apply` did with a tell.
pub(crate) struct Applied {
    /// The tell, when `apply` does not handle it (not about reviews, or a refusal no editor
    /// waits on).
    pub rest: Option<Tell>,
    /// Whether a tab was written; the tabs are marked changed only then, so the screens do not
    /// rebuild for a tell that left them as they were.
    pub changed: bool,
}

/// Applies a review tell to the tabs; outcomes for the screens go to `events`. A review that
/// opens after its tab closed is closed on the daemon through `asks`.
pub(crate) fn apply(
    tabs: &mut ReviewTabs,
    asks: &mut Asks,
    tell: Tell,
    events: &mut Vec<ReviewEvent>,
) -> Applied {
    let mut changed = true;
    match tell {
        Tell::Step(step) => {
            if let Some(Tab {
                phase: Phase::Loading { steps, .. },
                ..
            }) = tabs.0.get_mut(&step.pr)
            {
                match steps.iter_mut().find(|s| s.step == step.step) {
                    Some(s) => *s = step,
                    None => steps.push(step),
                }
            } else {
                changed = false;
            }
        }
        Tell::Opened { pr, view, news } => match tabs.0.get_mut(&pr) {
            Some(tab) => {
                tab.ui.opening = false;
                tab.ui.news_pending = false;
                tab.ui.open_error = None;
                tab.ui.look_asked = false;
                tab.phase = Phase::Ready(Box::new(Ready {
                    view: *view,
                    news,
                    cached_at: None,
                }));
            }
            // The tab closed while it loaded: the daemon's review is left too.
            None => {
                changed = false;
                asks.send(Ask::CloseReview(pr));
            }
        },
        Tell::OpenedAwaitingNews { pr, view } => match tabs.0.get_mut(&pr) {
            Some(tab) => {
                tab.ui.opening = false;
                tab.ui.news_pending = true;
                tab.ui.open_error = None;
                tab.ui.look_asked = false;
                tab.phase = Phase::Ready(Box::new(Ready {
                    view: *view,
                    news: Vec::new(),
                    cached_at: None,
                }));
            }
            None => {
                changed = false;
                asks.send(Ask::CloseReview(pr));
            }
        },
        Tell::News { pr, news } => match tabs.0.get_mut(&pr) {
            Some(tab) if tab.ui.news_pending => {
                tab.ui.news_pending = false;
                if let Phase::Ready(ready) = &mut tab.phase {
                    ready.news = news;
                }
            }
            _ => changed = false,
        },
        Tell::OpenedFromCache {
            pr,
            view,
            fetched_at,
        } => match tabs.0.get_mut(&pr) {
            // A fresh copy is never replaced by an older one.
            Some(tab) if tab.ready().is_some_and(|r| r.cached_at.is_none()) => changed = false,
            Some(tab) => {
                tab.phase = Phase::Ready(Box::new(Ready {
                    view: *view,
                    news: Vec::new(),
                    cached_at: Some(fetched_at),
                }));
            }
            None => {
                changed = false;
                asks.send(Ask::CloseReview(pr));
            }
        },
        Tell::OpenFailed { pr, message, .. } => match tabs.0.get_mut(&pr) {
            Some(tab) => {
                tab.ui.opening = false;
                tab.ui.news_pending = false;
                // A copy opened from the cache stays; it offers *Try again*.
                let failed = match &mut tab.phase {
                    Phase::Loading { steps } => Some(Phase::Failed {
                        step: steps
                            .iter()
                            .find(|s| s.status == StepStatus::Failed)
                            .map(|s| s.step),
                        message,
                    }),
                    Phase::Failed { step, .. } => Some(Phase::Failed {
                        step: *step,
                        message,
                    }),
                    Phase::Ready(_) => {
                        tab.ui.open_error = Some(message);
                        None
                    }
                };
                if let Some(phase) = failed {
                    tab.phase = phase;
                }
            }
            None => changed = false,
        },
        Tell::ReviewFile(review) => match tabs.0.get_mut(&review.pr).and_then(Tab::ready_mut) {
            Some(ready) => ready.view.review = *review,
            None => changed = false,
        },
        Tell::Conversation { pr, conversation } => {
            match tabs.0.get_mut(&pr).and_then(Tab::ready_mut) {
                Some(ready) => ready.view.conversation = Some(conversation),
                None => changed = false,
            }
        }
        Tell::Saved { pr, ticket } => match tabs.0.get_mut(&pr) {
            Some(tab) if tab.ui.editor.as_ref().and_then(|e| e.ticket) == Some(ticket) => {
                tab.ui.editor = None;
            }
            _ => changed = false,
        },
        Tell::Refused {
            pr,
            ticket,
            message,
        } => match tabs.0.get_mut(&pr).and_then(|t| t.ui.editor.as_mut()) {
            Some(editor) if editor.ticket == Some(ticket) => {
                editor.error = Some(message);
                editor.ticket = None;
            }
            // No editor waits on it (a resolve, an item edited in Finalize): a warning toast.
            _ => {
                return Applied {
                    rest: Some(Tell::Refused {
                        pr,
                        ticket,
                        message,
                    }),
                    changed: false,
                };
            }
        },
        Tell::Published { pr, result } => {
            changed = not_busy(tabs, &pr);
            events.push(ReviewEvent::Published { pr, result });
        }
        Tell::PublishFailed { pr, code, message } => {
            changed = not_busy(tabs, &pr);
            events.push(ReviewEvent::PublishFailed { pr, code, message });
        }
        Tell::Left(pr) => {
            changed = not_busy(tabs, &pr);
            events.push(ReviewEvent::Left(pr));
        }
        // A write in flight on the dropped connection never gets its answer: its editor takes
        // submits again (and counts as unsent) instead of waiting forever. `pump` shows the loss.
        Tell::Lost(reason) => {
            changed = false;
            for editor in tabs.0.values_mut().filter_map(|t| t.ui.editor.as_mut()) {
                if editor.ticket.take().is_some() {
                    editor.error = Some(LOST_WHILE_SAVING.into());
                    changed = true;
                }
            }
            return Applied {
                rest: Some(Tell::Lost(reason)),
                changed,
            };
        }
        other => {
            return Applied {
                rest: Some(other),
                changed: false,
            };
        }
    }
    Applied {
        rest: None,
        changed,
    }
}

/// Whether the tab was busy, and so changed.
fn not_busy(tabs: &mut ReviewTabs, pr: &PrRef) -> bool {
    let Some(tab) = tabs.0.get_mut(pr) else {
        return false;
    };
    let was = tab.ui.finalize.busy;
    tab.ui.finalize.busy = false;
    was
}

#[cfg(test)]
mod tests {
    use bevy::ecs::message::Messages;
    use clusia_core::config::DiffView;
    use clusia_core::{DraftKind, ReviewState};
    use clusia_protocol::WindowTarget;

    use super::*;
    use crate::bridge::{self, AgentTell, ChecksTell, Toasts};
    use crate::fixture;
    use crate::testing::{self, NOW};

    fn pr() -> PrRef {
        fixture::demo_pr()
    }

    fn step(kind: LoadStepKind, status: StepStatus) -> Tell {
        Tell::Step(LoadStep {
            pr: pr(),
            step: kind,
            status,
            message: None,
        })
    }

    fn view() -> Box<ReviewView> {
        Box::new(fixture::demo_review(NOW).0)
    }

    /// An app with the demo tab open and loading.
    fn loading_app() -> App {
        let mut app = testing::app(fixture::demo(NOW));
        app.world_mut()
            .resource_mut::<Nav>()
            .go(&WindowTarget::Review { pr: pr() });
        app.update();
        app
    }

    fn events(app: &mut App) -> Vec<ReviewEvent> {
        app.world_mut()
            .resource_mut::<Messages<ReviewEvent>>()
            .drain()
            .collect()
    }

    #[test]
    fn a_new_tab_remembers_the_agent_it_was_opened_with() {
        let mut app = testing::app(fixture::demo(NOW));
        testing::set_config_locally(&mut app, "harness.kind", "codex");
        app.world_mut()
            .resource_mut::<Nav>()
            .go(&WindowTarget::Review { pr: pr() });
        testing::settle(&mut app);
        let tab = testing::tab(&app, &pr());
        assert_eq!(
            tab.ui.opened_with,
            Some((clusia_core::config::HarnessKind::Codex, "Codex".to_string()))
        );
        // A later switch leaves the open tab's agent alone.
        testing::set_config_locally(&mut app, "harness.kind", "claude-code");
        testing::settle(&mut app);
        let tab = testing::tab(&app, &pr());
        assert_eq!(
            tab.ui.opened_with,
            Some((clusia_core::config::HarnessKind::Codex, "Codex".to_string()))
        );
        assert_eq!(
            crate::agent_name::of_tab(&app.world().resource::<Model>().snapshot, &tab),
            "Codex"
        );
    }

    #[test]
    fn a_new_tab_remembers_a_custom_commands_name() {
        let mut app = testing::app(fixture::demo(NOW));
        testing::set_config_locally(&mut app, "harness.kind", "custom");
        testing::set_config_locally(&mut app, "harness.custom_name", "Echo");
        testing::set_config_locally(&mut app, "harness.program", "/usr/local/bin/echo-harness");
        app.world_mut()
            .resource_mut::<Nav>()
            .go(&WindowTarget::Review { pr: pr() });
        testing::settle(&mut app);
        let tab = testing::tab(&app, &pr());
        assert_eq!(
            tab.ui.opened_with,
            Some((clusia_core::config::HarnessKind::Custom, "Echo".to_string()))
        );
        testing::set_config_locally(&mut app, "harness.custom_name", "Other");
        testing::settle(&mut app);
        assert_eq!(
            crate::agent_name::of_tab(
                &app.world().resource::<Model>().snapshot,
                &testing::tab(&app, &pr())
            ),
            "Echo"
        );
    }

    #[test]
    fn every_stored_view_has_its_own_mode() {
        for (view, mode) in [
            (DiffView::Unified, DiffMode::Unified),
            (DiffView::Split, DiffMode::Split),
            (DiffView::Story, DiffMode::Story),
            (DiffView::Calls, DiffMode::Calls),
        ] {
            assert_eq!(DiffMode::from(view), mode);
        }
    }

    #[test]
    fn a_new_tab_opens_in_the_story_or_calls_view_the_config_stores() {
        for (stored, want) in [
            (DiffView::Story, DiffMode::Story),
            (DiffView::Calls, DiffMode::Calls),
        ] {
            let mut app = testing::app(fixture::demo(NOW));
            app.world_mut()
                .resource_mut::<Model>()
                .snapshot
                .config
                .appearance
                .diff_view = stored;
            app.world_mut()
                .resource_mut::<Nav>()
                .go(&WindowTarget::Review { pr: pr() });
            app.update();
            assert_eq!(testing::tab(&app, &pr()).ui.mode, want);
        }
    }

    #[test]
    fn the_story_and_calls_state_starts_empty() {
        let ui = TabUi::default();
        assert_eq!(
            (ui.story_step, ui.story_version, ui.story_compare),
            (None, None, false)
        );
        assert_eq!(
            (
                ui.calls_center,
                ui.calls_node,
                ui.calls_expand,
                ui.calls_depth
            ),
            (None, None, Vec::new(), None)
        );
    }

    #[test]
    fn tabs_open_with_the_nav_and_go_with_it() {
        let mut app = testing::app(fixture::demo(NOW));
        app.world_mut()
            .resource_mut::<Model>()
            .snapshot
            .config
            .appearance
            .diff_view = DiffView::Split;
        app.world_mut()
            .resource_mut::<Nav>()
            .go(&WindowTarget::Review { pr: pr() });
        app.update();
        let tab = testing::tab(&app, &pr());
        assert_eq!(tab.phase, Phase::Loading { steps: vec![] });
        assert_eq!(
            tab.ui.mode,
            DiffMode::Split,
            "seeded from appearance.diff_view"
        );
        assert_eq!(
            tab.ui.section,
            ReviewSection::Look,
            "a new review opens on Look first"
        );
        assert_eq!(tab.ui.shown, SHOW_STEP);
        assert_eq!(testing::recorded(&mut app), [Ask::OpenReview(pr())]);
        app.update();
        assert!(testing::recorded(&mut app).is_empty(), "asked once");
        app.world_mut().resource_mut::<Nav>().close_review(&pr());
        app.update();
        assert!(app.world().resource::<ReviewTabs>().0.is_empty());
    }

    #[test]
    fn steps_then_opened() {
        let mut app = loading_app();
        testing::tell(&mut app, step(LoadStepKind::Repo, StepStatus::Running));
        testing::tell(&mut app, step(LoadStepKind::Repo, StepStatus::Done));
        testing::tell(&mut app, step(LoadStepKind::Branch, StepStatus::Running));
        let Phase::Loading { steps, .. } = testing::tab(&app, &pr()).phase else {
            panic!("still loading");
        };
        let seen: Vec<(LoadStepKind, StepStatus)> =
            steps.iter().map(|s| (s.step, s.status)).collect();
        assert_eq!(
            seen,
            [
                (LoadStepKind::Repo, StepStatus::Done),
                (LoadStepKind::Branch, StepStatus::Running)
            ],
            "a later status replaces the step's earlier one"
        );
        let (fresh, news) = fixture::demo_review(NOW);
        // Only `pump` (PreUpdate): the screen opens What's new later in the frame.
        let _ = app
            .world()
            .resource::<bridge::Outbox>()
            .0
            .send(Tell::Opened {
                pr: pr(),
                view: Box::new(fresh.clone()),
                news: news.clone(),
            });
        app.world_mut().run_schedule(PreUpdate);
        let tab = testing::tab(&app, &pr());
        assert_eq!(
            tab.phase,
            Phase::Ready(Box::new(Ready {
                view: fresh,
                news,
                cached_at: None
            }))
        );
        assert_eq!(tab.ui.modal, None, "What's new is the screen's call");
    }

    #[test]
    fn failure_names_the_step() {
        let mut app = loading_app();
        testing::tell(&mut app, step(LoadStepKind::Repo, StepStatus::Done));
        testing::tell(&mut app, step(LoadStepKind::Branch, StepStatus::Failed));
        testing::tell(
            &mut app,
            Tell::OpenFailed {
                pr: pr(),
                message: "fatal: couldn't find remote ref".into(),
                cache: false,
            },
        );
        let Phase::Failed { step, message } = testing::tab(&app, &pr()).phase else {
            panic!("failed");
        };
        assert_eq!(step, Some(LoadStepKind::Branch));
        assert_eq!(message, "fatal: couldn't find remote ref");
    }

    fn retry(app: &mut App) {
        app.world_mut()
            .resource_scope(|world, mut tabs: Mut<ReviewTabs>| {
                tabs.retry(&pr(), &mut world.resource_mut::<Asks>());
            });
    }

    #[test]
    fn a_cached_review_opens_ready_without_loading() {
        let mut app = loading_app();
        testing::recorded(&mut app);
        testing::tell(
            &mut app,
            Tell::OpenedFromCache {
                pr: pr(),
                view: view(),
                fetched_at: NOW - 7200,
            },
        );
        assert_eq!(
            testing::ready(&app, &pr()).cached_at,
            Some(NOW - 7200),
            "Ready from the cache before Opened arrives"
        );
        assert!(testing::tab(&app, &pr()).ui.opening, "the refresh runs");
    }

    #[test]
    fn opened_replaces_the_cached_copy() {
        let mut app = loading_app();
        testing::tell(
            &mut app,
            Tell::OpenedFromCache {
                pr: pr(),
                view: view(),
                fetched_at: NOW - 7200,
            },
        );
        app.world_mut()
            .resource_mut::<ReviewTabs>()
            .0
            .get_mut(&pr())
            .unwrap()
            .ui
            .section = ReviewSection::Comments;
        let (fresh, news) = fixture::demo_review(NOW);
        testing::tell(
            &mut app,
            Tell::Opened {
                pr: pr(),
                view: Box::new(fresh.clone()),
                news,
            },
        );
        let tab = testing::tab(&app, &pr());
        assert_eq!(tab.ready().map(|r| r.cached_at), Some(None));
        assert_eq!(tab.ready().map(|r| &r.view), Some(&fresh));
        assert!(!tab.ui.opening);
        assert_eq!(
            tab.ui.section,
            ReviewSection::Comments,
            "the user's place stays"
        );
    }

    #[test]
    fn open_failed_keeps_the_cached_tab() {
        let mut app = loading_app();
        testing::recorded(&mut app);
        testing::tell(
            &mut app,
            Tell::OpenedFromCache {
                pr: pr(),
                view: view(),
                fetched_at: NOW - 7200,
            },
        );
        testing::tell(
            &mut app,
            Tell::OpenFailed {
                pr: pr(),
                message: "offline".into(),
                cache: true,
            },
        );
        let tab = testing::tab(&app, &pr());
        assert_eq!(tab.ready().and_then(|r| r.cached_at), Some(NOW - 7200));
        assert!(!tab.ui.opening);
        assert_eq!(tab.ui.open_error.as_deref(), Some("offline"));
        retry(&mut app);
        let tab = testing::tab(&app, &pr());
        assert!(
            tab.ready().is_some(),
            "try again never drops back to Loading"
        );
        assert!(tab.ui.opening);
        assert_eq!(tab.ui.open_error, None);
        assert_eq!(opens(&mut app), [Ask::OpenReview(pr())]);
    }

    /// The asks recorded since the last call, without the reads of the hidden comments and of
    /// Look first that a cached tab makes once the connection is live.
    fn opens(app: &mut App) -> Vec<Ask> {
        let mut asks = testing::recorded(app);
        asks.retain(|a| !matches!(a, Ask::GetHiddenComments(_) | Ask::GetLookFirst(_)));
        asks
    }

    #[test]
    fn no_second_open_while_one_runs() {
        let mut app = loading_app();
        testing::recorded(&mut app);
        testing::tell(
            &mut app,
            Tell::OpenedFromCache {
                pr: pr(),
                view: view(),
                fetched_at: NOW - 7200,
            },
        );
        retry(&mut app);
        assert!(opens(&mut app).is_empty());
    }

    #[test]
    fn retry_from_a_failed_open_loads_again() {
        let mut app = loading_app();
        testing::recorded(&mut app);
        testing::tell(
            &mut app,
            Tell::OpenFailed {
                pr: pr(),
                message: "offline".into(),
                cache: false,
            },
        );
        retry(&mut app);
        assert!(matches!(
            testing::tab(&app, &pr()).phase,
            Phase::Loading { .. }
        ));
        assert_eq!(testing::recorded(&mut app), [Ask::OpenReview(pr())]);
    }

    #[test]
    fn editor_outcomes_follow_their_ticket() {
        let mut app = testing::demo_review_app();
        let editor = Editor {
            target: EditTarget::General,
            text: "Nice cleanup".into(),
            error: None,
            ticket: Some(7),
            mode: ComposerMode::Write,
        };
        let set = |app: &mut App, editor: &Editor| {
            app.world_mut()
                .resource_mut::<ReviewTabs>()
                .0
                .get_mut(&pr())
                .unwrap()
                .ui
                .editor = Some(editor.clone());
        };
        set(&mut app, &editor);
        testing::tell(
            &mut app,
            Tell::Saved {
                pr: pr(),
                ticket: 6,
            },
        );
        assert_eq!(
            testing::tab(&app, &pr()).ui.editor.as_ref(),
            Some(&editor),
            "another ticket"
        );
        testing::tell(
            &mut app,
            Tell::Refused {
                pr: pr(),
                ticket: 7,
                message: "the comment is empty".into(),
            },
        );
        let after = testing::tab(&app, &pr()).ui.editor.unwrap();
        assert_eq!(after.text, "Nice cleanup", "the text is kept");
        assert_eq!(after.error.as_deref(), Some("the comment is empty"));
        assert_eq!(after.ticket, None);
        assert!(app.world().resource::<Toasts>().0.is_empty());
        set(
            &mut app,
            &Editor {
                ticket: Some(8),
                ..editor
            },
        );
        testing::tell(
            &mut app,
            Tell::Saved {
                pr: pr(),
                ticket: 8,
            },
        );
        assert_eq!(testing::tab(&app, &pr()).ui.editor, None);
        testing::tell(
            &mut app,
            Tell::Refused {
                pr: pr(),
                ticket: 9,
                message: "this thread is already marked to resolve".into(),
            },
        );
        let toasts = &app.world().resource::<Toasts>().0;
        assert_eq!(toasts.len(), 1, "no editor waits on it: a toast");
        assert!(toasts[0].warning);
        assert_eq!(toasts[0].text, "this thread is already marked to resolve");
    }

    #[test]
    fn outcomes_become_review_events() {
        let mut app = testing::demo_review_app();
        let busy = |app: &mut App| {
            app.world_mut()
                .resource_mut::<ReviewTabs>()
                .0
                .get_mut(&pr())
                .unwrap()
                .ui
                .finalize
                .busy = true;
        };
        busy(&mut app);
        testing::tell(
            &mut app,
            Tell::PublishFailed {
                pr: pr(),
                code: ErrorCode::Conflict,
                message: "the pull request moved".into(),
            },
        );
        assert_eq!(
            events(&mut app),
            [ReviewEvent::PublishFailed {
                pr: pr(),
                code: ErrorCode::Conflict,
                message: "the pull request moved".into()
            }]
        );
        assert!(!testing::tab(&app, &pr()).ui.finalize.busy);
        let result = PublishResult {
            url: Some("https://github.com/rzorzal/clusia/pull/123#pullrequestreview-1".into()),
            closed: false,
            unresolved: vec!["PRRT_demo_refresh_41".into()],
            close_error: None,
        };
        testing::tell(
            &mut app,
            Tell::Published {
                pr: pr(),
                result: result.clone(),
            },
        );
        assert_eq!(
            events(&mut app),
            [ReviewEvent::Published { pr: pr(), result }]
        );
        // Finalize closes the published tab.
        assert!(!app.world().resource::<ReviewTabs>().0.contains_key(&pr()));
        testing::tell(&mut app, Tell::Left(pr()));
        assert_eq!(events(&mut app), [ReviewEvent::Left(pr())]);
    }

    #[test]
    fn review_file_and_conversation_refresh_the_ready_view() {
        let mut app = testing::demo_review_app();
        let mut review = testing::ready(&app, &pr()).view.review;
        review.state = ReviewState::Saved;
        review.draft.items.pop();
        testing::tell(&mut app, Tell::ReviewFile(Box::new(review.clone())));
        assert_eq!(testing::ready(&app, &pr()).view.review, review);
        let conversation = clusia_core::PrConversation::default();
        testing::tell(
            &mut app,
            Tell::Conversation {
                pr: pr(),
                conversation: conversation.clone(),
            },
        );
        assert_eq!(
            testing::ready(&app, &pr()).view.conversation,
            Some(conversation)
        );
    }

    #[test]
    fn a_late_open_for_a_closed_tab_leaves_the_review() {
        let mut app = loading_app();
        app.world_mut().resource_mut::<Nav>().close_review(&pr());
        app.update();
        testing::recorded(&mut app);
        testing::tell(
            &mut app,
            Tell::Opened {
                pr: pr(),
                view: view(),
                news: Vec::new(),
            },
        );
        assert!(
            app.world().resource::<ReviewTabs>().0.is_empty(),
            "the closed tab does not come back"
        );
        assert_eq!(
            testing::recorded(&mut app),
            [Ask::CloseReview(pr())],
            "the daemon's review is closed too"
        );
        testing::tell(
            &mut app,
            Tell::OpenedFromCache {
                pr: pr(),
                view: view(),
                fetched_at: NOW - 3600,
            },
        );
        assert!(app.world().resource::<ReviewTabs>().0.is_empty());
        assert_eq!(testing::recorded(&mut app), [Ask::CloseReview(pr())]);
    }

    #[test]
    fn tickets_count_from_one() {
        let mut tickets = Tickets::default();
        assert_eq!((tickets.issue(), tickets.issue()), (1, 2));
    }

    #[test]
    fn demo_answers_play_the_daemon() {
        let mut app = testing::app(fixture::demo(NOW));
        app.add_systems(Update, bridge::demo_answers);
        app.world_mut()
            .resource_mut::<Nav>()
            .go(&WindowTarget::Review { pr: pr() });
        testing::settle(&mut app);
        let ready = testing::ready(&app, &pr());
        assert_eq!(ready.view, fixture::demo_review(NOW).0);
        assert_eq!(ready.news.len(), 5);
        let send = |app: &mut App, ask: Ask| {
            app.world_mut().resource_mut::<Asks>().send(ask);
            testing::settle(app);
        };
        app.world_mut()
            .resource_mut::<ReviewTabs>()
            .0
            .get_mut(&pr())
            .unwrap()
            .ui
            .editor = Some(Editor {
            target: EditTarget::General,
            text: "Ship it after the lock fix.".into(),
            error: None,
            ticket: Some(1),
            mode: ComposerMode::Write,
        });
        send(
            &mut app,
            Ask::AddItem {
                pr: pr(),
                kind: DraftKind::General,
                anchor: None,
                thread: None,
                body: "Ship it after the lock fix.".into(),
                ticket: 1,
            },
        );
        let ready = testing::ready(&app, &pr());
        assert_eq!(ready.view.review.draft.items.len(), 4);
        assert_eq!(testing::tab(&app, &pr()).ui.editor, None, "saved");
        app.world_mut()
            .resource_mut::<ReviewTabs>()
            .0
            .get_mut(&pr())
            .unwrap()
            .ui
            .editor = Some(Editor {
            target: EditTarget::General,
            text: "   ".into(),
            error: None,
            ticket: Some(2),
            mode: ComposerMode::Write,
        });
        send(
            &mut app,
            Ask::AddItem {
                pr: pr(),
                kind: DraftKind::General,
                anchor: None,
                thread: None,
                body: "   ".into(),
                ticket: 2,
            },
        );
        let editor = testing::tab(&app, &pr()).ui.editor.unwrap();
        assert_eq!(editor.error.as_deref(), Some("the comment is empty"));
        send(
            &mut app,
            Ask::RemoveItem {
                pr: pr(),
                id: "i1".into(),
            },
        );
        assert_eq!(testing::ready(&app, &pr()).view.review.draft.items.len(), 3);
        send(
            &mut app,
            Ask::Publish {
                pr: pr(),
                verdict: Verdict::Comment,
                summary: String::new(),
            },
        );
        let published: Vec<ReviewEvent> = events(&mut app);
        assert!(matches!(
            published.as_slice(),
            [ReviewEvent::Published { result, .. }] if !result.closed
        ));
        let other: PrRef = "rzorzal/clusia#98".parse().unwrap();
        app.world_mut()
            .resource_mut::<Nav>()
            .go(&WindowTarget::Review { pr: other.clone() });
        testing::settle(&mut app);
        assert!(matches!(
            testing::tab(&app, &other).phase,
            Phase::Failed {
                step: Some(LoadStepKind::Repo),
                ..
            }
        ));
    }

    #[test]
    fn line_places_cover_line_comments_and_suggestion_edits() {
        let line = EditTarget::Line {
            path: "a.rs".into(),
            side: Side::Left,
            start: Some(3),
            line: 5,
        };
        assert_eq!(line.line_place(), Some(("a.rs", Side::Left, Some(3), 5)));
        let suggestion = EditTarget::Suggestion {
            id: "sug-0123456789ab".into(),
            path: "b.rs".into(),
            start: None,
            line: 9,
        };
        assert_eq!(
            suggestion.line_place(),
            Some(("b.rs", Side::Right, None, 9))
        );
        assert_eq!(EditTarget::General.line_place(), None);
        assert_eq!(EditTarget::Item("i1".into()).line_place(), None);
    }

    #[test]
    fn a_new_tab_holds_the_default_keyword_view() {
        let ui = TabUi::default().keywords;
        assert_eq!(
            (
                ui.view,
                ui.use_case,
                ui.card,
                ui.hidden_families,
                ui.hidden_use_cases,
                ui.only_changed
            ),
            (View3D::Free, None, None, 0, 0, false)
        );
        let eye = ui.camera.eye();
        assert!(
            eye.distance(bevy::math::Vec3::new(3.4, 2.3, 3.6) * 1.4) < 1e-4,
            "{eye}"
        );
    }

    #[derive(Resource, Default)]
    struct TabsChanged(u32);

    fn count_tab_changes(tabs: Res<ReviewTabs>, mut seen: ResMut<TabsChanged>) {
        if tabs.is_changed() {
            seen.0 += 1;
        }
    }

    /// The demo review ready, with a probe that counts the frames `ReviewTabs` counts as changed.
    fn watched_app() -> App {
        let mut app = testing::demo_review_app();
        app.init_resource::<TabsChanged>()
            .add_systems(PostUpdate, count_tab_changes);
        app.update();
        app.update();
        app.world_mut().resource_mut::<TabsChanged>().0 = 0;
        app
    }

    fn edit(app: &mut App, target: EditTarget, ticket: Option<u64>) {
        edit_in_frame(app, target, ticket);
        app.update();
        app.world_mut().resource_mut::<TabsChanged>().0 = 0;
    }

    /// Opens the editor without running a frame, so the tell below meets it first.
    fn edit_in_frame(app: &mut App, target: EditTarget, ticket: Option<u64>) {
        app.world_mut()
            .resource_mut::<ReviewTabs>()
            .0
            .get_mut(&pr())
            .unwrap()
            .ui
            .editor = Some(Editor {
            target,
            text: "draft".into(),
            error: None,
            ticket,
            mode: ComposerMode::Write,
        });
    }

    /// How many frames counted the tabs as changed after `tell` arrived.
    fn tab_changes(app: &mut App, tell: Tell) -> u32 {
        testing::tell(app, tell);
        let n = app.world().resource::<TabsChanged>().0;
        app.world_mut().resource_mut::<TabsChanged>().0 = 0;
        n
    }

    fn agent(tell: AgentTell) -> Tell {
        Tell::Agent(tell)
    }

    #[test]
    fn tells_that_leave_the_tabs_alone_do_not_mark_them_changed() {
        let mut app = watched_app();
        let quiet = [
            Tell::Notice {
                text: "Saved".into(),
                warning: false,
            },
            Tell::Media {
                url: "https://example.com/a.png".into(),
                file: Err(bridge::MediaError::refused("gone")),
            },
            agent(AgentTell::Chunk {
                pr: pr(),
                turn: 1,
                text: "Looking".into(),
            }),
            agent(AgentTell::Handled {
                pr: pr(),
                id: "sug-0123456789ab".into(),
                accepted: true,
            }),
            Tell::Checks(ChecksTell::Settled {
                pr: pr(),
                id: "f1".into(),
                accepted: true,
            }),
            // A step for a tab that is already ready, and one for a tab that does not exist.
            step(LoadStepKind::Repo, StepStatus::Done),
        ];
        for tell in quiet {
            let label = format!("{tell:?}");
            assert_eq!(tab_changes(&mut app, tell), 0, "{label}");
        }
        assert_eq!(
            tab_changes(&mut app, Tell::Snapshot(Box::new(fixture::demo(NOW)))),
            0
        );
        testing::settle(&mut app);
        assert_eq!(app.world().resource::<TabsChanged>().0, 0, "idle frames");
    }

    #[test]
    fn tells_that_change_a_tab_mark_the_tabs_changed() {
        let mut app = watched_app();
        let (view, _) = fixture::demo_review(NOW);
        let conversation = view.conversation.clone().expect("the demo has one");
        let changing = [
            Tell::ReviewFile(Box::new(view.review.clone())),
            Tell::Conversation {
                pr: pr(),
                conversation,
            },
            Tell::Opened {
                pr: pr(),
                view: Box::new(view.clone()),
                news: Vec::new(),
            },
            Tell::Hidden {
                pr: pr(),
                set: clusia_core::HiddenComments::default(),
            },
            Tell::OpenFailed {
                pr: pr(),
                message: "offline".into(),
                cache: false,
            },
        ];
        for tell in changing {
            let label = format!("{tell:?}");
            assert!(tab_changes(&mut app, tell) >= 1, "{label}");
        }
    }

    #[test]
    fn a_loading_step_marks_the_tabs_changed() {
        let mut app = loading_app();
        app.init_resource::<TabsChanged>()
            .add_systems(PostUpdate, count_tab_changes);
        app.update();
        app.world_mut().resource_mut::<TabsChanged>().0 = 0;
        assert!(tab_changes(&mut app, step(LoadStepKind::Repo, StepStatus::Running)) >= 1);
    }

    #[test]
    fn a_saved_draft_write_closes_its_editor_and_marks_the_tabs_changed() {
        let mut app = watched_app();
        edit(&mut app, EditTarget::General, Some(7));
        let other = Tell::Saved {
            pr: pr(),
            ticket: 8,
        };
        assert_eq!(tab_changes(&mut app, other), 0, "another editor's ticket");
        let saved = Tell::Saved {
            pr: pr(),
            ticket: 7,
        };
        assert!(tab_changes(&mut app, saved) >= 1);
        assert!(testing::tab(&app, &pr()).ui.editor.is_none());
    }

    #[test]
    fn a_refused_draft_write_marks_the_tabs_changed_only_for_its_editor() {
        let mut app = watched_app();
        edit(&mut app, EditTarget::General, Some(7));
        let elsewhere = Tell::Refused {
            pr: pr(),
            ticket: 8,
            message: "no".into(),
        };
        assert_eq!(tab_changes(&mut app, elsewhere), 0);
        let own = Tell::Refused {
            pr: pr(),
            ticket: 7,
            message: "no".into(),
        };
        assert!(tab_changes(&mut app, own) >= 1);
    }

    #[test]
    fn a_connection_lost_marks_the_tabs_changed_when_an_editor_was_saving() {
        let mut app = watched_app();
        edit(&mut app, EditTarget::General, None);
        assert_eq!(
            tab_changes(&mut app, Tell::Lost("gone".into())),
            1,
            "hidden_asked reset"
        );
        edit(&mut app, EditTarget::General, Some(3));
        assert!(tab_changes(&mut app, Tell::Lost("gone".into())) >= 1);
        assert_eq!(
            testing::tab(&app, &pr())
                .ui
                .editor
                .unwrap()
                .error
                .as_deref(),
            Some(LOST_WHILE_SAVING)
        );
    }

    #[test]
    fn a_handled_suggestion_closes_its_editor_and_marks_the_tabs_changed() {
        let mut app = watched_app();
        let target = EditTarget::Suggestion {
            id: "sug-0123456789ab".into(),
            path: "src/lib.rs".into(),
            start: None,
            line: 3,
        };
        edit(&mut app, target, None);
        let handled = |id: &str| {
            agent(AgentTell::Handled {
                pr: pr(),
                id: id.into(),
                accepted: false,
            })
        };
        assert_eq!(tab_changes(&mut app, handled("sug-other")), 0);
        assert!(tab_changes(&mut app, handled("sug-0123456789ab")) >= 1);
        assert!(testing::tab(&app, &pr()).ui.editor.is_none());
    }

    #[test]
    fn a_settled_finding_closes_its_editor_and_marks_the_tabs_changed() {
        let mut app = watched_app();
        edit_in_frame(&mut app, EditTarget::Finding("f1".into()), None);
        let settled = |id: &str| {
            Tell::Checks(ChecksTell::Settled {
                pr: pr(),
                id: id.into(),
                accepted: true,
            })
        };
        // No check model holds `f1`, so the editor is orphaned: it closes, with a warning.
        assert!(tab_changes(&mut app, settled("f2")) >= 1);
        assert!(testing::tab(&app, &pr()).ui.editor.is_none());
        edit_in_frame(&mut app, EditTarget::Finding("f1".into()), None);
        assert!(tab_changes(&mut app, settled("f1")) >= 1);
        assert!(testing::tab(&app, &pr()).ui.editor.is_none());
    }

    fn ready_tabs(busy: bool) -> ReviewTabs {
        let mut tab = Tab::loading(DiffMode::Unified);
        tab.phase = Phase::Ready(Box::new(Ready {
            view: fixture::demo_review(NOW).0,
            news: Vec::new(),
            cached_at: None,
        }));
        tab.ui.finalize.busy = busy;
        let mut tabs = ReviewTabs::default();
        tabs.0.insert(pr(), tab);
        tabs
    }

    fn applied(tabs: &mut ReviewTabs, tell: Tell) -> bool {
        apply(tabs, &mut Asks::default(), tell, &mut Vec::new()).changed
    }

    #[test]
    fn a_publish_outcome_or_a_leave_changes_the_tabs_only_when_the_tab_was_busy() {
        let result = || PublishResult {
            url: None,
            closed: false,
            unresolved: Vec::new(),
            close_error: None,
        };
        let tells = || {
            [
                Tell::Published {
                    pr: pr(),
                    result: result(),
                },
                Tell::PublishFailed {
                    pr: pr(),
                    code: ErrorCode::Internal,
                    message: "no".into(),
                },
                Tell::Left(pr()),
            ]
        };
        for (busy_tell, quiet_tell) in tells().into_iter().zip(tells()) {
            let label = format!("{busy_tell:?}");
            let mut busy = ready_tabs(true);
            assert!(applied(&mut busy, busy_tell), "{label}");
            assert!(!busy.0[&pr()].ui.finalize.busy, "{label}");
            let mut idle = ready_tabs(false);
            assert!(!applied(&mut idle, quiet_tell), "{label} when not busy");
            let mut missing = ReviewTabs::default();
            assert!(!applied(&mut missing, tells().into_iter().next().unwrap()));
        }
    }

    #[test]
    fn a_publish_outcome_marks_the_tabs_changed_through_pump_while_busy() {
        let mut app = watched_app();
        let set_busy = |app: &mut App| {
            app.world_mut()
                .resource_mut::<ReviewTabs>()
                .0
                .get_mut(&pr())
                .unwrap()
                .ui
                .finalize
                .busy = true;
            app.update();
            app.world_mut().resource_mut::<TabsChanged>().0 = 0;
        };
        set_busy(&mut app);
        let failed = Tell::PublishFailed {
            pr: pr(),
            code: ErrorCode::Internal,
            message: "no".into(),
        };
        assert!(tab_changes(&mut app, failed) >= 1);
        set_busy(&mut app);
        let published = Tell::Published {
            pr: pr(),
            result: PublishResult {
                url: None,
                closed: false,
                unresolved: Vec::new(),
                close_error: None,
            },
        };
        assert!(tab_changes(&mut app, published) >= 1);
    }

    #[test]
    fn a_cached_copy_changes_the_tabs_unless_a_fresh_copy_is_there() {
        let cached = || Tell::OpenedFromCache {
            pr: pr(),
            view: view(),
            fetched_at: NOW,
        };
        let mut tab = Tab::loading(DiffMode::Unified);
        tab.phase = Phase::Loading { steps: Vec::new() };
        let mut loading = ReviewTabs::default();
        loading.0.insert(pr(), tab);
        assert!(applied(&mut loading, cached()), "over a loading tab");
        assert!(applied(&mut loading, cached()), "over an older cached copy");
        let mut fresh = ready_tabs(false);
        assert!(!applied(&mut fresh, cached()), "a fresh copy stays");
        let mut missing = ReviewTabs::default();
        assert!(!applied(&mut missing, cached()), "no tab");
    }

    fn round_app(state: clusia_core::revalidation::RoundState) -> App {
        let mut app = testing::app(fixture::demo(NOW));
        testing::open_round(&mut app, state);
        app.init_resource::<TabsChanged>()
            .add_systems(PostUpdate, count_tab_changes);
        testing::settle(&mut app);
        app.world_mut().resource_mut::<TabsChanged>().0 = 0;
        app
    }

    fn a_round(app: &mut App, state: clusia_core::revalidation::RoundState) -> Tell {
        let mut review = testing::ready(app, &pr()).view.review;
        Tell::Revalidation(bridge::RevalidationTell::Round {
            pr: pr(),
            round: Some(testing::demo_round(&mut review, state)),
        })
    }

    #[test]
    fn a_round_that_comes_back_changes_the_tabs_and_one_that_does_not_leaves_them() {
        use clusia_core::revalidation::RoundState;
        let mut app = round_app(RoundState::Done);
        let again = a_round(&mut app, RoundState::Done);
        assert_eq!(tab_changes(&mut app, again), 0, "the same state again");
        let waiting = a_round(&mut app, RoundState::Waiting);
        assert!(
            tab_changes(&mut app, waiting) >= 1,
            "a new round shows its screen"
        );
        assert_eq!(testing::tab(&app, &pr()).ui.revalidation, RevalView::Auto);
    }

    #[test]
    fn a_settled_reanchor_changes_the_tabs_only_for_the_item_that_waited() {
        use clusia_core::revalidation::RoundState;
        let mut app = round_app(RoundState::Done);
        let settled = |item: &str| {
            Tell::Revalidation(bridge::RevalidationTell::Settled {
                pr: pr(),
                item: Some(item.into()),
            })
        };
        assert_eq!(
            tab_changes(&mut app, settled("i2")),
            0,
            "nothing waited on it"
        );
        app.world_mut()
            .resource_mut::<crate::screens::review::revalidation::Revalidations>()
            .0
            .entry(pr())
            .or_default()
            .reanchor
            .insert("i2".into());
        assert!(tab_changes(&mut app, settled("i2")) >= 1);
        assert_eq!(testing::tab(&app, &pr()).ui.reanchor.as_deref(), Some("i2"));
    }

    #[test]
    fn a_reanchored_item_changes_the_tabs_only_for_the_item_being_placed() {
        use clusia_core::revalidation::RoundState;
        let mut app = round_app(RoundState::Done);
        let reanchored = |item: &str| {
            Tell::Revalidation(bridge::RevalidationTell::Reanchored {
                pr: pr(),
                item: item.into(),
            })
        };
        assert_eq!(
            tab_changes(&mut app, reanchored("i2")),
            0,
            "none is being placed"
        );
        app.world_mut()
            .resource_mut::<ReviewTabs>()
            .0
            .get_mut(&pr())
            .unwrap()
            .ui
            .reanchor = Some("i2".into());
        app.update();
        app.world_mut().resource_mut::<TabsChanged>().0 = 0;
        assert!(tab_changes(&mut app, reanchored("i2")) >= 1);
        assert_eq!(testing::tab(&app, &pr()).ui.reanchor, None);
    }

    #[test]
    fn a_lost_connection_is_quiet_for_tabs_with_nothing_asked_or_saving() {
        let mut app = watched_app();
        // The first loss resets `hidden_asked` (a change); the second finds nothing to reset.
        let _ = tab_changes(&mut app, Tell::Lost("gone".into()));
        assert_eq!(tab_changes(&mut app, Tell::Lost("gone".into())), 0);
    }
}
