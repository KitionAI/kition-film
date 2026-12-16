//! Arrangement names are literal metadata keys; an agent's arrangement commands are refused (the
//! Project panel is the person's).
mod common;
use common::*;
use kition_film_kit::FilmDocument;
use kition_film_project::ItemId;
use kition_kit::KitDocument;
use serde_json::{Value, json};

/// The first 40 characters of what `kit.json` (`agent.editorOnly`) names as the way an agent
/// does what `command`, the editor's, does.
fn kept_way(command: &str) -> String {
    let manifest: Value = serde_json::from_str(include_str!("../../../kit.json")).unwrap();
    let kept = manifest["agent"]["editorOnly"]
        .get(command)
        .or_else(|| manifest["agent"]["editorOnly"].get(format!("{}.*", command.split('.').next().unwrap_or_default())))
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| panic!("{command} is not the editor's"));
    kept.chars().take(40).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn arrangement_commands_are_refused_for_an_agent() {
    for command in ["project.freeform.saveArrangement", "project.freeform.restoreArrangement", "project.freeform.deleteArrangement"] {
        for name in ["Review.v1", "Review[1]", "Review/mix~1"] {
            for changed_name in [name, "Other", "Review", "Review.v1.extra"] {
                let mut doc = FilmDocument::create(FILE, 64, 36).unwrap();
                let item = doc.execute("item.newColorMatte", json!({"duration":254016000000_i64})).unwrap()["item"].as_u64().unwrap();
                doc.execute("project.freeform.saveArrangement", json!({"name":name})).unwrap();
                let f = Fixture::from_bytes(&doc.save(None).unwrap(), Default::default());
                let (_, basis) = f.inspect().await;
                rewrite(&f.file(), |project| {
                    project.item_mut(ItemId(item)).unwrap().metadata.insert(format!("Freeform Arrangement: {changed_name}"), "300,400,100".into());
                });
                let before = std::fs::read(f.file()).unwrap();
                let error = f
                    .call("run", json!({"basis":basis,"steps":[{"command":command,"params":{"name":name}}]}))
                    .await
                    .expect_err("an arrangement command is the editor's");
                assert_eq!(error["error"]["code"], "unknown-command", "{command}/{name}: {error}");
                assert!(error["error"]["message"].as_str().unwrap_or_default().contains(&kept_way(command)), "{command}/{name}: {error}");
                assert_eq!(std::fs::read(f.file()).unwrap(), before);
                f.shutdown().await;
            }
        }
    }
}
