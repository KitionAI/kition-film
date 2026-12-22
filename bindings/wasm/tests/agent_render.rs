//! `file.render`, the kit's agent preview (`agent.render` in kit.json, KHP A24, A39): the frame of
//! an explicit sequence at an explicit time, or a contact sheet of frames over a range, as a pure
//! function of the project. It never reads or moves the playhead, never changes the open
//! sequence, the selection or the dirty state, and answers the same bytes for the same call.
#![allow(clippy::unwrap_used, clippy::panic)]

use kition_film_kit::FilmDocument;
use kition_kit::KitDocument;
use serde_json::{Value, json};

const RED: [u8; 3] = [255, 0, 0];
/// Ticks a second: the kit takes a preview's times and answers its frames' times in ticks (Kition
/// converts them from and to the agent's seconds by `file.render`'s schemas).
const SECOND: f64 = 254_016_000_000.0;

/// `seconds` in ticks, as the kit takes a time.
fn ticks(seconds: f64) -> i64 {
    (seconds * SECOND).round() as i64
}

/// A frame's `time` (ticks) in seconds.
fn seconds(time: &Value) -> f64 {
    time.as_i64().unwrap_or_else(|| panic!("a time in ticks: {time}")) as f64 / SECOND
}
const BLUE: [u8; 3] = [0, 0, 255];

fn run(doc: &mut FilmDocument, command: &str, params: Value) -> Value {
    doc.execute(command, params).unwrap_or_else(|error| panic!("{command}: {error}"))
}

/// A 320 x 180 sequence that is red for its first second and blue for its second.
fn film() -> FilmDocument {
    let mut doc = FilmDocument::create("Edit.kfilm", 320, 180).unwrap();
    let red = run(&mut doc, "item.newColorMatte", json!({ "color": {"rgb": "#FF0000"}, "duration": 254016000000_i64 }));
    run(&mut doc, "timeline.place", json!({ "item": red["item"], "track": "V1", "time": 0 }));
    let blue = run(&mut doc, "item.newColorMatte", json!({ "color": {"rgb": "#0000FF"}, "duration": 254016000000_i64 }));
    run(&mut doc, "timeline.place", json!({ "item": blue["item"], "track": "V1", "time": 254016000000_i64 }));
    doc
}

/// The ids of the project's sequences.
fn sequences(doc: &FilmDocument) -> Vec<u64> {
    fn walk(bin: &Value, out: &mut Vec<u64>) {
        for child in bin["children"].as_array().into_iter().flatten() {
            if child["kind"] == "sequence" {
                out.push(child["item"].as_u64().unwrap());
            }
            walk(child, out);
        }
    }
    let mut out = Vec::new();
    walk(&doc.inspect().unwrap()["project"]["root"], &mut out);
    out.sort_unstable();
    out
}

fn render(doc: &mut FilmDocument, params: Value) -> Value {
    run(doc, "file.render", params)
}

fn refused(doc: &mut FilmDocument, params: Value) -> String {
    match doc.execute("file.render", params.clone()) {
        Ok(answer) => panic!("{params} rendered: {}", answer["frames"]),
        Err(error) => error,
    }
}

/// The answer's picture, decoded.
fn picture(answer: &Value) -> image::RgbaImage {
    let png = kition_film_engine::project::graphic_preset::base64_decode(answer["png"].as_str().unwrap()).unwrap();
    image::load_from_memory(&png).unwrap().to_rgba8()
}

fn near(pixel: &image::Rgba<u8>, rgb: [u8; 3]) -> bool {
    pixel.0.iter().zip(rgb).all(|(a, b)| a.abs_diff(b) <= 2)
}

/// What the editor holds besides the document: playhead, open sequence, selection, history,
/// dirty state, and the file's bytes.
fn editor_state(doc: &FilmDocument) -> (Value, Value, Value, Value, bool, u64, Vec<u8>) {
    let inspected = doc.inspect().unwrap();
    (
        inspected["playhead"].clone(),
        inspected["project"]["activeSequence"].clone(),
        inspected["sequence"]["selection"].clone(),
        inspected["stateDigest"].clone(),
        doc.dirty(),
        doc.revision(),
        doc.save(None).unwrap(),
    )
}

#[test]
fn rendering_reads_no_playhead_and_changes_nothing() {
    let mut doc = film();
    let [sequence] = sequences(&doc)[..] else { panic!("one sequence") };
    let call = json!({ "target": { "id": format!("sequence:{sequence}"), "time": ticks(0.5) } });
    let before = editor_state(&doc);
    let first = render(&mut doc, call.clone());
    assert_eq!(editor_state(&doc), before, "rendering moved the playhead, the open sequence, the selection or the dirty state");
    assert!(near(picture(&first).get_pixel(160, 90), RED), "the frame at 0.5 s is red");

    // Move the playhead past the cut, select a clip, and open another sequence.
    run(&mut doc, "playhead.set", json!({ "time": 381024000000_i64 }));
    let clip = doc.inspect().unwrap()["sequence"]["video"][0]["items"][1]["clip"].clone();
    run(&mut doc, "timeline.select", json!({ "clips": [clip] }));
    run(&mut doc, "sequence.new", json!({ "name": "Other", "width": 64, "height": 36 }));
    assert_ne!(doc.inspect().unwrap()["project"]["activeSequence"], json!(sequence));
    let before = editor_state(&doc);
    let second = render(&mut doc, call);
    assert_eq!(editor_state(&doc), before, "rendering moved the playhead, the open sequence, the selection or the dirty state");
    assert_eq!(second["png"], first["png"], "the same sequence at the same time is the same picture wherever the playhead is");
    assert_eq!(second["frames"], first["frames"]);
}

#[test]
fn two_times_are_two_pictures() {
    let mut doc = film();
    let early = render(&mut doc, json!({ "target": { "time": ticks(0.5) } }));
    let late = render(&mut doc, json!({ "target": { "time": ticks(1.5) } }));
    assert!(near(picture(&early).get_pixel(160, 90), RED));
    assert!(near(picture(&late).get_pixel(160, 90), BLUE));
    let [sequence] = sequences(&doc)[..] else { panic!("one sequence") };
    assert_eq!(early["sequence"], json!(format!("sequence:{sequence}")));
    // The frame showing at 1.5 s starts on a frame boundary at or before it.
    let time = seconds(&late["frames"][0]["time"]);
    assert!((1.4..=1.5).contains(&time), "{late}");
    assert_eq!(late["frames"].as_array().map(Vec::len), Some(1));
}

#[test]
fn the_same_call_answers_the_same_bytes() {
    let mut doc = film();
    for params in [
        json!({ "target": { "time": ticks(1.25) } }),
        json!({ "target": { "range": { "start": ticks(0.0), "duration": ticks(2.0) }, "frames": 5 }, "scale": 0.5 }),
        json!({}),
    ] {
        let once = render(&mut doc, params.clone());
        let again = render(&mut doc, params.clone());
        assert_eq!(once, again, "{params}");
    }
}

#[test]
fn a_time_outside_the_sequence_says_its_range() {
    let mut doc = film();
    for time in [json!(ticks(2.5)), json!(ticks(-0.5)), json!(ticks(60.0))] {
        let error = refused(&mut doc, json!({ "target": { "time": time } }));
        let (message, errors) = kition_kit::schema::parse_refusal(&error).unwrap_or_else(|| panic!("not a typed refusal: {error}"));
        assert_eq!(errors[0].path, "/target/time", "{error}");
        assert!(message.contains("from 0 to 2.001 s"), "says how long the sequence is: {message}");
        assert!(message.contains("1.96 s"), "says where its last frame starts: {message}");
    }
    let error = refused(&mut doc, json!({ "target": { "time": "soon" } }));
    assert!(error.contains("target.time") || error.contains("/target/time"), "{error}");
}

#[test]
fn an_unknown_sequence_lists_the_sequences() {
    let mut doc = film();
    let [sequence] = sequences(&doc)[..] else { panic!("one sequence") };
    let error = refused(&mut doc, json!({ "target": { "id": "sequence:999999", "time": ticks(0.5) } }));
    let (message, errors) = kition_kit::schema::parse_refusal(&error).unwrap_or_else(|| panic!("not a typed refusal: {error}"));
    assert_eq!(errors[0].path, "/target/id", "{error}");
    assert!(message.contains(&sequence.to_string()) && message.contains("Sequence 01"), "lists the sequences: {message}");
    // A project item that is not a sequence is no sequence either.
    let matte = doc.inspect().unwrap()["sequence"]["video"][0]["items"][0]["item"].as_u64().unwrap();
    let error = refused(&mut doc, json!({ "target": { "id": format!("sequence:{matte}"), "time": ticks(0.5) } }));
    assert!(error.contains(&sequence.to_string()), "{error}");
}

#[test]
fn several_top_level_sequences_need_the_sequence_named() {
    let mut doc = film();
    let [first] = sequences(&doc)[..] else { panic!("one sequence") };
    run(&mut doc, "sequence.new", json!({ "name": "Other", "width": 64, "height": 36 }));
    let [_, other] = sequences(&doc)[..] else { panic!("two sequences") };
    let error = refused(&mut doc, json!({ "target": { "time": ticks(0.5) } }));
    let (message, errors) = kition_kit::schema::parse_refusal(&error).unwrap_or_else(|| panic!("not a typed refusal: {error}"));
    assert_eq!(errors[0].path, "/target/id", "{error}");
    for id in [first, other] {
        assert!(message.contains(&id.to_string()), "lists sequence {id}: {message}");
    }
    let named = render(&mut doc, json!({ "target": { "id": format!("sequence:{first}"), "time": ticks(0.5) } }));
    assert!(near(picture(&named).get_pixel(160, 90), RED));

    // Nested in the other sequence, the first is part of it: the other is the one the project shows.
    run(&mut doc, "timeline.place", json!({ "item": first, "track": "V1", "time": 0 }));
    let main = render(&mut doc, json!({ "target": { "time": ticks(0.5) } }));
    assert_eq!(main["sequence"], json!(format!("sequence:{other}")), "{}", main["sequence"]);
}

#[test]
fn scale_and_max_size_size_the_picture() {
    let mut doc = film();
    let size = |answer: &Value| (answer["width"].as_u64().unwrap(), answer["height"].as_u64().unwrap());
    let at = |doc: &mut FilmDocument, extra: Value| {
        let mut params = json!({ "target": { "time": ticks(0.5) } });
        params.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        let answer = render(doc, params);
        let shown = picture(&answer);
        assert_eq!((u64::from(shown.width()), u64::from(shown.height())), size(&answer), "the answer says the picture's size");
        answer
    };
    assert_eq!(size(&at(&mut doc, json!({}))), (320, 180), "scale 1: one pixel per sequence pixel");
    assert_eq!(size(&at(&mut doc, json!({ "scale": 0.5 }))), (160, 90));
    let doubled = at(&mut doc, json!({ "scale": 2 }));
    assert_eq!(size(&doubled), (640, 360));
    assert_eq!(doubled["scale"], json!(2.0));
    let fitted = at(&mut doc, json!({ "maxSize": 100 }));
    assert_eq!(size(&fitted), (100, 56), "maxSize bounds the longer side");
    assert!((fitted["scale"].as_f64().unwrap() - 0.3125).abs() < 1e-9, "the scale drawn at, after maxSize: {}", fitted["scale"]);
    assert_eq!(size(&at(&mut doc, json!({ "scale": 2, "maxSize": 4096 }))), (640, 360));
    for bad in [json!({ "scale": 0 }), json!({ "scale": 2.5 }), json!({ "maxSize": 15 }), json!({ "maxSize": 4097 })] {
        let mut params = json!({ "target": { "time": ticks(0.5) } });
        params.as_object_mut().unwrap().extend(bad.as_object().unwrap().clone());
        let error = refused(&mut doc, params);
        let (_, errors) = kition_kit::schema::parse_refusal(&error).unwrap_or_else(|| panic!("not a typed refusal: {error}"));
        let key = bad.as_object().unwrap().keys().next().unwrap().clone();
        assert_eq!(errors[0].path, format!("/{key}"), "{error}");
    }
}

/// Without `maxSize`, `scale` 2 is twice the sequence's size whatever the size (KHP A39): one frame
/// of a sequence wider than 512 pixels was cut down to 1024.
#[test]
fn scale_two_is_twice_a_large_sequence() {
    let mut doc = FilmDocument::create("Large.kfilm", 1280, 720).unwrap();
    let size = |answer: &Value| (answer["width"].as_u64().unwrap(), answer["height"].as_u64().unwrap());
    let at = |scale: u32| json!({ "target": { "time": 0 }, "scale": scale });
    assert_eq!(size(&render(&mut doc, at(1))), (1280, 720));
    assert_eq!(size(&render(&mut doc, at(2))), (2560, 1440));
    let mut huge = FilmDocument::create("Huge.kfilm", 3840, 2160).unwrap();
    assert_eq!(size(&render(&mut huge, at(2))), (4096, 2304), "at most 4096 on the longer side");
}

#[test]
fn a_contact_sheet_shows_frames_over_a_range_with_their_times() {
    let mut doc = film();
    let sheet = render(&mut doc, json!({ "target": { "range": { "start": ticks(0.0), "duration": ticks(2.0) }, "frames": 4 } }));
    let frames = sheet["frames"].as_array().unwrap();
    assert_eq!(frames.len(), 4, "{sheet}");
    let times: Vec<f64> = frames.iter().map(|frame| seconds(&frame["time"])).collect();
    assert_eq!(times[0], 0.0);
    assert!(times.windows(2).all(|pair| pair[0] < pair[1]), "{times:?}");
    assert!((1.9..2.0).contains(&times[3]), "the range's end shows the last frame: {times:?}");
    for frame in frames {
        assert!(frame["label"].as_str().is_some_and(|label| label.ends_with('s')), "{frame}");
    }
    assert_eq!((sheet["columns"].as_u64(), sheet["rows"].as_u64()), (Some(2), Some(2)));
    let shown = picture(&sheet);
    let (w, h) = (shown.width(), shown.height());
    assert!(w.max(h) <= 1024, "within the default maxSize: {w} x {h}");
    // The first frame (top left) is red, the last (bottom right) blue.
    assert!(near(shown.get_pixel(w / 4, h / 4 - h / 16), RED));
    assert!(near(shown.get_pixel(w * 3 / 4, h * 3 / 4 - h / 16), BLUE));
    // Each frame carries its time, burned in: light text in its bottom left corner.
    let label_pixels = |x0: u32, y0: u32| {
        (x0..x0 + w / 4)
            .flat_map(|x| (y0 + h / 4..y0 + h / 2).map(move |y| (x, y)))
            .filter(|&(x, y)| shown.get_pixel(x, y).0[..3].iter().all(|c| *c > 200))
            .count()
    };
    for (x0, y0) in [(0, 0), (w / 2, 0), (0, h / 2), (w / 2, h / 2)] {
        assert!(label_pixels(x0, y0) > 10, "no label in the cell at {x0}, {y0}");
    }
    assert_eq!(
        render(&mut doc, json!({ "target": { "range": { "start": ticks(0.0), "duration": ticks(2.0) }, "frames": 4 } })),
        sheet,
        "deterministic"
    );
}

#[test]
fn a_contact_sheet_refuses_what_it_cannot_lay_out() {
    let mut doc = film();
    for (target, path) in [
        (json!({ "range": { "start": ticks(0.0), "duration": ticks(2.0) }, "frames": 1 }), "/target/frames"),
        (json!({ "range": { "start": ticks(0.0), "duration": ticks(2.0) }, "frames": 13 }), "/target/frames"),
        (json!({ "range": { "start": ticks(1.5), "duration": ticks(-1.0) }, "frames": 3 }), "/target/range"),
        (json!({ "range": { "start": ticks(0.0), "duration": ticks(9.0) }, "frames": 3 }), "/target/range"),
        (json!({ "range": { "start": ticks(0.0) }, "frames": 3 }), "/target/range"),
        (json!({ "range": { "start": ticks(0.0), "duration": ticks(2.0) }, "time": ticks(1.0) }), "/target/time"),
    ] {
        let error = refused(&mut doc, json!({ "target": target }));
        let (_, errors) = kition_kit::schema::parse_refusal(&error).unwrap_or_else(|| panic!("not a typed refusal: {error}"));
        assert_eq!(errors[0].path, path, "{target}: {error}");
    }
}

#[test]
fn without_a_target_it_shows_the_whole_sequence() {
    let mut doc = film();
    let whole = render(&mut doc, json!({ "scale": 1 }));
    let frames = whole["frames"].as_array().unwrap();
    assert!(frames.len() > 1, "a contact sheet of the sequence: {whole}");
    assert_eq!(frames[0]["time"].as_f64(), Some(0.0), "{whole}");
    let empty = &mut FilmDocument::create("Empty.kfilm", 320, 180).unwrap();
    let black = render(empty, json!({}));
    assert_eq!(black["frames"].as_array().map(Vec::len), Some(1), "an empty sequence has its one black frame");
}

/// A diagnostic names its clip or sequence in `objectId` (KHP A24) beside the path to it, and the
/// whole target draws what either member alone draws.
#[test]
fn a_checks_target_is_drawn_by_its_object_id() {
    let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../conformance"));
    for (fixture, kind) in [("check-gap.kfilm", "clip:"), ("check-empty-sequence.kfilm", "sequence:")] {
        let mut doc = FilmDocument::open(fixture, &std::fs::read(root.join(fixture)).unwrap()).unwrap();
        let target = serde_json::to_value(&doc.check()[0].target).unwrap();
        assert!(target["objectId"].as_str().is_some_and(|id| id.starts_with(kind)), "{fixture}: {target}");
        let whole = render(&mut doc, json!({ "target": target }));
        assert_eq!(whole, render(&mut doc, json!({ "target": { "objectId": target["objectId"] } })), "{fixture}");
        assert_eq!(whole, render(&mut doc, json!({ "target": { "path": target["path"] } })), "{fixture}");
    }
    let mut doc = film();
    let [sequence] = sequences(&doc)[..] else { panic!("one sequence") };
    let blue = doc.inspect().unwrap()["sequence"]["video"][0]["items"][1]["clip"].as_u64().unwrap();
    let error = refused(&mut doc, json!({ "target": { "objectId": format!("clip:{blue}"), "path": format!("sequence:{sequence}") } }));
    assert!(error.contains("/target/objectId"), "{error}");
    let error = refused(&mut doc, json!({ "target": { "objectId": "clip:999999" } }));
    assert!(error.contains("/target/objectId"), "{error}");
}

#[test]
fn a_diagnostic_target_names_the_sequence_and_the_clip() {
    let mut doc = film();
    let [sequence] = sequences(&doc)[..] else { panic!("one sequence") };
    let blue = doc.inspect().unwrap()["sequence"]["video"][0]["items"][1]["clip"].as_u64().unwrap();
    let shown = render(&mut doc, json!({ "target": { "path": format!("sequence:{sequence}/clip:{blue}") } }));
    assert!(near(picture(&shown).get_pixel(160, 90), BLUE), "a clip's target shows the clip");
    let at = render(&mut doc, json!({ "target": { "path": format!("sequence:{sequence}"), "time": ticks(0.25) } }));
    assert!(near(picture(&at).get_pixel(160, 90), RED));
    let error = refused(&mut doc, json!({ "target": { "path": "layer:3" } }));
    assert!(error.contains("sequence:<id>"), "{error}");
}
