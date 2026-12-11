//! Selection steps use neighbours away from the playhead.
mod common;
use common::*;
use serde_json::json;

#[tokio::test(flavor = "multi_thread")]
async fn selection_steps_with_a_context_target_are_refused_for_an_agent() {
    for command in ["timeline.selectNextClip", "timeline.selectPrevClip"] {
        for deleted in [false, true] {
            let f = Fixture::new(3);
            let (seen, basis) = f.inspect().await;
            let clips = v1(&seen);
            let anchor = if command == "timeline.selectNextClip" { clips[0] } else { clips[2] };
            if deleted {
                f.colleague(&[("edit.delete", json!({"clips":[clips[1]]}))]);
            } else {
                f.colleague(&[("clip.rename", json!({"clip":clips[1],"name":"Unused neighbour name"}))]);
            }
            let before = std::fs::read(f.file()).unwrap();
            let error = f.refused("run", json!({"basis":basis,"steps":[{"command":command,"on":[anchor],"at":{"time":0.0}}]})).await;
            assert_eq!(error["error"]["code"], "unknown-command", "{command}: {error}");
            assert!(
                error["error"]["message"]
                    .as_str()
                    .is_some_and(|message| message.contains("use nothing: the selection and track targets are the editor's")),
                "{error}"
            );
            assert_eq!(std::fs::read(f.file()).unwrap(), before);
            f.shutdown().await;
        }
    }
}
