//! Color patches retain both assigned color fields and the normalized legacy label.
mod common;
use common::*;
use serde_json::json;

#[tokio::test(flavor = "multi_thread")]
async fn color_settings_are_refused_for_an_agent() {
    for same_field in [false, true] {
        let f = Fixture::new(1);
        let (_, basis) = f.inspect().await;
        f.colleague(&[("sequence.colorSettings", if same_field { json!({"wideGamut":true}) } else { json!({"autoToneMap":false}) })]);
        let before = std::fs::read(f.file()).unwrap();
        let error = f.refused("run", json!({"basis":basis,"steps":[{"command":"sequence.colorSettings","params":{"wideGamut":false}}]})).await;
        assert_eq!(error["error"]["code"], "unknown-command", "same_field={same_field}: {error}");
        assert!(
            error["error"]["message"].as_str().unwrap_or_default().contains("nothing in the agent's set: sequence.settings {id"),
            "same_field={same_field}: {error}"
        );
        assert_eq!(std::fs::read(f.file()).unwrap(), before);
        f.shutdown().await;
    }
}
