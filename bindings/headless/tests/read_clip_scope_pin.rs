//! Field-only core operations resolve recipients in the active sequence.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod common;
use common::*;
use kition_film_kit::FilmDocument;
use kition_film_project::{ClipId, ItemId, Track, TrackId, TrackKind};
use kition_kit::KitDocument;
use serde_json::json;

/// `clip.link`, `clip.group`, `clip.ungroup` and `clip.scaleToFrameSize` are the editor's; their
/// premises are `clip_fields_compare.rs`'s (`core_field_paths_compare_selection_and_explicit_link_operands`),
/// and what group/ungroup write is asserted on the editor's path (wasm
/// `closed_commands_editor_path.rs` `grouping_a_clip_sets_its_group_and_ungrouping_clears_it`).
#[tokio::test(flavor = "multi_thread")]
async fn core_field_patches_are_refused_for_an_agent() {
    for command in ["clip.link", "clip.group", "clip.ungroup", "clip.scaleToFrameSize"] {
        for change in ["none", "video", "audio", "sequence"] {
            let mut doc = FilmDocument::open(FILE, &project(1)).unwrap();
            let sequence = ItemId(doc.inspect().unwrap()["sequence"]["id"].as_u64().unwrap());
            let other = ItemId(doc.execute("sequence.new", json!({"name":"Other"})).unwrap()["sequence"].as_u64().unwrap());
            doc.execute("sequence.open", json!({"item":sequence.0})).unwrap();
            let f = Fixture::from_bytes(&doc.save(None).unwrap(), Default::default());
            let (q, basis) = f.inspect().await;
            let clip = ClipId(v1(&q)[0]);
            if change != "none" {
                rewrite(&f.file(), |p| {
                    let item = p.sequence_mut(sequence).unwrap().video_tracks[0].items.remove(0);
                    if change == "sequence" {
                        p.sequence_mut(other).unwrap().video_tracks[0].items.push(item);
                    } else if change == "audio" {
                        p.sequence_mut(sequence).unwrap().audio_tracks[0].items.push(item);
                    } else {
                        let mut lane = Track::new(TrackId(p.alloc_id()), TrackKind::Video, "Other lane".into());
                        lane.items.push(item);
                        p.sequence_mut(sequence).unwrap().video_tracks.push(lane);
                    }
                });
            }
            let before = std::fs::read(f.file()).unwrap();
            let error = f.refused("run", json!({"basis":basis,"steps":[{"command":command,"on":[clip.0],"params":{}}]})).await;
            assert_eq!(error["error"]["code"], "unknown-command", "{command}/{change}: {error}");
            assert!(
                error["error"]["message"].as_str().unwrap_or_default().contains("nothing in the agent's set: clip.set {ids"),
                "{command}/{change}: {error}"
            );
            assert_eq!(std::fs::read(f.file()).unwrap(), before, "{command}/{change}: a refused call leaves the file as it was");
            f.shutdown().await;
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn explicit_unlinked_selection_is_refused_for_an_agent() {
    let mut doc = FilmDocument::open(FILE, &project(1)).unwrap();
    let sequence = ItemId(doc.inspect().unwrap()["sequence"]["id"].as_u64().unwrap());
    let other = ItemId(doc.execute("sequence.new", json!({"name":"Other"})).unwrap()["sequence"].as_u64().unwrap());
    doc.execute("sequence.open", json!({"item":sequence.0})).unwrap();
    let f = Fixture::from_bytes(&doc.save(None).unwrap(), Default::default());
    let (q, basis) = f.inspect().await;
    let clip = v1(&q)[0];
    rewrite(&f.file(), |p| {
        let item = p.sequence_mut(sequence).unwrap().video_tracks[0].items.remove(0);
        p.sequence_mut(other).unwrap().video_tracks[0].items.push(item);
    });
    let before = std::fs::read(f.file()).unwrap();
    let error = f.refused("run", json!({"basis":basis,"steps":[{"command":"timeline.select","params":{"clips":[clip],"linked":false}}]})).await;
    assert_eq!(error["error"]["code"], "unknown-command", "{error}");
    assert!(error["error"]["message"].as_str().unwrap_or_default().contains("nothing: the selection and track targets are the editor's"), "{error}");
    assert_eq!(std::fs::read(f.file()).unwrap(), before);
    f.shutdown().await;
}
