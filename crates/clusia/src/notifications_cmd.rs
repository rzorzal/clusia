//! `clusia notifications`: where macOS notifications stand, and a test one through the tray.

use std::path::Path;
use std::time::Duration;

use clusia_core::Paths;
use clusia_protocol::{
    Client, Command as Request, DeliveryReport, NotificationState, PermissionStatus, Reply,
};
use serde_json::json;

use crate::run::{CliError, Output, connect, unexpected};

/// How long `test` waits for the tray to say what macOS did with the banner.
const ANSWER_WITHIN: Duration = Duration::from_secs(10);
const POLL: Duration = Duration::from_millis(200);

/// Where to allow notifications.
pub const SYSTEM_SETTINGS: &str = "System Settings › Notifications › Clúsia";

pub async fn status(paths: &Paths) -> Result<Output, CliError> {
    let mut client = Client::connect(&paths.socket(), "clusia").await?;
    let state = state(&mut client).await?;
    Ok(Output {
        human: describe(&state, now_unix()),
        json: serde_json::to_value(&state).unwrap_or_default(),
    })
}

pub async fn test(paths: &Paths, home: Option<&Path>) -> Result<Output, CliError> {
    let mut client = connect(paths, home).await?;
    let id = match client.request(Request::TestNotification).await? {
        Reply::Value(id) => id,
        other => return Err(unexpected(other)),
    };
    let deadline = tokio::time::Instant::now() + ANSWER_WITHIN;
    let report = loop {
        let state = state(&mut client).await?;
        if let Some(report) = answer_for(&state, &id) {
            break report;
        }
        if tokio::time::Instant::now() >= deadline {
            return Err(CliError::Other(format!(
                "the tray did not say what became of the test notification within {}s; \
                 see tray.log in the Clúsia data folder",
                ANSWER_WITHIN.as_secs()
            )));
        }
        tokio::time::sleep(POLL).await;
    };
    let json = json!({ "id": id, "report": report });
    if report.posted {
        let mut human = "Posted the test notification.".to_string();
        if let Some(problem) = &report.reason {
            human.push_str(&format!(" But {problem}."));
        } else {
            human.push_str(&format!(
                " No banner? A macOS Focus may be silencing it, or check {SYSTEM_SETTINGS}."
            ));
        }
        Ok(Output { human, json })
    } else {
        Err(CliError::Other(format!(
            "macOS did not post the test notification: {}",
            report.reason.as_deref().unwrap_or("no reason given")
        )))
    }
}

async fn state(client: &mut Client) -> Result<NotificationState, CliError> {
    match client.request(Request::GetNotificationState).await? {
        Reply::NotificationState(state) => Ok(state),
        other => Err(unexpected(other)),
    }
}

/// The tray's report on the banner `id`, once it came.
fn answer_for(state: &NotificationState, id: &str) -> Option<DeliveryReport> {
    [&state.last_posted, &state.last_refused]
        .into_iter()
        .flatten()
        .find(|r| r.id == id)
        .cloned()
}

fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// `5m ago`, `2h ago`, …
fn ago(now: i64, at: i64) -> String {
    let secs = now.saturating_sub(at).max(0);
    match secs {
        0..60 => format!("{secs}s ago"),
        60..3_600 => format!("{}m ago", secs / 60),
        3_600..86_400 => format!("{}h ago", secs / 3_600),
        _ => format!("{}d ago", secs / 86_400),
    }
}

fn report_line(r: &DeliveryReport, now: i64) -> String {
    let mut line = r.kind.clone();
    if let Some(pr) = &r.pr {
        line.push_str(&format!(" {pr}"));
    }
    line.push_str(&format!(" · {}", ago(now, r.at)));
    if let Some(reason) = &r.reason {
        line.push_str(&format!(" · {reason}"));
    }
    line
}

/// The human form of `state`, one line per thing that can keep a banner away.
pub fn describe(state: &NotificationState, now: i64) -> String {
    let permission = match (state.permission_reported, state.permission) {
        (false, _) => "unknown (no tray has reported it since the daemon started)".to_string(),
        (true, PermissionStatus::Allowed) => "allowed".to_string(),
        (true, PermissionStatus::Denied) => format!("denied · allow Clúsia in {SYSTEM_SETTINGS}"),
        (true, PermissionStatus::NotDetermined) => {
            "not asked yet · `clusia notifications test` asks for it".to_string()
        }
        (true, PermissionStatus::Provisional) => format!(
            "provisional · notifications go to Notification Center without a banner; \
             choose Banners in {SYSTEM_SETTINGS}"
        ),
    };
    let tray = if state.tray_running {
        "running".to_string()
    } else {
        "not running · open Clusia.app".to_string()
    };
    let focus = if state.follow_focus {
        "followed · banners stay silent while a macOS Focus is on"
    } else {
        "ignored · banners break through a Focus where macOS allows it"
    };
    let q = &state.quiet_hours;
    let quiet = if q.enabled {
        format!(
            "{}–{}{}",
            q.from,
            q.to,
            if q.now { " · in effect now" } else { "" }
        )
    } else {
        "off".to_string()
    };
    let mut lines = vec![
        format!("macOS permission: {permission}"),
        format!("Tray:             {tray}"),
        format!("Focus:            {focus}"),
        format!("Quiet hours:      {quiet}"),
    ];
    if state.waiting > 0 {
        lines.push(format!(
            "Waiting:          {} for the tray to start",
            state.waiting
        ));
    }
    let last = |r: &Option<DeliveryReport>| {
        r.as_ref()
            .map_or("none since the daemon started".to_string(), |r| {
                report_line(r, now)
            })
    };
    lines.push(format!("Last posted:      {}", last(&state.last_posted)));
    lines.push(format!("Last not posted:  {}", last(&state.last_refused)));
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use clusia_protocol::QuietHours;

    fn state() -> NotificationState {
        NotificationState {
            permission: PermissionStatus::NotDetermined,
            permission_reported: false,
            tray_running: false,
            follow_focus: true,
            quiet_hours: QuietHours {
                enabled: false,
                from: "19:00".into(),
                to: "09:00".into(),
                now: false,
            },
            waiting: 0,
            last_posted: None,
            last_refused: None,
        }
    }

    fn report(id: &str, posted: bool, reason: Option<&str>) -> DeliveryReport {
        DeliveryReport {
            id: id.into(),
            kind: "review_requested".into(),
            pr: Some("rzorzal/clusia#7".parse().unwrap()),
            posted,
            reason: reason.map(String::from),
            at: 1_000,
        }
    }

    #[test]
    fn every_reason_for_silence_has_a_line() {
        let text = describe(&state(), 1_000);
        assert!(text.contains("macOS permission: unknown"), "{text}");
        assert!(text.contains("not running"), "{text}");
        assert!(text.contains("silent while a macOS Focus is on"), "{text}");
        assert!(text.contains("Quiet hours:      off"), "{text}");
        assert!(!text.contains("Waiting"), "{text}");
        assert!(text.contains("Last posted:      none"), "{text}");

        let s = NotificationState {
            permission: PermissionStatus::Denied,
            permission_reported: true,
            tray_running: true,
            follow_focus: false,
            quiet_hours: QuietHours {
                enabled: true,
                now: true,
                ..state().quiet_hours
            },
            waiting: 2,
            last_posted: Some(report("a", true, None)),
            last_refused: Some(report(
                "b",
                false,
                Some("Notifications are not allowed for this application"),
            )),
        };
        let text = describe(&s, 1_000 + 300);
        assert!(
            text.contains("denied · allow Clúsia in System Settings"),
            "{text}"
        );
        assert!(text.contains("Tray:             running"), "{text}");
        assert!(text.contains("break through"), "{text}");
        assert!(text.contains("19:00–09:00 · in effect now"), "{text}");
        assert!(text.contains("Waiting:          2"), "{text}");
        assert!(
            text.contains("Last posted:      review_requested rzorzal/clusia#7 · 5m ago"),
            "{text}"
        );
        assert!(text.contains("· Notifications are not allowed"), "{text}");
    }

    #[test]
    fn the_answer_is_the_report_with_the_test_id() {
        let mut s = state();
        assert_eq!(answer_for(&s, "test-1"), None);
        s.last_posted = Some(report("other", true, None));
        assert_eq!(answer_for(&s, "test-1"), None);
        s.last_refused = Some(report("test-1", false, Some("denied")));
        assert_eq!(answer_for(&s, "test-1").map(|r| r.posted), Some(false));
    }

    #[test]
    fn ages_read_short() {
        assert_eq!(ago(100, 100), "0s ago");
        assert_eq!(ago(200, 100), "1m ago");
        assert_eq!(ago(100 + 7_200, 100), "2h ago");
        assert_eq!(ago(100 + 3 * 86_400, 100), "3d ago");
        assert_eq!(ago(0, 100), "0s ago", "a clock that went back");
    }
}
