use crate::common::agent::{ready, until, use_fake, watching};
use crate::common::review_world::{open, pr7, world};
use clusia_core::usage::{TokenCounts, TurnOrigin};
use clusia_harness::testkit::{Script, Turn};
use clusia_protocol::{Command, Event, Reply};

#[tokio::test]
async fn a_chat_turn_is_metered_with_what_its_harness_reported() {
    let w = world().await;
    let result = serde_json::json!({
        "type": "result", "subtype": "success", "is_error": false,
        "duration_ms": 5, "num_turns": 1, "result": "Fine.",
        "total_cost_usd": 0.25,
        "usage": {
            "input_tokens": 100,
            "output_tokens": 40,
            "cache_read_input_tokens": 9000,
            "cache_creation_input_tokens": 500,
        },
    });
    use_fake(&w, Script::one(Turn::lines(&[&result.to_string()]))).await;
    let mut c = w.daemon.client().await;
    open(&mut c).await;
    let mut watcher = watching(&w).await;

    c.request(Command::AgentSend {
        pr: pr7(),
        text: "What changed?".into(),
    })
    .await
    .unwrap();
    let events = until(&mut watcher, |e| matches!(e, Event::UsageChanged { .. })).await;
    assert!(
        events
            .iter()
            .any(|e| matches!(e, Event::UsageChanged { pr } if *pr == pr7()))
    );
    until(&mut watcher, ready).await;

    let Reply::Usage(summary) = c
        .request(Command::GetUsage { pr: Some(pr7()) })
        .await
        .unwrap()
    else {
        panic!("a usage summary");
    };
    let review = summary.review.expect("the review's turns");
    assert_eq!(review.turns.len(), 1);
    let turn = &review.turns[0];
    assert_eq!(turn.origin, TurnOrigin::Chat);
    assert_eq!(
        turn.tokens,
        Some(TokenCounts {
            input: 100,
            output: 40,
            cache_read: 9000,
            cache_write: 500,
        })
    );
    assert_eq!(turn.cost_usd, Some(0.25));
    assert_eq!(summary.last_7_days.turns, 1);
    assert_eq!(summary.this_week.turns, 1);
}

#[tokio::test]
async fn a_turn_whose_harness_reports_nothing_still_counts_as_a_turn() {
    let w = world().await;
    use_fake(&w, Script::one(Turn::answer("Fine."))).await;
    let mut c = w.daemon.client().await;
    open(&mut c).await;
    let mut watcher = watching(&w).await;
    c.request(Command::AgentSend {
        pr: pr7(),
        text: "What changed?".into(),
    })
    .await
    .unwrap();
    until(&mut watcher, |e| matches!(e, Event::UsageChanged { .. })).await;

    let Reply::Usage(summary) = c.request(Command::GetUsage { pr: None }).await.unwrap() else {
        panic!("a usage summary");
    };
    assert_eq!(summary.review, None);
    assert_eq!(summary.last_7_days.turns, 1);
    assert_eq!(summary.last_7_days.tokens_reported, 0);
    assert_eq!(summary.last_7_days.cost_reported, 0);
}
