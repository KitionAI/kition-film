//! A file the previous releases saved opens: `tests/fixtures/previous-release/six-places.kfilm` was
//! saved by Kition Desktop before the vocabulary changes (Film 0.2.3 and 0.2.4). It stores an item's
//! import counter as `created`, a pixel aspect ratio and a frame rate as `{num, den}` and the safe
//! areas in percent. The file opens with the values it holds, saves, and opens again the same; a
//! project written anew stores only the current names.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing, clippy::unreachable)]

use kdm_model::file::{decode, encode_project, open_file, save_file};
use kition_film_project::{ItemId, ItemKind};
use kition_media_time::FrameRate;

fn previous_release() -> Vec<u8> {
    std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/previous-release/six-places.kfilm")).unwrap()
}

/// The text of the file's `content.json`.
fn content(bytes: &[u8]) -> String {
    String::from_utf8(kition_film_format::container::read(bytes).unwrap().content).unwrap()
}

#[test]
fn a_file_of_the_previous_release_opens_saves_and_opens_again() {
    let opened = open_file(&previous_release()).unwrap();
    let p = &opened.project;
    assert_eq!(p.name, "Kition Film Demo");
    assert_eq!(p.settings.title_safe, (0.2, 0.2), "20 percent is the ratio 0.2");
    assert_eq!(p.settings.action_safe, (0.1, 0.1));
    let media = p.item(ItemId(5)).unwrap();
    assert_eq!(media.name, "Ocean_Sunset.mp4");
    assert_eq!(media.import_order, 5, "`created` is the import order");
    let video = media.as_media().unwrap().info.video.as_ref().unwrap();
    assert_eq!(video.frame_rate, FrameRate::FPS_23_976);
    let recap = p.sequence(ItemId(60)).unwrap();
    assert_eq!(recap.settings.frame_rate, FrameRate::FPS_24);
    assert_eq!(recap.settings.par, (1, 1));
    assert_eq!((recap.settings.width, recap.settings.height), (1280, 720));
    recap.check().unwrap();
    match &p.item(ItemId(76)).unwrap().kind {
        ItemKind::Graphic { rate, width, height } => assert_eq!((*rate, *width, *height), (FrameRate::FPS_24, 1280, 720)),
        other => panic!("item 76 is a graphic, not {other:?}"),
    }

    let saved = save_file(&opened.session, Some(&opened.base)).unwrap();
    let again = open_file(&saved).unwrap();
    assert_eq!(again.project, opened.project);
    assert_eq!(again.base.doc_id(), opened.base.doc_id());

    let written = encode_project(p).unwrap();
    let text = content(&written);
    for old in ["\"created\":", "\"num\":", "\"den\":"] {
        assert!(!text.contains(old), "a project written anew stores no {old}");
    }
    assert!(text.contains("\"importOrder\":") && text.contains("\"numerator\":"));
    let mut reread = decode(&written).unwrap().project;
    reread.next_id = p.next_id;
    assert_eq!(&reread, p);
}

/// A graphic made from a preset before Film 0.2.6 names it `template`; it reads as the graphic's
/// preset, and writes as `graphicPreset`.
#[test]
fn a_graphic_of_the_previous_release_keeps_its_preset() {
    let link = serde_json::json!({"id": "lower-third", "name": "Lower third", "controls": []});
    let meta: kition_film_project::GraphicMeta = serde_json::from_value(serde_json::json!({"template": link})).unwrap();
    assert_eq!(meta.graphic_preset.as_ref().unwrap().name, "Lower third");
    assert_eq!(serde_json::to_value(&meta).unwrap()["graphicPreset"], link);
}
