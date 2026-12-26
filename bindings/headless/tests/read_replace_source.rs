//! Replacement reads implicit media and preserves other clip fields.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod common;
use common::*;
use kition_film_kit::FilmDocument;
use kition_film_project::{ClipId, ItemId, Label, ParamValue};
use kition_kit::KitDocument;
use serde_json::json;

async fn choose(f: &Fixture, source: u64, clip: u64) {
    let _ = f.inspect().await;
    let view = f.kits.open(kition_kits::Caller::User, FILE).await.unwrap();
    for (command, params) in
        [("project.select", json!({"items":[source]})), ("source.open", json!({"id":source})), ("timeline.select", json!({"clips":[clip]}))]
    {
        f.kits.execute(kition_kits::Caller::User, view.kit_id, &view.document_id, command, params.as_object().unwrap().clone()).await.unwrap();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn replacements_after_a_source_or_target_change_are_refused_for_an_agent() {
    for command in ["clip.replaceFromSource", "clip.replaceFromSourceMatchFrame", "clip.replaceFromBin"] {
        for change in ["source-name", "source-label", "source-metadata", "target-effect", "target-time"] {
            let mut doc = FilmDocument::open(FILE, &project(1)).unwrap();
            let source =
                doc.execute("item.newOfflineFile", json!({"name":"Observed source","duration":1016064000000_i64,"audio":false})).unwrap()["item"]
                    .as_u64()
                    .unwrap();
            let f = Fixture::from_bytes(&doc.save(None).unwrap(), Default::default());
            let (q, _) = f.inspect().await;
            let sequence = ItemId(q["id"].as_u64().unwrap());
            let clip = ClipId(v1(&q)[0]);
            choose(&f, source, clip.0).await;
            let (_, basis) = f.inspect().await;
            rewrite(&f.file(), |p| match change {
                "source-name" => p.item_mut(ItemId(source)).unwrap().name = "Colleague source".into(),
                "source-label" => {
                    let item = p.item_mut(ItemId(source)).unwrap();
                    item.label = if item.label == Label::Green { Label::Iris } else { Label::Green };
                }
                "source-metadata" => {
                    p.item_mut(ItemId(source)).unwrap().metadata.insert("note".into(), "Colleague".into());
                }
                "target-effect" => {
                    p.sequence_mut(sequence)
                        .unwrap()
                        .find_item_mut(clip)
                        .unwrap()
                        .1
                        .effect_mut("opacity")
                        .unwrap()
                        .param_mut("opacity")
                        .unwrap()
                        .value = ParamValue::Float(0.37);
                }
                _ => p.sequence_mut(sequence).unwrap().find_item_mut(clip).unwrap().1.start.0 += SECOND / 10,
            });
            choose(&f, source, clip.0).await;
            let before = std::fs::read(f.file()).unwrap();
            let error = f.refused("run", json!({"basis":basis,"steps":[{"command":command,"params":{"clips":[clip.0]}}]})).await;
            let label = format!("{command}/{change}");
            assert_eq!(error["error"]["code"], "unknown-command", "{label}: {error}");
            assert!(
                error["error"]["message"]
                    .as_str()
                    .is_some_and(|message| message.contains("For an agent there is nothing in the agent's set: clip.set {ids")),
                "{label}: {error}"
            );
            assert_eq!(std::fs::read(f.file()).unwrap(), before, "{label}");
            f.shutdown().await;
        }
    }
}
