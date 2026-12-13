//! A `.kfilm` holds the project only: what one person has open (the sequence tabs, the active one,
//! the nest toggle, each sequence's zoom) is their view state, which the host keeps apart from the
//! file (Kit UI protocol 7n). So two sessions that open the same file and save it without an edit
//! write the same bytes, the file's own.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use kition_film_kit::FilmDocument;
use kition_kit::KitDocument;
use serde_json::json;

/// A project of two sequences (a red matte on the first), saved: what both sessions open.
fn two_sequences() -> (Vec<u8>, u64) {
    let mut doc = FilmDocument::create("Edit.kfilm", 64, 36).unwrap();
    let matte = doc.execute("item.newColorMatte", json!({ "color": {"rgb": "#FF0000"}, "duration": { "seconds": 4.0 } })).unwrap();
    doc.execute("timeline.place", json!({ "item": matte["item"], "track": "V1", "time": { "seconds": 0.0 } })).unwrap();
    let second = doc.execute("sequence.new", json!({ "name": "B" })).unwrap()["sequence"].as_u64().unwrap();
    (doc.save(None).unwrap(), second)
}

#[test]
fn two_sessions_that_open_the_same_file_and_save_without_editing_write_byte_identical_files() {
    let (file, second) = two_sequences();
    let a = FilmDocument::open("Edit.kfilm", &file).unwrap();
    let mut b = FilmDocument::open("Edit.kfilm", &file).unwrap();
    // `b`'s person opens the other sequence, turns the nest toggle off and zooms its Timeline.
    b.execute("sequence.open", json!({ "item": second })).unwrap();
    b.execute("sequence.nestSequences", json!({ "on": false })).unwrap();
    let mut zoomed = b.view_state();
    zoomed["view"]["sequences"] = json!({ second.to_string(): { "pixelsPerSecond": 300.0, "scroll": 2 * kition_media_time::TICKS_PER_SECOND, "videoScroll": 0.0, "audioScroll": 0.0, "videoTrackHeight": 80.0, "audioTrackHeight": 40.0 } });
    assert!(b.restore_view(&zoomed));
    assert_eq!(b.view_state()["view"]["activeSequence"], json!(second));
    assert_eq!(b.view_state()["view"]["sequences"][second.to_string()]["pixelsPerSecond"], json!(300.0));
    assert_ne!(a.view_state(), b.view_state(), "the two people see the project differently");

    let (saved_a, saved_b) = (a.save(None).unwrap(), b.save(None).unwrap());
    assert_eq!(saved_a, saved_b, "the same bytes");
    assert_eq!(saved_a, file, "the file's own bytes");
    // The container's content (`content.json`): the project the file holds.
    let text = String::from_utf8(kdm_model::file::embedded_replica(&saved_b).unwrap().unwrap()).unwrap();
    for private in ["openSequences", "activeSequence", "\"view\"", "\"pixelsPerSecond\"", "sequencesAsClips"] {
        assert!(!text.contains(private), "the file holds no view state ({private})");
    }
}
