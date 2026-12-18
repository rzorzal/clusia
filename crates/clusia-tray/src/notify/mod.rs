//! Notifications: the daemon decides, the tray posts. This module holds the decisions that
//! belong to the poster (once per id, permission reporting, the click payload); `un` is the
//! system implementation.

use std::collections::VecDeque;
use std::time::Duration;

use clusia_core::PrRef;
use clusia_core::config::EventKind;
pub use clusia_protocol::message::{DeliveryReport, OpenTarget, PermissionStatus};

mod un;
pub use un::UNPoster;

/// Key of the `userInfo` entry that carries the click target as JSON.
pub const OPEN_KEY: &str = "open";
/// The permission prompt waits this long after start, so the banner is noticed.
pub const AUTH_DELAY: Duration = Duration::from_secs(15);
/// Ids remembered for dropping a repeated `Notify` (a reconnecting daemon may resend one).
const REMEMBERED: usize = 64;
/// Banners handed to macOS whose answer has not come back, at most.
const AWAITED: usize = 64;
/// Why a banner cannot be posted by a tray that is not Clusia.app's main executable.
pub const NOT_IN_BUNDLE: &str =
    "the tray is not running inside Clusia.app, so it cannot post notifications";

/// One banner, as the daemon sent it.
#[derive(Debug, Clone, PartialEq)]
pub struct Notification {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub body: String,
    /// A bundled sound id (`leaf`, `drop`, …); `None` is silent.
    pub sound: Option<String>,
    pub open: OpenTarget,
    /// The user does not follow macOS Focus: the banner may break through one.
    pub time_sensitive: bool,
    /// What the banner is about; `None` for a test notification.
    pub kind: Option<EventKind>,
}

/// How strongly a banner interrupts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Interruption {
    /// Silenced by a Focus like any app.
    Active,
    /// Delivered through a Focus.
    TimeSensitive,
}

impl Interruption {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::TimeSensitive => "time_sensitive",
        }
    }
}

impl Notification {
    pub fn interruption(&self) -> Interruption {
        if self.time_sensitive {
            Interruption::TimeSensitive
        } else {
            Interruption::Active
        }
    }

    /// The event kind as the logs and the daemon name it.
    pub fn kind_name(&self) -> &'static str {
        self.kind.map_or("test", EventKind::as_str)
    }

    /// The pull request it is about, from where a click on it goes.
    pub fn pr(&self) -> Option<&PrRef> {
        match &self.open {
            OpenTarget::Review { pr, .. } => Some(pr),
            OpenTarget::Home { pr } => pr.as_ref(),
            OpenTarget::Config { .. } => None,
        }
    }

    /// What became of it; the report carries the id, the kind and the pull request, never the
    /// title or the body.
    pub fn report(&self, posted: bool, reason: Option<String>, at: i64) -> DeliveryReport {
        DeliveryReport {
            id: self.id.clone(),
            kind: self.kind_name().to_string(),
            pr: self.pr().cloned(),
            posted,
            reason,
            at,
        }
    }
}

/// Unix seconds now.
pub fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Logs that `n` could not be posted and returns the report for the daemon.
pub fn refuse(n: &Notification, reason: &str, at: i64) -> DeliveryReport {
    tracing::warn!(
        id = %n.id,
        kind = n.kind_name(),
        pr = %n.pr().map(ToString::to_string).unwrap_or_default(),
        reason,
        "notification not posted"
    );
    n.report(false, Some(reason.to_string()), at)
}

/// What a permission status means for banners, when it keeps them from showing.
pub fn permission_problem(status: PermissionStatus) -> Option<&'static str> {
    match status {
        PermissionStatus::Allowed => None,
        PermissionStatus::Denied => {
            Some("macOS permission is denied: allow Clúsia in System Settings › Notifications")
        }
        PermissionStatus::NotDetermined => {
            Some("macOS permission was never granted: `clusia notifications test` asks for it")
        }
        PermissionStatus::Provisional => {
            Some("macOS permission is provisional: notifications go quietly to Notification Center")
        }
    }
}

/// The file of a bundled sound, looked up by name in the bundle's `Resources` folder.
pub fn sound_file(id: &str) -> String {
    format!("{id}.aiff")
}

/// The system's notification center, or a fake.
pub trait Poster {
    /// Shows the banner; `open_json` travels in `userInfo` under [`OPEN_KEY`].
    fn post(&self, n: &Notification, open_json: &str);
    /// Asks macOS for permission (it prompts only the first time).
    fn request_authorization(&self);
    /// The last permission status heard from the system.
    fn status(&self) -> PermissionStatus;
    /// Reads the current permission from the system; the answer arrives through the poster's
    /// status callback.
    fn refresh_status(&self);
}

/// The click target of a notification, from its `userInfo` JSON.
pub fn parse_open(json: &str) -> Option<OpenTarget> {
    serde_json::from_str(json).ok()
}

pub struct Notifier<P: Poster> {
    poster: P,
    asked: bool,
    reported: Option<PermissionStatus>,
    posted: VecDeque<String>,
    /// Banners handed to macOS, until its answer comes back.
    awaited: VecDeque<Notification>,
}

impl<P: Poster> Notifier<P> {
    pub fn new(poster: P) -> Self {
        Self {
            poster,
            asked: false,
            reported: None,
            posted: VecDeque::new(),
            awaited: VecDeque::new(),
        }
    }

    /// Hands the banner to macOS unless this id was already posted; macOS's answer comes back
    /// through [`Notifier::answered`]. A test notification while macOS was never asked asks
    /// now: it is an explicit request from the user. Returns the report of a banner refused
    /// before macOS saw it.
    pub fn notify(&mut self, n: &Notification) -> Option<DeliveryReport> {
        if self.posted.iter().any(|id| *id == n.id) {
            tracing::debug!(id = %n.id, "a notification already posted was sent again");
            return None;
        }
        let Ok(json) = serde_json::to_string(&n.open) else {
            return Some(refuse(
                n,
                "its click target could not be encoded",
                now_unix(),
            ));
        };
        if n.kind.is_none() && self.poster.status() == PermissionStatus::NotDetermined {
            self.authorize();
        }
        if self.posted.len() == REMEMBERED {
            self.posted.pop_front();
        }
        self.posted.push_back(n.id.clone());
        if self.awaited.len() == AWAITED {
            self.awaited.pop_front();
        }
        self.awaited.push_back(n.clone());
        self.poster.post(n, &json);
        None
    }

    /// macOS answered for the banner `id`: `error` is why it refused. Logs it and returns the
    /// report for the daemon; `None` for an id this notifier did not post.
    pub fn answered(&mut self, id: &str, error: Option<String>, at: i64) -> Option<DeliveryReport> {
        let at_index = self.awaited.iter().position(|n| n.id == id)?;
        let n = self.awaited.remove(at_index)?;
        let status = self.poster.status();
        if let Some(error) = error {
            let reason = match permission_problem(status) {
                Some(problem) => format!("{error} ({problem})"),
                None => error,
            };
            return Some(refuse(&n, &reason, at));
        }
        let pr = n.pr().map(ToString::to_string).unwrap_or_default();
        let (interruption, sound) = (n.interruption().as_str(), n.sound.is_some());
        match permission_problem(status) {
            None => {
                tracing::info!(id = %n.id, kind = n.kind_name(), %pr, interruption, sound, "notification posted");
                Some(n.report(true, None, at))
            }
            Some(problem) => {
                tracing::warn!(id = %n.id, kind = n.kind_name(), %pr, interruption, sound, problem, "notification handed to macOS, which may not show it");
                Some(n.report(true, Some(problem.to_string()), at))
            }
        }
    }

    /// Asks for permission once, however often it is called.
    pub fn authorize(&mut self) {
        if !std::mem::replace(&mut self.asked, true) {
            self.poster.request_authorization();
        }
    }

    /// `Some(status)` when it differs from what was last reported to the daemon; that first
    /// report and every change are logged.
    pub fn status_changed(&mut self, status: PermissionStatus) -> Option<PermissionStatus> {
        let changed = self.reported.replace(status) != Some(status);
        if changed {
            match permission_problem(status) {
                None => tracing::info!(?status, "notification permission"),
                Some(problem) => tracing::warn!(?status, problem, "notification permission"),
            }
        }
        changed.then_some(status)
    }

    pub fn refresh_status(&self) {
        self.poster.refresh_status();
    }

    pub fn status(&self) -> PermissionStatus {
        self.poster.status()
    }
}

/// Records what it is asked; used by tests and by `--render` style runs without a bundle.
#[derive(Default)]
pub struct FakePoster {
    pub posted: std::cell::RefCell<Vec<(Notification, String)>>,
    pub authorizations: std::cell::Cell<u32>,
    pub refreshes: std::cell::Cell<u32>,
    pub current: std::cell::Cell<Option<PermissionStatus>>,
}

impl Poster for FakePoster {
    fn post(&self, n: &Notification, open_json: &str) {
        self.posted
            .borrow_mut()
            .push((n.clone(), open_json.to_string()));
    }

    fn request_authorization(&self) {
        self.authorizations.set(self.authorizations.get() + 1);
    }

    fn status(&self) -> PermissionStatus {
        self.current.get().unwrap_or_default()
    }

    fn refresh_status(&self) {
        self.refreshes.set(self.refreshes.get() + 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clusia_core::PrRef;

    fn pr() -> PrRef {
        PrRef {
            owner: "rzorzal".into(),
            repo: "clusia".into(),
            number: 7,
        }
    }

    fn note(id: &str) -> Notification {
        Notification {
            id: id.into(),
            title: "Review requested".into(),
            subtitle: "rzorzal/clusia #7".into(),
            body: "@octo asked for your review".into(),
            sound: Some("leaf".into()),
            open: OpenTarget::Review {
                pr: pr(),
                thread: None,
            },
            time_sensitive: false,
            kind: Some(EventKind::ReviewRequested),
        }
    }

    fn posted(n: &Notifier<FakePoster>) -> usize {
        n.poster.posted.borrow().len()
    }

    #[test]
    fn a_notification_is_posted_once_per_id() {
        let mut n = Notifier::new(FakePoster::default());
        assert_eq!(n.notify(&note("a")), None);
        assert_eq!(n.notify(&note("a")), None);
        assert_eq!(posted(&n), 1, "a resend of the same id is dropped");
        assert_eq!(n.notify(&note("b")), None);
        assert_eq!(posted(&n), 2);
    }

    #[test]
    fn old_ids_are_forgotten_after_the_window() {
        let mut n = Notifier::new(FakePoster::default());
        for i in 0..=REMEMBERED {
            n.notify(&note(&format!("n{i}")));
        }
        assert_eq!(posted(&n), REMEMBERED + 1);
        n.notify(&note("n0"));
        assert_eq!(posted(&n), REMEMBERED + 2, "n0 fell out of the window");
        n.notify(&note(&format!("n{REMEMBERED}")));
        assert_eq!(posted(&n), REMEMBERED + 2);
    }

    #[test]
    fn what_macos_answers_becomes_a_report_without_the_text() {
        let poster = FakePoster::default();
        poster.current.set(Some(PermissionStatus::Allowed));
        let mut n = Notifier::new(poster);
        n.notify(&note("a"));
        n.notify(&note("b"));
        assert_eq!(
            n.answered("a", None, 10),
            Some(DeliveryReport {
                id: "a".into(),
                kind: "review_requested".into(),
                pr: Some(pr()),
                posted: true,
                reason: None,
                at: 10,
            })
        );
        assert_eq!(n.answered("a", None, 11), None, "each answer is taken once");
        assert_eq!(n.answered("nobody", None, 11), None);

        n.poster.current.set(Some(PermissionStatus::Denied));
        let refused = n
            .answered("b", Some("Notifications are not allowed".into()), 12)
            .unwrap();
        assert!(!refused.posted);
        let reason = refused.reason.unwrap();
        assert!(
            reason.starts_with("Notifications are not allowed"),
            "{reason}"
        );
        assert!(reason.contains("denied"), "{reason}");
        let json = serde_json::to_string(&n.answered("b", None, 13)).unwrap();
        assert!(!json.contains("asked for your review"), "{json}");
    }

    #[test]
    fn a_banner_macos_may_hide_is_posted_with_the_reason() {
        let poster = FakePoster::default();
        poster.current.set(Some(PermissionStatus::Provisional));
        let mut n = Notifier::new(poster);
        n.notify(&note("a"));
        let report = n.answered("a", None, 1).unwrap();
        assert!(report.posted);
        assert!(report.reason.unwrap().contains("provisional"));
    }

    #[test]
    fn a_test_notification_asks_for_the_permission_never_asked() {
        let mut n = Notifier::new(FakePoster::default());
        n.notify(&note("a"));
        assert_eq!(n.poster.authorizations.get(), 0, "an event never asks");
        let test = Notification {
            kind: None,
            ..note("test-1")
        };
        assert_eq!(test.kind_name(), "test");
        n.notify(&test);
        assert_eq!(n.poster.authorizations.get(), 1);
        assert_eq!(posted(&n), 2, "and it is posted all the same");

        let mut allowed = Notifier::new(FakePoster::default());
        allowed.poster.current.set(Some(PermissionStatus::Denied));
        allowed.notify(&test);
        assert_eq!(
            allowed.poster.authorizations.get(),
            0,
            "a denied permission is changed in System Settings, not by asking"
        );
    }

    #[test]
    fn a_refusal_before_macos_names_why() {
        let report = refuse(&note("a"), NOT_IN_BUNDLE, 5);
        assert!(!report.posted);
        assert_eq!(report.reason.as_deref(), Some(NOT_IN_BUNDLE));
        assert_eq!(report.pr, Some(pr()));
        assert!(permission_problem(PermissionStatus::Allowed).is_none());
        for status in [
            PermissionStatus::Denied,
            PermissionStatus::NotDetermined,
            PermissionStatus::Provisional,
        ] {
            assert!(permission_problem(status).is_some(), "{status:?}");
        }
    }

    #[test]
    fn the_click_target_travels_as_json_and_comes_back() {
        let mut n = Notifier::new(FakePoster::default());
        n.notify(&note("a"));
        let (_, json) = n.poster.posted.borrow()[0].clone();
        assert_eq!(
            parse_open(&json),
            Some(OpenTarget::Review {
                pr: pr(),
                thread: None
            })
        );
        assert_eq!(parse_open("not json"), None);
        assert_eq!(parse_open(r#"{"nope":1}"#), None);
    }

    #[test]
    fn not_following_focus_is_time_sensitive() {
        let mut n = note("a");
        assert_eq!(n.interruption(), Interruption::Active);
        n.time_sensitive = true;
        assert_eq!(n.interruption(), Interruption::TimeSensitive);
    }

    #[test]
    fn sounds_are_found_at_the_top_of_resources() {
        assert_eq!(sound_file("leaf"), "leaf.aiff");
        assert_eq!(sound_file("tick"), "tick.aiff");
        assert!(!sound_file("drop").contains('/'));
    }

    #[test]
    fn authorization_is_requested_once() {
        let mut n = Notifier::new(FakePoster::default());
        n.authorize();
        n.authorize();
        assert_eq!(n.poster.authorizations.get(), 1);
        assert_eq!(AUTH_DELAY, Duration::from_secs(15));
    }

    #[test]
    fn a_permission_status_is_reported_only_when_it_changes() {
        let mut n = Notifier::new(FakePoster::default());
        assert_eq!(
            n.status_changed(PermissionStatus::NotDetermined),
            Some(PermissionStatus::NotDetermined),
            "the first status always goes to the daemon"
        );
        assert_eq!(n.status_changed(PermissionStatus::NotDetermined), None);
        assert_eq!(
            n.status_changed(PermissionStatus::Allowed),
            Some(PermissionStatus::Allowed)
        );
        assert_eq!(n.status_changed(PermissionStatus::Allowed), None);
        assert_eq!(
            n.status_changed(PermissionStatus::Denied),
            Some(PermissionStatus::Denied)
        );
    }
}
