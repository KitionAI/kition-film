//! Compound placement retains its free-lane and source-channel decisions.
mod common;
use common::*;
use kition_film_kit::FilmDocument;
use kition_kit::KitDocument;
use serde_json::json;

#[tokio::test(flavor = "multi_thread")]
async fn compound_sound_placement_refuses_changed_lanes_and_sources() {
    for command in ["timeline.placeMany", "sound.phrase", "audio.bed"] {
        for change in ["lane", "channels", "unrelated"] {
            let mut doc = FilmDocument::create(FILE, 64, 36).unwrap();
            let item = doc.execute("item.newBarsAndTone", json!({"duration":508032000000_i64})).unwrap()["item"].clone();
            let f = Fixture::from_bytes(&doc.save(None).unwrap(), Default::default());
            let (details, basis) = f.read().await;
            let sequence = details["sequences"][0]["id"].clone();
            let agent_item = item_id(&item);
            match change {
                "lane" => {
                    f.colleague(&[("timeline.setTrack", json!({"track":"A1","locked":true}))]);
                }
                "channels" => {
                    f.colleague(&[("clip.audioChannels", json!({"items":[item],"format":"mono","clips":[[0],[1]]}))]);
                }
                _ => rewrite(&f.file(), |project| project.name = "Unrelated".into()),
            }
            let params = match command {
                "timeline.placeMany" => json!({"sequence":sequence,"items":[{"item":agent_item,"start":0}]}),
                "sound.phrase" => json!({"sequence":sequence,"preset":"click","start":0,"items":{"click":agent_item}}),
                _ => json!({"sequence":sequence,"item":agent_item,"start":0}),
            };
            let result = f.call("run", json!({"basis":basis,"steps":[{"command":command,"params":params}]})).await;
            if change == "unrelated" {
                assert!(result.is_ok(), "{command}/{change}: {result:?}");
            } else {
                let error = result.expect_err("a changed compound-placement input must refuse");
                assert_eq!(error["error"]["code"], "conflict", "{command}/{change}: {error}");
            }
            f.shutdown().await;
        }
    }
}
