//! Edge decisions are retained without holding distant appearance.
mod common;
use common::*;
use kition_film_kit::FilmDocument;
use kition_kit::KitDocument;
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

/// The agent's `step` (one of the editor's commands, as the old test made it, `on` included;
/// the time is in its `params`, a step's `at.time` being no agent's form) is refused with `unknown-command` naming the kept way, and the file stays as it was.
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
async fn geometry_commands_after_changed_edges_or_distant_opacity_are_refused_for_an_agent() {
    for command in
        ["timeline.rateStretch", "timeline.slideLeft", "trim.extendPreviousEdit", "trim.previous", "clip.frameHold", "clip.insertFrameHoldSegment"]
    {
        for change in ["rate", "edge", "opacity"] {
            let mut doc = FilmDocument::create(FILE, 64, 36).unwrap();
            let source = doc.execute("item.newColorMatte", json!({"duration":1016064000000_i64})).unwrap()["item"].clone();
            let first = doc.execute("timeline.place", json!({"item":source,"track":"V1","time":0,"duration":3*SECOND})).unwrap()["clips"][0].clone();
            let middle = doc.execute("timeline.razor", json!({"clip":first,"time":SECOND})).unwrap()["clips"][0].clone();
            let next = doc.execute("timeline.razor", json!({"clip":middle,"time":2*SECOND})).unwrap()["clips"][0].clone();
            let distant = doc.execute("timeline.place", json!({"item":source,"track":"V1","time":8*SECOND})).unwrap()["clips"][0].clone();
            let f = Fixture::from_bytes(&doc.save(None).unwrap(), Default::default());
            let (_, basis) = f.inspect().await;
            match change {
                "rate" => {
                    f.colleague(&[("sequence.settings", json!({"fps":30}))]);
                }
                "edge" => {
                    f.colleague(&[("timeline.rateStretch", json!({"clip":next,"edge":"out","delta":SECOND/4}))]);
                }
                _ => {
                    f.colleague(&[("effect.setParam", json!({"clip":distant,"effect":"opacity","param":"opacity","value":0.55}))]);
                }
            }
            let params = if command == "timeline.rateStretch" {
                json!({"clip":middle,"edge":"out","delta":SECOND/24})
            } else if command == "clip.frameHold" {
                json!({"clips":[middle],"time":SECOND+SECOND/2})
            } else if command.starts_with("clip.") {
                json!({"clip":middle,"time":SECOND+SECOND/2,"duration":127008000000_i64})
            } else {
                json!({})
            };
            let mut step = json!({"command":command,"params":params});
            if matches!(command, "timeline.slideLeft" | "trim.previous") {
                step["on"] = json!([middle]);
            }
            assert_refused_for_an_agent(&f, &basis, step).await;
            f.shutdown().await;
        }
    }
}
