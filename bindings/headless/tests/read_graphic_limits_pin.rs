//! Graphic defaults consume the destination frame and successor boundary.
mod common;
use common::*;
use kition_film_kit::FilmDocument;
use kition_film_project::{ClipId, ItemId};
use kition_kit::KitDocument;
use serde_json::json;

fn fixture() -> (Fixture, u64, u64, u64) {
    let mut doc = FilmDocument::create(FILE, 320, 180).unwrap();
    let graphic =
        doc.execute("graphics.newText", json!({"text":"Title","newClip":true,"track":0,"time":0,"duration":{"seconds": 1}})).unwrap()["clip"]
            .as_u64()
            .unwrap();
    let item = doc.execute("item.newColorMatte", json!({"duration":{"seconds": 1}})).unwrap()["item"].as_u64().unwrap();
    let next = doc.execute("timeline.place", json!({"item":item,"track":"V1","time":{"seconds": 10}})).unwrap()["clips"][0].as_u64().unwrap();
    (Fixture::from_bytes(&doc.save(None).unwrap(), Default::default()), graphic, next, item)
}

// `graphics.resetDuration` is the editor's; its premises are asserted on the editor's path
// (wasm tests `declarations_independent/effects.rs` row "graphics.resetDuration",
// `graphics_compare.rs` `existing_graphic_paths_compare_explicit_selected_and_point_targets_with_shared_peers`),
// and that it stops at the next clip in `closed_commands_editor_path.rs`
// `a_graphics_reset_duration_stops_at_the_next_clip_on_its_track`.
#[tokio::test(flavor = "multi_thread")]
async fn resetting_a_graphics_duration_is_refused_for_an_agent() {
    for change in ["next-start", "nearer-successor", "rate", "next-name", "later-append"] {
        let (f, graphic, next, item) = fixture();
        let (sequence, basis) = f.inspect().await;
        let sequence = ItemId(sequence["id"].as_u64().unwrap());
        match change {
            "next-start" => rewrite(&f.file(), |project| {
                project.sequence_mut(sequence).unwrap().find_item_mut(ClipId(next)).unwrap().1.start.0 = 7 * SECOND;
            }),
            "nearer-successor" => {
                f.colleague(&[("timeline.place", json!({"item":item,"track":"V1","time":{"seconds": 5}}))]);
            }
            "rate" => {
                f.colleague(&[("sequence.settings", json!({"fps":25}))]);
            }
            "next-name" => {
                f.colleague(&[("clip.rename", json!({"clip":next,"name":"Unrelated"}))]);
            }
            "later-append" => {
                f.colleague(&[("timeline.place", json!({"item":item,"track":"V1","time":{"seconds": 30}}))]);
            }
            _ => unreachable!(),
        }
        let before = std::fs::read(f.file()).unwrap();
        let refused = f
            .refused(
                "run",
                json!({"basis":basis,"steps":[{"command":"graphics.resetDuration","params":{"clip":graphic,"duration":{"seconds": 20}}}]}),
            )
            .await;
        assert_eq!(refused["error"]["code"], "unknown-command", "{change}: {refused}");
        assert!(refused["error"]["message"].as_str().unwrap_or_default().contains("graphics.set {id, layers}"), "{change}: {refused}");
        assert_eq!(std::fs::read(f.file()).unwrap(), before, "{change}");
        f.shutdown().await;
    }
}

// `graphics.resetAllParameters` is the editor's; its premises are asserted on the editor's path
// (wasm tests `declarations_independent/effects.rs` row "graphics.resetAllParameters",
// `graphics_compare.rs` `existing_graphic_paths_compare_explicit_selected_and_point_targets_with_shared_peers`).
#[tokio::test(flavor = "multi_thread")]
async fn resetting_graphic_parameters_is_refused_for_an_agent() {
    for change in ["width", "height", "unrelated-sample-rate"] {
        let (f, graphic, _, _) = fixture();
        let (_, basis) = f.inspect().await;
        let params = match change {
            "width" => json!({"width":640}),
            "height" => json!({"height":360}),
            _ => json!({"sampleRate":44100}),
        };
        f.colleague(&[("sequence.settings", params)]);
        let before = std::fs::read(f.file()).unwrap();
        let refused = f.refused("run", json!({"basis":basis,"steps":[{"command":"graphics.resetAllParameters","params":{"clip":graphic}}]})).await;
        assert_eq!(refused["error"]["code"], "unknown-command", "{change}: {refused}");
        assert!(refused["error"]["message"].as_str().unwrap_or_default().contains("graphics.set {id, layers}"), "{change}: {refused}");
        assert_eq!(std::fs::read(f.file()).unwrap(), before, "{change}");
        f.shutdown().await;
    }
}
