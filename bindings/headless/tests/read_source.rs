//! Source placement consumes marked media and destination facts.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod common;
use common::*;
use kition_film_kit::FilmDocument;
use kition_film_project::{ItemId, Label};
use kition_kit::KitDocument;
use serde_json::{Value, json};

/// What `kit.json` names as an agent's way instead of the editor's `command` (`agent.editorOnly`).
fn kept_way(command: &str) -> String {
    let manifest: Value = serde_json::from_str(include_str!("../../../kit.json")).unwrap();
    manifest["agent"]["editorOnly"]
        .get(command)
        .or_else(|| manifest["agent"]["editorOnly"].get(format!("{}.*", command.split('.').next().unwrap_or_default())))
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| panic!("{command} is not the editor's"))
        .to_owned()
}

/// The agent's `film_run` of `input` is refused because `command` is the editor's: code
/// `unknown-command`, the message naming the kept way, and the file as it was.
async fn assert_refused_to_an_agent(f: &Fixture, input: Value, command: &str) {
    let before = std::fs::read(f.file()).unwrap();
    let refused = f.refused("run", input).await;
    assert_eq!(refused["error"]["code"], "unknown-command", "{command}: {refused}");
    let kept: String = kept_way(command).chars().take(40).collect();
    assert!(refused["error"]["message"].as_str().unwrap_or_default().contains(&kept), "{command}: {refused}");
    assert_eq!(std::fs::read(f.file()).unwrap(), before, "{command}: a refused call leaves the file as it was");
}

async fn open_source(f: &Fixture, source: u64) {
    // Select Source before observation. The public SDK compares canonical active
    // state; selecting it after basis would itself be a relevant person edit.
    let _ = f.inspect().await;
    let view = f.kits.open(kition_kits::Caller::User, FILE).await.unwrap();
    f.kits
        .execute(kition_kits::Caller::User, view.kit_id, &view.document_id, "source.open", json!({"id":source}).as_object().unwrap().clone())
        .await
        .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn source_selected_by_a_prior_step_is_refused_for_an_agent() {
    // The Source monitor is the editor's: a run that opens it, then places from it, is refused at
    // its first step.
    for command in ["source.insert", "source.overwrite"] {
        for related in [true, false] {
            let mut doc = FilmDocument::open(FILE, &project(4)).unwrap();
            let source =
                doc.execute("item.newOfflineFile", json!({"name":"Source","duration":254016000000_i64,"audio":false})).unwrap()["item"].clone();
            let f = Fixture::from_bytes(&doc.save(None).unwrap(), Default::default());
            let (q, basis) = f.inspect().await;
            if related {
                f.colleague(&[("project.setMarks", json!({"id":source,"markOut":SECOND/2}))]);
            } else {
                f.colleague(&[("metadata.set", json!({"id":source,"field":"description","value":"Unrelated"}))]);
            }
            assert_refused_to_an_agent(
                &f,
                json!({"basis":basis,"steps":[
                    {"command":"source.open","params":{"id":source}},
                    {"command":command,"at":{"part":{"sequence":q["id"]},"time":1.0},"params":{}}
                ]}),
                "source.open",
            )
            .await;
            f.shutdown().await;
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn source_placement_after_a_change_of_its_inputs_is_refused_for_an_agent() {
    for command in ["source.insert", "source.overwrite"] {
        for field in ["label", "source-size", "split", "program-in", "sequence-size", "lock", "metadata"] {
            let mut doc = FilmDocument::open(FILE, &project(4)).unwrap();
            let source = doc.execute("item.newOfflineFile", json!({"name":"Source","duration":254016000000_i64,"audio":false})).unwrap()["item"]
                .as_u64()
                .unwrap();
            let f = Fixture::from_bytes(&doc.save(None).unwrap(), Default::default());
            open_source(&f, source).await;
            let (q, basis) = f.inspect().await;
            let qid = ItemId(q["id"].as_u64().unwrap());
            rewrite(&f.file(), |p| {
                let item = p.item_mut(ItemId(source)).unwrap();
                match field {
                    "label" => item.label = Label::Green,
                    "source-size" => item.as_media_mut().unwrap().info.video.as_mut().unwrap().width = 640,
                    "split" => item.split.video_in = Some(serde_json::from_value(json!(SECOND / 4)).unwrap()),
                    "program-in" => p.sequence_mut(qid).unwrap().mark_in = Some(serde_json::from_value(json!(SECOND / 4)).unwrap()),
                    "sequence-size" => p.sequence_mut(qid).unwrap().settings.width = 640,
                    "lock" => p.sequence_mut(qid).unwrap().video_tracks[0].locked = true,
                    _ => {
                        item.metadata.insert("note".into(), "Unrelated".into());
                    }
                }
            });
            assert_refused_to_an_agent(
                &f,
                json!({"basis":basis,"steps":[
                    {"command":command,"at":{"part":{"sequence":q["id"]},"time":1.0},"params":{}}
                ]}),
                command,
            )
            .await;
            f.shutdown().await;
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn source_placement_of_a_marked_range_is_refused_for_an_agent() {
    for command in ["source.insert", "source.overwrite"] {
        for related in [true, false] {
            let mut doc = FilmDocument::open(FILE, &project(4)).unwrap();
            let source = doc.execute("item.newOfflineFile", json!({"name":"Source","duration":254016000000_i64,"audio":false})).unwrap()["item"]
                .as_u64()
                .unwrap();
            let f = Fixture::from_bytes(&doc.save(None).unwrap(), Default::default());
            open_source(&f, source).await;
            let (q, basis) = f.inspect().await;
            f.colleague(&[(
                if related { "project.setMarks" } else { "metadata.set" },
                if related { json!({"id":source,"markOut":SECOND/2}) } else { json!({"id":source,"field":"description","value":"Unrelated"}) },
            )]);
            assert_refused_to_an_agent(
                &f,
                json!({"basis":basis,"steps":[
                    {"command":command,"at":{"part":{"sequence":q["id"]},"time":1.0},"params":{}}
                ]}),
                command,
            )
            .await;
            f.shutdown().await;
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn source_sequence_overwrite_is_refused_for_an_agent() {
    use kition_film_project::ClipId;
    for flatten in [false, true] {
        for change in [
            "duration",
            "copied-name",
            "deleted-piece",
            "deleted-transition",
            "second-lock",
            "second-appearance",
            "track-name",
            "empty-track",
            "empty-audio",
            "outside-name",
        ] {
            let mut doc = FilmDocument::open(FILE, &project(4)).unwrap();
            let before = doc.inspect().unwrap()["sequence"].clone();
            let destination = before["id"].as_u64().unwrap();
            let media = before["video"][0]["items"][0]["item"].clone();
            let source = doc.execute("sequence.new", json!({"name":"Source sequence","video":2,"audio":0})).unwrap()["sequence"].as_u64().unwrap();
            let first = doc.execute("timeline.place", json!({"item":media,"track":"V1","time":0})).unwrap()["clips"][0].as_u64().unwrap();
            let last = doc.execute("timeline.place", json!({"item":media,"track":"V1","time":SECOND})).unwrap()["clips"][0].as_u64().unwrap();
            if change == "deleted-transition" {
                doc.execute("sequence.applyVideoTransition", json!({"clip":first,"edge":"out","duration":6 * 10_594_584_000_i64})).unwrap();
            }
            doc.execute("timeline.place", json!({"item":media,"track":"V2","time":0})).unwrap();
            if change == "outside-name" {
                doc.execute("project.setMarks", json!({"id":source,"markOut":SECOND/2})).unwrap();
            }
            doc.execute("sequence.open", json!({"id":destination})).unwrap();
            let f = Fixture::from_bytes(&doc.save(None).unwrap(), Default::default());
            open_source(&f, source).await;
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
                let empty = matches!(change, "empty-track" | "empty-audio").then(|| project.alloc_id());
                let q = project.sequence_mut(ItemId(source)).unwrap();
                match change {
                    "duration" => q.find_item_mut(ClipId(last)).unwrap().1.duration.0 += SECOND,
                    "copied-name" => q.find_item_mut(ClipId(first)).unwrap().1.name = "Copied colleague name".into(),
                    "deleted-piece" => q.video_tracks[0].items.retain(|clip| clip.id != ClipId(first)),
                    "deleted-transition" => q.video_tracks[0].transitions.clear(),
                    "empty-track" => q.video_tracks.push(kition_film_project::Track::new(
                        kition_film_project::TrackId(empty.unwrap()),
                        kition_film_project::TrackKind::Video,
                        "Unused".into(),
                    )),
                    "empty-audio" => q.audio_tracks.push(kition_film_project::Track::new(
                        kition_film_project::TrackId(empty.unwrap()),
                        kition_film_project::TrackKind::Audio,
                        "Unused audio".into(),
                    )),
                    "outside-name" => q.find_item_mut(ClipId(last)).unwrap().1.name = "Outside the copied marks".into(),
                    "track-name" => q.video_tracks[0].name = "Uncopied track name".into(),
                    "second-lock" => project.sequence_mut(ItemId(destination)).unwrap().video_tracks[1].locked = true,
                    _ => {}
                }
            });
            if change == "second-appearance" {
                f.colleague(&[("timeline.place", json!({"item":media,"track":"V2","time":SECOND}))]);
            }
            assert_refused_to_an_agent(
                &f,
                json!({"basis":basis,"steps":[{"command":"source.overwrite","at":{"part":{"sequence":destination},"time":1.0},"params":{}}]}),
                "source.overwrite",
            )
            .await;
            f.shutdown().await;
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn split_media_source_placement_is_refused_for_an_agent() {
    use kition_film_project::{Track, TrackId, TrackKind};
    for command in ["source.insert", "source.overwrite"] {
        for change in [
            "secondary-lock",
            "secondary-content",
            "secondary-replaced",
            "secondary-deleted",
            "track-name",
            "far-lock",
            "before-primary",
            "destination-volume",
            "destination-name",
        ] {
            let mut doc = FilmDocument::open(FILE, &project(4)).unwrap();
            let source = doc
                .execute("item.newOfflineFile", json!({"name":"Split Source","duration":254016000000_i64,"video":false,"audio":true}))
                .unwrap()["item"]
                .as_u64()
                .unwrap();
            doc.execute("timeline.place", json!({"item":source,"track":"A2","time":0})).unwrap();
            let q = doc.inspect().unwrap()["sequence"].clone();
            let qid = ItemId(q["id"].as_u64().unwrap());
            let primary = q["audio"][0]["id"].as_u64().unwrap();
            let f = Fixture::from_bytes(&doc.save(None).unwrap(), Default::default());
            rewrite(&f.file(), |p| {
                let media = p.item_mut(ItemId(source)).unwrap().as_media_mut().unwrap();
                media.info.audio_streams.push(media.info.audio_streams[0].clone());
                if change.starts_with("destination-") {
                    p.sequence_mut(qid).unwrap().audio_tracks.truncate(1);
                }
            });
            open_source(&f, source).await;
            let view = f.kits.open(kition_kits::Caller::User, FILE).await.unwrap();
            f.kits
                .execute(
                    kition_kits::Caller::User,
                    view.kit_id,
                    &view.document_id,
                    "timeline.setTargeting",
                    json!({"track":primary,"sourcePatch":true}).as_object().unwrap().clone(),
                )
                .await
                .unwrap();
            let (_, basis) = f.inspect().await;
            rewrite(&f.file(), |p| {
                let allocated = TrackId(p.alloc_id());
                let q = p.sequence_mut(qid).unwrap();
                match change {
                    "secondary-lock" => q.audio_tracks[1].locked = true,
                    "secondary-content" => q.audio_tracks[1].items[0].enabled = false,
                    "secondary-replaced" => q.audio_tracks[1].id = allocated,
                    "secondary-deleted" => q.audio_tracks[1].items.clear(),
                    "track-name" => q.audio_tracks[1].name = "Uncopied lane name".into(),
                    "far-lock" => q.audio_tracks[2].locked = true,
                    "before-primary" => q.audio_tracks.insert(0, Track::new(allocated, TrackKind::Audio, "Before patched destination".into())),
                    "destination-volume" => q.audio_tracks[0].volume = -12.0,
                    _ => q.audio_tracks[0].name = "Uncopied destination name".into(),
                }
            });
            assert_refused_to_an_agent(
                &f,
                json!({"basis":basis,"steps":[{"command":command,"at":{"part":{"sequence":q["id"]},"time":0.0},"params":{}}]}),
                command,
            )
            .await;
            f.shutdown().await;
        }
    }
}
