//! Frame spellings depend on the sequence timebase even inside one clip.
mod common;
use common::*;
use serde_json::json;

// The In/Out and split marks are the editor's; their premises are asserted on the editor's path
// (wasm tests `declarations_independent/core.rs` rows "marker.markIn"/"marker.markOut",
// `sequences.rs` rows "marker.markSplit*", `marks_compare.rs`
// `mark_paths_compare_all_source_kinds_time_spellings_and_assigned_sides`).
#[tokio::test(flavor = "multi_thread")]
async fn marks_in_frames_and_in_ticks_are_refused_for_an_agent() {
    for command in [
        "marker.markIn",
        "marker.markOut",
        "marker.markSplitVideoIn",
        "marker.markSplitVideoOut",
        "marker.markSplitAudioIn",
        "marker.markSplitAudioOut",
    ] {
        for frames in [true, false] {
            let f = Fixture::new(3);
            let (_, basis) = f.inspect().await;
            f.colleague(&[("sequence.settings", json!({"fps":30}))]);
            let before = std::fs::read(f.file()).unwrap();
            let params = if frames { json!({"frame":1}) } else { json!({"time":SECOND / 2}) };
            let refused = f.refused("run", json!({"basis":basis,"steps":[{"command":command,"params":params}]})).await;
            assert_eq!(refused["error"]["code"], "unknown-command", "{command}/frames={frames}: {refused}");
            assert!(refused["error"]["message"].as_str().unwrap_or_default().contains("timeline.razor {id, time} cuts"), "{command}: {refused}");
            assert_eq!(std::fs::read(f.file()).unwrap(), before, "{command}/frames={frames}");
            f.shutdown().await;
        }
    }
}

// A marker's start as `time` and its length in frames are the editor's spellings; an agent gives
// `start` and `duration` in seconds. The frame-length premise is asserted on the editor's path (wasm tests
// `declarations_independent/core.rs` row "marker.add", `marker_writes_compare.rs`
// `program_marker_writes_compare_times_ranges_presence_and_assignment_inputs`).
#[tokio::test(flavor = "multi_thread")]
async fn a_marker_length_in_frames_is_refused_for_an_agent() {
    let f = Fixture::new(3);
    let (_, basis) = f.inspect().await;
    f.colleague(&[("sequence.settings", json!({"fps":30}))]);
    let before = std::fs::read(f.file()).unwrap();
    let refused = f
        .refused("run", json!({"basis":basis,"steps":[{"command":"marker.add","params":{"time":0,"duration":{"frames":12},"name":"Assigned"}}]}))
        .await;
    assert_eq!(refused["error"]["code"], "invalid-params", "{refused}");
    // Kition reads an agent's times before the kit: a length in frames is refused naming the one
    // form, seconds (the editor's `time` the kit refuses naming `start`).
    assert!(refused["error"]["message"].as_str().unwrap_or_default().contains("a time is a JSON number of seconds"), "{refused}");
    assert_eq!(std::fs::read(f.file()).unwrap(), before);
    f.shutdown().await;
}
