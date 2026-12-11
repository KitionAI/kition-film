//! Keyboard camera routes consume the same observed camera map.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod common;
use common::*;
use kition_film_kit::FilmDocument;
use kition_film_project::{ClipId, ItemId};
use kition_kit::KitDocument;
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

/// An agent's `film_run` of `input` is refused with `code`, the refusal names `instead` (its first
/// 40 characters are enough), and the file is as it was.
async fn assert_refused_to_the_agent(f: &Fixture, input: Value, code: &str, instead: &str) {
    let before = std::fs::read(f.file()).unwrap();
    let refused = f.refused("run", input).await;
    assert_eq!(refused["error"]["code"], code, "{refused}");
    let instead: String = instead.chars().take(40).collect();
    assert!(refused["error"]["message"].as_str().unwrap_or_default().contains(&instead), "{instead}: {refused}");
    assert_eq!(std::fs::read(f.file()).unwrap(), before, "the refused call changed the file");
}

fn cameras() -> (Fixture, u64, u64, u64) {
    let mut doc = FilmDocument::open(FILE, &project(1)).unwrap();
    let sequence = doc.inspect().unwrap()["sequence"]["id"].as_u64().unwrap();
    let source = doc.execute("sequence.new", json!({"name":"Cameras","video":2,"audio":1})).unwrap()["sequence"].as_u64().unwrap();
    for (track, color) in [("V1", "#ff0000"), ("V2", "#0000ff")] {
        let item = doc.execute("item.newColorMatte", json!({"color":{"rgb": color},"duration":{"seconds": 2}})).unwrap()["item"].clone();
        doc.execute("timeline.place", json!({"item":item,"track":track,"time":0})).unwrap();
    }
    doc.execute("sequence.open", json!({"item":sequence})).unwrap();
    let clip = doc.execute("timeline.place", json!({"item":source,"track":"V2","time":0,"duration":2*SECOND})).unwrap()["clips"][0].as_u64().unwrap();
    doc.execute("clip.multicamEnable", json!({"clips":[clip],"enabled":true})).unwrap();
    (Fixture::from_bytes(&doc.save(None).unwrap(), Default::default()), sequence, source, clip)
}

#[tokio::test(flavor = "multi_thread")]
async fn keyboard_camera_writes_are_refused_for_an_agent() {
    for command in ["multicam.selectCamera1", "multicam.cutToCamera2", "multicam.cut", "multicam.cutToCamera"] {
        let params = if matches!(command, "multicam.cut" | "multicam.cutToCamera") { json!({"camera":2}) } else { json!({}) };
        for related in [true, false] {
            let (f, sequence, source, _) = cameras();
            let (_, basis) = f.inspect().await;
            rewrite(&f.file(), |p| {
                if related {
                    p.sequence_mut(ItemId(source)).unwrap().video_tracks.reverse();
                } else {
                    p.item_mut(ItemId(source)).unwrap().metadata.insert("description".into(), "Colleague".into());
                }
            });
            assert_refused_to_the_agent(
                &f,
                json!({"basis":basis,"steps":[{"command":command,"params":params,"at":{"part":{"sequence":sequence},"time":1.0}}]}),
                "unknown-command",
                &kept_way(command),
            )
            .await;
            f.shutdown().await;
        }
    }
}

// Replaying from the provisional base used to extend the chosen angle past Stop
// when the caller changed undo scope. Clean rereads must retain the original pass too.
#[tokio::test(flavor = "multi_thread")]
async fn live_camera_stop_after_file_refreshes_is_refused_for_an_agent() {
    for change in ["none", "metadata", "assigned-clip"] {
        let (f, sequence, source, clip) = cameras();
        let _ = f.inspect().await;
        let view = f.kits.open(kition_kits::Caller::User, FILE).await.unwrap();
        for (command, params) in [("multicam.recordStart", json!({"time":0})), ("multicam.cut", json!({"time":SECOND/2,"camera":2}))] {
            f.kits.execute(kition_kits::Caller::User, view.kit_id, &view.document_id, command, params.as_object().unwrap().clone()).await.unwrap();
        }
        // Reread reconciliation applies to clean sessions. Save the live pass before
        // observing; an outside edit over unsaved work remains an unknown conflict.
        f.kits.save(kition_kits::Caller::User, view.kit_id, &view.document_id).await.unwrap();
        let (_, basis) = f.inspect().await;
        if change != "none" {
            rewrite(&f.file(), |p| {
                if change == "metadata" {
                    p.item_mut(ItemId(source)).unwrap().metadata.insert("description".into(), "Colleague".into());
                } else {
                    p.sequence_mut(ItemId(sequence)).unwrap().find_item_mut(ClipId(clip)).unwrap().1.name = "Colleague".into();
                }
            });
        }
        assert_refused_to_the_agent(
            &f,
            json!({"basis":basis,"steps":[{"command":"multicam.recordStop","params":{"time":SECOND}}]}),
            "unknown-command",
            &kept_way("multicam.recordStop"),
        )
        .await;
        f.shutdown().await;
    }
}
