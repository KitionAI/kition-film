//! Deleting a submix is the editor's: an agent's call of it is refused, naming the kept way. Its
//! premises are compared on the editor's path in
//! `bindings/wasm/tests/declarations_independent/mixer_recording_compare.rs`.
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
async fn deleting_a_submix_is_refused_for_an_agent() {
    for change in ["bus", "new-output", "new-send", "unrelated-name"] {
        let mut doc = FilmDocument::open(FILE, &project(1)).unwrap();
        let seen = doc.inspect().unwrap();
        let audio = seen["sequence"]["audio"][0]["id"].clone();
        let clip = seen["sequence"]["video"][0]["clips"][0]["clip"].clone();
        let bus = doc.execute("mixer.addSubmix", json!({"name":"Bus"})).unwrap()["id"].clone();
        let f = Fixture::from_bytes(&doc.save(None).unwrap(), Default::default());
        let (_, basis) = f.inspect().await;
        match change {
            "bus" => {
                f.colleague(&[("mixer.setStrip", json!({"strip":bus,"volume":-9}))]);
            }
            "new-output" => {
                f.colleague(&[("mixer.setStrip", json!({"strip":audio,"output":bus}))]);
            }
            "new-send" => {
                f.colleague(&[("mixer.addSend", json!({"strip":audio,"target":bus}))]);
            }
            _ => {
                f.colleague(&[("clip.rename", json!({"clip":clip,"name":"Unrelated"}))]);
            }
        }
        assert_refused_to_an_agent(
            &f,
            json!({"basis":basis,"steps":[{"command":"mixer.deleteSubmix","params":{"strip":bus}}]}),
            "mixer.deleteSubmix",
        )
        .await;
        f.shutdown().await;
    }
}
