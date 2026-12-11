//! Local settings do not consume material under the Program playhead.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod common;
use common::*;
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

/// The 15 local settings are the editor's; that each leaves the saved file's bytes unchanged is
/// asserted on the editor's path (wasm `closed_commands_editor_path.rs`
/// `local_editor_settings_leave_the_saved_file_unchanged`).
#[tokio::test(flavor = "multi_thread")]
async fn local_settings_are_refused_for_an_agent() {
    for (command, params) in [
        ("sequence.snap", json!({"on":false})),
        ("sequence.linkedSelection", json!({"on":false})),
        ("sequence.nestSequences", json!({"on":false})),
        ("sequence.showThroughEdits", json!({"on":true})),
        ("marker.filterColors", json!({"hidden":["rose"]})),
        ("marker.rippleSequenceMarkers", json!({"on":true})),
        ("marker.copyPasteIncludesSequenceMarkers", json!({"on":true})),
        ("multicam.audioFollowsVideo", json!({"enabled":true})),
        ("multicam.selectionTopDown", json!({"enabled":true})),
        ("multicam.showPreviewMonitor", json!({"enabled":true})),
        ("multicam.autoAdjustQuality", json!({"enabled":true})),
        ("multicam.transmitView", json!({"enabled":true})),
        ("project.columns.resize", json!({"column":"name","width":125})),
        ("project.freeform.options", json!({"grid":25})),
        ("project.viewPreset.saveAs", json!({"slot":2,"name":"Working"})),
    ] {
        let f = Fixture::new(2);
        let (sequence, basis) = f.inspect().await;
        let clip = v1(&sequence)[0];
        f.colleague(&[("clip.rename", json!({"clip":clip,"name":"Outside"}))]);
        let before = std::fs::read(f.file()).unwrap();
        let refused = f.refused("run", json!({"basis":basis,"steps":[{"command":command,"params":params}]})).await;
        assert_eq!(refused["error"]["code"], "unknown-command", "{command}: {refused}");
        assert!(refused["error"]["message"].as_str().unwrap_or_default().contains(&kept_way(command)), "{command}: {refused}");
        assert_eq!(std::fs::read(f.file()).unwrap(), before, "{command}: a refused call leaves the file as it was");
        f.shutdown().await;
    }
}
