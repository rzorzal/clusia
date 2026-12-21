//! Command → reply. Connection handling lives in `connection`.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use clusia_core::PrFilter;
use clusia_protocol::{
    AuthInfo, Command, DaemonStatus, ErrorCode, Event, Outcome, ProtocolError, Reply, TokenSource,
    topics,
};
use clusia_provider::{ProviderError, TokenOrigin};
use clusia_store::{ConfigKeyError, get_value, save_config, set_value};

use crate::activity;
use crate::agent;
use crate::checks;
use crate::first_run;
use crate::giphy;
use crate::local;
use crate::media;
use crate::news;
use crate::notifications;
use crate::people;
use crate::permissions;
use crate::proposals;
use crate::publish;
use crate::reviews;
use crate::sessions;
use crate::state::Shared;
use crate::sync;
use crate::worktrees;

pub(crate) async fn handle(shared: &Arc<Shared>, client: &str, cmd: Command) -> Outcome {
    match cmd {
        Command::DaemonStatus => Outcome::Ok(Reply::Status(DaemonStatus {
            version: crate::VERSION.to_string(),
            pid: std::process::id(),
            uptime_secs: shared.started.elapsed().as_secs(),
            clients: shared.clients.load(Ordering::SeqCst),
            socket: shared.paths.socket().display().to_string(),
            notifications_permission: notifications::permission(shared),
        })),
        // Shutdown is triggered after the reply is sent; clients hear `Stopping` first.
        Command::Shutdown => {
            shared.publish(topics::SYNC, Event::Stopping);
            Outcome::Ok(Reply::Ack)
        }
        // Subscribing is tracked per connection.
        Command::Subscribe { .. } => Outcome::Ok(Reply::Ack),
        Command::GetConfig => Outcome::Ok(Reply::Config(shared.config.read().await.clone())),
        Command::GetConfigValue { key } => match get_value(&*shared.config.read().await, &key) {
            Ok(value) => Outcome::Ok(Reply::Value(value)),
            Err(e) => key_error(e),
        },
        Command::SetConfigValue { key, value } if key == START_AT_LOGIN => {
            // Parsed as the config parses it, then saved together with the login agent.
            let parsed = set_value(&*shared.config.read().await, &key, &value);
            match parsed {
                Ok(c) => crate::login::set_start_at_login(shared, c.general.start_at_login).await,
                Err(e) => key_error(e),
            }
        }
        Command::SetConfigValue { key, value } => set_config_value(shared, key, value).await,
        Command::ListPrs { filter } => {
            sync::wait_for_first_sync(shared).await;
            let prs = shared.prs.read().await;
            let list = match filter {
                PrFilter::Assigned => prs.assigned.clone(),
                PrFilter::Mine => prs.mine.clone(),
                PrFilter::Related => prs.related.clone(),
            };
            Outcome::Ok(Reply::Prs(list))
        }
        Command::SyncNow => {
            let status = sync::sync_once(shared).await;
            news::check_saved_reviews(shared).await;
            notifications::after_sync(shared).await;
            Outcome::Ok(Reply::Sync(status))
        }
        Command::GetSyncStatus => Outcome::Ok(Reply::Sync(shared.sync.read().await.clone())),
        Command::PauseSync => Outcome::Ok(Reply::Sync(sync::set_paused(shared, true).await)),
        Command::ResumeSync => Outcome::Ok(Reply::Sync(sync::set_paused(shared, false).await)),
        Command::GetPr { pr } => match sync::github_client(shared).await {
            Ok(Some(gh)) => match gh.get_pr(&pr).await {
                Ok(detail) => Outcome::Ok(Reply::Pr(detail)),
                Err(e) => provider_error(e),
            },
            Ok(None) => no_token(),
            Err(e) => provider_error(e),
        },
        Command::AuthStatus => Outcome::Ok(Reply::Auth(auth_status(shared).await)),
        Command::SetToken { token } => set_token(shared, &token).await,
        Command::ClearToken => clear_token(shared).await,
        Command::PrepareWorktree { pr } => worktrees::prepare(shared, &pr).await,
        Command::AddLocalReview { path, branch, base } => {
            local::add(shared, &path, &branch, base.as_deref()).await
        }
        Command::ListLocalBranches { path } => local::branches(shared, &path).await,
        Command::OpenReview { pr } => reviews::open(shared, client, &pr).await,
        Command::GetReview { pr } => reviews::get(shared, &pr).await,
        Command::GetCachedReview { pr } => reviews::cached(shared, &pr).await,
        Command::AddDraftItem {
            pr,
            kind,
            anchor,
            body,
            thread,
        } => reviews::add_item(shared, client, &pr, kind, anchor, thread, &body).await,
        Command::UpdateDraftItem { pr, id, body } => {
            reviews::update_item(shared, &pr, &id, &body).await
        }
        Command::RemoveDraftItem { pr, id } => reviews::remove_item(shared, &pr, &id).await,
        Command::CloseReview { pr } => reviews::close(shared, client, &pr).await,
        Command::DiscardReview { pr } => reviews::discard(shared, client, &pr).await,
        Command::RestoreTabs => crate::tabs::restore(shared, client).await,
        Command::SetOpenTabs { tabs } => crate::tabs::set(shared, tabs).await,
        Command::ListReviews => reviews::list(shared).await,
        Command::GetDiff { pr } => reviews::diff(shared, &pr).await,
        Command::GetConversation { pr } => reviews::conversation(shared, &pr).await,
        Command::Publish {
            pr,
            verdict,
            summary,
        } => publish::publish(shared, client, &pr, verdict, &summary).await,
        Command::GetWhatsNew { pr } => news::whats_new(shared, &pr).await,
        Command::MarkSeen { pr } => news::mark_seen(shared, &pr).await,
        Command::OpenWindow { target } => {
            let listeners = shared.window_listeners.load(Ordering::SeqCst);
            if listeners > 0 {
                shared.publish(topics::WINDOW, Event::WindowRequested { target });
            }
            Outcome::Ok(Reply::Delivered(listeners))
        }
        Command::OpenInEditor { path, line } => open_in_editor(shared, &path, line).await,
        Command::GetActivity => activity::summary(shared).await,
        Command::GetUsage { pr } => crate::usage::summary(shared, pr.as_ref()).await,
        Command::GiphyKeyStatus => giphy::key_status(shared),
        Command::FetchMedia { url } => media::fetch(shared, &url).await,
        Command::GetProfile { login } => people::profile(shared, &login).await,
        Command::SearchGifs { query, offset } => giphy::search(shared, &query, offset).await,
        Command::SetGiphyKey { key } => giphy::set_key(shared, key.expose()).await,
        Command::ClearGiphyKey => giphy::clear_key(shared).await,
        Command::FirstRunStatus => Outcome::Ok(Reply::FirstRun(first_run::status(shared).await)),
        Command::NotificationPermission { status } => {
            notifications::set_permission(shared, status);
            Outcome::Ok(Reply::Ack)
        }
        Command::NotificationOutcome { report } => {
            notifications::outcome(shared, report);
            Outcome::Ok(Reply::Ack)
        }
        Command::GetNotificationState => {
            Outcome::Ok(Reply::NotificationState(notifications::state(shared).await))
        }
        Command::TestNotification => {
            if shared.tray_listeners.load(Ordering::SeqCst) == 0 {
                return Outcome::Err(ProtocolError::new(
                    ErrorCode::InvalidState,
                    "the menu bar tray is not running; open Clusia.app and try again",
                ));
            }
            Outcome::Ok(Reply::Value(notifications::send_test(shared).await))
        }
        Command::SetStartAtLogin { on } => crate::login::set_start_at_login(shared, on).await,
        Command::GetInbox => Outcome::Ok(Reply::Inbox(notifications::inbox(shared).await)),
        Command::MarkInboxSeen { ids } => {
            notifications::mark_seen(shared, &ids).await;
            Outcome::Ok(Reply::Ack)
        }
        Command::AgentSend { pr, text } => sessions::send(shared, &pr, &text).await,
        Command::AgentCancel { pr } => {
            shared.sessions.cancel(shared, &pr);
            Outcome::Ok(Reply::Ack)
        }
        Command::GetAgentLog { pr } => sessions::log(shared, &pr).await,
        Command::HarnessProbe => sessions::probe(shared).await,
        Command::AcceptSuggestion { pr, id, body } => {
            agent::accept(shared, client, &pr, &id, body).await
        }
        Command::DismissSuggestion { pr, id } => agent::dismiss(shared, &pr, &id).await,
        Command::PermissionAsk {
            pr,
            turn,
            tool,
            input,
        } => {
            permissions::handle_ask(
                shared,
                permissions::PermissionAsk {
                    pr,
                    turn,
                    tool,
                    input,
                },
            )
            .await
        }
        Command::PermissionAnswer { id, answer } => permissions::answer(shared, &id, answer).await,
        Command::RevokeRule { pr, rule } => permissions::revoke(shared, &pr, &rule).await,
        Command::GetRules { pr } => permissions::rules(shared, &pr),
        Command::GetPermissions { pr } => permissions::waiting_for(shared, &pr),
        // The connection records the hold once this succeeds.
        Command::HoldReview { .. } => Outcome::Ok(Reply::Ack),
        Command::RunCheck { pr, kind } => checks::run(shared, &pr, kind).await,
        Command::StopCheck { pr, kind } => checks::stop(shared, &pr, kind),
        Command::GetChecks { pr } => checks::get(shared, &pr),
        Command::GetLookFirst { pr, wait } => crate::look::get(shared, &pr, wait).await,
        Command::GetHiddenComments { pr } => crate::hidden::get(shared, &pr).await,
        Command::ShowComments { pr, keys } => crate::hidden::show_all(shared, &pr, &keys).await,
        Command::SetCommentHidden { pr, key, posts } => {
            crate::hidden::set(shared, &pr, &key, posts).await
        }
        Command::DrawDiagrams { pr } => crate::diagrams::run(shared, &pr).await,
        Command::DrawDiagram { pr, key } => crate::diagrams::run_one(shared, &pr, &key).await,
        Command::StopDiagrams { pr } => crate::diagrams::stop(shared, &pr),
        Command::GetDiagrams { pr } => crate::diagrams::get(shared, &pr),
        Command::GetDiagramVersion { pr, number } => crate::diagrams::version(shared, &pr, number),
        Command::ReadDiagramCode {
            pr,
            number,
            key,
            node,
        } => crate::diagram_code::read(shared, &pr, number, &key, &node).await,
        Command::AddDiagramComment {
            pr,
            number,
            key,
            node,
            body,
        } => crate::diagrams::add_comment(shared, client, &pr, number, &key, &node, &body).await,
        Command::AcceptFinding { pr, id, body } => {
            checks::accept(shared, client, &pr, &id, body).await
        }
        Command::DismissFinding { pr, id } => checks::dismiss(shared, &pr, &id).await,
        Command::Revalidate { pr } => crate::revalidate::run_now(shared, &pr).await,
        Command::StopRevalidation { pr } => {
            crate::revalidate::stop(shared, &pr).await;
            Outcome::Ok(Reply::Ack)
        }
        Command::GetRevalidation { pr } => proposals::get(shared, &pr),
        Command::DecideProposal { pr, item, accept } => {
            proposals::decide_proposal(shared, &pr, &item, accept).await
        }
        Command::AcceptAllProposals { pr } => proposals::accept_all_proposals(shared, &pr).await,
        Command::ReanchorDraftItem { pr, id, anchor } => {
            proposals::reanchor(shared, &pr, &id, anchor).await
        }
        Command::GetCalls {
            pr,
            center,
            depth,
            expand,
        } => crate::calls::get_calls(shared, &pr, center.as_deref(), depth, &expand).await,
        Command::FindFunction { pr, query } => {
            crate::calls::find_function(shared, &pr, &query).await
        }
        Command::ReadFunctionCode { pr, function } => {
            crate::calls::read_function_code(shared, &pr, &function).await
        }
        Command::AddCallsComment { pr, function, body } => {
            crate::calls::add_calls_comment(shared, client, &pr, &function, &body).await
        }
        Command::WriteStory { pr } => crate::story::write(shared, &pr).await,
        Command::RewriteStory { pr } => crate::story::rewrite(shared, &pr).await,
        Command::StopStory { pr } => crate::story::stop(shared, &pr),
        Command::GetStory { pr } => crate::story::get(shared, &pr).await,
        Command::GetStoryVersion { pr, number } => crate::story::version(shared, &pr, number),
        Command::MarkStepRead {
            pr,
            number,
            step,
            read,
        } => crate::story::mark_read(shared, &pr, number, &step, read).await,
        Command::AddStepComment {
            pr,
            number,
            step,
            body,
        } => crate::story::add_step_comment(shared, client, &pr, number, &step, &body).await,
        Command::GetTests { pr } => crate::tests::get(shared, &pr).await,
        Command::GenerateTests { pr } => crate::tests::generate(shared, &pr).await,
        Command::PrepareTests {
            pr,
            recipe_hash,
            approve,
        } => crate::tests::prepare(shared, &pr, &recipe_hash, approve).await,
        Command::RunTests { pr, scope } => crate::tests::run(shared, &pr, scope).await,
        Command::StopTests { pr } => crate::tests::stop(shared, &pr),
        Command::ListTests { pr } => crate::tests::list(shared, &pr).await,
        Command::AcceptRecipe { pr, recipe_hash } => {
            crate::tests::accept_recipe(shared, &pr, &recipe_hash).await
        }
        Command::GetTestDisk => crate::tests::disk(shared).await,
        Command::CleanUpTests { repo } => crate::tests::clean_up(shared, repo).await,
        Command::CheckTestEngine { pr } => crate::tests::check_engine(shared, pr).await,
        Command::GetFunctions { pr } => crate::tests::functions(shared, &pr).await,
        Command::SaveCase { pr, function, case } => {
            crate::tests::save_case(shared, &pr, &function, case).await
        }
        Command::ResetCase { pr, function, case } => {
            crate::tests::reset_case(shared, &pr, &function, &case).await
        }
        Command::RemoveCase { pr, function, case } => {
            crate::tests::remove_case(shared, &pr, &function, &case).await
        }
        Command::WriteCases { pr, function, ask } => {
            crate::tests::write_cases(shared, &pr, &function, ask).await
        }
        Command::GetDriver { pr, function } => crate::tests::driver(shared, &pr, &function).await,
        Command::RunCases { pr, scope, seen } => {
            crate::tests::run_cases(shared, &pr, scope, seen).await
        }
        Command::GetCockpit { pr } => crate::tests::cockpit(shared, &pr).await,
        Command::GetSystem { pr, side } => crate::tests::system(shared, &pr, side).await,
        Command::StartSystem {
            pr,
            side,
            recipe_hash,
            keep,
        } => crate::tests::start_system(shared, &pr, side, &recipe_hash, keep).await,
        Command::StopSystem { pr, side } => crate::tests::stop_system(shared, &pr, side).await,
        Command::RestartSystem {
            pr,
            side,
            recipe_hash,
        } => crate::tests::restart_system(shared, &pr, side, &recipe_hash).await,
        Command::SetSystemNetwork {
            pr,
            allowed,
            recipe_hash,
        } => crate::tests::set_system_network(shared, &pr, allowed, &recipe_hash).await,
        Command::GetSystemLogs {
            pr,
            side,
            process,
            lines,
        } => crate::tests::system_logs(shared, &pr, side, &process, lines).await,
        Command::WriteEndpoints { pr } => crate::tests::write_endpoints(shared, &pr).await,
        Command::FixSystem { pr } => crate::tests::fix_system(shared, &pr).await,
        Command::SendEndpoint { pr, side, endpoint } => {
            crate::tests::send_endpoint(shared, &pr, side, endpoint).await
        }
        Command::SaveScenario {
            pr,
            scenario,
            input,
        } => crate::tests::save_scenario(shared, &pr, &scenario, input).await,
        Command::ResetScenario { pr, scenario } => {
            crate::tests::reset_scenario(shared, &pr, &scenario).await
        }
        Command::RemoveScenario { pr, scenario } => {
            crate::tests::remove_scenario(shared, &pr, &scenario).await
        }
        Command::ApproveScenario { pr, scenario, hash } => {
            crate::tests::approve_scenario(shared, &pr, &scenario, &hash).await
        }
        Command::GetScenarioScript { pr, scenario } => {
            crate::tests::scenario_script(shared, &pr, &scenario).await
        }
        Command::WriteScenarios { pr, ask } => {
            crate::tests::write_scenarios(shared, &pr, ask).await
        }
        Command::SaveBench {
            pr,
            function,
            input,
        } => crate::tests::save_bench(shared, &pr, &function, input).await,
        Command::ResetBench { pr, function } => {
            crate::tests::reset_bench(shared, &pr, &function).await
        }
        Command::WriteBench { pr, function, ask } => {
            crate::tests::write_bench(shared, &pr, &function, ask).await
        }
        Command::SaveLoad { pr, load, input } => {
            crate::tests::save_load(shared, &pr, &load, input).await
        }
        Command::ResetLoad { pr, load } => crate::tests::reset_load(shared, &pr, &load).await,
        Command::RemoveLoad { pr, load } => crate::tests::remove_load(shared, &pr, &load).await,
        Command::WriteLoads { pr, ask } => crate::tests::write_loads(shared, &pr, ask).await,
        Command::AskCopilot { pr, item, ask } => {
            crate::tests::ask_copilot(shared, &pr, item, ask).await
        }
        Command::OpenMain { pr } => crate::tests::open_main(shared, &pr).await,
        Command::PrepareMain {
            pr,
            main_hash,
            approve,
        } => crate::tests::prepare_main(shared, &pr, &main_hash, approve).await,
        Command::RunCockpit {
            pr,
            scope,
            on_main,
            seen,
        } => crate::tests::run_cockpit(shared, &pr, scope, on_main, seen).await,
    }
}

fn key_error(e: ConfigKeyError) -> Outcome {
    let code = match e {
        ConfigKeyError::Unknown(_) => ErrorCode::UnknownConfigKey,
        ConfigKeyError::Invalid { .. } => ErrorCode::InvalidConfigValue,
    };
    Outcome::Err(ProtocolError::new(code, e.to_string()))
}

async fn open_in_editor(shared: &Shared, path: &str, line: Option<u32>) -> Outcome {
    let bad = |message: String| Outcome::Err(ProtocolError::new(ErrorCode::BadRequest, message));
    let file = match std::fs::canonicalize(path) {
        Ok(f) => f,
        Err(e) => return bad(format!("cannot open {path}: {e}")),
    };
    let root = std::fs::canonicalize(shared.paths.root())
        .unwrap_or_else(|_| shared.paths.root().to_path_buf());
    if !file.starts_with(&root) || !file.is_file() {
        return bad(format!(
            "only files inside {} can be opened in the editor",
            root.display()
        ));
    }
    let editor = shared.config.read().await.editor.clone();
    let argv = match clusia_core::editor_argv(&editor, &file.to_string_lossy(), line) {
        Ok(argv) => argv,
        Err(e) => {
            return Outcome::Err(ProtocolError::new(
                ErrorCode::InvalidConfigValue,
                e.to_string(),
            ));
        }
    };
    let spawner = shared.spawner.clone();
    let program = argv[0].clone();
    // Spawning waits briefly for the program to fail, which must not hold up the runtime.
    let started = tokio::task::spawn_blocking(move || spawner.spawn(&argv))
        .await
        .unwrap_or_else(|e| Err(std::io::Error::other(e)));
    match started {
        Ok(()) => Outcome::Ok(Reply::Ack),
        Err(e) => Outcome::Err(ProtocolError::new(
            ErrorCode::Internal,
            format!("could not open the file with {program}: {e}"),
        )),
    }
}

/// The setting that is also the login agent's `RunAtLoad`.
const START_AT_LOGIN: &str = "general.start_at_login";

/// Saves one setting. `general.start_at_login` must also go to the login agent, which
/// `login::set_start_at_login` does around this.
pub(crate) async fn set_config_value(shared: &Shared, key: String, raw: String) -> Outcome {
    let mut config = shared.config.write().await;
    let updated = match set_value(&config, &key, &raw) {
        Ok(c) => c,
        Err(e) => return key_error(e),
    };
    if let Err(e) = save_config(&shared.paths, &updated) {
        return Outcome::Err(ProtocolError::new(
            ErrorCode::Internal,
            format!("could not save config.toml: {e}"),
        ));
    }
    let rendered = get_value(&updated, &key).unwrap_or(raw);
    *config = updated;
    // A new host or sign-in method may change what the token resolves to; without a token
    // the loop would otherwise sit out its idle retry.
    let resync = key.starts_with("github.") || key == "lists.include_team_requests";
    shared.publish(
        topics::CONFIG,
        Event::ConfigChanged {
            key,
            value: rendered.clone(),
        },
    );
    if resync {
        shared.forget_token();
        shared.sync_now.notify_one();
    }
    Outcome::Ok(Reply::Value(rendered))
}

pub(crate) fn provider_error(e: ProviderError) -> Outcome {
    let code = match &e {
        ProviderError::Unauthorized => ErrorCode::Unauthorized,
        ProviderError::RateLimited { .. } => ErrorCode::RateLimited,
        ProviderError::NotFound(_) => ErrorCode::NotFound,
        ProviderError::Offline(_) => ErrorCode::Offline,
        ProviderError::LocalReview(_) => ErrorCode::InvalidState,
        ProviderError::Http { .. }
        | ProviderError::Decode(_)
        | ProviderError::GraphQl(_)
        | ProviderError::EmptyPayload(_) => ErrorCode::Upstream,
    };
    Outcome::Err(ProtocolError::new(code, e.to_string()))
}

pub(crate) fn no_token() -> Outcome {
    Outcome::Err(ProtocolError::new(ErrorCode::Unauthorized, sync::NO_TOKEN))
}

fn token_source(origin: TokenOrigin) -> TokenSource {
    match origin {
        TokenOrigin::Env => TokenSource::Env,
        TokenOrigin::GhCli => TokenSource::GhCli,
        TokenOrigin::Pat => TokenSource::Pat,
    }
}

async fn auth_status(shared: &Shared) -> AuthInfo {
    let missing = |error: String| AuthInfo {
        source: None,
        login: None,
        scopes: Vec::new(),
        error: Some(error),
    };
    match sync::github_client(shared).await {
        Ok(None) => missing(sync::NO_TOKEN.to_string()),
        Err(e) => missing(e.to_string()),
        Ok(Some(gh)) => {
            let source = Some(token_source(gh.token().origin));
            match gh.viewer().await {
                Ok(v) => AuthInfo {
                    source,
                    login: Some(v.login),
                    scopes: v.scopes,
                    error: None,
                },
                Err(e) => AuthInfo {
                    source,
                    login: None,
                    scopes: Vec::new(),
                    error: Some(e.to_string()),
                },
            }
        }
    }
}

async fn set_token(shared: &Shared, token: &str) -> Outcome {
    let token = token.trim();
    if token.is_empty() {
        return Outcome::Err(ProtocolError::new(
            ErrorCode::BadRequest,
            "the token is empty",
        ));
    }
    let host = shared.config.read().await.github.host.clone();
    if let Err(e) = shared.secrets.set(&host, token) {
        return Outcome::Err(ProtocolError::new(
            ErrorCode::Internal,
            format!("could not store the token: {e}"),
        ));
    }
    shared.forget_token();
    shared.sync_now.notify_one();
    Outcome::Ok(Reply::Ack)
}

async fn clear_token(shared: &Shared) -> Outcome {
    let host = shared.config.read().await.github.host.clone();
    match shared.secrets.delete(&host) {
        Ok(_) => {
            shared.forget_token();
            shared.sync_now.notify_one();
            Outcome::Ok(Reply::Ack)
        }
        Err(e) => Outcome::Err(ProtocolError::new(
            ErrorCode::Internal,
            format!("could not remove the token: {e}"),
        )),
    }
}
