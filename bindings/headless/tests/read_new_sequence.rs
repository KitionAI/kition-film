//! New Sequence From Clip reads source facts outside the active timeline.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod common;
use common::*;
use kition_film_kit::FilmDocument;
use kition_film_project::{ItemId, Label};
use kition_kit::KitDocument;
use serde_json::json;

#[tokio::test(flavor = "multi_thread")]
async fn new_sequence_from_media_is_refused_for_an_agent() {
    for subclip in [false, true] {
        for change in ["width", "audio-stream", "sample-rate", "frame-rate", "label", "name", "metadata", "marks", "parent-name"] {
            let mut doc = FilmDocument::open(FILE, &project(4)).unwrap();
            let parent = doc.execute("item.newOfflineFile", json!({"name":"Parent","duration":254016000000_i64,"audio":true})).unwrap()["item"]
                .as_u64()
                .unwrap();
            let source = if subclip {
                doc.execute("clip.makeSubclip", json!({"id":parent,"name":"Subclip","start":0,"end":SECOND/2})).unwrap()["item"].as_u64().unwrap()
            } else {
                parent
            };
            let f = Fixture::from_bytes(&doc.save(None).unwrap(), Default::default());
            let (_, basis) = f.inspect().await;
            rewrite(&f.file(), |project| match change {
                "width" => project.item_mut(ItemId(parent)).unwrap().as_media_mut().unwrap().info.video.as_mut().unwrap().width = 640,
                "audio-stream" => {
                    let media = project.item_mut(ItemId(parent)).unwrap().as_media_mut().unwrap();
                    media.info.audio_streams.push(media.info.audio_streams[0].clone());
                }
                "sample-rate" => project.item_mut(ItemId(parent)).unwrap().as_media_mut().unwrap().info.audio_streams[0].sample_rate = 44100,
                "frame-rate" => {
                    project.item_mut(ItemId(parent)).unwrap().as_media_mut().unwrap().info.video.as_mut().unwrap().frame_rate =
                        serde_json::from_value(json!({"numerator":25,"denominator":1})).unwrap()
                }
                "parent-name" => project.item_mut(ItemId(parent)).unwrap().name = "Renamed parent".into(),
                "marks" => {
                    project.item_mut(ItemId(parent)).unwrap().as_media_mut().unwrap().mark_out =
                        Some(serde_json::from_value(json!(SECOND / 4)).unwrap())
                }
                other => {
                    let source = project.item_mut(ItemId(source)).unwrap();
                    match other {
                        "label" => source.label = Label::Green,
                        "name" => source.name = "Copied name".into(),
                        _ => {
                            source.metadata.insert("note".into(), "Unrelated".into());
                        }
                    }
                }
            });
            let before = std::fs::read(f.file()).unwrap();
            let error = f.refused("run", json!({"basis":basis,"steps":[{"command":"sequence.new","params":{"name":"New","fromItem":source}}]})).await;
            assert_eq!(error["error"]["code"], "invalid-params", "subclip={subclip}/{change}: {error}");
            assert!(error["error"]["message"].as_str().is_some_and(|message| message.contains("write it as sequence.new {")), "{error}");
            assert_eq!(std::fs::read(f.file()).unwrap(), before);
            f.shutdown().await;
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn new_sequence_from_a_nested_source_is_refused_for_an_agent() {
    for flatten in [false, true] {
        for change in ["duration", "name", "clip-name", "metadata", "track-name", "marks", "departed"] {
            let mut doc = FilmDocument::open(FILE, &project(4)).unwrap();
            let media = doc.inspect().unwrap()["sequence"]["video"][0]["items"][0]["item"].clone();
            let source = doc.execute("sequence.new", json!({"name":"Source","video":2,"audio":0})).unwrap()["sequence"].as_u64().unwrap();
            doc.execute("timeline.place", json!({"item":media,"track":"V1","time":0})).unwrap();
            let f = Fixture::from_bytes(&doc.save(None).unwrap(), Default::default());
            let view = f.kits.open(kition_kits::Caller::User, FILE).await.unwrap();
            f.kits
                .execute(
                    kition_kits::Caller::User,
                    view.kit_id,
                    &view.document_id,
                    "sequence.nestSequences",
                    json!({"on":!flatten}).as_object().unwrap().clone(),
                )
                .await
                .unwrap();
            let (_, basis) = f.inspect().await;
            rewrite(&f.file(), |project| {
                let item = project.item_mut(ItemId(source)).unwrap();
                match change {
                    "name" => item.name = "Copied outer name".into(),
                    "metadata" => {
                        item.metadata.insert("note".into(), "Unrelated".into());
                    }
                    other => {
                        let q = item.as_sequence_mut().unwrap();
                        match other {
                            "duration" => q.video_tracks[0].items[0].duration.0 += SECOND,
                            "clip-name" => q.video_tracks[0].items[0].name = "Copied inner name".into(),
                            "track-name" => q.video_tracks[0].name = "Unused lane name".into(),
                            "marks" => q.mark_out = Some(serde_json::from_value(json!(SECOND / 4)).unwrap()),
                            _ => {
                                q.video_tracks[0].items.clear();
                            }
                        }
                    }
                }
            });
            let before = std::fs::read(f.file()).unwrap();
            let error = f.refused("run", json!({"basis":basis,"steps":[{"command":"sequence.new","params":{"name":"New","fromItem":source}}]})).await;
            assert_eq!(error["error"]["code"], "invalid-params", "flatten={flatten}/{change}: {error}");
            assert!(error["error"]["message"].as_str().is_some_and(|message| message.contains("write it as sequence.new {")), "{error}");
            assert_eq!(std::fs::read(f.file()).unwrap(), before);
            f.shutdown().await;
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn new_sequence_from_media_with_an_unused_channel_format_is_refused_for_an_agent() {
    let mut doc = FilmDocument::open(FILE, &project(4)).unwrap();
    let source =
        doc.execute("item.newOfflineFile", json!({"name":"Source","duration":254016000000_i64,"audio":true})).unwrap()["item"].as_u64().unwrap();
    let f = Fixture::from_bytes(&doc.save(None).unwrap(), Default::default());
    let (_, basis) = f.inspect().await;
    rewrite(&f.file(), |project| {
        project.item_mut(ItemId(source)).unwrap().as_media_mut().unwrap().interpret.audio_channels =
            Some(kition_film_project::AudioChannelMap { format: kition_film_project::AudioChannels::Mono, clips: Vec::new() });
    });
    let before = std::fs::read(f.file()).unwrap();
    let error = f.refused("run", json!({"basis":basis,"steps":[{"command":"sequence.new","params":{"name":"New","fromItem":source}}]})).await;
    assert_eq!(error["error"]["code"], "invalid-params", "{error}");
    assert!(error["error"]["message"].as_str().is_some_and(|message| message.contains("write it as sequence.new {")), "{error}");
    assert_eq!(std::fs::read(f.file()).unwrap(), before);
    f.shutdown().await;
}

// The container reads every track back in time order, so an unsorted track cannot be planted
// through the file (owner approved 2026-12-04: replaces the test that planted one).
#[test]
fn a_track_written_out_of_order_reads_back_in_time_order() {
    let mut doc = FilmDocument::open(FILE, &project(4)).unwrap();
    let media = doc.inspect().unwrap()["sequence"]["video"][0]["items"][0]["item"].clone();
    let source = doc.execute("sequence.new", json!({"name":"Unsorted source","video":1,"audio":0})).unwrap()["sequence"].as_u64().unwrap();
    doc.execute("timeline.place", json!({"item":media,"track":"V1","time":0})).unwrap();
    doc.execute("timeline.place", json!({"item":media,"track":"V1","time":2*SECOND})).unwrap();
    let opened = kdm_model::file::open_file(&doc.save(None).unwrap()).unwrap();
    let mut project = opened.project.clone();
    project.sequence_mut(ItemId(source)).unwrap().video_tracks[0].items.reverse();
    let mut session = opened.session;
    session.record(&kition_kit::kdm::Origin::person("person:outside"), &project).unwrap();
    let bytes = kdm_model::file::save_file(&session, Some(&opened.base)).unwrap();
    let read = kdm_model::file::decode(&bytes).unwrap().project;
    let starts: Vec<i64> = read.sequence(ItemId(source)).unwrap().video_tracks[0].items.iter().map(|clip| clip.start.0).collect();
    assert_eq!(starts, vec![0, 2 * SECOND]);
}
#[test]
fn new_sequence_from_item_failure_preserves_project_context_and_redo() {
    let mut doc = FilmDocument::open(FILE, &project(4)).unwrap();
    let q = doc.inspect().unwrap()["sequence"].clone();
    let source = q["video"][0]["items"][0]["item"].clone();
    let clip = q["video"][0]["items"][0]["id"].clone();
    doc.execute("clip.rename", json!({"clip":clip,"name":"Temporary"})).unwrap();
    doc.execute("edit.undo", json!({})).unwrap();
    assert_eq!(doc.inspect().unwrap()["canRedo"], true);
    let before = doc.save(None).unwrap();
    let context = doc.inspect().unwrap()["stateDigest"].clone();
    let error = doc.execute("sequence.new", json!({"name":"Must not remain","fromItem":source,"video":0,"audio":0})).unwrap_err();
    assert!(error.contains("no destination track"), "{error}");
    assert!(doc.save(None).unwrap() == before, "a refused compound command left a new sequence or changed the saved view");
    assert_eq!(doc.inspect().unwrap()["stateDigest"], context);
    assert_eq!(doc.inspect().unwrap()["canRedo"], true, "failure must preserve the existing redo branch");
}

#[test]
fn new_sequence_from_item_success_is_one_undo_step() {
    let mut doc = FilmDocument::open(FILE, &project(4)).unwrap();
    let source = doc.inspect().unwrap()["sequence"]["video"][0]["items"][0]["item"].clone();
    let created =
        doc.execute("sequence.new", json!({"name":"One step","fromItem":source,"video":1,"audio":0})).unwrap()["sequence"].as_u64().unwrap();
    doc.execute("edit.undo", json!({})).unwrap();
    let saved = kdm_model::file::decode(&doc.save(None).unwrap()).unwrap();
    assert!(saved.project.item(ItemId(created)).is_none(), "undo removed only the placement and left the new empty sequence");
    assert!(saved.project.item(ItemId(source.as_u64().unwrap())).is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn sequence_from_clip_after_a_parent_change_is_refused_for_an_agent() {
    for first in [true, false] {
        for change in ["width", "rate", "metadata", "deleted-parent"] {
            let mut doc = FilmDocument::open(FILE, &project(4)).unwrap();
            let leading = doc.inspect().unwrap()["sequence"]["video"][0]["items"][0]["item"].clone();
            let parent = doc.execute("item.newOfflineFile", json!({"name":"Parent","duration":254016000000_i64,"audio":false})).unwrap()["item"]
                .as_u64()
                .unwrap();
            let source =
                doc.execute("clip.makeSubclip", json!({"id":parent,"name":"Subclip","start":0,"end":SECOND/2})).unwrap()["item"].as_u64().unwrap();
            let f = Fixture::from_bytes(&doc.save(None).unwrap(), Default::default());
            let (_, basis) = f.inspect().await;
            rewrite(&f.file(), |p| {
                if change == "deleted-parent" {
                    p.items.remove(&ItemId(parent));
                    p.root.remove_item(ItemId(parent));
                } else {
                    let item = p.item_mut(ItemId(parent)).unwrap();
                    match change {
                        "width" => item.as_media_mut().unwrap().info.video.as_mut().unwrap().width = 640,
                        "rate" => {
                            item.as_media_mut().unwrap().info.video.as_mut().unwrap().frame_rate =
                                serde_json::from_value(json!({"numerator":25,"denominator":1})).unwrap()
                        }
                        _ => {
                            item.metadata.insert("note".into(), "Unrelated".into());
                        }
                    }
                }
            });
            let items = if first { json!([source]) } else { json!([leading, source]) };
            let before = std::fs::read(f.file()).unwrap();
            let error = f.refused("run", json!({"basis":basis,"steps":[{"command":"sequence.newFromClip","params":{"items":items}}]})).await;
            assert_eq!(error["error"]["code"], "unknown-command", "first={first}/{change}: {error}");
            assert!(
                error["error"]["message"]
                    .as_str()
                    .is_some_and(|message| message.contains("use sequence.new then timeline.place {item, track, start}")),
                "{error}"
            );
            assert_eq!(std::fs::read(f.file()).unwrap(), before);
            f.shutdown().await;
        }
    }
}
