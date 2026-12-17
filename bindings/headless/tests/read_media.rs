//! Independent-writer checks from the committed project/media rows.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod common;
use common::*;
use serde_json::{Value, json};

/// What an agent uses instead of the editor's `command` (`agent.editorOnly` in `kit.json`).
fn kept_way(command: &str) -> String {
    let manifest: Value = serde_json::from_str(include_str!("../../../kit.json")).unwrap();
    manifest["agent"]["editorOnly"]
        .get(command)
        .or_else(|| manifest["agent"]["editorOnly"].get(format!("{}.*", command.split('.').next().unwrap_or_default())))
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| panic!("{command} is not the editor's"))
        .to_owned()
}

/// An agent's `film_run` of `input`, naming the editor's `command`, is refused as the editor's
/// command, the refusal names the kept way, and the file is as it was.
async fn assert_refused_to_the_agent(f: &Fixture, command: &str, input: Value) {
    let before = std::fs::read(f.file()).unwrap();
    let refused = f.refused("run", input).await;
    assert_eq!(refused["error"]["code"], "unknown-command", "{command}: {refused}");
    let instead: String = kept_way(command).chars().take(40).collect();
    assert!(refused["error"]["message"].as_str().unwrap_or_default().contains(&instead), "{command}: {refused}");
    assert_eq!(std::fs::read(f.file()).unwrap(), before, "{command}: the refused call changed the file");
}

/// An agent's patch of `command` on a basis another program has since changed, in a field the
/// patch supplies or in another one, is refused to the agent, and the file stays as it was.
async fn patch_case(command: &str, mine: Value, related: Value, unrelated: Value) {
    for same_field in [true, false] {
        let f = Fixture::new(2);
        let (_, basis) = f.inspect().await;
        f.colleague(&[(command, if same_field { related.clone() } else { unrelated.clone() })]);
        assert_refused_to_the_agent(&f, command, json!({"basis":basis,"steps":[{"command":command,"params":mine}]})).await;
        f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn project_general_settings_are_refused_for_an_agent() {
    patch_case(
        "file.projectSettings.general",
        json!({"titleSafe":[0.2,0.2]}),
        json!({"titleSafe":{"horizontal":0.12,"vertical":0.14}}),
        json!({"captureFormat":"HDV"}),
    )
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn scratch_settings_are_refused_for_an_agent() {
    // Folder settings stay host-only: the agent's call is refused whatever the other program changed.
    patch_case("file.projectSettings.scratchDisks", json!({"captured":"mine"}), json!({"captured":"theirs"}), json!({"audioPreviews":"unrelated"}))
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn ingest_settings_are_refused_for_an_agent() {
    // Ingest settings stay host-only: the agent's call is refused whatever the other program changed.
    patch_case("project.ingestSettings", json!({"enabled":false}), json!({"enabled":true}), json!({"preset":"h264Half"})).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn freeform_position_moves_are_refused_for_an_agent() {
    for position in [true, false] {
        let f = Fixture::new(2);
        let (sequence, basis) = f.inspect().await;
        let item = sequence["video"][0]["items"][0]["item"].as_u64().unwrap();
        f.colleague(&[if position {
            ("project.freeform.move", json!({"positions":{item.to_string():[70,80]},"snap":false}))
        } else {
            ("clip.rename", json!({"id":item,"name":"colleague"}))
        }]);
        assert_refused_to_the_agent(
            &f,
            "project.freeform.move",
            json!({"basis":basis,"steps":[{"command":"project.freeform.move","params":{"positions":{item.to_string():[100,120]},"snap":false}}]}),
        )
        .await;
        f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn metadata_log_patches_via_clip_and_item_are_refused_for_an_agent() {
    for via_clip in [true, false] {
        for description in [true, false] {
            let f = Fixture::new(2);
            let (sequence, basis) = f.inspect().await;
            let clip = sequence["video"][0]["items"][0]["clip"].as_u64().unwrap();
            let item = sequence["video"][0]["items"][0]["item"].as_u64().unwrap();
            f.colleague(&[("metadata.set", json!({"id":item,"field":if description {"description"} else {"scene"},"value":"theirs"}))]);
            let mut params = json!({"field":"description","value":"mine"});
            params[if via_clip { "clip" } else { "item" }] = json!(if via_clip { clip } else { item });
            assert_refused_to_the_agent(&f, "metadata.set", json!({"basis":basis,"steps":[{"command":"metadata.set","params":params}]})).await;
            f.shutdown().await;
        }
    }
}
