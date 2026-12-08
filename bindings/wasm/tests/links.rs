//! The project's outgoing links (KitLinks 1.0 LK1, the engine extra `linksOf`): its media files by
//! the document-relative paths the project stores, which a host packs with a copy it sends.
#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

use kition_film_kit::FilmDocument;
use kition_kit::KitDocument;
use serde_json::json;

#[test]
fn the_sample_links_its_clip_by_a_document_relative_path() {
    let bytes = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../web/public/sample/films/Sample.kfilm")).unwrap();
    let mut doc = FilmDocument::open("Sample.kfilm", &bytes).unwrap();
    assert_eq!(doc.links_of(), json!([{ "id": "item:8", "kind": "media", "target": { "path": "../clips/bars.mp4" }, "text": "bars.mp4" }]));
    // A generator is no link.
    doc.execute("item.newColorMatte", json!({ "color": {"rgb": "#FF0000"}, "duration": { "seconds": 1.0 } })).unwrap();
    assert_eq!(doc.links_of().as_array().unwrap().len(), 1);
}
