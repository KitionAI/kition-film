mod common;
use common::*;
use serde_json::json;

// The selection and `clip.interpretFootage` are the editor's; the premises are asserted on the
// editor's path (wasm tests `declarations_independent/effects.rs` row "clip.interpretFootage",
// `media_targets_compare.rs`
// `media_targets_compare_explicit_empty_lists_project_precedence_timeline_sources_and_parent_bins`).
#[tokio::test(flavor = "multi_thread")]
async fn timeline_footage_interpretation_is_refused_for_an_agent() {
    const KEPT: &str = "nothing: the selection and track targets are the editor's";
    for related in [false, true] {
        let f = Fixture::new(0);
        let source = f.colleague(&[("item.newBarsAndTone", json!({"duration":{"seconds": 2}}))])[0]["item"].as_u64().unwrap();
        let clip = f.colleague(&[("timeline.place", json!({"item":source,"track":"V1","time":0}))])[0]["clips"][0].as_u64().unwrap();
        let before = std::fs::read(f.file()).unwrap();
        let refused = f
            .refused(
                "run",
                json!({"steps":[{"command":"timeline.select","params":{"clips":[clip],"linked":false}},{"command":"project.select","params":{"items":[]}}]}),
            )
            .await;
        assert_eq!(refused["error"]["code"], "unknown-command", "{refused}");
        assert!(refused["error"]["message"].as_str().unwrap_or_default().contains(KEPT), "{refused}");
        assert_eq!(std::fs::read(f.file()).unwrap(), before);
        let (_, basis) = f.inspect().await;
        if related {
            rewrite(&f.file(), |project| {
                project.item_mut(kition_film_project::ItemId(source)).unwrap().as_media_mut().unwrap().interpret.color_space =
                    Some(serde_json::from_value(json!("srgb")).unwrap());
            });
        } else {
            f.colleague(&[("clip.rename", json!({"item":source,"name":"Unused name"}))]);
        }
        let before = std::fs::read(f.file()).unwrap();
        let refused = f
            .refused(
                "run",
                json!({"basis":basis,"steps":[
                    {"command":"timeline.select","params":{"clips":[clip],"linked":false}},
                    {"command":"project.select","params":{"items":[]}},
                    {"command":"clip.interpretFootage","params":{"colorSpace":"auto"}}
                ]}),
            )
            .await;
        assert_eq!(refused["error"]["code"], "unknown-command", "related={related}: {refused}");
        assert!(refused["error"]["message"].as_str().unwrap_or_default().contains(KEPT), "{refused}");
        assert_eq!(std::fs::read(f.file()).unwrap(), before, "related={related}");
        // The footage interpretation itself, on its own, is refused as well.
        let refused = f.refused("run", json!({"basis":basis,"steps":[{"command":"clip.interpretFootage","params":{"colorSpace":"auto"}}]})).await;
        assert_eq!(refused["error"]["code"], "unknown-command", "related={related}: {refused}");
        assert!(refused["error"]["message"].as_str().unwrap_or_default().contains("clip.set {ids, …} and timeline.trim"), "{refused}");
        assert_eq!(std::fs::read(f.file()).unwrap(), before, "related={related}");
        f.shutdown().await;
    }
}
