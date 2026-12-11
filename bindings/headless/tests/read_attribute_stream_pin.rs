//! Paste Attributes resolves the clipboard stream through the target owner; an agent's copy and
//! Paste Attributes are refused (the clipboard is the editor's).
mod common;
use common::*;
use kition_film_project::{ClipId, ItemId};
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

#[tokio::test(flavor = "multi_thread")]
async fn paste_attributes_is_refused_for_an_agent() {
    for change in ["stream", "name", "none"] {
        let f = Fixture::new(2);
        let (seen, _) = f.inspect().await;
        let sequence = ItemId(seen["id"].as_u64().unwrap());
        let clips = v1(&seen);
        f.ok("run", json!({"steps":[set_opacity(clips[0], 0.27)]})).await;
        let before = std::fs::read(f.file()).unwrap();
        let error = f.refused("run", json!({"steps":[{"command":"edit.copy","on":[clips[0]]}]})).await;
        assert_eq!(error["error"]["code"], "unknown-command", "{error}");
        assert!(error["error"]["message"].as_str().unwrap_or_default().contains(&kept_way("edit.copy")), "{error}");
        assert_eq!(std::fs::read(f.file()).unwrap(), before);
        let (_, basis) = f.inspect().await;
        if change == "stream" {
            rewrite(&f.file(), |project| {
                let q = project.sequence_mut(sequence).unwrap();
                let index = q.video_tracks[0].items.iter().position(|clip| clip.id == ClipId(clips[1])).unwrap();
                let target = q.video_tracks[0].items.remove(index);
                q.audio_tracks[0].items.push(target);
            });
        } else if change == "name" {
            f.colleague(&[("clip.rename", json!({"clip":clips[1],"name":"Outside name"}))]);
        }
        let before = std::fs::read(f.file()).unwrap();
        let error = f.refused("run", json!({"basis":basis,"steps":[{"command":"edit.pasteAttributes","params":{"clips":[clips[1]]}}]})).await;
        assert_eq!(error["error"]["code"], "unknown-command", "{change}: {error}");
        assert!(error["error"]["message"].as_str().unwrap_or_default().contains(&kept_way("edit.pasteAttributes")), "{change}: {error}");
        assert_eq!(std::fs::read(f.file()).unwrap(), before);
        f.shutdown().await;
    }
}
