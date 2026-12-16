//! The slip commands and keys are the editor's: an agent's call of them is refused, naming the
//! kept way (`timeline.trim` with mode `slip`). Their premises are compared on the editor's path in
//! `bindings/wasm/tests/declarations_independent/slip_paths_compare.rs`.
mod common;
use common::*;
use kition_film_kit::FilmDocument;
use kition_kit::KitDocument;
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
async fn slip_keys_are_refused_for_an_agent() {
    for command in ["timeline.slip", "timeline.slipLeft", "timeline.slipRight", "timeline.slipLeft5", "timeline.slipRight5"] {
        for change in ["source", "bounds", "name"] {
            let mut doc = FilmDocument::open(FILE, &project(1)).unwrap();
            let parent = doc.execute("item.newColorMatte", json!({"duration":1016064000000_i64})).unwrap()["item"].clone();
            let sub = doc.execute("clip.makeSubclip", json!({"id":parent,"start":0,"end":3*SECOND,"restrictTrims":true})).unwrap()["item"].clone();
            let clip =
                doc.execute("timeline.place", json!({"item":sub,"track":"V2","time":2*SECOND,"sourceIn":SECOND,"duration":SECOND})).unwrap()["clips"]
                    [0]
                .clone();
            let f = Fixture::from_bytes(&doc.save(None).unwrap(), Default::default());
            let (_, basis) = f.inspect().await;
            match change {
                "source" => {
                    f.colleague(&[("timeline.slip", json!({"clip":clip,"delta":2 * 10_594_584_000_i64}))]);
                }
                "bounds" => {
                    f.colleague(&[("clip.editSubclip", json!({"id":sub,"start":0,"end":2*SECOND,"restrictTrims":true}))]);
                }
                _ => {
                    f.colleague(&[("clip.rename", json!({"clip":clip,"name":"Unused name"}))]);
                }
            }
            let step = if command == "timeline.slip" {
                json!({"command":command,"params":{"clip":clip,"delta":{"frames":1}}})
            } else {
                json!({"command":command,"on":[clip],"params":{}})
            };
            assert_refused_to_an_agent(&f, json!({"basis":basis,"steps":[step]}), command).await;
            f.shutdown().await;
        }
    }
}
