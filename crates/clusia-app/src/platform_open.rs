//! Opens web pages in the default browser (`/usr/bin/open`). Tests insert `OpenUrls`, which
//! records the URLs instead.

use bevy::prelude::*;

/// When present, URLs are recorded here instead of opened (tests).
#[derive(Resource, Debug, Default, Clone, PartialEq, Eq)]
pub struct OpenUrls(pub Vec<String>);

/// The Notifications pane of System Settings.
pub const NOTIFICATION_SETTINGS: &str =
    "x-apple.systempreferences:com.apple.Notifications-Settings.extension";

/// Opens an `https://` URL, or the Notifications pane of System Settings; anything else is
/// refused (and logged).
pub fn open_url(url: &str) {
    if !url.starts_with("https://") && url != NOTIFICATION_SETTINGS {
        tracing::warn!(url, "not opening a non-https URL");
        return;
    }
    match std::process::Command::new("/usr/bin/open").arg(url).spawn() {
        Ok(mut child) => {
            // Reap it, so no zombie is left behind.
            std::thread::spawn(move || {
                let _ = child.wait();
            });
        }
        Err(e) => tracing::warn!(error = %e, "cannot run /usr/bin/open"),
    }
}

/// Whether `url` is an `http://127.0.0.1:<port>` address with an optional path and nothing
/// that could make the browser go anywhere else.
pub fn loopback_ok(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("http://127.0.0.1:") else {
        return false;
    };
    let (port, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    let port_ok = !port.is_empty()
        && port.len() <= 5
        && port.bytes().all(|b| b.is_ascii_digit())
        && port.parse::<u32>().is_ok_and(|p| (1..=65_535).contains(&p));
    port_ok
        && path
            .chars()
            .all(|c| c.is_ascii_graphic() && !matches!(c, '\\' | '@' | '#' | '"' | '<' | '>' | '`'))
}

/// Opens a loopback `url` of one of the system's ports; anything else is refused (and
/// logged).
pub fn open_loopback(url: &str) {
    if !loopback_ok(url) {
        tracing::warn!(url, "not opening a URL that is not a loopback port");
        return;
    }
    match std::process::Command::new("/usr/bin/open").arg(url).spawn() {
        Ok(mut child) => {
            std::thread::spawn(move || {
                let _ = child.wait();
            });
        }
        Err(e) => tracing::warn!(error = %e, "cannot run /usr/bin/open"),
    }
}

/// Records or opens `url` when it is a loopback address and one of `allowed`; anything else
/// is dropped.
pub fn visit_loopback(recorder: Option<ResMut<OpenUrls>>, url: &str, allowed: &[String]) {
    if !loopback_ok(url) || !allowed.iter().any(|a| a == url) {
        tracing::warn!(url, "not opening a URL the system does not publish");
        return;
    }
    match recorder {
        Some(mut urls) => urls.0.push(url.to_string()),
        None => open_loopback(url),
    }
}

/// Records `url` when `OpenUrls` exists, otherwise opens it.
pub fn visit(recorder: Option<ResMut<OpenUrls>>, url: &str) {
    match recorder {
        Some(mut urls) => urls.0.push(url.to_string()),
        None => open_url(url),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;

    #[test]
    fn only_a_loopback_port_is_opened() {
        assert!(loopback_ok("http://127.0.0.1:49152"));
        assert!(loopback_ok("http://127.0.0.1:49152/health"));
        for bad in [
            "https://127.0.0.1:49152",
            "http://localhost:49152",
            "http://127.0.0.1:0",
            "http://127.0.0.1:99999",
            "http://127.0.0.1:",
            "http://127.0.0.1:80@example.com",
            "http://127.0.0.1:80/a b",
            "http://127.0.0.1:80/\\evil",
            "http://127.0.0.1:80/#x",
            "file:///etc/passwd",
        ] {
            assert!(!loopback_ok(bad), "{bad}");
        }
    }

    #[test]
    fn a_url_the_system_does_not_list_is_not_visited() {
        let mut world = World::new();
        world.init_resource::<OpenUrls>();
        let allowed = vec!["http://127.0.0.1:49152".to_string()];
        world
            .run_system_once(move |r: Option<ResMut<OpenUrls>>| {
                visit_loopback(r, "http://127.0.0.1:49153", &allowed)
            })
            .unwrap();
        let allowed = vec!["http://127.0.0.1:49152".to_string()];
        world
            .run_system_once(move |r: Option<ResMut<OpenUrls>>| {
                visit_loopback(r, "http://127.0.0.1:49152", &allowed)
            })
            .unwrap();
        assert_eq!(
            world.resource::<OpenUrls>().0,
            vec!["http://127.0.0.1:49152".to_string()]
        );
    }
}
