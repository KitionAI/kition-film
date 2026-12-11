//! Index insertion destinations.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod common;
use common::*;
use serde_json::json;

/// A track insertion by index (`sequence.addTracks {video, videoAfter}`) is the editor's form: an
/// agent's call in it is refused, naming the agent's form (`before` a track id), and the file stays
/// as another program left it. The index gap's premise is compared on the editor's path (wasm
/// `declarations_independent/track_layout_compare.rs`).
#[tokio::test(flavor = "multi_thread")]
async fn a_track_insertion_by_index_is_refused_for_an_agent() {
    for before in [true, false] {
        let f = Fixture::new(2);
        let (_, basis) = f.inspect().await;
        f.colleague(&[("sequence.addTracks", json!({"video":1,"videoAfter":if before {0} else {3}}))]);
        let saved = std::fs::read(f.file()).unwrap();
        let refused = f.refused("run", json!({"basis":basis,"steps":[{"command":"sequence.addTracks","params":{"video":1,"videoAfter":1}}]})).await;
        assert_eq!(refused["error"]["code"], "invalid-params", "{refused}");
        assert!(refused["error"]["message"].as_str().unwrap().contains("sequence.addTracks {before?, kind, sequence}"), "{refused}");
        assert_eq!(std::fs::read(f.file()).unwrap(), saved, "a refused call leaves the file as it was");
        f.shutdown().await;
    }
}
