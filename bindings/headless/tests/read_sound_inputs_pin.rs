//! Loudness matching and ducking are the editor's: an agent's call of them is refused, naming the
//! kept way. Their inputs (loudness sampling, ducking trigger membership) are compared on the
//! editor's path in `bindings/wasm/tests/declarations_independent/sound_paths_compare.rs`.
mod common;
use common::*;
use kition_film_kit::FilmDocument;
use kition_kit::KitDocument;
use serde_json::{Value, json};

fn sound_document() -> (FilmDocument, Value, Value) {
    let mut doc = FilmDocument::open(FILE, &project(1)).unwrap();
    let source = doc.execute("item.newBarsAndTone", json!({"duration":508032000000_i64})).unwrap()["item"].clone();
    let bed = doc.execute("timeline.place", json!({"item":source,"track":"V1","audioTrack":"A1","time":0})).unwrap()["clips"][1].clone();
    (doc, source, bed)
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
async fn loudness_matching_is_refused_for_an_agent() {
    for change in ["rate", "picture"] {
        let (mut doc, _, clip) = sound_document();
        doc.execute("audioMixing.setType", json!({"clips":[clip],"kind":"dialogue"})).unwrap();
        let f = Fixture::from_bytes(&doc.save(None).unwrap(), Default::default());
        let (_, basis) = f.inspect().await;
        f.colleague(&[("sequence.settings", if change == "rate" { json!({"sampleRate":44100}) } else { json!({"width":640}) })]);
        assert_refused_to_an_agent(
            &f,
            json!({"basis":basis,"steps":[{"command":"audioMixing.autoMatch","params":{"clips":[clip],"target":-23}}]}),
            "audioMixing.autoMatch",
        )
        .await;
        f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn ducking_is_refused_for_an_agent() {
    for change in ["add", "delete", "name", "empty-lane"] {
        let (mut doc, source, bed) = sound_document();
        doc.execute("audioMixing.setType", json!({"clips":[bed],"kind":"music"})).unwrap();
        let trigger = if change != "add" {
            let id = doc.execute("timeline.place", json!({"item":source,"track":"V2","audioTrack":"A2","time":0})).unwrap()["clips"][1].clone();
            doc.execute("audioMixing.setType", json!({"clips":[id],"kind":"dialogue"})).unwrap();
            id
        } else {
            Value::Null
        };
        let f = Fixture::from_bytes(&doc.save(None).unwrap(), Default::default());
        let (_, basis) = f.inspect().await;
        match change {
            "add" => {
                let id = f.colleague(&[("timeline.place", json!({"item":source,"track":"V2","audioTrack":"A2","time":0}))])[0]["clips"][1].clone();
                f.colleague(&[("audioMixing.setType", json!({"clips":[id],"kind":"dialogue"}))]);
            }
            "delete" => {
                f.colleague(&[("edit.delete", json!({"clips":[trigger]}))]);
            }
            "empty-lane" => {
                f.colleague(&[("sequence.addTracks", json!({"audio":1}))]);
            }
            _ => {
                f.colleague(&[("clip.rename", json!({"clip":trigger,"name":"Dialogue label"}))]);
            }
        }
        assert_refused_to_an_agent(
            &f,
            json!({"basis":basis,"steps":[{"command":"audioMixing.generateDucking","params":{"clips":[bed]}}]}),
            "audioMixing.generateDucking",
        )
        .await;
        f.shutdown().await;
    }
}
