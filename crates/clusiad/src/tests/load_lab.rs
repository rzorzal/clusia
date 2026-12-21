//! The load tests' storage, edits, view and turn, on a review whose recipe has `[system]` and
//! whose endpoints file lists one changed endpoint.

use clusia_core::cockpit::ItemSupport;
use clusia_core::load::{LoadAsk, LoadInput, LoadMode, LoadView, NO_ENDPOINTS_FOR_LOAD};
use clusia_harness::testkit::{Turn, endpoints_block};
use clusia_protocol::{Outcome, Reply};
use serde_json::json;

use super::cockpit_lab::cockpit_of;
use super::lab::{Lab, pr, refused, settled};
use super::loads::{LOAD_FOLDER_REFUSED, remove_load, reset_load, save_load, write_loads};
use super::scenarios::read;
use super::system_lab::{Spec, build, system_recipe, valid_endpoint};

fn load_block(json: serde_json::Value) -> String {
    format!("```clusia-load\n{json}\n```")
}

fn good_block() -> serde_json::Value {
    json!({
        "endpoint": "POST /widgets",
        "title": "Create widgets under load",
        "headers": {"content-type": "application/json"},
        "body": "{\"name\": \"{{name}}\"}",
        "inputs": [{"name": "name", "label": "Widget name", "kind": "string", "default": "gear"}]
    })
}

async fn load_lab(turns: Vec<Turn>, endpoints: bool) -> Lab {
    let mut spec = Spec::new(system_recipe());
    if endpoints {
        spec.endpoints = Some(endpoints_block(json!({ "endpoints": [valid_endpoint()] })));
    }
    spec.turns = turns;
    build(spec, |_, _| {}).await.0
}

async fn loads(lab: &Lab) -> Vec<LoadView> {
    read(&lab.shared, &pr(7)).await.view.loads
}

/// A lab whose load turn wrote `good_block()`.
async fn written_lab() -> Lab {
    let turn = Turn::answer_blocks("One load test.", &[load_block(good_block())]);
    let lab = load_lab(vec![turn], true).await;
    let out = write_loads(&lab.shared, &pr(7), LoadAsk::Fresh).await;
    assert!(matches!(out, Outcome::Ok(Reply::Ack)), "{out:?}");
    settled(&lab, 7).await;
    lab
}

#[tokio::test]
async fn write_loads_writes_one_item_per_endpoint() {
    let lab = written_lab().await;
    let view = read(&lab.shared, &pr(7)).await.view;
    assert_eq!(view.failed, None);
    assert_eq!(view.loads.len(), 1);
    let item = &view.loads[0];
    assert_eq!(item.slug, "create-widgets-under-load");
    assert_eq!(item.endpoint, "POST /widgets");
    assert_eq!(item.path, "/widgets");
    assert_eq!(item.port, "api");
    assert_eq!(item.mode, LoadMode::Closed);
    assert_eq!(
        (item.connections, item.secs, item.warmup_secs, item.rounds),
        (10, 15, 3, 3)
    );
    assert_eq!(item.support, ItemSupport::Ready);
    assert_eq!(item.status, "not run");
    assert_eq!(item.inputs[0].value, "gear");
    let file = lab
        .worktree(7)
        .join(".clusia/load/create-widgets-under-load/load.toml");
    assert!(std::fs::read_to_string(file).unwrap().contains("POST"));
}

#[tokio::test]
async fn load_items_are_read_checked_and_shown() {
    let lab = written_lab().await;
    // A hand edit that breaks a check shows the item as unusable, with the reason as text.
    let file = lab
        .worktree(7)
        .join(".clusia/load/create-widgets-under-load/load.toml");
    let text = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, text.replace("connections = 10", "connections = 900")).unwrap();
    let item = loads(&lab).await.remove(0);
    assert_eq!(
        item.support,
        ItemSupport::Unsupported {
            reason: "connections must be between 1 and 256".into()
        }
    );
}

#[tokio::test]
async fn a_symlinked_load_file_is_refused() {
    let lab = written_lab().await;
    let dir = lab
        .worktree(7)
        .join(".clusia/load/create-widgets-under-load");
    let file = dir.join("load.toml");
    let elsewhere = lab.worktree(7).join("elsewhere.toml");
    std::fs::rename(&file, &elsewhere).unwrap();
    std::os::unix::fs::symlink(&elsewhere, &file).unwrap();
    let item = loads(&lab).await.remove(0);
    assert_eq!(
        item.support,
        ItemSupport::Unsupported {
            reason: LOAD_FOLDER_REFUSED.into()
        }
    );
}

#[tokio::test]
async fn save_load_checks_values_and_caps() {
    let lab = written_lab().await;
    let slug = "create-widgets-under-load";
    let too_many = LoadInput {
        connections: Some(257),
        ..LoadInput::default()
    };
    match save_load(&lab.shared, &pr(7), slug, too_many).await {
        Outcome::Err(e) => assert!(e.message.contains("connections"), "{}", e.message),
        other => panic!("not refused: {other:?}"),
    }
    let unknown = LoadInput {
        values: [("who".to_string(), "x".to_string())].into(),
        ..LoadInput::default()
    };
    assert!(matches!(
        save_load(&lab.shared, &pr(7), slug, unknown).await,
        Outcome::Err(_)
    ));
    let crlf = LoadInput {
        values: [("name".to_string(), "a\r\nhost: evil".to_string())].into(),
        ..LoadInput::default()
    };
    assert!(matches!(
        save_load(&lab.shared, &pr(7), slug, crlf).await,
        Outcome::Err(_)
    ));
    let before = loads(&lab).await.remove(0);
    let edits = LoadInput {
        values: [("name".to_string(), "sprocket".to_string())].into(),
        mode: Some(LoadMode::Open { rate: 200 }),
        rounds: Some(5),
        ..LoadInput::default()
    };
    let view = cockpit_of(save_load(&lab.shared, &pr(7), slug, edits).await);
    let item = &view.loads[0];
    assert!(item.edited);
    assert_eq!(item.mode, LoadMode::Open { rate: 200 });
    assert_eq!(item.rounds, 5);
    assert_eq!(item.inputs[0].value, "sprocket");
    assert!(item.inputs[0].edited);
    assert_ne!(item.input_hash, before.input_hash);
    assert_ne!(item.hash, before.hash);
}

#[tokio::test]
async fn reset_and_remove_load() {
    let lab = written_lab().await;
    let slug = "create-widgets-under-load";
    let edits = LoadInput {
        connections: Some(2),
        ..LoadInput::default()
    };
    cockpit_of(save_load(&lab.shared, &pr(7), slug, edits).await);
    let view = cockpit_of(reset_load(&lab.shared, &pr(7), slug).await);
    assert!(!view.loads[0].edited);
    assert_eq!(view.loads[0].connections, 10);
    let view = cockpit_of(remove_load(&lab.shared, &pr(7), slug).await);
    assert!(view.loads.is_empty());
    assert!(!lab.worktree(7).join(".clusia/load").join(slug).exists());
    assert!(refused(remove_load(&lab.shared, &pr(7), slug).await).contains("No load test"));
    assert!(matches!(
        remove_load(&lab.shared, &pr(7), "../x").await,
        Outcome::Err(_)
    ));
    assert!(matches!(
        remove_load(&lab.shared, &pr(9), slug).await,
        Outcome::Err(_)
    ));
}

#[tokio::test]
async fn a_hostile_load_block_is_dropped_with_its_reason() {
    let hostile = json!({
        "endpoint": "POST /widgets",
        "title": "Hostile",
        "headers": {"host": "evil.example"}
    });
    let other = json!({"endpoint": "DELETE /everything", "title": "Not asked"});
    let turn = Turn::answer_blocks("Two load tests.", &[load_block(hostile), load_block(other)]);
    let lab = load_lab(vec![turn], true).await;
    let out = write_loads(&lab.shared, &pr(7), LoadAsk::Fresh).await;
    assert!(matches!(out, Outcome::Ok(Reply::Ack)));
    settled(&lab, 7).await;
    let view = read(&lab.shared, &pr(7)).await.view;
    assert!(view.loads.is_empty());
    let failed = view.failed.unwrap();
    assert!(failed.contains("host"), "{failed}");
    assert!(
        failed.contains("DELETE /everything was not asked for"),
        "{failed}"
    );
    assert!(!lab.worktree(7).join(".clusia/load").exists());
}

#[tokio::test]
async fn an_endpoint_copied_with_its_listed_line_is_still_written() {
    let block = json!({
        "endpoint": "POST /widgets on api: widgets are now created in one batch",
        "title": "Create widgets under load"
    });
    let turn = Turn::answer_blocks("One load test.", &[load_block(block)]);
    let lab = load_lab(vec![turn], true).await;
    let out = write_loads(&lab.shared, &pr(7), LoadAsk::Fresh).await;
    assert!(matches!(out, Outcome::Ok(Reply::Ack)));
    settled(&lab, 7).await;
    let view = read(&lab.shared, &pr(7)).await.view;
    assert_eq!(view.loads.len(), 1, "{:?}", view.failed);
    assert_eq!(view.loads[0].endpoint, "POST /widgets");
}

#[tokio::test]
async fn write_loads_needs_the_endpoints() {
    let lab = load_lab(vec![], false).await;
    assert_eq!(
        refused(write_loads(&lab.shared, &pr(7), LoadAsk::Fresh).await),
        NO_ENDPOINTS_FOR_LOAD
    );
    let lab = written_lab().await;
    assert_eq!(
        refused(write_loads(&lab.shared, &pr(7), LoadAsk::Fresh).await),
        "Every changed endpoint has a load test"
    );
}
