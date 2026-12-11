//! String LUT references resolve project-owned values.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod common;
use common::*;
use kition_film_project::ProjectLut;
use serde_json::json;

async fn named_lut_pair() {
    let command = "lut.remove";
    for related in [true, false] {
        let f = Fixture::new(1);
        rewrite(&f.file(), |p| {
            for id in ["mine", "other"] {
                p.luts.push(ProjectLut {
                    id: id.into(),
                    name: id.into(),
                    source_path: None,
                    format: "cube".into(),
                    text: "LUT_1D_SIZE 2\n0 0 0\n1 1 1\n".into(),
                });
            }
        });
        let (_, basis) = f.inspect().await;
        rewrite(&f.file(), |p| {
            let lut = p.luts.iter_mut().find(|lut| lut.id == if related { "mine" } else { "other" }).unwrap();
            lut.name = "Theirs".into();
        });
        let params = json!({"id":"lib:mine"});
        let before = std::fs::read(f.file()).unwrap();
        let refused = f.refused("run", json!({"basis":basis,"steps":[{"command":command,"params":params}]})).await;
        assert_eq!(refused["error"]["code"], "unknown-command", "{command}/related={related}: {refused}");
        assert!(refused["error"]["message"].as_str().unwrap_or_default().contains("effect.apply {id, effect: {kind"), "{command}: {refused}");
        assert_eq!(std::fs::read(f.file()).unwrap(), before, "{command}/related={related}");
        f.shutdown().await;
    }
}

// `lut.remove` is the editor's; its premises are asserted on the editor's path (wasm tests
// `declarations_independent/effects.rs` row "lut.remove", `color_compare.rs`
// `color_paths_compare_video_eligibility_preferred_effects_library_refs_and_all_addresses`).
#[tokio::test(flavor = "multi_thread")]
async fn named_lut_removal_is_refused_for_an_agent() {
    named_lut_pair().await;
}
