//! Source dimensions matter only to presets that scale geometry.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod common;
use common::*;
use kition_film_project::{ClipId, ItemId, ParamValue};
use serde_json::json;

#[tokio::test(flavor = "multi_thread")]
async fn presets_after_a_source_or_effect_change_are_refused_for_an_agent() {
    for preset in ["Fade In", "PiP 35% Upper Right"] {
        for change in ["source-size", "assigned-effect", "source-name"] {
            let f = Fixture::new(1);
            let (q, basis) = f.inspect().await;
            let sequence = ItemId(q["id"].as_u64().unwrap());
            let clip = ClipId(v1(&q)[0]);
            let source = ItemId(q["video"][0]["items"][0]["item"].as_u64().unwrap());
            rewrite(&f.file(), |p| match change {
                "source-size" => p.item_mut(source).unwrap().as_media_mut().unwrap().info.video.as_mut().unwrap().width = 640,
                "source-name" => p.item_mut(source).unwrap().name = "Colleague".into(),
                _ => {
                    let it = p.sequence_mut(sequence).unwrap().find_item_mut(clip).unwrap().1;
                    let id = if preset == "Fade In" { "opacity" } else { "motion" };
                    let param = if preset == "Fade In" { "opacity" } else { "scale" };
                    it.effect_mut(id).unwrap().param_mut(param).unwrap().value = ParamValue::Float(0.5);
                }
            });
            let before = std::fs::read(f.file()).unwrap();
            let error =
                f.refused("run", json!({"basis":basis,"steps":[{"command":"preset.apply","params":{"clips":[clip.0],"preset":preset}}]})).await;
            let label = format!("{preset}/{change}");
            assert_eq!(error["error"]["code"], "unknown-command", "{label}: {error}");
            assert!(
                error["error"]["message"]
                    .as_str()
                    .is_some_and(|message| message.contains("For an agent there is nothing in the agent's set: effect.apply {id, effect")),
                "{label}: {error}"
            );
            assert_eq!(std::fs::read(f.file()).unwrap(), before, "{label}");
            f.shutdown().await;
        }
    }
}
