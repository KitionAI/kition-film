//! Flattened Source sequences copy each channel's split range.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod common;
use common::*;
use kition_film_kit::FilmDocument;
use kition_film_project::{ClipId, ItemId};
use kition_kit::KitDocument;
use serde_json::json;

fn split_source() -> (Vec<u8>, u64, u64, ClipId, ClipId) {
    let mut doc = FilmDocument::open(FILE, &project(0)).unwrap();
    let destination = doc.inspect().unwrap()["sequence"]["id"].as_u64().unwrap();
    let source = doc.execute("sequence.new", json!({"name":"Split Source","video":1,"audio":1,"fps":25})).unwrap()["sequence"].as_u64().unwrap();
    let media = doc.execute("item.newOfflineFile", json!({"name":"Four seconds","duration":{"seconds": 4},"audio":true})).unwrap()["item"].clone();
    doc.execute("timeline.place", json!({"item":media,"track":"V1","time":0,"duration":SECOND,"audio":false})).unwrap();
    let outside = ClipId(
        doc.execute("timeline.place", json!({"item":media,"track":"A1","time":0,"sourceIn":0,"duration":SECOND})).unwrap()["clips"][0]
            .as_u64()
            .unwrap(),
    );
    let copied = ClipId(
        doc.execute("timeline.place", json!({"item":media,"track":"A1","time":2*SECOND,"sourceIn":2*SECOND,"duration":SECOND})).unwrap()["clips"][0]
            .as_u64()
            .unwrap(),
    );
    doc.execute("sequence.open", json!({"item":destination})).unwrap();
    let mut loaded = kdm_model::file::decode(&doc.save(None).unwrap()).unwrap();
    let item = loaded.project.item_mut(ItemId(source)).unwrap();
    let mut time = item.duration();
    time.0 = 0;
    item.split.video_in = Some(time);
    time.0 = SECOND - SECOND / 25;
    item.split.video_out = Some(time);
    time.0 = 2 * SECOND;
    item.split.audio_in = Some(time);
    time.0 = 3 * SECOND - SECOND / 25;
    item.split.audio_out = Some(time);
    time.0 = 5 * SECOND;
    let source_rate = loaded.project.sequence(ItemId(source)).unwrap().settings.frame_rate;
    let destination_sequence = loaded.project.sequence_mut(ItemId(destination)).unwrap();
    // Keep both sequences at 25 fps: regular media placement snaps duration to
    // the destination's frame grid, unlike the flattened clip-copy branch.
    destination_sequence.settings.frame_rate = source_rate;
    destination_sequence.mark_in = Some(time);
    (kdm_model::file::encode(&loaded.project), destination, source, outside, copied)
}

#[test]
fn sequence_copy_preserves_separate_audio_source_range_and_offset() {
    for command in ["source.insert", "source.overwrite"] {
        let (bytes, destination, source, _, _) = split_source();
        let mut doc = FilmDocument::open(FILE, &bytes).unwrap();
        doc.execute("source.open", json!({"item":source})).unwrap();
        doc.execute("sequence.nestSequences", json!({"on":false})).unwrap();
        doc.execute(command, json!({})).unwrap();
        let loaded = kdm_model::file::decode(&doc.save(None).unwrap()).unwrap();
        let q = loaded.project.sequence(ItemId(destination)).unwrap();
        let video = &q.video_tracks[0].items[0];
        let audio = &q.audio_tracks[0].items[0];
        assert_eq!((video.start.0, video.source_in.0, video.duration.0), (5 * SECOND, 0, SECOND), "{command}/video");
        assert_eq!((audio.start.0, audio.source_in.0, audio.duration.0), (7 * SECOND, 2 * SECOND, SECOND), "{command}/audio");
    }
}

#[test]
fn equal_channel_split_marks_still_replace_the_ordinary_source_range() {
    for flatten in [false, true] {
        for command in ["source.insert", "source.overwrite"] {
            let (bytes, destination, sequence, _, _) = split_source();
            let mut loaded = kdm_model::file::decode(&bytes).unwrap();
            let media = loaded.project.sequence(ItemId(sequence)).unwrap().video_tracks[0].items[0].item;
            let source = if flatten { ItemId(sequence) } else { media };
            let split = loaded.project.item(ItemId(sequence)).unwrap().split;
            let item = loaded.project.item_mut(source).unwrap();
            item.split.video_in = split.audio_in;
            item.split.audio_in = split.audio_in;
            item.split.video_out = split.audio_out;
            item.split.audio_out = split.audio_out;
            let bytes = kdm_model::file::encode(&loaded.project);
            let mut doc = FilmDocument::open(FILE, &bytes).unwrap();
            doc.execute("source.open", json!({"item":source.0})).unwrap();
            doc.execute("sequence.nestSequences", json!({"on":false})).unwrap();
            doc.execute(command, json!({})).unwrap();
            let saved = kdm_model::file::decode(&doc.save(None).unwrap()).unwrap();
            let q = saved.project.sequence(ItemId(destination)).unwrap();
            let video: Vec<_> = q.video_tracks.iter().flat_map(|track| &track.items).collect();
            let audio: Vec<_> = q.audio_tracks.iter().flat_map(|track| &track.items).collect();
            let label = format!("{command}/flatten={flatten}");
            assert_eq!(video.len(), usize::from(!flatten), "{label}/video");
            assert_eq!(audio.len(), 1, "{label}/audio count");
            assert_eq!((audio[0].start.0, audio[0].source_in.0, audio[0].duration.0), (5 * SECOND, 2 * SECOND, SECOND), "{label}/audio range");
        }
    }
}

/// What `kit.json` names as an agent's way instead of the editor's `command` (`agent.editorOnly`).
fn kept_way(command: &str) -> String {
    let manifest: serde_json::Value = serde_json::from_str(include_str!("../../../kit.json")).unwrap();
    manifest["agent"]["editorOnly"]
        .get(command)
        .or_else(|| manifest["agent"]["editorOnly"].get(format!("{}.*", command.split('.').next().unwrap_or_default())))
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| panic!("{command} is not the editor's"))
        .to_owned()
}

/// The agent's `film_run` of `input` is refused because `command` is the editor's: code
/// `unknown-command`, the message naming the kept way, and the file as it was.
async fn assert_refused_to_an_agent(f: &Fixture, input: serde_json::Value, command: &str) {
    let before = std::fs::read(f.file()).unwrap();
    let refused = f.refused("run", input).await;
    assert_eq!(refused["error"]["code"], "unknown-command", "{command}: {refused}");
    let kept: String = kept_way(command).chars().take(40).collect();
    assert!(refused["error"]["message"].as_str().unwrap_or_default().contains(&kept), "{command}: {refused}");
    assert_eq!(std::fs::read(f.file()).unwrap(), before, "{command}: a refused call leaves the file as it was");
}

async fn choose(f: &Fixture, source: u64) {
    let _ = f.inspect().await;
    let view = f.kits.open(kition_kits::Caller::User, FILE).await.unwrap();
    for (command, params) in [("source.open", json!({"item":source})), ("sequence.nestSequences", json!({"on":false}))] {
        f.kits.execute(kition_kits::Caller::User, view.kit_id, &view.document_id, command, params.as_object().unwrap().clone()).await.unwrap();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn sequence_copy_from_the_source_monitor_is_refused_for_an_agent() {
    for command in ["source.insert", "source.overwrite"] {
        for change in ["copied-audio", "outside-audio", "metadata"] {
            let (bytes, destination, source, outside, copied) = split_source();
            let f = Fixture::from_bytes(&bytes, Default::default());
            choose(&f, source).await;
            let (_, basis) = f.inspect().await;
            rewrite(&f.file(), |p| {
                if change == "metadata" {
                    p.item_mut(ItemId(source)).unwrap().metadata.insert("note".into(), "Colleague".into());
                } else {
                    let id = if change == "copied-audio" { copied } else { outside };
                    p.sequence_mut(ItemId(source)).unwrap().find_item_mut(id).unwrap().1.name = "Colleague".into();
                }
            });
            choose(&f, source).await;
            assert_refused_to_an_agent(
                &f,
                json!({"basis":basis,"steps":[{"command":command,"at":{"part":{"sequence":destination}},"params":{}}]}),
                command,
            )
            .await;
            f.shutdown().await;
        }
    }
}
