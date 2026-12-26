//! An export of numbered pictures keeps every finished file in memory until it ends.

use kition_film_kit::FilmDocument;
use kition_kit::KitDocument;
use serde_json::{Value, json};

const SECOND: i64 = 254_016_000_000;

/// A sequence of pictures that cannot fit there is refused before its first picture, with what to do instead.
#[test]
fn pictures_that_cannot_be_held_together_are_refused_before_the_first() {
    let mut doc = FilmDocument::create("Edit.kfilm", 3840, 2160).unwrap();
    let export = |doc: &mut FilmDocument, format: &str, seconds: i64, more: Value| {
        let mut params = json!({ "format": format, "timeSpan": "custom", "start": 0, "end": seconds * SECOND });
        params.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        doc.execute("file.export", params)
    };
    // 4 seconds of 24 pictures, 24.9 MB each: 2.4 GB.
    let refused = export(&mut doc, "bmp", 4, json!({ "fps": 24 })).unwrap_err();
    assert!(refused.contains("larger together than the editor can hold: choose a shorter time span"), "{refused}");
    assert!(export(&mut doc, "tif", 4, json!({ "fps": 24 })).is_err());
    // What fits is exported: a smaller size of the same span.
    let made = export(&mut doc, "bmp", 4, json!({ "fps": 1, "width": 64, "height": 36 })).unwrap();
    let done = loop {
        let step = doc.export_step(made["job"].as_u64().unwrap(), 20).unwrap();
        if step["finished"] == true {
            break step;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    };
    assert_eq!(done["result"]["outputs"].as_array().map(Vec::len), Some(4), "{done}");
}

/// The queue's pictures wait in the same memory as those of an export asked for at once.
#[test]
fn queued_pictures_that_cannot_be_held_together_are_refused_too() {
    let mut doc = FilmDocument::create("Edit.kfilm", 3840, 2160).unwrap();
    let queued = |doc: &mut FilmDocument, more: Value| {
        let span = json!({ "mode": "custom", "start": 0, "end": 4 * SECOND });
        let mut params = json!({ "format": "bmp", "path": "Edit.bmp", "timeSpans": [span] });
        params.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        doc.execute("export.queue.add", params).unwrap();
        doc.execute("export.queue.start", json!({ "wait": true })).unwrap();
        doc.execute("export.queue.list", json!({})).unwrap()["items"].as_array().unwrap().last().unwrap().clone()
    };
    let refused = queued(&mut doc, json!({ "fps": 24 }));
    assert_eq!(refused["status"], "failed", "{refused}");
    assert!(refused["error"].as_str().unwrap().contains("larger together than the editor can hold"), "{refused}");
    let made = queued(&mut doc, json!({ "fps": 1, "width": 64, "height": 36 }));
    assert_eq!(made["status"], "done", "{made}");
}

/// A queued export's pictures wait for the page to take them, and leave its memory when the export is
/// cleared from the queue.
#[test]
fn queued_pictures_leave_the_memory_with_their_export() {
    let mut doc = FilmDocument::create("Edit.kfilm", 64, 36).unwrap();
    let span = json!({ "mode": "custom", "start": 0, "end": SECOND });
    let queue = json!({ "format": "bmp", "path": "Edit.bmp", "fps": 4, "width": 64, "height": 36, "timeSpans": [span] });
    let made = |doc: &mut FilmDocument| {
        doc.execute("export.queue.add", queue.clone()).unwrap();
        doc.execute("export.queue.start", json!({ "wait": true })).unwrap();
        let item = doc.execute("export.queue.list", json!({})).unwrap()["items"].as_array().unwrap().last().unwrap().clone();
        assert_eq!(item["status"], "done", "{item}");
    };
    let taken = |doc: &FilmDocument| (0..10).filter(|n| doc.take_file(&format!("Edit{n:03}.bmp")).is_some()).count();
    made(&mut doc);
    assert_eq!(taken(&doc), 4);
    made(&mut doc);
    doc.execute("export.queue.clear", json!({})).unwrap();
    assert_eq!(taken(&doc), 0);

    // Another export of that name made them anew: they are its own, and wait.
    made(&mut doc);
    assert_eq!(taken(&doc), 4);
    made(&mut doc);
    let first = doc.execute("export.queue.list", json!({})).unwrap()["items"][0]["id"].clone();
    doc.execute("export.queue.remove", json!({ "id": first })).unwrap();
    assert_eq!(taken(&doc), 4);
}
