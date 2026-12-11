//! All-track and multiple-target joins retain departed recipients.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod common;
use common::*;
use kition_film_kit::FilmDocument;
use kition_kit::KitDocument;
use serde_json::json;

// `sequence.joinThroughEdits` is the editor's; its premises are asserted on the editor's path
// (wasm tests `declarations_independent/sequences.rs` rows "sequence.joinThroughEdits",
// `joins_compare.rs` `joins_compare_predicate_short_circuits_selection_links_chains_locks_and_fallbacks`).
async fn join_is_refused(all: bool) {
    for related in [true, false] {
        let mut doc = FilmDocument::open(FILE, &project(6)).unwrap();
        let clips = v1(&doc.inspect().unwrap()["sequence"]);
        let right = doc.execute("timeline.razor", json!({"clip":clips[1],"time":3*SECOND/2})).unwrap()["clips"][0].clone();
        doc.execute("timeline.razor", json!({"clip":clips[3],"time":7*SECOND/2})).unwrap();
        let f = Fixture::from_bytes(&doc.save(None).unwrap(), Default::default());
        let (_, basis) = f.inspect().await;
        if related {
            f.colleague(&[("edit.delete", json!({"clips":[right]}))]);
        } else {
            f.colleague(&[("clip.rename", json!({"clip":clips[5],"name":"Unrelated"}))]);
        }
        let params = if all { json!({"all":true}) } else { json!({"clips":[clips[1],clips[3]]}) };
        let before = std::fs::read(f.file()).unwrap();
        let refused = f.refused("run", json!({"basis":basis,"steps":[{"command":"sequence.joinThroughEdits","params":params}]})).await;
        assert_eq!(refused["error"]["code"], "unknown-command", "all={all}/related={related}: {refused}");
        assert!(refused["error"]["message"].as_str().unwrap_or_default().contains("sequence.settings {id"), "all={all}: {refused}");
        assert_eq!(std::fs::read(f.file()).unwrap(), before, "all={all}/related={related}");
        f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn all_track_joins_are_refused_for_an_agent() {
    join_is_refused(true).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn multi_target_joins_are_refused_for_an_agent() {
    join_is_refused(false).await;
}
