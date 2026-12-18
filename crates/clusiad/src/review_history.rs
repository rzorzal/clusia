//! The user's reviews on GitHub, for Home's heatmap: fetched after a sync, read-only, and kept
//! in `review_history.json` so Home shows them offline and across restarts.

use std::io;

use clusia_core::time::format_day;
use clusia_core::{Paths, ReviewHistory};
use clusia_protocol::{Event, topics};
use clusia_store::{load_review_history, save_review_history};

use crate::state::Shared;
use crate::sync::{github_client, now_unix};

/// The fewest seconds between two fetches, whatever the poll interval: the history moves
/// slowly, and a fetch can take a few pages.
const MIN_REFRESH_SECS: i64 = 15 * 60;

/// The days fetched: the heatmap's window and one more, so a local day at its edge is whole.
const WINDOW_DAYS: i64 = clusia_analytics::HEATMAP_WEEKS as i64 * 7 + 1;

pub(crate) async fn load_off_thread(paths: &Paths) -> io::Result<Option<ReviewHistory>> {
    let paths = paths.clone();
    tokio::task::spawn_blocking(move || load_review_history(&paths))
        .await
        .unwrap_or_else(|e| Err(io::Error::other(e)))
}

/// The cached history when it belongs to the configured host.
pub(crate) async fn cached(shared: &Shared) -> Option<ReviewHistory> {
    let host = shared.config.read().await.github.host.clone();
    match load_off_thread(&shared.paths).await {
        Ok(history) => history.filter(|h| h.host == host),
        Err(e) => {
            tracing::debug!(error = %e, "cannot read the review history");
            None
        }
    }
}

/// Whether a history fetched at `fetched` is due again at `now`.
fn due(fetched: i64, now: i64, poll_secs: u64) -> bool {
    now - fetched >= (poll_secs as i64).max(MIN_REFRESH_SECS)
}

/// Fetches the history again when it is due. Called after a sync that reached GitHub; a
/// failure keeps the cache and is tried again on a later sync.
pub(crate) async fn refresh(shared: &Shared) {
    let (host, poll) = {
        let config = shared.config.read().await;
        (config.github.host.clone(), config.github.poll_interval_secs)
    };
    let now = now_unix();
    let previous = cached(shared).await;
    if previous
        .as_ref()
        .is_some_and(|h| !due(h.fetched_unix, now, poll))
    {
        return;
    }
    let Ok(Some(gh)) = github_client(shared).await else {
        return;
    };
    let from_unix = (now / 86_400 - WINDOW_DAYS) * 86_400;
    let from = format!("{}T00:00:00Z", format_day(from_unix / 86_400));
    let to = format!("{}T23:59:59Z", format_day(now / 86_400));
    let reviews = match gh.submitted_reviews(&from, &to).await {
        Ok(reviews) => reviews,
        Err(e) => {
            tracing::debug!(error = %e, "cannot fetch the review history");
            return;
        }
    };
    let changed = previous.as_ref().is_none_or(|p| p.reviews != reviews);
    let history = ReviewHistory {
        host,
        fetched_unix: now,
        from_unix,
        reviews,
    };
    let paths = shared.paths.clone();
    let saved = tokio::task::spawn_blocking(move || save_review_history(&paths, &history))
        .await
        .unwrap_or_else(|e| Err(io::Error::other(e)));
    if let Err(e) = saved {
        tracing::warn!(error = %e, "cannot save the review history");
        return;
    }
    if changed {
        shared.publish(topics::PRS, Event::ActivityChanged);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_history_waits_for_the_longer_of_the_poll_and_its_floor() {
        assert!(!due(1000, 1000 + 60, 60));
        assert!(!due(1000, 1000 + MIN_REFRESH_SECS - 1, 60));
        assert!(due(1000, 1000 + MIN_REFRESH_SECS, 60));
        assert!(!due(1000, 1000 + 1800, 3600));
        assert!(due(1000, 1000 + 3600, 3600));
    }

    fn shared(api: String, dir: &std::path::Path) -> std::sync::Arc<Shared> {
        use std::sync::Arc;
        let options = crate::options::DaemonOptions {
            github_api: Some(api),
            github_token: Some("test-token".into()),
            gh_program: "/nonexistent/gh".into(),
            secrets: Arc::new(clusia_platform::MemoryStore::default()),
            background_sync: false,
            tray_program: None,
            spawner: Arc::new(crate::spawner::RecordingSpawner::default()),
            media_extra_hosts: Vec::new(),
            media_allow_local: false,
            media_resolve: Vec::new(),
            giphy_api: Some("http://127.0.0.1:9".into()),
            harness_search_paths: Vec::new(),
            bridge_program: None,
            harness_env: Vec::new(),
            test_exec: Arc::new(clusia_testrun::testkit::FakeExec::new()),
            docker_program: Some("/nonexistent/docker".into()),
            sandbox_exec_program: "/nonexistent/sandbox-exec".into(),
            claude_program: Some("/nonexistent/claude".into()),
            codex_program: Some("/nonexistent/codex".into()),
            gh_config_dir: None,
        };
        Arc::new(Shared::new(
            Paths::new(dir),
            clusia_core::Config::default(),
            options,
        ))
    }

    #[tokio::test]
    async fn a_fetch_is_cached_marks_clusias_reviews_and_waits_for_its_turn() {
        use clusia_core::{Activity, ActivityKind};
        use clusia_protocol::{Outcome, Reply};
        use serde_json::json;
        use wiremock::matchers::{body_string_contains, method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        let now = now_unix();
        let at = |secs_ago: i64| {
            let t = now - secs_ago;
            format!(
                "{}T{:02}:{:02}:{:02}Z",
                format_day(t.div_euclid(86_400)),
                t.rem_euclid(86_400) / 3600,
                t.rem_euclid(3600) / 60,
                t.rem_euclid(60)
            )
        };
        let node = |n: u64, ago: i64| {
            json!({
                "occurredAt": at(ago),
                "pullRequestReview": {
                    "id": format!("PRR_{n}"),
                    "url": format!("https://github.com/acme/widgets/pull/{n}#pullrequestreview-{n}"),
                    "state": "APPROVED"
                },
                "pullRequest": { "number": n, "repository": { "nameWithOwner": "acme/widgets" } }
            })
        };
        Mock::given(method("POST"))
            .and(path("/graphql"))
            .and(body_string_contains("pullRequestReviewContributions"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(json!({ "data": { "viewer": {
                "contributionsCollection": { "pullRequestReviewContributions": {
                    "pageInfo": { "hasNextPage": false, "endCursor": null },
                    "nodes": [node(11, 60), node(12, 120), node(13, 3 * 86_400)]
                } }
            } } })),
            )
            .expect(1)
            .mount(&server)
            .await;
        let dir = tempfile::tempdir().unwrap();
        let shared = shared(server.uri(), dir.path());
        clusia_store::append_activity(
            &shared.paths,
            &Activity {
                ts: now - 60,
                kind: ActivityKind::ReviewPublished,
                pr: "acme/widgets#11".parse().unwrap(),
                client: "clusia-app".into(),
                url: Some("https://github.com/acme/widgets/pull/11#pullrequestreview-11".into()),
                note: None,
            },
        )
        .unwrap();
        let before = match crate::activity::summary(&shared).await {
            Outcome::Ok(Reply::Activity(s)) => s,
            other => panic!("{other:?}"),
        };
        assert_eq!(
            before.history, None,
            "nothing fetched yet: Clúsia's own log"
        );

        let mut events = shared.events.subscribe();
        refresh(&shared).await;
        assert_eq!(
            events.try_recv().unwrap(),
            (topics::PRS.to_string(), Event::ActivityChanged)
        );
        let saved = load_review_history(&shared.paths).unwrap().unwrap();
        assert_eq!(
            (saved.host.as_str(), saved.reviews.len()),
            ("github.com", 3)
        );

        let after = match crate::activity::summary(&shared).await {
            Outcome::Ok(Reply::Activity(s)) => s,
            other => panic!("{other:?}"),
        };
        let history = after.history.unwrap();
        assert_eq!((history.total, history.total_via_clusia), (3, 1));
        assert_eq!((history.this_week, history.this_week_via_clusia), (3, 1));
        assert_eq!(after.published_this_week, 1);

        refresh(&shared).await; // not due yet: no second request
        assert!(events.try_recv().is_err());

        shared.config.write().await.github.host = "ghe.example".into();
        assert_eq!(
            cached(&shared).await,
            None,
            "another host's cache is not used"
        );
    }
}
