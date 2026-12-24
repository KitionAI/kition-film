//! An agent sets a caption track through the kits' MCP server's tools on the `kition-film` executable, as
//! it sets a picture or sound track: hidden, its words are in no preview or exported picture and stay
//! in the project; locked, it keeps its captions as they are; `film_inspect` says which it is.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use serde_json::{Value, json};

/// One `film_run` of one step: the step's answer.
async fn step(f: &Fixture, command: &str, params: Value) -> Value {
    f.ok("run", json!({ "steps": [{ "command": command, "params": params }] })).await["completed"][0]["result"].clone()
}

/// One `film_run` of one step that must be refused: the refusal; the file stays as it was.
async fn refused(f: &Fixture, command: &str, params: Value) -> String {
    let before = std::fs::read(f.file()).unwrap();
    let refused = f.refused("run", json!({ "steps": [{ "command": command, "params": params }] })).await;
    assert_eq!(std::fs::read(f.file()).unwrap(), before, "{refused}");
    refused["error"]["message"].as_str().unwrap().to_owned()
}

/// A film of one colour with a caption over it: the ids of the caption track and the caption.
async fn film() -> (Fixture, Value, Value) {
    let f = Fixture::new(1);
    let sequence = f.read().await.0["sequences"][0]["id"].clone();
    let track = step(&f, "caption.newTrack", json!({ "sequence": sequence })).await["id"].clone();
    let caption = step(&f, "caption.add", json!({ "track": track, "text": "Good night", "start": 0, "duration": 1 })).await["id"].clone();
    (f, track, caption)
}

/// The caption track as an agent reads it.
async fn read(f: &Fixture) -> Value {
    f.read().await.0["sequences"][0]["captionTracks"][0].clone()
}

/// How many colours a picture has: one, when nothing is on the matte.
fn colours(picture: &image::DynamicImage) -> usize {
    picture.to_rgb8().pixels().map(|pixel| pixel.0).collect::<std::collections::BTreeSet<_>>().len()
}

/// The colours of the preview an agent looks at, and of a picture exported with the captions drawn in.
async fn seen(f: &Fixture, name: &str) -> [usize; 2] {
    let look = json!({ "path": FILE, "preview": true, "target": { "time": 0.5 } });
    let answer = kition_kits::tools::call_as(&f.kits, "film_inspect", &look, f.options, ME).await.unwrap().unwrap();
    let preview = image::load_from_memory(&answer.previews[0].png).unwrap();
    f.ok("export", json!({ "to": name, "options": { "burnCaptions": true } })).await;
    [colours(&preview), colours(&image::open(f.workspace.path().join(name)).unwrap())]
}

#[tokio::test(flavor = "multi_thread")]
async fn a_hidden_caption_track_is_in_no_picture_and_stays_in_the_project() {
    let (f, track, _) = film().await;
    assert_eq!((read(&f).await["enabled"].clone(), read(&f).await["locked"].clone()), (json!(true), json!(false)));
    let [preview, export] = seen(&f, "shown.png").await;
    assert!(preview > 1 && export > 1, "the words are drawn: {preview} and {export} colours");

    step(&f, "timeline.setTrack", json!({ "ids": [track], "enabled": false, "name": "Notes" })).await;
    let hidden = read(&f).await;
    assert_eq!((&hidden["enabled"], &hidden["name"], &hidden["captions"][0]["text"]), (&json!(false), &json!("Notes"), &json!("Good night")));
    assert_eq!(seen(&f, "hidden.png").await, [1, 1], "no words are drawn");

    step(&f, "timeline.setTrack", json!({ "ids": [track], "enabled": true })).await;
    assert!(seen(&f, "again.png").await.iter().all(|colours| *colours > 1), "the words are drawn again");
    f.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_locked_caption_track_keeps_its_captions() {
    let (f, track, caption) = film().await;
    step(&f, "timeline.setTrack", json!({ "ids": [track], "locked": true })).await;
    assert_eq!(read(&f).await["locked"], json!(true));
    for (command, params) in [
        ("caption.set", json!({ "id": caption, "text": "Other words" })),
        ("caption.set", json!({ "id": caption, "duration": 0.5 })),
        ("caption.add", json!({ "track": track, "text": "More", "start": 1, "duration": 0.5 })),
        ("edit.delete", json!({ "ids": [caption] })),
    ] {
        let why = refused(&f, command, params).await;
        assert!(why.contains("locked: false") && why.contains(track.as_str().unwrap()), "{command} says how to unlock the track: {why}");
    }
    step(&f, "timeline.setTrack", json!({ "ids": [track], "locked": false })).await;
    step(&f, "caption.set", json!({ "id": caption, "text": "Other words" })).await;
    assert_eq!(read(&f).await["captions"][0]["text"], json!("Other words"));
    f.shutdown().await;
}

/// Settings of sound and picture tracks in one call with a caption track: what a caption track has not
/// is refused by name, and nothing of the call is done.
#[tokio::test(flavor = "multi_thread")]
async fn a_caption_track_has_no_sound_to_set() {
    let (f, track, _) = film().await;
    for (member, value) in [("muted", json!(true)), ("solo", json!(true)), ("volume", json!(-6)), ("pan", json!(0.5))] {
        let mut params = json!({ "ids": [track] });
        params[member] = value;
        let why = refused(&f, "timeline.setTrack", params).await;
        assert!(why.contains(member) && why.contains("caption track") && why.contains("enabled"), "{why}");
    }
    let picture = f.track("V1").await;
    step(&f, "timeline.setTrack", json!({ "ids": [picture, track], "locked": true })).await;
    assert_eq!(read(&f).await["locked"], json!(true));
    f.shutdown().await;
}
