//! Search writes return results computed from existing items.
mod common;
use common::*;
use kition_film_kit::FilmDocument;
use kition_kit::KitDocument;
use serde_json::json;

#[tokio::test(flavor = "multi_thread")]
async fn search_bin_writes_are_refused_for_an_agent() {
    for command in ["bin.addSearch", "project.editSearchBin"] {
        for change in ["name", "add", "label"] {
            let mut doc = FilmDocument::open(FILE, &project(1)).unwrap();
            let item = doc.execute("item.newColorMatte", json!({"name":"Needle","duration":254016000000_i64})).unwrap()["item"].clone();
            let bin = doc.execute("bin.addSearch", json!({"name":"Saved","column":"name","text":"Needle"})).unwrap()["bin"].clone();
            let f = Fixture::from_bytes(&doc.save(None).unwrap(), Default::default());
            let (_, basis) = f.inspect().await;
            match change {
                "name" => {
                    f.colleague(&[("clip.rename", json!({"id":item,"name":"Absent"}))]);
                }
                "add" => {
                    f.colleague(&[("item.newColorMatte", json!({"name":"Needle added","duration":254016000000_i64}))]);
                }
                _ => {
                    f.colleague(&[("edit.label.blue", json!({"items":[item]}))]);
                }
            }
            let p =
                if command == "bin.addSearch" { json!({"name":"Agent","column":"name","text":"Needle"}) } else { json!({"bin":bin,"name":"Agent"}) };
            let before = std::fs::read(f.file()).unwrap();
            let error = f.refused("run", json!({"basis":basis,"steps":[{"command":command,"params":p}]})).await;
            assert_eq!(error["error"]["code"], "unknown-command", "{command}/{change}: {error}");
            assert!(
                error["error"]["message"]
                    .as_str()
                    .is_some_and(|message| message.contains("For an agent there is nothing: the Project panel's bins, views and items")),
                "{error}"
            );
            assert_eq!(std::fs::read(f.file()).unwrap(), before);
            f.shutdown().await;
        }
    }
}
