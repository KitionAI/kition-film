//! Targeting commands consume ordered track identities, not track content.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod common;
use common::*;
use serde_json::json;

/// The targeting toggles are the editor's; their premises are `targeting_compare.rs`'s
/// (`targeting_paths_compare_defaults_explicit_state_and_missing_lanes`) and that they leave the
/// saved project unchanged is asserted on the editor's path (wasm `closed_commands_editor_path.rs`
/// `targeting_toggles_leave_the_saved_file_unchanged`).
#[tokio::test(flavor = "multi_thread")]
async fn targeting_toggles_are_refused_for_an_agent() {
    for command in [
        "timeline.toggleAllVideoTargets",
        "timeline.toggleAllAudioTargets",
        "timeline.toggleAllSourceVideo",
        "timeline.toggleAllSourceAudio",
        "timeline.toggleTargetV2",
        "timeline.toggleTargetA2",
    ] {
        for relevant in [false, true] {
            let f = Fixture::new(2);
            let (_, basis) = f.inspect().await;
            let audio = command.contains("Audio") || command.contains("A2");
            let track = if audio { "A2" } else { "V2" };
            if relevant {
                f.colleague(&[(
                    "sequence.addTracks",
                    if audio { json!({"video":0,"audio":1,"audioAfter":0}) } else { json!({"video":1,"videoAfter":0}) },
                )]);
            } else {
                f.colleague(&[("timeline.setTrack", json!({"track":track,"muted":true}))]);
            }
            let before = std::fs::read(f.file()).unwrap();
            let error = f.refused("run", json!({"basis":basis,"steps":[{"command":command}]})).await;
            assert_eq!(error["error"]["code"], "unknown-command", "{command}: {error}");
            assert!(
                error["error"]["message"].as_str().unwrap_or_default().contains("nothing: the selection and track targets are the editor's"),
                "{command}: {error}"
            );
            assert_eq!(std::fs::read(f.file()).unwrap(), before, "{command}: a refused call leaves the file as it was");
            f.shutdown().await;
        }
    }
}
