//! Submix routing eligibility consumes both strip positions.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod common;
use common::*;
use kition_film_kit::FilmDocument;
use kition_film_project::ItemId;
use kition_kit::KitDocument;
use serde_json::json;

async fn routing_pairs(changes: &[&str]) {
    let mut failures = Vec::new();
    for command in ["mixer.setStrip", "mixer.addSend", "mixer.setSend"] {
        for change in changes.iter().copied() {
            let mut doc = FilmDocument::open(FILE, &project(1)).unwrap();
            let sequence = ItemId(doc.inspect().unwrap()["sequence"]["id"].as_u64().unwrap());
            let mut strips = Vec::new();
            for n in 0..5 {
                strips.push(doc.execute("mixer.addSubmix", json!({"name":format!("Bus {n}")})).unwrap()["id"].as_u64().unwrap());
            }
            let (source, target) = (strips[0], strips[2]);
            if command == "mixer.setSend" {
                // The existing send remains valid after the source moves: the
                // fifth bus is still later than its new fourth position.
                doc.execute("mixer.addSend", json!({"strip":source,"target":strips[4]})).unwrap();
            }
            let f = Fixture::from_bytes(&doc.save(None).unwrap(), Default::default());
            let (_, basis) = f.inspect().await;
            rewrite(&f.file(), |p| {
                let tracks = &mut p.sequence_mut(sequence).unwrap().submix_tracks;
                match change {
                    // The target stays at index 2 when the source crosses it.
                    "across" => tracks.swap(0, 3),
                    "before" => tracks.swap(0, 1),
                    "target-before" => tracks.swap(2, 3),
                    _ => tracks[0].name = "Colleague".into(),
                }
            });
            // The requested predicate itself changes only for the crossing.
            // This checks the kit's real derived provider on both saved files,
            // independently of the SDK's atomic derived-change bookkeeping.
            let pair = format!("{source}_{target}");
            let original = doc.derived(&[json!(sequence.0)], &["mixerRoutes".into()]).unwrap();
            let current =
                FilmDocument::open(FILE, &std::fs::read(f.file()).unwrap()).unwrap().derived(&[json!(sequence.0)], &["mixerRoutes".into()]).unwrap();
            assert_eq!(original.iter().find(|values| values.id == sequence.0).unwrap().values["mixerRoutes"][&pair], true);
            assert_eq!(current.iter().find(|values| values.id == sequence.0).unwrap().values["mixerRoutes"][&pair], change != "across");
            let params = match command {
                "mixer.setStrip" => json!({"strip":source,"output":target}),
                "mixer.addSend" => json!({"strip":source,"target":target}),
                _ => json!({"strip":source,"send":0,"target":target}),
            };
            // The three are the editor's (`kit.json` `agent.editorOnly`): an agent's call is refused
            // naming the kept way, and the file stays as it was.
            let before = std::fs::read(f.file()).unwrap();
            let result = f.call("run", json!({"basis":basis,"steps":[{"command":command,"params":params}]})).await;
            match result {
                Err(error)
                    if error["error"]["code"] == "unknown-command"
                        && error["error"]["message"].as_str().unwrap_or_default().contains("effect.setParam {id, effect: <the volume") => {}
                other => failures.push(format!("{command}/{change}: not refused as the editor's command: {other:?}")),
            }
            if std::fs::read(f.file()).unwrap() != before {
                failures.push(format!("{command}/{change}: a refused call changed the file"));
            }
            f.shutdown().await;
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

// `mixer.setStrip {output}`, `mixer.addSend` and `mixer.setSend {target}` are the editor's; their
// premise is `effects_compare.rs`'s `submix_routing_projection_holds_relative_eligibility_instead_of_absolute_indices`,
// and what they store is asserted on the editor's path (wasm `closed_commands_editor_path.rs`
// `submix_routing_stores_the_output_and_send_target_and_keeps_the_strips_name`).
#[tokio::test(flavor = "multi_thread")]
async fn submix_routing_after_a_crossing_or_a_rename_is_refused_for_an_agent() {
    routing_pairs(&["across", "name"]).await;
}

// Each source/target predicate has its own computed fact identity.
#[tokio::test(flavor = "multi_thread")]
async fn submix_routing_after_other_pairs_reorder_is_refused_for_an_agent() {
    routing_pairs(&["before", "target-before"]).await;
}
