//! Helper placement consumes the step's observed time.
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

/// The agent's `step` (one of the editor's commands, as the old test made it, `on` and `at`
/// included) is refused with `unknown-command` naming the kept way, and the file stays as it was.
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
async fn delegated_shapes_at_the_steps_time_are_refused_for_an_agent() {
    for command in ["graphics.newRectangle", "graphics.newEllipse"] {
        for related in [true, false] {
            let f = Fixture::new(4);
            let (q, basis) = f.inspect().await;
            if related {
                f.colleague(&[("sequence.settings", json!({"width":640}))]);
            } else {
                f.colleague(&[("clip.rename", json!({"clip":v1(&q)[0],"name":"Unrelated"}))]);
            }
            assert_refused_for_an_agent(&f, &basis, json!({"command":command,"at":{"part":{"sequence":q["id"]},"time":3.0},"params":{"track":1}}))
                .await;
            f.shutdown().await;
        }
    }
}
