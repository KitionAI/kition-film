//! Copy edits retain destination eligibility and camera ordinal inputs.
mod common;
use common::*;
use kition_film_kit::FilmDocument;
use kition_film_project::ItemId;
use kition_kit::KitDocument;
use serde_json::{Value, json};

/// An agent's run of `step` (as the editor writes it): refused with `code`, the refusal naming
/// `kept` (the way an agent writes it instead), and the file as it was.
async fn assert_refused_for_an_agent(f: &Fixture, basis: &str, step: Value, code: &str, kept: &str) {
    let before = std::fs::read(f.file()).unwrap();
    let error = f.refused("run", json!({"basis":basis,"steps":[step]})).await;
    assert_eq!(error["error"]["code"], code, "{error}");
    assert!(error["error"]["message"].as_str().is_some_and(|message| message.contains(kept)), "{error}");
    assert_eq!(std::fs::read(f.file()).unwrap(), before);
}

#[tokio::test(flavor = "multi_thread")]
async fn nest_and_flatten_with_changed_or_unrelated_destinations_are_refused_for_an_agent() {
    for command in ["clip.nest", "clip.multicamFlatten"] {
        for related in [true, false] {
            let mut doc = FilmDocument::create(FILE, 64, 36).unwrap();
            let seq = doc.inspect().unwrap()["sequence"]["id"].clone();
            let source = doc.execute("sequence.new", json!({"name":"Camera","video":2,"audio":1})).unwrap()["sequence"].clone();
            let item = doc.execute("item.newBarsAndTone", json!({"duration":762048000000_i64})).unwrap()["item"].clone();
            doc.execute("timeline.place", json!({"item":item,"track":"V1","time":0})).unwrap();
            doc.execute("sequence.open", json!({"id":seq})).unwrap();
            let clips = doc.execute("timeline.place", json!({"item":source,"track":"V1","time":0})).unwrap()["clips"].clone();
            doc.execute("clip.multicamEnable", json!({"clips":clips,"enabled":true})).unwrap();
            let distant = doc.execute("timeline.place", json!({"item":item,"track":"V2","time":6*SECOND})).unwrap()["clips"][0].clone();
            let f = Fixture::from_bytes(&doc.save(None).unwrap(), Default::default());
            let (_, basis) = f.inspect().await;
            if related {
                f.colleague(&[("timeline.setTrack", json!({"track":"V1","locked":true}))]);
            } else {
                f.colleague(&[("clip.rename", json!({"clip":distant,"name":"Uncopied"}))]);
            }
            if command == "clip.nest" {
                let step = json!({"command":command,"on":[clips[0]],"params":{"name":"Given"}});
                assert_refused_for_an_agent(&f, &basis, step, "unknown-command", "use sequence.new then timeline.place {item, track, start}").await;
            } else {
                let step = json!({"command":command,"params":{"clips":[clips[0]]}});
                assert_refused_for_an_agent(&f, &basis, step, "unknown-command", "For an agent there is nothing: multi-camera switching").await;
            }
            f.shutdown().await;
        }
    }
}
#[tokio::test(flavor = "multi_thread")]
async fn flatten_after_a_camera_track_reorder_is_refused_for_an_agent() {
    let mut doc = FilmDocument::create(FILE, 64, 36).unwrap();
    let seq = doc.inspect().unwrap()["sequence"]["id"].clone();
    let source = doc.execute("sequence.new", json!({"name":"Camera","video":2,"audio":1})).unwrap()["sequence"].as_u64().unwrap();
    let item = doc.execute("item.newColorMatte", json!({"duration":762048000000_i64})).unwrap()["item"].clone();
    for track in ["V1", "V2"] {
        doc.execute("timeline.place", json!({"item":item,"track":track,"time":0})).unwrap();
    }
    doc.execute("sequence.open", json!({"id":seq})).unwrap();
    let clips = doc.execute("timeline.place", json!({"item":source,"track":"V1","time":0})).unwrap()["clips"].clone();
    doc.execute("clip.multicamEnable", json!({"clips":clips,"enabled":true})).unwrap();
    let f = Fixture::from_bytes(&doc.save(None).unwrap(), Default::default());
    let (_, basis) = f.inspect().await;
    rewrite(&f.file(), |project| project.sequence_mut(ItemId(source)).unwrap().video_tracks.swap(0, 1));
    let step = json!({"command":"clip.multicamFlatten","params":{"clips":[clips[0]]}});
    assert_refused_for_an_agent(&f, &basis, step, "unknown-command", "For an agent there is nothing: multi-camera switching").await;
    f.shutdown().await;
}
