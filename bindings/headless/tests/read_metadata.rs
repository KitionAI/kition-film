//! Custom metadata targets the resolved source and checks conditional fields.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod common;
use common::*;
use kition_film_kit::FilmDocument;
use kition_film_project::ItemId;
use kition_kit::KitDocument;
use serde_json::{Value, json};

/// What an agent uses instead of the editor's `command` (`agent.editorOnly` in `kit.json`).
fn kept_way(command: &str) -> String {
    let manifest: Value = serde_json::from_str(include_str!("../../../kit.json")).unwrap();
    manifest["agent"]["editorOnly"]
        .get(command)
        .or_else(|| manifest["agent"]["editorOnly"].get(format!("{}.*", command.split('.').next().unwrap_or_default())))
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| panic!("{command} is not the editor's"))
        .to_owned()
}

/// An agent's `film_run` of `input` is refused with `code`, the refusal names `instead` (its first
/// 40 characters are enough), and the file is as it was.
async fn assert_refused_to_the_agent(f: &Fixture, input: Value, code: &str, instead: &str) {
    let before = std::fs::read(f.file()).unwrap();
    let refused = f.refused("run", input).await;
    assert_eq!(refused["error"]["code"], code, "{refused}");
    let instead: String = instead.chars().take(40).collect();
    assert!(refused["error"]["message"].as_str().unwrap_or_default().contains(&instead), "{instead}: {refused}");
    assert_eq!(std::fs::read(f.file()).unwrap(), before, "the refused call changed the file");
}

#[tokio::test(flavor = "multi_thread")]
async fn custom_metadata_through_every_target_route_is_refused_for_an_agent() {
    for route in ["item", "clip", "on-item", "on-clip"] {
        for related in [true, false] {
            let f = Fixture::new(2);
            let (q, _) = f.inspect().await;
            let clip = v1(&q)[0];
            let item = q["video"][0]["items"][0]["item"].as_u64().unwrap();
            rewrite(&f.file(), |p| {
                p.item_mut(ItemId(item)).unwrap().metadata.insert("CustomCount".into(), "1".into());
            });
            let (_, basis) = f.inspect().await;
            rewrite(&f.file(), |p| {
                p.item_mut(ItemId(item)).unwrap().metadata.insert(if related { "CustomCount" } else { "Unrelated" }.into(), "3".into());
            });
            let mut step = json!({"command":"metadata.set","at":{"part":{"sequence":q["id"]}},"params":{"field":"CustomCount","value":"2"}});
            match route {
                "item" => step["params"]["item"] = json!(item),
                "clip" => step["params"]["clip"] = json!(clip),
                "on-item" => step["on"] = json!([item]),
                _ => step["on"] = json!([clip]),
            }
            assert_refused_to_the_agent(&f, json!({"basis":basis,"steps":[step]}), "unknown-command", &kept_way("metadata.set")).await;
            f.shutdown().await;
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_subclips_metadata_field_write_is_refused_for_an_agent() {
    for related in [true, false] {
        let mut doc = FilmDocument::open(FILE, &project(2)).unwrap();
        let parent =
            doc.execute("item.newOfflineFile", json!({"name":"Sound","duration":254016000000_i64,"video":false})).unwrap()["item"].as_u64().unwrap();
        let video = doc.execute("item.newOfflineFile", json!({"name":"Picture","duration":254016000000_i64,"audio":false})).unwrap()["item"]
            .as_u64()
            .unwrap();
        let sub = doc.execute("clip.makeSubclip", json!({"id":parent,"name":"Sub","start":0,"end":SECOND/2})).unwrap()["item"].clone();
        let f = Fixture::from_bytes(&doc.save(None).unwrap(), Default::default());
        let (_, basis) = f.inspect().await;
        rewrite(&f.file(), |p| {
            if related {
                let info = p.item(ItemId(video)).unwrap().as_media().unwrap().info.video.clone();
                p.item_mut(ItemId(parent)).unwrap().as_media_mut().unwrap().info.video = info;
            } else {
                p.item_mut(ItemId(parent)).unwrap().metadata.insert("note".into(), "Unrelated".into());
            }
        });
        assert_refused_to_the_agent(
            &f,
            json!({"basis":basis,"steps":[{"command":"metadata.set","params":{"id":sub,"field":"videoCodec","value":"Mine"}}]}),
            "unknown-command",
            &kept_way("metadata.set"),
        )
        .await;
        f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn metadata_writes_after_unused_value_changes_are_refused_for_an_agent() {
    for change in ["mark-value", "equivalent-parent"] {
        let mut doc = FilmDocument::open(FILE, &project(2)).unwrap();
        let parent =
            doc.execute("item.newOfflineFile", json!({"name":"A","duration":254016000000_i64,"video":false})).unwrap()["item"].as_u64().unwrap();
        let other =
            doc.execute("item.newOfflineFile", json!({"name":"B","duration":254016000000_i64,"video":false})).unwrap()["item"].as_u64().unwrap();
        doc.execute("project.setMarks", json!({"id":parent,"markIn":SECOND/8})).unwrap();
        let sub = doc.execute("clip.makeSubclip", json!({"id":parent,"name":"Sub","start":0,"end":SECOND/2})).unwrap()["item"].as_u64().unwrap();
        let f = Fixture::from_bytes(&doc.save(None).unwrap(), Default::default());
        let (_, basis) = f.inspect().await;
        rewrite(&f.file(), |p| {
            if change == "mark-value" {
                p.item_mut(ItemId(parent)).unwrap().as_media_mut().unwrap().mark_in = Some(serde_json::from_value(json!(SECOND / 4)).unwrap());
            } else if let kition_film_project::ItemKind::Subclip { parent, .. } = &mut p.item_mut(ItemId(sub)).unwrap().kind {
                *parent = ItemId(other);
            } else {
                panic!("fixture is a subclip");
            }
        });
        let (item, field) = if change == "mark-value" { (parent, "inPoint") } else { (sub, "videoCodec") };
        assert_refused_to_the_agent(
            &f,
            json!({"basis":basis,"steps":[{"command":"metadata.set","params":{"id":item,"field":field,"value":"Mine"}}]}),
            "unknown-command",
            &kept_way("metadata.set"),
        )
        .await;
        f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn literal_metadata_key_writes_are_refused_for_an_agent() {
    // Brackets in a literal JSON Pointer segment name this map key, not a selector.
    let f = Fixture::new(2);
    let (q, _) = f.inspect().await;
    let item = q["video"][0]["items"][0]["item"].as_u64().unwrap();
    rewrite(&f.file(), |p| {
        p.item_mut(ItemId(item)).unwrap().metadata.insert("flag[id=7]".into(), "1".into());
    });
    let (_, basis) = f.inspect().await;
    rewrite(&f.file(), |p| {
        p.item_mut(ItemId(item)).unwrap().metadata.insert("Unrelated".into(), "3".into());
    });
    assert_refused_to_the_agent(
        &f,
        json!({"basis":basis,"steps":[{"command":"metadata.set","params":{"id":item,"field":"flag[id=7]","value":"2"}}]}),
        "unknown-command",
        &kept_way("metadata.set"),
    )
    .await;
    f.shutdown().await;
}
