//! Frame Hold Options consumes the source's snap timebase.
mod common;
use common::*;
use serde_json::{Value, json};

/// What `kit.json` keeps for an agent instead of the editor's `command` (`agent.editorOnly`).
fn kept_way(command: &str) -> String {
    let manifest: Value = serde_json::from_str(include_str!("../../../kit.json")).unwrap();
    manifest["agent"]["editorOnly"]
        .get(command)
        .or_else(|| manifest["agent"]["editorOnly"].get(format!("{}.*", command.split('.').next().unwrap_or_default())))
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| panic!("{command} is not the editor's"))
        .to_owned()
}

/// The agent's `step` (one of the editor's commands) is refused with `unknown-command` naming the
/// kept way, and the file stays as it was.
async fn assert_refused_for_an_agent(f: &Fixture, basis: &str, step: Value) {
    let command = step["command"].as_str().unwrap().to_owned();
    let before = std::fs::read(f.file()).unwrap();
    let error = f.refused("run", json!({"basis":basis,"steps":[step]})).await;
    assert_eq!(error["error"]["code"], "unknown-command", "{command}: {error}");
    let kept: String = kept_way(&command).chars().take(40).collect();
    assert!(error["error"]["message"].as_str().unwrap_or_default().contains(&kept), "{command}: {error}");
    assert_eq!(std::fs::read(f.file()).unwrap(), before, "{command}: the refused call leaves the file as it was");
}

#[tokio::test(flavor = "multi_thread")]
async fn frame_hold_options_after_a_source_change_is_refused_for_an_agent() {
    for mode in ["in", "out", "playhead", "sequenceTime", "sourceTimecode"] {
        for change in ["rate", "origin", "name", "disabled"] {
            let f = Fixture::new(2);
            let (seen, basis) = f.inspect().await;
            let clip = v1(&seen)[0];
            let item = seen["video"][0]["items"][0]["item"].as_u64().unwrap();
            rewrite(&f.file(), |project| {
                let source = project.items.values_mut().find(|source| source.id.0 == item).unwrap();
                if change == "name" {
                    source.name = "Outside name".into();
                } else {
                    let media = source.as_media_mut().unwrap();
                    if change == "origin" {
                        media.info.start_timecode = Some(24);
                    } else {
                        let rate = &mut media.info.video.as_mut().unwrap().frame_rate;
                        rate.num = 30;
                        rate.den = 1;
                    }
                }
            });
            let params = json!({"clips":[clip],"holdOn":mode,"timecode":"00:00:00:01","time":SECOND/2,"enabled":change!="disabled"});
            assert_refused_for_an_agent(&f, &basis, json!({"command":"clip.frameHoldOptions","params":params})).await;
            f.shutdown().await;
        }
    }
}
