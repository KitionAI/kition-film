//! Frame-space mask inputs and unrelated label changes.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod common;
use common::*;
use kition_film_project::ItemId;
use serde_json::json;

// Masks are the editor's; their premises are asserted on the editor's path (wasm tests
// `declarations_independent/effects.rs` rows "mask.add" and "mask.moveVertex", `masks_compare.rs`
// `mask_paths_compare_target_effect_mask_defaults_geometry_and_animation`, `effects_compare.rs`
// `mask_projection_matches_the_committed_source_and_mapping_reading`).
#[tokio::test(flavor = "multi_thread")]
async fn adding_a_mask_after_a_size_or_name_change_is_refused_for_an_agent() {
    for change in ["source-size", "sequence-size", "source-metadata", "clip-name"] {
        let f = Fixture::new(4);
        // This branch uses the fitting ratio: render/src/lib.rs::motion_matrix.
        // A resolved Motion position without fitting does not consume sequence size.
        let before = kition_film_kit::FilmDocument::open(FILE, &std::fs::read(f.file()).unwrap()).unwrap();
        use kition_kit::KitDocument;
        let id = before.inspect().unwrap()["sequence"]["video"][0]["items"][0]["clip"].clone();
        f.colleague(&[("timeline.select", json!({"clips":[id]})), ("clip.scaleToFrameSize", json!({}))]);
        let (sequence, basis) = f.inspect().await;
        let clip = v1(&sequence)[0];
        let source = sequence["video"][0]["items"][0]["item"].as_u64().unwrap();
        if change == "clip-name" {
            f.colleague(&[("clip.rename", json!({"clip":clip,"name":"Theirs"}))]);
        } else if change == "sequence-size" {
            f.colleague(&[("sequence.settings", json!({"width":640}))]);
        } else {
            rewrite(&f.file(), |project| {
                let item = project.item_mut(ItemId(source)).unwrap();
                if change == "source-size" {
                    item.as_media_mut().unwrap().info.video.as_mut().unwrap().width = 640;
                } else {
                    item.metadata.insert("description".into(), "Theirs".into());
                }
            });
        }
        let before = std::fs::read(f.file()).unwrap();
        let refused = f.refused("run", json!({"basis":basis,"steps":[{"command":"mask.add","params":{"clip":clip,"shape":"ellipse"}}]})).await;
        assert_eq!(refused["error"]["code"], "unknown-command", "{change}: {refused}");
        assert!(refused["error"]["message"].as_str().unwrap_or_default().contains("effect.apply {id, effect: {kind"), "{change}: {refused}");
        assert_eq!(std::fs::read(f.file()).unwrap(), before, "{change}");
        f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn mask_writes_after_a_sequence_resize_are_refused_for_an_agent() {
    // masks.rs::add and edit_mask -> frame_to_clip -> motion_matrix: sequence
    // width/height enter the matrix only via default position or fitting. Placement
    // resolved position/anchor, so fitting is the only live dependency here.
    for command in ["mask.add", "mask.moveVertex"] {
        for fitting in [false, true] {
            let f = Fixture::new(4);
            let mut doc = kition_film_kit::FilmDocument::open(FILE, &std::fs::read(f.file()).unwrap()).unwrap();
            use kition_kit::KitDocument;
            let clip = doc.inspect().unwrap()["sequence"]["video"][0]["items"][0]["clip"].clone();
            doc.execute("mask.add", json!({"clip":clip,"shape":"ellipse"})).unwrap();
            if fitting {
                doc.execute("timeline.select", json!({"clips":[clip]})).unwrap();
                doc.execute("clip.scaleToFrameSize", json!({})).unwrap();
            }
            std::fs::write(f.file(), doc.save(None).unwrap()).unwrap();
            let (_, basis) = f.inspect().await;
            f.colleague(&[("sequence.settings", json!({"width":640,"height":360}))]);
            let params =
                if command == "mask.add" { json!({"clip":clip,"shape":"ellipse"}) } else { json!({"clip":clip,"mask":0,"vertex":0,"to":[80,45]}) };
            let before = std::fs::read(f.file()).unwrap();
            let refused = f.refused("run", json!({"basis":basis,"steps":[{"command":command,"params":params}]})).await;
            assert_eq!(refused["error"]["code"], "unknown-command", "{command}/fitting={fitting}: {refused}");
            assert!(refused["error"]["message"].as_str().unwrap_or_default().contains("effect.apply {id, effect: {kind"), "{command}: {refused}");
            assert_eq!(std::fs::read(f.file()).unwrap(), before, "{command}/fitting={fitting}");
            f.shutdown().await;
        }
    }
}
