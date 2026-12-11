//! A nonmatching neighbour never contributes source mapping to a through join.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod common;
use common::*;
use kition_film_kit::FilmDocument;
use kition_kit::KitDocument;
use serde_json::json;

// `sequence.joinThroughEdits` is the editor's; its premises are asserted on the editor's path
// (wasm tests `declarations_independent/sequences.rs` rows "sequence.joinThroughEdits",
// `joins_compare.rs` `joins_compare_predicate_short_circuits_selection_links_chains_locks_and_fallbacks`).
#[tokio::test(flavor = "multi_thread")]
async fn joining_through_edits_after_a_neighbours_slip_is_refused_for_an_agent() {
    for index in [0, 2] {
        let mut doc = FilmDocument::open(FILE, &project(6)).unwrap();
        let old_clips = v1(&doc.inspect().unwrap()["sequence"]);
        let left = old_clips[1];
        doc.execute("timeline.razor", json!({"clip":left,"time":3*SECOND/2})).unwrap();
        let f = Fixture::from_bytes(&doc.save(None).unwrap(), Default::default());
        let (_, basis) = f.inspect().await;
        f.colleague(&[("timeline.slip", json!({"clip":old_clips[index],"delta":SECOND/8}))]);
        let before = std::fs::read(f.file()).unwrap();
        let refused = f.refused("run", json!({"basis":basis,"steps":[{"command":"sequence.joinThroughEdits","params":{"clips":[left]}}]})).await;
        assert_eq!(refused["error"]["code"], "unknown-command", "{refused}");
        assert!(refused["error"]["message"].as_str().unwrap_or_default().contains("sequence.settings {id"), "{refused}");
        assert_eq!(std::fs::read(f.file()).unwrap(), before);
        f.shutdown().await;
    }
}
