//! Poster commands resolve project/Source items and assign metadata.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod common;
use common::*;
use kition_film_project::{ClipId, ItemId};
use serde_json::{Value, json};

/// An agent's run of the editor's poster `step`: refused, naming what an agent changes of a clip
/// instead, and the file as it was.
async fn assert_refused_for_an_agent(f: &Fixture, basis: &str, step: Value, label: &str) {
    let before = std::fs::read(f.file()).unwrap();
    let error = f.refused("run", json!({"basis":basis,"steps":[step]})).await;
    assert_eq!(error["error"]["code"], "unknown-command", "{label}: {error}");
    assert!(
        error["error"]["message"].as_str().is_some_and(|message| message.contains("For an agent there is nothing in the agent's set: clip.set {ids")),
        "{label}: {error}"
    );
    assert_eq!(std::fs::read(f.file()).unwrap(), before, "{label}");
}

async fn choose(f: &Fixture, route: &str, source: u64) {
    let _ = f.inspect().await;
    let view = f.kits.open(kition_kits::Caller::User, FILE).await.unwrap();
    let (command, params) = if route == "source" { ("source.open", json!({"id":source})) } else { ("project.select", json!({"items":[source]})) };
    f.kits.execute(kition_kits::Caller::User, view.kit_id, &view.document_id, command, params.as_object().unwrap().clone()).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn poster_writes_by_every_route_are_refused_for_an_agent() {
    for command in ["clip.setPosterFrame", "clip.clearPosterFrame"] {
        for route in ["explicit", "selection", "source"] {
            for change in ["assigned", "metadata", "program"] {
                let f = Fixture::new(2);
                let (q, _) = f.inspect().await;
                let sequence = ItemId(q["id"].as_u64().unwrap());
                let source = q["video"][0]["items"][0]["item"].as_u64().unwrap();
                let clip = ClipId(v1(&q)[0]);
                rewrite(&f.file(), |p| {
                    p.item_mut(ItemId(source)).unwrap().metadata.insert("Poster Frame".into(), SECOND.to_string());
                });
                choose(&f, route, source).await;
                let (_, basis) = f.inspect().await;
                rewrite(&f.file(), |p| match change {
                    "assigned" => {
                        p.item_mut(ItemId(source)).unwrap().metadata.insert("Poster Frame".into(), (SECOND / 2).to_string());
                    }
                    "metadata" => {
                        p.item_mut(ItemId(source)).unwrap().metadata.insert("description".into(), "Colleague".into());
                    }
                    _ => p.sequence_mut(sequence).unwrap().find_item_mut(clip).unwrap().1.enabled = false,
                });
                choose(&f, route, source).await;
                let params = if route == "explicit" { json!({"id":source}) } else { json!({}) };
                assert_refused_for_an_agent(&f, &basis, json!({"command":command,"params":params}), &format!("{command}/{route}/{change}")).await;
                f.shutdown().await;
            }
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn poster_writes_on_a_subclip_are_refused_for_an_agent() {
    use kition_film_kit::FilmDocument;
    use kition_kit::KitDocument;
    for command in ["clip.setPosterFrame", "clip.clearPosterFrame"] {
        for change in ["parent-rate", "parent-metadata", "subclip-range", "parent-deleted"] {
            let mut doc = FilmDocument::open(FILE, &project(2)).unwrap();
            let parent = ItemId(doc.inspect().unwrap()["sequence"]["video"][0]["items"][0]["item"].as_u64().unwrap());
            let source = ItemId(
                doc.execute("clip.makeSubclip", json!({"id":parent.0,"name":"Poster","start":0,"end":SECOND/2})).unwrap()["item"].as_u64().unwrap(),
            );
            let f = Fixture::from_bytes(&doc.save(None).unwrap(), Default::default());
            if change == "parent-deleted" {
                rewrite(&f.file(), |p| {
                    let rate = &mut p.item_mut(parent).unwrap().as_media_mut().unwrap().info.video.as_mut().unwrap().frame_rate;
                    rate.num = 30;
                    rate.den = 1;
                });
            }
            let (_, basis) = f.inspect().await;
            rewrite(&f.file(), |p| match change {
                "parent-rate" => {
                    let rate = &mut p.item_mut(parent).unwrap().as_media_mut().unwrap().info.video.as_mut().unwrap().frame_rate;
                    rate.num = 30;
                    rate.den = 1;
                }
                "parent-metadata" => {
                    p.item_mut(parent).unwrap().metadata.insert("description".into(), "Colleague".into());
                }
                "parent-deleted" => {
                    p.items.remove(&parent);
                    p.root.remove_item(parent);
                }
                _ => {
                    let kition_film_project::ItemKind::Subclip { range, .. } = &mut p.item_mut(source).unwrap().kind else { panic!("subclip") };
                    range.duration.0 -= SECOND / 10;
                }
            });
            let mut params = json!({"id":source.0});
            if command == "clip.setPosterFrame" {
                params["time"] = json!(SECOND / 3);
            }
            assert_refused_for_an_agent(&f, &basis, json!({"command":command,"params":params}), &format!("{command}/{change}")).await;
            f.shutdown().await;
        }
    }
}
