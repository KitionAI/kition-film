//! An agent's edits of captions beside clips (`execute_as` with an agent origin, the agent's commands):
//! what a call names is where the call found it, and a refusal names what is in the way.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use kition_film_engine::Origin;
use kition_film_kit::FilmDocument;
use kition_kit::KitDocument;
use serde_json::{Value, json};

const SECOND: i64 = 254_016_000_000;

fn agent(doc: &mut FilmDocument, command: &str, params: Value) -> Result<Value, String> {
    doc.execute_as(command, params, &Origin::agent("agent:test")).map_err(|error| error.to_string())
}

/// Three clips of 2 s on V1 at 24 fps, and a caption track with a caption for each of `captions` (start
/// and duration in seconds, text). Returns the ids of the clips and of the captions as an agent has them.
fn film(captions: &[(f64, f64, &str)]) -> (FilmDocument, Vec<Value>, Vec<Value>) {
    let mut doc = FilmDocument::create("Edit.kfilm", 64, 36).unwrap();
    doc.execute("sequence.new", json!({ "width": 64, "height": 36, "fps": 24, "video": 1, "audio": 0 })).unwrap();
    let matte = doc.execute("item.newColorMatte", json!({ "duration": 2 * SECOND })).unwrap()["item"].clone();
    let clips = (0..3)
        .map(|n| doc.execute("timeline.place", json!({ "item": matte, "track": "V1", "time": 2 * n * SECOND })).unwrap()["clips"][0].clone())
        .map(|id| json!(format!("clip:{id}")))
        .collect();
    doc.execute("caption.newTrack", json!({})).unwrap();
    let ticks = |seconds: f64| (seconds * SECOND as f64) as i64;
    let captions = captions
        .iter()
        .map(|(at, long, text)| {
            let params = json!({ "track": "C1", "time": ticks(*at), "duration": ticks(*long), "text": text });
            doc.execute("caption.add", params).unwrap()["caption"].clone()
        })
        .map(|id| json!(format!("caption:{id}")))
        .collect();
    (doc, clips, captions)
}

/// The captions of the file: start and end in seconds, and text.
fn captions(doc: &mut FilmDocument) -> Vec<(f64, f64, String)> {
    let list = doc.execute("caption.list", json!({})).unwrap();
    let seconds = |v: &Value| v.as_i64().unwrap() as f64 / SECOND as f64;
    list["tracks"][0]["captions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| (seconds(&c["start"]), seconds(&c["end"]), c["text"].as_str().unwrap().to_owned()))
        .collect()
}

fn starts(doc: &FilmDocument) -> Vec<i64> {
    let read = doc.inspect().unwrap();
    read["sequence"]["video"][0]["items"].as_array().unwrap().iter().map(|clip| clip["start"].as_i64().unwrap() / SECOND).collect()
}

/// A clip and the caption over it leave one gap, which closes once: the captions after it stay on their
/// clips. A caption deleted elsewhere closes its own time besides.
#[test]
fn a_ripple_delete_of_a_clip_and_its_caption_moves_later_captions_once() {
    let cues = [(0.0, 1.0, "one"), (2.0, 2.0, "two"), (4.0, 1.0, "<00:00:04.000>th<00:00:04.500>ree")];
    let (mut doc, clips, ids) = film(&cues);
    let before = captions(&mut doc);
    agent(&mut doc, "edit.delete", json!({ "ids": [clips[1], ids[1]], "ripple": true })).unwrap();
    assert_eq!(starts(&doc), [0, 2]);
    let third = "<00:00:02.000>th<00:00:02.500>ree".to_owned();
    assert_eq!(captions(&mut doc), [(0.0, 1.0, "one".to_owned()), (2.0, 3.0, third)], "the captions left their clips");
    agent(&mut doc, "edit.undo", json!({})).unwrap();
    assert_eq!((starts(&doc), captions(&mut doc)), (vec![0, 2, 4], before), "one step to undo");
    // The first caption's second closes too: nothing of the clips covered it.
    agent(&mut doc, "edit.delete", json!({ "ids": [ids[0], clips[1], ids[1]], "ripple": true })).unwrap();
    assert_eq!(starts(&doc), [0, 2]);
    assert_eq!(captions(&mut doc), [(1.0, 2.0, "<00:00:01.000>th<00:00:01.500>ree".to_owned())]);
}

/// Several captions go in one edit, each from where the call found it.
#[test]
fn a_ripple_delete_of_several_captions_closes_their_time() {
    let cues = [(0.0, 1.0, "one"), (1.0, 1.0, "two"), (3.0, 1.0, "three"), (5.0, 1.0, "four")];
    let (mut doc, _, ids) = film(&cues);
    agent(&mut doc, "edit.delete", json!({ "ids": [ids[2], ids[0]], "ripple": true })).unwrap();
    assert_eq!(captions(&mut doc), [(0.0, 1.0, "two".to_owned()), (3.0, 4.0, "four".to_owned())]);
    assert_eq!(starts(&doc), [0, 2, 4], "captions alone move no clip");
}

/// A caption in the way of a ripple is named with its track's id, and what the refusal says to do works.
#[test]
fn a_caption_in_the_way_of_a_ripple_is_named_by_its_track() {
    let (mut doc, clips, _) = film(&[(1.0, 2.0, "over the cut"), (5.0, 1.0, "later")]);
    let before = (starts(&doc), captions(&mut doc));
    let delete = json!({ "ids": [clips[1]], "ripple": true });
    let refused = agent(&mut doc, "edit.delete", delete.clone()).unwrap_err();
    let track = doc.execute("caption.list", json!({})).unwrap()["tracks"][0]["id"].clone();
    assert!(refused.contains(&format!("C1 (\"track:{track}\") has a caption in the time")), "{refused}");
    assert_eq!((starts(&doc), captions(&mut doc)), before, "nothing was changed");
    agent(&mut doc, "timeline.setTrack", json!({ "ids": [format!("track:{track}")], "locked": true })).unwrap();
    agent(&mut doc, "edit.delete", delete).unwrap();
    assert_eq!((starts(&doc), captions(&mut doc)), (vec![0, 2], before.1));
}

/// The words given with a new start already have their times: moving the caption moves the old ones.
#[test]
fn a_caption_given_words_and_a_start_keeps_the_words_as_given() {
    let (mut doc, _, ids) = film(&[(1.0, 1.0, "<00:00:01.000>o<00:00:01.500>ld")]);
    let words = "<00:00:03.000>n<00:00:03.250>ew";
    agent(&mut doc, "caption.set", json!({ "id": ids[0], "start": 3 * SECOND, "text": words })).unwrap();
    assert_eq!(captions(&mut doc), [(3.0, 4.0, words.to_owned())]);
    agent(&mut doc, "caption.set", json!({ "id": ids[0], "start": 4 * SECOND })).unwrap();
    assert_eq!(captions(&mut doc), [(4.0, 5.0, "<00:00:04.000>n<00:00:04.250>ew".to_owned())]);
}
