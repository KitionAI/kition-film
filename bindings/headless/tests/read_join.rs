//! A through join reads its adjacent piece and owner lock.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod common;
use common::*;
use kition_film_kit::FilmDocument;
use kition_film_project::{ClipId, ItemId};
use kition_kit::KitDocument;
use serde_json::json;

fn through() -> (Fixture, u64, u64, u64, u64) {
    let mut doc = FilmDocument::open(FILE, &project(6)).unwrap();
    let sequence = doc.inspect().unwrap()["sequence"].clone();
    let left = v1(&sequence)[1];
    let right = doc.execute("timeline.razor", json!({"clip":left,"time":3*SECOND/2})).unwrap()["clips"][0].as_u64().unwrap();
    let track = sequence["video"][0]["id"].as_u64().unwrap();
    (Fixture::from_bytes(&doc.save(None).unwrap(), Default::default()), left, right, track, v1(&sequence)[5])
}

// `sequence.joinThroughEdits` is the editor's; its premises are asserted on the editor's path
// (wasm tests `declarations_independent/sequences.rs` rows "sequence.joinThroughEdits",
// `joins_compare.rs` `joins_compare_predicate_short_circuits_selection_links_chains_locks_and_fallbacks`).
#[tokio::test(flavor = "multi_thread")]
async fn a_through_join_after_a_neighbour_change_is_refused_for_an_agent() {
    for change in ["duration", "source-in", "deleted-name", "lock", "unrelated-name"] {
        let (f, left, right, track, distant) = through();
        let (sequence, basis) = f.inspect().await;
        match change {
            "duration" | "source-in" => rewrite(&f.file(), |p| {
                let q = p.sequence_mut(ItemId(sequence["id"].as_u64().unwrap())).unwrap();
                let clip = &mut q.find_item_mut(ClipId(right)).unwrap().1;
                if change == "duration" {
                    clip.duration.0 -= SECOND / 8;
                } else {
                    clip.source_in.0 += SECOND / 8;
                }
            }),
            "deleted-name" => {
                f.colleague(&[("clip.rename", json!({"clip":right,"name":"theirs"}))]);
            }
            "lock" => {
                f.colleague(&[("timeline.setTrack", json!({"track":track,"locked":true}))]);
            }
            "unrelated-name" => {
                f.colleague(&[("clip.rename", json!({"clip":distant,"name":"theirs"}))]);
            }
            _ => panic!("test change"),
        }
        let before = std::fs::read(f.file()).unwrap();
        let refused = f.refused("run", json!({"basis":basis,"steps":[{"command":"sequence.joinThroughEdits","params":{"clips":[left]}}]})).await;
        assert_eq!(refused["error"]["code"], "unknown-command", "{change}: {refused}");
        assert!(refused["error"]["message"].as_str().unwrap_or_default().contains("sequence.settings {id"), "{change}: {refused}");
        assert_eq!(std::fs::read(f.file()).unwrap(), before, "{change}");
        f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_named_through_join_after_the_adjacent_member_was_deleted_is_refused_for_an_agent() {
    let (f, left, right, _, _) = through();
    let (_, basis) = f.inspect().await;
    f.colleague(&[("edit.delete", json!({"clips":[right]}))]);
    let before = std::fs::read(f.file()).unwrap();
    let refused = f.refused("run", json!({"basis":basis,"steps":[{"command":"sequence.joinThroughEdits","params":{"clips":[left]}}]})).await;
    assert_eq!(refused["error"]["code"], "unknown-command", "{refused}");
    assert!(refused["error"]["message"].as_str().unwrap_or_default().contains("sequence.settings {id"), "{refused}");
    assert_eq!(std::fs::read(f.file()).unwrap(), before);
    f.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_join_after_a_non_through_neighbour_was_deleted_is_refused_for_an_agent() {
    for index in [0, 3] {
        let (f, left, _, _, _) = through();
        let (sequence, basis) = f.inspect().await;
        let clips = v1(&sequence);
        f.colleague(&[("edit.delete", json!({"clips":[clips[index]]}))]);
        let before = std::fs::read(f.file()).unwrap();
        let refused = f.refused("run", json!({"basis":basis,"steps":[{"command":"sequence.joinThroughEdits","params":{"clips":[left]}}]})).await;
        assert_eq!(refused["error"]["code"], "unknown-command", "{index}: {refused}");
        assert!(refused["error"]["message"].as_str().unwrap_or_default().contains("sequence.settings {id"), "{index}: {refused}");
        assert_eq!(std::fs::read(f.file()).unwrap(), before, "{index}");
        f.shutdown().await;
    }
}
