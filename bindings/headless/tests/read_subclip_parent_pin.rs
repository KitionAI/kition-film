//! Editing a subclip is the editor's: an agent's call of it is refused, naming the kept way. Its
//! parent inputs are compared on the editor's path in
//! `bindings/wasm/tests/declarations_independent/subclip_edit_compare.rs`.
mod common;
use common::*;
use serde_json::{Value, json};

/// What `kit.json` names as an agent's way instead of the editor's `command` (`agent.editorOnly`).
fn kept_way(command: &str) -> String {
    let manifest: Value = serde_json::from_str(include_str!("../../../kit.json")).unwrap();
    manifest["agent"]["editorOnly"]
        .get(command)
        .or_else(|| manifest["agent"]["editorOnly"].get(format!("{}.*", command.split('.').next().unwrap_or_default())))
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| panic!("{command} is not the editor's"))
        .to_owned()
}

/// The agent's `film_run` of `input` is refused because `command` is the editor's: code
/// `unknown-command`, the message naming the kept way, and the file as it was.
async fn assert_refused_to_an_agent(f: &Fixture, input: Value, command: &str) {
    let before = std::fs::read(f.file()).unwrap();
    let refused = f.refused("run", input).await;
    assert_eq!(refused["error"]["code"], "unknown-command", "{command}: {refused}");
    let kept: String = kept_way(command).chars().take(40).collect();
    assert!(refused["error"]["message"].as_str().unwrap_or_default().contains(&kept), "{command}: {refused}");
    assert_eq!(std::fs::read(f.file()).unwrap(), before, "{command}: a refused call leaves the file as it was");
}

#[tokio::test(flavor = "multi_thread")]
async fn subclip_edits_are_refused_for_an_agent() {
    for convert in [false, true] {
        for frames in [false, true] {
            for change in ["rate", "media", "name"] {
                let f = Fixture::new(1);
                let (seen, _) = f.inspect().await;
                let parent = seen["video"][0]["items"][0]["item"].as_u64().unwrap();
                let subclip = f.colleague(&[("clip.makeSubclip", json!({"item":parent,"start":0,"end":SECOND}))])[0]["item"].clone();
                let (_, basis) = f.inspect().await;
                rewrite(&f.file(), |project| {
                    let source = project.items.values_mut().find(|source| source.id.0 == parent).unwrap();
                    if change == "name" {
                        source.name = "Outside name".into();
                    } else {
                        let media = source.as_media_mut().unwrap();
                        if change == "rate" {
                            let rate = &mut media.info.video.as_mut().unwrap().frame_rate;
                            rate.num = 30;
                            rate.den = 1;
                        } else {
                            media.offline = !media.offline;
                        }
                    }
                });
                let mut params = json!({"item":subclip,"convertToMaster":convert});
                if frames {
                    params["startFrame"] = json!(0);
                    params["endFrame"] = json!(12);
                } else {
                    params["start"] = json!(0);
                    params["end"] = json!(SECOND / 2);
                }
                assert_refused_to_an_agent(&f, json!({"basis":basis,"steps":[{"command":"clip.editSubclip","params":params}]}), "clip.editSubclip")
                    .await;
                f.shutdown().await;
            }
        }
    }
}
