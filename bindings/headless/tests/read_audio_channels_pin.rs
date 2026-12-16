//! Channel numbers are not project-object identities; an agent's channel maps are refused (an
//! item's and a clip's channels are the editor's).
mod common;
use common::*;
use kition_film_project::ItemId;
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
async fn a_project_channel_map_is_refused_for_an_agent() {
    for changed in [false, true] {
        let f = Fixture::new(0);
        let source = f.colleague(&[("item.newBarsAndTone", json!({"duration":508032000000_i64}))])[0]["item"].as_u64().unwrap();
        let (_, basis) = f.inspect().await;
        if changed {
            f.colleague(&[("clip.audioChannels", json!({"items":[source],"format":"stereo","clips":[[1,0]]}))]);
        }
        let before = std::fs::read(f.file()).unwrap();
        let error = f
            .refused(
                "run",
                json!({"basis":basis,"steps":[{"command":"clip.audioChannels","params":{"items":[source],"format":"mono","clips":[[0],[1]]}}]}),
            )
            .await;
        assert_eq!(error["error"]["code"], "unknown-command", "{error}");
        assert!(error["error"]["message"].as_str().unwrap_or_default().contains(&kept_way("clip.audioChannels")), "{error}");
        assert_eq!(std::fs::read(f.file()).unwrap(), before);
        f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn timeline_channels_on_a_clip_are_refused_for_an_agent() {
    for related in [false, true] {
        let f = Fixture::new(0);
        let source = f.colleague(&[("item.newBarsAndTone", json!({"duration":508032000000_i64}))])[0]["item"].as_u64().unwrap();
        let placed = f.colleague(&[("timeline.place", json!({"item":source,"track":"V1","time":0}))]);
        let audio = placed[0]["clips"][1].as_u64().unwrap();
        let (_, basis) = f.inspect().await;
        rewrite(&f.file(), |project| {
            let item = project.item_mut(ItemId(source)).unwrap();
            if related {
                item.as_media_mut().unwrap().info.audio_streams[0].channels = 1;
            } else {
                item.name = "Unused name".into();
            }
        });
        let before = std::fs::read(f.file()).unwrap();
        let error = f
            .refused(
                "run",
                json!({"basis":basis,"steps":[{"command":"clip.audioChannels","on":[audio],"params":{"channels":[1],"format":"stereo"}}]}),
            )
            .await;
        assert_eq!(error["error"]["code"], "unknown-command", "{error}");
        assert!(error["error"]["message"].as_str().unwrap_or_default().contains(&kept_way("clip.audioChannels")), "{error}");
        assert_eq!(std::fs::read(f.file()).unwrap(), before);
        f.shutdown().await;
    }
}
