//! The review lifecycle as daemon commands (spec §6).

use std::path::PathBuf;
use std::sync::Arc;

use clusia_core::{
    Activity, ActivityKind, Anchor, CheckRun, ChecksSummary, DraftKind, FileDiff, Origin,
    PrConversation, PrDetail, PrRef, Review, ReviewCache, ReviewEvent, ReviewState, Role, Side,
    ThreadRef, can_comment,
};
use clusia_git::{
    base_pin_ref, git, pin_commit, remove_worktree, repo_of_worktree, reviewed_ref, unpin,
};
use clusia_protocol::{
    AnchorInput, CachedReview, ErrorCode, Event, FileSummary, LoadStep, LoadStepKind, Outcome,
    ProtocolError, Reply, ReviewSummary, ReviewView, StepStatus, topics,
};
use clusia_store::{
    ReviewLoad, append_activity, delete_review, list_reviews, load_review, save_review,
};

use clusia_provider::GitHub;

use crate::handlers::{no_token, provider_error};
use crate::state::Shared;
use crate::sync::{github_client, now_unix};
use crate::{relocate, worktrees};

pub(crate) async fn lock(shared: &Shared, pr: &PrRef) -> tokio::sync::OwnedMutexGuard<()> {
    let mutex = {
        let mut locks = shared
            .review_locks
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        locks
            .entry(pr.clone())
            .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(())))
            .clone()
    };
    mutex.lock_owned().await
}

#[allow(clippy::result_large_err)] // `Outcome` is the handlers' error currency
pub(crate) fn save(shared: &Shared, review: &Review) -> Result<(), Outcome> {
    save_review(&shared.paths, review).map_err(|e| {
        Outcome::Err(ProtocolError::new(
            ErrorCode::Internal,
            format!("could not save the review: {e}"),
        ))
    })
}

pub(crate) fn record(
    shared: &Shared,
    kind: ActivityKind,
    pr: &PrRef,
    client: &str,
    url: Option<String>,
    note: Option<String>,
) {
    let activity = Activity {
        ts: now_unix(),
        kind,
        pr: pr.clone(),
        client: client.to_string(),
        url,
        note,
    };
    if let Err(e) = append_activity(&shared.paths, &activity) {
        tracing::warn!(error = %e, "cannot append to the activity log");
    }
}

pub(crate) fn announce(shared: &Shared, review: &Review) {
    shared.publish(
        topics::REVIEWS,
        Event::ReviewChanged {
            pr: review.pr.clone(),
            state: review.state,
            items: review.draft.items.len(),
        },
    );
    crate::agent::refresh_review_md(shared, review);
}

pub(crate) fn step(
    shared: &Shared,
    pr: &PrRef,
    step: LoadStepKind,
    status: StepStatus,
    message: Option<String>,
) {
    shared.publish(
        topics::REVIEWS,
        Event::LoadStep(LoadStep {
            pr: pr.clone(),
            step,
            status,
            message,
        }),
    );
}

pub(crate) fn invalid_state(message: impl Into<String>) -> Outcome {
    Outcome::Err(ProtocolError::new(ErrorCode::InvalidState, message))
}

pub(crate) async fn open(shared: &Arc<Shared>, client: &str, pr: &PrRef) -> Outcome {
    if pr.is_local() {
        return match crate::local::open(shared, pr).await {
            Ok((opened, detail)) => finish_open(shared, client, pr, None, opened, detail).await,
            Err(out) => out,
        };
    }
    let gh = match github_client(shared).await {
        Ok(Some(gh)) => gh,
        Ok(None) => return no_token(),
        Err(e) => return provider_error(e),
    };
    step(shared, pr, LoadStepKind::Repo, StepStatus::Running, None);
    let detail = match gh.get_pr(pr).await {
        Ok(d) => d,
        Err(e) => {
            step(
                shared,
                pr,
                LoadStepKind::Repo,
                StepStatus::Failed,
                Some(e.to_string()),
            );
            return provider_error(e);
        }
    };
    shared.touch(pr);
    let fast = unchanged_open(shared, &gh, pr, &detail).await;
    let (opened, detail) = match fast {
        Some(opened) => {
            step(
                shared,
                pr,
                LoadStepKind::Repo,
                StepStatus::Done,
                Some(opened.repo.display().to_string()),
            );
            step(
                shared,
                pr,
                LoadStepKind::Branch,
                StepStatus::Done,
                Some(opened.worktree.clone()),
            );
            step(
                shared,
                pr,
                LoadStepKind::Pr,
                StepStatus::Done,
                Some(format!("{} files", opened.files.len())),
            );
            (opened, detail)
        }
        None => match full_open(shared, &gh, pr, detail).await {
            Ok(x) => x,
            Err(out) => return out,
        },
    };
    finish_open(shared, client, pr, Some(&gh), opened, detail).await
}

/// Everything an open does once it has the checkout and the pull request: the stored review is
/// created or reopened, moved to the new head, saved, and handed to the agent and the checks.
/// `gh` is `None` for a local review, which has nothing on GitHub to ask.
async fn finish_open(
    shared: &Arc<Shared>,
    client: &str,
    pr: &PrRef,
    gh: Option<&GitHub>,
    opened: Opened,
    detail: PrDetail,
) -> Outcome {
    let Opened {
        worktree,
        repo,
        files,
        conversation,
        checks,
        check_runs,
        viewer,
        cache_saved,
    } = opened;

    let _guard = lock(shared, pr).await;
    let now = now_unix();
    let stored = match load_review(&shared.paths, pr) {
        Ok(ReviewLoad::Found(r)) => Some(r),
        Ok(ReviewLoad::Missing) => None,
        Ok(ReviewLoad::Quarantined { path, .. }) => {
            tracing::warn!(file = %path.display(), "review file was corrupt and has been set aside");
            crate::notifications::note_recovered(shared, &path);
            None
        }
        Err(e) => {
            return Outcome::Err(ProtocolError::new(
                ErrorCode::Internal,
                format!("cannot read the stored review for {pr}: {e}; it was left untouched"),
            ));
        }
    };
    // A publish that never got its answer may have reached GitHub: ask before reopening, so the
    // same review is never posted twice.
    // A local review is never published, so it has nothing on GitHub to settle.
    let stored = match (stored, gh) {
        (Some(mut r), Some(gh)) if r.state == clusia_core::ReviewState::Publishing => {
            match crate::publish::settle_interrupted(shared, gh, client, &mut r).await {
                Ok(true) => None,
                Ok(false) => Some(r),
                Err(out) => return out,
            }
        }
        (other, _) => other,
    };
    let mut review = match stored {
        Some(r) if !r.state.is_terminal() => r,
        _ => {
            record(shared, ActivityKind::ReviewOpened, pr, client, None, None);
            Review::new(
                pr.clone(),
                detail.summary.title.clone(),
                detail.base_sha.clone(),
                detail.head_sha.clone(),
                now,
            )
        }
    };
    if review.state == clusia_core::ReviewState::Publishing {
        let _ = review.apply(ReviewEvent::PublishFailed, now);
    }
    let mut round_at = None;
    if review.head_sha != detail.head_sha || review.base_sha != detail.base_sha {
        let head_changed = review.head_sha != detail.head_sha;
        let old_head = review.head_sha.clone();
        let before = crate::revalidate::snapshot(&review);
        let report =
            relocate::relocate_review(&mut review, &detail, &repo, Some(files.as_slice())).await;
        // A base that only moved ahead changes nothing for the draft: take it silently.
        if head_changed || report.moved + report.obsolete > 0 {
            let _ = review.apply(ReviewEvent::NewHead, now);
        }
        // A window waits for nothing: the round starts now.
        if head_changed {
            round_at = crate::revalidate::open_for_new_head(
                shared,
                &mut review,
                before,
                &old_head,
                report,
                true,
            )
            .await;
        }
        if report.moved + report.obsolete > 0 {
            let note = format!("{} moved, {} obsolete", report.moved, report.obsolete);
            record(
                shared,
                ActivityKind::ReviewOutdated,
                pr,
                "",
                None,
                Some(note),
            );
        }
    }
    review.title = detail.summary.title.clone();
    review.pr_state = clusia_core::PrState::of(detail.closed, detail.merged);
    if let Err(e) = review.apply(ReviewEvent::Reopen, now) {
        return invalid_state(e.to_string());
    }
    if let Err(out) = save(shared, &review) {
        return out;
    }
    let harness = shared.config.read().await.harness.clone();
    shared.sessions.repin(shared, pr, &harness).await;
    if let Err(e) = pin_commit(&repo, &reviewed_ref(pr.number), &review.head_sha).await {
        tracing::warn!(error = %e, pr = %pr, "cannot pin the reviewed commit");
    }
    announce(shared, &review);

    let role = role_of(viewer.as_deref(), &detail);
    crate::news::remember(
        shared,
        pr,
        &conversation,
        checks.as_ref(),
        viewer.as_deref(),
    );
    let cache = Arc::new(ReviewCache {
        pr: detail,
        files: files.to_vec(),
        conversation,
        checks,
        role,
        viewer,
        worktree: Some(worktree),
        check_runs,
        fetched_at: now,
    });
    if !cache_saved {
        // A failed write is logged; the copy in memory still serves this daemon.
        drop(shared.review_caches.put(pr, cache.clone()));
    }
    crate::agent::refresh_review_md(shared, &review);
    let (status, note) = crate::agent::on_open(shared, pr, &review.head_sha).await;
    // Read under the review lock `open` holds: a summary that is running now ends after the checks
    // have been told to wait for it.
    let summarizing = shared.sessions.summarizing(pr);
    let mut plan = crate::checks::on_open(shared, pr, &review.head_sha, summarizing).await;
    plan.diagrams = crate::diagrams::on_open(shared, pr, &review.head_sha, summarizing).await;
    if let Some(at) = round_at {
        crate::revalidate::reschedule(shared, pr, at);
        plan.revalidating = true;
    } else {
        plan.revalidating = crate::revalidate::run_on_open(shared, &review).await;
    }
    crate::revalidate::tell(shared, &review);
    let (status, note) = match crate::checks::note(summarizing, &plan) {
        Some(note) => (StepStatus::Done, note),
        None => (status, note),
    };
    step(shared, pr, LoadStepKind::Agent, status, Some(note));
    // The view owns its data: memory keeps the shared copy, the reply gets its own.
    Outcome::Ok(Reply::Review(Box::new(view_of(
        review,
        Arc::unwrap_or_clone(cache),
    ))))
}

/// What an open needs from the checkout and from GitHub, however it got them.
pub(crate) struct Opened {
    pub(crate) worktree: String,
    pub(crate) repo: PathBuf,
    pub(crate) files: Arc<Vec<FileDiff>>,
    pub(crate) conversation: PrConversation,
    pub(crate) checks: Option<ChecksSummary>,
    /// What `checks` counts, by name.
    pub(crate) check_runs: Vec<CheckRun>,
    pub(crate) viewer: Option<String>,
    /// The cache was already written, next to a worktree verified under the worktree lock.
    pub(crate) cache_saved: bool,
}

/// The open that skips git and the file list: the cached copy still describes this very pull
/// request (same head, base, state, title and draft flag) and its worktree is on that head.
/// Only the conversation and the checks, which change without a push, are read again. `None`
/// on any mismatch or error, so the caller takes the full path.
async fn unchanged_open(
    shared: &Shared,
    gh: &GitHub,
    pr: &PrRef,
    detail: &PrDetail,
) -> Option<Opened> {
    let cache = shared.review_caches.get(pr).await?;
    let before = &cache.pr;
    if before.head_sha != detail.head_sha
        || before.base_sha != detail.base_sha
        || before.base_ref != detail.base_ref
        || before.closed != detail.closed
        || before.merged != detail.merged
        || before.summary.title != detail.summary.title
        || before.summary.draft != detail.summary.draft
    {
        return None;
    }
    let worktree = shared.paths.worktree_for(pr);
    if cache.worktree.as_deref() != Some(worktree.to_string_lossy().as_ref()) {
        return None;
    }
    let repo = {
        let _serialized = shared.worktree_lock.lock().await;
        if !on_head(&worktree, &detail.head_sha).await {
            return None;
        }
        repo_of_worktree(&worktree).await.ok()?
    };
    let (conversation, check_runs) = tokio::join!(
        gh.get_conversation(pr),
        gh.get_check_runs(pr, &detail.head_sha)
    );
    let conversation = conversation
        .inspect_err(|e| tracing::warn!(error = %e, pr = %pr, "cannot read the conversation"))
        .ok()?;
    let check_runs = check_runs
        .inspect_err(|e| tracing::warn!(error = %e, pr = %pr, "cannot read the checks"))
        .ok();
    let checks = check_runs.as_deref().map(ChecksSummary::of);
    let check_runs = check_runs.unwrap_or_default();
    let viewer = match &cache.viewer {
        Some(v) => Some(v.clone()),
        None => gh.viewer_login().await.ok(),
    };
    let files = Arc::new(cache.files.clone());
    let fresh = ReviewCache {
        pr: detail.clone(),
        files: files.to_vec(),
        conversation: conversation.clone(),
        checks,
        role: role_of(viewer.as_deref(), detail),
        viewer: viewer.clone(),
        worktree: cache.worktree.clone(),
        check_runs: check_runs.clone(),
        fetched_at: now_unix(),
    };
    {
        // A full open in another window moves the worktree under this lock; the files kept here
        // are only written next to a worktree that is still on their head.
        let _serialized = shared.worktree_lock.lock().await;
        if !on_head(&worktree, &detail.head_sha).await {
            return None;
        }
        drop(shared.review_caches.put(pr, Arc::new(fresh)));
    }
    shared
        .files_cache
        .lock()
        .await
        .insert(pr.clone(), (detail.head_sha.clone(), files.clone()));
    Some(Opened {
        worktree: worktree.display().to_string(),
        repo,
        files,
        conversation,
        checks,
        check_runs,
        viewer,
        cache_saved: true,
    })
}

/// Whether `worktree` is a checkout whose `HEAD` is `head`.
async fn on_head(worktree: &std::path::Path, head: &str) -> bool {
    worktree.join(".git").exists()
        && git(worktree, &["rev-parse", "HEAD"])
            .await
            .is_ok_and(|found| found == head)
}

fn role_of(viewer: Option<&str>, detail: &PrDetail) -> Role {
    match viewer {
        Some(login) if login.eq_ignore_ascii_case(&detail.summary.author) => Role::Author,
        _ => Role::Reviewer,
    }
}

/// The open that fetches the pull request's head, checks it out and reads everything again.
#[allow(clippy::result_large_err)] // `Outcome` is the handlers' error currency
async fn full_open(
    shared: &Shared,
    gh: &GitHub,
    pr: &PrRef,
    mut detail: PrDetail,
) -> Result<(Opened, PrDetail), Outcome> {
    let checkout = {
        let _serialized = shared.worktree_lock.lock().await;
        worktrees::checkout(shared, pr, &detail).await
    };
    let (info, remote) = match checkout {
        Ok(x) => x,
        Err(e) => {
            step(
                shared,
                pr,
                LoadStepKind::Repo,
                StepStatus::Failed,
                Some(e.to_string()),
            );
            return Err(Outcome::Err(ProtocolError::new(
                ErrorCode::Git,
                e.to_string(),
            )));
        }
    };
    if info.head_sha != detail.head_sha {
        // A push landed between get_pr and the fetch; accept it only if GitHub now agrees.
        match gh.get_pr(pr).await {
            Ok(d) if d.head_sha == info.head_sha => detail = d,
            _ => {
                // A clone that fetches another repository's pull request also lands here.
                crate::worktrees::forget_clone(
                    shared,
                    &clusia_git::RepoId::new(
                        &shared.config.read().await.github.host,
                        &pr.owner,
                        &pr.repo,
                    ),
                );
                let msg = "the pull request changed while opening; try again";
                step(
                    shared,
                    pr,
                    LoadStepKind::Repo,
                    StepStatus::Failed,
                    Some(msg.into()),
                );
                return Err(Outcome::Err(ProtocolError::new(ErrorCode::Conflict, msg)));
            }
        }
    }
    step(
        shared,
        pr,
        LoadStepKind::Repo,
        StepStatus::Done,
        Some(info.clone.clone()),
    );
    step(
        shared,
        pr,
        LoadStepKind::Branch,
        StepStatus::Done,
        Some(info.path.clone()),
    );
    let repo = PathBuf::from(&info.clone);
    relocate::refresh_base(&repo, &remote, pr, &detail.base_ref).await;

    step(shared, pr, LoadStepKind::Pr, StepStatus::Running, None);
    let (files, conversation, check_runs) = tokio::join!(
        gh.get_files(pr),
        gh.get_conversation(pr),
        gh.get_check_runs(pr, &detail.head_sha),
    );
    let check_runs = check_runs
        .inspect_err(|e| tracing::warn!(error = %e, pr = %pr, "cannot read the checks"))
        .ok();
    let checks = check_runs.as_deref().map(ChecksSummary::of);
    let check_runs = check_runs.unwrap_or_default();
    let (files, conversation) = match files.and_then(|f| Ok((f, conversation?))) {
        Ok((f, c)) => (Arc::new(f), c),
        Err(e) => {
            step(
                shared,
                pr,
                LoadStepKind::Pr,
                StepStatus::Failed,
                Some(e.to_string()),
            );
            return Err(provider_error(e));
        }
    };
    shared
        .files_cache
        .lock()
        .await
        .insert(pr.clone(), (detail.head_sha.clone(), files.clone()));
    step(
        shared,
        pr,
        LoadStepKind::Pr,
        StepStatus::Done,
        Some(format!("{} files", files.len())),
    );

    let viewer = gh.viewer_login().await.ok();
    Ok((
        Opened {
            worktree: info.path,
            repo,
            files,
            conversation,
            checks,
            check_runs,
            viewer,
            cache_saved: false,
        },
        detail,
    ))
}

/// The view the window shows, from a review and what GitHub said about its pull request.
fn view_of(review: Review, cache: ReviewCache) -> ReviewView {
    ReviewView {
        review,
        pr: cache.pr,
        files: cache.files.iter().map(FileSummary::from).collect(),
        role: cache.role,
        worktree: cache.worktree,
        viewer: cache.viewer,
        checks: cache.checks,
        conversation: Some(cache.conversation),
        diff: cache.files,
    }
}

/// The review as the last successful open saw it; never touches the network.
pub(crate) async fn cached(shared: &Shared, pr: &PrRef) -> Outcome {
    let not_found = || {
        Outcome::Err(ProtocolError::new(
            ErrorCode::NotFound,
            format!("no cached copy of {pr}"),
        ))
    };
    let Some(cache) = shared.review_caches.get(pr).await else {
        return not_found();
    };
    // A review closed with an empty draft leaves no file but keeps its cache: it reopens as a
    // fresh review of the cached pull request.
    let review = match load_stored(shared, pr) {
        Ok(Some(r)) if !r.state.is_terminal() => r,
        Ok(_) => Review::new(
            pr.clone(),
            cache.pr.summary.title.clone(),
            cache.pr.base_sha.clone(),
            cache.pr.head_sha.clone(),
            cache.fetched_at,
        ),
        Err(out) => return out,
    };
    let fetched_at = cache.fetched_at;
    Outcome::Ok(Reply::Cached(Box::new(CachedReview {
        view: view_of(review, Arc::unwrap_or_clone(cache)),
        fetched_at,
    })))
}

/// Forgets the cached copy of `pr` (best effort): its review is gone.
pub(crate) fn drop_cache(shared: &Shared, pr: &PrRef) {
    // A failed removal is logged; memory already has no copy.
    drop(shared.review_caches.forget(pr));
    crate::checks::drop_results(shared, pr);
}

/// Loads the stored review; `Ok(None)` when there is none (or it was quarantined).
#[allow(clippy::result_large_err)] // `Outcome` is the handlers' error currency
pub(crate) fn load_stored(shared: &Shared, pr: &PrRef) -> Result<Option<Review>, Outcome> {
    match load_review(&shared.paths, pr) {
        Ok(ReviewLoad::Found(r)) => Ok(Some(r)),
        Ok(ReviewLoad::Missing) => Ok(None),
        Ok(ReviewLoad::Quarantined { path, .. }) => {
            tracing::warn!(file = %path.display(), "review file was corrupt and has been set aside");
            crate::notifications::note_recovered(shared, &path);
            Ok(None)
        }
        Err(e) => {
            tracing::warn!(error = %e, pr = %pr, "cannot read the review file");
            Err(Outcome::Err(ProtocolError::new(
                ErrorCode::Internal,
                format!("cannot read the stored review for {pr}"),
            )))
        }
    }
}

/// Loads the review a mutation command acts on; it must already exist.
#[allow(clippy::result_large_err)] // `Outcome` is the handlers' error currency
pub(crate) fn load_existing(shared: &Shared, pr: &PrRef) -> Result<Review, Outcome> {
    load_stored(shared, pr)?.ok_or_else(|| no_review(pr))
}

pub(crate) fn bad_request(message: impl Into<String>) -> Outcome {
    Outcome::Err(ProtocolError::new(ErrorCode::BadRequest, message))
}

fn no_review(pr: &PrRef) -> Outcome {
    invalid_state(format!("no review for {pr}; open it first"))
}

pub(crate) fn editable(review: &Review) -> bool {
    matches!(
        review.state,
        ReviewState::Active | ReviewState::Saved | ReviewState::Outdated | ReviewState::Revalidated
    )
}

/// PR files for `head`, from the cache or GitHub.
#[allow(clippy::result_large_err)] // `Outcome` is the handlers' error currency
pub(crate) async fn files_for(
    shared: &Shared,
    pr: &PrRef,
    head: &str,
) -> Result<Arc<Vec<FileDiff>>, Outcome> {
    if let Some((cached_head, files)) = shared.files_cache.lock().await.get(pr)
        && cached_head == head
    {
        return Ok(files.clone());
    }
    if pr.is_local() {
        return crate::local::files_at(shared, pr, head).await;
    }
    let gh = match github_client(shared).await {
        Ok(Some(gh)) => gh,
        Ok(None) => return Err(no_token()),
        Err(e) => return Err(provider_error(e)),
    };
    let files = Arc::new(gh.get_files(pr).await.map_err(provider_error)?);
    // GitHub lists the files of whatever the head is now. A push while they loaded would store
    // the new head's files under the old head, so the head is read again to prove it held.
    let current = gh.get_pr(pr).await.map_err(provider_error)?;
    if current.head_sha != head {
        return Err(Outcome::Err(ProtocolError::new(
            ErrorCode::Conflict,
            "the pull request changed while its files were loading; try again",
        )));
    }
    shared
        .files_cache
        .lock()
        .await
        .insert(pr.clone(), (head.to_string(), files.clone()));
    Ok(files)
}

#[allow(clippy::result_large_err)] // `Outcome` is the handlers' error currency
pub(crate) async fn resolve_anchor(
    shared: &Shared,
    review: &Review,
    input: AnchorInput,
) -> Result<Anchor, Outcome> {
    let files = files_for(shared, &review.pr, &review.head_sha).await?;
    let file = files.iter().find(|f| f.path == input.path).ok_or_else(|| {
        bad_request(format!(
            "{} is not changed in this pull request",
            input.path
        ))
    })?;
    let patch = file.patch.as_deref().ok_or_else(|| {
        bad_request(format!(
            "{} has no diff to comment on (binary or too large)",
            input.path
        ))
    })?;
    for line in [input.start_line, Some(input.line)].into_iter().flatten() {
        if !can_comment(patch, input.side, line) {
            return Err(bad_request(format!(
                "line {line} of {} is not part of this pull request's diff",
                input.path
            )));
        }
    }
    let commit = match input.side {
        Side::Right => review.head_sha.clone(),
        Side::Left => review.base_sha.clone(),
    };
    let anchor = Anchor {
        path: input.path,
        line: input.line,
        start_line: input.start_line,
        side: input.side,
        commit,
    };
    // Every line of a range must be commentable: GitHub rejects ranges that span two hunks.
    if let Some(start) = anchor.start_line
        && start <= anchor.line
        && !relocate::fits_diff(&files, &anchor)
    {
        return Err(bad_request(format!(
            "lines {start}-{} of {} are not one continuous part of this pull request's diff",
            anchor.line, anchor.path
        )));
    }
    Ok(anchor)
}

pub(crate) async fn get(shared: &Shared, pr: &PrRef) -> Outcome {
    match load_existing(shared, pr) {
        Ok(r) => Outcome::Ok(Reply::ReviewFile(Box::new(r))),
        Err(out) => out,
    }
}

/// What a new draft item says; `add_item_as` adds it for whoever wrote it.
pub(crate) struct NewItem<'a> {
    pub kind: DraftKind,
    pub anchor: Option<AnchorInput>,
    pub thread: Option<ThreadRef>,
    pub body: &'a str,
}

pub(crate) async fn add_item(
    shared: &Shared,
    client: &str,
    pr: &PrRef,
    kind: DraftKind,
    anchor: Option<AnchorInput>,
    thread: Option<ThreadRef>,
    body: &str,
) -> Outcome {
    let item = NewItem {
        kind,
        anchor,
        thread,
        body,
    };
    add_item_as(shared, client, pr, Origin::Human, item).await
}

pub(crate) async fn add_item_as(
    shared: &Shared,
    client: &str,
    pr: &PrRef,
    origin: Origin,
    new: NewItem<'_>,
) -> Outcome {
    let _guard = lock(shared, pr).await;
    add_item_locked(shared, client, pr, origin, new).await
}

/// [`add_item_as`] for a caller that already holds the review lock.
pub(crate) async fn add_item_locked(
    shared: &Shared,
    client: &str,
    pr: &PrRef,
    origin: Origin,
    new: NewItem<'_>,
) -> Outcome {
    let NewItem {
        kind,
        anchor,
        thread,
        body,
    } = new;
    let mut review = match load_existing(shared, pr) {
        Ok(r) => r,
        Err(out) => return out,
    };
    if !editable(&review) {
        return invalid_state(format!(
            "the review of {pr} is {:?}; open it again",
            review.state
        ));
    }
    let anchor = match anchor {
        Some(input) => match resolve_anchor(shared, &review, input).await {
            Ok(a) => Some(a),
            Err(out) => return out,
        },
        None => None,
    };
    let now = now_unix();
    let item = match review.draft.add_as(origin, kind, anchor, thread, body, now) {
        Ok(item) => item.clone(),
        Err(e) => return bad_request(e.to_string()),
    };
    review.updated_at = now;
    if let Err(out) = save(shared, &review) {
        return out;
    }
    record(shared, ActivityKind::ItemAdded, pr, client, None, None);
    announce(shared, &review);
    Outcome::Ok(Reply::DraftItem(item))
}

pub(crate) async fn update_item(shared: &Shared, pr: &PrRef, id: &str, body: &str) -> Outcome {
    let _guard = lock(shared, pr).await;
    let mut review = match load_existing(shared, pr) {
        Ok(r) => r,
        Err(out) => return out,
    };
    if !editable(&review) {
        return invalid_state(format!(
            "the review of {pr} is {:?}; open it again",
            review.state
        ));
    }
    if let Err(e) = review.draft.update_body(id, body) {
        return bad_request(e.to_string());
    }
    review.updated_at = now_unix();
    if let Err(out) = save(shared, &review) {
        return out;
    }
    announce(shared, &review);
    match review.draft.get(id) {
        Some(item) => Outcome::Ok(Reply::DraftItem(item.clone())),
        None => bad_request(format!("there is no draft item {id}")),
    }
}

pub(crate) async fn remove_item(shared: &Shared, pr: &PrRef, id: &str) -> Outcome {
    let _guard = lock(shared, pr).await;
    let mut review = match load_existing(shared, pr) {
        Ok(r) => r,
        Err(out) => return out,
    };
    if !editable(&review) {
        return invalid_state(format!(
            "the review of {pr} is {:?}; open it again",
            review.state
        ));
    }
    if let Err(e) = review.draft.remove(id) {
        return bad_request(e.to_string());
    }
    review.removed.remove(id);
    review.updated_at = now_unix();
    if let Err(out) = save(shared, &review) {
        return out;
    }
    announce(shared, &review);
    Outcome::Ok(Reply::Ack)
}

pub(crate) async fn close(shared: &Shared, client: &str, pr: &PrRef) -> Outcome {
    match leave(shared, client, pr, false).await {
        Ok(_) => Outcome::Ok(Reply::Ack),
        Err(out) => out,
    }
}

/// Closes the review like `close`, unless its draft has items: `Ok(true)` when it closed (or
/// there was nothing to close). The draft is read under the review lock, so an item added
/// meanwhile keeps the review.
#[allow(clippy::result_large_err)] // `Outcome` is the handlers' error currency
pub(crate) async fn close_if_empty(
    shared: &Shared,
    client: &str,
    pr: &PrRef,
) -> Result<bool, Outcome> {
    leave(shared, client, pr, true).await
}

#[allow(clippy::result_large_err)] // `Outcome` is the handlers' error currency
async fn leave(
    shared: &Shared,
    client: &str,
    pr: &PrRef,
    only_empty: bool,
) -> Result<bool, Outcome> {
    let guard = lock(shared, pr).await;
    let Some(mut review) = load_stored(shared, pr)? else {
        return Ok(true);
    };
    if only_empty && !review.draft.is_empty() {
        return Ok(false);
    }
    if review.state != ReviewState::Active {
        return Ok(true);
    }
    if review.draft.is_empty() {
        if let Err(e) = delete_review(&shared.paths, pr) {
            return Err(Outcome::Err(ProtocolError::new(
                ErrorCode::Internal,
                format!("could not delete the review file: {e}"),
            )));
        }
        shared.sessions.cancel_ended(shared, pr);
        crate::agent::forget(shared, pr);
        // Out of the lock, the stopped turn can finish; then the session slot goes and the
        // windows hear it ended.
        drop(guard);
        crate::agent::stop(shared, pr).await;
        return Ok(true);
    }
    if let Err(e) = review.apply(ReviewEvent::Leave, now_unix()) {
        return Err(invalid_state(e.to_string()));
    }
    save(shared, &review)?;
    record(shared, ActivityKind::ReviewSaved, pr, client, None, None);
    announce(shared, &review);
    // Out of the lock: a run that is finishing needs it to store its result.
    drop(guard);
    crate::checks::stop_all(shared, pr, crate::turns::Why::User).await;
    crate::diagrams::stop_all(shared, pr, crate::turns::Why::User).await;
    crate::story::stop_all(shared, pr, crate::turns::Why::User).await;
    crate::tests::stop_all(shared, pr, crate::turns::Why::User).await;
    shared.sessions.close_review(shared, pr).await;
    Ok(true)
}

/// Removes Clúsia's worktree and pins for `pr` (best effort).
pub(crate) async fn cleanup_checkout(shared: &Shared, pr: &PrRef) {
    let path = shared.paths.worktree_for(pr);
    let _serialized = shared.worktree_lock.lock().await;
    // Main's worktree is found through the pull request's, which goes next.
    crate::tests::remove_main(shared, pr).await;
    if let Ok(repo) = repo_of_worktree(&path).await {
        let _ = unpin(&repo, &reviewed_ref(pr.number)).await;
        let _ = unpin(&repo, &base_pin_ref(pr.number)).await;
        let _ = clusia_git::unpin_diagrams(&repo, pr.number).await;
        let _ = clusia_git::unpin_stories(&repo, pr.number).await;
        if let Err(e) = remove_worktree(&repo, &path).await {
            tracing::warn!(error = %e, "cannot remove the worktree");
        }
    } else if path.exists() {
        let _ = tokio::fs::remove_dir_all(&path).await;
    }
    crate::tests::after_checkout_removed(shared, pr).await;
}

pub(crate) async fn discard(shared: &Shared, client: &str, pr: &PrRef) -> Outcome {
    // A discard that will be refused must not end the agent. Checked without the lock, which a
    // running turn may be waiting for, and again under it below.
    match load_existing(shared, pr) {
        Ok(review) => {
            if let Err(e) = review.state.apply(ReviewEvent::Discard) {
                return invalid_state(e.to_string());
            }
        }
        Err(out) => return out,
    }
    crate::agent::stop(shared, pr).await;
    let _guard = lock(shared, pr).await;
    let mut review = match load_existing(shared, pr) {
        Ok(r) => r,
        Err(out) => return out,
    };
    if let Err(e) = review.apply(ReviewEvent::Discard, now_unix()) {
        return invalid_state(e.to_string());
    }
    if let Err(e) = delete_review(&shared.paths, pr) {
        return Outcome::Err(ProtocolError::new(
            ErrorCode::Internal,
            format!("could not delete the review file: {e}"),
        ));
    }
    drop_cache(shared, pr);
    crate::agent::forget(shared, pr);
    crate::agent::forget_checks(shared, pr);
    cleanup_checkout(shared, pr).await;
    record(
        shared,
        ActivityKind::ReviewDiscarded,
        pr,
        client,
        None,
        None,
    );
    review.draft.items.clear();
    announce(shared, &review);
    Outcome::Ok(Reply::Ack)
}

pub(crate) async fn list(shared: &Shared) -> Outcome {
    match list_reviews(&shared.paths) {
        Ok(reviews) => Outcome::Ok(Reply::Reviews(
            reviews
                .into_iter()
                .filter(|r| !r.state.is_terminal())
                .map(|r| ReviewSummary {
                    pr: r.pr,
                    title: r.title,
                    state: r.state,
                    items: r.draft.items.len(),
                    updated_at: r.updated_at,
                })
                .collect(),
        )),
        Err(e) => Outcome::Err(ProtocolError::new(
            ErrorCode::Internal,
            format!("cannot list reviews: {e}"),
        )),
    }
}

pub(crate) async fn diff(shared: &Shared, pr: &PrRef) -> Outcome {
    if pr.is_local() {
        return crate::local::diff(shared, pr).await;
    }
    let gh = match github_client(shared).await {
        Ok(Some(gh)) => gh,
        Ok(None) => return no_token(),
        Err(e) => return provider_error(e),
    };
    let head = match gh.get_pr(pr).await {
        Ok(d) => d.head_sha,
        Err(e) => return provider_error(e),
    };
    match gh.get_files(pr).await {
        Ok(files) => {
            shared
                .files_cache
                .lock()
                .await
                .insert(pr.clone(), (head, Arc::new(files.clone())));
            Outcome::Ok(Reply::Diff(files))
        }
        Err(e) => provider_error(e),
    }
}

pub(crate) async fn conversation(shared: &Shared, pr: &PrRef) -> Outcome {
    // A local review has nobody else's comments: only the reviewer's own draft.
    if pr.is_local() {
        return Outcome::Ok(Reply::Conversation(PrConversation::default()));
    }
    let gh = match github_client(shared).await {
        Ok(Some(gh)) => gh,
        Ok(None) => return no_token(),
        Err(e) => return provider_error(e),
    };
    match gh.get_conversation(pr).await {
        Ok(c) => Outcome::Ok(Reply::Conversation(c)),
        Err(e) => provider_error(e),
    }
}
