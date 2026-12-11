//! Automation boundary evaluation consumes the strip mode.
mod common;
use common::*;
use kition_film_kit::FilmDocument;
use kition_kit::KitDocument;
use serde_json::{Value, json};

/// What an agent uses instead of the editor's `command` (`agent.editorOnly` in `kit.json`).
fn kept_way(command: &str) -> String {
    let manifest: Value = serde_json::from_str(include_str!("../../../kit.json")).unwrap();
    manifest["agent"]["editorOnly"]
        .get(command)
        .or_else(|| manifest["agent"]["editorOnly"].get(format!("{}.*", command.split('.').next().unwrap_or_default())))
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| panic!("{command} is not the editor's"))
        .to_owned()
}

#[tokio::test(flavor = "multi_thread")]
async fn writing_automation_is_refused_for_an_agent() {
    for change in ["mode", "pan"] {
        let mut doc = FilmDocument::open(FILE, &project(1)).unwrap();
        let strip = doc.inspect().unwrap()["sequence"]["audio"][0]["id"].clone();
        doc.execute("mixer.setStrip", json!({"strip":strip,"volume":-6,"mode":"read"})).unwrap();
        for (time, value) in [(0, -12), (3 * SECOND, -24)] {
            doc.execute("mixer.setKeyframe", json!({"strip":strip,"time":time,"value":value})).unwrap();
        }
        let fixture = Fixture::from_bytes(&doc.save(None).unwrap(), Default::default());
        let (_, basis) = fixture.inspect().await;
        fixture
            .colleague(&[("mixer.setStrip", if change == "mode" { json!({"strip":strip,"mode":"off"}) } else { json!({"strip":strip,"pan":0.25}) })]);
        let before = std::fs::read(fixture.file()).unwrap();
        let error = fixture
            .refused(
                "run",
                json!({"basis":basis,"steps":[{"command":"mixer.writeAutomation","params":{"strip":strip,"points":[[SECOND,-9],[2*SECOND,-18]]}}]}),
            )
            .await;
        assert_eq!(error["error"]["code"], "unknown-command", "{change}: {error}");
        let instead: String = kept_way("mixer.writeAutomation").chars().take(40).collect();
        assert!(error["error"]["message"].as_str().unwrap_or_default().contains(&instead), "{change}: {error}");
        assert_eq!(std::fs::read(fixture.file()).unwrap(), before, "{change}: the refused call changed the file");
        fixture.shutdown().await;
    }
}
