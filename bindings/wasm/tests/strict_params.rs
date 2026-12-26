//! A command never answers OK for something it did not do (command model K12): a parameter given
//! in a form the command does not read is refused before anything changes, with an error naming
//! the parameter, what came and the form to send; an absent parameter still takes its default.
//! And a check's target previews as given: `file.render` draws every target the checks report.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use std::path::Path;

use kition_film_kit::FilmDocument;
use kition_kit::KitDocument;
use serde_json::{Value, json};

fn repo() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

fn open(fixture: &str) -> FilmDocument {
    let bytes = std::fs::read(repo().join("conformance").join(fixture)).unwrap_or_else(|error| panic!("{fixture}: {error}"));
    FilmDocument::open(fixture, &bytes).unwrap_or_else(|error| panic!("{fixture}: {error}"))
}

/// A new project with one sequence.
fn film() -> FilmDocument {
    FilmDocument::create("Edit.kfilm", 320, 180).unwrap()
}

/// `command` with `params` is refused, the error names `named`, and the document is unchanged.
fn refused(doc: &mut FilmDocument, command: &str, params: Value, named: &str) -> String {
    let before = doc.inspect().unwrap();
    let error = match doc.execute(command, params.clone()) {
        Ok(answer) => panic!("{command} {params} answered {answer}"),
        Err(error) => error,
    };
    assert!(error.contains(named), "{command} {params}: the error names {named}: {error}");
    assert_eq!(doc.inspect().unwrap(), before, "{command} {params}: nothing changed");
    error
}

// ---------- A: a check's target previews as given ----------

#[test]
fn every_target_the_checks_report_renders_as_given() {
    let catalogue: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(repo().join("agent/checks.json")).unwrap()).unwrap();
    let mut fixtures: Vec<&str> = catalogue.iter().map(|entry| entry["fixture"].as_str().unwrap()).collect();
    fixtures.sort_unstable();
    fixtures.dedup();
    let (mut rendered, mut clips, mut failures) = (0, 0, Vec::new());
    for fixture in fixtures {
        let mut doc = open(fixture);
        let mut found = doc.check();
        found.extend(doc.agent_check());
        for diagnostic in found {
            let target = serde_json::to_value(&diagnostic.target).unwrap();
            if target.as_object().is_none_or(serde_json::Map::is_empty) {
                continue;
            }
            clips += usize::from(target["path"].as_str().is_some_and(|path| path.contains("/clip:")));
            match doc.execute("file.render", json!({ "target": target, "maxSize": 64 })) {
                Ok(answer) if answer["png"].as_str().is_some_and(|png| !png.is_empty()) => rendered += 1,
                Ok(answer) => failures.push(format!("{fixture} {}: {target} answered no picture: {answer}", diagnostic.code)),
                Err(error) => failures.push(format!("{fixture} {}: {target} was refused: {error}", diagnostic.code)),
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
    assert!(rendered >= 10 && clips > 0, "the fixtures report targets: {rendered} rendered, {clips} of clips");
}

#[test]
fn a_target_that_names_nothing_drawable_is_refused_naming_path() {
    let mut doc = open("check-gap.kfilm");
    let path = doc.check().into_iter().find_map(|d| d.target.path).expect("a target");
    let sequence = path.split('/').next().unwrap().to_owned();
    for (target, expected) in [
        (json!({ "path": "sequence:999999" }), "/target/path"),
        (json!({ "path": format!("{sequence}/clip:999999") }), "/target/path"),
        (json!({ "path": "layer:3" }), "/target/path"),
        (json!({ "path": 7 }), "/target/path"),
        (json!({ "objectId": "clip:1" }), "/target/objectId"),
    ] {
        let error = doc.execute("file.render", json!({ "target": target })).unwrap_err();
        let (_, errors) = kition_kit::schema::parse_refusal(&error).unwrap_or_else(|| panic!("{target}: a typed refusal: {error}"));
        assert_eq!(errors[0].path, expected, "{target}: {error}");
    }
}

// ---------- B: forms the commands do not read are refused ----------

#[test]
fn a_safe_area_in_another_form_is_refused_and_changes_nothing() {
    let mut doc = film();
    for (params, named) in [
        (json!({ "titleSafe": [0.3, 0.25] }), "`titleSafe`"),
        (json!({ "titleSafe": { "horizontal": 0.3 } }), "`titleSafe.vertical`"),
        (json!({ "titleSafe": { "horizontal": "0.3", "vertical": "0.25" } }), "`titleSafe.horizontal`"),
        (json!({ "actionSafe": { "h": 0.09, "v": 0.09 } }), "`actionSafe.h`"),
        (json!({ "actionSafe": { "horizontal": 0.09, "vertical": 0.09, "unit": "percent" } }), "`actionSafe.unit`"),
        (json!({ "renderer": 1 }), "`renderer`"),
    ] {
        let error = refused(&mut doc, "file.projectSettings.general", params.clone(), named);
        if params.get("renderer").is_none() {
            assert!(error.contains("0 to 0.5"), "the form to send: {error}");
        }
    }
    // The declared form works, and a value past the documented 0-0.5 ratio is kept within it, as the
    // answer reports.
    let answer = doc.execute("file.projectSettings.general", json!({ "titleSafe": { "horizontal": 0.7, "vertical": 0.125 } })).unwrap();
    assert_eq!(answer["titleSafe"], json!({ "horizontal": 0.5, "vertical": 0.125 }), "{answer}");
}

#[test]
fn a_pin_s_edges_in_another_form_are_refused() {
    let mut doc = film();
    doc.execute("graphics.newText", json!({ "text": "Hi", "time": 0 })).unwrap();
    for (params, named) in [
        (json!({ "to": "frame", "edges": [true, false, true, false] }), "`edges`"),
        (json!({ "to": "frame", "edges": { "left": true } }), "`edges`"),
        (json!({ "to": "frame", "edges": ["left", "middle"] }), "\"middle\""),
        (json!({ "to": "frame", "edges": "left,centre" }), "\"centre\""),
        (json!({ "to": "frame", "edges": true }), "`edges`"),
        (json!({ "to": 1.5 }), "`to`"),
    ] {
        refused(&mut doc, "graphics.pin", params, named);
    }
    let pinned = doc.execute("graphics.pin", json!({ "to": "frame", "edges": ["left", "top"] })).unwrap();
    let pin = &pinned["pin"];
    assert_eq!([&pin["left"], &pin["top"], &pin["right"], &pin["bottom"]], [&json!(true), &json!(true), &json!(false), &json!(false)], "{pinned}");
    let all = doc.execute("graphics.pin", json!({ "to": "frame" })).unwrap();
    assert_eq!(all["pin"]["right"], json!(true), "no `edges` is all of them: {all}");
}

#[test]
fn a_caption_track_s_format_it_does_not_know_is_refused() {
    let mut doc = film();
    let error = refused(&mut doc, "caption.newTrack", json!({ "format": "srt" }), "`format`");
    assert!(error.contains("subtitle") && error.contains("\"srt\""), "{error}");
    refused(&mut doc, "caption.newTrack", json!({ "name": 5 }), "`name`");
    refused(&mut doc, "caption.newTrack", json!({ "format": 608 }), "`format`");
    // Without `format`, a subtitle track (the declared default).
    doc.execute("caption.newTrack", json!({})).unwrap();
    doc.execute("caption.newTrack", json!({ "format": "cea608", "name": "Line 21" })).unwrap();
}

#[test]
fn a_frame_rate_or_a_setting_in_another_form_is_refused() {
    let mut doc = film();
    refused(&mut doc, "sequence.new", json!({ "name": "S2", "fps": "25" }), "`fps`");
    refused(&mut doc, "sequence.new", json!({ "name": 2 }), "`name`");
    refused(&mut doc, "sequence.new", json!({ "mix": 2 }), "`mix`");
    refused(&mut doc, "sequence.settings", json!({ "fps": "25" }), "`fps`");
    refused(&mut doc, "sequence.settings", json!({ "dropFrame": "yes" }), "`dropFrame`");
    refused(&mut doc, "sequence.settings", json!({ "name": ["Cut"] }), "`name`");
    refused(&mut doc, "sequence.settings", json!({ "workingSpace": 709 }), "`workingSpace`");
    refused(&mut doc, "sequence.settings", json!({ "scaleMotion": 1 }), "`scaleMotion`");
    doc.execute("sequence.new", json!({ "name": "S3", "fps": 25 })).unwrap();
    doc.execute("sequence.settings", json!({ "fps": 30000.0 / 1001.0, "dropFrame": true })).unwrap();
}

/// What the editor's own dialogs send (`web/src/dialogs/sequence.test.mjs`, the caption track
/// menu) passes the command's declared parameters, so a gate on the declaration and the kit agree.
#[test]
fn the_editor_s_forms_pass_the_declared_parameters() {
    let doc = film();
    let commands = doc.commands();
    let schema = |id: &str| commands.iter().find(|command| command.id == id).and_then(|command| command.schema.clone()).unwrap();
    let mut failures = Vec::new();
    for (id, params) in [
        ("sequence.settings", json!({ "width": 1280, "height": 720, "scaleMotion": true, "maxRenderQuality": true })),
        ("sequence.settings", json!({ "name": "Rough Cut" })),
        ("sequence.settings", json!({ "workingSpace": "rec2100Pq", "autoToneMap": false })),
        ("sequence.settings", json!({ "workingSpace": "rec2100Hlg", "wideGamut": true })),
        ("sequence.settings", json!({ "mix": "surround51" })),
        ("sequence.settings", json!({ "sampleRate": 44100 })),
        ("sequence.settings", json!({ "fps": 30000.0 / 1001.0, "dropFrame": true })),
        ("caption.newTrack", json!({})),
        ("caption.newTrack", json!({ "format": "cea608", "name": "Line 21", "language": "en" })),
        ("graphics.pin", json!({ "to": "frame", "edges": ["left", "top"] })),
        ("graphics.pin", json!({ "to": "frame", "edges": "all" })),
        ("file.projectSettings.general", json!({ "renderer": "software", "titleSafe": { "horizontal": 0.15, "vertical": 0.12 } })),
    ] {
        if let Err(error) = kition_kit::schema::check_params(&schema(id), params.as_object().unwrap()) {
            failures.push(format!("{id} {params}: {error}"));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}
