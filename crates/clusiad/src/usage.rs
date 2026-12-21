//! The usage meter: every agent turn that started is written to `usage.jsonl` with what its
//! harness said it spent, and `GetUsage` adds them up per review and per week.

use std::io;

use clusia_core::config::HarnessKind;
use clusia_core::usage::{TurnOrigin, TurnUsage, UsageRecord, summarize};
use clusia_core::{Paths, PrRef};
use clusia_protocol::{ErrorCode, Event, Outcome, ProtocolError, Reply, topics};
use clusia_store::{append_usage, read_usage};

use crate::activity::local_offset_secs;
use crate::state::Shared;
use crate::sync::now_unix;

/// Writes down one turn of `pr` and tells the window and the tray. A write that fails is
/// logged: the turn itself already ended and is not failed for it.
pub(crate) async fn record(
    shared: &Shared,
    pr: &PrRef,
    turn: u64,
    origin: TurnOrigin,
    agent: HarnessKind,
    usage: TurnUsage,
) {
    let record = UsageRecord {
        at: now_unix(),
        pr: pr.clone(),
        turn,
        origin,
        agent,
        tokens: usage.tokens,
        cost_usd: usage.cost_usd,
    };
    let paths = shared.paths.clone();
    let written = tokio::task::spawn_blocking(move || append_usage(&paths, &record))
        .await
        .unwrap_or_else(|e| Err(io::Error::other(e)));
    match written {
        Ok(()) => {
            let event = Event::UsageChanged { pr: pr.clone() };
            shared.publish(topics::AGENT, event.clone());
            shared.publish(topics::TRAY, event);
        }
        Err(e) => tracing::warn!(pr = %pr, turn, error = %e, "cannot write the usage of a turn"),
    }
}

/// The log, read on a blocking thread: a whole-file scan that grows with use.
async fn read_off_thread(paths: &Paths) -> io::Result<(Vec<UsageRecord>, usize)> {
    let paths = paths.clone();
    tokio::task::spawn_blocking(move || read_usage(&paths))
        .await
        .unwrap_or_else(|e| Err(io::Error::other(e)))
}

/// The week, and `pr`'s turns when one is named.
pub(crate) async fn summary(shared: &Shared, pr: Option<&PrRef>) -> Outcome {
    match read_off_thread(&shared.paths).await {
        Ok((records, skipped)) => {
            if skipped > 0 {
                tracing::debug!(skipped, "ignored unreadable usage lines");
            }
            let now = now_unix();
            Outcome::Ok(Reply::Usage(summarize(
                &records,
                pr,
                now,
                local_offset_secs(now),
            )))
        }
        Err(e) => Outcome::Err(ProtocolError::new(
            ErrorCode::Internal,
            format!("cannot read the usage log: {e}"),
        )),
    }
}
