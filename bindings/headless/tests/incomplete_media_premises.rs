//! Incomplete media references remain readable and premises match actual edits.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod common;
use common::*;
use kition_kit::KitDocument;
use serde_json::{Value, json};

/// The first 40 characters of what `kit.json` (`agent.editorOnly`) names as the way an agent
/// does what `command`, the editor's, does.
fn kept_way(command: &str) -> String {
    let manifest: Value = serde_json::from_str(include_str!("../../../kit.json")).unwrap();
    let kept = manifest["agent"]["editorOnly"]
        .get(command)
        .or_else(|| manifest["agent"]["editorOnly"].get(format!("{}.*", command.split('.').next().unwrap_or_default())))
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| panic!("{command} is not the editor's"));
    kept.chars().take(40).collect()
}

/// `film_batch`, which the kit does not offer an agent, on the environment's route
/// (`call_as_environment`): its answer, or the error's structured form.
async fn environment_batch(f: &Fixture, mut input: Value) -> Value {
    input["path"] = json!(FILE);
    match kition_kits::tools::call_as_environment(&f.kits, "film_batch", &input, f.options, ME).await.expect("film_batch is a tool") {
        Ok(answer) => answer.output,
        Err(error) => panic!("film_batch: {}", error.structured()),
    }
}

/// An agent's `film_run` of `input` is refused with `code`, its message holding `kept` (the way
/// an agent does it), and the file is unchanged.
async fn refused_for_an_agent(f: &Fixture, input: Value, code: &str, kept: &str) {
    let before = std::fs::read(f.file()).unwrap();
    let refused = f.refused("run", input).await;
    assert_eq!(refused["error"]["code"], code, "{refused}");
    assert!(refused["error"]["message"].as_str().unwrap_or_default().contains(kept), "{kept}: {refused}");
    assert_eq!(std::fs::read(f.file()).unwrap(), before, "a refused call leaves the file as it was");
}

#[tokio::test(flavor = "multi_thread")]
async fn missing_item_fixture_is_readable_and_keeps_the_missing_reference() {
    let bytes = include_bytes!("../../../conformance/check-missing-item.kfilm");
    let f = Fixture::from_bytes(bytes, Default::default());
    let (sequence, _) = f.inspect().await;
    let clip = &sequence["video"][0]["items"][0];
    let id = clip["clip"].as_u64().unwrap();
    let item = clip["item"].clone();
    f.ok("query", json!({"objects": [clip_id(id)], "describe": "*"})).await;
    f.ok("run", json!({"steps": [{"command": "clip.set", "params": {"ids": [clip_id(id)], "name": "Still missing"}}]})).await;
    let saved = std::fs::read(f.file()).unwrap();
    f.shutdown().await;
    let g = Fixture::from_bytes(&saved, Default::default());
    let (after, _) = g.inspect().await;
    assert_eq!(after["video"][0]["items"][0]["item"], item);
    g.ok("query", json!({"objects": [clip_id(id)]})).await;
    g.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn relinking_a_missing_source_clears_and_receipts_its_missing_id() {
    let f = Fixture::from_bytes(include_bytes!("../../../conformance/check-missing-item.kfilm"), Default::default());
    let made = f.colleague(&[("item.newColorMatte", json!({"duration": 508032000000_i64}))]);
    let source = item_id(made[0]["item"].as_u64().unwrap());
    let (sequence, _) = f.inspect().await;
    let clip = clip_id(v1(&sequence)[0]);
    let ran = environment_batch(&f, json!({"changes": "all", "ops": [{"op": "set", "target": clip, "field": "item", "value": source}]})).await;
    let loaded = f.ok("query", json!({"objects": [clip], "fields": ["item", "missingItem"]})).await;
    assert!(loaded["objects"][0]["fields"]["missingItem"].is_null(), "{loaded}");
    assert!(
        entry(&ran["changes"]["changed"], &clip)["edits"]
            .as_array()
            .unwrap()
            .iter()
            .any(|edit| edit["field"] == "missingItem" && edit["before"] == 8 && edit["after"].is_null()),
        "{ran}"
    );
    let saved = std::fs::read(f.file()).unwrap();
    f.shutdown().await;
    let g = Fixture::from_bytes(&saved, Default::default());
    let reopened = g.ok("query", json!({"objects": [clip], "fields": ["item", "missingItem"]})).await;
    assert_eq!(reopened["objects"][0]["fields"], loaded["objects"][0]["fields"]);
    g.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn reordering_clips_cannot_receipt_an_unstored_order() {
    let f = Fixture::new(3);
    let (sequence, _) = f.inspect().await;
    let track = format!("track:{}", sequence["video"][0]["id"].as_u64().unwrap());
    let before = v1_on_disk(&f.file());
    let ran = environment_batch(&f, json!({"ops": [{"op": "list.move", "target": track, "field": "clips", "from": 0, "to": 2}]})).await;
    assert!(ran["changes"]["moved"].as_array().unwrap().is_empty(), "chronological order is derived from start times: {ran}");
    assert_eq!(v1_on_disk(&f.file()), before);
    f.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn deleting_a_sequence_receipts_every_owned_track_and_clip() {
    let f = Fixture::new(2);
    let (sequence, _) = f.inspect().await;
    let mut expected = vec![sequence_id(sequence["id"].as_u64().unwrap())];
    expected.extend(v1(&sequence).iter().map(|id| clip_id(*id)));
    for kind in ["video", "audio"] {
        expected.extend(sequence[kind].as_array().unwrap().iter().map(|track| format!("track:{}", track["id"].as_u64().unwrap())));
    }
    expected.sort();
    let ran = environment_batch(&f, json!({"changes": "all", "ops": [{"op": "delete", "target": sequence_id(&sequence["id"])}]})).await;
    let mut deleted = ids(&ran["changes"]["deleted"]);
    deleted.sort();
    assert_eq!(deleted, expected, "{ran}");
    let disk = kition_film_kit::FilmDocument::open(FILE, &std::fs::read(f.file()).unwrap()).unwrap();
    assert!(disk.inspect().unwrap()["sequence"].is_null());
    f.shutdown().await;
}

/// `caption.setTrack`, `caption.deleteTrack` and `caption.setStyle` are the editor's; that each
/// writes only the named track is asserted on the editor's path (wasm
/// `closed_commands_editor_path.rs` `caption_track_commands_write_only_the_named_track`).
#[tokio::test(flavor = "multi_thread")]
async fn caption_track_commands_are_refused_for_an_agent() {
    for command in ["caption.setTrack", "caption.deleteTrack", "caption.setStyle"] {
        for change in ["clip", "other track", "same track"] {
            let f = Fixture::new(3);
            let made = f.colleague(&[("caption.newTrack", json!({"name": "Mine"})), ("caption.newTrack", json!({"name": "Other"}))]);
            // `caption.list` is the editor's too: the track's id is the one its creation answered.
            let track = made[0]["track"].as_u64().unwrap();
            let (sequence, basis) = f.inspect().await;
            f.colleague(&[match change {
                "clip" => opacity(v1(&sequence)[0], 0.3),
                "other track" => ("caption.setTrack", json!({"track": "C2", "name": "Theirs"})),
                _ => ("caption.setTrack", json!({"track": track, "name": "Theirs"})),
            }]);
            let params = match command {
                "caption.setTrack" => json!({"track": track, "name": "Mine again"}),
                "caption.setStyle" => json!({"track": track, "fontSize": 40}),
                _ => json!({"track": track}),
            };
            refused_for_an_agent(
                &f,
                json!({"basis": basis, "steps": [{"command": command, "params": params}]}),
                "unknown-command",
                &kept_way(command),
            )
            .await;
            f.shutdown().await;
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_caption_track_setting_by_ordinal_is_refused_for_an_agent() {
    for target in [json!("C1"), serde_json::Value::Null] {
        let f = Fixture::new(2);
        f.colleague(&[("caption.newTrack", json!({"name": "First"})), ("caption.newTrack", json!({"name": "Second"}))]);
        let (_, basis) = f.inspect().await;
        f.colleague(&[("caption.deleteTrack", json!({"track": "C1"}))]);
        refused_for_an_agent(
            &f,
            json!({"basis": basis, "steps": [{"command": "caption.setTrack", "params": {"track": target, "name": "Wrong track"}}]}),
            "unknown-command",
            &kept_way("caption.setTrack"),
        )
        .await;
        f.shutdown().await;
    }
}

/// `clip.automateToSequence` is the editor's; its premises are `placement_compare.rs`'s
/// (`placements_compare_named_default_auto_source_and_automation_layouts`) and that it keeps the
/// clips outside the track and interval it writes is asserted on the editor's path (wasm
/// `closed_commands_editor_path.rs` `automation_keeps_clips_outside_the_track_and_interval_it_writes`).
#[tokio::test(flavor = "multi_thread")]
async fn automation_on_tracks_and_intervals_is_refused_for_an_agent() {
    for case in ["other track", "written track", "after overlap", "between markers"] {
        let f = Fixture::new(24);
        let (initial, _) = f.inspect().await;
        let clear = initial["video"][0]["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|clip| {
                let start = clip["start"].as_i64().unwrap();
                (10 * SECOND..22 * SECOND).contains(&start)
            })
            .map(|clip| clip["clip"].clone())
            .collect::<Vec<_>>();
        f.colleague(&[("edit.delete", json!({"clips": clear}))]);
        if case == "between markers" {
            f.colleague(&[("marker.add", json!({"time": 2540160000000_i64})), ("marker.add", json!({"time": 5080320000000_i64}))]);
        }
        let (sequence, basis) = f.inspect().await;
        let item = sequence["video"][0]["items"][1]["item"].as_u64().unwrap();
        let track = if case == "other track" { "V2" } else { "V1" };
        let seconds = match case {
            "after overlap" => 11.6,
            "between markers" => 15.0,
            _ => 10.0,
        };
        f.colleague(&[(
            "timeline.place",
            json!({"item": item, "track": track, "time": kition_kit::kdm::tick::Tick::from_seconds(seconds).unwrap().ticks()}),
        )]);
        let mut params = json!({"items": [item, item], "method": "overwrite", "videoTransition": false, "audioTransition": false});
        if case == "between markers" {
            params["placement"] = json!("unnumberedMarkers");
        }
        refused_for_an_agent(
            &f,
            json!({"basis": basis, "steps": [{"command": "clip.automateToSequence", "params": params}]}),
            "unknown-command",
            &kept_way("clip.automateToSequence"),
        )
        .await;
        f.shutdown().await;
    }
}

/// An insert at markers by `clip.automateToSequence` is the editor's; its premise on sync-locked
/// captions is `placement_compare.rs`'s row ("unnumberedMarkers insert/overwrite") and that it
/// leaves a caption track without sync lock unchanged is asserted on the editor's path (wasm
/// `closed_commands_editor_path.rs` `an_insert_at_markers_leaves_a_caption_track_without_sync_lock_unchanged`).
#[tokio::test(flavor = "multi_thread")]
async fn automation_at_markers_beside_captions_is_refused_for_an_agent() {
    for sync in [true, false] {
        let f = Fixture::new(2);
        let made = f.colleague(&[("caption.newTrack", json!({"name": "Captions"})), ("marker.add", json!({"time": 2540160000000_i64}))]);
        let track = made[0]["track"].as_u64().unwrap();
        f.colleague(&[("caption.setTrack", json!({"track": track, "syncLock": sync}))]);
        let (sequence, basis) = f.inspect().await;
        let item = sequence["video"][0]["items"][0]["item"].as_u64().unwrap();
        f.colleague(&[("caption.add", json!({"track": track, "time": 3810240000000_i64, "duration": 254016000000_i64, "text": "Theirs"}))]);
        refused_for_an_agent(
            &f,
            json!({"basis": basis, "steps": [{"command": "clip.automateToSequence", "params": {"items": [item], "method": "insert", "placement": "unnumberedMarkers"}}]}),
            "unknown-command",
            &kept_way("clip.automateToSequence"),
        )
        .await;
        f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn automation_at_a_time_is_refused_for_an_agent() {
    let f = Fixture::new(12);
    let (sequence, basis) = f.inspect().await;
    let item = sequence["video"][0]["items"][0]["item"].as_u64().unwrap();
    f.colleague(&[("timeline.place", json!({"item": item, "track": "V1", "time": 2540160000000_i64}))]);
    refused_for_an_agent(
        &f,
        json!({"basis": basis, "steps": [{"command": "clip.automateToSequence", "params": {"items": [item], "method": "overwrite"}}]}),
        "unknown-command",
        &kept_way("clip.automateToSequence"),
    )
    .await;
    f.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_effect_definition_is_read_only() {
    let f = Fixture::new(2);
    let (sequence, _) = f.inspect().await;
    f.refused("batch", json!({"ops": [{"op": "set", "target": v1(&sequence)[0], "field": "effects.0.def", "value": "opacity"}]})).await;
    let schema = f.ok("query", json!({"describe": "*"})).await;
    assert_eq!(schema["describe"]["types"]["Effect"]["fields"]["def"]["readOnly"], true);
    f.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_video_clip_cannot_move_to_an_audio_track() {
    let f = Fixture::new(2);
    let (sequence, _) = f.inspect().await;
    let video = sequence["video"][0]["id"].as_u64().unwrap();
    let audio = sequence["audio"][0]["id"].as_u64().unwrap();
    let clip = v1(&sequence)[0];
    let before = std::fs::read(f.file()).unwrap();
    f.refused(
        "batch",
        json!({"ops": [
            {"op": "list.remove", "target": video, "field": "clips", "index": 0},
            {"op": "list.insert", "target": audio, "field": "clips", "index": 0, "item": clip}
        ]}),
    )
    .await;
    assert_eq!(std::fs::read(f.file()).unwrap(), before);
    f.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_video_clip_cannot_move_to_audio_by_command() {
    let f = Fixture::new(2);
    let (sequence, _) = f.inspect().await;
    let clip = v1(&sequence)[0];
    f.refused("run", json!({"steps": [{"command": "timeline.move", "params": {"moves": [{"clip": clip, "track": "A1", "time": 0}]}}]})).await;
    f.shutdown().await;
}
