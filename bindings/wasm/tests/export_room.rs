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
