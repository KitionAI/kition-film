//! Transcript edits are the person's: an agent's call of them is refused, naming the kept way.
//! Their inputs (words, routes and audio geometry) are compared on the editor's path in
//! `bindings/wasm/tests/declarations_independent/transcript_paths_compare.rs`.
mod common;
use common::*;
use kition_film_kit::FilmDocument;
use kition_kit::KitDocument;
use serde_json::{Value, json};

fn words(text: &str) -> Value {
    json!({"words":[{"text":text,"start":SECOND/4,"end":SECOND/2,"speaker":0}]})
}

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
async fn transcript_edits_are_refused_for_an_agent() {
    for command in [
        "transcript.set",
        "transcript.delete",
        "transcript.renameSpeaker",
        "transcript.select",
        "transcript.lift",
        "transcript.extract",
        "transcript.removePauses",
        "transcript.removeFillers",
        "transcript.addCaptions",
    ] {
        for change in ["words", "name"] {
            let mut doc = FilmDocument::open(FILE, &project(0)).unwrap();
            let item = doc.execute("item.newBarsAndTone", json!({"duration":{"seconds": 2}})).unwrap()["item"].clone();
            doc.execute("timeline.place", json!({"item":item,"track":"V1","audioTrack":"A1","time":0})).unwrap();
            doc.execute("transcript.set", json!({"item":item,"transcript":words("um")})).unwrap();
            let f = Fixture::from_bytes(&doc.save(None).unwrap(), Default::default());
            let (_, basis) = f.inspect().await;
            if change == "words" {
                f.colleague(&[("transcript.set", json!({"item":item,"transcript":words("outside")}))]);
            } else {
                f.colleague(&[("clip.rename", json!({"item":item,"name":"Unrelated source name"}))]);
            }
            let params = match command {
                "transcript.set" => json!({"item":item,"transcript":words("assigned")}),
                "transcript.delete" => json!({"items":[item]}),
                "transcript.renameSpeaker" => json!({"item":item,"speaker":0,"name":"Assigned"}),
                "transcript.select" | "transcript.lift" | "transcript.extract" => json!({"from":0}),
                _ => json!({}),
            };
            assert_refused_to_an_agent(&f, json!({"basis":basis,"steps":[{"command":command,"params":params}]}), command).await;
            f.shutdown().await;
        }
    }
}
