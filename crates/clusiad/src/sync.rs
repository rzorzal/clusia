//! Keeping the PR lists in sync with GitHub (spec §5.1).

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use clusia_core::PrFilter;
use clusia_protocol::{Event, SyncState, SyncStatus, topics};
use clusia_provider::{GitHub, ProviderError, TokenSources, api_base_for_host, resolve_token};

use crate::state::{GhStamp, PrLists, Shared};

pub(crate) const NO_TOKEN: &str =
    "no GitHub token: run `gh auth login`, or pipe a token into `clusia auth login`";
const OFFLINE_RETRY_SECS: u64 = 30;
const IDLE_RETRY_SECS: u64 = 300;
/// How long `ListPrs` waits for the first sync before answering from the (empty) cache.
const FIRST_SYNC_WAIT: Duration = Duration::from_secs(10);

pub(crate) fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// The client for the configured host and current token. `None` means there is no token.
pub(crate) async fn github_client(shared: &Shared) -> Result<Option<Arc<GitHub>>, ProviderError> {
    let github = shared.config.read().await.github.clone();
    // GitHub turned the cached client's token down: it may have been revoked or replaced, so
    // the CLI is asked again.
    {
        let mut cached = shared.client.lock().await;
        if cached.as_ref().is_some_and(|client| client.was_rejected()) {
            *cached = None;
            shared.forget_token();
        }
    }
    let stamp = gh_stamp(shared.gh_config_dir.as_deref());
    let kept = shared
        .token_cache
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .get(github.auth, &github.host, stamp, Instant::now());
    let token = match kept {
        Some(token) => token,
        None => {
            let sources = TokenSources {
                env: shared.github_token.as_deref(),
                gh_program: &shared.gh_program,
                secrets: shared.secrets.as_ref(),
            };
            match resolve_token(github.auth, &github.host, &sources).await {
                Ok(Some(token)) => {
                    shared
                        .token_cache
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .put(github.auth, &github.host, stamp, &token, Instant::now());
                    token
                }
                Ok(None) => return Ok(None),
                Err(e) => {
                    tracing::warn!(error = %e, "cannot read the stored token");
                    return Ok(None);
                }
            }
        }
    };
    let api = shared
        .github_api
        .clone()
        .unwrap_or_else(|| api_base_for_host(&github.host));
    let mut cached = shared.client.lock().await;
    if let Some(client) = cached.as_ref()
        && client.api() == api
        && client.token() == &token
    {
        return Ok(Some(client.clone()));
    }
    let client = Arc::new(GitHub::new(&api, token)?);
    *cached = Some(client.clone());
    Ok(Some(client))
}

/// Where `gh` keeps `hosts.yml`: `dir` when given, else `GH_CONFIG_DIR`, `XDG_CONFIG_HOME/gh`,
/// then `~/.config/gh`.
fn gh_config_dir(dir: Option<&Path>, var: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    if let Some(dir) = dir {
        return Some(dir.to_path_buf());
    }
    let set = |name: &str| var(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    set("GH_CONFIG_DIR")
        .or_else(|| set("XDG_CONFIG_HOME").map(|d| d.join("gh")))
        .or_else(|| set("HOME").map(|d| d.join(".config").join("gh")))
}

fn gh_stamp(dir: Option<&Path>) -> GhStamp {
    let dir = gh_config_dir(dir, |name| std::env::var_os(name))?;
    let meta = std::fs::metadata(dir.join("hosts.yml")).ok()?;
    Some((meta.modified().ok(), meta.len()))
}

pub(crate) fn status_for_error(
    e: &ProviderError,
    last: Option<i64>,
    now: i64,
    poll: u64,
) -> SyncStatus {
    let (state, next) = match e {
        ProviderError::Unauthorized => (SyncState::Unauthorized, None),
        ProviderError::RateLimited { retry_after_secs } => {
            (SyncState::RateLimited, Some(now + *retry_after_secs as i64))
        }
        _ => (
            SyncState::Offline,
            Some(now + poll.min(OFFLINE_RETRY_SECS) as i64),
        ),
    };
    SyncStatus {
        state,
        last_sync_unix: last,
        next_sync_unix: next,
        message: Some(e.to_string()),
        paused: false,
    }
}

async fn fetch_lists(shared: &Shared, gh: &GitHub, now: i64) -> Result<PrLists, ProviderError> {
    let mut lists = PrLists {
        assigned: gh.list_prs(PrFilter::Assigned).await?,
        mine: gh.list_prs(PrFilter::Mine).await?,
        related: Vec::new(),
    };
    let include_teams = shared.config.read().await.lists.include_team_requests;
    match gh.assigned_context(include_teams, now).await {
        Ok(ctx) => {
            for p in &mut lists.assigned {
                p.requested_at = ctx.requested_at.get(&p.pr).cloned();
            }
            lists.related = ctx.related;
        }
        // The lists GitHub's search gave stand without it; the last request times and
        // related pull requests stay until a sync reads them again.
        Err(e) => {
            tracing::warn!(error = %e, "could not read review requests and recent reviews");
            let before = shared.prs.read().await;
            for p in &mut lists.assigned {
                p.requested_at = before
                    .assigned
                    .iter()
                    .find(|b| b.pr == p.pr)
                    .and_then(|b| b.requested_at.clone());
            }
            let listed: Vec<_> = lists.assigned.iter().map(|p| p.pr.clone()).collect();
            lists.related = before
                .related
                .iter()
                .filter(|p| !listed.contains(&p.pr))
                .cloned()
                .collect();
        }
    }
    Ok(lists)
}

async fn store_lists(shared: &Shared, lists: PrLists) {
    let mut current = shared.prs.write().await;
    if *current == lists {
        return;
    }
    let event = Event::PrsUpdated {
        assigned: lists.assigned.len(),
        mine: lists.mine.len(),
    };
    *current = lists;
    shared.publish(topics::PRS, event);
}

async fn set_status(shared: &Shared, status: SyncStatus) {
    let paused = shared.paused.load(Ordering::SeqCst);
    let status = SyncStatus {
        paused,
        next_sync_unix: if paused { None } else { status.next_sync_unix },
        ..status
    };
    let mut current = shared.sync.write().await;
    let previous = current.state;
    let changed = current.state != status.state
        || current.message != status.message
        || current.paused != status.paused;
    let state = status.state;
    *current = status.clone();
    if changed {
        shared.publish(topics::SYNC, Event::SyncChanged(status));
    }
    drop(current);
    crate::notifications::sync_observed(shared, previous, state).await;
}

/// Pauses or resumes background syncing and returns the new status. Resuming syncs at once.
pub(crate) async fn set_paused(shared: &Shared, paused: bool) -> SyncStatus {
    shared.paused.store(paused, Ordering::SeqCst);
    let status = {
        let mut current = shared.sync.write().await;
        let mut next = current.clone();
        next.paused = paused;
        if paused {
            next.next_sync_unix = None;
        }
        let changed =
            next.paused != current.paused || next.next_sync_unix != current.next_sync_unix;
        *current = next.clone();
        if changed {
            shared.publish(topics::SYNC, Event::SyncChanged(next.clone()));
        }
        next
    };
    if !paused {
        shared.sync_now.notify_one();
    }
    status
}

/// One sync with GitHub. The cached lists are only replaced on success.
/// Syncs never run concurrently.
pub(crate) async fn sync_once(shared: &Shared) -> SyncStatus {
    let _guard = shared.sync_lock.lock().await;
    let status = sync_locked(shared).await;
    shared.first_sync_done.send_replace(true);
    SyncStatus {
        paused: shared.paused.load(Ordering::SeqCst),
        ..status
    }
}

/// Returns once the first sync has finished, or after `FIRST_SYNC_WAIT`. Without the
/// background loop, the first caller runs that sync itself.
pub(crate) async fn wait_for_first_sync(shared: &Shared) {
    if *shared.first_sync_done.borrow() {
        return;
    }
    let wait = async {
        if shared.background_sync {
            let mut done = shared.first_sync_done.subscribe();
            let _ = done.wait_for(|done| *done).await;
        } else {
            let _guard = shared.sync_lock.lock().await;
            if !*shared.first_sync_done.borrow() {
                sync_locked(shared).await;
                shared.first_sync_done.send_replace(true);
            }
        }
    };
    if tokio::time::timeout(FIRST_SYNC_WAIT, wait).await.is_err() {
        tracing::warn!("first sync still running; answering from the empty cache");
    }
}

async fn sync_locked(shared: &Shared) -> SyncStatus {
    let poll = shared.config.read().await.github.poll_interval_secs;
    let now = now_unix();
    let last = shared.sync.read().await.last_sync_unix;
    let result = match github_client(shared).await {
        Ok(Some(gh)) => fetch_lists(shared, &gh, now).await.map(Some),
        Ok(None) => Ok(None),
        Err(e) => Err(e),
    };
    let status = match result {
        Ok(Some(lists)) => {
            store_lists(shared, lists).await;
            SyncStatus {
                state: SyncState::Online,
                last_sync_unix: Some(now),
                next_sync_unix: Some(now + poll as i64),
                message: None,
                paused: false,
            }
        }
        Ok(None) => SyncStatus {
            state: SyncState::Unauthorized,
            last_sync_unix: last,
            next_sync_unix: None,
            message: Some(NO_TOKEN.to_string()),
            paused: false,
        },
        Err(e) => status_for_error(&e, last, now, poll),
    };
    set_status(shared, status.clone()).await;
    status
}

pub(crate) async fn run_loop(shared: Arc<Shared>) {
    let mut shutdown = shared.shutdown.subscribe();
    loop {
        if *shutdown.borrow_and_update() {
            return;
        }
        if shared.paused.load(Ordering::SeqCst) {
            // No GitHub calls while paused; `ResumeSync` wakes the loop (as does any notify,
            // after which the flag is checked again).
            tokio::select! {
                _ = shared.sync_now.notified() => {}
                changed = shutdown.changed() => {
                    if changed.is_err() {
                        return;
                    }
                }
            }
            continue;
        }
        let status = sync_once(&shared).await;
        crate::news::check_saved_reviews(&shared).await;
        crate::notifications::after_sync(&shared).await;
        if status.state == SyncState::Online {
            crate::review_history::refresh(&shared).await;
        }
        let wait = status
            .next_sync_unix
            .map_or(IDLE_RETRY_SECS, |at| (at - now_unix()).max(1) as u64);
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_secs(wait)) => {}
            _ = shared.sync_now.notified() => {}
            changed = shutdown.changed() => {
                if changed.is_err() {
                    return;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gh_finds_its_folder_as_gh_does() {
        let env = |pairs: &'static [(&'static str, &'static str)]| {
            move |name: &str| {
                pairs
                    .iter()
                    .find(|(k, _)| *k == name)
                    .map(|(_, v)| OsString::from(v))
            }
        };
        let all = &[
            ("GH_CONFIG_DIR", "/own"),
            ("XDG_CONFIG_HOME", "/xdg"),
            ("HOME", "/home/maria"),
        ];
        assert_eq!(gh_config_dir(None, env(all)), Some("/own".into()));
        assert_eq!(gh_config_dir(None, env(&all[1..])), Some("/xdg/gh".into()));
        assert_eq!(
            gh_config_dir(None, env(&all[2..])),
            Some("/home/maria/.config/gh".into())
        );
        assert_eq!(gh_config_dir(None, env(&[])), None);
        assert_eq!(
            gh_config_dir(Some(Path::new("/given")), env(all)),
            Some("/given".into())
        );
    }

    #[test]
    fn status_for_error_maps_states_and_next_sync() {
        let s = status_for_error(&ProviderError::Unauthorized, Some(5), 100, 60);
        assert_eq!(
            (s.state, s.next_sync_unix, s.last_sync_unix),
            (SyncState::Unauthorized, None, Some(5))
        );
        let s = status_for_error(
            &ProviderError::RateLimited {
                retry_after_secs: 90,
            },
            None,
            100,
            60,
        );
        assert_eq!(
            (s.state, s.next_sync_unix),
            (SyncState::RateLimited, Some(190))
        );
        let s = status_for_error(&ProviderError::Offline("down".into()), None, 100, 600);
        assert_eq!((s.state, s.next_sync_unix), (SyncState::Offline, Some(130)));
        let s = status_for_error(
            &ProviderError::Http {
                status: 502,
                message: "bad gateway".into(),
            },
            None,
            100,
            20,
        );
        assert_eq!((s.state, s.next_sync_unix), (SyncState::Offline, Some(120)));
        assert!(s.message.unwrap().contains("502"));
    }

    #[tokio::test]
    async fn paused_loop_makes_no_requests_until_resumed() {
        use std::sync::Arc;
        use wiremock::matchers::path;
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(path("/search/issues"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_string(r#"{"total_count":0,"incomplete_results":false,"items":[]}"#),
            )
            .mount(&server)
            .await;
        let dir = tempfile::tempdir().unwrap();
        let options = crate::options::DaemonOptions {
            github_api: Some(server.uri()),
            github_token: Some("test-token".into()),
            gh_program: "/nonexistent/gh".into(),
            secrets: Arc::new(clusia_platform::MemoryStore::default()),
            background_sync: true,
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
        let shared = Arc::new(Shared::new(
            clusia_core::Paths::new(dir.path()),
            clusia_core::Config::default(),
            options,
        ));
        let hits = || async { server.received_requests().await.unwrap_or_default().len() };
        let looping = tokio::spawn(run_loop(shared.clone()));
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        while hits().await == 0 {
            assert!(
                tokio::time::Instant::now() < deadline,
                "the first sync runs"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let paused = set_paused(&shared, true).await;
        assert!(paused.paused);
        assert_eq!(paused.next_sync_unix, None, "paused: no countdown");
        // A sync that was already running finishes; wait until the request count stops moving.
        let mut before = hits().await;
        loop {
            tokio::time::sleep(Duration::from_millis(150)).await;
            let now = hits().await;
            if now == before {
                break;
            }
            before = now;
        }
        assert_eq!(shared.sync.read().await.next_sync_unix, None);
        shared.sync_now.notify_one(); // e.g. a new token was stored
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(hits().await, before, "paused: no requests");
        assert!(!set_paused(&shared, false).await.paused);
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        while hits().await == before {
            assert!(
                tokio::time::Instant::now() < deadline,
                "resume syncs at once"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        shared.trigger_shutdown();
        looping.await.unwrap();
    }
}
