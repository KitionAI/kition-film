//! Recheck unencoded core paths against their retained blind rows.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod common;
use common::*;
use kition_film_project::{ClipId, ItemId};
use serde_json::json;

#[tokio::test(flavor = "multi_thread")]
async fn replacing_the_project_is_refused_for_an_agent() {
    for command in ["file.newProject", "file.openDemoProject"] {
        for related in [true, false] {
            let f = Fixture::new(2);
            let (seq, basis) = f.inspect().await;
            if related {
                f.colleague(&[("clip.rename", json!({"clip":v1(&seq)[1],"name":"Theirs"}))]);
            } else {
                let mut bytes = std::fs::read(f.file()).unwrap();
                bytes.push(b'\n');
                std::fs::write(f.file(), bytes).unwrap();
            }
            let before = std::fs::read(f.file()).unwrap();
            let error = f.refused("run", json!({"basis":basis,"steps":[{"command":command,"params":{}}]})).await;
            assert_eq!(error["error"]["code"], "unknown-command", "{command}/related={related}: {error}");
            assert!(
                error["error"]["message"].as_str().unwrap_or_default().contains("nothing: the host opens, saves and closes projects"),
                "{command}/related={related}: {error}"
            );
            assert_eq!(std::fs::read(f.file()).unwrap(), before, "{command}/related={related}");
            f.shutdown().await;
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn offline_files_are_refused_for_an_agent() {
    for explicit in [false, true] {
        for related in [true, false] {
            let f = Fixture::new(2);
            let (_, basis) = f.inspect().await;
            f.colleague(&[("sequence.settings", if related { json!({"width":640}) } else { json!({"name":"Unrelated"}) })]);
            let params = if explicit { json!({"width":64,"height":36,"fps":24}) } else { json!({}) };
            let before = std::fs::read(f.file()).unwrap();
            let error = f.refused("run", json!({"basis":basis,"steps":[{"command":"item.newOfflineFile","params":params}]})).await;
            assert_eq!(error["error"]["code"], "unknown-command", "explicit={explicit}, size={related}: {error}");
            assert!(
                error["error"]["message"].as_str().unwrap_or_default().contains("item.newColorMatte {color, duration?}"),
                "explicit={explicit}, size={related}: {error}"
            );
            assert_eq!(std::fs::read(f.file()).unwrap(), before);
            f.shutdown().await;
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn source_mark_assignments_are_refused_for_an_agent() {
    for command in ["project.setMarks", "marker.markIn", "marker.clearIn"] {
        for related in [true, false] {
            let f = Fixture::new(2);
            let (seq, _) = f.inspect().await;
            let item = seq["video"][0]["items"][0]["item"].as_u64().unwrap();

            let view = f.kits.open(kition_kits::Caller::User, FILE).await.unwrap();
            f.kits
                .execute(kition_kits::Caller::User, view.kit_id, &view.document_id, "source.open", json!({"item":item}).as_object().unwrap().clone())
                .await
                .unwrap();
            let (_, basis) = f.inspect().await;
            rewrite(&f.file(), |p| {
                let source = p.item_mut(ItemId(item)).unwrap();
                if related {
                    source.as_media_mut().unwrap().mark_in = Some(serde_json::from_value(json!(SECOND / 2)).unwrap());
                } else {
                    source.metadata.insert("note".into(), "Unrelated".into());
                }
            });
            let params = match command {
                "project.setMarks" => json!({"markIn":SECOND/4}),
                "marker.markIn" => json!({"target":"source","time":SECOND/4}),
                _ => json!({"target":"source"}),
            };
            let before = std::fs::read(f.file()).unwrap();
            let error = f.refused("run", json!({"basis":basis,"steps":[{"command":command,"params":params}]})).await;
            assert_eq!(error["error"]["code"], "unknown-command", "{command}/related={related}: {error}");
            assert!(
                error["error"]["message"].as_str().unwrap_or_default().contains("timeline.razor {id, time} cuts"),
                "{command}/related={related}: {error}"
            );
            assert_eq!(std::fs::read(f.file()).unwrap(), before, "{command}/related={related}");
            f.shutdown().await;
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn program_in_marks_are_refused_for_an_agent() {
    for command in ["marker.markIn", "marker.clearIn"] {
        let f = Fixture::new(2);
        let (seq, basis) = f.inspect().await;
        rewrite(&f.file(), |p| {
            let q = p.sequence_mut(ItemId(seq["id"].as_u64().unwrap())).unwrap();
            if command == "marker.markIn" {
                q.split.video_out = Some(serde_json::from_value(json!(SECOND)).unwrap());
            } else {
                q.mark_out = Some(serde_json::from_value(json!(SECOND)).unwrap());
            }
        });
        let before = std::fs::read(f.file()).unwrap();
        let error = f
            .refused(
                "run",
                json!({"basis":basis,"steps":[{"command":command,"params":if command == "marker.markIn" { json!({"time":SECOND/4}) } else { json!({}) }}]}),
            )
            .await;
        assert_eq!(error["error"]["code"], "unknown-command", "{command}: {error}");
        assert!(error["error"]["message"].as_str().unwrap_or_default().contains("timeline.razor {id, time} cuts"), "{command}: {error}");
        assert_eq!(std::fs::read(f.file()).unwrap(), before, "{command}");
        f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn nesting_is_refused_for_an_agent() {
    for related in [true, false] {
        let f = Fixture::new(3);
        let (seq, _) = f.inspect().await;
        let clips = v1(&seq);
        let id = ItemId(seq["id"].as_u64().unwrap());
        rewrite(&f.file(), |p| {
            for clip in &clips[..2] {
                p.sequence_mut(id).unwrap().find_item_mut(ClipId(*clip)).unwrap().1.link = Some(910);
            }
        });
        let (_, basis) = f.inspect().await;
        rewrite(&f.file(), |p| {
            let q = p.sequence_mut(id).unwrap();
            if related {
                q.find_item_mut(ClipId(clips[1])).unwrap().1.link = None;
            } else {
                q.find_item_mut(ClipId(clips[2])).unwrap().1.name = "Unrelated".into();
            }
        });
        let before = std::fs::read(f.file()).unwrap();
        let error = f.refused("run", json!({"basis":basis,"steps":[{"command":"clip.nest","on":[clips[0]],"params":{"name":"Mine"}}]})).await;
        assert_eq!(error["error"]["code"], "unknown-command", "related={related}: {error}");
        assert!(error["error"]["message"].as_str().unwrap_or_default().contains("sequence.new then timeline.place"), "related={related}: {error}");
        assert_eq!(std::fs::read(f.file()).unwrap(), before);
        f.shutdown().await;
    }
}
