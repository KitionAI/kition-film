//! Scoped computed facts compare only the font family or metadata column consumed.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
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
async fn per_track_kind_membership_does_not_hold_other_track_kinds() {
    for related in [true, false] {
        let f = Fixture::new(2);
        let sequence = f.read().await.0["sequences"][0]["id"].clone();
        let (_, basis) = f.inspect().await;
        f.colleague(&[("sequence.addTracks", if related { json!({"video":1,"audio":0}) } else { json!({"video":0,"audio":1}) })]);
        let answer =
            f.call("run", json!({"basis":basis,"steps":[{"command":"sequence.addTracks","params":{"sequence":sequence,"kind":"video"}}]})).await;
        if related {
            assert_eq!(answer.expect_err("the observed video insertion gap changed")["error"]["code"], "conflict");
        } else {
            answer.unwrap_or_else(|e| panic!("audio membership does not change a video insertion gap: {e}"));
        }
        f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn font_replacement_after_another_familys_change_is_refused_for_an_agent() {
    let f = Fixture::new(1);
    let mut clips = Vec::new();
    for (index, font) in ["Inter", "Other"].into_iter().enumerate() {
        clips.push(
            f.colleague(&[("graphics.newText", json!({"newClip":true,"text":"Text","fontFamily":font,"time":(index as i64+2)*SECOND}))])[0]["clip"]
                .as_u64()
                .unwrap(),
        );
    }
    let (_, basis) = f.inspect().await;
    f.colleague(&[("graphics.set", json!({"clip":clips[1],"layer":0,"props":{"fontFamily":"Elsewhere"}}))]);
    assert_refused_for_an_agent(&f, &basis, json!({"command":"file.replaceFonts","params":{"from":"Inter","to":"Serif"}})).await;
    f.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn project_sort_after_another_columns_change_is_refused_for_an_agent() {
    let f = Fixture::new(2);
    let (seq, _) = f.inspect().await;
    let item = seq["video"][0]["items"][0]["item"].as_u64().unwrap();
    f.colleague(&[("metadata.set", json!({"item":item,"field":"Rating","value":"A"}))]);
    let (_, basis) = f.inspect().await;
    f.colleague(&[("metadata.set", json!({"item":item,"field":"New unrelated column","value":"B"}))]);
    assert_refused_for_an_agent(&f, &basis, json!({"command":"project.sort","params":{"column":"Rating"}})).await;
    f.shutdown().await;
}
