//! *Look here first*: the changes of an opened review ranked by risk, from the cached diff and
//! conversation, the stored check findings and the call graph's callers. No agent turn.

use std::sync::Arc;
use std::time::Duration;

use clusia_calls::{ChangeKind, INDEX_BUDGET_SECS, caller_counts};
use clusia_core::PrRef;
use clusia_core::look::{CallersState, ChangedSpan, LookInput, look_first};
use clusia_protocol::{CallsIndexState, ErrorCode, Outcome, ProtocolError, Reply};

use crate::calls::{Built, ensure_index, wait_ready};
use crate::state::Shared;

/// How long a `wait` asks the call graph to be ready, past its own budget.
const WAIT_SLACK: Duration = Duration::from_secs(2);

pub(crate) async fn get(shared: &Arc<Shared>, pr: &PrRef, wait: bool) -> Outcome {
    let Some(cache) = shared.review_caches.get(pr).await else {
        return Outcome::Err(ProtocolError::new(
            ErrorCode::NotFound,
            format!("{pr} has not been opened; open it first"),
        ));
    };
    let findings = crate::checks::open_findings(shared, pr, &cache.pr.head_sha);
    let (built, callers) = call_graph(shared, pr, &cache.pr.head_sha, wait).await;
    let page = tokio::task::spawn_blocking(move || {
        let functions = built.as_deref().map(changed_spans).unwrap_or_default();
        look_first(&LookInput {
            files: &cache.files,
            threads: &cache.conversation.review_threads,
            findings: &findings,
            functions: &functions,
            callers,
        })
    })
    .await;
    match page {
        Ok(page) => Outcome::Ok(Reply::LookFirst(page)),
        Err(e) => {
            tracing::warn!(error = %e, pr = %pr, "look here first could not be ranked");
            Outcome::Err(ProtocolError::new(
                ErrorCode::Internal,
                "the changes could not be ranked",
            ))
        }
    }
}

/// The call graph of `head` when it is ready (or, with `wait`, once it is), and whether
/// callers can be counted.
async fn call_graph(
    shared: &Arc<Shared>,
    pr: &PrRef,
    head: &str,
    wait: bool,
) -> (Option<Arc<Built>>, CallersState) {
    let state = ensure_index(shared, pr).await;
    let built = match &state {
        CallsIndexState::Ready { commit, .. } if commit == head => shared.indexes.ready(pr, commit),
        CallsIndexState::Failed { .. } => return (None, CallersState::Unavailable),
        CallsIndexState::Ready { .. } | CallsIndexState::Idle | CallsIndexState::Building => {
            if wait {
                let limit = Duration::from_secs(INDEX_BUDGET_SECS) + WAIT_SLACK;
                wait_ready(shared, pr, head, limit).await
            } else {
                None
            }
        }
    };
    match built {
        Some(built) => (Some(built), CallersState::Counted),
        None => (None, CallersState::Pending),
    }
}

/// The changed functions at head with their callers.
fn changed_spans(built: &Built) -> Vec<ChangedSpan> {
    let counts = caller_counts(&built.resolved);
    built
        .changed
        .iter()
        .filter(|c| c.kind != ChangeKind::Removed)
        .filter_map(|c| {
            let (f, at_head) = built.locate(&c.id.0)?;
            at_head.then(|| ChangedSpan {
                path: f.path.clone(),
                start_line: f.start_line,
                end_line: f.end_line,
                callers: counts.get(&f.id).copied().unwrap_or(0),
                signature_changed: c.kind == ChangeKind::Signature,
            })
        })
        .collect()
}
