//! Look here first: an opened review's changes ranked from what the daemon already has.

use crate::common::review_world::{open, pr7, world};
use clusia_core::look::{CallersState, LineSpan, LookFirst, Reason};
use clusia_protocol::{ClientError, Command, ErrorCode, Reply};

#[tokio::test]
async fn an_opened_review_ranks_its_changes_with_reasons_and_a_reading_time() {
    let w = world().await;
    let mut c = w.daemon.client().await;
    open(&mut c).await;
    let page = match c
        .request(Command::GetLookFirst {
            pr: pr7(),
            wait: true,
        })
        .await
        .unwrap()
    {
        Reply::LookFirst(page) => page,
        other => panic!("expected LookFirst, got {other:?}"),
    };
    let LookFirst {
        ranked,
        skim,
        minutes,
        callers,
        ..
    } = page;
    assert_eq!(ranked.len(), 1);
    assert_eq!(ranked[0].path, "feature.txt");
    assert_eq!(ranked[0].lines, Some(LineSpan { start: 1, end: 3 }));
    assert_eq!(ranked[0].reasons, vec![Reason::Lines { lines: 3 }]);
    assert!(skim.is_empty());
    assert_eq!(minutes, 1);
    assert_eq!(callers, CallersState::Counted);
    w.daemon.stop().await;
}

#[tokio::test]
async fn a_review_that_was_never_opened_has_no_page() {
    let w = world().await;
    let mut c = w.daemon.client().await;
    match c
        .request(Command::GetLookFirst {
            pr: pr7(),
            wait: false,
        })
        .await
    {
        Err(ClientError::Server(e)) => assert_eq!(e.code, ErrorCode::NotFound, "{e:?}"),
        other => panic!("expected an error, got {other:?}"),
    }
    w.daemon.stop().await;
}
