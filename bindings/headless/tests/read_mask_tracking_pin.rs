//! Tracking consumes source frames beyond the target's own fields.
mod common;
use common::*;
use kition_film_kit::FilmDocument;
use kition_film_project::ItemId;
use kition_kit::KitDocument;
use serde_json::json;

// Masks are the editor's; their premises are asserted on the editor's path (wasm tests
// `declarations_independent/effects.rs` rows "mask.add" and "mask.track", `masks_compare.rs`
// `mask_paths_compare_target_effect_mask_defaults_geometry_and_animation`, `effects_compare.rs`
// `mask_projection_matches_the_committed_source_and_mapping_reading`).
#[tokio::test(flavor = "multi_thread")]
async fn adding_a_mask_to_the_selection_is_refused_for_an_agent() {
    for selected_mask in [false, true] {
        let mut doc = FilmDocument::open(FILE, &project(2)).unwrap();
        let sequence = doc.inspect().unwrap()["sequence"].clone();
        let clips = v1(&sequence);
        doc.execute("mask.add", json!({"clip":clips[1],"shape":"polygon"})).unwrap();
        doc.execute("timeline.select", json!({"clips":[clips[1]],"linked":false})).unwrap();
        if !selected_mask {
            doc.execute("mask.select", json!({"none":true})).unwrap();
        }
        let f = Fixture::from_bytes(&doc.save(None).unwrap(), Default::default());
        let view = f.kits.open(kition_kits::Caller::User, FILE).await.unwrap();
        for (command, params) in [
            ("timeline.select", json!({"clips":[clips[1]],"linked":false})),
            ("mask.select", if selected_mask { json!({"clip":clips[1],"effect":1,"mask":0}) } else { json!({"none":true}) }),
        ] {
            f.kits.execute(kition_kits::Caller::User, view.kit_id, &view.document_id, command, params.as_object().unwrap().clone()).await.unwrap();
        }
        let (_, basis) = f.inspect().await;
        f.colleague(&[("clip.rename", json!({"clip":clips[0],"name":"Independent"}))]);
        let before = std::fs::read(f.file()).unwrap();
        let refused = f.refused("run", json!({"basis":basis,"steps":[{"command":"mask.add","params":{"shape":"polygon"}}]})).await;
        assert_eq!(refused["error"]["code"], "unknown-command", "selected_mask={selected_mask}: {refused}");
        assert!(refused["error"]["message"].as_str().unwrap_or_default().contains("effect.apply {id, effect: {kind"), "{refused}");
        assert_eq!(std::fs::read(f.file()).unwrap(), before, "selected_mask={selected_mask}");
        f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn mask_tracking_is_refused_for_an_agent() {
    for change in ["unchanged", "size", "rate", "name"] {
        let mut doc = FilmDocument::open(FILE, &project(1)).unwrap();
        let clip = doc.inspect().unwrap()["sequence"]["video"][0]["items"][0]["clip"].clone();
        let effect = doc.execute("mask.add", json!({"clip":clip,"shape":"rectangle"})).unwrap()["effect"].clone();
        let f = Fixture::from_bytes(&doc.save(None).unwrap(), Default::default());
        let (sequence, basis) = f.inspect().await;
        let source = sequence["video"][0]["items"][0]["item"].as_u64().unwrap();
        if change != "unchanged" {
            rewrite(&f.file(), |project| {
                let source = project.item_mut(ItemId(source)).unwrap();
                match change {
                    "size" => source.as_media_mut().unwrap().info.video.as_mut().unwrap().width = 640,
                    "rate" => {
                        source.as_media_mut().unwrap().info.video.as_mut().unwrap().frame_rate =
                            serde_json::from_value(json!({"numerator":30,"denominator":1})).unwrap()
                    }
                    _ => source.name = "Independent".into(),
                }
            });
        }
        let before = std::fs::read(f.file()).unwrap();
        let refused = f
            .refused(
                "run",
                json!({"basis":basis,"steps":[{"command":"mask.track","params":{
                    "clip":clip,"effect":effect,"mask":0,"frames":1,"wait":true
                }}]}),
            )
            .await;
        assert_eq!(refused["error"]["code"], "unknown-command", "{change}: {refused}");
        assert!(refused["error"]["message"].as_str().unwrap_or_default().contains("effect.apply {id, effect: {kind"), "{change}: {refused}");
        assert_eq!(std::fs::read(f.file()).unwrap(), before, "{change}");
        f.shutdown().await;
    }
}
