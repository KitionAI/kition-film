//! Independently saved writers for implicit layout and preset facts.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod common;
use common::*;
use kition_film_project::{ItemId, ItemKind};
use serde_json::json;

/// What an agent is told to use instead of a Project panel command.
const PANEL: &str = "nothing: the Project panel's bins, views and items are the person's";

// The freeform layout is the editor's; its premises are asserted on the editor's path (wasm tests
// `declarations_independent/media.rs` row "project.freeform.resize", `layout_compare.rs`
// `layout_paths_compare_target_precedence_bin_defaults_visibility_and_literal_names`).
#[tokio::test(flavor = "multi_thread")]
async fn resizing_a_card_is_refused_for_an_agent() {
    for related in [true, false] {
        let f = Fixture::new(3);
        let (seq, _) = f.inspect().await;
        let first = seq["video"][0]["items"][0]["item"].as_u64().unwrap();
        let mine = seq["video"][0]["items"][1]["item"].as_u64().unwrap();
        let (_, basis) = f.inspect().await;
        f.colleague(&[if related {
            ("project.freeform.move", json!({"positions":{first.to_string():[40,400]},"snap":false}))
        } else {
            ("clip.rename", json!({"item":first,"name":"unrelated"}))
        }]);
        let before = std::fs::read(f.file()).unwrap();
        let refused =
            f.refused("run", json!({"basis":basis,"steps":[{"command":"project.freeform.resize","params":{"items":[mine],"size":200}}]})).await;
        assert_eq!(refused["error"]["code"], "unknown-command", "related={related}: {refused}");
        assert!(refused["error"]["message"].as_str().unwrap_or_default().contains(PANEL), "{refused}");
        assert_eq!(std::fs::read(f.file()).unwrap(), before, "related={related}");
        f.shutdown().await;
    }
}

// Arrangements are the editor's; their premises are asserted on the editor's path (wasm tests
// `declarations_independent/media.rs` row "project.freeform.restoreArrangement", `layout_compare.rs`
// `layout_paths_compare_target_precedence_bin_defaults_visibility_and_literal_names`).
#[tokio::test(flavor = "multi_thread")]
async fn restoring_an_arrangement_is_refused_for_an_agent() {
    for related in [true, false] {
        let f = Fixture::new(2);
        f.colleague(&[("project.freeform.saveArrangement", json!({"name":"mine"}))]);
        let (seq, basis) = f.inspect().await;
        let item = seq["video"][0]["items"][0]["item"].as_u64().unwrap();
        rewrite(&f.file(), |p| {
            p.item_mut(ItemId(item))
                .unwrap()
                .metadata
                .insert(format!("Freeform Arrangement: {}", if related { "mine" } else { "other" }), "100,200,128".into());
        });
        let before = std::fs::read(f.file()).unwrap();
        let refused =
            f.refused("run", json!({"basis":basis,"steps":[{"command":"project.freeform.restoreArrangement","params":{"name":"mine"}}]})).await;
        assert_eq!(refused["error"]["code"], "unknown-command", "related={related}: {refused}");
        assert!(refused["error"]["message"].as_str().unwrap_or_default().contains(PANEL), "{refused}");
        assert_eq!(std::fs::read(f.file()).unwrap(), before, "related={related}");
        f.shutdown().await;
    }
}

// Presets are the editor's; their premises are asserted on the editor's path (wasm tests
// `declarations_independent/media.rs` row "preset.apply", `media_compare.rs` rows "preset.apply"
// ("source dimensions for geometric preset", "whole Clip holds unrelated name")).
#[tokio::test(flavor = "multi_thread")]
async fn a_geometric_preset_is_refused_for_an_agent() {
    for related in [true, false] {
        let f = Fixture::new(2);
        let (seq, basis) = f.inspect().await;
        let clip = seq["video"][0]["items"][0]["clip"].as_u64().unwrap();
        let item = seq["video"][0]["items"][0]["item"].as_u64().unwrap();
        rewrite(&f.file(), |p| {
            let it = p.item_mut(ItemId(item)).unwrap();
            if related {
                if let ItemKind::Media(media) = &mut it.kind {
                    media.info.video.as_mut().unwrap().width += 320;
                } else {
                    panic!("fixture source must have media dimensions")
                }
            } else {
                it.name = "unrelated".into();
            }
        });
        let before = std::fs::read(f.file()).unwrap();
        let refused = f
            .refused("run", json!({"basis":basis,"steps":[{"command":"preset.apply","params":{"clips":[clip],"preset":"PiP 35% Upper Right"}}]}))
            .await;
        assert_eq!(refused["error"]["code"], "unknown-command", "related={related}: {refused}");
        assert!(refused["error"]["message"].as_str().unwrap_or_default().contains("effect.apply {id, effect: {kind"), "{refused}");
        assert_eq!(std::fs::read(f.file()).unwrap(), before, "related={related}");
        f.shutdown().await;
    }
}

// See `a_geometric_preset_is_refused_for_an_agent` for the editor-path tests.
#[tokio::test(flavor = "multi_thread")]
async fn an_effect_preset_is_refused_for_an_agent() {
    for related in [true, false] {
        let f = Fixture::new(2);
        let (seq, basis) = f.inspect().await;
        let clip = v1(&seq)[0];
        f.colleague(&[if related { opacity(clip, 0.5) } else { ("clip.rename", json!({"clip":clip,"name":"unrelated"})) }]);
        let before = std::fs::read(f.file()).unwrap();
        let refused =
            f.refused("run", json!({"basis":basis,"steps":[{"command":"preset.apply","params":{"clips":[clip],"preset":"Fade In"}}]})).await;
        assert_eq!(refused["error"]["code"], "unknown-command", "related={related}: {refused}");
        assert!(refused["error"]["message"].as_str().unwrap_or_default().contains("effect.apply {id, effect: {kind"), "{refused}");
        assert_eq!(std::fs::read(f.file()).unwrap(), before, "related={related}");
        f.shutdown().await;
    }
}

// Sorting the Project panel is the editor's; its premises are asserted on the editor's path (wasm
// tests `declarations_independent/media.rs` row "project.sort", `metadata_compare.rs`
// `column_paths_compare_canonical_lookups_and_branches_without_metadata_reads`).
#[tokio::test(flavor = "multi_thread")]
async fn sorting_by_a_column_is_refused_for_an_agent() {
    for related in [true, false] {
        let f = Fixture::new(2);
        let (seq, _) = f.inspect().await;
        let item = seq["video"][0]["items"][0]["item"].as_u64().unwrap();
        f.colleague(&[("metadata.set", json!({"item":item,"field":"Rating","value":"A"}))]);
        let (_, basis) = f.inspect().await;
        f.colleague(&[("metadata.set", json!({"item":item,"field":"Rating","value":if related {""} else {"B"}}))]);
        let before = std::fs::read(f.file()).unwrap();
        let refused = f.refused("run", json!({"basis":basis,"steps":[{"command":"project.sort","params":{"column":"Rating"}}]})).await;
        assert_eq!(refused["error"]["code"], "unknown-command", "related={related}: {refused}");
        assert!(refused["error"]["message"].as_str().unwrap_or_default().contains(PANEL), "{refused}");
        assert_eq!(std::fs::read(f.file()).unwrap(), before, "related={related}");
        f.shutdown().await;
    }
}
