//! Creation must never reuse a live id from malformed file metadata.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod common;
use common::*;
use kition_film_kit::FilmDocument;
use kition_kit::KitDocument;
use serde_json::json;

#[test]
fn stored_inline_ids_are_reserved_before_editing_without_changing_the_decoded_counter() {
    let bytes = include_bytes!("../../../crates/kdm/kdm-model/tests/fixtures/edit.kfilm");
    let loaded = kdm_model::file::decode(bytes).unwrap();
    // The container keeps no counter (owner approved 2026-12-03): it is the first id past every
    // id the project holds, so the stored inline marker 800000 is already reserved.
    assert_eq!(loaded.project.next_id, 800_001, "the counter starts past every held id");
    let floor = loaded.project.minimum_next_id(true).unwrap();
    assert!(floor > 800_000);
    let mut doc = FilmDocument::open(FILE, bytes).unwrap();
    let created = doc.execute("item.newColorMatte", json!({"name":"Fresh","color":{"rgb": "#000000"},"duration":254016000000_i64})).unwrap()["item"]
        .as_u64()
        .unwrap();
    assert!(created >= floor, "creation must reserve every existing inline identity");
    let saved = kdm_model::file::decode(&doc.save(None).unwrap()).unwrap();
    assert_eq!(saved.project.item(kition_film_project::ItemId(5)).unwrap().name, "Ocean_Sunset.mp4");
    assert_eq!(saved.project.sequence(kition_film_project::ItemId(21)).unwrap().markers[0].id.0, 800_000);
}

// The container keeps no id counter (owner approved 2026-12-04: the three tests that planted a bad
// counter through the file are replaced by this one): new ids come from the document's KDM state,
// past every id the file holds, so creation never takes an existing object's id.
#[test]
fn creation_after_open_never_reuses_an_id_the_file_holds() {
    let bytes = project(3);
    let before = kdm_model::file::decode(&bytes).unwrap().project;
    let held: std::collections::BTreeSet<u64> = before.items.keys().map(|id| id.0).collect();
    let mut doc = FilmDocument::open(FILE, &bytes).unwrap();
    let mut created = Vec::new();
    for n in 0..3 {
        let id = doc
            .execute("item.newColorMatte", json!({"name":format!("Fresh {n}"),"color":{"rgb": "#000000"},"duration":254016000000_i64}))
            .unwrap()["item"]
            .as_u64()
            .unwrap();
        assert!(!held.contains(&id) && !created.contains(&id), "item {id} reuses an id");
        created.push(id);
    }
    let saved = kdm_model::file::decode(&doc.save(None).unwrap()).unwrap().project;
    for (id, item) in &before.items {
        assert_eq!(saved.item(*id).map(|i| &i.name), Some(&item.name), "item {id:?} kept");
    }
    for id in created {
        assert!(saved.item(kition_film_project::ItemId(id)).is_some(), "new item {id} saved");
    }
}
